//! The wgpu side: textures and meshes uploaded once, per-draw uniforms written each frame,
//! the passes drawn in the engine's order, and the brightness pass. Renders into a window's
//! surface or, for screenshots, into an offscreen texture read back to PNG.

#[path = "telos_surface.rs"]
pub mod telos_surface;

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

/// 6-plane Gribb-Hartmann view/orthographic frustum in world space for wgpu depth `[0, 1]`.
/// Each plane `(nx, ny, nz, d)` is unit-normal inward-pointing (`n · p + d >= 0` inside).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Frustum {
    planes: [glam::Vec4; 6],
}

impl Frustum {
    /// Extracts the 6 normalized inward-pointing clip planes from a wgpu `proj * view` matrix
    /// (`x, y in [-w, +w]`, `z in [0, +w]`).
    pub(crate) fn from_view_proj(vp: Mat4) -> Self {
        let r0 = vp.row(0);
        let r1 = vp.row(1);
        let r2 = vp.row(2);
        let r3 = vp.row(3);
        let raw = [
            r3 + r0, // left
            r3 - r0, // right
            r3 + r1, // bottom
            r3 - r1, // top
            r2,      // near (z >= 0)
            r3 - r2, // far  (z <= w)
        ];
        let mut planes = [glam::Vec4::ZERO; 6];
        for (dst, p) in planes.iter_mut().zip(raw) {
            let len = p.truncate().length();
            *dst = if len > 1e-12 && len.is_finite() { p / len } else { glam::Vec4::new(0.0, 0.0, 0.0, 1.0) };
        }
        Self { planes }
    }

    /// Returns `true` if the world-space sphere `(centre, radius)` intersects or lies inside the frustum.
    #[inline]
    pub(crate) fn intersects_sphere(&self, centre: Vec3, radius: f32) -> bool {
        let neg_r = -radius.max(0.0);
        for p in &self.planes {
            if p.x * centre.x + p.y * centre.y + p.z * centre.z + p.w < neg_r {
                return false;
            }
        }
        true
    }

    /// Transforms a local AABB `(local_min, local_max)` by `transform` into a conservative
    /// world-space bounding sphere `(centre, radius)` plus exact tight world `(min_z, max_z)`.
    #[inline]
    pub(crate) fn transform_bounds_sphere(
        transform: Mat4,
        local_min: Vec3,
        local_max: Vec3,
        pad: f32,
    ) -> (Vec3, f32, f32, f32) {
        let local_c = (local_min + local_max) * 0.5;
        let local_e = (local_max - local_min) * 0.5;
        let world_c = transform.transform_point3(local_c);
        let sx = transform.x_axis.truncate().length();
        let sy = transform.y_axis.truncate().length();
        let sz = transform.z_axis.truncate().length();
        let max_s = sx.max(sy).max(sz).max(1e-4);
        let world_r = local_e.length() * max_s + pad;
        let cz = world_c.z;
        let ez = transform.x_axis.z.abs() * local_e.x
            + transform.y_axis.z.abs() * local_e.y
            + transform.z_axis.z.abs() * local_e.z;
        (world_c, world_r, cz - ez - pad, cz + ez + pad)
    }
}

/// Whether per-frame CPU/GPU profiling (`PR_PROFILE_FRAME=1`) is enabled (cached once, zero cost when off).
#[inline]
pub(crate) fn profile_frame_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("PR_PROFILE_FRAME").is_ok_and(|v| v != "0" && !v.is_empty()))
}

#[derive(Default)]
struct FrameProfile {
    frames: u32,
    prep_ms: f64,
    skin_ms: f64,
    uniform_ms: f64,
    pbr_prep_ms: f64,
    upload_ms: f64,
    enc_shadow_ms: f64,
    enc_scene_ms: f64,
    enc_post_ms: f64,
    submit_ms: f64,
    vanilla_draws: usize,
    vanilla_tris: usize,
    vanilla_shadow_draws: usize,
    vanilla_shadow_tris: usize,
    pbr_skin_ms: f64,
    pbr_lights_ms: f64,
}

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
    sun_view_proj: [[f32; 4]; 4],
    sun_dir: [f32; 4],
    sun_colour: [f32; 4],
    hemi_sky: [f32; 4],
    hemi_ground: [f32; 4],
}

pub(crate) const GLOBALS_BYTE_SIZE: usize = size_of::<Globals>();
const _: () = assert!(size_of::<Globals>() == 256);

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
    /// x = is_env_non_character (0/1), y = uv_pulse_hz, z = neon_emissive_boost, w = receive_sun_shadow (0/1).
    sun_flags: [f32; 4],
    /// Telos Polar Plateau (`261tel`) real-time snow accumulation: `[accum_01, class_code, feet_z, frost_rim]`.
    polar_snow: [f32; 4],
}

#[cfg(test)]
pub(crate) const DRAW_UNIFORM_BYTE_SIZE: usize = size_of::<DrawUniform>();
const _: () = assert!(size_of::<DrawUniform>() as u64 <= DRAW_STRIDE);

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct Vertex {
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
    /// Two-sided alpha-blended translucent geometry without depth writes (exterior Chaos storm curtains).
    NormalNoDepthWriteTwoSided,
    /// SRC_ALPHA, ONE without depth writes.
    Additive,
    /// ONE, ZERO with the alpha test.
    PunchThrough,
    /// PunchThrough / Opaque with culling off (thin warship fins/panels with `two_sided: true`).
    PunchThroughTwoSided,
    /// Normal with culling off (grass).
    NormalTwoSided,
    /// Additive with culling off (lightsaber blades).
    AdditiveTwoSided,
    /// ONE, ONE_MINUS_SRC_ALPHA with depth writes: Force sight's highlighted Gob.
    Highlight,
    /// Depth-only pre-pass (`ColorWrites::empty()`, depth_write = true) for hologram creatures so
    /// interior meshes (inner mouth/collar/cheek/back-of-head) never self-overdraw through the face.
    HologramDepthPrepass,
    /// ONE, SRC_ALPHA without depth writes (runs after `HologramDepthPrepass`): the hologram.
    Hologram,
    /// SRC_ALPHA, ONE without depth writes (runs after `HologramDepthPrepass`): hologram in Force sight.
    HologramSight,
}

struct GpuItem {
    vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    index_count: u32,
    /// One per flipbook frame (usually one).
    bind_groups: Vec<Arc<wgpu::BindGroup>>,
    /// Local bounding sphere and AABB (for frustum, shadow-box, and interior ceiling-clip culling).
    centre: Vec3,
    radius: f32,
    local_min: Vec3,
    local_max: Vec3,
    /// Untransformed vertices, kept for skinned and dangly items.
    vertices: Vec<Vertex>,
    /// The dangly version the vertex buffer holds.
    dangly_version: u32,
    /// Fast FNV-1a pose hash of the last CPU-skinned vertex upload so frozen/corpse/paused/high-FPS
    /// unchanged poses skip `skin_vertices_raw` + `write_buffer` completely (`0` = unskinned).
    last_skin_hash: u64,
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
    mesh_shader: wgpu::ShaderModule,
    mesh_layout: wgpu::PipelineLayout,
    shadow_volume_layout: wgpu::PipelineLayout,
    pipelines: HashMap<PipelineKind, wgpu::RenderPipeline>,
    /// Particles by blend and two-sidedness (culling off), compiled on demand in parallel.
    particle_pipelines: HashMap<(ParticleBlend, bool), wgpu::RenderPipeline>,
    /// The frame's particle vertices and the shared quad indices, grown as needed.
    particle_vertices: Option<(wgpu::Buffer, u64)>,
    quad_indices: Option<(wgpu::Buffer, u32)>,
    /// The creature shadows: the volumes into the stencil, the disc where it says shadow.
    shadow_volume_pipeline: Option<wgpu::RenderPipeline>,
    shadow_disc_pipeline: Option<wgpu::RenderPipeline>,
    /// The disc with soft shadows on: blend ONE, ZERO.
    soft_disc_pipeline: Option<wgpu::RenderPipeline>,
    /// The soft shadows' targets and passes, made the first time a frame wants them.
    soft: Option<crate::soft_shadows_gpu::SoftShadowsGpu>,
    shadow_vertices: Option<(wgpu::Buffer, u64)>,
    /// Lens flares: ONE, ONE without the depth test (compiled on demand when a scene has flares).
    flare_pipeline: Option<wgpu::RenderPipeline>,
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
    /// GPU textures registered for dynamic per-frame RGBA upload (`pr_dyn_*`, e.g. photoreal bridge panorama).
    dynamic_textures: HashMap<String, (wgpu::Texture, u64)>,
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
    pub(crate) redeemed_pbr: Option<crate::redeemed_glb::RedeemedPbrGpu>,
    /// Full available override catalog (lowercase resref -> `.glb` path) retained across runtime
    /// spawns so dynamically spawned placeables/NPCs (e.g. `pr_dist_rift` spawned after
    /// `Scene::build`) lazily mount on first sight without slowing startup!
    redeemed_available_overrides: HashMap<String, std::path::PathBuf>,
    redeemed_checked_instances: usize,
    redeemed_checked_gen: u64,
    /// Directional planetary sunlight shadow map (`2048x2048` `Depth32Float`) & Pass 0 pipelines.
    sun_shadow: crate::sun_shadow::SunShadowGpu,
    /// Dedicated Telos IV Surface (`231tel`/`233tel`) ocean water, seabed caustics & tri-planar PBR cliffs.
    /// Lazily initialized only when entering `231tel`/`233tel` (zero overhead on every other module).
    telos_surface: Option<telos_surface::TelosSurfaceGpu>,
    /// Per-frame reusable scratch marking instances replaced by `RedeemedPbrGpu`.
    pbr_handled_scratch: Vec<bool>,
    /// Per-frame reusable scratch buffers eliminating ~12 heap allocations per `Gpu::render`.
    draws_scratch: Vec<(usize, Mat4)>,
    top_culled_scratch: Vec<[Option<bool>; 2]>,
    item_to_draw_slot_scratch: Vec<Option<usize>>,
    raw_sun_casters_scratch: Vec<(usize, Option<usize>, bool, bool)>,
    drawn_items_scratch: Vec<bool>,
    main_drawn_scratch: Vec<bool>,
    needs_shell_positions_scratch: Vec<bool>,
    inst_pose_hash_scratch: Vec<Option<u64>>,
    order_scratch: Vec<(u8, u8, f32, usize)>,
    blends_scratch: Vec<Option<crate::fragment_view::BlendFunc>>,
    particle_vertices_scratch: Vec<ParticleVertex>,
    /// Per-frame reusable scratch for skinned/dangly/grass/saber CPU vertex upload.
    skin_vertex_scratch: Vec<Vertex>,
    /// Per-frame reusable scratch for zero-allocation `ExeSkin::skin_into` CPU skinning.
    skin_scratch: crate::skin::SkinScratch,
    /// Monotonic render frame counter used to stagger off-screen shadow-only skin updates cleanly.
    render_frame_counter: u64,
    /// Always-populated zero-allocation telemetry snapshot from the latest `Gpu::render`.
    last_telemetry: crate::perf_telemetry::GpuFrameTelemetry,
    frame_dynamic_pbr_mounts: u16,
    frame_pso_compiles: u16,
    frame_texture_uploads: u16,
    profile: FrameProfile,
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
        Self::new_with_startup_prewarm(instance, surface, samples, false, false).await
    }

    /// Initializes the GPU device and compiles ONLY the core baseline pipelines (`Normal`,
    /// `PunchThrough`, `NormalNoDepthWrite`, `SunShadowGpu`, `post_pipeline`) in parallel across
    /// CPU cores — optionally pre-warming `Glow` and `RedeemedPbrGpu` in the exact same parallel
    /// scope when launched on a background thread overlapped with CPU `Area::load` + `Scene::build`.
    /// Rare mesh/particle/shadow/flare pipelines compile lazily in parallel on first scene use.
    pub async fn new_with_startup_prewarm(
        instance: &wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
        samples: u32,
        prewarm_glow: bool,
        prewarm_pbr: bool,
    ) -> Result<Gpu, String> {
        let timing = crate::planetary_lighting::log_load_timing();
        let t_gpu_start = timing.then(std::time::Instant::now);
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
        let t_after_dev = t_gpu_start.map(|t| t.elapsed());
        let device_lost = Arc::new(AtomicBool::new(false));
        install_device_guards(&device, device_lost.clone());

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mesh"),
            // The ARB fragment combiner functions (`arb_modes.wgsl`), polar snow helpers (`skin_vp.wgsl`),
            // and the main mesh/particle draws (`shader.wgsl`).
            source: wgpu::ShaderSource::Wgsl(
                concat!(
                    include_str!("arb_modes.wgsl"),
                    "\n",
                    include_str!("skin_vp.wgsl"),
                    "\n",
                    include_str!("shader.wgsl")
                )
                .into(),
            ),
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
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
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

        let mesh_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mesh"),
            bind_group_layouts: &[&globals_layout, &draw_layout, &material_layout],
            push_constant_ranges: &[],
        });
        let shadow_volume_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("shadow volumes"),
            bind_group_layouts: &[&globals_layout],
            push_constant_ranges: &[],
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

        let mut prewarmed_pbr = prewarm_pbr.then(|| {
            let mut p = crate::redeemed_glb::RedeemedPbrGpu::new(&device, &queue, &globals_layout, samples);
            p.bind_shadow_globals(&device, &globals_buffer, &sampler);
            p
        });

        // Compile all common scene pipelines in ONE single parallel wave using a bounded worker
        // pool so FXC threads never oversubscribe CPU cores alongside concurrent `Scene::build`.
        // Includes `Highlight`, `PunchThroughTwoSided`, and stencil shadow pipelines that
        // `prewarm_scene_pipelines` would otherwise compile synchronously during `load_scene`
        // (eliminating ~1.4-1.5s from first `Gpu::load_scene`!).
        let core_kinds = [
            PipelineKind::Normal,
            PipelineKind::PunchThrough,
            PipelineKind::PunchThroughTwoSided,
            PipelineKind::NormalNoDepthWrite,
            PipelineKind::NormalNoDepthWriteTwoSided,
            PipelineKind::NormalTwoSided,
            PipelineKind::Additive,
            PipelineKind::AdditiveTwoSided,
            PipelineKind::Highlight,
            PipelineKind::Hologram,
            PipelineKind::HologramDepthPrepass,
        ];
        let core_particles = [
            (ParticleBlend::Normal, false),
            (ParticleBlend::Normal, true),
            (ParticleBlend::Lighten, false),
            (ParticleBlend::Lighten, true),
        ];

        enum StartupJob {
            Mesh(PipelineKind),
            Particle(ParticleBlend, bool),
            ShadowVolume,
            ShadowDisc,
            SoftDisc,
            Flare,
            SunShadow,
            Post,
            Glow,
        }
        enum StartupDone {
            Mesh(PipelineKind, wgpu::RenderPipeline),
            Particle((ParticleBlend, bool), wgpu::RenderPipeline),
            ShadowVolume(wgpu::RenderPipeline),
            ShadowDisc(wgpu::RenderPipeline),
            SoftDisc(wgpu::RenderPipeline),
            Flare(wgpu::RenderPipeline),
            SunShadow(crate::sun_shadow::SunShadowGpu),
            Post(wgpu::RenderPipeline),
            Glow(crate::glow::Glow),
        }

        // Order heaviest `fs_main` jobs FIRST so they start immediately on dedicated cores.
        let mut startup_jobs: Vec<StartupJob> = Vec::with_capacity(core_kinds.len() + core_particles.len() + 7);
        for k in core_kinds {
            startup_jobs.push(StartupJob::Mesh(k));
        }
        if prewarm_glow {
            startup_jobs.push(StartupJob::Glow);
        }
        startup_jobs.push(StartupJob::SunShadow);
        startup_jobs.push(StartupJob::ShadowVolume);
        startup_jobs.push(StartupJob::ShadowDisc);
        startup_jobs.push(StartupJob::SoftDisc);
        for (b, ts) in core_particles {
            startup_jobs.push(StartupJob::Particle(b, ts));
        }
        startup_jobs.push(StartupJob::Flare);
        startup_jobs.push(StartupJob::Post);

        let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
        let pool_workers = (cores / 2).clamp(4, 12).min(startup_jobs.len()).max(1);
        let next_job = std::sync::atomic::AtomicUsize::new(0);

        let done_items: Vec<StartupDone> = std::thread::scope(|s| {
            let h_pbr = prewarmed_pbr.as_mut().map(|pbr| {
                let device = &device;
                s.spawn(move || pbr.prewarm_startup(device))
            });
            let handles: Vec<_> = (0..pool_workers)
                .map(|_| {
                    let startup_jobs = &startup_jobs;
                    let next_job = &next_job;
                    let device = &device;
                    let queue = &queue;
                    let mesh_layout = &mesh_layout;
                    let sv_layout = &shadow_volume_layout;
                    let shader = &shader;
                    let post_layout = &post_layout;
                    let post_shader = &post_shader;
                    let globals_buffer = &globals_buffer;
                    let sampler = &sampler;
                    let draw_layout = &draw_layout;
                    let material_layout = &material_layout;
                    s.spawn(move || {
                        let mut local = Vec::new();
                        loop {
                            let idx = next_job.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            if idx >= startup_jobs.len() {
                                break;
                            }
                            let res = match startup_jobs[idx] {
                                StartupJob::Mesh(k) => {
                                    StartupDone::Mesh(k, build_mesh_pipeline(device, mesh_layout, shader, samples, k))
                                }
                                StartupJob::Particle(b, ts) => StartupDone::Particle(
                                    (b, ts),
                                    build_particle_pipeline(device, mesh_layout, shader, samples, b, ts),
                                ),
                                StartupJob::ShadowVolume => StartupDone::ShadowVolume(
                                    build_shadow_volume_pipeline(device, sv_layout, shader, samples),
                                ),
                                StartupJob::ShadowDisc => StartupDone::ShadowDisc(
                                    build_shadow_disc_pipeline(
                                        device,
                                        mesh_layout,
                                        shader,
                                        samples,
                                        wgpu::BlendState::ALPHA_BLENDING,
                                    ),
                                ),
                                StartupJob::SoftDisc => StartupDone::SoftDisc(
                                    build_shadow_disc_pipeline(
                                        device,
                                        mesh_layout,
                                        shader,
                                        samples,
                                        wgpu::BlendState::REPLACE,
                                    ),
                                ),
                                StartupJob::Flare => StartupDone::Flare(flare_pipeline(device, mesh_layout, shader, samples)),
                                StartupJob::SunShadow => {
                                    let vl = mesh_vertex_layout();
                                    StartupDone::SunShadow(crate::sun_shadow::SunShadowGpu::new(
                                        device,
                                        shader,
                                        globals_buffer,
                                        sampler,
                                        draw_layout,
                                        material_layout,
                                        &vl,
                                        size_of::<Globals>() as u64,
                                    ))
                                }
                                StartupJob::Post => {
                                    StartupDone::Post(build_post_pipeline(device, post_layout, post_shader, COLOUR_FORMAT))
                                }
                                StartupJob::Glow => StartupDone::Glow(crate::glow::Glow::new(
                                    device,
                                    queue,
                                    samples,
                                    Some(DEPTH_FORMAT),
                                    COLOUR_FORMAT,
                                )),
                            };
                            local.push(res);
                        }
                        local
                    })
                })
                .collect();

            let mut all = Vec::with_capacity(startup_jobs.len());
            for h in handles {
                all.extend(h.join().expect("gpu startup pipeline worker"));
            }
            if let Some(h) = h_pbr {
                h.join().expect("pbr prewarm thread");
            }
            all
        });

        let mut pipelines = HashMap::with_capacity(11);
        let mut particle_pipelines = HashMap::with_capacity(6);
        let mut shadow_volume_pipeline = None;
        let mut shadow_disc_pipeline = None;
        let mut soft_disc_pipeline = None;
        let mut flare_pipeline_opt = None;
        let mut sun_shadow_opt = None;
        let mut post_colour_opt = None;
        let mut glow = None;
        for item in done_items {
            match item {
                StartupDone::Mesh(k, p) => {
                    pipelines.insert(k, p);
                }
                StartupDone::Particle(k, p) => {
                    particle_pipelines.insert(k, p);
                }
                StartupDone::ShadowVolume(p) => shadow_volume_pipeline = Some(p),
                StartupDone::ShadowDisc(p) => shadow_disc_pipeline = Some(p),
                StartupDone::SoftDisc(p) => soft_disc_pipeline = Some(p),
                StartupDone::Flare(p) => flare_pipeline_opt = Some(p),
                StartupDone::SunShadow(ss) => sun_shadow_opt = Some(ss),
                StartupDone::Post(p) => post_colour_opt = Some(p),
                StartupDone::Glow(g) => glow = Some(g),
            }
        }
        let flare_pipeline = flare_pipeline_opt.expect("flare pipeline built");
        let sun_shadow = sun_shadow_opt.expect("sun shadow built");
        let post_colour = post_colour_opt.expect("post pipeline built");
        if let (Some(t0), Some(tdev)) = (t_gpu_start, t_after_dev) {
            let total = t0.elapsed();
            eprintln!(
                "[load-timing] Gpu::new(glow={prewarm_glow} pbr={prewarm_pbr}): dev={:.1}ms pipes={:.1}ms total={:.1}ms",
                tdev.as_secs_f64() * 1000.0,
                (total - tdev).as_secs_f64() * 1000.0,
                total.as_secs_f64() * 1000.0,
            );
        }

        let globals_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("globals"),
            layout: &globals_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: globals_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&sun_shadow.view) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&sun_shadow.sampler) },
            ],
        });

        let mut post_pipelines = HashMap::new();
        post_pipelines.insert(COLOUR_FORMAT, post_colour);

        let gpu = Gpu {
            device,
            queue,
            adapter_info,
            adapter,
            device_lost,
            mesh_shader: shader,
            mesh_layout,
            shadow_volume_layout,
            pipelines,
            particle_pipelines,
            particle_vertices: None,
            shadow_volume_pipeline,
            shadow_disc_pipeline,
            soft_disc_pipeline,
            soft: None,
            shadow_vertices: None,
            flare_pipeline: Some(flare_pipeline),
            flare_vertices: None,
            quad_indices: None,
            post_pipelines,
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
            dynamic_textures: HashMap::new(),
            material_groups: HashMap::new(),
            items: Vec::new(),
            scene_items_cache: HashMap::new(),
            active_scene_key: None,
            offscreen_readback: None,
            samples,
            post_shader: Some(post_shader),
            targets: None,
            glow,
            frame_fx: Default::default(),
            fx_gpu: None,
            fx_images: Default::default(),
            fx_images_dirty: false,
            fx_mask: None,
            redeemed_pbr: prewarmed_pbr,
            redeemed_available_overrides: HashMap::new(),
            redeemed_checked_instances: 0,
            redeemed_checked_gen: 0,
            sun_shadow,
            telos_surface: None,
            pbr_handled_scratch: Vec::new(),
            draws_scratch: Vec::new(),
            top_culled_scratch: Vec::new(),
            item_to_draw_slot_scratch: Vec::new(),
            raw_sun_casters_scratch: Vec::new(),
            drawn_items_scratch: Vec::new(),
            main_drawn_scratch: Vec::new(),
            needs_shell_positions_scratch: Vec::new(),
            inst_pose_hash_scratch: Vec::new(),
            order_scratch: Vec::new(),
            blends_scratch: Vec::new(),
            particle_vertices_scratch: Vec::new(),
            skin_vertex_scratch: Vec::new(),
            skin_scratch: crate::skin::SkinScratch::default(),
            render_frame_counter: 0,
            last_telemetry: crate::perf_telemetry::GpuFrameTelemetry::default(),
            frame_dynamic_pbr_mounts: 0,
            frame_pso_compiles: 0,
            frame_texture_uploads: 0,
            profile: FrameProfile::default(),
        };
        Ok(gpu)
    }
}

fn mesh_vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    const ATTRS: &[wgpu::VertexAttribute] = &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Float32x2];
    wgpu::VertexBufferLayout {
        array_stride: size_of::<Vertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: ATTRS,
    }
}

fn build_mesh_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    samples: u32,
    kind: PipelineKind,
) -> wgpu::RenderPipeline {
    let gl_blend = |src: wgpu::BlendFactor, dst: wgpu::BlendFactor| {
        let c = wgpu::BlendComponent { src_factor: src, dst_factor: dst, operation: wgpu::BlendOperation::Add };
        wgpu::BlendState { color: c, alpha: c }
    };
    let (blend, depth_write, write_mask) = match kind {
        PipelineKind::Highlight => (Some(gl_blend(wgpu::BlendFactor::One, wgpu::BlendFactor::OneMinusSrcAlpha)), true, wgpu::ColorWrites::ALL),
        PipelineKind::HologramDepthPrepass => (None, true, wgpu::ColorWrites::empty()),
        PipelineKind::Hologram => (Some(gl_blend(wgpu::BlendFactor::One, wgpu::BlendFactor::SrcAlpha)), false, wgpu::ColorWrites::ALL),
        PipelineKind::HologramSight => (Some(gl_blend(wgpu::BlendFactor::SrcAlpha, wgpu::BlendFactor::One)), false, wgpu::ColorWrites::ALL),
        PipelineKind::Normal | PipelineKind::NormalTwoSided => (Some(wgpu::BlendState::ALPHA_BLENDING), true, wgpu::ColorWrites::ALL),
        PipelineKind::NormalNoDepthWrite | PipelineKind::NormalNoDepthWriteTwoSided => {
            (Some(wgpu::BlendState::ALPHA_BLENDING), false, wgpu::ColorWrites::ALL)
        }
        PipelineKind::Additive | PipelineKind::AdditiveTwoSided => (
            Some(wgpu::BlendState {
                color: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::SrcAlpha,
                    dst_factor: wgpu::BlendFactor::One,
                    operation: wgpu::BlendOperation::Add,
                },
                alpha: wgpu::BlendComponent::OVER,
            }),
            false,
            wgpu::ColorWrites::ALL,
        ),
        PipelineKind::PunchThrough | PipelineKind::PunchThroughTwoSided => (Some(wgpu::BlendState::REPLACE), true, wgpu::ColorWrites::ALL),
    };
    let vertex_layout = mesh_vertex_layout();
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("mesh"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: std::slice::from_ref(&vertex_layout),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: COLOUR_FORMAT,
                blend,
                write_mask,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: if matches!(
                kind,
                PipelineKind::NormalTwoSided
                    | PipelineKind::NormalNoDepthWriteTwoSided
                    | PipelineKind::AdditiveTwoSided
                    | PipelineKind::PunchThroughTwoSided
            ) {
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
    })
}

fn build_post_pipeline(
    device: &wgpu::Device,
    post_layout: &wgpu::BindGroupLayout,
    module: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("post"),
        bind_group_layouts: &[post_layout],
        push_constant_ranges: &[],
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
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
    })
}

// The post shader module is kept for building pipelines for other output formats.
impl Gpu {
    fn post_pipeline(&mut self, format: wgpu::TextureFormat, module: &wgpu::ShaderModule) {
        if self.post_pipelines.contains_key(&format) {
            return;
        }
        let pipeline = build_post_pipeline(&self.device, &self.post_layout, module, format);
        self.post_pipelines.insert(format, pipeline);
    }

    /// Compiles any missing mesh / particle / stencil-shadow / flare pipelines concurrently.
    /// Returns the number of newly compiled pipelines.
    fn ensure_pipelines_batch(
        &mut self,
        mesh_kinds: &[PipelineKind],
        particle_keys: &[(ParticleBlend, bool)],
        need_shadow_vol: bool,
        need_shadow_disc: bool,
        need_soft_disc: bool,
        need_flare: bool,
    ) -> usize {
        let mut miss_mesh: Vec<PipelineKind> = Vec::new();
        for &k in mesh_kinds {
            if !self.pipelines.contains_key(&k) && !miss_mesh.contains(&k) {
                miss_mesh.push(k);
            }
        }
        let mut miss_part: Vec<(ParticleBlend, bool)> = Vec::new();
        for &k in particle_keys {
            if !self.particle_pipelines.contains_key(&k) && !miss_part.contains(&k) {
                miss_part.push(k);
            }
        }
        let miss_sv = need_shadow_vol && self.shadow_volume_pipeline.is_none();
        let miss_sd = need_shadow_disc && self.shadow_disc_pipeline.is_none();
        let miss_sfd = need_soft_disc && self.soft_disc_pipeline.is_none();
        let miss_fl = need_flare && self.flare_pipeline.is_none();

        let total = miss_mesh.len() + miss_part.len() + usize::from(miss_sv) + usize::from(miss_sd) + usize::from(miss_sfd) + usize::from(miss_fl);
        if total == 0 {
            return 0;
        }

        let device = &self.device;
        let mesh_layout = &self.mesh_layout;
        let sv_layout = &self.shadow_volume_layout;
        let shader = &self.mesh_shader;
        let samples = self.samples;

        let (built_mesh, built_part, sv, sd, sfd, fl) = std::thread::scope(|s| {
            let mh: Vec<_> = miss_mesh
                .iter()
                .map(|&k| s.spawn(move || (k, build_mesh_pipeline(device, mesh_layout, shader, samples, k))))
                .collect();
            let ph: Vec<_> = miss_part
                .iter()
                .map(|&(b, ts)| s.spawn(move || ((b, ts), build_particle_pipeline(device, mesh_layout, shader, samples, b, ts))))
                .collect();
            let sv_h = miss_sv.then(|| s.spawn(|| build_shadow_volume_pipeline(device, sv_layout, shader, samples)));
            let sd_h = miss_sd.then(|| s.spawn(|| build_shadow_disc_pipeline(device, mesh_layout, shader, samples, wgpu::BlendState::ALPHA_BLENDING)));
            let sfd_h = miss_sfd.then(|| s.spawn(|| build_shadow_disc_pipeline(device, mesh_layout, shader, samples, wgpu::BlendState::REPLACE)));
            let fl_h = miss_fl.then(|| s.spawn(|| flare_pipeline(device, mesh_layout, shader, samples)));

            (
                mh.into_iter().map(|h| h.join().expect("mesh pipe")).collect::<Vec<_>>(),
                ph.into_iter().map(|h| h.join().expect("particle pipe")).collect::<Vec<_>>(),
                sv_h.map(|h| h.join().expect("shadow vol pipe")),
                sd_h.map(|h| h.join().expect("shadow disc pipe")),
                sfd_h.map(|h| h.join().expect("soft disc pipe")),
                fl_h.map(|h| h.join().expect("flare pipe")),
            )
        });
        for (k, p) in built_mesh {
            self.pipelines.insert(k, p);
        }
        for (k, p) in built_part {
            self.particle_pipelines.insert(k, p);
        }
        if let Some(p) = sv {
            self.shadow_volume_pipeline = Some(p);
        }
        if let Some(p) = sd {
            self.shadow_disc_pipeline = Some(p);
        }
        if let Some(p) = sfd {
            self.soft_disc_pipeline = Some(p);
        }
        if let Some(p) = fl {
            self.flare_pipeline = Some(p);
        }
        total
    }

    fn prewarm_scene_pipelines(&mut self, scene: &Scene) {
        let mut mesh_kinds: Vec<PipelineKind> = vec![
            PipelineKind::Normal,
            PipelineKind::NormalNoDepthWrite,
            PipelineKind::Highlight,
        ];
        let mut push_mesh = |k: PipelineKind| {
            if !mesh_kinds.contains(&k) {
                mesh_kinds.push(k);
            }
        };
        for item in &scene.items {
            if item.grass.is_some() {
                push_mesh(PipelineKind::NormalTwoSided);
            }
            let two_sided = item.material.two_sided
                || (item.material.blending == Blend::Additive && scene.is_saber_instance(item.instance));
            match item.material.blending {
                Blend::Additive if two_sided => push_mesh(PipelineKind::AdditiveTwoSided),
                Blend::Additive => push_mesh(PipelineKind::Additive),
                Blend::PunchThrough | Blend::Opaque if two_sided => push_mesh(PipelineKind::PunchThroughTwoSided),
                Blend::PunchThrough | Blend::Opaque => push_mesh(PipelineKind::PunchThrough),
                Blend::Normal if two_sided => push_mesh(PipelineKind::NormalTwoSided),
                Blend::Normal => push_mesh(PipelineKind::Normal),
            }
            if item.is_object && scene.gob_flags.hologram(item.instance) {
                push_mesh(PipelineKind::HologramDepthPrepass);
                push_mesh(PipelineKind::Hologram);
            }
        }
        let mut part_keys: Vec<(ParticleBlend, bool)> = Vec::new();
        for e in &scene.emitters {
            let def = &e.emitter.def;
            let k = (def.blend, def.two_sided);
            if !part_keys.contains(&k) {
                part_keys.push(k);
            }
        }
        let need_flare = scene.lights.iter().any(|l| !l.flares.is_empty());
        // Local-light stencil shadows still run even when `sun_map_enabled` is true (`shadows.rs`),
        // so prewarm shadow volume + disc + soft-disc PSOs at area load to eliminate mid-walk stalls!
        let need_shadow = scene.shadow_focus.is_some();
        self.ensure_pipelines_batch(&mesh_kinds, &part_keys, need_shadow, need_shadow, need_shadow, need_flare);
    }
}

/// Builds a single particle pipeline for `(blend_mode, two_sided)`.
fn build_particle_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    samples: u32,
    blend_mode: ParticleBlend,
    two_sided: bool,
) -> wgpu::RenderPipeline {
    let vertex_layout = wgpu::VertexBufferLayout {
        array_stride: size_of::<ParticleVertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Unorm8x4, 2 => Float32x2],
    };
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
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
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
    })
}

fn build_shadow_volume_pipeline(
    device: &wgpu::Device,
    volume_layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    samples: u32,
) -> wgpu::RenderPipeline {
    let face = |depth_fail| wgpu::StencilFaceState {
        compare: wgpu::CompareFunction::Always,
        fail_op: wgpu::StencilOperation::Keep,
        depth_fail_op: depth_fail,
        pass_op: wgpu::StencilOperation::Keep,
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("shadow volumes"),
        layout: Some(volume_layout),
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
    })
}

fn build_shadow_disc_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    samples: u32,
    blend: wgpu::BlendState,
) -> wgpu::RenderPipeline {
    let test = wgpu::StencilFaceState {
        compare: wgpu::CompareFunction::LessEqual,
        fail_op: wgpu::StencilOperation::Keep,
        depth_fail_op: wgpu::StencilOperation::Keep,
        pass_op: wgpu::StencilOperation::Keep,
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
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
    })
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

    /// Uploads any updated `Scene::dynamic_textures` (such as the photoreal looping Cycles space
    /// battle panorama outside the `154har` bridge viewports) when their generation counter advances.
    fn upload_dynamic_textures(&mut self, scene: &Scene) {
        for (name, (w, h, rgba, rev)) in &scene.dynamic_textures {
            let Some((texture, last_gen)) = self.dynamic_textures.get_mut(name) else { continue };
            if *last_gen == *rev {
                continue;
            }
            let size = texture.size();
            if size.width != *w || size.height != *h || rgba.len() < (*w as usize * *h as usize * 4) {
                continue;
            }
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                rgba,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(*w * 4), rows_per_image: Some(*h) },
                wgpu::Extent3d { width: *w, height: *h, depth_or_array_layers: 1 },
            );
            *last_gen = *rev;
        }
    }

    /// A texture's view on the GPU: frame `frame` of a flipbook, or the cube map.
    fn texture_view(&mut self, texture: &LoadedTexture, frame: usize) -> Arc<wgpu::TextureView> {
        let key = (texture.name.clone(), frame);
        if let Some(view) = self.textures.get(&key) {
            return view.clone();
        }
        let prepared = prepare_texture_upload_data(texture, frame);
        self.upload_prepared_texture(texture, frame, prepared)
    }

    fn upload_prepared_texture(
        &mut self,
        texture: &LoadedTexture,
        frame: usize,
        mut prepared: PreparedTextureData,
    ) -> Arc<wgpu::TextureView> {
        let key = (texture.name.clone(), frame);
        if let Some(view) = self.textures.get(&key) {
            return view.clone();
        }
        let t = &texture.texture;
        let procedural = if prepared.may_be_procedural {
            let txi_text = t.txi.clone().unwrap_or_else(|| procedural_text(&texture.txi));
            let grid = (texture.txi.number("numx").unwrap_or(1.0) as i32, texture.txi.number("numy").unwrap_or(1.0) as i32);
            let mip0_bytes = (t.width as usize).saturating_mul(t.height as usize).saturating_mul(4);
            prepared.data.len() >= mip0_bytes
                && self.procedural.add(&texture.name, &txi_text, &prepared.data[..mip0_bytes], t.width, t.height, grid)
        } else {
            false
        };
        if procedural {
            let mip0_bytes = (t.width as usize).saturating_mul(t.height as usize).saturating_mul(4);
            prepared.data.truncate(mip0_bytes);
            prepared.levels = 1;
        }
        let gpu_texture = self.device.create_texture_with_data(
            &self.queue,
            &wgpu::TextureDescriptor {
                label: Some(&texture.name),
                size: wgpu::Extent3d { width: t.width, height: t.height, depth_or_array_layers: prepared.layer_count },
                mip_level_count: prepared.levels,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: COLOUR_FORMAT,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &prepared.data,
        );
        if procedural {
            self.procedural_textures.insert(texture.name.to_ascii_lowercase(), gpu_texture.clone());
        } else if prepared.is_dynamic {
            self.dynamic_textures.insert(texture.name.to_ascii_lowercase(), (gpu_texture.clone(), 0));
        }
        let dimension = if t.cube { wgpu::TextureViewDimension::Cube } else { wgpu::TextureViewDimension::D2 };
        let view = Arc::new(gpu_texture.create_view(&wgpu::TextureViewDescriptor { dimension: Some(dimension), ..Default::default() }));
        self.textures.insert(key, view.clone());
        view
    }

    /// Decodes and flattens all uncached textures needed by `scene.items[start..]` in parallel
    /// across CPU cores before submitting GPU uploads.
    fn preload_item_textures_parallel(&mut self, scene: &Scene, start: usize) {
        use std::collections::HashSet;
        use std::sync::atomic::{AtomicUsize, Ordering};

        let mut seen: HashSet<(String, usize)> = HashSet::new();
        let mut jobs: Vec<(&LoadedTexture, usize)> = Vec::new();
        fn push_tex<'a>(
            cached: &HashMap<(String, usize), Arc<wgpu::TextureView>>,
            seen: &mut HashSet<(String, usize)>,
            jobs: &mut Vec<(&'a LoadedTexture, usize)>,
            tex: Option<&'a Rc<LoadedTexture>>,
            frame: usize,
        ) {
            let Some(t) = tex else { return };
            let key = (t.name.clone(), frame);
            if !cached.contains_key(&key) && seen.insert(key) {
                jobs.push((t.as_ref(), frame));
            }
        }

        let flags = &scene.gob_flags;
        for item in scene.items.iter().skip(start) {
            let m = &item.material;
            let is_holo = item.is_object && flags.nv2x && flags.hologram(item.instance) && flags.holotex.is_some();
            if is_holo {
                push_tex(&self.textures, &mut seen, &mut jobs, m.diffuse_texture.as_ref(), 0);
                let holo_frames = flags.holotex.as_ref().map_or(1, |h| h.texture.layers.len().max(1));
                for f in 0..holo_frames {
                    push_tex(&self.textures, &mut seen, &mut jobs, flags.holotex.as_ref(), f);
                }
            } else {
                let frames = m.flipbook.map_or(1, |(_, frames)| frames);
                for f in 0..frames {
                    push_tex(&self.textures, &mut seen, &mut jobs, m.diffuse_texture.as_ref(), f);
                }
                push_tex(&self.textures, &mut seen, &mut jobs, m.lightmap.as_ref(), 0);
            }
            push_tex(&self.textures, &mut seen, &mut jobs, m.envmap.as_ref(), 0);
        }
        if start == 0 {
            for emitter in &scene.emitters {
                push_tex(&self.textures, &mut seen, &mut jobs, emitter.texture.as_ref(), 0);
            }
            for light in &scene.lights {
                for flare in &light.flares {
                    push_tex(&self.textures, &mut seen, &mut jobs, flare.texture.as_ref(), 0);
                }
            }
        }
        if jobs.is_empty() {
            return;
        }
        if jobs.len() == 1 {
            let (tex, frame) = jobs[0];
            let prepared = prepare_texture_upload_data(tex, frame);
            let _ = self.upload_prepared_texture(tex, frame, prepared);
            return;
        }

        let workers = std::thread::available_parallelism()
            .map_or(4, |n| n.get())
            .min(jobs.len())
            .max(1);
        let next = AtomicUsize::new(0);
        let batches: Vec<Vec<(usize, PreparedTextureData)>> = std::thread::scope(|s| {
            let handles: Vec<_> = (0..workers)
                .map(|_| {
                    let jobs = &jobs;
                    let next = &next;
                    s.spawn(move || {
                        let mut local = Vec::new();
                        loop {
                            let idx = next.fetch_add(1, Ordering::Relaxed);
                            if idx >= jobs.len() {
                                break;
                            }
                            let (tex, frame) = jobs[idx];
                            local.push((idx, prepare_texture_upload_data(tex, frame)));
                        }
                        local
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().expect("gpu tex decode worker")).collect()
        });
        for batch in batches {
            for (idx, prepared) in batch {
                let (tex, frame) = jobs[idx];
                let _ = self.upload_prepared_texture(tex, frame, prepared);
            }
        }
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
        let timing = crate::planetary_lighting::log_load_timing();
        let t_start = timing.then(std::time::Instant::now);
        self.active_scene_key = None;
        self.scene_items_cache.clear();
        self.items.clear();
        if let Some(pbr) = &mut self.redeemed_pbr {
            pbr.clear_instances();
        }
        self.redeemed_checked_instances = 0;
        telos_surface::clear_water_ripples();
        if telos_surface::is_telos_surface_module(&scene.area_module)
            && !crate::planetary_lighting::vanilla_lighting_override_disabled()
            && self.telos_surface.is_none()
        {
            self.telos_surface = Some(telos_surface::TelosSurfaceGpu::new(
                &self.device,
                &self.queue,
                &self.globals_layout,
                &self.draw_layout,
                &self.material_layout,
                self.samples,
            ));
        }
        self.load_new_items(scene);
        let t_items = t_start.map(|t| t.elapsed());
        // Pre-size `draw_buffer` and pre-warm all scene & PBR pipelines + `GlbInstanceGpu` states
        // at area load so camera pans never trigger lazy PSO compilation or buffer reallocations.
        let want_draw_cap = ((scene.items.len() * 2 + 128) as u64).next_power_of_two().max(512);
        if want_draw_cap > self.draw_capacity {
            self.draw_capacity = want_draw_cap;
            let (buffer, group) = draw_buffer(&self.device, &self.draw_layout, self.draw_capacity);
            self.draw_buffer = buffer;
            self.draw_group = group;
        }
        self.prewarm_scene_pipelines(scene);
        if let Some(pbr) = &mut self.redeemed_pbr {
            pbr.prewarm_scene(&self.device, scene);
        }
        let t_pipes = t_start.map(|t| t.elapsed());
        self.sweep_unused_textures(scene);
        if let (Some(t0), Some(ti), Some(tp)) = (t_start, t_items, t_pipes) {
            let total = t0.elapsed();
            eprintln!(
                "[load-timing] Gpu::load_scene(items={}): upload={:.1}ms pipes={:.1}ms sweep={:.1}ms total={:.1}ms",
                self.items.len(),
                ti.as_secs_f64() * 1000.0,
                (tp - ti).as_secs_f64() * 1000.0,
                (total - tp).as_secs_f64() * 1000.0,
                total.as_secs_f64() * 1000.0,
            );
        }
    }

    /// Pre-allocates MSAA render targets & post-processing pipelines at startup/load time so frame 0
    /// never stalls on `Targets::new` + `post_pipeline` compilation.
    pub fn prewarm_targets(&mut self, width: u32, height: u32, format: wgpu::TextureFormat) {
        let (w, h) = (width.max(1), height.max(1));
        if self.targets.as_ref().is_none_or(|t| t.size != (w, h)) {
            self.targets = Some(Targets::new(
                &self.device,
                w,
                h,
                self.samples,
                &self.post_layout,
                &self.post_sampler,
                &self.post_params,
            ));
        }
        if !self.post_pipelines.contains_key(&format)
            && let Some(module) = self.post_shader.take()
        {
            self.post_pipeline(format, &module);
            self.post_shader = Some(module);
        }
    }

    /// Flushes all staged `queue.write_texture` / `queue.write_buffer` uploads from scene load and
    /// overlay prewarm to VRAM before frame 0 renders, eliminating the ~90 ms cold-frame upload
    /// hitch on the first `queue.submit`.
    pub fn flush_prewarm(&self) {
        self.queue.submit(std::iter::empty());
        let _ = self.device.poll(wgpu::PollType::Wait);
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
        self.dynamic_textures.retain(|name, _| active.contains(name));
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
            self.redeemed_checked_instances = 0;
        }
        if self.items.len() > scene.items.len() {
            self.items.clear();
        }
        self.load_new_items(scene);
    }

    /// Opt-in Tier-3 `.glb` PBR character/placeable model overrides (`--redeemed-pack` / `env_models.toml`).
    /// Leaves `self.redeemed_pbr = None` (100% zero-cost vanilla path) when `overrides` is empty.
    pub fn set_redeemed_models(&mut self, overrides: &HashMap<String, std::path::PathBuf>) {
        self.redeemed_available_overrides.clear();
        self.redeemed_checked_instances = 0;
        if overrides.is_empty() {
            self.redeemed_pbr = None;
            return;
        }
        for (k, p) in overrides {
            let key = k.trim().to_ascii_lowercase();
            if !key.is_empty() {
                self.redeemed_available_overrides.insert(key, p.clone());
            }
        }
        let pbr = self.redeemed_pbr.get_or_insert_with(|| {
            let mut p = crate::redeemed_glb::RedeemedPbrGpu::new(
                &self.device,
                &self.queue,
                &self.globals_layout,
                self.samples,
            );
            p.bind_shadow_globals(&self.device, &self.globals_buffer, &self._sampler);
            p
        });
        pbr.load_overrides(&self.device, &self.queue, overrides);
        if !pbr.has_overrides() {
            self.redeemed_pbr = None;
        }
    }

    /// Scene-filtered fast override mount: parses and uploads ONLY the `.glb` overrides whose
    /// resref keys match instances actually present in `scene` (`placed.template`, `placed.model`,
    /// or `inst.model.name`), while retaining the full `overrides` catalog for zero-overhead
    /// lazy runtime mounting of dynamically spawned objects (e.g. `pr_dist_rift`) and preserving
    /// `RedeemedPbrGpu`'s cross-scene `path_cache`.
    pub fn set_redeemed_models_for_scene(
        &mut self,
        overrides: &HashMap<String, std::path::PathBuf>,
        scene: &Scene,
    ) {
        self.redeemed_available_overrides.clear();
        self.redeemed_checked_instances = 0;
        self.redeemed_checked_gen = 0;
        if overrides.is_empty() {
            self.redeemed_pbr = None;
            return;
        }
        for (k, p) in overrides {
            let key = k.trim().to_ascii_lowercase();
            if !key.is_empty() {
                self.redeemed_available_overrides.insert(key, p.clone());
            }
        }
        let mut needed: std::collections::HashSet<String> = std::collections::HashSet::new();
        for inst in &scene.instances {
            for key in crate::redeemed_glb::instance_override_candidate_keys(inst) {
                needed.insert(key);
            }
        }
        self.redeemed_checked_instances = scene.instances.len();
        self.redeemed_checked_gen = scene.redeemed_override_gen;
        let any_match = self
            .redeemed_available_overrides
            .keys()
            .any(|k| needed.contains(k));
        if !any_match {
            if let Some(pbr) = &mut self.redeemed_pbr {
                pbr.clear_active_overrides();
            }
            return;
        }
        let pbr = self.redeemed_pbr.get_or_insert_with(|| {
            let mut p = crate::redeemed_glb::RedeemedPbrGpu::new(
                &self.device,
                &self.queue,
                &self.globals_layout,
                self.samples,
            );
            p.bind_shadow_globals(&self.device, &self.globals_buffer, &self._sampler);
            p
        });
        pbr.load_overrides_filtered_with_shadows(
            &self.device,
            &self.queue,
            overrides,
            Some(&needed),
            scene.lighting.sun_map_enabled,
        );
    }

    /// Zero-overhead runtime check: whenever `scene.instances` grows after module load (e.g.
    /// `phase_c.rs` spawning `pr_dist_rift` via `add_sim_placeable`), lazily mounts any matching
    /// override from `self.redeemed_available_overrides` before `Gpu::render` queries `handles_instance`.
    pub(crate) fn sync_dynamic_redeemed_models(&mut self, scene: &Scene) {
        if self.redeemed_available_overrides.is_empty() {
            return;
        }
        let cur_len = scene.instances.len();
        if cur_len < self.redeemed_checked_instances {
            self.redeemed_checked_instances = 0;
        }
        let gen_changed = scene.redeemed_override_gen != self.redeemed_checked_gen;
        if cur_len == self.redeemed_checked_instances && !gen_changed {
            return;
        }
        let scan_start = if gen_changed {
            0
        } else {
            self.redeemed_checked_instances
        };
        let mut to_mount: Vec<(String, std::path::PathBuf)> = Vec::new();
        for inst in &scene.instances[scan_start..cur_len] {
            for key in crate::redeemed_glb::instance_override_candidate_keys(inst) {
                let already_mounted = self
                    .redeemed_pbr
                    .as_ref()
                    .is_some_and(|p| p.has_template(&key));
                if !already_mounted
                    && let Some(path) = self.redeemed_available_overrides.get(&key)
                    && !to_mount.iter().any(|(k, _)| k == &key)
                {
                    to_mount.push((key, path.clone()));
                }
            }
        }
        self.redeemed_checked_instances = cur_len;
        self.redeemed_checked_gen = scene.redeemed_override_gen;
        if to_mount.is_empty() {
            return;
        }
        let pbr = self.redeemed_pbr.get_or_insert_with(|| {
            let mut p = crate::redeemed_glb::RedeemedPbrGpu::new(
                &self.device,
                &self.queue,
                &self.globals_layout,
                self.samples,
            );
            p.bind_shadow_globals(&self.device, &self.globals_buffer, &self._sampler);
            p
        });
        for (key, path) in to_mount {
            if pbr.mount_additional_override(
                &self.device,
                &self.queue,
                &key,
                &path,
                scene.lighting.sun_map_enabled,
            ) {
                self.frame_dynamic_pbr_mounts = self.frame_dynamic_pbr_mounts.saturating_add(1);
            }
        }
    }

    /// Returns the always-populated zero-allocation GPU telemetry snapshot from the latest `Gpu::render`.
    #[inline]
    pub fn last_frame_telemetry(&self) -> crate::perf_telemetry::GpuFrameTelemetry {
        self.last_telemetry
    }

    /// Returns `(unique_mounted_pbr_templates, pbr_vram_mb)` without allocating.
    #[inline]
    pub fn mounted_pbr_summary(&self) -> (usize, f32) {
        match &self.redeemed_pbr {
            Some(pbr) => {
                let s = pbr.fast_frame_stats();
                (s.unique_templates, s.image_vram_bytes as f32 / (1024.0 * 1024.0))
            }
            None => (0, 0.0),
        }
    }

    /// Audits every `ObjectKind::Placeable` instance in `scene` against active PBR overrides so
    /// any placeable mismatch is logged immediately into runtime telemetry.
    pub fn audit_placeable_integrity(
        &mut self,
        scene: &Scene,
        module: &str,
        reason: &str,
    ) -> crate::perf_telemetry::AssetIntegrityReport {
        if let Some(pbr) = &mut self.redeemed_pbr {
            pbr.audit_placeable_integrity(scene, module, reason)
        } else {
            let placeable_count = scene
                .instances
                .iter()
                .filter(|i| i.placed.kind == crate::area::ObjectKind::Placeable && i.attach.is_none())
                .count();
            crate::perf_telemetry::AssetIntegrityReport {
                module: module.to_string(),
                reason: reason.to_string(),
                mounted_pbr_templates: 0,
                pbr_vram_mb: 0.0,
                placeable_count,
                pbr_matched_placeables: 0,
                mismatches: Vec::new(),
            }
        }
    }

    /// GLRender::InitializeFrameBufferModifications on the reference card (fb_init.rs `viewer_set_up`, the
    /// gate on `frame_buffer`, the ini's Frame Buffer): initializes `Glow` eagerly when Frame Buffer is on;
    /// rare `EffectsGpu` (Force Sight, Motion Blur, Scan Noise, Distortion) remains lazily compiled on demand
    /// inside `Gpu::render`.
    pub fn initialize_frame_buffer_modifications(&mut self, frame_buffer: bool) -> bool {
        let (device, queue, samples) = (&self.device, &self.queue, self.samples);
        let glow = &mut self.glow;
        crate::fb_init::viewer_set_up(frame_buffer, || {
            glow.get_or_insert_with(|| crate::glow::Glow::new(device, queue, samples, Some(DEPTH_FORMAT), COLOUR_FORMAT));
        })
    }

    /// Uploads the items added to the scene since the last upload (a visual effect's models,
    /// src/vfx.rs).
    pub fn load_new_items(&mut self, scene: &Scene) {
        let start = self.items.len();
        if start < scene.items.len() {
            self.preload_item_textures_parallel(scene, start);
        }
        for (index, item) in scene.items.iter().enumerate().skip(start) {
            let g = &item.geometry;
            let vertices: Vec<Vertex> = (0..g.positions.len())
                .map(|i| Vertex { position: g.positions[i], normal: g.normals[i], uv0: g.uv0[i], uv1: g.uv1[i] })
                .collect();
            let (min, max) = if g.positions.is_empty() {
                (Vec3::ZERO, Vec3::ZERO)
            } else {
                g.positions.iter().fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(lo, hi), p| {
                    (lo.min(Vec3::from(*p)), hi.max(Vec3::from(*p)))
                })
            };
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
                local_min: min,
                local_max: max,
                vertices: if item.skin.is_some() || item.dangly.is_some() || item.grass.is_some() || scene.is_saber(index) { vertices } else { Vec::new() },
                dangly_version: 0,
                last_skin_hash: 0,
                shell_buffer: None,
            });
        }
    }

    /// Draws the scene into `target` (a COLOUR_FORMAT or surface view of `format`).
    pub fn render(&mut self, scene: &Scene, camera: &Camera, options: &Options, target: &wgpu::TextureView, format: wgpu::TextureFormat) {
        let prof = profile_frame_enabled();
        let t_frame_start = std::time::Instant::now();
        self.frame_dynamic_pbr_mounts = 0;
        self.frame_pso_compiles = 0;
        self.frame_texture_uploads = 0;
        self.step_procedural(scene.time);
        if scene.items.len() > self.items.len() {
            let added = (scene.items.len() - self.items.len()).min(u16::MAX as usize) as u16;
            self.load_new_items(scene);
            self.frame_texture_uploads = self.frame_texture_uploads.saturating_add(added);
        }
        self.sync_dynamic_redeemed_models(scene);
        self.upload_dynamic_textures(scene);
        let (width, height) = (options.width.max(1), options.height.max(1));
        let aspect = width as f32 / height as f32;
        let view_proj = camera.projection(aspect) * camera.view();
        let lighting = &scene.lighting;
        let in_polar_vision = is_in_polar_vision(camera.position);
        let (eff_fog_colour, eff_fog_near, eff_fog_far, fog_on) = effective_fog(lighting, options, camera.position);
        let sun_enabled = lighting.sun_map_enabled
            || lighting.sun_intensity > 0.0
            || lighting.env_detail_strength > 0.001
            || lighting.interior_light_boost > 0.001;
        let sun_dir = Vec3::from(lighting.sun_direction).normalize_or(Vec3::new(0.45, -0.35, 0.82));
        let eff_shadow_half = if in_polar_vision {
            lighting.shadow_ortho_half.min(40.0)
        } else {
            lighting.shadow_ortho_half
        };
        let sun_focus = crate::sun_shadow::sun_focus_point(scene, camera, eff_shadow_half);
        let sun_view_proj = if lighting.sun_map_enabled {
            crate::sun_shadow::compute_sun_view_proj(sun_focus, sun_dir, eff_shadow_half)
        } else {
            Mat4::IDENTITY
        };
        let sun_colour = if in_polar_vision {
            Vec3::new(0.46, 0.48, 0.51)
        } else {
            Vec3::from(lighting.diffuse) * lighting.sun_intensity
        };
        let shadow_strength = if lighting.sun_map_enabled {
            if in_polar_vision {
                lighting.shadow_strength.min(0.62)
            } else {
                lighting.shadow_strength
            }
        } else {
            0.0
        };
        let eff_hemi_sky = if in_polar_vision {
            Vec3::new(0.20, 0.22, 0.25)
        } else {
            Vec3::from(lighting.hemi_sky)
        };
        let eff_hemi_ground = if in_polar_vision {
            Vec3::new(0.15, 0.17, 0.20)
        } else {
            Vec3::from(lighting.hemi_ground)
        };
        let interior_clip_z = crate::sun_shadow::interior_ceiling_clip_z(scene, camera, lighting.interior_ceiling_clip);
        let globals = Globals {
            view_proj: view_proj.to_cols_array_2d(),
            camera: camera.position.extend(1.0).to_array(),
            fog_colour: Vec3::from(eff_fog_colour).extend(1.0).to_array(),
            fog: [eff_fog_near, eff_fog_far, if fog_on { 1.0 } else { 0.0 }, lighting.env_detail_strength],
            misc: [
                scene.time,
                options.gamma,
                if self.frame_fx.force_sight { 1.0 } else { 0.0 },
                if sun_enabled { 1.0 } else { 0.0 },
            ],
            sun_view_proj: sun_view_proj.to_cols_array_2d(),
            sun_dir: sun_dir.extend(shadow_strength).to_array(),
            sun_colour: sun_colour.extend(lighting.shadow_bias).to_array(),
            hemi_sky: eff_hemi_sky.extend(interior_clip_z).to_array(),
            hemi_ground: eff_hemi_ground.extend(lighting.interior_light_boost).to_array(),
        };
        self.queue.write_buffer(&self.globals_buffer, 0, bytemuck::bytes_of(&globals));
        let telos_surface_active = telos_surface::is_telos_surface_module(&scene.area_module)
            && !crate::planetary_lighting::vanilla_lighting_override_disabled();
        if telos_surface_active {
            let ts = self.telos_surface.get_or_insert_with(|| {
                telos_surface::TelosSurfaceGpu::new(
                    &self.device,
                    &self.queue,
                    &self.globals_layout,
                    &self.draw_layout,
                    &self.material_layout,
                    self.samples,
                )
            });
            ts.update_frame(&self.queue, scene.time);
        }

        // The particles' quads, in the engine's emitter order (reusing scratch buffer).
        let mut particle_vertices = std::mem::take(&mut self.particle_vertices_scratch);
        particle_vertices.clear();
        let batches = scene.particle_batches(camera.position, camera.forward(), &mut particle_vertices);
        self.upload_particles(&particle_vertices);
        self.particle_vertices_scratch = particle_vertices;
        let particle_groups: Vec<Arc<wgpu::BindGroup>> =
            batches.iter().map(|b| self.texture_group(scene.emitters[b.emitter].texture.as_ref(), None, None, 0, 0)).collect();

        let camera_frustum = Frustum::from_view_proj(view_proj);
        let run_sun_shadow = lighting.sun_map_enabled && lighting.shadow_strength > 0.001;
        let sun_frustum = run_sun_shadow.then(|| Frustum::from_view_proj(sun_view_proj));

        // Resolve which instances are replaced by `RedeemedPbrGpu` ONCE per frame (zero allocations).
        let mut pbr_handled = std::mem::take(&mut self.pbr_handled_scratch);
        if let Some(pbr) = &mut self.redeemed_pbr {
            pbr.collect_handled_instances(scene, &mut pbr_handled);
        } else {
            pbr_handled.clear();
        }

        // Cache `.vis` room-culling results per unique top-level instance ONCE per frame so we
        // never repeatedly call `part_culled` / `listed_rooms()` across ~1,200+ items & casters.
        let mut top_culled = std::mem::take(&mut self.top_culled_scratch);
        top_culled.clear();
        top_culled.resize(scene.instances.len(), [None, None]);
        let mut draw_xform_scratch: Vec<Mat4> = Vec::with_capacity(1);

        // The draws: each non-PBR item at its transform, camera-frustum culled (skyboxes and
        // out-of-place cutscene actors are never culled).
        let mut draws = std::mem::take(&mut self.draws_scratch);
        draws.clear();
        for (i, item) in scene.items.iter().enumerate() {
            if pbr_handled.get(item.instance).copied().unwrap_or(false) {
                continue;
            }
            if scene.item_hidden(i) || item.geometry.indices.is_empty() {
                continue;
            }
            let gpu_item = &self.items[i];
            if gpu_item.index_count == 0 {
                continue;
            }
            let Some(inst) = scene.instances.get(item.instance) else {
                continue;
            };
            if !in_polar_vision
                && crate::redeemed_glb::is_polar_vision_snowscape_resref(&inst.placed.template)
            {
                continue;
            }
            let top = scene.top_instance(item.instance);
            let top_inst = scene.instances.get(top);
            let force_vis = inst.force_visible || top_inst.is_some_and(|t| t.force_visible);
            let top_visible = force_vis || top_inst.is_some_and(|t| t.sight.visible);
            if !top_visible || scene.instance_effectively_hidden(item.instance) {
                continue;
            }
            let culled = if force_vis {
                false
            } else {
                let is_room = top_inst.is_some_and(|t| t.placed.kind == crate::area::ObjectKind::Room);
                let kind_slot = usize::from(is_room && item.is_object);
                *top_culled[top][kind_slot].get_or_insert_with(|| scene.part_culled(top, item.is_object))
            };
            if culled {
                continue;
            }
            draw_xform_scratch.clear();
            scene.draw_transforms_with_vis_into(item, false, force_vis, top_visible, false, &mut draw_xform_scratch);
            if draw_xform_scratch.is_empty() {
                continue;
            }
            let root_out_of_place = inst.out_of_place || top_inst.is_some_and(|r| r.out_of_place);
            let is_sky = item.is_skybox_bg
                || (!item.is_object
                    && item.material.background
                    && crate::room_gob::is_skybox_background_mesh(item, inst));
            if in_polar_vision && is_sky {
                continue;
            }
            let skip_frustum = should_skip_frustum_cull(
                is_sky,
                root_out_of_place,
                inst.attach.is_some(),
                scene.area_module.is_empty(),
                gpu_item.radius,
            );
            if skip_frustum {
                for &t in &draw_xform_scratch {
                    draws.push((i, t));
                }
            } else if let Some((g_centre, g_rad)) = item.grass {
                if camera_frustum.intersects_sphere(g_centre, g_rad + 0.5) {
                    for &t in &draw_xform_scratch {
                        draws.push((i, t));
                    }
                }
            } else {
                let is_creature = top_inst.is_some_and(|t| t.placed.kind == crate::area::ObjectKind::Creature);
                let pad = frustum_cull_pad(
                    is_creature,
                    item.skin.is_some(),
                    scene.is_saber(i),
                    item.dangly.is_some(),
                    gpu_item.radius,
                );
                for &t in &draw_xform_scratch {
                    let (wc, wr, _, _) = Frustum::transform_bounds_sphere(t, gpu_item.local_min, gpu_item.local_max, pad);
                    if camera_frustum.intersects_sphere(wc, wr) {
                        draws.push((i, t));
                    }
                }
            }
        }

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
                let (texture, bump, blending) = scene.vfx.shell_of(item.instance).or_else(|| {
                    let top = scene.top_instance(item.instance);
                    if top != item.instance && !scene.is_saber_instance(item.instance) {
                        scene.vfx.shell_of(top)
                    } else {
                        None
                    }
                })?;
                Some((d, texture.clone(), bump, blending))
            })
            .collect();
        let shell_base = draws.len() + batches.len() + 1;
        // Collect directional sun shadow casters directly from `scene.items` (ignoring `.vis`
        // `part_culled` so off-camera buildings/terrain behind the viewer still cast shadows),
        // tightly culled against `sun_view_proj`'s orthographic frustum and interior ceiling clip.
        // Tuple: `(item_idx, optional_draw_slot, is_punch, needs_interior_clip)`.
        let mut item_to_draw_slot = std::mem::take(&mut self.item_to_draw_slot_scratch);
        item_to_draw_slot.clear();
        item_to_draw_slot.resize(scene.items.len(), None);
        for (d, &(i, _)) in draws.iter().enumerate() {
            if scene.instances.get(scene.items[i].instance).is_none_or(|inst| inst.chunk_of.is_none())
                && item_to_draw_slot[i].is_none()
            {
                item_to_draw_slot[i] = Some(d);
            }
        }
        let interior_shadow = lighting.interior_ceiling_clip > 0.001;
        let mut raw_sun_casters = std::mem::take(&mut self.raw_sun_casters_scratch);
        raw_sun_casters.clear();
        if let Some(ref sf) = sun_frustum {
            for (i, item) in scene.items.iter().enumerate() {
                if pbr_handled.get(item.instance).copied().unwrap_or(false) {
                    continue;
                }
                if scene.item_hidden(i) || item.geometry.indices.is_empty() {
                    continue;
                }
                let gpu_item = &self.items[i];
                if gpu_item.index_count == 0 {
                    continue;
                }
                let Some(inst) = scene.instances.get(item.instance) else { continue };
                let top_idx = scene.top_instance(item.instance);
                let top_inst = scene.instances.get(top_idx);
                if inst.chunk_of.is_some()
                    || scene.instance_effectively_hidden(item.instance)
                    || item.grass.is_some()
                    || item.material.blending == Blend::Additive
                    || item.material.alpha < 0.99
                    || inst.gob.alpha < 0.99
                    || inst.gob.material.alpha < 0.99
                    || top_inst.is_some_and(|t| t.gob.alpha < 0.99 || t.gob.material.alpha < 0.99)
                    || item.material.water_alpha < 0.99
                    || scene.gob_flags.hologram(item.instance)
                {
                    continue;
                }
                let is_sky = item.is_skybox_bg
                    || (!item.is_object
                        && item.material.background
                        && crate::room_gob::is_skybox_background_mesh(item, inst));
                if is_sky {
                    continue;
                }
                let slot_opt = item_to_draw_slot[i];
                // Interior modules use overhead fixtures clipped at `interior_clip_z`, not outdoor
                // sunlight across distant bulkheads — cull Pass 0 casters in `.vis`-hidden rooms
                // (while keeping ALL casters in `.vis`-visible rooms 360° around the camera AND
                // keeping outdoor sunlight completely `.vis`-uncullled).
                if interior_shadow && slot_opt.is_none() {
                    let force_vis = inst.force_visible || top_inst.is_some_and(|t| t.force_visible);
                    if !force_vis {
                        let is_room = top_inst.is_some_and(|t| t.placed.kind == crate::area::ObjectKind::Room);
                        let kind_slot = usize::from(is_room && item.is_object);
                        let culled = *top_culled[top_idx][kind_slot]
                            .get_or_insert_with(|| scene.part_culled(top_idx, item.is_object));
                        if culled {
                            continue;
                        }
                    }
                }
                let root_out_of_place = inst.out_of_place || top_inst.is_some_and(|r| r.out_of_place);
                let is_creature = top_inst.is_some_and(|t| t.placed.kind == crate::area::ObjectKind::Creature);
                let needs_interior_clip = if root_out_of_place || gpu_item.radius < 1e-4 {
                    interior_shadow
                } else if inst.attach.is_some() {
                    if let Some(parent) = top_inst
                        && slot_opt.is_none()
                    {
                        let ppos = parent.world.first().map(|m| m.w_axis.truncate()).unwrap_or(Vec3::ZERO);
                        if !sf.intersects_sphere(ppos, 3.5) {
                            continue;
                        }
                    }
                    interior_shadow
                } else {
                    let transform = match slot_opt {
                        Some(d) => draws[d].1,
                        None => scene.item_transform(item),
                    };
                    let pad = frustum_cull_pad(is_creature, item.skin.is_some(), false, false, gpu_item.radius);
                    let (wc, wr, wz_min, wz_max) =
                        Frustum::transform_bounds_sphere(transform, gpu_item.local_min, gpu_item.local_max, pad);
                    if !sf.intersects_sphere(wc, wr) {
                        continue;
                    }
                    if interior_shadow {
                        if wz_min > interior_clip_z + 0.05 {
                            continue;
                        }
                        wz_max > interior_clip_z - 0.02
                    } else {
                        false
                    }
                };
                let is_punch = item.material.blending == Blend::PunchThrough;
                raw_sun_casters.push((i, slot_opt, is_punch, needs_interior_clip));
            }
        }
        let extra_shadow_casters = raw_sun_casters.iter().filter(|(_, slot, _, _)| slot.is_none()).count();
        let shadow_caster_base = shell_base + shell_specs.len();
        let count = (shadow_caster_base + extra_shadow_casters) as u64;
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
        self.render_frame_counter = self.render_frame_counter.wrapping_add(1);
        let frame_num = self.render_frame_counter;
        // Track which items are actually drawn this frame (skipping hidden/unrendered/culled
        // instances) and which drawn items also need a skinned shell so we skin each at most once.
        let mut drawn_items = std::mem::take(&mut self.drawn_items_scratch);
        drawn_items.clear();
        drawn_items.resize(scene.items.len(), false);
        let mut main_drawn = std::mem::take(&mut self.main_drawn_scratch);
        main_drawn.clear();
        main_drawn.resize(scene.items.len(), false);
        for &(i, _) in &draws {
            if let Some(flag) = drawn_items.get_mut(i) {
                *flag = true;
            }
            if let Some(flag) = main_drawn.get_mut(i) {
                *flag = true;
            }
        }
        if run_sun_shadow {
            for &(i, slot, _, _) in &raw_sun_casters {
                if slot.is_none()
                    && let Some(item) = scene.items.get(i)
                    && item.skin.is_some()
                {
                    // Off-screen shadow-only skinned meshes (never visible to the main camera this
                    // frame) always skin on first encounter (`last_skin_hash == 0`), then refresh on
                    // a staggered 4-frame cadence (15 Hz) while all nearby on-screen meshes skin every frame.
                    let first_skin = self.items.get(i).is_some_and(|g| g.last_skin_hash == 0);
                    if first_skin || (frame_num.wrapping_add(item.instance as u64) % 4) == 0 {
                        drawn_items[i] = true;
                    }
                }
            }
        }
        let mut needs_shell_positions = std::mem::take(&mut self.needs_shell_positions_scratch);
        needs_shell_positions.clear();
        needs_shell_positions.resize(scene.items.len(), false);
        for &(d, _, _, _) in &shell_specs {
            let i = draws[d].0;
            if scene.items[i].skin.is_some() {
                needs_shell_positions[i] = true;
            }
        }
        let t_after_prep = std::time::Instant::now();
        let mut skinned_for_shell: HashMap<usize, Vec<[f32; 3]>> = HashMap::new();
        let mut skin_verts = std::mem::take(&mut self.skin_vertex_scratch);
        let mut skin_scratch = std::mem::take(&mut self.skin_scratch);
        // Zero-`CreateThread`, zero-allocation pose-cached inline CPU skinning: avoids per-frame OS
        // thread-spawn / heap-lock spikes while skipping unchanged poses (corpses, paused frames,
        // static NPCs, >120fps) and reusing `skin_scratch` across all visible creatures.
        let use_exe = crate::scene::use_game_skinning();
        let mut inst_pose_hash = std::mem::take(&mut self.inst_pose_hash_scratch);
        inst_pose_hash.clear();
        inst_pose_hash.resize(scene.instances.len(), None);
        static WALK_SKIN_PROF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        static WALK_SKIN_FRAME: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let skin_prof_f = if *WALK_SKIN_PROF.get_or_init(|| std::env::var("PR_PROFILE_WALK").is_ok_and(|v| !v.is_empty() && v != "0")) {
            let n = WALK_SKIN_FRAME.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            matches!(n, 50 | 150)
        } else {
            false
        };
        let (mut p_hash_ns, mut p_exe_ns, mut p_raw_ns, mut p_dan_ns, mut p_up_ns) = (0u64, 0u64, 0u64, 0u64, 0u64);
        let (mut p_exe_n, mut p_exe_v, mut p_skip_n, mut p_raw_n, mut p_dan_n) = (0u32, 0usize, 0u32, 0u32, 0u32);
        for (index, (item, gpu_item)) in scene.items.iter().zip(&mut self.items).enumerate() {
            if !drawn_items[index] || pbr_handled.get(item.instance).copied().unwrap_or(false) {
                continue;
            }
            if let Some(skin) = item.skin.as_ref() {
                let inst = &scene.instances[item.instance];
                // Distance-tiered staggered skinning for distant background NPCs (> 16 m from
                // camera, non-player, non-cutscene, already skinned at least once): keeps every
                // foreground/midground character (<= 16 m) and cutscene actor at full frame rate
                // while cutting distant atrium crowd CPU skinning & vertex-buffer upload churn.
                if main_drawn[index]
                    && gpu_item.last_skin_hash != 0
                    && !needs_shell_positions[index]
                    && !inst.out_of_place
                    && Some(item.instance) != scene.shadow_focus
                {
                    let top_idx = scene.top_instance(item.instance);
                    let top_pos = scene
                        .instances
                        .get(top_idx)
                        .and_then(|t| t.world.first())
                        .map(|m| m.w_axis.truncate())
                        .unwrap_or_else(|| inst.base.w_axis.truncate());
                    let dist_sq = top_pos.distance_squared(camera.position);
                    let cadence: u64 = if dist_sq > 32.0 * 32.0 {
                        3
                    } else if dist_sq > 16.0 * 16.0 {
                        2
                    } else {
                        1
                    };
                    if cadence > 1 && (frame_num.wrapping_add(top_idx as u64) % cadence) != 0 {
                        p_skip_n += 1;
                        continue;
                    }
                }
                let th0 = skin_prof_f.then(std::time::Instant::now);
                let pose_hash = *inst_pose_hash[item.instance].get_or_insert_with(|| {
                    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
                    let mix = |h: &mut u64, v: u32| {
                        *h ^= u64::from(v);
                        *h = h.wrapping_mul(0x0100_0000_01b3);
                    };
                    let locals = if inst.skin_local.len() == inst.model.nodes.len() {
                        &inst.skin_local
                    } else {
                        &inst.rest.local
                    };
                    mix(&mut h, locals.len() as u32);
                    for &(p, q) in locals {
                        mix(&mut h, p.x.to_bits());
                        mix(&mut h, p.y.to_bits());
                        mix(&mut h, p.z.to_bits());
                        mix(&mut h, q.x.to_bits());
                        mix(&mut h, q.y.to_bits());
                        mix(&mut h, q.z.to_bits());
                        mix(&mut h, q.w.to_bits());
                    }
                    if let Some(exe) = skin.exe.as_ref().filter(|_| use_exe)
                        && let Some(m) = inst.model_space.get(exe.node)
                    {
                        for c in m.to_cols_array() {
                            mix(&mut h, c.to_bits());
                        }
                    } else {
                        for m in &inst.model_space {
                            for c in m.to_cols_array() {
                                mix(&mut h, c.to_bits());
                            }
                        }
                    }
                    if let Some(sev) = inst.severed_limb.as_ref() {
                        mix(&mut h, sev.stump_bone as u32 | 0x8000_0000);
                        mix(&mut h, sev.distal_bones.len() as u32);
                    }
                    h.max(1)
                });
                if let Some(t) = th0 {
                    p_hash_ns += t.elapsed().as_nanos() as u64;
                }
                if gpu_item.last_skin_hash == pose_hash && !needs_shell_positions[index] {
                    p_skip_n += 1;
                    continue;
                }
                let fast_exe = inst.severed_limb.is_none()
                    && skin.exe.as_ref().filter(|_| use_exe).is_some_and(|_| {
                        let locals = if inst.skin_local.len() == inst.model.nodes.len() {
                            &inst.skin_local
                        } else {
                            &inst.rest.local
                        };
                        locals.len() == inst.model.nodes.len()
                    });
                if fast_exe {
                    let te0 = skin_prof_f.then(std::time::Instant::now);
                    let exe = skin.exe.as_ref().expect("exe skin");
                    let locals = if inst.skin_local.len() == inst.model.nodes.len() {
                        &inst.skin_local
                    } else {
                        &inst.rest.local
                    };
                    let want_shell = needs_shell_positions[index];
                    let verts = &mut gpu_item.vertices;
                    let n_v = verts.len();
                    if want_shell {
                        let mut shell_pos = vec![[0.0f32; 3]; n_v];
                        exe.skin_into_direct(&inst.model, locals, inst.model_space[exe.node], &mut skin_scratch, false, |v, p, n| {
                            if v < n_v {
                                verts[v].position = p;
                                verts[v].normal = n;
                                shell_pos[v] = p;
                            }
                        });
                        skinned_for_shell.insert(index, shell_pos);
                    } else {
                        exe.skin_into_direct(&inst.model, locals, inst.model_space[exe.node], &mut skin_scratch, false, |v, p, n| {
                            if v < n_v {
                                verts[v].position = p;
                                verts[v].normal = n;
                            }
                        });
                    }
                    if let Some(t) = te0 {
                        p_exe_ns += t.elapsed().as_nanos() as u64;
                        p_exe_n += 1;
                        p_exe_v += n_v;
                    }
                    let tu0 = skin_prof_f.then(std::time::Instant::now);
                    if !verts.is_empty() {
                        self.queue.write_buffer(&gpu_item.vertex_buffer, 0, bytemuck::cast_slice(verts));
                    }
                    if let Some(t) = tu0 {
                        p_up_ns += t.elapsed().as_nanos() as u64;
                    }
                    gpu_item.last_skin_hash = pose_hash;
                } else {
                    let tr0 = skin_prof_f.then(std::time::Instant::now);
                    let (positions, normals) = crate::scene::skin_vertices_raw(
                        &inst.model,
                        &inst.skin_local,
                        &inst.rest.local,
                        &inst.model_space,
                        &inst.rest_model,
                        inst.severed_limb.as_ref(),
                        skin,
                        use_exe,
                    );
                    skin_verts.clear();
                    skin_verts.extend(
                        gpu_item
                            .vertices
                            .iter()
                            .zip(positions.iter().zip(normals.iter()))
                            .map(|(base, (&position, &normal))| Vertex { position, normal, ..*base }),
                    );
                    if !skin_verts.is_empty() {
                        self.queue.write_buffer(&gpu_item.vertex_buffer, 0, bytemuck::cast_slice(&skin_verts));
                    }
                    gpu_item.last_skin_hash = pose_hash;
                    if needs_shell_positions[index] {
                        skinned_for_shell.insert(index, positions);
                    }
                    if let Some(t) = tr0 {
                        p_raw_ns += t.elapsed().as_nanos() as u64;
                        p_raw_n += 1;
                    }
                }
            } else if let Some((version, positions)) = scene.dangly_positions(item).filter(|(v, _)| *v != gpu_item.dangly_version) {
                let td0 = skin_prof_f.then(std::time::Instant::now);
                gpu_item.dangly_version = version;
                skin_verts.clear();
                skin_verts.extend(
                    gpu_item.vertices.iter().zip(positions).map(|(base, p)| Vertex { position: p.to_array(), ..*base }),
                );
                self.queue.write_buffer(&gpu_item.vertex_buffer, 0, bytemuck::cast_slice(&skin_verts));
                if let Some(t) = td0 {
                    p_dan_ns += t.elapsed().as_nanos() as u64;
                    p_dan_n += 1;
                }
            } else if let Some((version, positions)) = scene.grass_positions(index).filter(|(v, _)| *v != gpu_item.dangly_version) {
                // The swaying grass.
                gpu_item.dangly_version = version;
                skin_verts.clear();
                skin_verts.extend(
                    gpu_item.vertices.iter().zip(positions).map(|(base, p)| Vertex { position: p.to_array(), ..*base }),
                );
                self.queue.write_buffer(&gpu_item.vertex_buffer, 0, bytemuck::cast_slice(&skin_verts));
            } else if let Some((version, blade)) = scene.saber_vertices(index).filter(|(v, _)| *v != gpu_item.dangly_version) {
                // A lightsaber's blade and trail this frame (src/saber.rs).
                gpu_item.dangly_version = version;
                skin_verts.clear();
                skin_verts.extend(
                    gpu_item.vertices.iter().zip(blade).map(|(base, (p, uv))| Vertex { position: *p, uv0: *uv, uv1: *uv, ..*base }),
                );
                self.queue.write_buffer(&gpu_item.vertex_buffer, 0, bytemuck::cast_slice(&skin_verts));
            }
        }
        if skin_prof_f {
            eprintln!(
                "  [gpu-skin-sub] hash={:.2}ms exe={:.2}ms(n={p_exe_n},v={p_exe_v}) skip={p_skip_n} up={:.2}ms raw={:.2}ms(n={p_raw_n}) dangly={:.2}ms(n={p_dan_n})",
                p_hash_ns as f64 / 1e6,
                p_exe_ns as f64 / 1e6,
                p_up_ns as f64 / 1e6,
                p_raw_ns as f64 / 1e6,
                p_dan_ns as f64 / 1e6,
            );
        }
        self.skin_vertex_scratch = skin_verts;
        self.skin_scratch = skin_scratch;
        self.drawn_items_scratch = drawn_items;
        self.main_drawn_scratch = main_drawn;
        self.needs_shell_positions_scratch = needs_shell_positions;
        self.inst_pose_hash_scratch = inst_pose_hash;
        self.item_to_draw_slot_scratch = item_to_draw_slot;
        let t_after_skin = std::time::Instant::now();
        // The engine's order (src/room_gob.rs): background, the static parts by texture group
        // grass, then the Gobs by, each Gob's parts depth first.
        let keys = scene.draw_keys(&draws, camera.position);
        let mut order = std::mem::take(&mut self.order_scratch);
        order.clear();
        let mut blends = std::mem::take(&mut self.blends_scratch);
        blends.clear();
        blends.resize(draws.len(), None);
        let frame_lights = scene.frame_lights();
        for (d, &(i, transform)) in draws.iter().enumerate() {
            let item = &scene.items[i];
            let gpu_item = &self.items[i];
            if gpu_item.index_count == 0 {
                continue;
            }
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
            order.push((keys[d].0, keys[d].1, 0.0, d));
        }
        let t_after_uniforms = std::time::Instant::now();
        if let Some(pbr) = &mut self.redeemed_pbr {
            pbr.prepare_frame_with_cache(
                &self.device,
                &self.queue,
                scene,
                options,
                camera.position,
                &camera_frustum,
                sun_frustum.as_ref(),
                interior_clip_z,
                in_polar_vision,
                Some(&mut top_culled),
            );
            self.frame_pso_compiles = self
                .frame_pso_compiles
                .saturating_add(pbr.last_frame_pso_compiles());
        }
        self.top_culled_scratch = top_culled;
        self.pbr_handled_scratch = pbr_handled;
        let t_after_pbr = std::time::Instant::now();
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
        let mut resolved_sun_casters: Vec<(usize, usize, bool, bool, usize)> = Vec::with_capacity(raw_sun_casters.len());
        if run_sun_shadow {
            let mut extra_slot = shadow_caster_base;
            for &(i, slot_opt, is_punch, needs_clip) in &raw_sun_casters {
                let slot = match slot_opt {
                    Some(d) => d,
                    None => {
                        let s = extra_slot;
                        extra_slot += 1;
                        let item = &scene.items[i];
                        let transform = scene.item_transform(item);
                        let uv = if let Some([su, sv]) = item.material.linear_uv_scroll {
                            [(su * scene.time).rem_euclid(1.0), (sv * scene.time).rem_euclid(1.0)]
                        } else {
                            item.material.uv_scroll.map_or([0.0, 0.0], |sc| sc.offset_at(scene.time))
                        };
                        let mut uniform = DrawUniform::zeroed();
                        uniform.model = transform.to_cols_array_2d();
                        uniform.diffuse = [1.0, 1.0, 1.0, item.material.alpha];
                        uniform.params = [0.0, 0.0, if is_punch { scene.alpha_test } else { 0.0 }, 0.0];
                        uniform.extra = [uv[0], uv[1], 0.0, 0.0];
                        uniforms[s * DRAW_STRIDE as usize..][..size_of::<DrawUniform>()].copy_from_slice(bytemuck::bytes_of(&uniform));
                        s
                    }
                };
                let bg_ptr = if is_punch {
                    self.items[i].bind_groups.first().map_or(0, |b| Arc::as_ptr(b) as usize)
                } else {
                    0
                };
                resolved_sun_casters.push((i, slot, is_punch, needs_clip, bg_ptr));
            }
            // Sort Pass 0 casters by pipeline variant and punch-through bind group so `set_pipeline`
            // runs at most 4 times instead of 1,000+ times per frame!
            resolved_sun_casters.sort_unstable_by_key(|&(_, _, is_punch, needs_clip, bg_ptr)| {
                (is_punch, needs_clip, bg_ptr)
            });
        }
        self.queue.write_buffer(&self.draw_buffer, 0, &uniforms);
        self.draw_uniforms = uniforms;
        order.sort_by(|a, b| keys[a.3].cmp(&keys[b.3]));
        // Pull hologram creature draws into a dedicated post-opaque list so each hologram runs a
        // depth-only pre-pass right before its `ONE, SRC_ALPHA` color pass (eliminating interior
        // mouth/cheek/collar self-overdraw while preserving full opaque foreground occlusion).
        // Likewise, on Telos IV Surface (`231tel`/`233tel`), pull specialized translucent ocean &
        // creek draws into a deterministic post-opaque/post-PBR/pre-particle water pass so seabed
        // caustics, coastal reefs, and wading characters ALWAYS write depth/color first!
        let mut holo_draws: Vec<(usize, usize)> = Vec::new();
        let mut telos_water_draws: Vec<(u8, telos_surface::TelosSurfaceRole, usize)> = Vec::new();
        order.retain(|&(_, _, _, d)| {
            if matches!(
                blends[d],
                Some(crate::fragment_view::BlendFunc::OneSrcAlpha | crate::fragment_view::BlendFunc::SrcAlphaOne)
            ) {
                let mut root = scene.items[draws[d].0].instance;
                for _ in 0..16 {
                    if let Some((parent, _)) = scene.instances.get(root).and_then(|inst| inst.attach) {
                        root = parent;
                    } else {
                        break;
                    }
                }
                holo_draws.push((root, d));
                false
            } else if telos_surface_active {
                let role = telos_surface::classify_surface_item(scene, &scene.items[draws[d].0]);
                if role.is_water() {
                    let sub_order = match role {
                        telos_surface::TelosSurfaceRole::OceanDeepOpen => 0,
                        telos_surface::TelosSurfaceRole::OceanShallowBay => 1,
                        telos_surface::TelosSurfaceRole::InlandCreek => 2,
                        _ => 3,
                    };
                    telos_water_draws.push((sub_order, role, d));
                    false
                } else {
                    true
                }
            } else {
                true
            }
        });
        telos_water_draws.sort_unstable_by_key(|&(sub_order, _, d)| (sub_order, d));

        if !self.post_pipelines.contains_key(&format) {
            let module = self.post_shader.take().expect("post shader");
            self.post_pipeline(format, &module);
            self.post_shader = Some(module);
        }
        // Lazily compile in parallel any mesh / particle / stencil-shadow / flare pipeline required
        // by this frame that wasn't already compiled during startup or `load_scene`.
        {
            use crate::fragment_view::BlendFunc;
            let mut need_mesh: Vec<PipelineKind> = Vec::new();
            let mut need_part: Vec<(ParticleBlend, bool)> = Vec::new();
            let mut add_mesh = |k: PipelineKind| {
                if !self.pipelines.contains_key(&k) && !need_mesh.contains(&k) {
                    need_mesh.push(k);
                }
            };
            if !holo_draws.is_empty() {
                add_mesh(PipelineKind::HologramDepthPrepass);
                for &(_, hd) in &holo_draws {
                    let k = match blends[hd] {
                        Some(BlendFunc::SrcAlphaOne) => PipelineKind::HologramSight,
                        _ => PipelineKind::Hologram,
                    };
                    add_mesh(k);
                    if let Some((_, _, _, sight_blend)) = &shell_at[hd] {
                        let sk = match sight_blend {
                            Some(BlendFunc::SrcAlphaOne) => PipelineKind::HologramSight,
                            _ => PipelineKind::Hologram,
                        };
                        add_mesh(sk);
                    }
                }
            }
            for &(stage, _, _, d) in &order {
                let i = draws[d].0;
                let item = &scene.items[i];
                let two_sided = item.material.two_sided
                    || (item.material.blending == Blend::Additive && scene.is_saber_instance(item.instance));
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
                        Blend::PunchThrough | Blend::Opaque if two_sided => PipelineKind::PunchThroughTwoSided,
                        Blend::PunchThrough | Blend::Opaque => PipelineKind::PunchThrough,
                        Blend::Normal if item.name.starts_with("__pr_tel_surf_chaos_") => {
                        PipelineKind::NormalNoDepthWriteTwoSided
                    }
                    Blend::Normal if stage == 0 || item.name.starts_with("pr_232_gas_plume_") => {
                        if two_sided {
                            PipelineKind::NormalNoDepthWriteTwoSided
                        } else {
                            PipelineKind::NormalNoDepthWrite
                        }
                    }
                        Blend::Normal if two_sided => PipelineKind::NormalTwoSided,
                        Blend::Normal => PipelineKind::Normal,
                    },
                };
                add_mesh(kind);
                if let Some((_, _, blending, sight_blend)) = &shell_at[d] {
                    let skind = match (sight_blend, blending) {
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
                    add_mesh(skind);
                }
            }
            for batch in &batches {
                let def = &scene.emitters[batch.emitter].emitter.def;
                let blend = if batch.additive { ParticleBlend::Lighten } else { def.blend };
                let k = (blend, def.two_sided);
                if !self.particle_pipelines.contains_key(&k) && !need_part.contains(&k) {
                    need_part.push(k);
                }
            }
            let need_sv = shadow_counts.is_some();
            let need_sd = shadow_counts.is_some() && !options.soft_shadows;
            let need_sfd = shadow_counts.is_some() && options.soft_shadows;
            let need_fl = !flares.is_empty();
            let compiled = self.ensure_pipelines_batch(&need_mesh, &need_part, need_sv, need_sd, need_sfd, need_fl);
            self.frame_pso_compiles = self.frame_pso_compiles.saturating_add(compiled as u16);
        }
        if self.targets.as_ref().is_none_or(|t| t.size != (width, height)) {
            self.targets = Some(Targets::new(&self.device, width, height, self.samples, &self.post_layout, &self.post_sampler, &self.post_params));
        }
        let targets = self.targets.as_ref().expect("render targets");
        let (colour_view, resolved_view, depth_view) = (&targets.colour, targets.resolved.as_ref(), &targets.depth);

        let t_after_upload = std::time::Instant::now();
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("frame") });
        // Pass 0: GPU directional sunlight shadow map (runs AFTER CPU skinning/dangly/saber
        // uploads and `RedeemedPbrGpu::prepare_frame`, BEFORE the main scene pass).
        let mut vanilla_shadow_draws = 0usize;
        let mut vanilla_shadow_tris = 0usize;
        if run_sun_shadow {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("sun_shadow_pass"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.sun_shadow.view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_bind_group(0, &self.sun_shadow.globals_group, &[]);
            // Bind pure depth-only `opaque_pipeline` (`fragment: None`, full hardware Early-Z/Hi-Z)
            // for every caster strictly below `interior_clip_z` (~90%+ of interior props/characters/floors),
            // reserving `opaque_interior_pipeline` strictly for meshes straddling the ceiling plane!
            let mut last_pipe_id: u8 = u8::MAX;
            let mut last_bg2_ptr: usize = 0;
            for &(i, slot, is_punch, needs_clip, bg_ptr) in &resolved_sun_casters {
                let gpu_item = &self.items[i];
                if gpu_item.index_count == 0 {
                    continue;
                }
                let pipe_id: u8 = match (is_punch, needs_clip) {
                    (false, false) => 0,
                    (false, true) => 1,
                    (true, false) => 2,
                    (true, true) => 3,
                };
                if is_punch {
                    let Some(bg) = gpu_item.bind_groups.first() else {
                        continue;
                    };
                    if pipe_id != last_pipe_id {
                        pass.set_pipeline(if needs_clip {
                            &self.sun_shadow.punch_interior_pipeline
                        } else {
                            &self.sun_shadow.punch_pipeline
                        });
                        last_pipe_id = pipe_id;
                    }
                    if bg_ptr != last_bg2_ptr {
                        pass.set_bind_group(2, &**bg, &[]);
                        last_bg2_ptr = bg_ptr;
                    }
                } else if pipe_id != last_pipe_id {
                    pass.set_pipeline(if needs_clip {
                        &self.sun_shadow.opaque_interior_pipeline
                    } else {
                        &self.sun_shadow.opaque_pipeline
                    });
                    last_pipe_id = pipe_id;
                }
                pass.set_bind_group(1, &self.draw_group, &[(slot as u64 * DRAW_STRIDE) as u32]);
                pass.set_vertex_buffer(0, gpu_item.vertex_buffer.slice(..));
                pass.set_index_buffer(gpu_item.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..gpu_item.index_count, 0, 0..1);
                vanilla_shadow_draws += 1;
                vanilla_shadow_tris += (gpu_item.index_count / 3) as usize;
            }
            // Skip PBR shadow casting inside the enclosed `pr_261_snowscape.glb` Polar Vision
            // sky-dome so the r=62m all-white dome never casts an overhead roof shadow onto the
            // snow floor while Exile and `pr_261_shadow` still cast crisp shadows via Pass 0!
            if !in_polar_vision
                && let Some(pbr) = &self.redeemed_pbr
            {
                pbr.draw_shadow(&mut pass);
            }
        }
        let t_after_enc_shadow = std::time::Instant::now();
        let mut vanilla_draws = 0usize;
        let mut vanilla_tris = 0usize;
        // "Soft Shadows" (soft_shadows.rs, soft_shadows_gpu.rs): when the shadow pass runs, the scene pass ends where the
        // shadows go, the volumes and the disc (ONE, ZERO) draw
        // into the cleared target, blur follows, and the second half of the scene pass starts with the
        // saved frame drawn back and the blur over it.
        let soft = options.soft_shadows && shadow_counts.is_some();
        let split = if soft { order.iter().position(|&(stage, group, _, _)| stage > 1 || (stage == 1 && group == 1)).unwrap_or(order.len()) } else { order.len() };
        let segments: &[(usize, usize, bool)] = if soft { &[(0, split, false), (split, order.len(), true)] } else { &[(0, order.len(), true)] };
        let sentinel = (u8::MAX, 0, 0.0, usize::MAX);
        let mut shadows_drawn = shadow_counts.is_none();
        let pbr_has_skybox = self.redeemed_pbr.as_ref().is_some_and(|p| p.has_skybox_draws());
        let mut pbr_skybox_drawn = !pbr_has_skybox;
        let mut pbr_drawn = self.redeemed_pbr.is_none();
        let mut telos_water_drawn = telos_water_draws.is_empty();
        let pbr_has_holos = self.redeemed_pbr.as_ref().is_some_and(|p| p.has_hologram_draws());
        let mut holos_drawn = holo_draws.is_empty() && !pbr_has_holos;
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
                    if let (Some((volume, disc_offset, disc)), Some((buffer, _)), Some(sv_pipe)) =
                        (shadow_counts, &self.shadow_vertices, self.shadow_volume_pipeline.as_ref())
                    {
                        pass.set_pipeline(sv_pipe);
                        pass.set_stencil_reference(0);
                        pass.set_vertex_buffer(0, buffer.slice(..disc_offset.max(4)));
                        pass.draw(0..volume, 0..1);
                        if disc > 0
                            && let Some(sfd_pipe) = self.soft_disc_pipeline.as_ref()
                        {
                            pass.set_pipeline(sfd_pipe);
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
            let [r, g, b] = if in_polar_vision { POLAR_VISION_FOG_COLOUR } else { options.clear };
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
            let mut last_mesh_pipe: Option<PipelineKind> = None;
            let mut last_mesh_bg2: usize = 0;
            for &(stage, group, _, d) in order[first..end].iter().chain(std::iter::once(&sentinel).filter(|_| last)) {
                // Stage 0 PBR skybox domes (e.g. `pr_tel_ascent_sky.glb`) draw right after any
                // vanilla Stage 0 items and BEFORE Stage 1 rooms & translucent cockpit glass,
                // with `depth_write = false` so foreground frames and windows layer cleanly over them.
                if !pbr_skybox_drawn && stage >= 1 {
                    pbr_skybox_drawn = true;
                    last_mesh_pipe = None;
                    last_mesh_bg2 = 0;
                    if let Some(pbr) = &self.redeemed_pbr {
                        pbr.draw_skybox(&mut pass, &self.globals_group);
                    }
                }
                // The shadows go in once the static parts are down.
                if !shadows_drawn && (stage > 1 || (stage == 1 && group == 1)) {
                    shadows_drawn = true;
                    last_mesh_pipe = None;
                    last_mesh_bg2 = 0;
                    if let (Some((volume, disc_offset, disc)), Some((buffer, _)), Some(sv_pipe)) =
                        (shadow_counts, &self.shadow_vertices, self.shadow_volume_pipeline.as_ref())
                    {
                        pass.set_pipeline(sv_pipe);
                        pass.set_stencil_reference(0);
                        pass.set_vertex_buffer(0, buffer.slice(..disc_offset.max(4)));
                        pass.draw(0..volume, 0..1);
                        if disc > 0
                            && let Some(sd_pipe) = self.shadow_disc_pipeline.as_ref()
                        {
                            pass.set_pipeline(sd_pipe);
                            pass.set_stencil_reference(crate::shadows::STENCIL_SHADOWED);
                            pass.set_bind_group(1, &self.draw_group, &[(shadow_slot as u64 * DRAW_STRIDE) as u32]);
                            pass.set_bind_group(2, &*white, &[]);
                            pass.set_vertex_buffer(0, buffer.slice(disc_offset..));
                            pass.draw(0..disc, 0..1);
                        }
                    }
                }
                // Opt-in Tier-3 `.glb` PBR characters draw with full depth-write right before
                // holograms, particles, and lightsaber blades (zero-cost no-op in vanilla mode).
                if !pbr_drawn && stage >= crate::room_gob::SABER_STAGE {
                    pbr_drawn = true;
                    last_mesh_pipe = None;
                    last_mesh_bg2 = 0;
                    if let Some(pbr) = &self.redeemed_pbr {
                        pbr.draw(&mut pass, &self.globals_group);
                    }
                }
                // Telos IV Surface (`231tel`/`233tel`) Super Mario Sunshine coastal ocean & creek
                // pass: draws right after all opaque seabed/cliffs/characters/PBR props and right
                // before splash/wake particle emitters so crystal-clear shallows reveal seabed caustics!
                if !telos_water_drawn && stage >= crate::room_gob::SABER_STAGE {
                    telos_water_drawn = true;
                    last_mesh_pipe = None;
                    last_mesh_bg2 = 0;
                    if let Some(ts) = &self.telos_surface {
                        pass.set_bind_group(0, &self.globals_group, &[]);
                        pass.set_bind_group(3, &ts.surface_group, &[]);
                        for &(_, role, wd) in &telos_water_draws {
                            let wi = draws[wd].0;
                            let wgpu_item = &self.items[wi];
                            if wgpu_item.index_count == 0 {
                                continue;
                            }
                            let Some(pipe) = ts.pipeline_for(role) else {
                                continue;
                            };
                            let Some(bg) = wgpu_item.bind_groups.first() else {
                                continue;
                            };
                            pass.set_pipeline(pipe);
                            pass.set_bind_group(1, &self.draw_group, &[(wd as u64 * DRAW_STRIDE) as u32]);
                            pass.set_bind_group(2, &**bg, &[]);
                            pass.set_vertex_buffer(0, wgpu_item.vertex_buffer.slice(..));
                            pass.set_index_buffer(wgpu_item.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                            pass.draw_indexed(0..wgpu_item.index_count, 0, 0..1);
                            vanilla_draws += 1;
                            vanilla_tris += (wgpu_item.index_count / 3) as usize;
                        }
                    }
                }
                // Hologram creatures: per-character depth-only pre-pass followed by `ONE, SRC_ALPHA`
                // color pass so only the single closest exterior hologram surface blends over the room.
                if !holos_drawn && stage >= crate::room_gob::SABER_STAGE {
                    holos_drawn = true;
                    last_mesh_pipe = None;
                    last_mesh_bg2 = 0;
                    let holo_frame = scene.gob_flags.holotex.as_ref().map_or(0, |h| {
                        let frames = h.texture.layers.len().max(1);
                        self.procedural.frame(&h.name).unwrap_or(0) % frames
                    });
                    let mut idx = 0usize;
                    while idx < holo_draws.len() {
                        let root = holo_draws[idx].0;
                        let mut end = idx + 1;
                        while end < holo_draws.len() && holo_draws[end].0 == root {
                            end += 1;
                        }
                        // Pass 1: depth-only pre-pass (`ColorWrites::empty()`, `depth_write = true`).
                        pass.set_pipeline(&self.pipelines[&PipelineKind::HologramDepthPrepass]);
                        for &(_, hd) in &holo_draws[idx..end] {
                            let hi = draws[hd].0;
                            let hgpu = &self.items[hi];
                            if hgpu.index_count == 0 {
                                continue;
                            }
                            let Some(bg) = hgpu.bind_groups.get(holo_frame).or_else(|| hgpu.bind_groups.last()) else {
                                continue;
                            };
                            pass.set_bind_group(1, &self.draw_group, &[(hd as u64 * DRAW_STRIDE) as u32]);
                            pass.set_bind_group(2, &**bg, &[]);
                            pass.set_vertex_buffer(0, hgpu.vertex_buffer.slice(..));
                            pass.set_index_buffer(hgpu.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                            pass.draw_indexed(0..hgpu.index_count, 0, 0..1);
                        }
                        // Pass 2: translucent hologram color pass (`depth_write = false`, `LessEqual`).
                        for &(_, hd) in &holo_draws[idx..end] {
                            let hi = draws[hd].0;
                            let hgpu = &self.items[hi];
                            if hgpu.index_count == 0 {
                                continue;
                            }
                            let kind = match blends[hd] {
                                Some(crate::fragment_view::BlendFunc::SrcAlphaOne) => PipelineKind::HologramSight,
                                _ => PipelineKind::Hologram,
                            };
                            let Some(bg) = hgpu.bind_groups.get(holo_frame).or_else(|| hgpu.bind_groups.last()) else {
                                continue;
                            };
                            pass.set_pipeline(&self.pipelines[&kind]);
                            pass.set_bind_group(1, &self.draw_group, &[(hd as u64 * DRAW_STRIDE) as u32]);
                            pass.set_bind_group(2, &**bg, &[]);
                            pass.set_vertex_buffer(0, hgpu.vertex_buffer.slice(..));
                            pass.set_index_buffer(hgpu.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                            pass.draw_indexed(0..hgpu.index_count, 0, 0..1);
                            if let (Some((slot, group, _, sight_blend)), Some(buffer)) = (&shell_at[hd], &hgpu.shell_buffer) {
                                let skind = match sight_blend {
                                    Some(crate::fragment_view::BlendFunc::SrcAlphaOne) => PipelineKind::HologramSight,
                                    _ => PipelineKind::Hologram,
                                };
                                pass.set_pipeline(&self.pipelines[&skind]);
                                pass.set_bind_group(1, &self.draw_group, &[(*slot as u64 * DRAW_STRIDE) as u32]);
                                pass.set_bind_group(2, &**group, &[]);
                                pass.set_vertex_buffer(0, buffer.slice(..));
                                pass.draw_indexed(0..hgpu.index_count, 0, 0..1);
                            }
                        }
                        idx = end;
                    }
                    if let Some(pbr) = &self.redeemed_pbr {
                        pbr.draw_holograms(&mut pass, &self.globals_group, self.frame_fx.force_sight);
                    }
                }
                // Particles once the Gobs are down
                // before the saber list.
                if !particles_drawn && stage >= crate::room_gob::SABER_STAGE {
                    particles_drawn = true;
                    last_mesh_pipe = None;
                    last_mesh_bg2 = 0;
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
                if gpu_item.index_count == 0 {
                    continue;
                }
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
                    Blend::PunchThrough | Blend::Opaque if two_sided => PipelineKind::PunchThroughTwoSided,
                    Blend::PunchThrough | Blend::Opaque => PipelineKind::PunchThrough,
                    Blend::Normal if item.name.starts_with("__pr_tel_surf_chaos_") => {
                        PipelineKind::NormalNoDepthWriteTwoSided
                    }
                    Blend::Normal if stage == 0 || item.name.starts_with("pr_232_gas_plume_") => {
                        if two_sided {
                            PipelineKind::NormalNoDepthWriteTwoSided
                        } else {
                            PipelineKind::NormalNoDepthWrite
                        }
                    }
                    Blend::Normal if two_sided => PipelineKind::NormalTwoSided,
                    Blend::Normal => PipelineKind::Normal,
                    },
                };
                let ts_role = if telos_surface_active {
                    telos_surface::classify_surface_item(scene, item)
                } else {
                    telos_surface::TelosSurfaceRole::Standard
                };
                if let (Some(ts), Some(ts_pipe)) = (
                    self.telos_surface.as_ref().filter(|_| telos_surface_active),
                    self.telos_surface.as_ref().and_then(|ts| ts.pipeline_for(ts_role)),
                ) {
                    pass.set_pipeline(ts_pipe);
                    pass.set_bind_group(3, &ts.surface_group, &[]);
                    last_mesh_pipe = None;
                } else if last_mesh_pipe != Some(kind) {
                    pass.set_pipeline(&self.pipelines[&kind]);
                    last_mesh_pipe = Some(kind);
                }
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
                let bg2_ptr = Arc::as_ptr(bind_group) as usize;
                if bg2_ptr != last_mesh_bg2 {
                    pass.set_bind_group(2, &**bind_group, &[]);
                    last_mesh_bg2 = bg2_ptr;
                }
                pass.set_vertex_buffer(0, gpu_item.vertex_buffer.slice(..));
                pass.set_index_buffer(gpu_item.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..gpu_item.index_count, 0, 0..1);
                vanilla_draws += 1;
                vanilla_tris += (gpu_item.index_count / 3) as usize;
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
                    if last_mesh_pipe != Some(kind) {
                        pass.set_pipeline(&self.pipelines[&kind]);
                        last_mesh_pipe = Some(kind);
                    }
                    pass.set_bind_group(1, &self.draw_group, &[(*slot as u64 * DRAW_STRIDE) as u32]);
                    let sbg_ptr = Arc::as_ptr(group) as usize;
                    if sbg_ptr != last_mesh_bg2 {
                        pass.set_bind_group(2, &**group, &[]);
                        last_mesh_bg2 = sbg_ptr;
                    }
                    pass.set_vertex_buffer(0, buffer.slice(..));
                    pass.draw_indexed(0..gpu_item.index_count, 0, 0..1);
                }
            }
            if segment == 0 && !pbr_skybox_drawn {
                pbr_skybox_drawn = true;
                if let Some(pbr) = &self.redeemed_pbr {
                    pbr.draw_skybox(&mut pass, &self.globals_group);
                }
            }
        }
        let t_after_enc_scene = std::time::Instant::now();
        // The frame-buffer glow, then the lens flares
        // : the glow reads the frame as the particles left it.
        let source = resolved_view.unwrap_or(colour_view);
        // The other frame-buffer effects (src/effects.rs), in order: a frame with only
        // the glow (or nothing) takes the plain path below, unchanged.
        // Bypass KOTOR II's per-channel `glow.wgsl` LUT bloom pass inside the `261tel`
        // Polar Vision snowscape (`in_polar_vision`) so the cool snow floor's higher blue
        // channel cannot trigger electric-blue bloom across pitch-black Atris and Exile.
        use crate::effects::{FrameEffects, FrameTarget, Pass, PassInputs};
        let effective_glow = effective_glow_enabled(options.glow, in_polar_vision);
        self.frame_fx.frame_buffer = effective_glow;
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
                    if !effective_glow {
                        continue;
                    }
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
                if let Some(fl_pipe) = self.flare_pipeline.as_ref() {
                    pass.set_pipeline(fl_pipe);
                    pass.set_bind_group(1, &self.draw_group, &[(shadow_slot as u64 * DRAW_STRIDE) as u32]);
                    pass.set_vertex_buffer(0, buffer.slice(..));
                    for (k, group) in flare_groups.iter().enumerate() {
                        pass.set_bind_group(2, &**group, &[]);
                        pass.draw(k as u32 * 6..k as u32 * 6 + 6, 0..1);
                    }
                }
            }
        }
        if !fancy && effective_glow {
            let glow = self.glow.get_or_insert_with(|| crate::glow::Glow::new(&self.device, &self.queue, self.samples, Some(DEPTH_FORMAT), COLOUR_FORMAT));
            glow.prepare(&self.device, &self.queue, &mut encoder, source, (width, height));
        }
        if !fancy && (effective_glow || !flares.is_empty()) {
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
            if let (true, Some(glow)) = (effective_glow, &self.glow) {
                glow.composite(&mut pass);
            }
            if let (Some((buffer, _)), false) = (&self.flare_vertices, flares.is_empty()) {
                pass.set_bind_group(0, &self.globals_group, &[]);
                if let Some(fl_pipe) = self.flare_pipeline.as_ref() {
                    pass.set_pipeline(fl_pipe);
                    pass.set_bind_group(1, &self.draw_group, &[(shadow_slot as u64 * DRAW_STRIDE) as u32]);
                    pass.set_vertex_buffer(0, buffer.slice(..));
                    for (k, group) in flare_groups.iter().enumerate() {
                        pass.set_bind_group(2, &**group, &[]);
                        pass.draw(k as u32 * 6..k as u32 * 6 + 6, 0..1);
                    }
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
        let t_before_submit = std::time::Instant::now();
        self.queue.submit([encoder.finish()]);
        let t_end = std::time::Instant::now();
        self.raw_sun_casters_scratch = raw_sun_casters;
        self.draws_scratch = draws;
        self.order_scratch = order;
        self.blends_scratch = blends;

        let prep_ms = (t_after_prep - t_frame_start).as_secs_f64() * 1000.0;
        let skin_ms = (t_after_skin - t_after_prep).as_secs_f64() * 1000.0;
        let unif_ms = (t_after_uniforms - t_after_skin).as_secs_f64() * 1000.0;
        let pbr_ms = (t_after_pbr - t_after_uniforms).as_secs_f64() * 1000.0;
        let up_ms = (t_after_upload - t_after_pbr).as_secs_f64() * 1000.0;
        let sh_ms = (t_after_enc_shadow - t_after_upload).as_secs_f64() * 1000.0;
        let sc_ms = (t_after_enc_scene - t_after_enc_shadow).as_secs_f64() * 1000.0;
        let post_ms = (t_before_submit - t_after_enc_scene).as_secs_f64() * 1000.0;
        let sub_ms = (t_end - t_before_submit).as_secs_f64() * 1000.0;
        let tot_gpu_cpu = (t_end - t_frame_start).as_secs_f64() * 1000.0;
        let pbr_stats = self.redeemed_pbr.as_ref().map(|p| p.fast_frame_stats()).unwrap_or_default();
        self.last_telemetry = crate::perf_telemetry::GpuFrameTelemetry {
            gpu_cpu_ms: tot_gpu_cpu as f32,
            prep_ms: prep_ms as f32,
            skin_ms: skin_ms as f32,
            unif_ms: unif_ms as f32,
            pbr_prep_ms: pbr_ms as f32,
            pbr_skin_ms: pbr_stats.skin_ms as f32,
            pbr_lights_ms: pbr_stats.lights_ms as f32,
            upload_ms: up_ms as f32,
            enc_shadow_ms: sh_ms as f32,
            enc_scene_ms: sc_ms as f32,
            enc_post_ms: post_ms as f32,
            submit_ms: sub_ms as f32,
            vanilla_draws: vanilla_draws as u32,
            vanilla_tris: vanilla_tris as u32,
            vanilla_shadow_draws: vanilla_shadow_draws as u32,
            vanilla_shadow_tris: vanilla_shadow_tris as u32,
            pbr_draws: pbr_stats.draws as u32,
            pbr_tris: pbr_stats.tris as u32,
            pbr_shadow_draws: pbr_stats.shadow_draws as u32,
            pbr_shadow_tris: pbr_stats.shadow_tris as u32,
            pbr_instances: pbr_stats.active_instances as u32,
            pbr_skinned_instances: pbr_stats.skinned_instances as u32,
            pbr_skinned_verts: pbr_stats.skinned_verts as u32,
            dynamic_pbr_mounts: self.frame_dynamic_pbr_mounts,
            pso_compiles: self.frame_pso_compiles,
            texture_uploads: self.frame_texture_uploads,
        };
        if prof {
            self.profile.frames += 1;
            if tot_gpu_cpu > 8.0 {
                eprintln!(
                    "  [gpu-hitch f={}] gpu_cpu={tot_gpu_cpu:.2}ms (prep={prep_ms:.2} skin={skin_ms:.2} unif={unif_ms:.2} pbr={pbr_ms:.2} up+pipe={up_ms:.2} enc_sh={sh_ms:.2} enc_sc={sc_ms:.2} post={post_ms:.2} submit={sub_ms:.2} draws={vanilla_draws}/{vanilla_shadow_draws})",
                    self.profile.frames
                );
            }
            self.profile.prep_ms += prep_ms;
            self.profile.skin_ms += skin_ms;
            self.profile.uniform_ms += unif_ms;
            self.profile.pbr_prep_ms += pbr_ms;
            self.profile.upload_ms += up_ms;
            self.profile.enc_shadow_ms += sh_ms;
            self.profile.enc_scene_ms += sc_ms;
            self.profile.enc_post_ms += post_ms;
            self.profile.submit_ms += sub_ms;
            self.profile.vanilla_draws = vanilla_draws;
            self.profile.vanilla_tris = vanilla_tris;
            self.profile.vanilla_shadow_draws = vanilla_shadow_draws;
            self.profile.vanilla_shadow_tris = vanilla_shadow_tris;
            self.profile.pbr_skin_ms += pbr_stats.skin_ms;
            self.profile.pbr_lights_ms += pbr_stats.lights_ms;
        }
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
        self.profile = FrameProfile::default();
        let prof = profile_frame_enabled();
        let mut update_ms = 0.0f64;
        let mut render_cpu_ms = 0.0f64;
        let mut gpu_wait_ms = 0.0f64;
        let start = std::time::Instant::now();
        let t0 = scene.time;
        for i in 0..frames {
            let tu = prof.then(std::time::Instant::now);
            scene.update(t0 + i as f32 / 60.0);
            let tr = prof.then(std::time::Instant::now);
            self.render(scene, camera, options, &view, COLOUR_FORMAT);
            let tw = prof.then(std::time::Instant::now);
            let _ = self.device.poll(wgpu::PollType::Wait);
            if let (Some(u), Some(r), Some(w)) = (tu, tr, tw) {
                let end = std::time::Instant::now();
                update_ms += (r - u).as_secs_f64() * 1000.0;
                render_cpu_ms += (w - r).as_secs_f64() * 1000.0;
                gpu_wait_ms += (end - w).as_secs_f64() * 1000.0;
            }
        }
        let avg = start.elapsed().as_secs_f64() * 1000.0 / frames.max(1) as f64;
        if prof {
            let n = self.profile.frames.max(1) as f64;
            let pbr = self.redeemed_pbr.as_ref().map(|p| p.frame_stats()).unwrap_or_default();
            let total_draws = self.profile.vanilla_draws + pbr.draws;
            let total_tris = self.profile.vanilla_tris + pbr.tris;
            let total_sh_draws = self.profile.vanilla_shadow_draws + pbr.shadow_draws;
            let total_sh_tris = self.profile.vanilla_shadow_tris + pbr.shadow_tris;
            eprintln!(
                "[profile {}] total={:.2}ms | scene.update={:.2}ms | render_cpu={:.2}ms (prep={:.2} skin={:.2} unif={:.2} pbr={:.2}[skin={:.2} lights={:.2}] up={:.2} enc_sh={:.2} enc_sc={:.2} enc_post={:.2} submit={:.2}) | gpu_wait={:.2}ms",
                scene.area_module,
                avg,
                update_ms / n,
                render_cpu_ms / n,
                self.profile.prep_ms / n,
                self.profile.skin_ms / n,
                self.profile.uniform_ms / n,
                self.profile.pbr_prep_ms / n,
                self.profile.pbr_skin_ms / n,
                self.profile.pbr_lights_ms / n,
                self.profile.upload_ms / n,
                self.profile.enc_shadow_ms / n,
                self.profile.enc_scene_ms / n,
                self.profile.enc_post_ms / n,
                self.profile.submit_ms / n,
                gpu_wait_ms / n,
            );
            eprintln!(
                "[counts {}] insts={} items={} lights={} emitters={} | MAIN draws={} (van={} pbr={}) tris={} (van={} pbr={}) | SHADOW draws={} (van={} pbr={}) tris={} (van={} pbr={}) | PBR insts={} skinned={}({}v) tmpl={} imgs={} vram={:.1}MB | van_tex={}",
                scene.area_module,
                scene.instances.len(),
                scene.items.len(),
                scene.lights.len(),
                scene.emitters.len(),
                total_draws,
                self.profile.vanilla_draws,
                pbr.draws,
                total_tris,
                self.profile.vanilla_tris,
                pbr.tris,
                total_sh_draws,
                self.profile.vanilla_shadow_draws,
                pbr.shadow_draws,
                total_sh_tris,
                self.profile.vanilla_shadow_tris,
                pbr.shadow_tris,
                pbr.active_instances,
                pbr.skinned_instances,
                pbr.skinned_verts,
                pbr.unique_templates,
                pbr.unique_images,
                pbr.image_vram_bytes as f64 / (1024.0 * 1024.0),
                self.textures.len(),
            );
        }
        avg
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
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(rgba).map_err(|e| e.to_string())
}

struct PreparedTextureData {
    data: Vec<u8>,
    levels: u32,
    layer_count: u32,
    is_dynamic: bool,
    may_be_procedural: bool,
}

fn prepare_texture_upload_data(texture: &LoadedTexture, frame: usize) -> PreparedTextureData {
    use tsl_formats::texture::PixelFormat;
    let t = &texture.texture;
    let layers: Vec<usize> = if t.cube { (0..6).collect() } else { vec![frame.min(t.layers.len().saturating_sub(1))] };
    let is_dynamic = !t.cube && texture.name.to_ascii_lowercase().starts_with("pr_dyn_");
    let may_be_procedural = !t.cube
        && !is_dynamic
        && (t.txi.as_deref().is_some_and(|s| s.to_ascii_lowercase().contains("proceduretype"))
            || texture.txi.get("proceduretype").is_some());

    let min_layer_levels = layers
        .iter()
        .map(|&l| t.layers.get(l).map_or(0, Vec::len))
        .min()
        .unwrap_or(0);
    let levels = if is_dynamic {
        1usize
    } else {
        min_layer_levels.min(full_chain(t.width, t.height) as usize).max(1)
    };

    let mut total_bytes = 0usize;
    for level in 0..levels {
        let (w, h) = t.level_dimensions(level);
        total_bytes += (w as usize) * (h as usize) * 4;
    }
    total_bytes *= layers.len();

    let mut data = Vec::with_capacity(total_bytes);
    for &layer_idx in &layers {
        for level in 0..levels {
            let (w, h) = t.level_dimensions(level);
            let expected = (w as usize) * (h as usize) * 4;
            if t.format == PixelFormat::Rgba
                && let Some(raw) = t.layers.get(layer_idx).and_then(|l| l.get(level))
                && raw.len() >= expected
            {
                data.extend_from_slice(&raw[..expected]);
            } else {
                match t.rgba(layer_idx, level) {
                    Ok(bytes) if bytes.len() >= expected => data.extend_from_slice(&bytes[..expected]),
                    _ => data.extend(std::iter::repeat_n(255u8, expected)),
                }
            }
        }
    }

    PreparedTextureData {
        data,
        levels: levels as u32,
        layer_count: layers.len() as u32,
        is_dynamic,
        may_be_procedural,
    }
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
    let mut lights_buf: [Option<(&crate::scene::Light, Vec3)>; MAX_LIGHTS] = [None; MAX_LIGHTS];
    let lights_len = scene.fill_lights_for_cached(frame_lights, item, centre, radius, &mut lights_buf);
    let mut gpu_lights = [GpuLight::zeroed(); MAX_LIGHTS];
    for (slot, entry) in lights_buf[..lights_len].iter().enumerate() {
        let Some((light, colour)) = *entry else { continue };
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
    // Grass: the cell's distance fade is the material diffuse alpha.
    let alpha = match item.grass {
        Some((centre, radius)) => crate::grass::fade_for_module(&scene.area_module, camera, centre, radius),
        None => gob_alpha,
    };
    let alpha_ref = if item.grass.is_some() {
        crate::grass::ALPHA_TEST
    } else if m.blending == Blend::PunchThrough {
        if alpha < 0.99 { scene.alpha_test * alpha } else { scene.alpha_test }
    } else if m.blending == Blend::Opaque || m.envmap.is_some() {
        -1.0
    } else {
        0.0
    };
    // ProceduralAnimateHierarchy's steps (src/uv_anim.rs), or linear marquee scroll when set.
    let uv = if let Some([su, sv]) = m.linear_uv_scroll {
        [(su * scene.time).rem_euclid(1.0), (sv * scene.time).rem_euclid(1.0)]
    } else {
        m.uv_scroll.map_or([0.0, 0.0], |s| s.offset_at(scene.time))
    };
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
    let is_hologram_gob = item.is_object && scene.gob_flags.hologram(item.instance);
    let hide_in_holograms = scene
        .instances
        .get(item.instance)
        .and_then(|i| i.model.nodes.get(item.node))
        .and_then(|n| n.mesh())
        .is_some_and(|mesh| mesh.hide_in_holograms)
        || (is_hologram_gob && is_hologram_interior_oral_mesh(&item.name));
    let mut fragment = crate::fragment_view::fragment(&FragmentInputs {
        function: DrawFunction::for_material(tint.1, m.lightmap.is_some(), m.envmap.is_some(), m.blending == Blend::Opaque && m.water_alpha >= 1.0),
        tint: tint.1,
        tint_colour: tint.0.to_array(),
        sight: if item.is_object { scene.gob_flags.sight(item.instance) } else { None },
        force_sight,
        time: (scene.time.max(0.0) * 1000.0) as u32,
        hologram: is_hologram_gob,
        nv2x: scene.gob_flags.nv2x,
        hide_in_holograms,
    });
    // Dedicated per-fragment system-star orbital shading for `154har` exterior warships (17),
    // Prime Malachor V planet globe (18), ILM thrusters (19), Fresnel shields (20), soft-edge
    // plasma explosion billboards (21), and solid opaque tactical holoprojector (22) —
    // keeps interior bridge rooms & crew untouched.
    let space_mode = if !force_sight && !fragment.hologram && scene.space_sun.is_some() {
        crate::scene::space_lit_mode(&item.name, m.blending)
    } else {
        0
    };
    if space_mode != 0
        && let Some(sun) = scene.space_sun
    {
        let dmg = scene.instances.get(item.instance).map_or(0.0, |i| i.trauma.burn);
        fragment.code = match space_mode {
            2 => 18,
            3 => 19,
            4 => 20,
            5 => 21,
            6 => 22,
            _ => 17,
        };
        fragment.c1 = [sun.sun_dir.x, sun.sun_dir.y, sun.sun_dir.z, dmg];
        fragment.c7 = [sun.planet_dir.x, sun.planet_dir.y, sun.planet_dir.z, sun.sun_intensity];
    }
    // A skin on an NV2x-level card is RenderSkinnedVP's (src/skin_vp.rs): outside Force sight and holograms, the
    // plain skin in a fogged scene binds mode 3 and the environment-mapped one 0x14 (RenderEnvironmentMapped(r, 1, 1)
    // on the reference), each fogging by hand: GL_FOG off, the scene's fog colour as env[1], the program's fog factor.
    // TSL_SKIN_VP=0 draws them as tri-mesh parts (the draw before, for comparing).
    let mut skin_fog = None;
    if item.skin.is_some() && scene.gob_flags.nv2x && !force_sight && !fragment.hologram && alpha >= 0.99 && skin_vp_on() {
        let (eff_fog_colour, eff_fog_near, eff_fog_far, fog_on) = effective_fog(lighting, options, camera);
        let reference = crate::skin_vp::reference_fragment(m.envmap.as_ref().map(|t| t.texture.cube), fog_on, eff_fog_near, eff_fog_far);
        if let Some(mode) = reference.mode {
            let mut inputs = crate::arb_dispatch::ArbInputs::default();
            for (k, p) in inputs.programs.0.iter_mut().enumerate() {
                *p = crate::arb_dispatch::PROGRAM_BASE + 4 * k as u32;
            }
            let state = crate::arb_dispatch::mode_state(mode, [0; 4], &inputs, &[]);
            fragment.code = crate::arb_dispatch::wgsl_code(state.program.filter(|&p| p != 0));
            fragment.c1 = Vec3::from(eff_fog_colour).extend(1.0).to_array();
        }
        skin_fog = reference.fog;
    }
    // Vanilla fp_holo / fp_holo_sight (ARB_fragment_program) has no ARB_fog_linear option and is unfogged.
    let fogged = fogged && skin_fog.is_none() && !fragment.hologram && space_mode == 0;
    // Faded/stealthed objects (`SetAlpha` < 1.0, e.g. Stealth Mode 0.35) must switch from
    // `REPLACE` (`PipelineKind::PunchThrough`) to `SRC_ALPHA, ONE_MINUS_SRC_ALPHA` (`PipelineKind::Normal`)
    // while keeping `blend = 2.0` on opaque/punch-through materials so `shader.wgsl` writes
    // `draw.diffuse.a` directly (ignoring reflectivity/bump alpha masks in `tex.a`).
    let faded_object = item.is_object
        && item.grass.is_none()
        && alpha < 0.99
        && m.blending != Blend::Additive
        && fragment.blend.is_none();
    if faded_object {
        fragment.blend = Some(crate::fragment_view::BlendFunc::SrcAlphaOneMinusSrcAlpha);
    }
    let blend = match m.blending {
        Blend::PunchThrough | Blend::Opaque if faded_object => 2.0,
        // A blend the draw sets in place of the material's leaves the alpha alone.
        _ if fragment.blend.is_some() => 0.0,
        Blend::Normal => 0.0,
        Blend::Additive => 1.0,
        Blend::PunchThrough | Blend::Opaque => 2.0,
    };
    let shadow_apparition = is_shadow_apparition(scene, item.instance);
    let (trauma_vec, wounds_arr) = if shadow_apparition {
        ([0.0, 0.0, 0.0, -1.0], [[0.0; 4]; 4])
    } else if item.is_object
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
        params: [if m.lightmap.is_some() { 1.0 } else { 0.0 }, env_mode, alpha_ref, lights_len as f32],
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
        sun_flags: {
            let inst = scene.instances.get(item.instance);
            let is_char = inst.is_some_and(|i| {
                matches!(i.placed.kind, crate::area::ObjectKind::Creature | crate::area::ObjectKind::Item)
                    || crate::gobhits::class_word(&i.model) & u16::from(crate::room_gob::CLASS_CHARACTER) != 0
            });
            let is_sky = item.is_skybox_bg
                || (!item.is_object
                    && item.material.background
                    && inst.is_some_and(|i| crate::room_gob::is_skybox_background_mesh(item, i)));
            let is_env_non_char = if !is_char && !is_sky && item.grass.is_none() { 1.0 } else { 0.0 };
            let receive_sun = if m.receive_sun_shadow && !is_sky { 1.0 } else { 0.0 };
            [is_env_non_char, m.uv_pulse_hz, m.neon_emissive_boost, receive_sun]
        },
        polar_snow: crate::weather::polar_snow::polar_snow_draw_params(
            scene,
            item.instance,
            trauma_vec[3] > 0.5,
        ),
    };
    (uniform, fragment)
}

/// Center XY of the Telos Polar Plateau (`261tel`) "The White Silence" Polar Vision snowscape.
pub(crate) const POLAR_VISION_CENTER_XY: [f32; 2] = [400.0, 400.0];
/// Ethereal bloom-safe snow-white fog colour inside the Polar Vision snowscape.
pub(crate) const POLAR_VISION_FOG_COLOUR: [f32; 3] = [0.78, 0.80, 0.83];
/// Snow-white fog start distance inside the Polar Vision snowscape (metres).
pub(crate) const POLAR_VISION_FOG_NEAR: f32 = 15.0;
/// Snow-white fog end distance inside the Polar Vision snowscape (metres).
pub(crate) const POLAR_VISION_FOG_FAR: f32 = 52.0;

/// True when the camera sits inside the elevated `261tel` Polar Vision snowscape arena
/// (`dist_xy(camera, (400, 400)) < 85m` and `camera.z > 90m`).
pub(crate) fn is_in_polar_vision(camera_pos: Vec3) -> bool {
    let dx = camera_pos.x - POLAR_VISION_CENTER_XY[0];
    let dy = camera_pos.y - POLAR_VISION_CENTER_XY[1];
    (dx * dx + dy * dy) < (85.0 * 85.0) && camera_pos.z > 90.0
}

/// Resolves active fog parameters, overriding to endless ethereal snow-white while the camera is
/// inside the `261tel` Polar Vision snowscape (`is_in_polar_vision`).
pub(crate) fn effective_fog(
    lighting: &crate::area::ActiveLighting,
    options: &Options,
    camera_pos: Vec3,
) -> ([f32; 3], f32, f32, bool) {
    if is_in_polar_vision(camera_pos) {
        (
            POLAR_VISION_FOG_COLOUR,
            POLAR_VISION_FOG_NEAR,
            POLAR_VISION_FOG_FAR,
            options.fog != FogMode::Off,
        )
    } else {
        (
            lighting.fog_colour,
            lighting.fog_near,
            lighting.fog_far,
            lighting.fog_on && options.fog != FogMode::Off,
        )
    }
}

/// True when `instance` (or its root attachment ancestor via `scene.top_instance`, e.g. an
/// attached head/hair mesh) belongs to the pitch-black `261tel` shadow apparition `pr_261_shadow`.
pub(crate) fn is_shadow_apparition(scene: &Scene, instance: usize) -> bool {
    let matches_shadow = |idx: usize| {
        scene
            .instances
            .get(idx)
            .is_some_and(|i| i.placed.template.eq_ignore_ascii_case("pr_261_shadow"))
    };
    if matches_shadow(instance) {
        return true;
    }
    let top = scene.top_instance(instance);
    top != instance && matches_shadow(top)
}

/// Interior oral sub-meshes (`teeth*`, `tongue*`, `gum*`) that Obsidian marked `hide_in_holograms`
/// on native KOTOR II heads (`P_BAODURH`, `PFHB04`, `PFHC03`) but left unflagged on KOTOR I ported
/// heads (`PFHC02`, `PFHA05`, `PFHC05`, `PFHH02`), causing an X-ray "two mouths" artifact in holograms.
pub(crate) fn is_hologram_interior_oral_mesh(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    low.contains("teeth") || low.contains("tongue") || low.contains("gum")
}

#[cfg(test)]
mod hologram_oral_tests {
    use super::{
        POLAR_VISION_FOG_COLOUR, POLAR_VISION_FOG_FAR, POLAR_VISION_FOG_NEAR, effective_fog,
        is_hologram_interior_oral_mesh, is_in_polar_vision, is_shadow_apparition,
    };

    #[test]
    fn hides_interior_oral_meshes_on_unflagged_kotor1_hologram_heads() {
        for oral in ["teethUpr", "teethLwr", "tongue", "teethLa01", "teethUa01", "teethupper", "teethlower", "Tongue_Geo", "gums"] {
            assert!(is_hologram_interior_oral_mesh(oral), "{oral} must be hidden in holograms");
        }
        for keep in ["head", "Head_Geo", "Bangs", "eyeRA", "eyeLA", "eyeRlid", "eyeLlid", "torso", "RArm", "LArm"] {
            assert!(!is_hologram_interior_oral_mesh(keep), "{keep} must remain visible in holograms");
        }
    }

    #[test]
    fn polar_vision_detection_and_fog_override_boundaries() {
        use super::{FogMode, Options};
        use glam::Vec3;

        assert!(is_in_polar_vision(Vec3::new(400.0, 400.0, 120.0)));
        assert!(is_in_polar_vision(Vec3::new(460.0, 400.0, 121.5)));
        assert!(!is_in_polar_vision(Vec3::new(42.0, 24.0, 18.11)), "261tel plateau rift must stay normal");
        assert!(!is_in_polar_vision(Vec3::new(400.0, 400.0, 89.0)), "below Z=90m must stay normal");
        assert!(!is_in_polar_vision(Vec3::new(486.0, 400.0, 120.0)), "beyond 85m XY must stay normal");

        let mut lighting = crate::scene::Scene::blank().lighting;
        lighting.fog_on = true;
        lighting.fog_colour = [0.34, 0.42, 0.52];
        lighting.fog_near = 62.0;
        lighting.fog_far = 310.0;
        let opts = Options {
            width: 64,
            height: 64,
            samples: 1,
            fog: FogMode::Game,
            gamma: 1.0,
            clear: [0.1, 0.1, 0.15],
            glow: false,
            soft_shadows: false,
        };
        let (fc, fn_, ff, on) = effective_fog(&lighting, &opts, Vec3::new(400.0, 391.0, 121.5));
        assert_eq!(fc, POLAR_VISION_FOG_COLOUR);
        assert_eq!(fn_, POLAR_VISION_FOG_NEAR);
        assert_eq!(ff, POLAR_VISION_FOG_FAR);
        assert!(on);

        let (pc, pn, pf, pon) = effective_fog(&lighting, &opts, Vec3::new(42.0, 24.0, 18.11));
        assert_eq!(pc, [0.34, 0.42, 0.52]);
        assert_eq!(pn, 62.0);
        assert_eq!(pf, 310.0);
        assert!(pon);
    }

    #[test]
    fn shadow_apparition_detects_template_and_propagates_to_attached_head() {
        use crate::area::{ObjectKind, Placed};
        use crate::scene::Scene;
        use std::rc::Rc;

        let ascii = "newmodel p_atrisbb\nbeginmodelgeom p_atrisbb\nnode dummy p_atrisbb\nparent NULL\nendnode\nendmodelgeom p_atrisbb\ndonemodel p_atrisbb\n";
        let model = Rc::new(tsl_formats::mdl::Model::parse_ascii(ascii.as_bytes()).expect("mdl"));
        let mut scene = Scene::blank();
        let mk = |template: &str| Placed {
            kind: ObjectKind::Creature,
            object: None,
            model: "p_atrisbb".into(),
            position: [400.0, 407.0, 120.0],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: template.into(),
            weapons: Vec::new(),
            client: None,
        };
        let body_idx = scene.add_instance_for_test(Rc::clone(&model), mk("pr_261_shadow"), None, false);
        let head_idx = scene.add_instance_for_test(Rc::clone(&model), mk("p_atrish"), Some((body_idx, 0)), false);
        let normal_idx = scene.add_instance_for_test(model, mk("c_hk50"), None, false);

        assert!(is_shadow_apparition(&scene, body_idx), "root pr_261_shadow must match");
        assert!(is_shadow_apparition(&scene, head_idx), "attached child head must inherit shadow apparition");
        assert!(!is_shadow_apparition(&scene, normal_idx), "normal creatures must never match");
    }

    #[test]
    fn gpu_shadow_apparition_renders_pitch_black_against_polar_vision_white() {
        use super::{FogMode, Gpu, Options};
        use crate::area::{ObjectKind, Placed};
        use crate::camera::Camera;
        use crate::scene::{Blend, DrawItem, Geometry, Material, Scene};
        use glam::Vec3;
        use std::rc::Rc;

        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let Ok(mut gpu) = pollster::block_on(Gpu::new(&instance, None, 1)) else {
            return;
        };
        let mut scene = Scene::blank();
        scene.lighting.fog_on = true;
        scene.lighting.fog_colour = [0.34, 0.42, 0.52];
        scene.lighting.fog_near = 62.0;
        scene.lighting.fog_far = 310.0;
        scene.lighting.sun_map_enabled = true;
        scene.lighting.sun_intensity = 0.9;
        scene.lighting.diffuse = [0.56, 0.64, 0.74];
        scene.lighting.sun_direction = Vec3::new(0.58, 0.62, 0.53).normalize().to_array();

        let ascii = "newmodel p_atrisbb\nbeginmodelgeom p_atrisbb\nnode dummy p_atrisbb\nparent NULL\nendnode\nendmodelgeom p_atrisbb\ndonemodel p_atrisbb\n";
        let model = Rc::new(tsl_formats::mdl::Model::parse_ascii(ascii.as_bytes()).expect("mdl"));
        let placed = Placed {
            kind: ObjectKind::Creature,
            object: None,
            model: "p_atrisbb".into(),
            position: [400.0, 404.0, 120.0],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: "pr_261_shadow".into(),
            weapons: Vec::new(),
            client: None,
        };
        let inst_idx = scene.add_instance_for_test(model, placed, None, false);
        let xform = glam::Mat4::from_translation(Vec3::new(400.0, 404.0, 120.0));
        scene.instances[inst_idx].base = xform;
        scene.instances[inst_idx].world[0] = xform;
        scene.instances[inst_idx].force_visible = true;
        scene.items.push(DrawItem {
            instance: inst_idx,
            node: 0,
            name: "atris_robe".into(),
            geometry: Rc::new(Geometry {
                positions: vec![
                    [-0.8, 0.0, 0.0],
                    [0.8, 0.0, 0.0],
                    [0.8, 0.0, 1.8],
                    [-0.8, 0.0, 1.8],
                ],
                normals: vec![[0.0, -1.0, 0.0]; 4],
                uv0: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                uv1: vec![[0.0, 0.0]; 4],
                indices: vec![0, 1, 2, 0, 2, 3],
            }),
            skin: None,
            material: Material {
                diffuse: Vec3::ONE,
                ambient: Vec3::ONE,
                self_illum: Vec3::ONE,
                blending: Blend::Opaque,
                ..Default::default()
            },
            is_object: true,
            tweak: None,
            affected_by_fog: true,
            grass: None,
            dangly: None,
            is_skybox_bg: false,
        });

        gpu.load_scene(&scene);
        // Camera inside Polar Vision (`[400, 398, 121]`, 6m south of `pr_261_shadow`, well inside fog_near=15m).
        let cam = Camera::looking_at(Vec3::new(400.0, 398.0, 121.0), Vec3::new(400.0, 404.0, 120.9));
        let opts = Options {
            width: 64,
            height: 64,
            samples: 1,
            fog: FogMode::Game,
            gamma: 1.0,
            clear: [0.05, 0.05, 0.10],
            glow: false,
            soft_shadows: false,
        };
        let rgba = gpu.render_rgba(&scene, &cam, &opts, &mut |_, _, _, _| {}).expect("render_rgba");
        assert!(!gpu.is_device_lost(), "shadow apparition render must have zero wgpu validation errors");
        // Center pixel hits `pr_261_shadow` (even with white diffuse/ambient/emissive!) -> pitch-black void.
        let center_off = (32 * 64 + 32) * 4;
        let center = &rgba[center_off..center_off + 3];
        assert!(
            center[0] < 24 && center[1] < 24 && center[2] < 32,
            "shadow apparition center must be pitch-black void, got {center:?}"
        );
        // Corner pixel hits Polar Vision snow-white background override (`[0.78, 0.80, 0.83]` ~= [199, 204, 212]).
        let corner = &rgba[0..3];
        assert!(
            corner[0] > 180 && corner[1] > 185 && corner[2] > 195,
            "Polar Vision background must clear to ethereal snow-white, got {corner:?}"
        );
    }

    #[test]
    fn frustum_culling_perspective_and_ortho_box_match_clip_bounds() {
        use super::Frustum;
        use crate::camera::Camera;
        use glam::{Mat4, Vec3};

        // Perspective camera at origin looking along +Y.
        let cam = Camera::looking_at(Vec3::ZERO, Vec3::new(0.0, 10.0, 0.0));
        let vp = cam.projection(16.0 / 9.0) * cam.view();
        let f = Frustum::from_view_proj(vp);
        assert!(f.intersects_sphere(Vec3::new(0.0, 15.0, 0.0), 1.0), "ahead in frustum");
        assert!(!f.intersects_sphere(Vec3::new(0.0, -5.0, 0.0), 1.0), "behind camera must cull");
        assert!(!f.intersects_sphere(Vec3::new(40.0, 5.0, 0.0), 1.0), "far to side must cull");
        assert!(f.intersects_sphere(Vec3::new(0.0, 0.0, 0.0), 1.0), "straddling near plane stays visible");

        // Orthographic sun shadow box centered on (10, 20, 0) with half-extent 30m.
        let sun_vp = crate::sun_shadow::compute_sun_view_proj(
            Vec3::new(10.0, 20.0, 0.0),
            Vec3::new(0.3, -0.2, 0.93).normalize(),
            30.0,
        );
        let sf = Frustum::from_view_proj(sun_vp);
        assert!(sf.intersects_sphere(Vec3::new(12.0, 22.0, 1.0), 1.5), "inside shadow box");
        assert!(!sf.intersects_sphere(Vec3::new(150.0, 20.0, 0.0), 2.0), "far outside shadow box must cull");

        // World Z bounds under rotation + translation stay exact.
        let xf = Mat4::from_rotation_translation(glam::Quat::from_rotation_z(1.0), Vec3::new(5.0, 6.0, 2.0));
        let (wc, wr, zmin, zmax) = Frustum::transform_bounds_sphere(xf, Vec3::new(-1.0, -1.0, 0.0), Vec3::new(1.0, 1.0, 2.0), 0.0);
        assert!((wc.z - 3.0).abs() < 1e-4);
        assert!((zmin - 2.0).abs() < 1e-4 && (zmax - 4.0).abs() < 1e-4);
        assert!(wr >= 1.73);
    }

    #[test]
    fn round10_attached_heads_and_gui_preview_scenes_never_frustum_cull() {
        use super::{frustum_cull_pad, should_skip_frustum_cull};
        // Attached heads/hair/helmets/weapons (`inst.attach.is_some()`) MUST NEVER be frustum-culled
        // independently of their parent creature (fixes Corrun Falt head pop in 207tel & Atton head
        // in Party Select!).
        assert!(should_skip_frustum_cull(false, false, true, false, 0.25));
        // GUI 3D character/party/equipment previews (`scene.area_module.is_empty()`) MUST NEVER cull.
        assert!(should_skip_frustum_cull(false, false, false, true, 0.50));
        // Normal unattached world meshes still frustum-cull cleanly.
        assert!(!should_skip_frustum_cull(false, false, false, false, 1.0));
        // Creatures get generous >= 1.50m frustum padding for seated/combat animations.
        let pad_creature = frustum_cull_pad(true, false, false, false, 0.8);
        assert!(pad_creature >= 1.50, "creature pad must be >= 1.50m, got {pad_creature}");
        assert!(frustum_cull_pad(false, false, false, false, 1.0) <= 0.10);
    }

    /// Adversarial live-GPU falsification test for `#403` (Corrun Falt head disappearing in `207tel`)
    /// and `#406` (Atton's face missing on Party Select `gui_scene.rs` in Light Side upward-looking pose):
    /// renders an attached `headhook` head whose local rest vertices are intentionally shifted so a
    /// naive frustum test on the head's unattached origin would cull it, across BOTH a tilted/upward
    /// world camera in `"207tel"` AND an empty-module GUI preview scene (`""`), verifying real GPU
    /// pixels draw the bright head cleanly!
    #[test]
    fn gpu_attached_head_and_gui_preview_render_at_extreme_upward_tilt() {
        use crate::area::{ObjectKind, Placed};
        use crate::camera::Camera;
        use crate::scene::{Blend, DrawItem, Geometry, Material, Scene};
        use glam::{Mat4, Vec3};
        use std::rc::Rc;

        let instance = crate::gpu::preferred_wgpu_instance();
        let Ok(mut gpu) = pollster::block_on(crate::gpu::Gpu::new(&instance, None, 1)) else {
            return;
        };
        let dummy_model = |name: &str| {
            Rc::new(tsl_formats::mdl::Model {
                game: tsl_formats::mdl::Game::Kotor2,
                function_pointers: tsl_formats::mdl::Game::KOTOR2_MODEL,
                name: name.into(),
                classification: 4,
                subclassification: 0,
                unknown: 0,
                affected_by_fog: false,
                node_count: 1,
                child_model_count: 0,
                bounding_box: [[-0.2; 3], [0.2; 3]],
                radius: 0.25,
                animation_scale: 1.0,
                supermodel: None,
                head_root: None,
                mdx_offset: 0,
                mdx_size: 0,
                names: vec!["root".into()],
                nodes: vec![tsl_formats::mdl::Node {
                    flags: tsl_formats::mdl::NODE_HEADER,
                    supernode: 0,
                    name_index: 0,
                    name: "root".into(),
                    parent: None,
                    children: Vec::new(),
                    position: [0.0; 3],
                    orientation: [1.0, 0.0, 0.0, 0.0],
                    controllers: Vec::new(),
                    part: tsl_formats::mdl::Part::None,
                }],
                animations: Vec::new(),
            })
        };

        for module_name in ["207tel", ""] {
            let mut scene = Scene::blank();
            scene.area_module = module_name.into();
            let body_placed = Placed {
                kind: ObjectKind::Creature,
                object: None,
                model: "n_commm".into(),
                position: [0.0, 3.0, 0.0],
                facing: 0.0,
                head: None,
                head_texture: None,
                texture: None,
                tweak_colour: None,
                animation: None,
                template: "corrun".into(),
                weapons: Vec::new(),
                client: None,
            };
            let body_idx = scene.add_instance_for_test(dummy_model("n_commm"), body_placed.clone(), None, false);
            // Put headhook node at world (0.0, 3.0, 1.75) simulating a tall / upward-looking head pose.
            let body_base = Mat4::from_translation(Vec3::new(0.0, 3.0, 0.0));
            let hook_world = Mat4::from_translation(Vec3::new(0.0, 3.0, 1.75));
            scene.instances[body_idx].base = body_base;
            scene.instances[body_idx].world[0] = hook_world;
            scene.instances[body_idx].sight.visible = true;

            let head_idx = scene.add_instance_for_test(dummy_model("pmha05"), body_placed, None, false);
            scene.instances[head_idx].attach = Some((body_idx, 0));
            scene.instances[head_idx].base = hook_world;
            scene.instances[head_idx].world[0] = hook_world;
            scene.instances[head_idx].sight.visible = true;
            // Bright red head quad right in front of the tilted upward camera.
            scene.items.push(DrawItem {
                instance: head_idx,
                node: 0,
                name: "head_face".into(),
                geometry: Rc::new(Geometry {
                    positions: vec![
                        [-0.4, 0.0, -0.4],
                        [0.4, 0.0, -0.4],
                        [0.4, 0.0, 0.4],
                        [-0.4, 0.0, 0.4],
                    ],
                    normals: vec![[0.0, -1.0, 0.0]; 4],
                    uv0: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                    uv1: vec![[0.0, 0.0]; 4],
                    indices: vec![0, 1, 2, 0, 2, 3],
                }),
                skin: None,
                material: Material {
                    diffuse: Vec3::new(1.0, 0.1, 0.1),
                    ambient: Vec3::new(1.0, 0.1, 0.1),
                    self_illum: Vec3::new(0.9, 0.1, 0.1),
                    blending: Blend::Opaque,
                    two_sided: true,
                    ..Default::default()
                },
                is_object: true,
                tweak: None,
                affected_by_fog: false,
                grass: None,
                dangly: None,
                is_skybox_bg: false,
            });
            gpu.load_scene(&scene);
            // Force a hostile shifted local AABB on the head GpuItem that lies outside the camera
            // frustum (simulating skinned/headhook rest-origin mismatch in Corrun Falt & Party Select!).
            gpu.items[0].local_min = Vec3::new(0.0, -12.0, -12.0);
            gpu.items[0].local_max = Vec3::new(0.2, -11.5, -11.5);
            gpu.items[0].radius = 0.3;

            let cam = Camera::looking_at(Vec3::new(0.0, 1.4, 1.15), Vec3::new(0.0, 3.0, 1.75));
            let opts = crate::gpu::Options {
                width: 64,
                height: 64,
                samples: 1,
                fog: crate::gpu::FogMode::Off,
                gamma: 1.0,
                clear: [0.0, 0.0, 0.0],
                glow: false,
                soft_shadows: false,
            };
            let rgba = gpu.render_rgba(&scene, &cam, &opts, &mut |_, _, _, _| {}).expect("render_rgba");
            let center_off = (32 * 64 + 32) * 4;
            let px = &rgba[center_off..center_off + 3];
            assert!(
                px[0] > 140 && px[1] < 80,
                "attached head in module={module_name:?} MUST render (not disappear!), got center RGB={px:?}"
            );
        }
    }

    #[test]
    fn round10_polar_vision_bypasses_glow_and_keeps_shadow_pitch_black() {
        use super::{FogMode, Gpu, Options, effective_glow_enabled};
        use crate::area::{ObjectKind, Placed};
        use crate::camera::Camera;
        use crate::scene::{Blend, DrawItem, Geometry, Material, Scene};
        use glam::Vec3;
        use std::rc::Rc;

        assert!(effective_glow_enabled(true, false), "glow stays enabled outside Polar Vision");
        assert!(!effective_glow_enabled(true, true), "glow MUST bypass inside Polar Vision");
        assert!(!effective_glow_enabled(false, false));

        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let Ok(mut gpu) = pollster::block_on(Gpu::new(&instance, None, 1)) else {
            return;
        };
        let mut scene = Scene::blank();
        scene.lighting.fog_on = true;
        scene.lighting.fog_colour = [0.34, 0.42, 0.52];
        scene.lighting.fog_near = 62.0;
        scene.lighting.fog_far = 310.0;
        scene.lighting.sun_map_enabled = true;
        scene.lighting.sun_intensity = 0.9;
        scene.lighting.diffuse = [0.56, 0.64, 0.74];
        scene.lighting.sun_direction = Vec3::new(0.58, 0.62, 0.53).normalize().to_array();

        let ascii = "newmodel p_atrisbb\nbeginmodelgeom p_atrisbb\nnode dummy p_atrisbb\nparent NULL\nendnode\nendmodelgeom p_atrisbb\ndonemodel p_atrisbb\n";
        let model = Rc::new(tsl_formats::mdl::Model::parse_ascii(ascii.as_bytes()).expect("mdl"));

        // Bright cool-white snow backdrop (higher blue channel — exact LUT trigger if glow ran!).
        let floor_placed = Placed {
            kind: ObjectKind::Placeable,
            object: None,
            model: "p_atrisbb".into(),
            position: [400.0, 406.0, 118.0],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: "snow_backdrop".into(),
            weapons: Vec::new(),
            client: None,
        };
        let floor_idx = scene.add_instance_for_test(Rc::clone(&model), floor_placed, None, false);
        let floor_xf = glam::Mat4::from_translation(Vec3::new(400.0, 406.0, 118.0));
        scene.instances[floor_idx].base = floor_xf;
        scene.instances[floor_idx].world[0] = floor_xf;
        scene.instances[floor_idx].force_visible = true;
        scene.items.push(DrawItem {
            instance: floor_idx,
            node: 0,
            name: "cool_snow".into(),
            geometry: Rc::new(Geometry {
                positions: vec![[-12.0, 0.0, 0.0], [12.0, 0.0, 0.0], [12.0, 0.0, 12.0], [-12.0, 0.0, 12.0]],
                normals: vec![[0.0, -1.0, 0.0]; 4],
                uv0: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                uv1: vec![[0.0, 0.0]; 4],
                indices: vec![0, 1, 2, 0, 2, 3],
            }),
            skin: None,
            material: Material {
                diffuse: Vec3::new(0.82, 0.86, 0.96),
                ambient: Vec3::new(0.82, 0.86, 0.96),
                self_illum: Vec3::new(0.82, 0.86, 0.96),
                blending: Blend::Opaque,
                ..Default::default()
            },
            is_object: true,
            tweak: None,
            affected_by_fog: true,
            grass: None,
            dangly: None,
            is_skybox_bg: false,
        });

        // Pitch-black `pr_261_shadow` standing directly in front of the bright cool-white snow.
        let shadow_placed = Placed {
            kind: ObjectKind::Creature,
            object: None,
            model: "p_atrisbb".into(),
            position: [400.0, 404.0, 120.0],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: "pr_261_shadow".into(),
            weapons: Vec::new(),
            client: None,
        };
        let shadow_idx = scene.add_instance_for_test(model, shadow_placed, None, false);
        let shadow_xf = glam::Mat4::from_translation(Vec3::new(400.0, 404.0, 120.0));
        scene.instances[shadow_idx].base = shadow_xf;
        scene.instances[shadow_idx].world[0] = shadow_xf;
        scene.instances[shadow_idx].force_visible = true;
        scene.items.push(DrawItem {
            instance: shadow_idx,
            node: 0,
            name: "atris_robe".into(),
            geometry: Rc::new(Geometry {
                positions: vec![[-0.8, 0.0, 0.0], [0.8, 0.0, 0.0], [0.8, 0.0, 1.8], [-0.8, 0.0, 1.8]],
                normals: vec![[0.0, -1.0, 0.0]; 4],
                uv0: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                uv1: vec![[0.0, 0.0]; 4],
                indices: vec![0, 1, 2, 0, 2, 3],
            }),
            skin: None,
            material: Material {
                diffuse: Vec3::ONE,
                ambient: Vec3::ONE,
                self_illum: Vec3::ONE,
                blending: Blend::Opaque,
                ..Default::default()
            },
            is_object: true,
            tweak: None,
            affected_by_fog: true,
            grass: None,
            dangly: None,
            is_skybox_bg: false,
        });

        gpu.load_scene(&scene);
        let cam = Camera::looking_at(Vec3::new(400.0, 398.0, 121.0), Vec3::new(400.0, 404.0, 120.9));
        let opts = Options {
            width: 64,
            height: 64,
            samples: 1,
            fog: FogMode::Game,
            gamma: 1.0,
            clear: [0.05, 0.05, 0.10],
            glow: true, // Default `--glow on`!
            soft_shadows: false,
        };
        let rgba = gpu.render_rgba(&scene, &cam, &opts, &mut |_, _, _, _| {}).expect("render_rgba");
        assert!(!gpu.is_device_lost());
        assert!(gpu.glow.is_none(), "glow pass MUST stay bypassed inside Polar Vision even with glow=true");
        let center_off = (32 * 64 + 32) * 4;
        let center = &rgba[center_off..center_off + 3];
        assert!(
            center[0] < 24 && center[1] < 24 && center[2] < 32,
            "pr_261_shadow MUST stay pitch-black under glow=true, got {center:?}"
        );
        assert!(
            (center[2] as i32 - center[0] as i32) < 15,
            "pr_261_shadow MUST have zero royal-blue bloom cast (B - R < 15), got {center:?}"
        );
    }

    #[test]
    fn stealthed_opaque_character_renders_translucent_over_bright_backdrop() {
        use super::{FogMode, Gpu, Options};
        use crate::area::{ObjectKind, Placed};
        use crate::camera::Camera;
        use crate::scene::{Blend, DrawItem, Geometry, Material, Scene};
        use glam::Vec3;
        use std::rc::Rc;

        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let Ok(mut gpu) = pollster::block_on(Gpu::new(&instance, None, 1)) else {
            return;
        };
        let mut scene = Scene::blank();
        scene.area_module = "231tel".to_string();
        scene.lighting.dyn_ambient = [1.0, 1.0, 1.0];

        let ascii = "newmodel p_attonbb\nclassification character\nbeginmodelgeom p_attonbb\nnode dummy p_attonbb\nparent NULL\nendnode\nendmodelgeom p_attonbb\ndonemodel p_attonbb\n";
        let model = Rc::new(tsl_formats::mdl::Model::parse_ascii(ascii.as_bytes()).expect("mdl"));

        let placed = Placed {
            kind: ObjectKind::Creature,
            object: None,
            model: "p_attonbb".into(),
            position: [0.0, 4.0, 0.0],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: "p_attonbb".into(),
            weapons: Vec::new(),
            client: None,
        };
        let idx = scene.add_instance_for_test(Rc::clone(&model), placed.clone(), None, false);
        let head_idx = scene.add_instance_for_test(Rc::clone(&model), placed.clone(), Some((idx, 0)), false);
        let gear_idx = scene.add_instance_for_test(model, placed, Some((head_idx, 0)), false);
        let xf = glam::Mat4::from_translation(Vec3::new(0.0, 4.0, 0.0));
        scene.instances[idx].base = xf;
        scene.instances[idx].world[0] = xf;
        scene.instances[idx].force_visible = true;
        scene.set_stealth_visual(idx, true, false, None);
        assert!(
            (scene.instances[idx].gob.alpha - 0.35).abs() < 1e-4
                && (scene.instances[head_idx].gob.alpha - 0.35).abs() < 1e-4
                && (scene.instances[gear_idx].gob.alpha - 0.35).abs() < 1e-4,
            "set_stealth_visual MUST fade body, attached head, AND grandchild headgear to 0.35 alpha"
        );
        scene.items.push(DrawItem {
            instance: idx,
            node: 0,
            name: "p_attonbb_body".into(),
            geometry: Rc::new(Geometry {
                positions: vec![[-1.5, 0.0, -1.5], [1.5, 0.0, -1.5], [1.5, 0.0, 1.5], [-1.5, 0.0, 1.5]],
                normals: vec![[0.0, -1.0, 0.0]; 4],
                uv0: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                uv1: vec![[0.0, 0.0]; 4],
                indices: vec![0, 1, 2, 0, 2, 3],
            }),
            skin: None,
            material: Material {
                blending: Blend::Opaque,
                diffuse: Vec3::new(0.05, 0.05, 0.05),
                ambient: Vec3::new(0.05, 0.05, 0.05),
                self_illum: Vec3::ZERO,
                two_sided: true,
                ..Default::default()
            },
            is_object: true,
            tweak: None,
            affected_by_fog: false,
            grass: None,
            dangly: None,
            is_skybox_bg: false,
        });

        let cam = Camera::looking_at(Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 4.0, 0.0));
        let opts = Options {
            width: 32,
            height: 32,
            samples: 1,
            fog: FogMode::Off,
            gamma: 1.0,
            clear: [0.95, 0.95, 0.95],
            glow: false,
            soft_shadows: false,
        };
        gpu.load_scene(&scene);
        let rgba_stealth = gpu.render_rgba(&scene, &cam, &opts, &mut |_, _, _, _| {}).expect("stealth render");
        let off = (16 * 32 + 16) * 4;
        let stealth_luma = rgba_stealth[off];
        assert!(
            stealth_luma > 120 && stealth_luma < 230,
            "Stealthed Blend::Opaque character (alpha=0.35) MUST alpha-blend over bright backdrop (got luma={stealth_luma})"
        );

        // Unstealthed (`alpha=1.0`) must remain solidly dark over the same bright backdrop.
        scene.set_stealth_visual(idx, false, false, None);
        assert!(
            (scene.instances[idx].gob.alpha - 1.0).abs() < 1e-4
                && (scene.instances[head_idx].gob.alpha - 1.0).abs() < 1e-4
                && (scene.instances[gear_idx].gob.alpha - 1.0).abs() < 1e-4,
            "Unstealthing MUST restore 1.0 alpha on body, head, and headgear"
        );
        let rgba_solid = gpu.render_rgba(&scene, &cam, &opts, &mut |_, _, _, _| {}).expect("solid render");
        let solid_luma = rgba_solid[off];
        assert!(
            solid_luma < 50,
            "Unstealthed Blend::Opaque character (alpha=1.0) MUST render solidly opaque (got luma={solid_luma})"
        );
    }
}

/// Whether KOTOR II's per-channel frame-buffer `glow` bloom pass should execute for this frame.
/// Disabled inside the `261tel` Polar Vision snowscape (`in_polar_vision`) so the cool snow
/// floor's higher blue channel cannot trigger electric-blue bloom over pitch-black Atris or Exile.
#[inline]
pub(crate) fn effective_glow_enabled(options_glow: bool, in_polar_vision: bool) -> bool {
    options_glow && !in_polar_vision
}

/// Never frustum-cull skyboxes, `out_of_place` cutscene actors, attached parts (`headhook` heads,
/// hair, helmets, wielded weapons/instruments), empty-module GUI 3D preview scenes (`gui_scene.rs`),
/// or degenerate zero-radius items.
#[inline]
pub(crate) fn should_skip_frustum_cull(
    is_sky: bool,
    root_out_of_place: bool,
    is_attached: bool,
    is_gui_scene: bool,
    radius: f32,
) -> bool {
    is_sky || root_out_of_place || is_attached || is_gui_scene || radius < 1e-4
}

/// Generous world-space frustum sphere padding: creatures get `+1.50 m` so seated/combat poses
/// never clip at screen edges while static world props keep tight `+0.05 m` bounds.
#[inline]
pub(crate) fn frustum_cull_pad(
    is_creature: bool,
    is_skinned: bool,
    is_saber: bool,
    is_dangly: bool,
    radius: f32,
) -> f32 {
    if is_creature {
        radius * 0.50 + 1.50
    } else if is_skinned {
        radius * 0.35 + 0.85
    } else if is_saber {
        1.6
    } else if is_dangly {
        0.55
    } else {
        0.05
    }
}
