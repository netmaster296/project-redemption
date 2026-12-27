//! The wgpu side: textures and meshes uploaded once, per-draw uniforms written each frame,
//! the passes drawn in the engine's order, and the brightness pass. Renders into a window's
//! surface or, for screenshots, into an offscreen texture read back to PNG.

use std::collections::HashMap;
use std::num::NonZeroU64;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use wgpu::util::DeviceExt;

use crate::camera::Camera;
use crate::particles::{ParticleBlend, ParticleVertex};
use crate::resources::LoadedTexture;
use crate::scene::{Blend, DrawItem, MAX_LIGHTS, Scene};

/// The colour format everything is drawn in: plain 8-bit, no sRGB conversion, as the
/// game's GL framebuffer is.
pub const COLOUR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// Depth with a stencil for the shadow volumes.
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth24PlusStencil8;
const DRAW_STRIDE: u64 = 768;

/// How fog is applied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FogMode {
    /// As the game: every mesh part whose model fog byte is set is fogged on every draw path
    /// (lightmapped and environment-mapped ones too: RenderLightmappedVP and
    /// RenderEnvironmentMappedVP only enable a vertex program, GL_FOG stays on).
    Game,
    Off,
    FlatOnly,
}

#[derive(Clone, Debug)]
pub struct Options {
    pub width: u32,
    pub height: u32,
    pub samples: u32,
    pub fog: FogMode,
    /// The brightness pass's exponent (1 leaves colours alone).
    pub gamma: f32,
    pub clear: [f32; 3],
    /// The frame-buffer glow after the particles (src/glow.rs; the ini's Frame Buffer).
    pub glow: bool,
    /// "Soft Shadows": the
    /// shadow drawn alone into a cleared target, blurred and composited (soft_shadows_gpu.rs).
    pub soft_shadows: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    view_proj: [[f32; 4]; 4],
    camera: [f32; 4],
    fog_colour: [f32; 4],
    fog: [f32; 4],
    misc: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GpuLight {
    position: [f32; 4],
    ambient: [f32; 4],
    diffuse: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct DrawUniform {
    model: [[f32; 4]; 4],
    diffuse: [f32; 4],
    ambient: [f32; 4],
    emissive: [f32; 4],
    params: [f32; 4],
    extra: [f32; 4],
    tint: [f32; 4],
    lights: [GpuLight; MAX_LIGHTS],
    /// x: the fragment program's code (src/fragment_view.rs); program.env[1] and env[7] for it.
    program: [f32; 4],
    c1: [f32; 4],
    c7: [f32; 4],
    /// 3D model-bound trauma: [blood, bruise, burn, is_head].
    trauma: [f32; 4],
    /// Up to 4 localized model-space wounds: [x, y, z, signed_radius] (+r blood/bruise, -r saber burn).
    wounds: [[f32; 4]; 4],
}

const _: () = assert!(size_of::<DrawUniform>() as u64 <= DRAW_STRIDE);

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vertex {
    position: [f32; 3],
    normal: [f32; 3],
    uv0: [f32; 2],
    uv1: [f32; 2],
}

/// Which pipeline a draw uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum PipelineKind {
    /// SRC_ALPHA, ONE_MINUS_SRC_ALPHA with depth writes (the engine's default state).
    Normal,
    /// The same without depth writes (background geometry).
    NormalNoDepthWrite,
    /// SRC_ALPHA, ONE without depth writes.
    Additive,
    /// ONE, ZERO with the alpha test.
    PunchThrough,
    /// Normal with culling off (grass).
    NormalTwoSided,
    /// Additive with culling off (lightsaber blades).
    AdditiveTwoSided,
    /// ONE, ONE_MINUS_SRC_ALPHA with depth writes: Force sight's highlighted Gob.
    Highlight,
    /// ONE, SRC_ALPHA with depth writes: the hologram.
    Hologram,
    /// SRC_ALPHA, ONE with depth writes: the hologram in Force sight.
    HologramSight,
}

struct GpuItem {
    vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    index_count: u32,
    /// One per flipbook frame (usually one).
    bind_groups: Vec<Arc<wgpu::BindGroup>>,
    /// Local bounding sphere.
    centre: Vec3,
    radius: f32,
    /// Untransformed vertices, kept for skinned and dangly items.
    vertices: Vec<Vertex>,
    /// The dangly version the vertex buffer holds.
    dangly_version: u32,
    /// A skinned item's bumped-out shell vertices (src/vfx.rs), made at its first shell.
    shell_buffer: Option<wgpu::Buffer>,
}

struct OffscreenReadback {
    width: u32,
    height: u32,
    row: u32,
    target: wgpu::Texture,
    view: wgpu::TextureView,
    buffer: wgpu::Buffer,
}

pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub adapter_info: wgpu::AdapterInfo,
    pub adapter: wgpu::Adapter,
    device_lost: Arc<AtomicBool>,
    pipelines: HashMap<PipelineKind, wgpu::RenderPipeline>,
    /// Particles by blend and two-sidedness (culling off).
    particle_pipelines: HashMap<(ParticleBlend, bool), wgpu::RenderPipeline>,
    /// The frame's particle vertices and the shared quad indices, grown as needed.
    particle_vertices: Option<(wgpu::Buffer, u64)>,
    quad_indices: Option<(wgpu::Buffer, u32)>,
    /// The creature shadows: the volumes into the stencil, the disc where it says shadow.
    shadow_volume_pipeline: wgpu::RenderPipeline,
    shadow_disc_pipeline: wgpu::RenderPipeline,
    /// The disc with soft shadows on: blend ONE, ZERO.
    soft_disc_pipeline: wgpu::RenderPipeline,
    /// The soft shadows' targets and passes, made the first time a frame wants them.
    soft: Option<crate::soft_shadows_gpu::SoftShadowsGpu>,
    shadow_vertices: Option<(wgpu::Buffer, u64)>,
    /// Lens flares: ONE, ONE without the depth test.
    flare_pipeline: wgpu::RenderPipeline,
    flare_vertices: Option<(wgpu::Buffer, u64)>,
    post_pipelines: HashMap<wgpu::TextureFormat, wgpu::RenderPipeline>,
    globals_layout: wgpu::BindGroupLayout,
    globals_buffer: wgpu::Buffer,
    globals_group: wgpu::BindGroup,
    draw_buffer: wgpu::Buffer,
    draw_capacity: u64,
    draw_group: wgpu::BindGroup,
    draw_layout: wgpu::BindGroupLayout,
    draw_uniforms: Vec<u8>,
    post_params: wgpu::Buffer,
    material_layout: wgpu::BindGroupLayout,
    post_layout: wgpu::BindGroupLayout,
    _sampler: wgpu::Sampler,
    post_sampler: wgpu::Sampler,
    white: wgpu::TextureView,
    black_cube: wgpu::TextureView,
    black: wgpu::TextureView,
    textures: HashMap<(String, usize), Arc<wgpu::TextureView>>,
    /// The procedural textures (proc_tex): their controllers, and the GPU textures their
    /// rebuilt pixels go to.
    procedural: crate::proc_tex::run::Runner,
    procedural_textures: HashMap<String, wgpu::Texture>,
    material_groups: HashMap<String, Arc<wgpu::BindGroup>>,
    items: Vec<GpuItem>,
    /// Per-scene cached `GpuItem` vectors (keyed by GUI view serial) so multi-view screens like
    /// the Galaxy Map (`3D_PlanetDisplay` + `3D_PlanetModel`) swap buffers in O(1) without
    /// re-uploading meshes every frame.
    scene_items_cache: HashMap<u64, Vec<GpuItem>>,
    active_scene_key: Option<u64>,
    /// Reusable offscreen render target + staging buffer for `render_rgba`.
    offscreen_readback: Option<OffscreenReadback>,
    samples: u32,
    post_shader: Option<wgpu::ShaderModule>,
    targets: Option<Targets>,
    /// The frame-buffer glow's targets and pipelines, made the first time a frame wants it.
    glow: Option<crate::glow::Glow>,
    /// The other frame-buffer effects' state (src/effects.rs), set by the viewer's triggers.
    frame_fx: crate::effects::FrameEffects,
    fx_gpu: Option<crate::effects::EffectsGpu>,
    fx_images: crate::effects::EffectImages,
    fx_images_dirty: bool,
    /// The distortion's stencil.
    fx_mask: Option<crate::effects::Image>,
    /// Opt-in Tier-3 `.glb` PBR character pipeline (`None` = 100% vanilla mode).
    redeemed_pbr: Option<crate::redeemed_glb::RedeemedPbrGpu>,
}

/// The multisampled colour and depth targets and the resolved colour, kept between frames
/// of one size.
struct Targets {
    size: (u32, u32),
    colour: wgpu::TextureView,
    resolved: Option<wgpu::TextureView>,
    depth: wgpu::TextureView,
    /// The single-sampled frame (the resolved texture, or the colour one), which the effects copy.
    frame: wgpu::Texture,
    /// Cached post-process bind group referencing `resolved.unwrap_or(colour)` + `post_sampler` + `post_params`.
    post_group: wgpu::BindGroup,
}

impl Targets {
    fn new(
        device: &wgpu::Device,
        width: u32,
        height: u32,
        samples: u32,
        post_layout: &wgpu::BindGroupLayout,
        post_sampler: &wgpu::Sampler,
        post_params: &wgpu::Buffer,
    ) -> Targets {
        let texture = |label: &str, format: wgpu::TextureFormat, samples: u32, usage: wgpu::TextureUsages| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: samples,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let colour_usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
        // The single-sampled one can also be copied from (the frame-buffer effects' glCopyTexSubImage2D).
        let frame = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("scene frame"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: COLOUR_FORMAT,
            usage: colour_usage | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let frame_view = frame.create_view(&Default::default());
        let (colour, resolved) = if samples > 1 {
            (texture("scene colour", COLOUR_FORMAT, samples, colour_usage), Some(frame_view))
        } else {
            (frame_view, None)
        };
        let source = resolved.as_ref().unwrap_or(&colour);
        let post_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("post"),
            layout: post_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(source) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(post_sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: post_params.as_entire_binding() },
            ],
        });
        Targets {
            size: (width, height),
            colour,
            resolved,
            depth: texture("depth", DEPTH_FORMAT, samples, wgpu::TextureUsages::RENDER_ATTACHMENT),
            frame,
            post_group,
        }
    }
}

/// Creates a `wgpu::Instance` preferring DirectX 12 on Windows (`WGPU_BACKEND` still overrides)
/// so unstable Vulkan/OpenGL ICDs (such as AMD `atio6axx.dll` 0xC0000409 fast-fail) are never loaded.
pub fn preferred_wgpu_instance() -> wgpu::Instance {
    #[cfg(target_os = "windows")]
    let default_backends = wgpu::Backends::DX12;
    #[cfg(not(target_os = "windows"))]
    let default_backends = wgpu::Backends::PRIMARY;
    let backends = wgpu::Backends::from_env().unwrap_or(default_backends);
    wgpu::Instance::new(&wgpu::InstanceDescriptor { backends, ..Default::default() })
}

/// Requests a compatible GPU adapter, falling back from HighPerformance -> default -> software fallback
/// so driver updates or dual-GPU systems never fail needlessly.
pub async fn request_adapter_robust(instance: &wgpu::Instance, surface: Option<&wgpu::Surface<'_>>) -> Result<wgpu::Adapter, String> {
    let attempts = [
        wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: surface,
            force_fallback_adapter: false,
        },
        wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::None,
            compatible_surface: surface,
            force_fallback_adapter: false,
        },
        wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::None,
            compatible_surface: surface,
            force_fallback_adapter: true,
        },
    ];
    let mut last_err = String::new();
    for opts in &attempts {
        match instance.request_adapter(opts).await {
            Ok(adapter) => return Ok(adapter),
            Err(e) => last_err = e.to_string(),
        }
    }
    Err(format!("no GPU adapter: {last_err}"))
}

/// Picks a preferred non-sRGB 8-bit surface format from `surface`'s capabilities for `adapter`.
pub fn choose_surface_format(surface: &wgpu::Surface<'_>, adapter: &wgpu::Adapter) -> wgpu::TextureFormat {
    let formats = surface.get_capabilities(adapter).formats;
    formats
        .iter()
        .copied()
        .find(|f| matches!(f, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm))
        .or(formats.first().copied())
        .unwrap_or(wgpu::TextureFormat::Bgra8Unorm)
}

/// Installs non-panicking device-lost and uncaptured-error callbacks on a `wgpu::Device` so live
/// graphics driver updates or TDR resets trigger clean recovery instead of aborting the process.
pub fn install_device_guards(device: &wgpu::Device, lost: Arc<AtomicBool>) {
    let lost_cb = lost.clone();
    device.set_device_lost_callback(move |reason, message| {
        if reason != wgpu::DeviceLostReason::Destroyed {
            eprintln!("gpu: device lost ({reason:?}): {message}");
            lost_cb.store(true, Ordering::Relaxed);
        }
    });
    device.on_uncaptured_error(Box::new(move |err| {
        eprintln!("gpu: uncaptured error: {err}");
        match err {
            wgpu::Error::OutOfMemory { .. } | wgpu::Error::Internal { .. } => {
                lost.store(true, Ordering::Relaxed);
            }
            wgpu::Error::Validation { description, .. } => {
                let lower = description.to_ascii_lowercase();
                if lower.contains("device is lost") || lower.contains("device lost") || lower.contains("surface") {
                    lost.store(true, Ordering::Relaxed);
                }
            }
        }
    }));
}

impl Gpu {
    /// Whether the underlying GPU device has been lost (e.g., due to a live driver update or TDR reset).
    pub fn is_device_lost(&self) -> bool {
        self.device_lost.load(Ordering::Relaxed)
    }

    /// Marks the GPU device for recreation on the next frame.
    pub fn mark_device_lost(&self) {
        self.device_lost.store(true, Ordering::Relaxed);
    }

    pub async fn new(instance: &wgpu::Instance, surface: Option<&wgpu::Surface<'_>>, samples: u32) -> Result<Gpu, String> {
        let adapter = request_adapter_robust(instance, surface).await?;
        let adapter_info = adapter.get_info();
        let samples = if samples > 1 {
            let colour_ok = adapter.get_texture_format_features(COLOUR_FORMAT).flags.sample_count_supported(samples);
            let depth_ok = adapter.get_texture_format_features(DEPTH_FORMAT).flags.sample_count_supported(samples);
            if colour_ok && depth_ok { samples } else { 1 }
        } else {
            1
        };
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("redemption"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                memory_hints: wgpu::MemoryHints::Performance,
                trace: wgpu::Trace::Off,
            })
            .await
            .map_err(|e| format!("no GPU device: {e}"))?;
        let device_lost = Arc::new(AtomicBool::new(false));
        install_device_guards(&device, device_lost.clone());

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mesh"),
            // The ARB fragment combiner functions first (`arb_modes.wgsl`), then the draws that select among them.
            source: wgpu::ShaderSource::Wgsl(concat!(include_str!("arb_modes.wgsl"), "\n", include_str!("shader.wgsl")).into()),
        });
        let post_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("post"),
            source: wgpu::ShaderSource::Wgsl(include_str!("post.wgsl").into()),
        });

        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globals"),
            entries: &[
                uniform_entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT, false, size_of::<Globals>() as u64),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let draw_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("draw"),
            entries: &[uniform_entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT, true, size_of::<DrawUniform>() as u64)],
        });
        let texture_entry = |binding: u32, view_dimension: wgpu::TextureViewDimension| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension,
                multisampled: false,
            },
            count: None,
        };
        let material_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("material"),
            entries: &[
                texture_entry(0, wgpu::TextureViewDimension::D2),
                texture_entry(1, wgpu::TextureViewDimension::D2),
                texture_entry(2, wgpu::TextureViewDimension::Cube),
                texture_entry(3, wgpu::TextureViewDimension::D2),
            ],
        });
        let post_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("post"),
            entries: &[
                texture_entry(0, wgpu::TextureViewDimension::D2),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                uniform_entry(2, wgpu::ShaderStages::FRAGMENT, false, 16),
            ],
        });

        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mesh"),
            bind_group_layouts: &[&globals_layout, &draw_layout, &material_layout],
            push_constant_ranges: &[],
        });
        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Float32x2],
        };
        // Compile all 15 mesh/particle/shadow/flare DXIL/SPIR-V render pipelines in parallel across
        // CPU cores via `std::thread::scope` so startup hits the Main Menu in < 2 seconds with zero
        // mid-gameplay shader compilation stutter.
        let kinds = [
            PipelineKind::Normal,
            PipelineKind::NormalNoDepthWrite,
            PipelineKind::Additive,
            PipelineKind::PunchThrough,
            PipelineKind::NormalTwoSided,
            PipelineKind::AdditiveTwoSided,
            PipelineKind::Highlight,
            PipelineKind::Hologram,
            PipelineKind::HologramSight,
        ];
        let (pipelines, particle_pipelines, (shadow_volume_pipeline, shadow_disc_pipeline, soft_disc_pipeline), flare_pipeline) =
            std::thread::scope(|s| {
                let mesh_handles: Vec<_> = kinds
                    .into_iter()
                    .map(|kind| {
                        let device = &device;
                        let layout = &layout;
                        let shader = &shader;
                        let vertex_layout = &vertex_layout;
                        s.spawn(move || {
                            // glBlendFunc's factors apply to the alpha too.
                            let gl_blend = |src: wgpu::BlendFactor, dst: wgpu::BlendFactor| {
                                let c = wgpu::BlendComponent { src_factor: src, dst_factor: dst, operation: wgpu::BlendOperation::Add };
                                wgpu::BlendState { color: c, alpha: c }
                            };
                            let (blend, depth_write) = match kind {
                                PipelineKind::Highlight => (gl_blend(wgpu::BlendFactor::One, wgpu::BlendFactor::OneMinusSrcAlpha), true),
                                PipelineKind::Hologram => (gl_blend(wgpu::BlendFactor::One, wgpu::BlendFactor::SrcAlpha), true),
                                PipelineKind::HologramSight => (gl_blend(wgpu::BlendFactor::SrcAlpha, wgpu::BlendFactor::One), true),
                                PipelineKind::Normal | PipelineKind::NormalTwoSided => (wgpu::BlendState::ALPHA_BLENDING, true),
                                PipelineKind::NormalNoDepthWrite => (wgpu::BlendState::ALPHA_BLENDING, false),
                                PipelineKind::Additive | PipelineKind::AdditiveTwoSided => (
                                    wgpu::BlendState {
                                        color: wgpu::BlendComponent {
                                            src_factor: wgpu::BlendFactor::SrcAlpha,
                                            dst_factor: wgpu::BlendFactor::One,
                                            operation: wgpu::BlendOperation::Add,
                                        },
                                        alpha: wgpu::BlendComponent::OVER,
                                    },
                                    false,
                                ),
                                PipelineKind::PunchThrough => (wgpu::BlendState::REPLACE, true),
                            };
                            let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                                label: Some("mesh"),
                                layout: Some(layout),
                                vertex: wgpu::VertexState {
                                    module: shader,
                                    entry_point: Some("vs_main"),
                                    compilation_options: Default::default(),
                                    buffers: std::slice::from_ref(vertex_layout),
                                },
                                fragment: Some(wgpu::FragmentState {
                                    module: shader,
                                    entry_point: Some("fs_main"),
                                    compilation_options: Default::default(),
                                    targets: &[Some(wgpu::ColorTargetState {
                                        format: COLOUR_FORMAT,
                                        blend: Some(blend),
                                        write_mask: wgpu::ColorWrites::ALL,
                                    })],
                                }),
                                primitive: wgpu::PrimitiveState {
                                    topology: wgpu::PrimitiveTopology::TriangleList,
                                    front_face: wgpu::FrontFace::Ccw,
                                    cull_mode: if matches!(kind, PipelineKind::NormalTwoSided | PipelineKind::AdditiveTwoSided) {
                                        None
                                    } else {
                                        Some(wgpu::Face::Back)
                                    },
                                    ..Default::default()
                                },
                                depth_stencil: Some(wgpu::DepthStencilState {
                                    format: DEPTH_FORMAT,
                                    depth_write_enabled: depth_write,
                                    depth_compare: wgpu::CompareFunction::LessEqual,
                                    stencil: Default::default(),
                                    bias: Default::default(),
                                }),
                                multisample: wgpu::MultisampleState { count: samples, mask: !0, alpha_to_coverage_enabled: false },
                                multiview: None,
                                cache: None,
                            });
                            (kind, pipeline)
                        })
                    })
                    .collect();
                let h_particles = s.spawn(|| particle_pipelines(&device, &layout, &shader, samples));
                let h_shadows = s.spawn(|| shadow_pipelines(&device, &globals_layout, &layout, &shader, samples));
                let h_flare = s.spawn(|| flare_pipeline(&device, &layout, &shader, samples));

                let mut pipelines = HashMap::with_capacity(mesh_handles.len());
                for h in mesh_handles {
                    let (kind, p) = h.join().expect("mesh pipeline thread");
                    pipelines.insert(kind, p);
                }
                (
                    pipelines,
                    h_particles.join().expect("particle pipeline thread"),
                    h_shadows.join().expect("shadow pipeline thread"),
                    h_flare.join().expect("flare pipeline thread"),
                )
            });

        let globals_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("textures"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            anisotropy_clamp: 4,
            ..Default::default()
        });
        let post_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("post"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let globals_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("globals"),
            layout: &globals_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: globals_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
            ],
        });
        let draw_capacity = 256;
        let (draw_buffer, draw_group) = draw_buffer(&device, &draw_layout, draw_capacity);

        let solid = |rgba: [u8; 4], layers: u32| {
            let texture = device.create_texture_with_data(
                &queue,
                &wgpu::TextureDescriptor {
                    label: Some("solid"),
                    size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: layers },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: COLOUR_FORMAT,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
                wgpu::util::TextureDataOrder::LayerMajor,
                &rgba.repeat(layers as usize),
            );
            let dimension = if layers == 6 { wgpu::TextureViewDimension::Cube } else { wgpu::TextureViewDimension::D2 };
            texture.create_view(&wgpu::TextureViewDescriptor { dimension: Some(dimension), ..Default::default() })
        };
        let white = solid([255, 255, 255, 255], 1);
        let black = solid([0, 0, 0, 255], 1);
        let black_cube = solid([0, 0, 0, 255], 6);

        let post_params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("post params"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut gpu = Gpu {
            device,
            queue,
            adapter_info,
            adapter,
            device_lost,
            pipelines,
            particle_pipelines,
            particle_vertices: None,
            shadow_volume_pipeline,
            shadow_disc_pipeline,
            soft_disc_pipeline,
            soft: None,
            shadow_vertices: None,
            flare_pipeline,
            flare_vertices: None,
            quad_indices: None,
            post_pipelines: HashMap::new(),
            globals_layout,
            globals_buffer,
            globals_group,
            draw_buffer,
            draw_capacity,
            draw_group,
            draw_layout,
            draw_uniforms: Vec::new(),
            post_params,
            material_layout,
            post_layout,
            _sampler: sampler,
            post_sampler,
            white,
            black_cube,
            black,
            textures: HashMap::new(),
            procedural: crate::proc_tex::run::Runner::default(),
            procedural_textures: HashMap::new(),
            material_groups: HashMap::new(),
            items: Vec::new(),
            scene_items_cache: HashMap::new(),
            active_scene_key: None,
            offscreen_readback: None,
            samples,
            post_shader: None,
            targets: None,
            glow: None,
            frame_fx: Default::default(),
            fx_gpu: None,
            fx_images: Default::default(),
            fx_images_dirty: false,
            fx_mask: None,
            redeemed_pbr: None,
        };
        gpu.post_pipeline(COLOUR_FORMAT, &post_shader);
        gpu.post_shader = Some(post_shader);
        Ok(gpu)
    }
}

// The post shader module is kept for building pipelines for other output formats.
impl Gpu {
    fn post_pipeline(&mut self, format: wgpu::TextureFormat, module: &wgpu::ShaderModule) {
        if self.post_pipelines.contains_key(&format) {
            return;
        }
        let layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("post"),
            bind_group_layouts: &[&self.post_layout],
            push_constant_ranges: &[],
        });
        let pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("post"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module,
                entry_point: Some("vs_post"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module,
                entry_point: Some("fs_post"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });
        self.post_pipelines.insert(format, pipeline);
    }
}

/// The particle pipelines: depth test without depth writes, no
/// lighting; Normal SRC_ALPHA/ONE_MINUS_SRC_ALPHA, Punch-Through no blending with the alpha
/// test, Lighten SRC_ALPHA/ONE; back faces culled unless the emitter is two-sided.
fn particle_pipelines(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    samples: u32,
) -> HashMap<(ParticleBlend, bool), wgpu::RenderPipeline> {
    let vertex_layout = wgpu::VertexBufferLayout {
        array_stride: size_of::<ParticleVertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Unorm8x4, 2 => Float32x2],
    };
    let mut pipelines = HashMap::new();
    for blend_mode in [ParticleBlend::Normal, ParticleBlend::PunchThrough, ParticleBlend::Lighten] {
        for two_sided in [false, true] {
            let blend = match blend_mode {
                ParticleBlend::Normal => wgpu::BlendState::ALPHA_BLENDING,
                ParticleBlend::PunchThrough => wgpu::BlendState::REPLACE,
                ParticleBlend::Lighten => wgpu::BlendState {
                    color: wgpu::BlendComponent {
                        src_factor: wgpu::BlendFactor::SrcAlpha,
                        dst_factor: wgpu::BlendFactor::One,
                        operation: wgpu::BlendOperation::Add,
                    },
                    alpha: wgpu::BlendComponent::OVER,
                },
            };
            let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("particles"),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some("vs_particle"),
                    compilation_options: Default::default(),
                    buffers: std::slice::from_ref(&vertex_layout),
                },
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some("fs_particle"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format: COLOUR_FORMAT, blend: Some(blend), write_mask: wgpu::ColorWrites::ALL })],
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: if two_sided { None } else { Some(wgpu::Face::Back) },
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: false,
                    depth_compare: wgpu::CompareFunction::LessEqual,
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState { count: samples, mask: !0, alpha_to_coverage_enabled: false },
                multiview: None,
                cache: None,
            });
            pipelines.insert((blend_mode, two_sided), pipeline);
        }
    }
    pipelines
}

/// The shadow pipelines: the volumes with colour and depth writes off
/// both faces, z-fail (back faces increment where the depth test fails, front faces
/// decrement, wrapping); the disc without the depth test where 128 <= stencil, blended
fn shadow_pipelines(
    device: &wgpu::Device,
    globals_layout: &wgpu::BindGroupLayout,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    samples: u32,
) -> (wgpu::RenderPipeline, wgpu::RenderPipeline, wgpu::RenderPipeline) {
    let volume_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("shadow volumes"),
        bind_group_layouts: &[globals_layout],
        push_constant_ranges: &[],
    });
    let face = |depth_fail| wgpu::StencilFaceState {
        compare: wgpu::CompareFunction::Always,
        fail_op: wgpu::StencilOperation::Keep,
        depth_fail_op: depth_fail,
        pass_op: wgpu::StencilOperation::Keep,
    };
    let volume = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("shadow volumes"),
        layout: Some(&volume_layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_shadow"),
            compilation_options: Default::default(),
            buffers: &[wgpu::VertexBufferLayout {
                array_stride: 12,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &wgpu::vertex_attr_array![0 => Float32x3],
            }],
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_shadow"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState { format: COLOUR_FORMAT, blend: None, write_mask: wgpu::ColorWrites::empty() })],
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: false,
            depth_compare: wgpu::CompareFunction::LessEqual,
            stencil: wgpu::StencilState {
                front: face(wgpu::StencilOperation::DecrementWrap),
                back: face(wgpu::StencilOperation::IncrementWrap),
                read_mask: 0xff,
                write_mask: 0xff,
            },
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState { count: samples, mask: !0, alpha_to_coverage_enabled: false },
        multiview: None,
        cache: None,
    });
    let test = wgpu::StencilFaceState {
        compare: wgpu::CompareFunction::LessEqual,
        fail_op: wgpu::StencilOperation::Keep,
        depth_fail_op: wgpu::StencilOperation::Keep,
        pass_op: wgpu::StencilOperation::Keep,
    };
    let disc = |blend: wgpu::BlendState| device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("shadow disc"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_particle"),
            compilation_options: Default::default(),
            buffers: &[wgpu::VertexBufferLayout {
                array_stride: size_of::<ParticleVertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Unorm8x4, 2 => Float32x2],
            }],
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_particle"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: COLOUR_FORMAT,
                blend: Some(blend),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: false,
            depth_compare: wgpu::CompareFunction::Always,
            stencil: wgpu::StencilState { front: test, back: test, read_mask: 0xff, write_mask: 0 },
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState { count: samples, mask: !0, alpha_to_coverage_enabled: false },
        multiview: None,
        cache: None,
    });
    (volume, disc(wgpu::BlendState::ALPHA_BLENDING), disc(wgpu::BlendState::REPLACE))
}

/// The lens flares' pipeline: the particle shader, blended ONE, ONE, no depth test or writes.
fn flare_pipeline(device: &wgpu::Device, layout: &wgpu::PipelineLayout, shader: &wgpu::ShaderModule, samples: u32) -> wgpu::RenderPipeline {
    let add = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("flares"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_particle"),
            compilation_options: Default::default(),
            buffers: &[wgpu::VertexBufferLayout {
                array_stride: size_of::<ParticleVertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Unorm8x4, 2 => Float32x2],
            }],
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_particle"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: COLOUR_FORMAT,
                blend: Some(wgpu::BlendState { color: add, alpha: add }),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: false,
            depth_compare: wgpu::CompareFunction::Always,
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState { count: samples, mask: !0, alpha_to_coverage_enabled: false },
        multiview: None,
        cache: None,
    })
}

fn uniform_entry(binding: u32, visibility: wgpu::ShaderStages, dynamic: bool, size: u64) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: dynamic,
            min_binding_size: NonZeroU64::new(size),
        },
        count: None,
    }
}

fn draw_buffer(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, capacity: u64) -> (wgpu::Buffer, wgpu::BindGroup) {
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("draws"),
        size: capacity * DRAW_STRIDE,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("draws"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                buffer: &buffer,
                offset: 0,
                size: NonZeroU64::new(size_of::<DrawUniform>() as u64),
            }),
        }],
    });
    (buffer, group)
}

/// A TXI rebuilt as text from its parsed lines (a texture whose TXI came from a separate .txi),
/// `proceduretype` first so that the controller sees every other line.
pub(crate) fn procedural_text(txi: &tsl_formats::txi::Txi) -> String {
    let mut lines = Vec::new();
    if let Some(p) = txi.get("proceduretype") {
        lines.push(format!("proceduretype {p}"));
    }
    for (k, v) in txi.fields.iter().filter(|(k, _)| k != "proceduretype") {
        lines.push(format!("{k} {v}"));
    }
    for (k, rows) in &txi.lists {
        lines.push(format!("{k} {}", rows.len()));
        for r in rows {
            lines.push(r.iter().map(f32::to_string).collect::<Vec<_>>().join(" "));
        }
    }
    lines.join("\n")
}

/// Mip levels as RGBA8, for upload.
fn rgba_levels(texture: &tsl_formats::texture::Texture, layer: usize) -> Vec<Vec<u8>> {
    (0..texture.levels()).map_while(|level| texture.rgba(layer, level).ok()).collect()
}

/// Levels a texture of this size can have.
fn full_chain(width: u32, height: u32) -> u32 {
    32 - width.max(height).max(1).leading_zeros()
}

impl Gpu {
    /// One drawn frame of the procedural textures: their controllers run, and the pixels they
    /// rebuilt go to their GPU textures' largest level.
    fn step_procedural(&mut self, time: f32) {
        for (name, rgba) in self.procedural.step(time) {
            let Some(texture) = self.procedural_textures.get(&name) else { continue };
            let size = texture.size();
            if rgba.len() < (size.width * size.height * 4) as usize {
                continue;
            }
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                &rgba,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(size.width * 4), rows_per_image: Some(size.height) },
                wgpu::Extent3d { width: size.width, height: size.height, depth_or_array_layers: 1 },
            );
        }
    }

    /// A texture's view on the GPU: frame `frame` of a flipbook, or the cube map.
    fn texture_view(&mut self, texture: &LoadedTexture, frame: usize) -> Arc<wgpu::TextureView> {
        let key = (texture.name.clone(), frame);
        if let Some(view) = self.textures.get(&key) {
            return view.clone();
        }
        let t = &texture.texture;
        let layers: Vec<usize> = if t.cube { (0..6).collect() } else { vec![frame.min(t.layers.len().saturating_sub(1))] };
        let level_data: Vec<Vec<Vec<u8>>> = layers.iter().map(|&l| rgba_levels(t, l)).collect();
        // A texture whose TXI makes a pixel-regenerating controller keeps its largest level only
        // (the controller rebuilds that, src/proc_tex); a flipbook's controller only picks frames.
        let txi_text = t.txi.clone().unwrap_or_else(|| procedural_text(&texture.txi));
        let grid = (texture.txi.number("numx").unwrap_or(1.0) as i32, texture.txi.number("numy").unwrap_or(1.0) as i32);
        let procedural = !t.cube
            && level_data.first().and_then(|l| l.first()).is_some_and(|rgba| self.procedural.add(&texture.name, &txi_text, rgba, t.width, t.height, grid));
        // Keep only the levels every layer has and that form a valid chain.
        let levels = if procedural { 1 } else { level_data.iter().map(Vec::len).min().unwrap_or(0).min(full_chain(t.width, t.height) as usize).max(1) };
        let mut data = Vec::new();
        for layer in &level_data {
            for level in 0..levels {
                match layer.get(level) {
                    Some(bytes) => data.extend_from_slice(bytes),
                    None => {
                        let (w, h) = t.level_dimensions(level);
                        data.extend(std::iter::repeat_n(255u8, (w * h * 4) as usize));
                    }
                }
            }
        }
        let gpu_texture = self.device.create_texture_with_data(
            &self.queue,
            &wgpu::TextureDescriptor {
                label: Some(&texture.name),
                size: wgpu::Extent3d { width: t.width, height: t.height, depth_or_array_layers: layers.len() as u32 },
                mip_level_count: levels as u32,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: COLOUR_FORMAT,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &data,
        );
        if procedural {
            self.procedural_textures.insert(texture.name.to_ascii_lowercase(), gpu_texture.clone());
        }
        let dimension = if t.cube { wgpu::TextureViewDimension::Cube } else { wgpu::TextureViewDimension::D2 };
        let view = Arc::new(gpu_texture.create_view(&wgpu::TextureViewDescriptor { dimension: Some(dimension), ..Default::default() }));
        self.textures.insert(key, view.clone());
        view
    }

    fn material_group(&mut self, scene: &Scene, item: &DrawItem, frame: usize, lightmap_frame: usize) -> Arc<wgpu::BindGroup> {
        let m = &item.material;
        // A hologram creature's part samples Holotex on unit 1: bound in the lightmap's slot.
        let flags = &scene.gob_flags;
        if item.is_object && flags.nv2x && flags.hologram(item.instance) && flags.holotex.is_some() {
            return self.texture_group(m.diffuse_texture.as_ref(), flags.holotex.as_ref(), m.envmap.as_ref(), frame, lightmap_frame);
        }
        self.texture_group(m.diffuse_texture.as_ref(), m.lightmap.as_ref(), m.envmap.as_ref(), frame, 0)
    }

    /// The bind group of a diffuse texture (frame `frame`), lightmap/holotex (frame `lightmap_frame`)
    /// and environment map.
    fn texture_group(
        &mut self,
        diffuse: Option<&Rc<LoadedTexture>>,
        lightmap: Option<&Rc<LoadedTexture>>,
        envmap: Option<&Rc<LoadedTexture>>,
        frame: usize,
        lightmap_frame: usize,
    ) -> Arc<wgpu::BindGroup> {
        let name = |t: Option<&Rc<LoadedTexture>>| t.map_or("-".to_string(), |t| t.name.clone());
        let key = format!("{}#{frame}|{}#{lightmap_frame}|{}", name(diffuse), name(lightmap), name(envmap));
        if let Some(group) = self.material_groups.get(&key) {
            return group.clone();
        }
        let diffuse = diffuse.map(|t| self.texture_view(t, frame));
        let lightmap = lightmap.map(|t| self.texture_view(t, lightmap_frame));
        let env = envmap.map(|t| (t.texture.cube, self.texture_view(t, 0)));
        let (env_cube, env_2d) = match &env {
            Some((true, view)) => (&**view, &self.black),
            Some((false, view)) => (&self.black_cube, &**view),
            None => (&self.black_cube, &self.black),
        };
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(&key),
            layout: &self.material_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(diffuse.as_deref().unwrap_or(&self.white)),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(lightmap.as_deref().unwrap_or(&self.white)),
                },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(env_cube) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(env_2d) },
            ],
        });
        let group = Arc::new(group);
        self.material_groups.insert(key, group.clone());
        group
    }

    /// Uploads the scene's meshes and textures, evicting unreferenced textures, material bind
    /// groups, and procedural controllers from prior modules so VRAM and CPU stay bounded across
    /// full campaign transitions.
    pub fn load_scene(&mut self, scene: &Scene) {
        self.active_scene_key = None;
        self.scene_items_cache.clear();
        self.items.clear();
        if let Some(pbr) = &mut self.redeemed_pbr {
            pbr.clear_instances();
        }
        self.load_new_items(scene);
        self.sweep_unused_textures(scene);
    }

    /// Evicts cached GPU textures, material bind groups, and procedural controllers not referenced
    /// by `scene`.
    fn sweep_unused_textures(&mut self, scene: &Scene) {
        let mut active: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut mark = |t: Option<&Rc<LoadedTexture>>| {
            if let Some(t) = t {
                active.insert(t.name.to_ascii_lowercase());
            }
        };
        for item in &scene.items {
            mark(item.material.diffuse_texture.as_ref());
            mark(item.material.lightmap.as_ref());
            mark(item.material.envmap.as_ref());
        }
        mark(scene.gob_flags.holotex.as_ref());
        for emitter in &scene.emitters {
            mark(emitter.texture.as_ref());
        }
        for light in &scene.lights {
            for flare in &light.flares {
                mark(flare.texture.as_ref());
            }
        }
        self.textures.retain(|(name, _), _| active.contains(&name.to_ascii_lowercase()));
        self.procedural_textures.retain(|name, _| active.contains(name));
        self.procedural.retain(|name| active.contains(name));
        self.material_groups.retain(|key, _| {
            key.split('|').all(|part| {
                let name = part.split('#').next().unwrap_or(part);
                name == "-" || active.contains(&name.to_ascii_lowercase())
            })
        });
    }

    #[cfg(test)]
    pub(crate) fn cached_resource_counts(&self) -> (usize, usize, usize, usize) {
        (self.textures.len(), self.material_groups.len(), self.procedural_textures.len(), self.procedural.len())
    }

    /// Switches to a cached per-view `GpuItem` buffer set identified by `key` in O(1), uploading
    /// meshes only on first sight (or when `scene.items` grows) so multi-view GUI panels like
    /// Galaxy Map never re-upload geometry every frame.
    pub fn load_cached_scene(&mut self, key: u64, scene: &Scene) {
        if self.active_scene_key != Some(key) {
            if let Some(prev) = self.active_scene_key.take() {
                if self.scene_items_cache.len() >= 16 {
                    self.scene_items_cache.clear();
                }
                let prev_items = std::mem::take(&mut self.items);
                self.scene_items_cache.insert(prev, prev_items);
            } else {
                self.items.clear();
            }
            if let Some(cached) = self.scene_items_cache.remove(&key) {
                self.items = cached;
            }
            self.active_scene_key = Some(key);
            if let Some(pbr) = &mut self.redeemed_pbr {
                pbr.clear_instances();
            }
        }
        if self.items.len() > scene.items.len() {
            self.items.clear();
        }
        self.load_new_items(scene);
    }

    /// Opt-in Tier-3 `.glb` PBR character model overrides (`--redeemed-pack` `[models]`).
    /// Leaves `self.redeemed_pbr = None` (100% zero-cost vanilla path) when `overrides` is empty.
    pub fn set_redeemed_models(&mut self, overrides: &HashMap<String, std::path::PathBuf>) {
        if overrides.is_empty() {
            self.redeemed_pbr = None;
            return;
        }
        let pbr = self.redeemed_pbr.get_or_insert_with(|| {
            crate::redeemed_glb::RedeemedPbrGpu::new(
                &self.device,
                &self.queue,
                &self.globals_layout,
                self.samples,
            )
        });
        pbr.load_overrides(&self.device, &self.queue, overrides);
        if !pbr.has_overrides() {
            self.redeemed_pbr = None;
        }
    }

    /// GLRender::InitializeFrameBufferModifications on the reference card (fb_init.rs `viewer_set_up`, the
    /// gate on `frame_buffer`, the ini's Frame Buffer): where the engine calls, the glow's and the frame-buffer
    /// effects' resources (`Glow::new`, `EffectsGpu::new`). Answers, which the frame's glow needs.
    pub fn initialize_frame_buffer_modifications(&mut self, frame_buffer: bool) -> bool {
        let (device, queue, samples) = (&self.device, &self.queue, self.samples);
        let (glow, fx) = (&mut self.glow, &mut self.fx_gpu);
        crate::fb_init::viewer_set_up(frame_buffer, || {
            glow.get_or_insert_with(|| crate::glow::Glow::new(device, queue, samples, Some(DEPTH_FORMAT), COLOUR_FORMAT));
            fx.get_or_insert_with(|| crate::effects::EffectsGpu::new(device, queue, samples, Some(DEPTH_FORMAT), COLOUR_FORMAT));
        })
    }

    /// Uploads the items added to the scene since the last upload (a visual effect's models,
    /// src/vfx.rs).
    pub fn load_new_items(&mut self, scene: &Scene) {
        for (index, item) in scene.items.iter().enumerate().skip(self.items.len()) {
            let g = &item.geometry;
            let vertices: Vec<Vertex> = (0..g.positions.len())
                .map(|i| Vertex { position: g.positions[i], normal: g.normals[i], uv0: g.uv0[i], uv1: g.uv1[i] })
                .collect();
            let (min, max) = g.positions.iter().fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(lo, hi), p| {
                (lo.min(Vec3::from(*p)), hi.max(Vec3::from(*p)))
            });
            let centre = (min + max) * 0.5;
            let radius = (max - min).length() * 0.5;
            let usage = wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST;
            let vertex_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(&item.name),
                contents: bytemuck::cast_slice(&vertices),
                usage,
            });
            let index_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(&item.name),
                contents: bytemuck::cast_slice(&g.indices),
                usage: wgpu::BufferUsages::INDEX,
            });
            let flags = &scene.gob_flags;
            let is_holo = item.is_object && flags.nv2x && flags.hologram(item.instance) && flags.holotex.is_some();
            let bind_groups = if is_holo {
                let holo_frames = flags.holotex.as_ref().map_or(1, |h| h.texture.layers.len().max(1));
                (0..holo_frames).map(|f| self.material_group(scene, item, 0, f)).collect()
            } else {
                let frames = item.material.flipbook.map_or(1, |(_, frames)| frames);
                (0..frames).map(|f| self.material_group(scene, item, f, 0)).collect()
            };
            self.items.push(GpuItem {
                vertex_buffer,
                index_buffer,
                index_count: g.indices.len() as u32,
                bind_groups,
                centre,
                radius,
                vertices: if item.skin.is_some() || item.dangly.is_some() || item.grass.is_some() || scene.is_saber(index) { vertices } else { Vec::new() },
                dangly_version: 0,
                shell_buffer: None,
            });
        }
    }

    /// Draws the scene into `target` (a COLOUR_FORMAT or surface view of `format`).
    pub fn render(&mut self, scene: &Scene, camera: &Camera, options: &Options, target: &wgpu::TextureView, format: wgpu::TextureFormat) {
        self.step_procedural(scene.time);
        if scene.items.len() > self.items.len() {
            self.load_new_items(scene);
        }
        let (width, height) = (options.width.max(1), options.height.max(1));
        let aspect = width as f32 / height as f32;
        let view_proj = camera.projection(aspect) * camera.view();
        let lighting = &scene.lighting;
        let fog_on = lighting.fog_on && options.fog != FogMode::Off;
        let globals = Globals {
            view_proj: view_proj.to_cols_array_2d(),
            camera: camera.position.extend(1.0).to_array(),
            fog_colour: Vec3::from(lighting.fog_colour).extend(1.0).to_array(),
            fog: [lighting.fog_near, lighting.fog_far, if fog_on { 1.0 } else { 0.0 }, 0.0],
            misc: [scene.time, options.gamma, if self.frame_fx.force_sight { 1.0 } else { 0.0 }, 0.0],
        };
        self.queue.write_buffer(&self.globals_buffer, 0, bytemuck::bytes_of(&globals));

        // The particles' quads, in the engine's emitter order.
        let mut particle_vertices: Vec<ParticleVertex> = Vec::new();
        let batches = scene.particle_batches(camera.position, camera.forward(), &mut particle_vertices);
        self.upload_particles(&particle_vertices);
        let particle_groups: Vec<Arc<wgpu::BindGroup>> =
            batches.iter().map(|b| self.texture_group(scene.emitters[b.emitter].texture.as_ref(), None, None, 0, 0)).collect();

        // The draws: each item at its transform (a chunk model at each of its particles).
        let draws: Vec<(usize, Mat4)> = scene
            .items
            .iter()
            .enumerate()
            .flat_map(|(i, item)| scene.draw_transforms(item).into_iter().map(move |t| (i, t)))
            .collect();

        // The creature shadows (section 7), uploaded: the volumes, then the disc.
        let shadow = scene.shadow_for(Some((camera.position, camera.forward(), camera.far)));
        let shadow_counts = shadow.as_ref().map(|s| {
            let volume: &[u8] = bytemuck::cast_slice(&s.volume);
            let disc: &[u8] = bytemuck::cast_slice(&s.disc);
            let bytes = (volume.len() + disc.len()) as u64;
            if self.shadow_vertices.as_ref().is_none_or(|(_, capacity)| *capacity < bytes) {
                let capacity = bytes.next_power_of_two().max(64 * 1024);
                let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("shadows"),
                    size: capacity,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                self.shadow_vertices = Some((buffer, capacity));
            }
            if let Some((buffer, _)) = &self.shadow_vertices {
                self.queue.write_buffer(buffer, 0, volume);
                self.queue.write_buffer(buffer, volume.len() as u64, disc);
            }
            (s.volume.len() as u32, volume.len() as u64, s.disc.len() as u32)
        });
        let white = self.texture_group(None, None, None, 0, 0);

        // The lens flares, two triangles each.
        let flares = scene.flares(camera.position, camera.orientation());
        let flare_groups: Vec<Arc<wgpu::BindGroup>> = flares.iter().map(|f| self.texture_group(f.texture.as_ref(), None, None, 0, 0)).collect();
        if !flares.is_empty() {
            let vertices: Vec<ParticleVertex> = flares.iter().flat_map(|f| [0, 1, 2, 0, 2, 3].map(|k| f.vertices[k])).collect();
            let bytes = std::mem::size_of_val(vertices.as_slice()) as u64;
            if self.flare_vertices.as_ref().is_none_or(|(_, capacity)| *capacity < bytes) {
                let capacity = bytes.next_power_of_two().max(4096);
                let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("flares"),
                    size: capacity,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                self.flare_vertices = Some((buffer, capacity));
            }
            if let Some((buffer, _)) = &self.flare_vertices {
                self.queue.write_buffer(buffer, 0, bytemuck::cast_slice(&vertices));
            }
        }

        let shell_specs: Vec<(usize, Rc<LoadedTexture>, f32, tsl_formats::txi::Blending)> = draws
            .iter()
            .enumerate()
            .filter_map(|(d, &(i, _))| {
                let item = &scene.items[i];
                if !item.is_object || item.grass.is_some() {
                    return None;
                }
                let (texture, bump, blending) = scene.vfx.shell_of(item.instance)?;
                Some((d, texture.clone(), bump, blending))
            })
            .collect();
        let shell_base = draws.len() + batches.len() + 1;
        let count = (shell_base + shell_specs.len()) as u64;
        if count > self.draw_capacity {
            self.draw_capacity = count.next_power_of_two();
            let (buffer, group) = draw_buffer(&self.device, &self.draw_layout, self.draw_capacity);
            self.draw_buffer = buffer;
            self.draw_group = group;
        }
        let uniform_bytes = (count.max(1) * DRAW_STRIDE) as usize;
        let mut uniforms = std::mem::take(&mut self.draw_uniforms);
        uniforms.clear();
        uniforms.resize(uniform_bytes, 0u8);
        // Track which items are actually drawn this frame (skipping hidden/unrendered/culled
        // instances) and which drawn items also need a skinned shell so we skin each at most once.
        let mut drawn_items = vec![false; scene.items.len()];
        for &(i, _) in &draws {
            if let Some(flag) = drawn_items.get_mut(i) {
                *flag = true;
            }
        }
        let mut needs_shell_positions = vec![false; scene.items.len()];
        for &(d, _, _, _) in &shell_specs {
            let i = draws[d].0;
            if scene.items[i].skin.is_some() {
                needs_shell_positions[i] = true;
            }
        }
        let mut skinned_for_shell: HashMap<usize, Vec<[f32; 3]>> = HashMap::new();
        for (index, (item, gpu_item)) in scene.items.iter().zip(&mut self.items).enumerate() {
            if !drawn_items[index] {
                continue;
            }
            if self.redeemed_pbr.as_ref().is_some_and(|p| p.handles_instance(scene, item.instance)) {
                continue;
            }
            if let Some((positions, normals)) = scene.skinned(item) {
                let vertices: Vec<Vertex> = gpu_item
                    .vertices
                    .iter()
                    .zip(positions.iter().zip(normals.iter()))
                    .map(|(base, (&position, &normal))| Vertex { position, normal, ..*base })
                    .collect();
                if !vertices.is_empty() {
                    self.queue.write_buffer(&gpu_item.vertex_buffer, 0, bytemuck::cast_slice(&vertices));
                }
                if needs_shell_positions[index] {
                    skinned_for_shell.insert(index, positions);
                }
            } else if let Some((version, positions)) = scene.dangly_positions(item).filter(|(v, _)| *v != gpu_item.dangly_version) {
                gpu_item.dangly_version = version;
                let vertices: Vec<Vertex> =
                    gpu_item.vertices.iter().zip(positions).map(|(base, p)| Vertex { position: p.to_array(), ..*base }).collect();
                self.queue.write_buffer(&gpu_item.vertex_buffer, 0, bytemuck::cast_slice(&vertices));
            } else if let Some((version, positions)) = scene.grass_positions(index).filter(|(v, _)| *v != gpu_item.dangly_version) {
                // The swaying grass.
                gpu_item.dangly_version = version;
                let vertices: Vec<Vertex> =
                    gpu_item.vertices.iter().zip(positions).map(|(base, p)| Vertex { position: p.to_array(), ..*base }).collect();
                self.queue.write_buffer(&gpu_item.vertex_buffer, 0, bytemuck::cast_slice(&vertices));
            } else if let Some((version, blade)) = scene.saber_vertices(index).filter(|(v, _)| *v != gpu_item.dangly_version) {
                // A lightsaber's blade and trail this frame (src/saber.rs).
                gpu_item.dangly_version = version;
                let vertices: Vec<Vertex> =
                    gpu_item.vertices.iter().zip(blade).map(|(base, (p, uv))| Vertex { position: *p, uv0: *uv, uv1: *uv, ..*base }).collect();
                self.queue.write_buffer(&gpu_item.vertex_buffer, 0, bytemuck::cast_slice(&vertices));
            }
        }
        // The engine's order (src/room_gob.rs): background, the static parts by texture group
        // grass, then the Gobs by, each Gob's parts depth first.
        let keys = scene.draw_keys(&draws, camera.position);
        let mut order: Vec<(u8, u8, f32, usize)> = Vec::with_capacity(draws.len());
        let mut blends: Vec<Option<crate::fragment_view::BlendFunc>> = vec![None; draws.len()];
        let frame_lights = scene.frame_lights();
        for (d, &(i, transform)) in draws.iter().enumerate() {
            let item = &scene.items[i];
            let gpu_item = &self.items[i];
            let centre = transform.transform_point3(gpu_item.centre);
            let (uniform, fragment) = draw_uniform(scene, &frame_lights, item, transform, centre, gpu_item.radius.max(0.5), options, camera.position, self.frame_fx.force_sight);
            uniforms[d * DRAW_STRIDE as usize..][..size_of::<DrawUniform>()].copy_from_slice(bytemuck::bytes_of(&uniform));
            blends[d] = fragment.blend;
            if item.grass.is_some() && (uniform.diffuse[3] <= 0.0 || !scene.grass_enabled) {
                continue;
            }
            // A hologram part draws nothing for (part_draw.rs `hologram`).
            if fragment.hidden {
                continue;
            }
            // Opt-in Tier-3 `.glb` PBR override replaces this instance's 2004 `.mdl` draw items.
            if self.redeemed_pbr.as_ref().is_some_and(|p| p.handles_instance(scene, item.instance)) {
                continue;
            }
            order.push((keys[d].0, keys[d].1, 0.0, d));
        }
        if let Some(pbr) = &mut self.redeemed_pbr {
            pbr.prepare_frame(&self.device, &self.queue, scene, options);
        }
        for (b, batch) in batches.iter().enumerate() {
            let e = &scene.emitters[batch.emitter];
            let blend = if batch.additive { ParticleBlend::Lighten } else { e.emitter.def.blend };
            let fogged = e.fogged && options.fog != FogMode::Off && !batch.additive;
            let alpha_ref = if blend == ParticleBlend::PunchThrough { scene.alpha_test } else { 0.0 };
            let mut uniform = DrawUniform::zeroed();
            uniform.model = Mat4::IDENTITY.to_cols_array_2d();
            uniform.params = [0.0, 0.0, alpha_ref, 0.0];
            uniform.extra = [0.0, 0.0, if fogged { 1.0 } else { 0.0 }, 0.0];
            let slot = draws.len() + b;
            uniforms[slot * DRAW_STRIDE as usize..][..size_of::<DrawUniform>()].copy_from_slice(bytemuck::bytes_of(&uniform));
        }
        let shadow_slot = draws.len() + batches.len();
        {
            let mut uniform = DrawUniform::zeroed();
            uniform.model = Mat4::IDENTITY.to_cols_array_2d();
            uniforms[shadow_slot * DRAW_STRIDE as usize..][..size_of::<DrawUniform>()].copy_from_slice(bytemuck::bytes_of(&uniform));
        }
        // The shells' vertices, uniforms and textures: the vertex program skins each
        // vertex and moves it by env[12].x along its skinned normal; result.color = env[12].w
        // = 1 (white, no lighting); the fog coordinate is the eye distance (the part's fog
        // state stays); texcoord 0 as the mesh's. The shell material's texture is bound and
        // its blend array having two entries, Material::SetBlendingMode(1) sets the TXI's blend.
        // In Force sight DrawBumpedOutShellVP calls before its RenderFlat: the flat
        // highlight or grey program on the shell texture, with its blend (skin_blur.rs `shell_fragment`).
        type ShellDraw = (usize, Arc<wgpu::BindGroup>, tsl_formats::txi::Blending, Option<crate::fragment_view::BlendFunc>);
        let mut shell_at: Vec<Option<ShellDraw>> = vec![None; draws.len()];
        for (k, (d, texture, bump, blending)) in shell_specs.iter().enumerate() {
            let (i, transform) = draws[*d];
            let item = &scene.items[i];
            let positions = if let Some(skinned) = skinned_for_shell.get(&i) {
                scene.shell_positions_from_skinned(item, skinned, *bump)
            } else {
                scene.shell_positions(item, *bump)
            };
            let Some(positions) = positions else { continue };
            let gpu_item = &mut self.items[i];
            let g = &item.geometry;
            // Rigid-body Gobs (doors like Peragus `PrisonRoomDr`, droids, helmets, weapons:
            // `item.skin.is_none() && item.is_object`) discard `gpu_item.vertices` on upload AND
            // typically have empty `g.uv1` (no lightmap). Construct shell vertices across ALL
            // `positions` using `.get(vi)` fallbacks so `VFX_DUR_HOLD` (`fx_tex_04`) force fields
            // on doors and energy shields on droids always render cleanly!
            let vertices: Vec<Vertex> = if !gpu_item.vertices.is_empty() {
                gpu_item.vertices.iter().zip(&positions).map(|(base, p)| Vertex { position: *p, ..*base }).collect()
            } else {
                let n = positions.len();
                (0..n)
                    .map(|vi| Vertex {
                        position: positions[vi],
                        normal: g.normals.get(vi).copied().unwrap_or([0.0, 0.0, 1.0]),
                        uv0: g.uv0.get(vi).copied().unwrap_or([0.0, 0.0]),
                        uv1: g.uv1.get(vi).copied().unwrap_or([0.0, 0.0]),
                    })
                    .collect()
            };
            if vertices.is_empty() || vertices.len() < g.positions.len() || gpu_item.index_count == 0 {
                continue;
            }
            let bytes: &[u8] = bytemuck::cast_slice(&vertices);
            if gpu_item.shell_buffer.as_ref().is_none_or(|b| b.size() < bytes.len() as u64) {
                gpu_item.shell_buffer = Some(self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("shell"),
                    size: bytes.len() as u64,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }));
            }
            if let Some(buffer) = &gpu_item.shell_buffer {
                self.queue.write_buffer(buffer, 0, bytes);
            }
            let fogged = item.affected_by_fog && options.fog != FogMode::Off;
            let (blend, alpha_ref) = match blending {
                tsl_formats::txi::Blending::Normal => (0.0, 0.0),
                tsl_formats::txi::Blending::Additive => (1.0, 0.0),
                tsl_formats::txi::Blending::PunchThrough => (2.0, scene.alpha_test),
            };
            let sight = if item.is_object { scene.gob_flags.sight(item.instance) } else { None };
            let fragment = crate::skin_blur::shell_fragment(sight, self.frame_fx.force_sight, (scene.time.max(0.0) * 1000.0) as u32, scene.gob_flags.nv2x);
            // A blend the draw sets in place of the material's leaves the alpha alone (as draw_uniform).
            let blend = if fragment.blend.is_some() { 0.0 } else { blend };
            let mut uniform = DrawUniform::zeroed();
            uniform.model = transform.to_cols_array_2d();
            uniform.diffuse = [0.0, 0.0, 0.0, 1.0];
            uniform.emissive = [1.0, 1.0, 1.0, 1.0];
            uniform.params = [0.0, 0.0, alpha_ref, 0.0];
            uniform.extra = [0.0, 0.0, if fogged { 1.0 } else { 0.0 }, blend];
            uniform.program = [fragment.code as f32, 0.0, 0.0, 0.0];
            uniform.c1 = fragment.c1;
            uniform.c7 = fragment.c7;
            let slot = shell_base + k;
            uniforms[slot * DRAW_STRIDE as usize..][..size_of::<DrawUniform>()].copy_from_slice(bytemuck::bytes_of(&uniform));
            // The texture's "proceduretype cycle" frames, as the materials' flipbooks run.
            // Lazily-loaded VFX shell textures (e.g. `fx_tex_04` on Peragus `PrisonRoomDr`) may not
            // have been present at `load_scene`, so fall back to TXI `fps * scene.time` cleanly!
            let frames = texture.texture.layers.len();
            let frame = if !texture.texture.cube && frames > 1 {
                if let Some(f) = self.procedural.frame(&texture.name) {
                    f % frames
                } else {
                    let fps = texture.txi.number("fps").filter(|f| f.is_finite() && *f > 0.0).unwrap_or(12.0);
                    ((scene.time.max(0.0) * fps).floor() as usize) % frames
                }
            } else {
                0
            };
            let group = self.texture_group(Some(texture), None, None, frame, 0);
            shell_at[*d] = Some((slot, group, *blending, fragment.blend));
        }
        self.queue.write_buffer(&self.draw_buffer, 0, &uniforms);
        self.draw_uniforms = uniforms;
        order.sort_by(|a, b| keys[a.3].cmp(&keys[b.3]));

        if !self.post_pipelines.contains_key(&format) {
            let module = self.post_shader.take().expect("post shader");
            self.post_pipeline(format, &module);
            self.post_shader = Some(module);
        }
        if self.targets.as_ref().is_none_or(|t| t.size != (width, height)) {
            self.targets = Some(Targets::new(&self.device, width, height, self.samples, &self.post_layout, &self.post_sampler, &self.post_params));
        }
        let targets = self.targets.as_ref().expect("render targets");
        let (colour_view, resolved_view, depth_view) = (&targets.colour, targets.resolved.as_ref(), &targets.depth);

        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("frame") });
        // "Soft Shadows" (soft_shadows.rs, soft_shadows_gpu.rs): when the shadow pass runs, the scene pass ends where the
        // shadows go, the volumes and the disc (ONE, ZERO) draw
        // into the cleared target, blur follows, and the second half of the scene pass starts with the
        // saved frame drawn back and the blur over it.
        let soft = options.soft_shadows && shadow_counts.is_some();
        let split = if soft { order.iter().position(|&(stage, group, _, _)| stage > 1 || (stage == 1 && group == 1)).unwrap_or(order.len()) } else { order.len() };
        let segments: &[(usize, usize, bool)] = if soft { &[(0, split, false), (split, order.len(), true)] } else { &[(0, order.len(), true)] };
        let sentinel = (u8::MAX, 0, 0.0, usize::MAX);
        let mut shadows_drawn = shadow_counts.is_none();
        let mut pbr_drawn = self.redeemed_pbr.is_none();
        let mut particles_drawn = false;
        for (segment, &(first, end, last)) in segments.iter().enumerate() {
            if segment == 1 {
                let soft_gpu = self.soft.get_or_insert_with(|| crate::soft_shadows_gpu::SoftShadowsGpu::new(&self.device, self.samples, Some(DEPTH_FORMAT), COLOUR_FORMAT));
                // : the frame saved, the colour buffer cleared to (0, 0, 0, 0).
                soft_gpu.save(&self.device, &mut encoder, &targets.frame, (width, height));
                {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("soft shadows: the shadow alone"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: colour_view,
                            resolve_target: resolved_view,
                            ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
                        })],
                        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                            view: depth_view,
                            depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }),
                            stencil_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }),
                        }),
                        timestamp_writes: None,
                        occlusion_query_set: None,
                    });
                    pass.set_bind_group(0, &self.globals_group, &[]);
                    if let (Some((volume, disc_offset, disc)), Some((buffer, _))) = (shadow_counts, &self.shadow_vertices) {
                        pass.set_pipeline(&self.shadow_volume_pipeline);
                        pass.set_stencil_reference(0);
                        pass.set_vertex_buffer(0, buffer.slice(..disc_offset.max(4)));
                        pass.draw(0..volume, 0..1);
                        if disc > 0 {
                            pass.set_pipeline(&self.soft_disc_pipeline);
                            pass.set_stencil_reference(crate::shadows::STENCIL_SHADOWED);
                            pass.set_bind_group(1, &self.draw_group, &[(shadow_slot as u64 * DRAW_STRIDE) as u32]);
                            pass.set_bind_group(2, &*white, &[]);
                            pass.set_vertex_buffer(0, buffer.slice(disc_offset..));
                            pass.draw(0..disc, 0..1);
                        }
                    }
                }
                // : the image into the 512 x 512 target and blurred.
                soft_gpu.prepare(&self.device, &self.queue, &mut encoder, &targets.frame, (width, height));
                shadows_drawn = true;
            }
            let [r, g, b] = options.clear;
            let load = if segment == 0 { wgpu::LoadOp::Clear(wgpu::Color { r: r as f64, g: g as f64, b: b as f64, a: 1.0 }) } else { wgpu::LoadOp::Load };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: colour_view,
                    resolve_target: resolved_view,
                    ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: if segment == 0 { wgpu::LoadOp::Clear(1.0) } else { wgpu::LoadOp::Load },
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: Some(wgpu::Operations {
                        load: if segment == 0 { wgpu::LoadOp::Clear(crate::shadows::STENCIL_CLEAR) } else { wgpu::LoadOp::Load },
                        store: wgpu::StoreOp::Store,
                    }),
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            if segment == 1
                && let Some(soft_gpu) = self.soft.as_ref()
            {
                // The saved frame back (ONE, ZERO), the blur over it (SRC_ALPHA, ONE_MINUS_SRC_ALPHA).
                soft_gpu.composite(&mut pass);
            }
            pass.set_bind_group(0, &self.globals_group, &[]);
            for &(stage, group, _, d) in order[first..end].iter().chain(std::iter::once(&sentinel).filter(|_| last)) {
                // The shadows go in once the static parts are down.
                if !shadows_drawn && (stage > 1 || (stage == 1 && group == 1)) {
                    shadows_drawn = true;
                    if let (Some((volume, disc_offset, disc)), Some((buffer, _))) = (shadow_counts, &self.shadow_vertices) {
                        pass.set_pipeline(&self.shadow_volume_pipeline);
                        pass.set_stencil_reference(0);
                        pass.set_vertex_buffer(0, buffer.slice(..disc_offset.max(4)));
                        pass.draw(0..volume, 0..1);
                        if disc > 0 {
                            pass.set_pipeline(&self.shadow_disc_pipeline);
                            pass.set_stencil_reference(crate::shadows::STENCIL_SHADOWED);
                            pass.set_bind_group(1, &self.draw_group, &[(shadow_slot as u64 * DRAW_STRIDE) as u32]);
                            pass.set_bind_group(2, &*white, &[]);
                            pass.set_vertex_buffer(0, buffer.slice(disc_offset..));
                            pass.draw(0..disc, 0..1);
                        }
                    }
                }
                // Opt-in Tier-3 `.glb` PBR characters draw with full depth-write right before
                // particles and lightsaber blades (zero-cost no-op in vanilla mode).
                if !pbr_drawn && stage >= crate::room_gob::SABER_STAGE {
                    pbr_drawn = true;
                    if let Some(pbr) = &self.redeemed_pbr {
                        pbr.draw(&mut pass, &self.globals_group);
                    }
                }
                // Particles once the Gobs are down
                // before the saber list.
                if !particles_drawn && stage >= crate::room_gob::SABER_STAGE {
                    particles_drawn = true;
                    if let (Some((vertex_buffer, _)), Some((index_buffer, _))) = (&self.particle_vertices, &self.quad_indices)
                        && !batches.is_empty()
                    {
                        pass.set_vertex_buffer(0, vertex_buffer.slice(..));
                        pass.set_index_buffer(index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                        for (b, batch) in batches.iter().enumerate() {
                            let def = &scene.emitters[batch.emitter].emitter.def;
                            let blend = if batch.additive { ParticleBlend::Lighten } else { def.blend };
                            pass.set_pipeline(&self.particle_pipelines[&(blend, def.two_sided)]);
                            pass.set_bind_group(1, &self.draw_group, &[((draws.len() + b) as u64 * DRAW_STRIDE) as u32]);
                            pass.set_bind_group(2, &*particle_groups[b], &[]);
                            let quads = batch.count / 4;
                            pass.draw_indexed(0..quads * 6, (batch.first) as i32, 0..1);
                        }
                    }
                }
                if d == usize::MAX {
                    break;
                }
                let i = draws[d].0;
                let item = &scene.items[i];
                let gpu_item = &self.items[i];
                // Lightsaber models carry 2 Lightsaber nodes + 2 companion additive crossed planes per
                // blade (`plane240/241`, `plane245/246`, `plane270/272/274/276`): render ALL additive
                // blade planes two-sided so no blade end thins or drops out from oblique camera angles!
                let two_sided = item.material.two_sided
                    || (item.material.blending == Blend::Additive && scene.is_saber_instance(item.instance));
                use crate::fragment_view::BlendFunc;
                let kind = match (blends[d], item.material.blending) {
                    (Some(BlendFunc::OneOneMinusSrcAlpha), _) => PipelineKind::Highlight,
                    (Some(BlendFunc::OneSrcAlpha), _) => PipelineKind::Hologram,
                    (Some(BlendFunc::SrcAlphaOne), _) => PipelineKind::HologramSight,
                    (Some(BlendFunc::SrcAlphaOneMinusSrcAlpha), _) if two_sided => PipelineKind::NormalTwoSided,
                    (Some(BlendFunc::SrcAlphaOneMinusSrcAlpha), _) => PipelineKind::Normal,
                    (None, blending) => match blending {
                    _ if item.grass.is_some() => PipelineKind::NormalTwoSided,
                    Blend::Additive if two_sided => PipelineKind::AdditiveTwoSided,
                    Blend::Additive => PipelineKind::Additive,
                    Blend::PunchThrough | Blend::Opaque => PipelineKind::PunchThrough,
                    Blend::Normal if stage == 0 => PipelineKind::NormalNoDepthWrite,
                    Blend::Normal if two_sided => PipelineKind::NormalTwoSided,
                    Blend::Normal => PipelineKind::Normal,
                    },
                };
                pass.set_pipeline(&self.pipelines[&kind]);
                pass.set_bind_group(1, &self.draw_group, &[(d as u64 * DRAW_STRIDE) as u32]);
                // CycleTIDTextureController's frame (src/proc_tex/cycle.rs), stepped per drawn frame:
                // holograms cycle Holotex (unit 1, 4 frames @ 15 fps); other flipbooks cycle diffuse.
                let frame = if matches!(blends[d], Some(BlendFunc::OneSrcAlpha | BlendFunc::SrcAlphaOne)) {
                    scene.gob_flags.holotex.as_ref().map_or(0, |h| {
                        let frames = h.texture.layers.len().max(1);
                        self.procedural.frame(&h.name).unwrap_or(0) % frames
                    })
                } else {
                    match (item.material.flipbook, item.material.diffuse_texture.as_ref()) {
                        (Some((_, frames)), Some(t)) if frames > 0 => self.procedural.frame(&t.name).unwrap_or(0) % frames,
                        _ => 0,
                    }
                };
                let Some(bind_group) = gpu_item.bind_groups.get(frame).or_else(|| gpu_item.bind_groups.last()) else {
                    continue;
                };
                pass.set_bind_group(2, &**bind_group, &[]);
                pass.set_vertex_buffer(0, gpu_item.vertex_buffer.slice(..));
                pass.set_index_buffer(gpu_item.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..gpu_item.index_count, 0, 0..1);
                // Its bumped-out shell, right after it (PartSkin::Draw).
                if let (Some((slot, group, blending, sight_blend)), Some(buffer)) = (&shell_at[d], &gpu_item.shell_buffer) {
                    let kind = match (sight_blend, blending) {
                        (Some(BlendFunc::OneOneMinusSrcAlpha), _) => PipelineKind::Highlight,
                        (Some(BlendFunc::SrcAlphaOneMinusSrcAlpha), _) if two_sided => PipelineKind::NormalTwoSided,
                        (Some(BlendFunc::OneSrcAlpha), _) => PipelineKind::Hologram,
                        (Some(BlendFunc::SrcAlphaOne), _) => PipelineKind::HologramSight,
                        (Some(BlendFunc::SrcAlphaOneMinusSrcAlpha), _) => PipelineKind::Normal,
                        (None, blending) => match blending {
                        tsl_formats::txi::Blending::Additive if two_sided => PipelineKind::AdditiveTwoSided,
                        tsl_formats::txi::Blending::Additive => PipelineKind::Additive,
                        tsl_formats::txi::Blending::PunchThrough => PipelineKind::PunchThrough,
                        tsl_formats::txi::Blending::Normal if two_sided => PipelineKind::NormalTwoSided,
                        tsl_formats::txi::Blending::Normal => PipelineKind::Normal,
                        },
                    };
                    pass.set_pipeline(&self.pipelines[&kind]);
                    pass.set_bind_group(1, &self.draw_group, &[(*slot as u64 * DRAW_STRIDE) as u32]);
                    pass.set_bind_group(2, &**group, &[]);
                    pass.set_vertex_buffer(0, buffer.slice(..));
                    pass.draw_indexed(0..gpu_item.index_count, 0, 0..1);
                }
            }
        }
        // The frame-buffer glow, then the lens flares
        // : the glow reads the frame as the particles left it.
        let source = resolved_view.unwrap_or(colour_view);
        // The other frame-buffer effects (src/effects.rs), in order: a frame with only
        // the glow (or nothing) takes the plain path below, unchanged.
        use crate::effects::{FrameEffects, FrameTarget, Pass, PassInputs};
        self.frame_fx.frame_buffer = options.glow;
        let fx_plan = self.frame_fx.dispatch(FrameEffects::scene_mask(self.fx_mask.is_some() as i32), self.fx_images.noise.is_some());
        let fx_post = self.frame_fx.post_flare(crate::effects::bits::SCENE);
        let fancy = fx_plan.iter().any(|p| !matches!(p, Pass::Glow));
        if fancy || fx_post.is_some() {
            let fx = self.fx_gpu.get_or_insert_with(|| crate::effects::EffectsGpu::new(&self.device, &self.queue, self.samples, Some(DEPTH_FORMAT), COLOUR_FORMAT));
            if self.fx_images_dirty {
                fx.set_images(&self.device, &self.queue, &self.fx_images);
                fx.set_mask(&self.device, &self.queue, self.fx_mask.as_ref());
                self.fx_images_dirty = false;
            }
            if fx_plan.iter().any(|p| matches!(p, Pass::ScanNoise { .. })) || matches!(fx_post, Some(Pass::ScanNoise { .. })) {
                fx.step_noise(&self.queue, scene.time);
            }
            if fx_plan.iter().any(|p| matches!(p, Pass::Clairvoyance | Pass::Fury | Pass::Distortion)) {
                fx.step_distortion(&self.queue, scene.time);
                fx.step_overlays(scene.time);
            }
            fx.begin_frame();
        }
        let fx_inputs = PassInputs { blur_factor: self.frame_fx.blur_factor, rows: self.frame_fx.matrix_rows(), fury: self.frame_fx.fury };
        let fx_target = FrameTarget { texture: &targets.frame, colour: colour_view, resolve: resolved_view, depth: Some(depth_view), size: (width, height) };
        if fancy {
            for &pass in &fx_plan {
                if pass == Pass::Glow {
                    let glow = self.glow.get_or_insert_with(|| crate::glow::Glow::new(&self.device, &self.queue, self.samples, Some(DEPTH_FORMAT), COLOUR_FORMAT));
                    glow.prepare(&self.device, &self.queue, &mut encoder, source, (width, height));
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("glow"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: colour_view,
                            resolve_target: resolved_view,
                            ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                        })],
                        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                            view: depth_view,
                            depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }),
                            stencil_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }),
                        }),
                        timestamp_writes: None,
                        occlusion_query_set: None,
                    });
                    glow.composite(&mut pass);
                } else if let Some(fx) = self.fx_gpu.as_mut() {
                    fx.pass(&self.device, &self.queue, &mut encoder, &fx_target, pass, &fx_inputs);
                }
            }
            if let (Some((buffer, _)), false) = (&self.flare_vertices, flares.is_empty()) {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("flares"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: colour_view,
                        resolve_target: resolved_view,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: depth_view,
                        depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }),
                        stencil_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }),
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                pass.set_bind_group(0, &self.globals_group, &[]);
                pass.set_pipeline(&self.flare_pipeline);
                pass.set_bind_group(1, &self.draw_group, &[(shadow_slot as u64 * DRAW_STRIDE) as u32]);
                pass.set_vertex_buffer(0, buffer.slice(..));
                for (k, group) in flare_groups.iter().enumerate() {
                    pass.set_bind_group(2, &**group, &[]);
                    pass.draw(k as u32 * 6..k as u32 * 6 + 6, 0..1);
                }
            }
        }
        if !fancy && options.glow {
            let glow = self.glow.get_or_insert_with(|| crate::glow::Glow::new(&self.device, &self.queue, self.samples, Some(DEPTH_FORMAT), COLOUR_FORMAT));
            glow.prepare(&self.device, &self.queue, &mut encoder, source, (width, height));
        }
        if !fancy && (options.glow || !flares.is_empty()) {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("glow and flares"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: colour_view,
                    resolve_target: resolved_view,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth_view,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }),
                    stencil_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }),
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            if let (true, Some(glow)) = (options.glow, &self.glow) {
                glow.composite(&mut pass);
            }
            if let (Some((buffer, _)), false) = (&self.flare_vertices, flares.is_empty()) {
                pass.set_bind_group(0, &self.globals_group, &[]);
                pass.set_pipeline(&self.flare_pipeline);
                pass.set_bind_group(1, &self.draw_group, &[(shadow_slot as u64 * DRAW_STRIDE) as u32]);
                pass.set_vertex_buffer(0, buffer.slice(..));
                for (k, group) in flare_groups.iter().enumerate() {
                    pass.set_bind_group(2, &**group, &[]);
                    pass.draw(k as u32 * 6..k as u32 * 6 + 6, 0..1);
                }
            }
        }
        // The colour matrix goes after the flares.
        if let (Some(pass), Some(fx)) = (fx_post, self.fx_gpu.as_mut()) {
            fx.pass(&self.device, &self.queue, &mut encoder, &fx_target, pass, &fx_inputs);
        }
        // The brightness pass into the target.
        self.queue.write_buffer(&self.post_params, 0, bytemuck::cast_slice(&[options.gamma, 0.0, 0.0, 0.0]));
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("post"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.post_pipelines[&format]);
            pass.set_bind_group(0, &targets.post_group, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit([encoder.finish()]);
    }

    /// The frame-buffer effects' state (src/effects.rs): the viewer's triggers set it
    /// (`--effect`, the Force speed event, EnableVideoEffect).
    pub fn frame_effects_mut(&mut self) -> &mut crate::effects::FrameEffects {
        &mut self.frame_fx
    }

    /// Hands over the images the effects read (filmnoisetex, distortiontex, fx_Clair01, fx_Fury0n).
    pub fn set_effect_images(&mut self, images: crate::effects::EffectImages) {
        self.fx_images = images;
        self.fx_images_dirty = true;
    }

    /// The distortion's stencil: an RGBA8 image the frame's size (top row first) whose red is 255
    /// where the Gobs of the distortion list were drawn. With one, the scene mask gains 0x20.
    pub fn set_distortion_mask(&mut self, mask: Option<crate::effects::Image>) {
        self.fx_mask = mask;
        self.fx_images_dirty = true;
    }

    /// Renders `earlier` cameras' frames first (their frames discarded; the effects' memory, the
    /// motion blur's store, carries on from frame to frame as in the game), then the screenshot.
    pub fn screenshot_after(&mut self, scene: &Scene, earlier: &[Camera], camera: &Camera, options: &Options, path: &Path) -> Result<(), String> {
        for c in earlier {
            self.render_rgba(scene, c, options, &mut |_, _, _, _| {})?;
        }
        self.screenshot(scene, camera, options, path)
    }

    /// Writes the frame's particle vertices, growing the vertex buffer and the shared quad
    /// index list (0 1 2 0 2 3 per quad) as needed.
    fn upload_particles(&mut self, vertices: &[ParticleVertex]) {
        if vertices.is_empty() {
            return;
        }
        let bytes = std::mem::size_of_val(vertices) as u64;
        if self.particle_vertices.as_ref().is_none_or(|(_, capacity)| *capacity < bytes) {
            let capacity = bytes.next_power_of_two().max(64 * 1024);
            let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("particles"),
                size: capacity,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.particle_vertices = Some((buffer, capacity));
        }
        let quads = (vertices.len() / 4) as u32;
        if self.quad_indices.as_ref().is_none_or(|(_, have)| *have < quads) {
            let have = quads.next_power_of_two().max(1024);
            let indices: Vec<u32> = (0..have).flat_map(|q| [0, 1, 2, 0, 2, 3].map(|k| k + q * 4)).collect();
            let buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("quads"),
                contents: bytemuck::cast_slice(&indices),
                usage: wgpu::BufferUsages::INDEX,
            });
            self.quad_indices = Some((buffer, have));
        }
        if let Some((buffer, _)) = &self.particle_vertices {
            self.queue.write_buffer(buffer, 0, bytemuck::cast_slice(vertices));
        }
    }

    /// Renders `frames` frames offscreen (animating from the scene's time) and returns the
    /// average milliseconds per frame, GPU work included.
    pub fn bench(&mut self, scene: &mut Scene, camera: &Camera, options: &Options, frames: u32) -> f64 {
        let (width, height) = (options.width.max(1), options.height.max(1));
        let target = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("bench"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: COLOUR_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        let start = std::time::Instant::now();
        let t0 = scene.time;
        for i in 0..frames {
            scene.update(t0 + i as f32 / 60.0);
            self.render(scene, camera, options, &view, COLOUR_FORMAT);
            let _ = self.device.poll(wgpu::PollType::Wait);
        }
        start.elapsed().as_secs_f64() * 1000.0 / frames.max(1) as f64
    }

    /// Renders offscreen and writes a PNG.
    pub fn screenshot(&mut self, scene: &Scene, camera: &Camera, options: &Options, path: &Path) -> Result<(), String> {
        self.screenshot_overlaid(scene, camera, options, path, &mut |_, _, _, _| {})
    }

    /// Renders offscreen, lets `overlay` draw over the frame (the GUI), and writes a PNG.
    pub fn screenshot_overlaid(&mut self, scene: &Scene, camera: &Camera, options: &Options, path: &Path, overlay: crate::overlay::OverlayPass<'_>) -> Result<(), String> {
        let pixels = self.render_rgba(scene, camera, options, overlay)?;
        write_png(path, options.width.max(1), options.height.max(1), &pixels)
    }

    /// Renders offscreen, lets `overlay` draw over the frame, and reads the frame back: RGBA
    /// rows, top first, opaque (a GUI's 3D view drawn into a texture, gui_chargen.rs).
    pub fn render_rgba(&mut self, scene: &Scene, camera: &Camera, options: &Options, overlay: crate::overlay::OverlayPass<'_>) -> Result<Vec<u8>, String> {
        let (width, height) = (options.width.max(1), options.height.max(1));
        let row = (width * 4).div_ceil(256) * 256;
        let need_new = self
            .offscreen_readback
            .as_ref()
            .is_none_or(|rb| rb.width != width || rb.height != height);
        if need_new {
            let target = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("screenshot"),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: COLOUR_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let view = target.create_view(&Default::default());
            let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("readback"),
                size: (row * height) as u64,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            self.offscreen_readback = Some(OffscreenReadback { width, height, row, target, view, buffer });
        }
        let rb = self.offscreen_readback.take().unwrap();
        self.render(scene, camera, options, &rb.view, COLOUR_FORMAT);
        overlay(&self.device, &self.queue, &rb.view, (width, height));
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture: &rb.target, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo {
                buffer: &rb.buffer,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(rb.row), rows_per_image: Some(height) },
            },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
        self.queue.submit([encoder.finish()]);
        let slice = rb.buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        let poll_res = self.device.poll(wgpu::PollType::Wait).map_err(|e| format!("GPU poll: {e}"));
        let result = match poll_res {
            Ok(_) => {
                let mapped = slice.get_mapped_range();
                let mut pixels = Vec::with_capacity((width * height * 4) as usize);
                for y in 0..height as usize {
                    pixels.extend_from_slice(&mapped[y * rb.row as usize..][..(width * 4) as usize]);
                }
                drop(mapped);
                rb.buffer.unmap();
                for px in pixels.as_chunks_mut::<4>().0 {
                    px[3] = 255;
                }
                Ok(pixels)
            }
            Err(e) => Err(e),
        };
        self.offscreen_readback = Some(rb);
        result
    }
}

pub fn write_png(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(rgba).map_err(|e| e.to_string())
}

/// Whether skins take RenderSkinnedVP's fragment state (`TSL_SKIN_VP=0`: not, for comparing).
fn skin_vp_on() -> bool {
    thread_local! {
        static ON: bool = std::env::var("TSL_SKIN_VP").map_or(true, |v| v != "0");
    }
    ON.with(|on| *on)
}

/// The draw's uniforms: transform, material colours, lights.
#[allow(clippy::too_many_arguments)]
fn draw_uniform<'a>(scene: &'a Scene, frame_lights: &crate::scene::FrameLights<'a>, item: &DrawItem, transform: Mat4, centre: Vec3, radius: f32, options: &Options, camera: Vec3, force_sight: bool) -> (DrawUniform, crate::fragment_view::Fragment) {
    let m = &item.material;
    let lighting = &scene.lighting;
    // A part with a Gob: DynamicPartCalculateMaterial shifts its diffuse and alpha by
    // the Gob's colour shift and adds the Gob's illumination (gob_material.rs; Gob::Gob's values
    // change nothing).
    let (mut diffuse, mut self_illum, mut gob_alpha) = (m.diffuse.to_array(), m.self_illum.to_array(), m.alpha);
    if item.is_object
        && item.grass.is_none()
        && let Some(inst) = scene.instances.get(item.instance)
        && !inst.gob.material.is_plain()
    {
        inst.gob.material.apply(inst.model.classification & 8 != 0, &mut diffuse, &mut self_illum, &mut gob_alpha);
    }
    // env[93]: self-illumination, plus material ambient * the scene's dynamic ambient for
    // parts that belong to a Gob.
    let mut emissive = Vec3::from(self_illum);
    if item.is_object {
        emissive += m.ambient * Vec3::from(lighting.dyn_ambient);
    }
    let lights = scene.lights_for_cached(frame_lights, item, centre, radius);
    let mut gpu_lights = [GpuLight::zeroed(); MAX_LIGHTS];
    for (slot, (light, colour)) in lights.iter().enumerate() {
        let r = light.radius.max(1e-3);
        let colour = colour.extend(1.0).to_array();
        gpu_lights[slot] = GpuLight {
            position: light.position.extend(9.0 / (2.0 * r * r)).to_array(),
            ambient: if light.ambient_only { colour } else { [0.0; 4] },
            diffuse: if light.ambient_only { [0.0; 4] } else { colour },
        };
    }
    let env_mode = match &m.envmap {
        Some(t) if t.texture.cube => 1.0,
        Some(_) => 2.0,
        None => 0.0,
    };
    let alpha_ref = if item.grass.is_some() {
        crate::grass::ALPHA_TEST
    } else if m.blending == Blend::PunchThrough {
        scene.alpha_test
    } else if m.blending == Blend::Opaque || m.envmap.is_some() {
        -1.0
    } else {
        0.0
    };
    // Grass: the cell's distance fade is the material diffuse alpha.
    let alpha = match item.grass {
        Some((centre, radius)) => crate::grass::fade(camera, centre, radius),
        None => gob_alpha,
    };
    // ProceduralAnimateHierarchy's steps (src/uv_anim.rs).
    let uv = m.uv_scroll.map_or([0.0, 0.0], |s| s.offset_at(scene.time));
    // A Gob's tint binds a fragment program (RenderFlatVP's mode 0x4e, RenderEnvironmentMapped's
    // 0x4f, src/tweak.rs); path 6 is the Opaque blend (scene.rs material).
    let tint = match item.tweak {
        Some(t) => (
            t,
            crate::tweak::TintMode::for_draw(m.water_alpha, m.lightmap.is_some(), m.envmap.is_some(), m.blending == Blend::Opaque && m.water_alpha >= 1.0),
        ),
        None => (Vec3::ZERO, crate::tweak::TintMode::None),
    };
    let fogged = item.affected_by_fog
        && match options.fog {
            FogMode::Game => true,
            FogMode::Off => false,
            // The old reading (an enabled fragment program replaces fixed-function fog), kept for
            // comparison: lightmapped, environment-mapped and tinted parts go unfogged.
            FogMode::FlatOnly => m.lightmap.is_none() && m.envmap.is_none() && tint.1 == crate::tweak::TintMode::None,
        };
    // The fragment program the draw function binds, Force sight's or the
    // hologram's, with their constants and blend (src/fragment_view.rs).
    use crate::fragment_view::{DrawFunction, FragmentInputs};
    let hide_in_holograms = scene.instances.get(item.instance).and_then(|i| i.model.nodes.get(item.node)).and_then(|n| n.mesh()).is_some_and(|mesh| mesh.hide_in_holograms);
    let mut fragment = crate::fragment_view::fragment(&FragmentInputs {
        function: DrawFunction::for_material(tint.1, m.lightmap.is_some(), m.envmap.is_some(), m.blending == Blend::Opaque && m.water_alpha >= 1.0),
        tint: tint.1,
        tint_colour: tint.0.to_array(),
        sight: if item.is_object { scene.gob_flags.sight(item.instance) } else { None },
        force_sight,
        time: (scene.time.max(0.0) * 1000.0) as u32,
        hologram: item.is_object && scene.gob_flags.hologram(item.instance),
        nv2x: scene.gob_flags.nv2x,
        hide_in_holograms,
    });
    // A skin on an NV2x-level card is RenderSkinnedVP's (src/skin_vp.rs): outside Force sight and holograms, the
    // plain skin in a fogged scene binds mode 3 and the environment-mapped one 0x14 (RenderEnvironmentMapped(r, 1, 1)
    // on the reference), each fogging by hand: GL_FOG off, the scene's fog colour as env[1], the program's fog factor.
    // TSL_SKIN_VP=0 draws them as tri-mesh parts (the draw before, for comparing).
    let mut skin_fog = None;
    if item.skin.is_some() && scene.gob_flags.nv2x && !force_sight && !fragment.hologram && skin_vp_on() {
        let fog_on = lighting.fog_on && options.fog != FogMode::Off;
        let reference = crate::skin_vp::reference_fragment(m.envmap.as_ref().map(|t| t.texture.cube), fog_on, lighting.fog_near, lighting.fog_far);
        if let Some(mode) = reference.mode {
            let mut inputs = crate::arb_dispatch::ArbInputs::default();
            for (k, p) in inputs.programs.0.iter_mut().enumerate() {
                *p = crate::arb_dispatch::PROGRAM_BASE + 4 * k as u32;
            }
            let state = crate::arb_dispatch::mode_state(mode, [0; 4], &inputs, &[]);
            fragment.code = crate::arb_dispatch::wgsl_code(state.program.filter(|&p| p != 0));
            fragment.c1 = Vec3::from(lighting.fog_colour).extend(1.0).to_array();
        }
        skin_fog = reference.fog;
    }
    // Vanilla fp_holo / fp_holo_sight (ARB_fragment_program) has no ARB_fog_linear option and is unfogged.
    let fogged = fogged && skin_fog.is_none() && !fragment.hologram;
    let blend = match m.blending {
        // A blend the draw sets in place of the material's leaves the alpha alone.
        _ if fragment.blend.is_some() => 0.0,
        Blend::Normal => 0.0,
        Blend::Additive => 1.0,
        Blend::PunchThrough | Blend::Opaque => 2.0,
    };
    let (trauma_vec, wounds_arr) = if item.is_object
        && item.grass.is_none()
        && let Some(inst) = scene.instances.get(item.instance)
        && (!inst.trauma.is_zero() || inst.severed_limb.is_some())
    {
        let mut wounds = inst.trauma.wounds;
        if inst.trauma.is_head < 0.5
            && let Some(sev) = inst.severed_limb.as_ref()
            && let Some(ms) = inst.model_space.get(sev.stump_bone)
        {
            let p = ms.w_axis.truncate();
            wounds[0] = [p.x, p.y, p.z, -0.18];
        }
        (
            [inst.trauma.blood, inst.trauma.bruise, inst.trauma.burn, inst.trauma.is_head],
            wounds,
        )
    } else {
        ([0.0; 4], [[0.0; 4]; 4])
    };
    let uniform = DrawUniform {
        model: transform.to_cols_array_2d(),
        diffuse: Vec3::from(diffuse).extend(alpha).to_array(),
        ambient: m.ambient.extend(1.0).to_array(),
        emissive: emissive.extend(1.0).to_array(),
        params: [if m.lightmap.is_some() { 1.0 } else { 0.0 }, env_mode, alpha_ref, lights.len() as f32],
        extra: [uv[0], uv[1], if fogged { 1.0 } else { 0.0 }, blend],
        tint: tint.0.extend(tint.1.code()).to_array(),
        lights: gpu_lights,
        // y: the skin's fog by hand (skin_fog), z and w its GL fog start and end.
        program: match skin_fog {
            Some((start, end)) => [fragment.code as f32, 1.0, start, end],
            None => [fragment.code as f32, 0.0, 0.0, 0.0],
        },
        c1: fragment.c1,
        c7: fragment.c7,
        trauma: trauma_vec,
        wounds: wounds_arr,
    };
    (uniform, fragment)
}
