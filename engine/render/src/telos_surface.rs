//! Telos IV Surface Restoration Zone (`231tel` / `233tel`) GPU Rendering & Water Ripple API.
//!
//! Delivers two tightly integrated, zero-regression visual upgrades strictly scoped to the Telos IV
//! Surface outdoor restoration zone (`231tel` & `233tel`, disabled cleanly under
//! `PR_VANILLA_LIGHTING=1` and zero-cost no-op on every other module):
//!
//! 1. **Sheer Blasted Orbital-Bombardment Cliffs (`blasted_cliff_pipeline`):**
//!    - World-space tri-planar Cook-Torrance GGX PBR shader combining 1024px procedural blasted
//!      volcanic basalt (`pr_tel_surf_cliff_basalt_{albedo,normal,orm}.png`) and fault-shifted
//!      granite strata (`pr_tel_surf_cliff_strata_{albedo,normal,orm}.png`) across `231tel` cliff
//!      walls (`231telA.Box01`, `231telWE.Object02`, `231telEA.Object22`, `231telD.rocks`, etc.).
//!    - Preserves overhanging emerald Ithorian grass transitions on `tel_rock` walls while rendering
//!      rock faces with zero UV stretching, orbital-bombardment charring, vitrified low-roughness
//!      mineral glints, 9-tap PCF directional sun shadows, and wet coastal splash-zone rock +
//!      underwater caustics wherever cliffs meet the ocean or inland creek.
//!
//! 2. **Super Mario Sunshine-Style Pure Oceanic Water + Seabed Caustics (`ocean_water_pipeline` &
//!    `seabed_caustics_pipeline`):**
//!    - Hooks `231telD.Box12` (`TEL_sand02` shallow coastal bay overlay, `Z ~ 94.05..94.18`),
//!      `231telSB.Plane02new` (`TEL_water01` open deep ocean, `Z = 93.527`), and
//!      `231telD.runningwater` (`dan_water03n` inland oasis creek, `Z = 94.04..96.10`).
//!    - Seamless world-space depth gradient: crystal-clear translucent aqua shallows -> luminous
//!      electric turquoise -> vibrant coastal cerulean -> deep royal sapphire horizon, with
//!      multi-directional Gerstner waves, animated coastal surf/shoreline foam, crisp GGX + diamond
//!      sun-glint wave sparkles tracking `globals.sun_dir`, physical Fresnel (`F0 = 0.02`), and up
//!      to 16 live expanding concentric footstep ripples & swoop repulsor wakes!
//!    - Projects shimmering chromatic (R/G/B prism-dispersed) Voronoi underwater caustics + glossy
//!      wet-sand swash darkening directly onto `231tel` seabed & beach meshes (`231telD.Box02`,
//!      `Object12`, `Object09`, `Object39`), refracted live by waves and dynamic ripples above.

use std::fs;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

use crate::area::ObjectKind;
use crate::gpu::{COLOUR_FORMAT, Vertex};
use crate::planetary_lighting::vanilla_lighting_override_disabled;
use crate::scene::{DrawItem, Scene};
use crate::texture_upgrade::build_rgba_mip_chain;

/// Matches `gpu.rs::DEPTH_FORMAT`.
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth24PlusStencil8;

/// Maximum simultaneous live water ripples/wakes uploaded to GPU water & seabed caustics shaders.
pub const MAX_DYNAMIC_WATER_RIPPLES: usize = 16;

/// Canonical playable coastal bay wading water Z in `231tel` (`94.09`, matching `231telD`
/// `WOK mat 13` seabed `Z = 94.020..94.023` for crystal-clear `~7 cm` ankle-deep shallows while
/// sitting strictly below the `94.15..94.206` dry upper beach sand; offshore `Plane02new` = `93.527`).
pub const DEFAULT_TELOS_SURFACE_WATER_Z: f32 = 94.09;

/// Exact 13-knot Catmull-Rom `231telD` coastal bay shoreline contour `Y(world_x)` fitted to all 22
/// retail `231telD.wok` sand (`mat 1`) <-> water (`mat 13`) shared boundary vertices (`X = 305..425`,
/// step `10 m`): west sand spit `Y = 314.7`, concave cove apex `Y = 294.0` at `X = 371`, east cove
/// `Y = 311.6`. Mirrors `TELOS_SURFACE_WGSL::telos_bay_shore_y` 1:1 so visible ocean waterline,
/// glossy wet-sand swash, seabed caustics, and footstep ripples align to the decimeter!
pub fn telos_bay_shore_y(world_x: f32) -> f32 {
    const KNOTS: [f32; 13] = [
        312.93, 314.67, 312.53, 307.95, 303.64, 299.74, 295.26,
        294.07, 298.19, 306.30, 311.58, 310.48, 309.13,
    ];
    let u = ((world_x - 305.0) * 0.1).clamp(0.0, 12.0);
    let i = (u.floor() as isize).min(11);
    let f = u - i as f32;
    let knot = |idx: isize| KNOTS[idx.clamp(0, 12) as usize];
    let p0 = knot(i - 1);
    let p1 = knot(i);
    let p2 = knot(i + 1);
    let p3 = knot(i + 2);
    let f2 = f * f;
    let f3 = f2 * f;
    0.5 * ((2.0 * p1)
        + (-p0 + p2) * f
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * f2
        + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * f3)
}

/// Maximum lifetime (seconds) for an expanding dynamic water ripple or swoop wake ring.
const RIPPLE_MAX_AGE_S: f32 = 3.6;

/// Classification of a `231tel` / `233tel` room draw item for specialized GPU surface shading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TelosSurfaceRole {
    /// Not overridden by Telos Surface shaders (renders through standard `gpu.rs` pipeline).
    Standard,
    /// `231telD.Box12` (`TEL_sand02`) -- shallow coastal bay water overlay over wading sand.
    OceanShallowBay,
    /// `231telSB.Plane02new` (`TEL_water01`) -- expansive deep offshore ocean surface.
    OceanDeepOpen,
    /// `231telD.runningwater` (`dan_water03n`) -- rushing downhill inland oasis creek.
    InlandCreek,
    /// `231telD.Box02` (`tel_sand05`), `Object12` (`tel_sand04`), `Object09`/`Object39` (`tel_sand01`).
    SeabedAndBeach,
    /// `tel_rock` cliff walls (`231telWE.Object02`, `231telEA.Object22`, `231telD.Object23`) with emerald grass lips.
    BlastedCliffOasis,
    /// `tel_rock02`/`03`/`07` sheer blasted cliffs, coastal crags, boulders, and creek rock bed.
    BlastedCliffBasalt,
}

impl TelosSurfaceRole {
    /// Returns `true` for any water surface role (shallow bay, open ocean, or inland creek).
    #[inline]
    pub fn is_water(self) -> bool {
        matches!(self, Self::OceanShallowBay | Self::OceanDeepOpen | Self::InlandCreek)
    }
}

/// Returns `true` when `module` is a Telos IV Surface outdoor Restoration Zone module (`231tel`/`233tel`).
/// Strictly excludes `232tel` (subterranean Military Base), Citadel Station, Polar Plateau, and R4 swoop tracks.
#[inline]
pub fn is_telos_surface_module(module: &str) -> bool {
    let low = module.trim().to_ascii_lowercase();
    matches!(low.as_str(), "231tel" | "233tel")
}

/// Classifies a single room `DrawItem` inside `scene` into its specialized Telos IV Surface GPU role.
/// Non-room objects, grass cells, skyboxes, creatures, and non-Telos modules always return `Standard`.
pub fn classify_surface_item(scene: &Scene, item: &DrawItem) -> TelosSurfaceRole {
    if vanilla_lighting_override_disabled() || !is_telos_surface_module(&scene.area_module) {
        return TelosSurfaceRole::Standard;
    }
    if item.grass.is_some() || item.is_skybox_bg || item.skin.is_some() {
        return TelosSurfaceRole::Standard;
    }
    let Some(inst) = scene.instances.get(item.instance) else {
        return TelosSurfaceRole::Standard;
    };
    // Only room geometry (both static room meshes AND animated `<room>a` Gob water subtrees
    // such as `231telD -> 231telDa -> runningwater` where `item.is_object == true`).
    if inst.placed.kind != ObjectKind::Room {
        return TelosSurfaceRole::Standard;
    }
    let room_low = inst.placed.model.trim().to_ascii_lowercase();
    // Skip `231telf` (crash-shuttle interior room).
    if room_low == "231telf" {
        return TelosSurfaceRole::Standard;
    }
    let tex_low = item
        .material
        .diffuse_texture
        .as_ref()
        .map(|t| t.name.trim().to_ascii_lowercase())
        .unwrap_or_default();
    classify_surface_names(&room_low, &item.name, &tex_low)
}

/// Pure name-based classifier (unit-testable without constructing a full `Scene`).
pub fn classify_surface_names(room_model: &str, node_name: &str, tex_name: &str) -> TelosSurfaceRole {
    let room = room_model.trim().to_ascii_lowercase();
    if room == "231telf" {
        return TelosSurfaceRole::Standard;
    }
    let node = node_name.trim().to_ascii_lowercase();
    let tex_owned = tex_name.trim().to_ascii_lowercase();
    let tex = strip_pr_override_prefix(&tex_owned);

    // 1. Water surfaces (exact `231tel` ground truth from MDX/WOK audit):
    if tex == "tel_sand02" || (room == "231teld" && node == "box12") {
        return TelosSurfaceRole::OceanShallowBay;
    }
    if tex == "tel_water01" || (room == "231telsb" && node == "plane02new") {
        return TelosSurfaceRole::OceanDeepOpen;
    }
    if matches!(tex, "dan_water03n" | "dxn_water03") || (room == "231teld" && node == "runningwater") {
        return TelosSurfaceRole::InlandCreek;
    }

    // 2. Coastal seabed & sunlit beach sand under/beside the bay:
    if matches!(tex, "tel_sand01" | "tel_sand04" | "tel_sand05")
        || (room == "231teld" && matches!(node.as_str(), "box02" | "object09" | "object12" | "object39"))
    {
        return TelosSurfaceRole::SeabedAndBeach;
    }

    // 3. Sheer blasted orbital-bombardment rocky cliffs, coastal crags & oasis transition walls:
    if tex == "tel_rock"
        || tex.contains("cliff_oasis")
        || (room == "231telwe" && node == "object02")
        || (room == "231telea" && node == "object22")
        || (room == "231teld" && node == "object23")
    {
        return TelosSurfaceRole::BlastedCliffOasis;
    }
    if matches!(tex, "tel_rock02" | "tel_rock03" | "tel_rock07")
        || tex.contains("cliff_basalt")
        || tex.contains("cliff_strata")
        || (room == "231tela" && matches!(node.as_str(), "box01" | "cylinder04"))
        || (room == "231teld"
            && (matches!(
                node.as_str(),
                "rocks" | "box09" | "box13" | "loft02" | "cylinder01" | "cylinder03"
            ) || node.starts_with("newrock")
                || node.starts_with("uprock")
                || node.starts_with("walkrock")))
    {
        return TelosSurfaceRole::BlastedCliffBasalt;
    }

    TelosSurfaceRole::Standard
}

/// Strips scoped `__pr_ovr_*__` texture cache prefixes so runtime-overridden textures still
/// classify identically to their underlying KOTOR II resref.
fn strip_pr_override_prefix(tex_low: &str) -> &str {
    if let Some(rest) = tex_low.strip_prefix("__pr_ovr_") {
        rest.rsplit("__").next().unwrap_or(rest)
    } else {
        tex_low
    }
}

// ============================================================================
// Public Lightweight Dynamic Water Ripple & Swoop Wake API
// (Thread-safe global ring buffer -- zero `&mut Gpu` needed by `@footsteps` or `@swoop-ai`!)
// ============================================================================

#[derive(Clone, Copy, Debug)]
struct RippleSlot {
    world_xy: [f32; 2],
    birth_time: f32,
    /// Positive = footstep concentric ring (`0.15..1.5`), Negative = wide swoop repulsor wake (`-0.25..-2.0`).
    signed_strength: f32,
}

struct WaterRippleBus {
    water_z: f32,
    next_cursor: usize,
    slots: [Option<RippleSlot>; MAX_DYNAMIC_WATER_RIPPLES],
}

impl Default for WaterRippleBus {
    fn default() -> Self {
        Self {
            water_z: DEFAULT_TELOS_SURFACE_WATER_Z,
            next_cursor: 0,
            slots: [None; MAX_DYNAMIC_WATER_RIPPLES],
        }
    }
}

static WATER_RIPPLE_BUS: OnceLock<Mutex<WaterRippleBus>> = OnceLock::new();

fn ripple_bus() -> &'static Mutex<WaterRippleBus> {
    WATER_RIPPLE_BUS.get_or_init(|| Mutex::new(WaterRippleBus::default()))
}

/// Returns the active canonical Telos Surface coastal bay wading water Z elevation (`94.12` default).
pub fn water_level_z() -> f32 {
    ripple_bus()
        .lock()
        .map(|g| g.water_z)
        .unwrap_or(DEFAULT_TELOS_SURFACE_WATER_Z)
}

/// Updates the active Telos Surface coastal bay water Z elevation (used by `@footsteps` / `@swoop-ai`).
pub fn set_water_level_z(z: f32) {
    if !z.is_finite() {
        return;
    }
    if let Ok(mut g) = ripple_bus().lock() {
        g.water_z = z;
    }
}

/// Clears all active dynamic water ripples (called automatically on `Gpu::load_scene`).
pub fn clear_water_ripples() {
    if let Ok(mut g) = ripple_bus().lock() {
        g.slots = [None; MAX_DYNAMIC_WATER_RIPPLES];
        g.next_cursor = 0;
    }
}

fn push_ripple_internal(world_xy: [f32; 2], birth_time: f32, signed_strength: f32) {
    if !world_xy[0].is_finite()
        || !world_xy[1].is_finite()
        || !birth_time.is_finite()
        || !signed_strength.is_finite()
        || signed_strength.abs() < 0.01
    {
        return;
    }
    let Ok(mut g) = ripple_bus().lock() else {
        return;
    };
    // Coalesce near-simultaneous duplicate pushes within 0.25m & 0.06s so 16 slots aren't wasted.
    for slot in g.slots.iter_mut().flatten() {
        let dx = slot.world_xy[0] - world_xy[0];
        let dy = slot.world_xy[1] - world_xy[1];
        if dx * dx + dy * dy < 0.0625
            && (slot.birth_time - birth_time).abs() < 0.06
            && slot.signed_strength.signum() == signed_strength.signum()
        {
            slot.birth_time = birth_time;
            if signed_strength.abs() > slot.signed_strength.abs() {
                slot.signed_strength = signed_strength;
            }
            return;
        }
    }
    let idx = g.next_cursor % MAX_DYNAMIC_WATER_RIPPLES;
    g.slots[idx] = Some(RippleSlot {
        world_xy,
        birth_time,
        signed_strength,
    });
    g.next_cursor = (idx + 1) % MAX_DYNAMIC_WATER_RIPPLES;
}

/// Pushes a live concentric wading footstep ripple ring at `world_xy` at simulation time `time_s`.
/// `strength` scales amplitude & foam energy (typical walk = `0.65`, run = `1.05`, clamped `0.15..1.5`).
pub fn push_water_ripple(world_xy: [f32; 2], time_s: f32, strength: f32) {
    let s = strength.clamp(0.15, 1.5);
    push_ripple_internal(world_xy, time_s, s);
}

/// Pushes an already-aged concentric water ripple impact (1:1 adapter for `footstep_fx::WaterRippleImpact`).
pub fn push_water_ripple_aged(world_xy: [f32; 2], age_s: f32, time_s: f32, strength: f32) {
    let age = age_s.max(0.0);
    if age >= RIPPLE_MAX_AGE_S {
        return;
    }
    let s = strength.clamp(0.15, 1.5);
    push_ripple_internal(world_xy, time_s - age, s);
}

/// Pushes a high-energy expanding swoop-bike repulsorlift water wake (1:1 adapter for
/// `SwoopDrivebyState::drain_water_ripples()`). `radius_m` (`1.8..6.5`) modulates wake reach & foam.
pub fn push_swoop_wake(world_xy: [f32; 2], time_s: f32, strength: f32, radius_m: f32) {
    let r_gain = (radius_m.clamp(1.8, 6.5) / 3.5).clamp(0.55, 1.85);
    let s = (strength.clamp(0.25, 1.5) * r_gain).clamp(0.25, 2.0);
    push_ripple_internal(world_xy, time_s, -s);
}

/// Snapshots up to `MAX_DYNAMIC_WATER_RIPPLES` live ripples for GPU uniform upload and prunes
/// expired rings (`age > RIPPLE_MAX_AGE_S`). Returns `(active_count, packed_ripples)`.
pub fn active_water_ripples_gpu(time_s: f32) -> (u32, [[f32; 4]; MAX_DYNAMIC_WATER_RIPPLES]) {
    let mut out = [[0.0f32; 4]; MAX_DYNAMIC_WATER_RIPPLES];
    let Ok(mut g) = ripple_bus().lock() else {
        return (0, out);
    };
    let mut count = 0usize;
    for slot_opt in g.slots.iter_mut() {
        let Some(slot) = *slot_opt else {
            continue;
        };
        let age = time_s - slot.birth_time;
        // Expire old rings (or rings from a future timeline after scene reload/reset).
        if age < -0.25 || age > RIPPLE_MAX_AGE_S {
            *slot_opt = None;
            continue;
        }
        if count < MAX_DYNAMIC_WATER_RIPPLES {
            out[count] = [
                slot.world_xy[0],
                slot.world_xy[1],
                age.max(0.0),
                slot.signed_strength,
            ];
            count += 1;
        }
    }
    (count as u32, out)
}

// ============================================================================
// GPU Uniform Struct & `TelosSurfaceGpu` Pipelines
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct TelosSurfaceUniform {
    /// x = water_z (`94.12`), y = wave_amp (`1.0`), z = caustics_gain (`1.25`), w = surf_intensity (`1.0`)
    pub water_params: [f32; 4],
    /// x = bay_deep_dir_x (`0.0`), y = bay_deep_dir_y (`1.0` = North), z = shore_y (`304.0`), w = depth_ramp_m (`165.0`)
    pub shore_params: [f32; 4],
    /// x = cliff_z_min (`94.0`), y = cliff_z_max (`152.0`), z = triplanar_scale (`0.115`), w = normal_strength (`1.35`)
    pub cliff_params: [f32; 4],
    /// x = active_ripple_count, y = time_s, z = sun_sparkle_gain, w = max_caustics_depth_m
    pub ripple_meta: [f32; 4],
    /// Up to 16 live ripples: xy = world_xy, z = age_s, w = signed_strength (+footstep, -swoop wake)
    pub ripples: [[f32; 4]; MAX_DYNAMIC_WATER_RIPPLES],
}

const _: () = assert!(size_of::<TelosSurfaceUniform>() == 320);

/// Specialized GPU pipelines & 1024px PBR cliff/sand textures for Telos IV Surface (`231tel`/`233tel`).
/// Lazily constructed by `Gpu` ONLY when entering a Telos Surface module (zero overhead elsewhere!).
pub struct TelosSurfaceGpu {
    pub(crate) uniform_buffer: wgpu::Buffer,
    pub(crate) surface_group: wgpu::BindGroup,
    pub(crate) ocean_shallow_pipeline: wgpu::RenderPipeline,
    pub(crate) ocean_deep_pipeline: wgpu::RenderPipeline,
    pub(crate) creek_pipeline: wgpu::RenderPipeline,
    pub(crate) seabed_pipeline: wgpu::RenderPipeline,
    pub(crate) cliff_basalt_pipeline: wgpu::RenderPipeline,
    pub(crate) cliff_oasis_pipeline: wgpu::RenderPipeline,
}

fn load_pbr_png_view(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    pack_dir: Option<&Path>,
    filename: &str,
    fallback_rgba: [u8; 4],
) -> wgpu::TextureView {
    let decoded = pack_dir
        .map(|d| d.join("textures").join(filename))
        .filter(|p| p.is_file())
        .and_then(|p| fs::read(p).ok())
        .and_then(|bytes| crate::env_overhaul::decode_png_rgba(&bytes))
        .filter(|&(w, h, _)| w >= 4 && h >= 4);

    if let Some((w, h, rgba)) = decoded {
        let mips = build_rgba_mip_chain(w, h, rgba);
        let levels = mips.len() as u32;
        let total_bytes: usize = mips.iter().map(Vec::len).sum();
        let mut flat = Vec::with_capacity(total_bytes);
        for level in &mips {
            flat.extend_from_slice(level);
        }
        let tex = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some(filename),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: levels,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: COLOUR_FORMAT,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &flat,
        );
        tex.create_view(&Default::default())
    } else {
        let tex = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some(filename),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: COLOUR_FORMAT,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &fallback_rgba,
        );
        tex.create_view(&Default::default())
    }
}

fn surface_vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    const ATTRS: &[wgpu::VertexAttribute] =
        &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Float32x2];
    wgpu::VertexBufferLayout {
        array_stride: size_of::<Vertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: ATTRS,
    }
}

impl TelosSurfaceGpu {
    /// Compiles all Telos IV Surface ocean/seabed/cliff GPU pipelines and uploads the 1024px
    /// `pr_tel_surf_*` PBR maps with full mipmaps + 4x anisotropic filtering.
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        globals_layout: &wgpu::BindGroupLayout,
        draw_layout: &wgpu::BindGroupLayout,
        material_layout: &wgpu::BindGroupLayout,
        samples: u32,
    ) -> Self {
        let pack_dir = crate::discover_pack_dir();
        let pack_ref = pack_dir.as_deref();

        // Load our 8 standalone PBR texture maps (safe fallbacks keep unit/headless tests rock-solid).
        let basalt_alb = load_pbr_png_view(device, queue, pack_ref, "pr_tel_surf_cliff_basalt_albedo.png", [68, 70, 74, 255]);
        let basalt_nrm = load_pbr_png_view(device, queue, pack_ref, "pr_tel_surf_cliff_basalt_normal.png", [128, 128, 255, 255]);
        let basalt_orm = load_pbr_png_view(device, queue, pack_ref, "pr_tel_surf_cliff_basalt_orm.png", [220, 200, 10, 255]);
        let strata_alb = load_pbr_png_view(device, queue, pack_ref, "pr_tel_surf_cliff_strata_albedo.png", [82, 78, 72, 255]);
        let strata_nrm = load_pbr_png_view(device, queue, pack_ref, "pr_tel_surf_cliff_strata_normal.png", [128, 128, 255, 255]);
        let strata_orm = load_pbr_png_view(device, queue, pack_ref, "pr_tel_surf_cliff_strata_orm.png", [220, 205, 8, 255]);
        let sand_nrm = load_pbr_png_view(device, queue, pack_ref, "pr_tel_surf_sand_normal.png", [128, 128, 255, 255]);
        let sand_orm = load_pbr_png_view(device, queue, pack_ref, "pr_tel_surf_sand_orm.png", [245, 205, 0, 255]);

        let pbr_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("telos_surface_pbr_sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            anisotropy_clamp: 4,
            ..Default::default()
        });

        let init_uniform = TelosSurfaceUniform {
            water_params: [DEFAULT_TELOS_SURFACE_WATER_Z, 1.0, 1.28, 1.0],
            shore_params: [0.0, 1.0, 304.0, 165.0],
            cliff_params: [94.0, 152.0, 0.115, 1.35],
            ripple_meta: [0.0, 0.0, 1.35, 10.0],
            ripples: [[0.0; 4]; MAX_DYNAMIC_WATER_RIPPLES],
        };
        let uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("telos_surface_uniform"),
            contents: bytemuck::bytes_of(&init_uniform),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let tex_entry = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let surface_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("telos_surface_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: std::num::NonZeroU64::new(size_of::<TelosSurfaceUniform>() as u64),
                    },
                    count: None,
                },
                tex_entry(1),
                tex_entry(2),
                tex_entry(3),
                tex_entry(4),
                tex_entry(5),
                tex_entry(6),
                tex_entry(7),
                tex_entry(8),
                wgpu::BindGroupLayoutEntry {
                    binding: 9,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let surface_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("telos_surface_group"),
            layout: &surface_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: uniform_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&basalt_alb) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&basalt_nrm) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&basalt_orm) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&strata_alb) },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(&strata_nrm) },
                wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(&strata_orm) },
                wgpu::BindGroupEntry { binding: 7, resource: wgpu::BindingResource::TextureView(&sand_nrm) },
                wgpu::BindGroupEntry { binding: 8, resource: wgpu::BindingResource::TextureView(&sand_orm) },
                wgpu::BindGroupEntry { binding: 9, resource: wgpu::BindingResource::Sampler(&pbr_sampler) },
            ],
        });

        let pipe_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("telos_surface_pipe_layout"),
            bind_group_layouts: &[globals_layout, draw_layout, material_layout, &surface_layout],
            push_constant_ranges: &[],
        });

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("telos_surface_wgsl"),
            source: wgpu::ShaderSource::Wgsl(TELOS_SURFACE_WGSL.into()),
        });

        let make_pipe = |label: &str,
                         vs_entry: &str,
                         fs_entry: &str,
                         blend: wgpu::BlendState,
                         depth_write: bool,
                         cull: Option<wgpu::Face>| {
            let vlayout = surface_vertex_layout();
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipe_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vs_entry),
                    compilation_options: Default::default(),
                    buffers: std::slice::from_ref(&vlayout),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs_entry),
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
                    cull_mode: cull,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: depth_write,
                    depth_compare: wgpu::CompareFunction::LessEqual,
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: samples,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                multiview: None,
                cache: None,
            })
        };

        // Compile all 6 crisp specialized pipelines in parallel across CPU cores!
        let (ocean_shallow_pipeline, ocean_deep_pipeline, creek_pipeline, seabed_pipeline, cliff_basalt_pipeline, cliff_oasis_pipeline) =
            std::thread::scope(|s| {
                let h0 = s.spawn(|| {
                    make_pipe(
                        "telos_ocean_shallow",
                        "vs_telos_ocean_shallow",
                        "fs_telos_ocean_shallow",
                        wgpu::BlendState::ALPHA_BLENDING,
                        false,
                        None,
                    )
                });
                let h1 = s.spawn(|| {
                    make_pipe(
                        "telos_ocean_deep",
                        "vs_telos_ocean_deep",
                        "fs_telos_ocean_deep",
                        wgpu::BlendState::ALPHA_BLENDING,
                        false,
                        None,
                    )
                });
                let h2 = s.spawn(|| {
                    make_pipe(
                        "telos_inland_creek",
                        "vs_telos_creek",
                        "fs_telos_creek",
                        wgpu::BlendState::ALPHA_BLENDING,
                        false,
                        None,
                    )
                });
                let h3 = s.spawn(|| {
                    make_pipe(
                        "telos_seabed_caustics",
                        "vs_telos_surface",
                        "fs_telos_seabed",
                        wgpu::BlendState::REPLACE,
                        true,
                        Some(wgpu::Face::Back),
                    )
                });
                let h4 = s.spawn(|| {
                    make_pipe(
                        "telos_cliff_basalt",
                        "vs_telos_surface",
                        "fs_telos_cliff_basalt",
                        wgpu::BlendState::REPLACE,
                        true,
                        Some(wgpu::Face::Back),
                    )
                });
                let h5 = s.spawn(|| {
                    make_pipe(
                        "telos_cliff_oasis",
                        "vs_telos_surface",
                        "fs_telos_cliff_oasis",
                        wgpu::BlendState::REPLACE,
                        true,
                        Some(wgpu::Face::Back),
                    )
                });
                (
                    h0.join().expect("telos_ocean_shallow"),
                    h1.join().expect("telos_ocean_deep"),
                    h2.join().expect("telos_inland_creek"),
                    h3.join().expect("telos_seabed_caustics"),
                    h4.join().expect("telos_cliff_basalt"),
                    h5.join().expect("telos_cliff_oasis"),
                )
            });

        Self {
            uniform_buffer,
            surface_group,
            ocean_shallow_pipeline,
            ocean_deep_pipeline,
            creek_pipeline,
            seabed_pipeline,
            cliff_basalt_pipeline,
            cliff_oasis_pipeline,
        }
    }

    /// Uploads current frame water parameters and active dynamic ripples/wakes into `@group(3)`.
    pub fn update_frame(&self, queue: &wgpu::Queue, time_s: f32) {
        let wz = water_level_z();
        let (active_count, ripples) = active_water_ripples_gpu(time_s);
        let u = TelosSurfaceUniform {
            water_params: [wz, 1.0, 1.28, 1.0],
            shore_params: [0.0, 1.0, 304.0, 165.0],
            cliff_params: [94.0, 152.0, 0.115, 1.35],
            ripple_meta: [active_count as f32, time_s, 1.35, 10.0],
            ripples,
        };
        queue.write_buffer(&self.uniform_buffer, 0, bytemuck::bytes_of(&u));
    }

    /// Selects the matching render pipeline for a classified `TelosSurfaceRole`.
    pub fn pipeline_for(&self, role: TelosSurfaceRole) -> Option<&wgpu::RenderPipeline> {
        match role {
            TelosSurfaceRole::Standard => None,
            TelosSurfaceRole::OceanShallowBay => Some(&self.ocean_shallow_pipeline),
            TelosSurfaceRole::OceanDeepOpen => Some(&self.ocean_deep_pipeline),
            TelosSurfaceRole::InlandCreek => Some(&self.creek_pipeline),
            TelosSurfaceRole::SeabedAndBeach => Some(&self.seabed_pipeline),
            TelosSurfaceRole::BlastedCliffBasalt => Some(&self.cliff_basalt_pipeline),
            TelosSurfaceRole::BlastedCliffOasis => Some(&self.cliff_oasis_pipeline),
        }
    }
}

// ============================================================================
// Dedicated Telos IV Surface WGSL Shader Module
// (Super Mario Sunshine Ocean Water + Seabed Caustics + Tri-Planar PBR Blasted Cliffs)
// ============================================================================

const TELOS_SURFACE_WGSL: &str = r#"
const PI: f32 = 3.14159265359;

struct Globals {
    view_proj: mat4x4<f32>,
    camera: vec4<f32>,
    fog_colour: vec4<f32>,
    fog: vec4<f32>,
    misc: vec4<f32>,
    sun_view_proj: mat4x4<f32>,
    sun_dir: vec4<f32>,
    sun_colour: vec4<f32>,
    hemi_sky: vec4<f32>,
    hemi_ground: vec4<f32>,
};

struct Light {
    position: vec4<f32>,
    ambient: vec4<f32>,
    diffuse: vec4<f32>,
};

struct Draw {
    model: mat4x4<f32>,
    diffuse: vec4<f32>,
    ambient: vec4<f32>,
    emissive: vec4<f32>,
    params: vec4<f32>,
    extra: vec4<f32>,
    tint: vec4<f32>,
    lights: array<Light, 8>,
    program: vec4<f32>,
    c1: vec4<f32>,
    c7: vec4<f32>,
    trauma: vec4<f32>,
    wounds: array<vec4<f32>, 4>,
    sun_flags: vec4<f32>,
    polar_snow: vec4<f32>,
};

struct TelosSurfaceUniform {
    water_params: vec4<f32>,
    shore_params: vec4<f32>,
    cliff_params: vec4<f32>,
    ripple_meta: vec4<f32>,
    ripples: array<vec4<f32>, 16>,
};

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var tex_sampler: sampler;
@group(0) @binding(2) var sun_shadow_tex: texture_depth_2d;
@group(0) @binding(3) var sun_shadow_sampler: sampler_comparison;

@group(1) @binding(0) var<uniform> draw: Draw;

@group(2) @binding(0) var diffuse_tex: texture_2d<f32>;
@group(2) @binding(1) var lightmap_tex: texture_2d<f32>;
@group(2) @binding(2) var env_cube: texture_cube<f32>;
@group(2) @binding(3) var env_2d: texture_2d<f32>;

@group(3) @binding(0) var<uniform> surf: TelosSurfaceUniform;
@group(3) @binding(1) var basalt_albedo_tex: texture_2d<f32>;
@group(3) @binding(2) var basalt_normal_tex: texture_2d<f32>;
@group(3) @binding(3) var basalt_orm_tex: texture_2d<f32>;
@group(3) @binding(4) var strata_albedo_tex: texture_2d<f32>;
@group(3) @binding(5) var strata_normal_tex: texture_2d<f32>;
@group(3) @binding(6) var strata_orm_tex: texture_2d<f32>;
@group(3) @binding(7) var sand_normal_tex: texture_2d<f32>;
@group(3) @binding(8) var sand_orm_tex: texture_2d<f32>;
@group(3) @binding(9) var pbr_sampler: sampler;

struct VertexIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv0: vec2<f32>,
    @location(3) uv1: vec2<f32>,
};

struct SurfaceOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv0: vec2<f32>,
    @location(3) uv1: vec2<f32>,
    @location(4) fog_distance: f32,
};

fn normal_matrix(m: mat4x4<f32>) -> mat3x3<f32> {
    let c0 = m[0].xyz;
    let c1 = m[1].xyz;
    let c2 = m[2].xyz;
    let adj = mat3x3<f32>(cross(c1, c2), cross(c2, c0), cross(c0, c1));
    let det = dot(c0, adj[0]);
    if (abs(det) <= 1e-12) {
        return mat3x3<f32>(c0, c1, c2);
    }
    return adj * (1.0 / det);
}

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    return pow(max(c, vec3<f32>(0.0)), vec3<f32>(2.2));
}

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    return pow(clamp(c, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(1.0 / 2.2));
}

fn apply_telos_fog(colour: vec3<f32>, distance: f32) -> vec3<f32> {
    if (globals.fog.z < 0.5 || draw.extra.z < 0.5) {
        return colour;
    }
    let f = clamp((globals.fog.y - distance) / max(globals.fog.y - globals.fog.x, 1e-6), 0.0, 1.0);
    return mix(globals.fog_colour.rgb, colour, f);
}

fn hash22(p: vec2<f32>) -> vec2<f32> {
    let p3 = fract(vec3<f32>(p.xyx) * vec3<f32>(0.1031, 0.1030, 0.0973));
    let d = dot(p3, p3.yzx + vec3<f32>(33.33));
    return fract((p3.xx + p3.yz) * p3.zy + vec2<f32>(d * 0.19, d * 0.23));
}

fn hash3(p: vec3<f32>) -> f32 {
    let q = fract(p * vec3<f32>(0.1031, 0.1030, 0.0973));
    let d = dot(q, q.yxz + vec3<f32>(33.33));
    return fract((q.x + q.y) * q.z + d * 0.17);
}

fn noise3(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (vec3<f32>(3.0) - 2.0 * f);
    let nx00 = mix(hash3(i + vec3<f32>(0.0, 0.0, 0.0)), hash3(i + vec3<f32>(1.0, 0.0, 0.0)), u.x);
    let nx10 = mix(hash3(i + vec3<f32>(0.0, 1.0, 0.0)), hash3(i + vec3<f32>(1.0, 1.0, 0.0)), u.x);
    let nx01 = mix(hash3(i + vec3<f32>(0.0, 0.0, 1.0)), hash3(i + vec3<f32>(1.0, 0.0, 1.0)), u.x);
    let nx11 = mix(hash3(i + vec3<f32>(0.0, 1.0, 1.0)), hash3(i + vec3<f32>(1.0, 1.0, 1.0)), u.x);
    return mix(mix(nx00, nx10, u.y), mix(nx01, nx11, u.y), u.z);
}

fn fbm3(p: vec3<f32>) -> f32 {
    return noise3(p) * 0.62 + noise3(p * 2.11 + vec3<f32>(7.1, 3.4, 5.7)) * 0.38;
}

fn voronoi2(uv: vec2<f32>, t: f32) -> f32 {
    let n = floor(uv);
    let f = fract(uv);
    var md = 8.0;
    for (var j = -1; j <= 1; j++) {
        for (var i = -1; i <= 1; i++) {
            let g = vec2<f32>(f32(i), f32(j));
            let h = hash22(n + g);
            let o = 0.5 + 0.43 * sin(t + 6.2831853 * h);
            let r = g + o - f;
            md = min(md, dot(r, r));
        }
    }
    return sqrt(md);
}

// Dual-layer chromatic Voronoi underwater caustics (Super Mario Sunshine sunlit seabed webs!)
fn ocean_caustics_rgb(world_xy: vec2<f32>, t: f32) -> vec3<f32> {
    let rot = mat2x2<f32>(0.80, -0.60, 0.60, 0.80);
    let p1 = world_xy * 0.46 + vec2<f32>(t * 0.16, -t * 0.22);
    let p2 = (rot * world_xy) * 0.72 + vec2<f32>(-t * 0.20, t * 0.15);
    // Optical prism chromatic dispersion across R, G, B wavelengths.
    let cr1 = voronoi2(p1 + vec2<f32>(0.052, 0.024), t * 1.65);
    let cg1 = voronoi2(p1, t * 1.65);
    let cb1 = voronoi2(p1 - vec2<f32>(0.052, 0.024), t * 1.65);
    let c2 = voronoi2(p2, t * 2.15 + 1.9);
    let r_web = pow(clamp(min(cr1, c2) * 1.50, 0.0, 1.0), 3.1) * 0.85
              + pow(clamp((cr1 + c2) * 0.75, 0.0, 1.0), 4.2) * 0.85;
    let g_web = pow(clamp(min(cg1, c2) * 1.50, 0.0, 1.0), 3.1) * 0.85
              + pow(clamp((cg1 + c2) * 0.75, 0.0, 1.0), 4.2) * 0.85;
    let b_web = pow(clamp(min(cb1, c2) * 1.50, 0.0, 1.0), 3.1) * 0.85
              + pow(clamp((cb1 + c2) * 0.75, 0.0, 1.0), 4.2) * 0.85;
    return vec3<f32>(r_web, g_web, b_web);
}

// 5-octave coastal ocean Gerstner swell + capillary sparkle field: (height_z, dh_dx, dh_dy, crest).
// `px_m` is the world-space pixel footprint in meters (`0.0` in vertex shaders) used to band-limit
// each wave octave strictly below Nyquist so distant grazing ocean NEVER exhibits concentric moire!
fn eval_ocean_waves(p: vec2<f32>, t: f32, depth01: f32, px_m: f32) -> vec4<f32> {
    var h = 0.0;
    var gx = 0.0;
    var gy = 0.0;
    var crest = 0.0;
    // Swells build gently moving offshore from shallow beach into open ocean!
    let swell_scale = 0.30 + 0.70 * smoothstep(0.0, 0.45, depth01);

    // Specular-safe Toksvig/Nyquist octave cutoff: normal-mapped ocean waves alias in sharp GGX
    // reflections as soon as pixel footprint `px_m` exceeds `~0.10 * lambda`. Close-up wading
    // (`px_m <= 0.025 m`) keeps all 5 octaves at 100% crisp sparkle; distant grazing ocean fades
    // unresolved high-frequency octaves cleanly into wider glossy roughness with ZERO scanlines!
    let f0 = smoothstep(11.5 * 0.12, 11.5 * 0.03, px_m);
    let f1 = smoothstep(6.2 * 0.12, 6.2 * 0.03, px_m);
    let f2 = smoothstep(2.9 * 0.11, 2.9 * 0.03, px_m);
    let f3 = smoothstep(1.35 * 0.10, 1.35 * 0.025, px_m);
    let f4 = smoothstep(0.62 * 0.10, 0.62 * 0.025, px_m);

    // Wave 0: primary shoreward coastal roller (-Y toward beach from +Y bay, lambda ~ 11.5m)
    let d0 = vec2<f32>(0.24, -0.97);
    let ph0 = dot(p, d0) * 0.55 - t * 1.45;
    let a0 = 0.072 * swell_scale * f0;
    h += a0 * sin(ph0);
    let s0 = a0 * 0.55 * cos(ph0);
    gx += d0.x * s0;
    gy += d0.y * s0;
    crest += max(sin(ph0), 0.0) * 0.42 * f0;

    // Wave 1: oblique sunny cross-swell (lambda ~ 6.2m)
    let d1 = vec2<f32>(-0.62, -0.78);
    let ph1 = dot(p, d1) * 1.02 - t * 1.95 + 1.4;
    let a1 = 0.044 * swell_scale * f1;
    h += a1 * sin(ph1);
    let s1 = a1 * 1.02 * cos(ph1);
    gx += d1.x * s1;
    gy += d1.y * s1;
    crest += max(sin(ph1), 0.0) * 0.34 * f1;

    // Wave 2: lively wind-driven mid-chop (lambda ~ 2.9m)
    let d2 = vec2<f32>(0.86, -0.51);
    let ph2 = dot(p, d2) * 2.18 - t * 2.90 + 2.7;
    let a2 = 0.022 * f2;
    h += a2 * sin(ph2);
    let s2 = a2 * 2.18 * cos(ph2);
    gx += d2.x * s2;
    gy += d2.y * s2;
    crest += max(sin(ph2), 0.0) * 0.24 * f2;

    // Wave 3: crisp sunlit sparkle wavelets (lambda ~ 1.35m)
    let d3 = vec2<f32>(-0.79, 0.61);
    let ph3 = dot(p, d3) * 4.65 - t * 4.25 + 0.9;
    let a3 = 0.011 * f3;
    h += a3 * sin(ph3);
    let s3 = a3 * 4.65 * cos(ph3);
    gx += d3.x * s3;
    gy += d3.y * s3;

    // Wave 4: shimmering capillary diamond micro-ripples (lambda ~ 0.62m)
    let d4 = vec2<f32>(0.39, 0.92);
    let ph4 = dot(p, d4) * 10.1 - t * 6.30 + 3.6;
    let a4 = 0.0052 * f4;
    h += a4 * sin(ph4);
    let s4 = a4 * 10.1 * cos(ph4);
    gx += d4.x * s4;
    gy += d4.y * s4;

    return vec4<f32>(h, gx, gy, clamp(crest, 0.0, 1.0));
}

// Evaluates all 16 live expanding concentric footstep ripples (+) & swoop repulsor wakes (-):
// returns (height_z, dh_dx, dh_dy, foam_energy).
fn eval_dynamic_ripples(world_xy: vec2<f32>) -> vec4<f32> {
    let count = i32(surf.ripple_meta.x + 0.5);
    var acc = vec4<f32>(0.0);
    for (var i = 0; i < 16; i++) {
        if (i >= count) {
            break;
        }
        let rp = surf.ripples[i];
        let age = rp.z;
        let signed_s = rp.w;
        let strength = abs(signed_s);
        if (strength < 0.01 || age < 0.0 || age > 3.6) {
            continue;
        }
        let is_wake = signed_s < 0.0;
        let d = world_xy - rp.xy;
        let r2 = dot(d, d);
        let max_r = select(3.6, 8.0, is_wake);
        if (r2 > max_r * max_r) {
            continue;
        }
        let r = sqrt(r2 + 0.0009);
        let dir = d / r;

        let speed = select(1.65, 2.65, is_wake);
        let front = age * speed;
        let band_w = select(0.42, 0.88, is_wake);
        let k_wave = select(11.5, 6.2, is_wake);
        let fade = exp(-age * select(0.95, 0.78, is_wake)) * smoothstep(0.0, 0.06, age);
        let dist_from_front = r - front;
        // Asymmetric trailing ring packet (crisp leading wave crest + 2-3 trailing concentric rings)
        let env = exp(-pow(dist_from_front / band_w, 2.0)) * (1.0 / (1.0 + r * 0.48));
        let ph = dist_from_front * k_wave;
        let amp = select(0.024, 0.052, is_wake) * strength * fade * env;
        let h_r = amp * cos(ph);
        let dh_dr = -amp * k_wave * sin(ph);

        // Luminous aerated white-turquoise concentric ring foam crest!
        let ring_crest = max(cos(ph), 0.0) * env * fade * strength;
        let plunge_core = exp(-r2 * select(5.5, 1.8, is_wake)) * exp(-age * 2.4) * strength;
        let foam_r = clamp((ring_crest * select(1.05, 1.35, is_wake) + plunge_core * 0.85), 0.0, 1.4);

        acc.x += h_r;
        acc.y += dir.x * dh_dr;
        acc.z += dir.y * dh_dr;
        acc.w += foam_r;
    }
    return acc;
}

fn sample_sun_shadow(world_pos: vec3<f32>, world_normal: vec3<f32>) -> f32 {
    if (globals.misc.w < 0.5 || globals.sun_dir.w <= 0.001) {
        return 1.0;
    }
    let ndl = max(dot(world_normal, globals.sun_dir.xyz), 0.0);
    let normal_offset = mix(0.065, 0.015, ndl);
    let sp = globals.sun_view_proj * vec4<f32>(world_pos + world_normal * normal_offset, 1.0);
    let ndc = sp.xyz / max(sp.w, 1e-5);
    let edge = max(abs(ndc.x), abs(ndc.y));
    if (edge >= 0.99 || ndc.z <= 0.0 || ndc.z >= 1.0) {
        return 1.0;
    }
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    let bias = max(globals.sun_colour.w, 0.00018) * mix(1.4, 0.55, ndl);
    let depth = ndc.z - bias;
    let step = 1.15 / 2048.0;
    var acc = textureSampleCompareLevel(sun_shadow_tex, sun_shadow_sampler, uv, depth) * 4.0;
    acc += textureSampleCompareLevel(sun_shadow_tex, sun_shadow_sampler, uv + vec2<f32>(step, 0.0), depth) * 2.0;
    acc += textureSampleCompareLevel(sun_shadow_tex, sun_shadow_sampler, uv + vec2<f32>(-step, 0.0), depth) * 2.0;
    acc += textureSampleCompareLevel(sun_shadow_tex, sun_shadow_sampler, uv + vec2<f32>(0.0, step), depth) * 2.0;
    acc += textureSampleCompareLevel(sun_shadow_tex, sun_shadow_sampler, uv + vec2<f32>(0.0, -step), depth) * 2.0;
    acc += textureSampleCompareLevel(sun_shadow_tex, sun_shadow_sampler, uv + vec2<f32>(step, step), depth);
    acc += textureSampleCompareLevel(sun_shadow_tex, sun_shadow_sampler, uv + vec2<f32>(-step, step), depth);
    acc += textureSampleCompareLevel(sun_shadow_tex, sun_shadow_sampler, uv + vec2<f32>(step, -step), depth);
    acc += textureSampleCompareLevel(sun_shadow_tex, sun_shadow_sampler, uv + vec2<f32>(-step, -step), depth);
    let pcf = acc * 0.0625;
    let fade = 1.0 - smoothstep(0.84, 0.99, edge);
    return mix(1.0, pcf, fade);
}

fn ggx_ndf(ndh: f32, a2: f32) -> f32 {
    let d = ndh * ndh * (a2 - 1.0) + 1.0;
    return a2 / max(PI * d * d, 1e-6);
}

fn smith_ggx(ndv: f32, ndl: f32, rough: f32) -> f32 {
    let r = rough + 1.0;
    let k = (r * r) * 0.125;
    return (ndv / max(ndv * (1.0 - k) + k, 1e-5)) * (ndl / max(ndl * (1.0 - k) + k, 1e-5));
}

fn fresnel_schlick(cos_t: f32, f0: vec3<f32>) -> vec3<f32> {
    return f0 + (vec3<f32>(1.0) - f0) * pow(clamp(1.0 - cos_t, 0.0, 1.0), 5.0);
}

// Exact 13-knot Catmull-Rom `231telD` coastal bay shoreline contour Y(x) fitted to all 22 retail
// `231telD.wok` sand (`mat 1`) <-> water (`mat 13`) boundary vertices (`X = 305..425` step `10 m`):
// west sand spit `Y = 314.7`, concave cove apex `Y = 294.0` (`X = 371`), east cove `Y = 311.6`.
// Mirrors `telos_surface::telos_bay_shore_y` and `footstep_fx::telos_bay_shore_y` 1:1!
fn telos_bay_shore_knot(idx: i32) -> f32 {
    var k = array<f32, 13>(
        312.93, 314.67, 312.53, 307.95, 303.64, 299.74, 295.26,
        294.07, 298.19, 306.30, 311.58, 310.48, 309.13
    );
    return k[clamp(idx, 0, 12)];
}

fn telos_bay_shore_y(world_x: f32) -> f32 {
    let u = clamp((world_x - 305.0) * 0.1, 0.0, 12.0);
    let i = min(i32(floor(u)), 11);
    let f = u - f32(i);
    let p0 = telos_bay_shore_knot(i - 1);
    let p1 = telos_bay_shore_knot(i);
    let p2 = telos_bay_shore_knot(i + 1);
    let p3 = telos_bay_shore_knot(i + 2);
    let f2 = f * f;
    let f3 = f2 * f;
    return 0.5 * (
        (2.0 * p1)
        + (-p0 + p2) * f
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * f2
        + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * f3
    );
}

// Computes smooth world-space normalized coastal bay depth [0 = beach shoreline, 1 = deep sapphire horizon].
fn coastal_bay_depth01(world_xy: vec2<f32>) -> f32 {
    let ramp = max(surf.shore_params.w, 10.0);
    let dist_offshore = world_xy.y - telos_bay_shore_y(world_xy.x);
    return clamp(dist_offshore / ramp, 0.0, 1.0);
}

// ============================================================================
// Vertex Shaders
// ============================================================================

@vertex
fn vs_telos_surface(v: VertexIn) -> SurfaceOut {
    var out: SurfaceOut;
    let world = draw.model * vec4<f32>(v.position, 1.0);
    let n_raw = normal_matrix(draw.model) * v.normal;
    let n_sq = dot(n_raw, n_raw);
    out.world_normal = select(vec3<f32>(0.0, 0.0, 1.0), n_raw * inverseSqrt(n_sq), n_sq > 1e-10);
    out.world_pos = world.xyz;
    out.clip = globals.view_proj * world;
    out.uv0 = v.uv0 + draw.extra.xy;
    out.uv1 = v.uv1;
    out.fog_distance = length(world.xyz - globals.camera.xyz);
    return out;
}

@vertex
fn vs_telos_ocean_shallow(v: VertexIn) -> SurfaceOut {
    var out: SurfaceOut;
    let t = globals.misc.x;
    var world = draw.model * vec4<f32>(v.position, 1.0);
    let depth01 = coastal_bay_depth01(world.xy);
    let wv = eval_ocean_waves(world.xy, t, depth01, 0.0);
    let dyn = eval_dynamic_ripples(world.xy);
    // Shallow bay overlay (`Box12`, Z=94.02..94.18) sits right over `Box02` seabed (`Z=94.02..94.13`):
    // apply small positive upward lift so waves NEVER dip beneath `Box02` or Z-fight!
    let shore_env = smoothstep(0.0, 0.08, depth01);
    let lift = 0.045 * (0.45 + 0.55 * shore_env) + max(wv.x, 0.0) * 0.42 * shore_env + max(dyn.x, 0.0) * 0.85;
    world.z += lift;
    out.world_pos = world.xyz;
    out.world_normal = vec3<f32>(0.0, 0.0, 1.0);
    out.clip = globals.view_proj * world;
    out.uv0 = v.uv0 + draw.extra.xy;
    out.uv1 = v.uv1;
    out.fog_distance = length(world.xyz - globals.camera.xyz);
    return out;
}

@vertex
fn vs_telos_ocean_deep(v: VertexIn) -> SurfaceOut {
    var out: SurfaceOut;
    let t = globals.misc.x;
    var world = draw.model * vec4<f32>(v.position, 1.0);
    let depth01 = coastal_bay_depth01(world.xy);
    let wv = eval_ocean_waves(world.xy, t, depth01, 0.0);
    let dyn = eval_dynamic_ripples(world.xy);
    // Lift `Plane02new` (`Z=93.527`) cleanly to `Z=94.090` (`+0.563 m`): true crystal-clear ankle-deep
    // shallows (`~6.7 cm` over `WOK mat 13` `Z=94.023`) while sitting strictly BELOW dry upper beach
    // sand (`Z=94.15..94.206`) so water NEVER floods over dry beach! Gentle near-shore wave damping
    // (`<= 0.028 m`) expands smoothly into lively open-ocean swells offshore with zero two-plane seam!
    let shore_env = smoothstep(0.0, 0.16, depth01);
    let wave_z = mix(clamp(wv.x * 0.28, -0.012, 0.028), wv.x * 0.52, shore_env);
    world.z += 0.563 + wave_z + max(dyn.x, 0.0) * 0.55;
    out.world_pos = world.xyz;
    out.world_normal = vec3<f32>(0.0, 0.0, 1.0);
    out.clip = globals.view_proj * world;
    out.uv0 = v.uv0 + draw.extra.xy;
    out.uv1 = v.uv1;
    out.fog_distance = length(world.xyz - globals.camera.xyz);
    return out;
}

// Exact strictly-horizontal cross-section river surface elevation Z(y) for `231telD.runningwater`.
// Nestled cleanly INSIDE `Loft02`'s rocky gorge channel (`0.30..0.67 m` BELOW the grassy rim at
// `Z=94.26..95.38`, `~2.8..3.3 m` above the riverbed floor `Z=90.59..91.43`, and `+0.17 m` above
// mid-stream `walkrock07`'s base `Z=94.15` at `Y=148`). Shared 1:1 by `vs_telos_creek` AND
// `shade_telos_cliff` so the flat horizontal waterline & wet-rock splash band match to the mm!
fn telos_creek_water_z(world_y: f32) -> f32 {
    return clamp(94.95 - (world_y - 115.0) * 0.019, 93.52, 95.00);
}

// Exact smooth centerline X(y) of `231telD.runningwater` fitted to its 6 cross-section rows
// (`Y=116..190`), giving normalized bank proximity for realistic shallow-edge clarity, bank foam,
// and canyon-wall vs. open sky-slit Fresnel reflections!
fn telos_creek_center_x(world_y: f32) -> f32 {
    var ky = array<f32, 6>(116.0, 129.0, 142.4, 155.8, 173.4, 190.0);
    var kx = array<f32, 6>(387.9, 396.3, 396.8, 392.1, 388.8, 385.9);
    if (world_y <= ky[0]) {
        return kx[0];
    }
    for (var i = 0; i < 5; i = i + 1) {
        if (world_y <= ky[i + 1]) {
            let u = clamp((world_y - ky[i]) / max(ky[i + 1] - ky[i], 0.001), 0.0, 1.0);
            let s = u * u * (3.0 - 2.0 * u);
            return mix(kx[i], kx[i + 1], s);
        }
    }
    return kx[5];
}

@vertex
fn vs_telos_creek(v: VertexIn) -> SurfaceOut {
    var out: SurfaceOut;
    let t = globals.misc.x;
    var world = draw.model * vec4<f32>(v.position, 1.0);
    // Flatten `231telD.runningwater` strictly to the true horizontal river surface `telos_creek_water_z(y)`
    // (ZERO X-dependent half-pipe lift!) so hardware depth testing against `Loft02` carves a
    // razor-natural flat waterline well below the grassy canyon rims, with zero water climbing banks!
    let mouth_t = smoothstep(182.0, 189.5, world.y);
    let water_z = telos_creek_water_z(world.y);
    let w1 = sin(world.y * 1.90 - t * 4.30 + world.x * 0.78) * 0.013;
    let w2 = cos(world.y * 3.70 - t * 6.50 - world.x * 1.35) * 0.006;
    world.z = water_z + (w1 + w2) * (1.0 - mouth_t);
    // Pure flat downhill surface normal (slope dZ/dY = -0.019 -> normal points +0.019 in +Y):
    // eliminates any tilted retail bank-vertex normal leaks across the flattened water plane!
    out.world_normal = normalize(vec3<f32>(0.0, 0.019, 1.0));
    out.world_pos = world.xyz;
    out.clip = globals.view_proj * world;
    out.uv0 = v.uv0 + draw.extra.xy;
    out.uv1 = v.uv1;
    out.fog_distance = length(world.xyz - globals.camera.xyz);
    return out;
}

// ============================================================================
// Fragment Shaders: Super Mario Sunshine Pure Oceanic Water & Inland Creek
// ============================================================================

fn shade_telos_ocean_water(in: SurfaceOut, is_shallow_overlay: bool) -> vec4<f32> {
    // Hoist texture samples and screen-space derivatives to uniform control flow BEFORE any discard/branch!
    let base_tex = textureSample(diffuse_tex, tex_sampler, in.uv0);
    let t = globals.misc.x;
    let p_xy = in.world_pos.xy;
    let px_m = max(length(dpdx(p_xy)), length(dpdy(p_xy)));
    let shore_y = telos_bay_shore_y(p_xy.x);
    let shore_dist = p_xy.y - shore_y;
    let depth01 = coastal_bay_depth01(p_xy);

    // Unified single-sheet ocean architecture: `Plane02new` (`OceanDeepOpen`) sits flush at `Z=94.090`
    // along the true 22-vertex `231telD` cove contour (`shore_dist >= 0`) and spans continuously to
    // the deep sapphire horizon (`Y = 779.6`). Discard `Box12` (`OceanShallowBay`) cleanly so there
    // is ZERO two-layer overlap, ZERO murky green shelf, and ZERO curved bay seam!
    if (is_shallow_overlay) {
        if (base_tex.a >= -1.0) {
            discard;
        }
    }
    // Realistic gentle coastal swash (`+/-1.35 m` along the curved beach contour -- NEVER flooding
    // inland over dry beach sand!) with paper-thin alpha feather right at the wet-sand edge.
    let shore_swash = 0.90 * sin(t * 1.25 + p_xy.x * 0.11) + 0.45 * cos(t * 1.85 - p_xy.x * 0.19);
    let edge_dist = shore_dist - shore_swash * 0.65;
    let shore_vis = smoothstep(-0.15, 2.35, edge_dist);
    if (shore_vis <= 0.008) {
        discard;
    }

    let to_cam = globals.camera.xyz - in.world_pos;
    let cam_sq = dot(to_cam, to_cam);
    let v = select(vec3<f32>(0.0, 0.0, 1.0), to_cam * inverseSqrt(cam_sq), cam_sq > 1e-10);

    // Analytic 5-octave coastal Gerstner waves + band-limited micro-capillary shimmer + ALL 16 live ripples/wakes!
    let wv = eval_ocean_waves(p_xy, t, depth01, px_m);
    let dyn = eval_dynamic_ripples(p_xy);
    let cap_fade = (1.0 - smoothstep(20.0, 75.0, in.fog_distance)) * smoothstep(0.09, 0.025, px_m);
    let cap_p = p_xy * 2.25 + vec2<f32>(t * 0.42, -t * 0.58);
    let c0 = noise3(vec3<f32>(cap_p, t * 0.85));
    let c1 = noise3(vec3<f32>(cap_p + vec2<f32>(0.16, 0.0), t * 0.85));
    let c2 = noise3(vec3<f32>(cap_p + vec2<f32>(0.0, 0.16), t * 0.85));
    let amp = surf.water_params.y;
    let gx = (wv.y * 1.65 + (c1 - c0) * 0.24 * cap_fade) * amp + dyn.y * 1.45;
    let gy = (wv.z * 1.65 + (c2 - c0) * 0.24 * cap_fade) * amp + dyn.z * 1.45;
    let n = normalize(vec3<f32>(-gx, -gy, 1.0));
    let ndv = max(dot(n, v), 0.001);

    // Physical water Schlick Fresnel (IOR 1.333 -> F0 = 0.02)
    let fres = 0.02 + 0.98 * pow(clamp(1.0 - ndv, 0.0, 1.0), 4.6);

    // Super Mario Sunshine / Isle Delfino crystal-clear Beer-Lambert ocean depth palette!
    // Translucent aqua-mint shallows -> luminous electric turquoise -> radiant cerulean -> deep royal sapphire!
    let shallow_aqua = vec3<f32>(0.052, 0.72, 0.80);
    let mid_turquoise = vec3<f32>(0.022, 0.52, 0.78);
    let coastal_cerulean = vec3<f32>(0.015, 0.30, 0.76);
    let deep_sapphire = vec3<f32>(0.008, 0.11, 0.40);

    let col_a = mix(shallow_aqua, mid_turquoise, smoothstep(0.02, 0.24, depth01));
    let col_b = mix(col_a, coastal_cerulean, smoothstep(0.20, 0.56, depth01));
    var body_col = mix(col_b, deep_sapphire, smoothstep(0.50, 0.96, depth01));

    // Sun + radiant coastal sky illumination
    let has_sun = globals.misc.w > 0.5 && max(globals.sun_colour.r, max(globals.sun_colour.g, globals.sun_colour.b)) > 0.001;
    let sun_dir = normalize(select(vec3<f32>(0.58, -0.48, 0.66), globals.sun_dir.xyz, has_sun));
    let sun_lin = select(vec3<f32>(0.78, 0.80, 0.70), srgb_to_linear(globals.sun_colour.rgb), has_sun);
    let sky_lin = srgb_to_linear(max(globals.hemi_sky.rgb, vec3<f32>(0.18, 0.30, 0.44)));
    let sun_vis = sample_sun_shadow(in.world_pos, vec3<f32>(0.0, 0.0, 1.0));
    let water_light = sun_lin * (0.48 + 0.52 * sun_vis) * 0.74 + sky_lin * 1.12 + vec3<f32>(0.09, 0.15, 0.22);

    // Chromatic Voronoi caustics glowing gently inside the translucent shallow-to-mid turquoise volume!
    let caust = ocean_caustics_rgb(p_xy + n.xy * 0.85, t * 0.95);
    let shallow_vis = 1.0 - smoothstep(0.02, 0.58, depth01);
    let opt_d = 0.18 + depth01 * 5.0;
    let beer = exp(-opt_d * vec3<f32>(1.35, 0.30, 0.14));
    let back_sss = pow(clamp(dot(v, -sun_dir + n * 0.45), 0.0, 1.0), 3.0) * (0.35 + 0.65 * wv.w);
    body_col = body_col * water_light
             + caust * vec3<f32>(0.24, 0.68, 0.78) * beer * (0.36 * shallow_vis * surf.water_params.z * (0.35 + 0.65 * sun_vis))
             + vec3<f32>(0.03, 0.46, 0.56) * (wv.w * 0.20 + back_sss * 0.32) * (0.35 + 0.65 * sun_vis);

    // Animated coastal surf & lacy shoreline foam bands + offshore swell whitecaps + live ripple rings!
    let foam_detail_fade = smoothstep(0.45, 0.08, px_m);
    let foam_n = fbm3(vec3<f32>(p_xy * 0.52 - n.xy * 0.65, t * 0.55));
    let foam_fine = mix(0.5, noise3(vec3<f32>(p_xy * 2.15 + n.xy * 0.9, t * 1.15)), foam_detail_fade);
    let lacy = smoothstep(0.34, 0.78, foam_n * 0.58 + foam_fine * 0.42);

    // Delicate lacy bubbly white surf lip right where the paper-thin wave edge meets the sandy beach,
    // plus soft rolling nearshore surf ribbons (`edge_dist = 0..12 m`) and natural foam around the
    // far-east rocky tidal shelf (`X > 412, edge_dist < 10 m`).
    let shore_prox = 1.0 - smoothstep(0.0, 12.5, max(edge_dist, 0.0));
    let surf_phase = max(edge_dist, 0.0) * 1.05 + t * 2.05 + foam_n * 3.1;
    let surf_bands = pow(0.5 + 0.5 * sin(surf_phase), 2.8);
    let lap_edge = smoothstep(0.0, 0.55, edge_dist) * (1.0 - smoothstep(0.85, 2.65, edge_dist));
    let east_reef_foam = smoothstep(411.0, 418.0, p_xy.x)
                       * (1.0 - smoothstep(0.0, 10.5, max(edge_dist, 0.0)))
                       * (0.35 + 0.65 * lacy);
    let shore_foam = (shore_prox * smoothstep(0.30, 0.80, surf_bands * 0.62 + lacy * 0.55) * 0.72
                    + lap_edge * (0.48 + 0.52 * lacy)
                    + east_reef_foam * 0.55) * surf.water_params.w;
    let crest_foam = smoothstep(0.82, 0.98, wv.w * (0.45 + 0.75 * foam_n)) * smoothstep(0.15, 0.55, depth01) * 0.22 * smoothstep(0.24, 0.05, px_m);
    let dyn_foam = clamp(dyn.w * (0.55 + 0.75 * lacy), 0.0, 1.0);
    let foam = clamp(shore_foam * 0.88 + crest_foam + dyn_foam * 0.95, 0.0, 1.0);

    // Crisp GGX sun specular + glittering Super Mario Sunshine diamond wave sparkles!
    // Toksvig footprint-to-roughness widening + energy-conserving soft specular knee eliminate
    // blown-out solid-white clipping highways and wave-crest zebra stripes at grazing angles!
    let h_raw = v + sun_dir;
    let h_vec = select(n, h_raw * inverseSqrt(max(dot(h_raw, h_raw), 1e-10)), dot(h_raw, h_raw) > 1e-10);
    let ndh = max(dot(n, h_vec), 0.0);
    let ndl = max(dot(n, sun_dir), 0.0);
    let hdv = max(dot(h_vec, v), 0.0);

    let alias_t = clamp(smoothstep(0.025, 0.24, px_m) * 0.85 + smoothstep(25.0, 160.0, in.fog_distance) * 0.35, 0.0, 1.0);
    let w_rough = mix(mix(0.055, 0.30, alias_t), 0.48, foam);
    let a_w = w_rough * w_rough;
    let a2_w = max(a_w * a_w, 0.00025);
    let ggx_raw = ((ggx_ndf(ndh, a2_w) * smith_ggx(ndv, max(ndl, 0.01), w_rough) * fresnel_schlick(hdv, vec3<f32>(0.02)))
                 / max(4.0 * ndv * max(ndl, 0.01), 1e-4)) * ndl;
    // Soft-compress peak specular radiance so sunlit grazing waves shimmer cleanly without flat-white banding!
    let ggx_spec = ggx_raw / (vec3<f32>(1.0) + ggx_raw * 0.85);

    let sparkle_fade = (1.0 - smoothstep(16.0, 55.0, in.fog_distance)) * smoothstep(0.06, 0.018, px_m);
    let sp_n1 = noise3(vec3<f32>(p_xy * 3.8 + n.xy * 2.2, t * 2.4));
    let sp_n2 = noise3(vec3<f32>(p_xy * 8.4 - n.xy * 3.1, t * 3.6 + 4.3));
    let sparkle_gate = smoothstep(0.56, 0.90, sp_n1 * 0.55 + sp_n2 * 0.45);
    let sun_glint = pow(ndh, mix(140.0, 22.0, alias_t)) * mix(0.68, 0.22, alias_t)
                  + pow(ndh, 360.0) * sparkle_gate * 2.20 * sparkle_fade;
    let spec_col = (sun_lin * 1.05 + vec3<f32>(0.22, 0.24, 0.20))
                 * ((ggx_spec * 0.55 + sun_glint * surf.ripple_meta.z) * (0.20 + 0.80 * sun_vis) * (1.0 - foam * 0.85));

    // Vibrant coastal Telos sky & golden sun-horizon reflection
    let refl = reflect(-v, n);
    let sky_t = smoothstep(-0.08, 0.55, refl.z);
    let horiz_glow = pow(max(dot(refl, sun_dir), 0.0), 14.0) * 0.40;
    let refl_sky = mix(
        vec3<f32>(0.14, 0.42, 0.62) + sky_lin * 0.52,
        vec3<f32>(0.11, 0.36, 0.70) + sky_lin * 1.28,
        sky_t
    ) + sun_lin * horiz_glow;

    let refl_w = clamp(fres * 1.05, 0.0, 0.86) * (1.0 - foam * 0.78);
    let clear_ocean = mix(body_col, refl_sky, refl_w) + spec_col;

    // Crisp sunlit sea-foam ivory-aqua (bloom-safe!)
    let foam_albedo = vec3<f32>(0.80, 0.88, 0.90);
    let foam_lit = foam_albedo * (sun_lin * (0.35 + 0.65 * sun_vis) * 0.58 + sky_lin * 0.68 + vec3<f32>(0.18, 0.22, 0.24));
    var lin_col = mix(clear_ocean, foam_lit, foam);

    // Smooth shoulder + bloom-safe ceiling keeping ocean luminous & crisp without glow.rs cyan washout!
    let peak = max(lin_col.r, max(lin_col.g, lin_col.b));
    lin_col = lin_col / (1.0 + 0.34 * peak);

    var rgb = min(linear_to_srgb(lin_col), vec3<f32>(0.805));
    if (globals.misc.z > 0.5) {
        let luma = dot(rgb, vec3<f32>(0.30, 0.59, 0.11)) * 0.65;
        rgb = vec3<f32>(luma);
    }
    rgb = apply_telos_fog(rgb, in.fog_distance);

    // Outer-perimeter feather (`110 m` skirt along `Plane02new`'s retail bounds `X in [-168, 903.9]`,
    // `Y <= 779.6`) dissolving the distant ocean cleanly into coastal horizon fog/sky with ZERO rectangular cutout!
    let far_edge_fade = smoothstep(-168.0, -52.0, p_xy.x)
                      * (1.0 - smoothstep(790.0, 903.0, p_xy.x))
                      * (1.0 - smoothstep(665.0, 779.0, p_xy.y));
    rgb = mix(globals.fog_colour.rgb, rgb, smoothstep(0.0, 0.65, far_edge_fade));

    // Crystal-clear transparency in the shallow wading bay (shows sunlit sand & chromatic caustics
    // straight underneath!), deepening smoothly BEFORE `Box02` seabed ends (`Y=348.6`) into rich
    // opaque turquoise/cerulean/sapphire so the dropoff past `Box02` is 100% invisible!
    let spec_luma = clamp(max(spec_col.r, max(spec_col.g, spec_col.b)), 0.0, 1.0);
    let seabed_cover = smoothstep(322.0, 345.0, p_xy.y);
    let base_alpha = max(0.18 + 0.74 * smoothstep(0.0, 0.44, depth01), 0.95 * seabed_cover);
    let out_alpha = clamp((base_alpha + 0.44 * fres + 0.32 * spec_luma + foam * 0.78) * shore_vis * far_edge_fade, 0.0, 0.98);
    return vec4<f32>(rgb, out_alpha);
}

@fragment
fn fs_telos_ocean_shallow(in: SurfaceOut) -> @location(0) vec4<f32> {
    return shade_telos_ocean_water(in, true);
}

@fragment
fn fs_telos_ocean_deep(in: SurfaceOut) -> @location(0) vec4<f32> {
    return shade_telos_ocean_water(in, false);
}

@fragment
fn fs_telos_creek(in: SurfaceOut) -> @location(0) vec4<f32> {
    // Luminous, crystal-clear Ithorian canyon gorge river (`231telD.runningwater`) nestled strictly
    // level horizontally inside `Loft02`'s basalt gorge (`Y=112.8..189.0`, flowing downhill +Y):
    // translucent emerald-teal / sapphire-jade Beer-Lambert depth over visible wet riverbed stones,
    // high-contrast dark-basalt canyon wall vs. vivid azure sky-slit Fresnel reflections, crisp
    // sparkling sunlit wave glints, and clean downstream (+Y) whitewater wakes behind boulders!
    let _base_tex = textureSample(diffuse_tex, tex_sampler, in.uv0);
    let t = globals.misc.x;
    let p_xy = in.world_pos.xy;

    // Cleanly terminate before the dry grassy bank under the northern tree/backpack (`Y=186.0..189.0`)
    let mouth_fade = 1.0 - smoothstep(186.0, 189.0, p_xy.y);
    if (mouth_fade <= 0.01) {
        discard;
    }

    // Flat downhill geometric surface normal (`vs_telos_creek` outputs `normalize(0, 0.019, 1)`)
    let n_geom = normalize(in.world_normal);

    // Channel cross-section profile (`0.0` = deep central thalweg, `1.0` = rocky water's edge)
    // Width inside `Loft02` at `telos_creek_water_z(y)` is ~4.5m half-width upstream widening to ~5.6m.
    let center_x = telos_creek_center_x(p_xy.y);
    let half_w = mix(4.6, 5.8, smoothstep(118.0, 168.0, p_xy.y));
    let bank_frac = clamp(abs(p_xy.x - center_x) / half_w, 0.0, 1.0);
    let channel_depth = 1.0 - smoothstep(0.28, 0.94, bank_frac);
    let flow_spd = mix(0.72, 1.22, channel_depth);

    // 3-scale anisotropic downhill (+Y) flowing water wave field with crisp finite-difference normals!
    let warp_x = (fbm3(vec3<f32>(p_xy.x * 0.42, p_xy.y * 0.24 - t * 0.90, t * 0.32)) - 0.5) * 1.15;
    let p_flow = vec2<f32>(p_xy.x + warp_x, p_xy.y);

    // Layer 1: Broad rolling current swells flowing downhill (+Y)
    let p1 = vec3<f32>(p_flow.x * 1.35, p_flow.y * 0.40 - t * 2.25 * flow_spd, t * 0.44);
    let f1_0 = fbm3(p1);
    let f1_x = fbm3(p1 + vec3<f32>(0.15, 0.0, 0.0));
    let f1_y = fbm3(p1 + vec3<f32>(0.0, 0.13, 0.0));

    // Layer 2: Medium turbulent cross-ripples & counter-eddies
    let p2 = vec3<f32>(p_flow.x * 3.10, p_flow.y * 1.25 - t * 3.55 * flow_spd, t * 0.88 + 3.1);
    let f2_0 = fbm3(p2);
    let f2_x = fbm3(p2 + vec3<f32>(0.09, 0.0, 0.0));
    let f2_y = fbm3(p2 + vec3<f32>(0.0, 0.09, 0.0));

    // Layer 3: Crisp high-frequency capillary ripples catching sunlit pinpoint diamonds
    let p3 = vec3<f32>(p_flow.x * 6.80, p_flow.y * 3.25 - t * 5.20 * flow_spd, t * 1.60 + 7.4);
    let f3_0 = noise3(p3);
    let f3_x = noise3(p3 + vec3<f32>(0.06, 0.0, 0.0));
    let f3_y = noise3(p3 + vec3<f32>(0.0, 0.06, 0.0));

    let gx = (f1_x - f1_0) * 1.85 + (f2_x - f2_0) * 1.25 + (f3_x - f3_0) * 0.62;
    let gy = (f1_y - f1_0) * 1.48 + (f2_y - f2_0) * 1.05 + (f3_y - f3_0) * 0.52;
    let n_creek = normalize(vec3<f32>(n_geom.x - gx, n_geom.y - gy, max(n_geom.z, 0.76)));

    let to_cam = globals.camera.xyz - in.world_pos;
    let cam_sq = dot(to_cam, to_cam);
    let v = select(vec3<f32>(0.0, 0.0, 1.0), to_cam * inverseSqrt(cam_sq), cam_sq > 1e-10);
    let ndv = max(dot(n_creek, v), 0.001);

    // Physical water Schlick Fresnel (IOR 1.333 -> F0 = 0.02)
    let fres = 0.02 + 0.98 * pow(clamp(1.0 - ndv, 0.0, 1.0), 4.4);

    let has_sun = globals.misc.w > 0.5 && max(globals.sun_colour.r, max(globals.sun_colour.g, globals.sun_colour.b)) > 0.001;
    let sun_dir = normalize(select(vec3<f32>(0.58, -0.48, 0.66), globals.sun_dir.xyz, has_sun));
    let sun_lin = select(vec3<f32>(0.78, 0.80, 0.70), srgb_to_linear(globals.sun_colour.rgb), has_sun);
    let sky_lin = srgb_to_linear(max(globals.hemi_sky.rgb, vec3<f32>(0.18, 0.32, 0.48)));
    let sun_vis = sample_sun_shadow(in.world_pos, n_geom);

    // Luminous crystal-clear Telos oasis river body: rich jewel-toned emerald-teal / sapphire-jade
    // Beer-Lambert depth tint down the deep 3 m thalweg, turning clearer emerald-aqua along the
    // shallow rocky margins so natural dark wet bank stones read without exposing low-poly canal seams!
    let caust = ocean_caustics_rgb(p_flow * 0.95 + vec2<f32>(0.0, -t * 1.55), t * 1.20);
    let deep_jade = vec3<f32>(0.008, 0.245, 0.355);
    let shallow_emerald = vec3<f32>(0.024, 0.425, 0.445);
    let water_albedo = mix(shallow_emerald, deep_jade, channel_depth * (0.65 + 0.35 * f1_0));
    let water_light = sun_lin * (0.36 + 0.64 * sun_vis) * 0.74 + sky_lin * 1.02 + vec3<f32>(0.032, 0.072, 0.090);
    let stream_col = water_albedo * water_light
                   + caust * vec3<f32>(0.20, 0.68, 0.74) * (0.38 * (0.38 + 0.62 * sun_vis) * (0.35 + 0.65 * channel_depth));

    // High-contrast realistic canyon Fresnel mirror reflection:
    // Center sky-slit reflects vivid saturated Telos azure sky & sunlit golden horizon;
    // side reflections & near-bank ripples reflect deep shadowed obsidian-basalt cliffs and
    // warm sunlit mossy west rim rock -- creating crisp, unmistakable liquid-water contrast!
    let refl = reflect(-v, n_creek);
    let sky_elev = smoothstep(0.04, 0.42, refl.z);
    let center_slit = 1.0 - smoothstep(0.22, 0.74, abs(refl.x) + bank_frac * 0.42);
    let sky_slit = clamp(sky_elev * (0.16 + 0.84 * center_slit), 0.0, 1.0);
    let horiz_sun = pow(max(dot(refl, sun_dir), 0.0), 16.0) * 0.58;
    let sky_refl = mix(
        vec3<f32>(0.05, 0.36, 0.74) + sky_lin * 0.78,
        vec3<f32>(0.07, 0.44, 0.92) + sky_lin * 1.52,
        smoothstep(0.04, 0.60, refl.z)
    ) + sun_lin * horiz_sun * (0.40 + 0.60 * sun_vis);
    let west_sunlit_wall = smoothstep(0.0, -0.55, refl.x) * smoothstep(-0.04, 0.36, refl.z);
    let cliff_refl = mix(
        vec3<f32>(0.012, 0.022, 0.030),
        vec3<f32>(0.068, 0.084, 0.048),
        west_sunlit_wall * 0.78
    ) + sky_lin * 0.04;
    let refl_env = mix(cliff_refl, sky_refl, sky_slit);

    // Clean downstream (+Y) whitewater current ribbons, crisp V-wakes streaming behind the
    // mid-stream boulders (`walkrock07` peaks near `(395.8, 148.5)` & `(391.4, 148.2)`), and
    // delicate rocky waterline lapping froth!
    let ribbon_n = fbm3(vec3<f32>(p_flow.x * 2.70, p_flow.y * 0.16 - t * 2.15 * flow_spd, t * 0.40));
    let streak_hi = noise3(vec3<f32>(p_flow.x * 5.60, p_flow.y * 0.44 - t * 3.15 * flow_spd, t * 0.76 + 1.9));
    let micro_froth = noise3(vec3<f32>(p_flow.x * 10.2, p_flow.y * 2.80 - t * 5.40 * flow_spd, t * 1.42));
    let ribbon_field = ribbon_n * 0.56 + streak_hi * 0.30 + micro_froth * 0.14;
    let center_ribbons = smoothstep(0.65, 0.85, ribbon_field)
                       * (0.35 + 0.65 * smoothstep(0.32, 0.76, micro_froth))
                       * (0.45 + 0.55 * channel_depth) * 0.58;

    // Downstream (+Y) aerated V-wakes streaming behind both mid-stream boulders
    let dy_a = p_xy.y - 148.5;
    let dx_a = abs(p_xy.x - 395.8);
    let wake_a = smoothstep(-1.4, 0.6, dy_a) * (1.0 - smoothstep(1.5, 13.5, dy_a))
               * (1.0 - smoothstep(0.65 + max(dy_a, 0.0) * 0.14, 2.35 + max(dy_a, 0.0) * 0.24, dx_a));
    let dy_b = p_xy.y - 148.0;
    let dx_b = abs(p_xy.x - 391.4);
    let wake_b = smoothstep(-1.2, 0.6, dy_b) * (1.0 - smoothstep(1.2, 11.5, dy_b))
               * (1.0 - smoothstep(0.55 + max(dy_b, 0.0) * 0.13, 2.05 + max(dy_b, 0.0) * 0.22, dx_b));
    let rock_wake = clamp(max(wake_a, wake_b), 0.0, 1.0)
                  * smoothstep(0.34, 0.78, ribbon_n * 0.55 + streak_hi * 0.25 + micro_froth * 0.20) * 0.82;

    // Delicate water-edge lapping micro-foam strictly along the flat rocky banks
    let bank_lip = smoothstep(0.76, 0.98, bank_frac) * smoothstep(0.42, 0.80, streak_hi * 0.52 + micro_froth * 0.48) * 0.48;
    let foam = clamp(center_ribbons + rock_wake + bank_lip, 0.0, 0.88);

    // Crisp Cook-Torrance GGX direct sunlight diamonds + bright canyon sky-slit micro-glints!
    let h_raw = v + sun_dir;
    let h_v = select(n_creek, h_raw * inverseSqrt(max(dot(h_raw, h_raw), 1e-10)), dot(h_raw, h_raw) > 1e-10);
    let ndh = max(dot(n_creek, h_v), 0.0);
    let ndl = max(dot(n_creek, sun_dir), 0.0);
    let hdv = max(dot(h_v, v), 0.0);
    let r_w = mix(0.020, 0.34, foam);
    let a_w = r_w * r_w;
    let a2_w = max(a_w * a_w, 1e-5);
    let ggx_s = ((ggx_ndf(ndh, a2_w) * smith_ggx(ndv, max(ndl, 0.01), r_w) * fresnel_schlick(hdv, vec3<f32>(0.02)))
              / max(4.0 * ndv * max(ndl, 0.01), 1e-4)) * ndl;
    let sp_gate = smoothstep(0.50, 0.86, f3_0 * 0.62 + f2_0 * 0.38);
    let sky_dir = normalize(vec3<f32>(0.06, -0.34, 0.94));
    let h_sky = normalize(v + sky_dir);
    let ndh_sky = max(dot(n_creek, h_sky), 0.0);
    let sky_glint = pow(ndh_sky, 115.0) * 0.65 + pow(ndh_sky, 360.0) * sp_gate * 2.45;
    let sun_glint = pow(ndh, 180.0) * 1.35 + pow(ndh, 480.0) * sp_gate * 3.90;
    let spec_col = ((sun_lin * 1.35 + vec3<f32>(0.26, 0.27, 0.22)) * (ggx_s * 0.65 + sun_glint) * (0.32 + 0.68 * sun_vis)
                 + (sky_lin * 1.35 + vec3<f32>(0.22, 0.32, 0.40)) * (sky_glint * 0.54))
                 * (1.0 - foam * 0.84);

    let refl_w = clamp(0.16 + 0.82 * fres, 0.0, 0.92) * (1.0 - foam * 0.76);
    let clear_river = mix(stream_col, refl_env, refl_w) + spec_col;
    let foam_albedo = vec3<f32>(0.88, 0.94, 0.95);
    let foam_lit = foam_albedo * (sun_lin * (0.38 + 0.62 * sun_vis) * 0.58 + sky_lin * 0.78 + vec3<f32>(0.16, 0.20, 0.22));
    var lin = mix(clear_river, foam_lit, foam * 0.84);

    let peak = max(lin.r, max(lin.g, lin.b));
    lin = lin / (1.0 + 0.34 * peak);
    var rgb = min(linear_to_srgb(lin), vec3<f32>(0.805));
    if (globals.misc.z > 0.5) {
        rgb = vec3<f32>(dot(rgb, vec3<f32>(0.30, 0.59, 0.11)) * 0.65);
    }
    rgb = apply_telos_fog(rgb, in.fog_distance);

    // Physical Beer-Lambert depth opacity: semi-clear right at the rocky shoreline margin (`~0.58`)
    // so wet bank stones blend naturally into the water edge, deepening smoothly across the 3 m
    // emerald-sapphire river channel (`0.88`) so sharp low-poly `Loft02` canal creases stay naturally
    // veiled beneath deep flowing water while Fresnel sky reflections, glints & wakes gleam on top!
    let spec_luma = clamp(max(spec_col.r, max(spec_col.g, spec_col.b)), 0.0, 1.0);
    let base_a = mix(0.60, 0.88, smoothstep(0.05, 0.65, channel_depth));
    let out_a = clamp((base_a + 0.30 * fres + 0.36 * foam + min(spec_luma * 0.35, 0.35)) * mouth_fade, 0.0, 0.96);
    return vec4<f32>(rgb, out_a);
}

// ============================================================================
// Fragment Shader: Coastal Beach Sand & Sunlit Underwater Seabed Caustics
// ============================================================================

@fragment
fn fs_telos_seabed(in: SurfaceOut) -> @location(0) vec4<f32> {
    // Hoist all texture samples into uniform control flow.
    let base_s = textureSample(diffuse_tex, tex_sampler, in.uv0);
    let lm_s = textureSample(lightmap_tex, tex_sampler, in.uv1);
    let sand_uv = in.world_pos.xy * 0.22;
    let sand_n_tex = textureSample(sand_normal_tex, pbr_sampler, sand_uv).xyz * 2.0 - vec3<f32>(1.0);
    let sand_orm = textureSample(sand_orm_tex, pbr_sampler, sand_uv);

    let ng_sq = dot(in.world_normal, in.world_normal);
    let n_geom = select(vec3<f32>(0.0, 0.0, 1.0), in.world_normal * inverseSqrt(ng_sq), ng_sq > 1e-10);
    // World-XY tangent basis aligned with horizontal beach/seabed plane
    let n = normalize(vec3<f32>(
        n_geom.x + sand_n_tex.x * 0.65,
        n_geom.y + sand_n_tex.y * 0.65,
        max(n_geom.z * 0.85 + sand_n_tex.z * 0.15, 0.20)
    ));

    let to_cam = globals.camera.xyz - in.world_pos;
    let v = normalize(to_cam);
    let ndv = max(dot(n, v), 0.001);

    let t = globals.misc.x;
    let water_z = surf.water_params.x;
    let p_xy = in.world_pos.xy;
    let depth01 = coastal_bay_depth01(p_xy);

    // Harmonize sand color/brightness seamlessly across `Object09` (`TEL_sand01`), `Object12`
    // (`tel_sand04`), and `Box02` (`TEL_sand05`) so ZERO straight-line two-tone seam ever splits
    // the foreground beach, while strictly preserving grass-to-sand transitions along the inland rim!
    let base_srgb = base_s.rgb;
    let is_sand_pixel = 1.0 - smoothstep(0.04, 0.16, base_srgb.g - base_srgb.r);
    let dune_var = fbm3(vec3<f32>(p_xy * 0.11, 0.7));
    let fine_grain = noise3(vec3<f32>(p_xy * 4.5, 2.1)) - 0.5;
    let unified_sand = vec3<f32>(0.71, 0.62, 0.48) * (0.91 + 0.15 * dune_var + 0.06 * fine_grain);
    let sand_blended = mix(base_srgb, unified_sand, is_sand_pixel * 0.86);
    var albedo = srgb_to_linear(clamp(sand_blended, vec3<f32>(0.0), vec3<f32>(0.84)));
    let ao = mix(0.84, 1.0, sand_orm.r);
    var rough = clamp(sand_orm.g, 0.45, 0.92);

    // Narrow realistic tidal wet-sand swash band (`~2.8 m` along the curved waterline) darkening
    // damp beach sand with glossy sky reflection as each wave recedes, while keeping upper dry
    // beach sand (`Z >= 94.19` or `shore_dist < -2.8 m`) 100% warm, sunlit, and matte!
    let shore_y = telos_bay_shore_y(p_xy.x);
    let swash_wave = 0.90 * sin(t * 1.25 + p_xy.x * 0.11) + 0.45 * cos(t * 1.85 - p_xy.x * 0.19);
    let shore_dist = p_xy.y - shore_y;
    let bay_wet = smoothstep(-2.8 + swash_wave * 0.65, 0.8 + swash_wave * 0.65, shore_dist)
                * (1.0 - smoothstep(water_z + 0.03, water_z + 0.10, in.world_pos.z));
    let deep_z_wet = smoothstep(0.45, 0.90, water_z - in.world_pos.z);
    let wet_mask = clamp(max(bay_wet, deep_z_wet), 0.0, 1.0);

    albedo = mix(albedo, albedo * vec3<f32>(0.56, 0.61, 0.66), wet_mask * 0.86);
    rough = mix(rough, 0.12, wet_mask * 0.86);

    // Directional sun + 9-tap PCF shadows + harmonized lightmap grounding (clamped on beach sand
    // so mismatched vanilla lightmap seams between `Object09`/`Object12`/`Box02` never show!)
    let sun_dir = normalize(globals.sun_dir.xyz);
    let sun_lin = srgb_to_linear(max(globals.sun_colour.rgb, vec3<f32>(0.72, 0.74, 0.65)));
    let sky_lin = srgb_to_linear(max(globals.hemi_sky.rgb, vec3<f32>(0.22, 0.32, 0.42)));
    let gnd_lin = srgb_to_linear(max(globals.hemi_ground.rgb, vec3<f32>(0.14, 0.18, 0.14)));
    let sun_vis = sample_sun_shadow(in.world_pos, n_geom);
    let raw_lm = select(1.0, clamp(dot(lm_s.rgb, vec3<f32>(0.30, 0.59, 0.11)) * 1.65, 0.44, 1.04), draw.params.x > 0.5);
    let lm_gate = mix(raw_lm, mix(raw_lm, 0.92, 0.72), is_sand_pixel);

    let ndl = max(dot(n, sun_dir), 0.0);
    let h_v = normalize(v + sun_dir);
    let ndh = max(dot(n, h_v), 0.0);
    let hdv = max(dot(h_v, v), 0.0);
    let f0 = vec3<f32>(mix(0.024, 0.038, wet_mask));
    let a = rough * rough;
    let a2 = max(a * a, 1e-4);
    let spec = ((ggx_ndf(ndh, a2) * smith_ggx(ndv, max(ndl, 0.01), rough) * fresnel_schlick(hdv, f0))
             / max(4.0 * ndv * max(ndl, 0.01), 1e-4)) * ndl;

    let hemi_env = mix(gnd_lin, sky_lin, clamp(n.z * 0.5 + 0.5, 0.0, 1.0));
    var lin = albedo * (hemi_env * 0.90 * ao + sun_lin * (ndl * sun_vis * 0.88)) * lm_gate
            + sun_lin * spec * (0.30 + 1.05 * wet_mask) * sun_vis;

    // Wet swash-zone sky reflection sheen as ocean surf recedes over smooth wet beach sand!
    if (wet_mask > 0.02) {
        let fres_wet = 0.02 + 0.98 * pow(clamp(1.0 - ndv, 0.0, 1.0), 4.5);
        lin += sky_lin * (fres_wet * wet_mask * 0.48);
    }

    // SUPER MARIO SUNSHINE PROJECTED CHROMATIC VORONOI UNDERWATER CAUSTICS ON SUNLIT SEABED!
    // Strictly gated to submerged sand underneath visible translucent water (`shore_dist >= 0.15`)
    // OR deep seabed (`world_pos.z < water_z - 0.45`) with crisp bloom-safe intensity (`<= 0.80`)!
    let bay_sub = smoothstep(0.15 + swash_wave * 0.65, 3.2 + swash_wave * 0.65, shore_dist)
                * (1.0 - smoothstep(water_z + 0.02, water_z + 0.09, in.world_pos.z));
    let deep_z_sub = smoothstep(0.45, 0.90, water_z - in.world_pos.z);
    let sub_mask = clamp(max(bay_sub, deep_z_sub), 0.0, 1.0);
    if (sub_mask > 0.005) {
        let ow_c = eval_ocean_waves(p_xy, t, depth01, 0.0);
        let dyn_c = eval_dynamic_ripples(p_xy);
        let refr_xy = p_xy + (ow_c.yz * 0.72 + dyn_c.yz * 1.10);
        let caust_raw = ocean_caustics_rgb(refr_xy, t * 0.95);
        // Sharpen filaments so caustics read as crisp shimmering sunlit webs rather than a cyan wash!
        let caust = pow(clamp(caust_raw * 0.92, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(1.35));
        let sub_depth = max(water_z - in.world_pos.z, depth01 * 2.4);
        let beer_sub = exp(-sub_depth * vec3<f32>(0.55, 0.18, 0.10));
        let up_fac = clamp(n.z * 0.80 + 0.20, 0.0, 1.0);
        let caust_gain = surf.water_params.z * (0.28 + 0.72 * sun_vis) * sub_mask * up_fac;
        let caust_rad = caust * vec3<f32>(0.36, 0.74, 0.82) * beer_sub * (caust_gain * 0.76);
        lin += (albedo * 1.25 + vec3<f32>(0.06, 0.14, 0.16)) * caust_rad;
        lin = mix(lin, lin * vec3<f32>(0.78, 0.96, 1.02), sub_mask * 0.38);
    }

    let peak = max(lin.r, max(lin.g, lin.b));
    lin = lin / (1.0 + 0.32 * peak);
    // Strict bloom-safe clamp (`<= 0.80`, safely below `glow.rs` 0.847 threshold -> ZERO neon-cyan bloom!)
    var rgb = min(linear_to_srgb(lin), vec3<f32>(0.80));
    if (globals.misc.z > 0.5) {
        rgb = vec3<f32>(dot(rgb, vec3<f32>(0.30, 0.59, 0.11)) * 0.65);
    }
    rgb = apply_telos_fog(rgb, in.fog_distance);
    return vec4<f32>(rgb, 1.0);
}

// ============================================================================
// Fragment Shaders: Sheer Tri-Planar PBR Orbital-Bombardment Blasted Cliffs
// ============================================================================

fn unpack_triplanar_normal(n_tex: vec3<f32>, strength: f32) -> vec3<f32> {
    let t = n_tex * 2.0 - vec3<f32>(1.0);
    return normalize(vec3<f32>(t.x * strength, t.y * strength, max(t.z, 0.15)));
}

fn shade_telos_cliff(in: SurfaceOut, preserve_oasis_grass: bool) -> vec4<f32> {
    // Hoist ALL texture samples to uniform control flow before any per-fragment branch!
    let base_s = textureSample(diffuse_tex, tex_sampler, in.uv0);
    let lm_s = textureSample(lightmap_tex, tex_sampler, in.uv1);

    let sc = surf.cliff_params.z;
    let wp = in.world_pos * sc;
    let uv_x = wp.yz;
    let uv_y = wp.xz;
    let uv_z = wp.xy;

    // Sample tri-planar blasted basalt (sheer vertical escarpment faces)
    let ba_x = textureSample(basalt_albedo_tex, pbr_sampler, uv_x).rgb;
    let ba_y = textureSample(basalt_albedo_tex, pbr_sampler, uv_y).rgb;
    let ba_z = textureSample(basalt_albedo_tex, pbr_sampler, uv_z).rgb;
    let bn_x = textureSample(basalt_normal_tex, pbr_sampler, uv_x).xyz;
    let bn_y = textureSample(basalt_normal_tex, pbr_sampler, uv_y).xyz;
    let bn_z = textureSample(basalt_normal_tex, pbr_sampler, uv_z).xyz;
    let bo_x = textureSample(basalt_orm_tex, pbr_sampler, uv_x).rgb;
    let bo_y = textureSample(basalt_orm_tex, pbr_sampler, uv_y).rgb;
    let bo_z = textureSample(basalt_orm_tex, pbr_sampler, uv_z).rgb;

    // Sample tri-planar fault-shifted granite strata (breaks repetition & enriches stepped ledges!)
    let st_sc = sc * 0.78;
    let wps = in.world_pos * st_sc;
    let sa_x = textureSample(strata_albedo_tex, pbr_sampler, wps.yz).rgb;
    let sa_y = textureSample(strata_albedo_tex, pbr_sampler, wps.xz).rgb;
    let sa_z = textureSample(strata_albedo_tex, pbr_sampler, wps.xy).rgb;
    let sn_x = textureSample(strata_normal_tex, pbr_sampler, wps.yz).xyz;
    let sn_y = textureSample(strata_normal_tex, pbr_sampler, wps.xz).xyz;
    let sn_z = textureSample(strata_normal_tex, pbr_sampler, wps.xy).xyz;
    let so_x = textureSample(strata_orm_tex, pbr_sampler, wps.yz).rgb;
    let so_y = textureSample(strata_orm_tex, pbr_sampler, wps.xz).rgb;
    let so_z = textureSample(strata_orm_tex, pbr_sampler, wps.xy).rgb;

    let ng_sq = dot(in.world_normal, in.world_normal);
    let n_geom = select(vec3<f32>(0.0, 0.0, 1.0), in.world_normal * inverseSqrt(ng_sq), ng_sq > 1e-10);

    // Sharp tri-planar projection weights eliminating 2004 KOTOR UV stretching on tall cliffs!
    var tw = pow(abs(n_geom), vec3<f32>(4.0));
    tw = tw / max(tw.x + tw.y + tw.z, 1e-5);

    // Macro geological strata-vs-basalt blend breaks up any repeating tile pattern across 200m cliffs
    let macro_band = fbm3(in.world_pos * vec3<f32>(0.045, 0.045, 0.095));
    let ledge_bias = smoothstep(0.38, 0.78, abs(n_geom.z));
    let strata_mix = clamp(smoothstep(0.36, 0.68, macro_band) * 0.62 + ledge_bias * 0.55, 0.0, 0.85);

    let basalt_alb = srgb_to_linear(ba_x * tw.x + ba_y * tw.y + ba_z * tw.z);
    let strata_alb = srgb_to_linear(sa_x * tw.x + sa_y * tw.y + sa_z * tw.z);
    var rock_alb = mix(basalt_alb, strata_alb, strata_mix);

    let basalt_orm = bo_x * tw.x + bo_y * tw.y + bo_z * tw.z;
    let strata_orm = so_x * tw.x + so_y * tw.y + so_z * tw.z;
    let rock_orm = mix(basalt_orm, strata_orm, strata_mix);

    // Whiteout tri-planar world normal perturbation (exact sign-preserving across all +/- axes!)
    let n_str = surf.cliff_params.w;
    let btx = unpack_triplanar_normal(bn_x, n_str);
    let bty = unpack_triplanar_normal(bn_y, n_str);
    let btz = unpack_triplanar_normal(bn_z, n_str);
    let stx = unpack_triplanar_normal(sn_x, n_str);
    let sty = unpack_triplanar_normal(sn_y, n_str);
    let stz = unpack_triplanar_normal(sn_z, n_str);

    let nx_t = normalize(mix(btx, stx, strata_mix));
    let ny_t = normalize(mix(bty, sty, strata_mix));
    let nz_t = normalize(mix(btz, stz, strata_mix));

    let sx = select(-1.0, 1.0, n_geom.x >= 0.0);
    let sy = select(-1.0, 1.0, n_geom.y >= 0.0);
    let sz = select(-1.0, 1.0, n_geom.z >= 0.0);
    let wn_x = vec3<f32>(nx_t.z * sx, nx_t.x, nx_t.y);
    let wn_y = vec3<f32>(ny_t.x, ny_t.z * sy, ny_t.y);
    let wn_z = vec3<f32>(nz_t.x, nz_t.y, nz_t.z * sz);
    var n = normalize(wn_x * tw.x + wn_y * tw.y + wn_z * tw.z);

    // Orbital-bombardment height charring & dramatic geological contrast:
    // Upper sheer blasted cliff faces carry scorched obsidian-charcoal scars contrasting stark
    // sunlit mineral cleavage ridges against the miraculous emerald Ithorian oasis below!
    let h_frac = clamp((in.world_pos.z - surf.cliff_params.x) / max(surf.cliff_params.y - surf.cliff_params.x, 1.0), 0.0, 1.0);
    let scorch_noise = fbm3(in.world_pos * vec3<f32>(0.08, 0.08, 0.035) + vec3<f32>(4.2, 1.9, 0.0));
    let scorch_mask = smoothstep(0.18, 0.72, h_frac) * smoothstep(0.32, 0.74, scorch_noise) * (1.0 - ledge_bias * 0.65);
    rock_alb = mix(rock_alb, rock_alb * vec3<f32>(0.46, 0.48, 0.52), scorch_mask * 0.72);

    var albedo = rock_alb;
    var ao = clamp(rock_orm.r, 0.18, 1.0);
    var rough = clamp(rock_orm.g, 0.24, 0.96);
    var metallic = clamp(rock_orm.b, 0.0, 0.18);

    // On `tel_rock` oasis-transition cliff walls, blend seamless crevice moss from `pr_tel_surf_cliff_oasis`
    // AND organic world-space Ithorian emerald moss right along upward ledges & low oasis cliff bases
    // (ZERO repeating UV horizontal green stripes across 30-82m tall cliffs!).
    if (preserve_oasis_grass) {
        let tex_moss = smoothstep(0.035, 0.14, base_s.g - max(base_s.r, base_s.b));
        let oasis_floor_near = max(
            1.0 - smoothstep(93.8, 97.6, in.world_pos.z),
            smoothstep(109.2, 110.4, in.world_pos.z) * (1.0 - smoothstep(110.8, 113.2, in.world_pos.z))
        );
        let moss_patch = fbm3(in.world_pos * vec3<f32>(0.22, 0.22, 0.28) + vec3<f32>(1.7, 5.3, 0.9));
        let up_ledge = smoothstep(0.28, 0.76, n.z);
        let world_moss = clamp(
            (oasis_floor_near * 0.68 + up_ledge * 0.52) * smoothstep(0.38, 0.72, moss_patch),
            0.0,
            0.85
        );
        let moss_mask = clamp(max(tex_moss * 0.75, world_moss), 0.0, 0.88);
        if (moss_mask > 0.001) {
            let moss_lin = mix(vec3<f32>(0.022, 0.072, 0.018), vec3<f32>(0.072, 0.185, 0.038), moss_patch);
            albedo = mix(albedo, moss_lin, moss_mask);
            rough = mix(rough, 0.72, moss_mask);
            metallic = mix(metallic, 0.0, moss_mask);
        }
    }

    // Coastal wave-splash wet dark basalt & underwater caustics where cliff reefs meet the ocean,
    // plus strictly water-elevation-gated riverbed wetness on submerged `Loft02` stones inside the
    // south gorge (NEVER painting blue caustics onto dry bank boulders or dry canyon cliffs!).
    let water_z = surf.water_params.x;
    let t = globals.misc.x;
    let splash_wash = 0.16 * sin(t * 1.45 + in.world_pos.x * 0.25 + in.world_pos.y * 0.20);
    let wet_cliff = (1.0 - smoothstep(water_z - 0.15, water_z + 1.10 + splash_wash, in.world_pos.z))
                  * smoothstep(292.0, 304.0, in.world_pos.y);
    // Exact horizontal downhill water elevation matching `vs_telos_creek` 1:1 (`telos_creek_water_z`):
    // creates a crisp 18 cm dark wet-rock splash collar right at the flat waterline on `Loft02`
    // while keeping upper embankments, grassy rims, and far-south backpack boulders 100% dry!
    let creek_water_z = telos_creek_water_z(in.world_pos.y);
    let in_creek_xy = smoothstep(376.0, 381.0, in.world_pos.x)
                    * (1.0 - smoothstep(401.0, 405.5, in.world_pos.x))
                    * smoothstep(112.0, 117.0, in.world_pos.y)
                    * (1.0 - smoothstep(186.5, 189.5, in.world_pos.y));
    let creek_wet = in_creek_xy * (1.0 - smoothstep(creek_water_z - 0.04, creek_water_z + 0.18, in.world_pos.z));
    let creek_sub = in_creek_xy * smoothstep(0.03, 0.22, creek_water_z - in.world_pos.z);
    let creek_depth_m = max(creek_water_z - in.world_pos.z, 0.0) * in_creek_xy;
    let wet_m = clamp(max(wet_cliff, creek_wet * 0.85), 0.0, 1.0);
    albedo = mix(albedo, albedo * vec3<f32>(0.46, 0.52, 0.56), wet_m * 0.85);
    // Natural underwater Beer-Lambert darkening below the river waterline so submerged `Loft02`
    // canyon slopes melt organically into deep emerald-shadowed riverbed depth.
    albedo = albedo * mix(1.0, exp(-creek_depth_m * 0.55), creek_sub);
    rough = mix(rough, 0.18, wet_m * 0.80);

    // Cook-Torrance GGX PBR lighting under radiant Telos coastal sun + 9-tap PCF shadows!
    let to_cam = globals.camera.xyz - in.world_pos;
    let v = normalize(to_cam);
    let ndv = max(dot(n, v), 0.001);
    let sun_dir = normalize(globals.sun_dir.xyz);
    let sun_lin = srgb_to_linear(max(globals.sun_colour.rgb, vec3<f32>(0.76, 0.78, 0.68)));
    let sky_lin = srgb_to_linear(max(globals.hemi_sky.rgb, vec3<f32>(0.22, 0.32, 0.42)));
    let gnd_lin = srgb_to_linear(max(globals.hemi_ground.rgb, vec3<f32>(0.14, 0.18, 0.14)));

    let raw_ndl = dot(n, sun_dir);
    let ndl = max(raw_ndl, 0.0);
    var sun_vis = 1.0;
    if (raw_ndl > -0.04) {
        sun_vis = sample_sun_shadow(in.world_pos, n_geom);
    }
    let lm_luma = dot(lm_s.rgb, vec3<f32>(0.30, 0.59, 0.11));
    let lm_gate = select(1.0, clamp(lm_luma * 1.90, 0.32, 1.10), draw.params.x > 0.5);

    let f0 = mix(vec3<f32>(mix(0.032, 0.052, wet_m)), albedo, metallic);
    let a = rough * rough;
    let a2 = max(a * a, 1e-4);
    var direct_lo = vec3<f32>(0.0);
    if (ndl > 0.0) {
        let h_v = normalize(v + sun_dir);
        let ndh = max(dot(n, h_v), 0.0);
        let hdv = max(dot(h_v, v), 0.0);
        let spec = (ggx_ndf(ndh, a2) * smith_ggx(ndv, ndl, rough) * fresnel_schlick(hdv, f0))
                 / max(4.0 * ndv * ndl, 1e-4);
        let kd = (vec3<f32>(1.0) - fresnel_schlick(hdv, f0)) * (1.0 - metallic);
        // Crisp sunlit faceted cleavage highlights + vitrified volcanic obsidian sheen!
        direct_lo += (kd * albedo + spec * PI * mix(0.68, 1.15, wet_m)) * sun_lin * (ndl * sun_vis * 1.08);
    }

    // Grounded hemisphere sky/oasis bounce (cool coastal sky above, subtle emerald-earth bounce below)
    let hemi_t = clamp(n.z * 0.5 + 0.5, 0.0, 1.0);
    let hemi_col = mix(gnd_lin * 0.85, sky_lin * 1.15, hemi_t);
    var lin = albedo * hemi_col * (ao * 0.72 * lm_gate) + direct_lo * (0.45 + 0.55 * lm_gate);

    // Subtle grazing sky-sheen on wet coastal reefs & vitrified volcanic basalt edges
    let fres_env = pow(clamp(1.0 - ndv, 0.0, 1.0), 4.2);
    lin += sky_lin * (fres_env * (0.04 + 0.36 * wet_m) * ao);

    // Underwater chromatic caustics strictly on submerged coastal cliff reefs & horizontal submerged
    // `Loft02` riverbed stones (excluding steep 45-degree canal sidewalls via `smoothstep(0.70, 0.94, n.z)`).
    let sub_ocean = smoothstep(-0.05, 0.25, water_z - in.world_pos.z) * smoothstep(298.0, 306.0, in.world_pos.y);
    let sub_c = max(sub_ocean * 0.72, creek_sub * 0.30 * smoothstep(0.70, 0.94, n.z));
    if (sub_c > 0.005) {
        let caust = ocean_caustics_rgb(in.world_pos.xy + vec2<f32>(0.0, -t * 0.65), t * 0.95);
        let up_fac = clamp(n.z * 0.75 + 0.25, 0.0, 1.0);
        lin += (albedo * 1.25 + vec3<f32>(0.05, 0.12, 0.14)) * caust * vec3<f32>(0.28, 0.66, 0.74)
             * (sub_c * up_fac * (0.30 + 0.70 * sun_vis) * 0.90);
    }

    let peak = max(lin.r, max(lin.g, lin.b));
    lin = lin / (1.0 + 0.26 * peak);
    var rgb = min(linear_to_srgb(lin), vec3<f32>(0.805));
    if (globals.misc.z > 0.5) {
        rgb = vec3<f32>(dot(rgb, vec3<f32>(0.30, 0.59, 0.11)) * 0.65);
    }
    rgb = apply_telos_fog(rgb, in.fog_distance);
    return vec4<f32>(rgb, 1.0);
}

@fragment
fn fs_telos_cliff_basalt(in: SurfaceOut) -> @location(0) vec4<f32> {
    return shade_telos_cliff(in, false);
}

@fragment
fn fs_telos_cliff_oasis(in: SurfaceOut) -> @location(0) vec4<f32> {
    return shade_telos_cliff(in, true);
}
"#;

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_scope_targets_only_telos_surface_restoration_zones() {
        assert!(is_telos_surface_module("231tel"));
        assert!(is_telos_surface_module("231TEL"));
        assert!(is_telos_surface_module("233tel"));
        assert!(!is_telos_surface_module("232tel")); // Subterranean military base
        assert!(!is_telos_surface_module("204tel")); // Citadel station
        assert!(!is_telos_surface_module("211tel")); // R4 swoop track
        assert!(!is_telos_surface_module("261tel")); // Polar plateau
        assert!(!is_telos_surface_module(""));
    }

    #[test]
    fn classifies_exact_231tel_water_seabed_and_cliff_meshes() {
        // Shallow coastal bay overlay (`Box12` / `TEL_sand02`)
        assert_eq!(
            classify_surface_names("231telD", "Box12", "TEL_sand02"),
            TelosSurfaceRole::OceanShallowBay
        );
        // Open deep ocean plane (`Plane02new` / `TEL_water01`)
        assert_eq!(
            classify_surface_names("231telSB", "Plane02new", "TEL_water01"),
            TelosSurfaceRole::OceanDeepOpen
        );
        // Inland oasis creek (`runningwater` / `dan_water03n` / retail `dxn_water03`)
        assert_eq!(
            classify_surface_names("231telD", "runningwater", "dan_water03n"),
            TelosSurfaceRole::InlandCreek
        );
        assert_eq!(
            classify_surface_names("231telD", "runningwater", "dxn_water03"),
            TelosSurfaceRole::InlandCreek
        );
        // Coastal seabed & beach sand (`Box02` / `Object12` / `Object09` / `Object39`)
        assert_eq!(
            classify_surface_names("231telD", "Box02", "TEL_sand05"),
            TelosSurfaceRole::SeabedAndBeach
        );
        assert_eq!(
            classify_surface_names("231telD", "Object12", "tel_sand04"),
            TelosSurfaceRole::SeabedAndBeach
        );
        assert_eq!(
            classify_surface_names("231telD", "Object09", "TEL_sand01"),
            TelosSurfaceRole::SeabedAndBeach
        );
        // Sheer blasted orbital cliffs + oasis transitions (including scoped override prefix!)
        assert_eq!(
            classify_surface_names("231telWE", "Object02", "__pr_ovr_231tel_surf__tel_rock"),
            TelosSurfaceRole::BlastedCliffOasis
        );
        assert_eq!(
            classify_surface_names("231telA", "Box01", "tel_rock02"),
            TelosSurfaceRole::BlastedCliffBasalt
        );
        assert_eq!(
            classify_surface_names("231telD", "rocks", "tel_rock02"),
            TelosSurfaceRole::BlastedCliffBasalt
        );
        // Shuttle interior & standard grass remain untouched
        assert_eq!(
            classify_surface_names("231telf", "Box01", "tel_rock02"),
            TelosSurfaceRole::Standard
        );
        assert_eq!(
            classify_surface_names("231telD", "Box11", "TEL_grss02"),
            TelosSurfaceRole::Standard
        );
    }

    #[test]
    fn water_ripple_ring_buffer_pushes_distinguishes_footsteps_vs_swoops_and_expires() {
        clear_water_ripples();
        set_water_level_z(DEFAULT_TELOS_SURFACE_WATER_Z);
        assert!((water_level_z() - 94.09).abs() < 1e-4);

        push_water_ripple([360.0, 310.0], 10.0, 0.9);
        push_water_ripple_aged([364.0, 312.0], 0.5, 10.0, 0.7);
        push_swoop_wake([380.0, 305.0], 10.0, 1.1, 4.2);

        let (count, gpu_slots) = active_water_ripples_gpu(10.4);
        assert_eq!(count, 3);
        // Footstep entries have positive strength; swoop wake has negative strength!
        assert!(gpu_slots[0][3] > 0.0);
        assert!((gpu_slots[0][2] - 0.4).abs() < 1e-3);
        assert!(gpu_slots[1][3] > 0.0);
        assert!((gpu_slots[1][2] - 0.9).abs() < 1e-3);
        assert!(gpu_slots[2][3] < 0.0);
        assert!((gpu_slots[2][2] - 0.4).abs() < 1e-3);

        // After RIPPLE_MAX_AGE_S, all ripples expire cleanly.
        let (expired_count, _) = active_water_ripples_gpu(15.0);
        assert_eq!(expired_count, 0);
    }

    #[test]
    fn seabed_shoreline_masks_keep_dry_beach_dry_and_flood_bay_and_deep_seabed() {
        fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
            let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        }
        // Mirror exact `fs_telos_seabed` wet & submerged caustic masks against the real 22-vertex cove!
        let eval_masks = |x: f32, y: f32, z: f32, swash_wave: f32| -> (f32, f32) {
            let wz = DEFAULT_TELOS_SURFACE_WATER_Z;
            let shore_dist = y - telos_bay_shore_y(x);
            let bay_wet = smoothstep(-2.8 + swash_wave * 0.65, 0.8 + swash_wave * 0.65, shore_dist)
                * (1.0 - smoothstep(wz + 0.03, wz + 0.10, z));
            let deep_z_wet = smoothstep(0.45, 0.90, wz - z);
            let wet = bay_wet.max(deep_z_wet).clamp(0.0, 1.0);

            let bay_sub = smoothstep(0.15 + swash_wave * 0.65, 3.2 + swash_wave * 0.65, shore_dist)
                * (1.0 - smoothstep(wz + 0.02, wz + 0.09, z));
            let deep_z_sub = smoothstep(0.45, 0.90, wz - z);
            let sub = bay_sub.max(deep_z_sub).clamp(0.0, 1.0);
            (wet, sub)
        };

        // 0. Verify exact retail cove contour: west sand spit (~314.7) & east cove (~311.6) stay
        //    far north of the center cove apex (~294.0 at X=371)!
        assert!((telos_bay_shore_y(315.0) - 314.67).abs() < 0.05);
        assert!((telos_bay_shore_y(370.5) - 294.05).abs() < 0.25);
        assert!((telos_bay_shore_y(405.0) - 311.58).abs() < 0.05);
        assert_eq!(telos_bay_shore_y(350.0), crate::footstep_fx::telos_bay_shore_y(350.0));

        // 1. Upper dry beach sand across west (`X=320, Y=306`), center (`X=371, Y=286`), and east
        //    (`X=405, Y=303`) MUST stay strictly 0.0 wet AND 0.0 submerged across every swash phase!
        for swash in [-1.35_f32, 0.0, 1.35] {
            for (x, y) in [(320.0_f32, 306.0_f32), (371.0, 286.0), (405.0, 303.0)] {
                for z in [94.02_f32, 94.09, 94.206] {
                    let (wet, sub) = eval_masks(x, y, z, swash);
                    assert_eq!(wet, 0.0, "dry beach at ({x},{y},{z}) swash={swash} must stay dry");
                    assert_eq!(sub, 0.0, "dry beach at ({x},{y},{z}) swash={swash} must have zero caustics");
                }
            }
            // Elevated upper beach (`Z=94.206`) stays dry even near the waterline!
            let (wet_hi, sub_hi) = eval_masks(371.0, 294.0, 94.206, swash);
            assert_eq!(wet_hi, 0.0);
            assert_eq!(sub_hi, 0.0);
        }

        // 2. Narrow glossy tidal swash margin (`1.2 m` south of waterline, `Z=94.023`): wet sheen, zero caustics!
        let (wet_swash, sub_swash) = eval_masks(371.0, telos_bay_shore_y(371.0) - 1.2, 94.023, -1.0);
        assert!(wet_swash > 0.2 && wet_swash < 0.85, "swash margin must darken smoothly: {wet_swash}");
        assert_eq!(sub_swash, 0.0);

        // 3. Submerged ankle-deep bay seabed (`Z=94.023`, `6 m` north of shoreline): FULL wet + FULL caustics!
        for swash in [-1.35_f32, 0.0, 1.35] {
            for x in [320.0_f32, 371.0, 405.0] {
                let (wet_bay, sub_bay) = eval_masks(x, telos_bay_shore_y(x) + 6.0, 94.023, swash);
                assert_eq!(wet_bay, 1.0);
                assert_eq!(sub_bay, 1.0);
            }
        }

        // 4. Deep offshore seabed (`Object39` Z=73.684, any Y): FULL wet + FULL caustics!
        let (wet_deep, sub_deep) = eval_masks(360.0, 200.0, 73.684, 0.0);
        assert_eq!(wet_deep, 1.0);
        assert_eq!(sub_deep, 1.0);

        // 5. Elevated coastal bluff above bay (`Y=320, Z=95.5`): strictly dry + zero caustics!
        let (wet_high, sub_high) = eval_masks(371.0, 320.0, 95.5, 0.0);
        assert_eq!(wet_high, 0.0);
        assert_eq!(sub_high, 0.0);

        // 6. Guardrail on WGSL source itself: ungated `let z_wet` / `let z_sub` must never return!
        assert!(TELOS_SURFACE_WGSL.contains("let deep_z_wet = smoothstep(0.45, 0.90, water_z - in.world_pos.z);"));
        assert!(TELOS_SURFACE_WGSL.contains("let deep_z_sub = smoothstep(0.45, 0.90, water_z - in.world_pos.z);"));
        assert!(!TELOS_SURFACE_WGSL.contains("let z_wet ="));
        assert!(!TELOS_SURFACE_WGSL.contains("let z_sub ="));
    }

    #[test]
    fn gpu_validates_all_telos_surface_and_redeemed_pbr_wgsl_pipelines() {
        let instance = crate::gpu::preferred_wgpu_instance();
        let Ok(adapter) = pollster::block_on(crate::gpu::request_adapter_robust(&instance, None)) else {
            return;
        };
        let Ok((device, queue)) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("telos_surface_test"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default(),
            memory_hints: wgpu::MemoryHints::Performance,
            trace: wgpu::Trace::Off,
        })) else {
            return;
        };
        // Enforce strict zero validation errors on both `TELOS_SURFACE_WGSL` and `redeemed_pbr.wgsl`!
        let err_flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let err_cb = err_flag.clone();
        device.on_uncaptured_error(Box::new(move |e| {
            eprintln!("WGPU VALIDATION ERROR in telos_surface test: {e}");
            err_cb.store(true, std::sync::atomic::Ordering::SeqCst);
        }));

        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("test_globals"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: std::num::NonZeroU64::new(crate::gpu::GLOBALS_BYTE_SIZE as u64),
                    },
                    count: None,
                },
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
            label: Some("test_draw"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: std::num::NonZeroU64::new(crate::gpu::DRAW_UNIFORM_BYTE_SIZE as u64),
                },
                count: None,
            }],
        });
        let tex_entry = |binding: u32, view_dimension: wgpu::TextureViewDimension| wgpu::BindGroupLayoutEntry {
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
            label: Some("test_material"),
            entries: &[
                tex_entry(0, wgpu::TextureViewDimension::D2),
                tex_entry(1, wgpu::TextureViewDimension::D2),
                tex_entry(2, wgpu::TextureViewDimension::Cube),
                tex_entry(3, wgpu::TextureViewDimension::D2),
            ],
        });

        // 1. Validate all 6 `TelosSurfaceGpu` ocean/seabed/cliff render pipelines + uniform upload.
        let ts = TelosSurfaceGpu::new(&device, &queue, &globals_layout, &draw_layout, &material_layout, 1);
        push_water_ripple([365.0, 315.0], 1.2, 0.9);
        push_swoop_wake([380.0, 308.0], 1.2, 1.0, 4.0);
        ts.update_frame(&queue, 1.5);
        assert!(ts.pipeline_for(TelosSurfaceRole::OceanShallowBay).is_some());
        assert!(ts.pipeline_for(TelosSurfaceRole::OceanDeepOpen).is_some());
        assert!(ts.pipeline_for(TelosSurfaceRole::InlandCreek).is_some());
        assert!(ts.pipeline_for(TelosSurfaceRole::SeabedAndBeach).is_some());
        assert!(ts.pipeline_for(TelosSurfaceRole::BlastedCliffBasalt).is_some());
        assert!(ts.pipeline_for(TelosSurfaceRole::BlastedCliffOasis).is_some());
        assert!(ts.pipeline_for(TelosSurfaceRole::Standard).is_none());

        // 2. Validate extended `redeemed_pbr.wgsl` (Mode -5 ocean water, Mode -6 seabed caustics,
        //    and `apply_polar_snow`) compiles with zero naga/DX12 validation errors.
        let _pbr_gpu = crate::redeemed_glb::RedeemedPbrGpu::new(&device, &queue, &globals_layout, 1);
        let _ = device.poll(wgpu::PollType::Wait);
        assert!(
            !err_flag.load(std::sync::atomic::Ordering::SeqCst),
            "expected zero wgpu/WGSL validation errors across TelosSurfaceGpu and RedeemedPbrGpu"
        );
    }

    #[test]
    fn real_231tel_runningwater_loads_and_classifies_as_inland_creek() {
        let install = std::path::Path::new(r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II");
        if !install.is_dir() || vanilla_lighting_override_disabled() {
            return;
        }
        let mut res = crate::resources::Resources::new(
            install,
            Some("231tel"),
            crate::resources::DEFAULT_TEXTURE_PACK,
        )
        .expect("231tel resources");
        let area = crate::area::Area::load(&mut res, "231tel", true).expect("231tel area");
        let scene = Scene::build(&mut res, &area, 1.0);
        // Strip verbose diagnostic print; keep clean assertions verifying `231telD.runningwater`
        // (`is_object == true` under `231telDa`), `231telD.Box12`, and `231telSB.Plane02new` all
        // classify into their exact live `TelosSurfaceRole`s with valid non-empty geometry!
        let mut found_creek = false;
        let mut found_shallow = false;
        let mut found_deep = false;
        for item in &scene.items {
            let role = classify_surface_item(&scene, item);
            if item.name.eq_ignore_ascii_case("runningwater") {
                assert_eq!(role, TelosSurfaceRole::InlandCreek);
                assert!(!item.geometry.indices.is_empty());
                found_creek = true;
            } else if item.name.eq_ignore_ascii_case("box12")
                && scene.instances[item.instance].placed.model.eq_ignore_ascii_case("231teld")
            {
                assert_eq!(role, TelosSurfaceRole::OceanShallowBay);
                found_shallow = true;
            } else if item.name.eq_ignore_ascii_case("plane02new") {
                assert_eq!(role, TelosSurfaceRole::OceanDeepOpen);
                found_deep = true;
            }
        }
        assert!(found_creek, "expected 231telD.runningwater in live 231tel scene");
        assert!(found_shallow, "expected 231telD.Box12 in live 231tel scene");
        assert!(found_deep, "expected 231telSB.Plane02new in live 231tel scene");
    }

    #[test]
    fn creek_cliff_caustic_gate_keeps_dry_backpack_boulders_dry_and_wets_submerged_riverbed() {
        fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
            let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        }
        let eval_creek_sub = |x: f32, y: f32, z: f32| -> (f32, f32) {
            let creek_water_z = (94.95 - (y - 115.0) * 0.019).clamp(93.52, 95.00);
            let in_creek_xy = smoothstep(376.0, 381.0, x)
                * (1.0 - smoothstep(401.0, 405.5, x))
                * smoothstep(112.0, 117.0, y)
                * (1.0 - smoothstep(186.5, 189.5, y));
            let creek_wet = in_creek_xy * (1.0 - smoothstep(creek_water_z - 0.04, creek_water_z + 0.18, z));
            let creek_sub = in_creek_xy * smoothstep(0.03, 0.22, creek_water_z - z);
            (creek_wet, creek_sub)
        };
        // Verify strictly horizontal river Z stays cleanly BELOW `Loft02` grassy canyon rims
        // (`95.38` at Y=115, `94.99` at Y=148, `94.26` at Y=175) while rooting `walkrock07` (`94.15` at Y=148):
        let wz_115 = (94.95_f32 - (115.0 - 115.0) * 0.019).clamp(93.52, 95.00);
        let wz_148 = (94.95_f32 - (148.0 - 115.0) * 0.019).clamp(93.52, 95.00);
        let wz_175 = (94.95_f32 - (175.0 - 115.0) * 0.019).clamp(93.52, 95.00);
        assert!(wz_115 < 95.38 - 0.35 && wz_148 > 94.15 + 0.10 && wz_148 < 94.99 - 0.50 && wz_175 < 94.26 - 0.40);
        // Dry boulders beside far-south backpacks (`milmidbkpk` at 383.16, 191.99 & `civilbagstrap` at 391.56, 191.54):
        let (wet_bkpk, sub_bkpk) = eval_creek_sub(383.2, 192.0, 94.6);
        assert_eq!(wet_bkpk, 0.0, "dry boulder by milmidbkpk must have zero creek wetness");
        assert_eq!(sub_bkpk, 0.0, "dry boulder by milmidbkpk must have zero blue shimmer caustics");
        // Dry upper rocky embankment rim at Y=175, Z=94.26 (water Z is 93.81):
        let (wet_rim, sub_rim) = eval_creek_sub(384.0, 175.0, 94.26);
        assert_eq!(wet_rim, 0.0, "upper grassy canyon rim must stay dry above flat waterline");
        assert_eq!(sub_rim, 0.0, "upper grassy canyon rim must have zero underwater caustics");
        // Submerged `Loft02` riverbed floor at Y=155, Z=92.0 (water Z is 94.19):
        let (wet_bed, sub_bed) = eval_creek_sub(392.0, 155.0, 92.0);
        assert!(wet_bed > 0.99 && sub_bed > 0.99, "submerged riverbed must be wet & caustic-lit");
    }
}
