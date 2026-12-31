//! GPU Directional Sunlight Shadow Map (`2048x2048` `Depth32Float`) and stabilized texel-snapped
//! orthographic light matrix (`compute_sun_view_proj`).

use glam::{Mat4, Vec3};

use crate::camera::Camera;
use crate::scene::Scene;

/// Shadow map resolution in texels (`2048x2048`).
pub const SHADOW_MAP_SIZE: u32 = 2048;
/// Depth texture format for Pass 0 directional sunlight shadow map.
pub const SHADOW_DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/// Computes a texel-snapped directional sunlight view-projection matrix centered on `focus`
/// with half-extent `half_extent` (metres) along `sun_dir` (unit vector pointing TOWARD the sun).
pub fn compute_sun_view_proj(focus: Vec3, sun_dir: Vec3, half_extent: f32) -> Mat4 {
    let dir = if sun_dir.length_squared() > 1e-6 {
        sun_dir.normalize()
    } else {
        Vec3::new(0.45, -0.35, 0.82).normalize()
    };
    let half = half_extent.clamp(10.0, 300.0);
    let up = if dir.z.abs() > 0.95 { Vec3::Y } else { Vec3::Z };
    let texel = (2.0 * half) / (SHADOW_MAP_SIZE as f32);

    // Build light-space rotation aligned with `dir`, snap `focus` in light XY to the shadow
    // texel grid so sub-texel camera/player motion never causes shadow-edge shimmering.
    // 240m light backoff + [1, 500] depth span keeps towering Korriban/Malachor/Nar Shaddaa
    // cliffs safely inside the orthographic frustum with <0.04mm Depth32Float precision.
    let base_view = Mat4::look_at_rh(dir * 240.0, Vec3::ZERO, up);
    let focus_ls = base_view.transform_point3(focus);
    let snapped_ls = Vec3::new(
        (focus_ls.x / texel).round() * texel,
        (focus_ls.y / texel).round() * texel,
        focus_ls.z,
    );
    let snapped_focus = base_view.inverse().transform_point3(snapped_ls);

    let view = Mat4::look_at_rh(snapped_focus + dir * 240.0, snapped_focus, up);
    let proj = Mat4::orthographic_rh(-half, half, -half, half, 1.0, 500.0);
    proj * view
}

/// Resolves the directional sun shadow focus point: the active player/focus Gob while playing,
/// else a forward look-ahead point in front of the free camera.
pub fn sun_focus_point(scene: &Scene, camera: &Camera, half_extent: f32) -> Vec3 {
    let half = half_extent.clamp(10.0, 300.0);
    scene
        .focus_point()
        .unwrap_or_else(|| camera.position + camera.forward() * (half * 0.45))
}

/// Computes the horizontal world-Z ceiling clip height for Pass 0 interior shadow maps.
/// Returns `0.0` when `clip_above <= 0.001` (outdoor planetary mode). In gameplay (`--play`),
/// anchors directly to the active focus Gob's foot elevation; in free camera (`--look`),
/// subtracts nominal eye height (`1.5m`) from camera Z so ceiling clipping remains deck-aligned.
pub fn interior_ceiling_clip_z(scene: &Scene, camera: &Camera, clip_above: f32) -> f32 {
    if clip_above <= 0.001 {
        return 0.0;
    }
    let base_z = scene
        .focus_point()
        .map(|p| p.z)
        .unwrap_or(camera.position.z - 1.5);
    base_z + clip_above
}

/// GPU resources and Pass 0 pipelines for the directional sunlight shadow map.
pub struct SunShadowGpu {
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    pub sampler: wgpu::Sampler,
    pub globals_layout: wgpu::BindGroupLayout,
    pub globals_group: wgpu::BindGroup,
    pub opaque_pipeline: wgpu::RenderPipeline,
    pub punch_pipeline: wgpu::RenderPipeline,
    /// Interior Pass 0 shadow pipelines (`cull_mode: Back` + horizontal `world_z` ceiling clip)
    /// so enclosed ships & stations cast crisp shadows without roof blackout.
    pub opaque_interior_pipeline: wgpu::RenderPipeline,
    pub punch_interior_pipeline: wgpu::RenderPipeline,
}

impl SunShadowGpu {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        device: &wgpu::Device,
        shader: &wgpu::ShaderModule,
        globals_buffer: &wgpu::Buffer,
        tex_sampler: &wgpu::Sampler,
        draw_layout: &wgpu::BindGroupLayout,
        material_layout: &wgpu::BindGroupLayout,
        vertex_layout: &wgpu::VertexBufferLayout<'_>,
        globals_size: u64,
    ) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sun_shadow_map"),
            size: wgpu::Extent3d {
                width: SHADOW_MAP_SIZE,
                height: SHADOW_MAP_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: SHADOW_DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("sun_shadow_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Nearest,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });

        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sun_shadow_globals"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: std::num::NonZeroU64::new(globals_size),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let globals_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sun_shadow_globals"),
            layout: &globals_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: globals_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(tex_sampler) },
            ],
        });

        let opaque_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sun_shadow_opaque"),
            bind_group_layouts: &[&globals_layout, draw_layout],
            push_constant_ranges: &[],
        });
        let punch_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sun_shadow_punch"),
            bind_group_layouts: &[&globals_layout, draw_layout, material_layout],
            push_constant_ranges: &[],
        });

        let depth_stencil = Some(wgpu::DepthStencilState {
            format: SHADOW_DEPTH_FORMAT,
            depth_write_enabled: true,
            depth_compare: wgpu::CompareFunction::LessEqual,
            stencil: Default::default(),
            bias: wgpu::DepthBiasState {
                constant: 1,
                slope_scale: 1.15,
                clamp: 0.0,
            },
        });

        // Outdoor pipelines use `cull_mode: None` so single-sided KOTOR II building roofs block
        // exterior sunlight indoors; interior pipelines use `cull_mode: Back` + horizontal world-Z
        // ceiling discard so ship/station ceilings never black out overhead fixture shadows.
        // Compile all 4 Pass 0 shadow pipelines in parallel.
        let (opaque_pipeline, punch_pipeline, opaque_interior_pipeline, punch_interior_pipeline) = std::thread::scope(|s| {
            let depth_opaque = depth_stencil.clone();
            let depth_punch = depth_stencil.clone();
            let depth_int_opaque = depth_stencil.clone();
            let depth_int_punch = depth_stencil;
            let h_opaque = s.spawn(|| {
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("sun_shadow_opaque"),
                    layout: Some(&opaque_layout),
                    vertex: wgpu::VertexState {
                        module: shader,
                        entry_point: Some("vs_sun_shadow"),
                        compilation_options: Default::default(),
                        buffers: std::slice::from_ref(vertex_layout),
                    },
                    fragment: None,
                    primitive: wgpu::PrimitiveState {
                        topology: wgpu::PrimitiveTopology::TriangleList,
                        front_face: wgpu::FrontFace::Ccw,
                        cull_mode: None,
                        ..Default::default()
                    },
                    depth_stencil: depth_opaque,
                    multisample: wgpu::MultisampleState::default(),
                    multiview: None,
                    cache: None,
                })
            });
            let h_punch = s.spawn(|| {
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("sun_shadow_punch"),
                    layout: Some(&punch_layout),
                    vertex: wgpu::VertexState {
                        module: shader,
                        entry_point: Some("vs_sun_shadow_punch"),
                        compilation_options: Default::default(),
                        buffers: std::slice::from_ref(vertex_layout),
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: shader,
                        entry_point: Some("fs_sun_shadow_punch"),
                        compilation_options: Default::default(),
                        targets: &[],
                    }),
                    primitive: wgpu::PrimitiveState {
                        topology: wgpu::PrimitiveTopology::TriangleList,
                        front_face: wgpu::FrontFace::Ccw,
                        cull_mode: None,
                        ..Default::default()
                    },
                    depth_stencil: depth_punch,
                    multisample: wgpu::MultisampleState::default(),
                    multiview: None,
                    cache: None,
                })
            });
            let h_int_opaque = s.spawn(|| {
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("sun_shadow_opaque_interior"),
                    layout: Some(&opaque_layout),
                    vertex: wgpu::VertexState {
                        module: shader,
                        entry_point: Some("vs_sun_shadow_interior"),
                        compilation_options: Default::default(),
                        buffers: std::slice::from_ref(vertex_layout),
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: shader,
                        entry_point: Some("fs_sun_shadow_interior"),
                        compilation_options: Default::default(),
                        targets: &[],
                    }),
                    primitive: wgpu::PrimitiveState {
                        topology: wgpu::PrimitiveTopology::TriangleList,
                        front_face: wgpu::FrontFace::Ccw,
                        cull_mode: Some(wgpu::Face::Back),
                        ..Default::default()
                    },
                    depth_stencil: depth_int_opaque,
                    multisample: wgpu::MultisampleState::default(),
                    multiview: None,
                    cache: None,
                })
            });
            let h_int_punch = s.spawn(|| {
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("sun_shadow_punch_interior"),
                    layout: Some(&punch_layout),
                    vertex: wgpu::VertexState {
                        module: shader,
                        entry_point: Some("vs_sun_shadow_punch_interior"),
                        compilation_options: Default::default(),
                        buffers: std::slice::from_ref(vertex_layout),
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: shader,
                        entry_point: Some("fs_sun_shadow_punch_interior"),
                        compilation_options: Default::default(),
                        targets: &[],
                    }),
                    primitive: wgpu::PrimitiveState {
                        topology: wgpu::PrimitiveTopology::TriangleList,
                        front_face: wgpu::FrontFace::Ccw,
                        cull_mode: Some(wgpu::Face::Back),
                        ..Default::default()
                    },
                    depth_stencil: depth_int_punch,
                    multisample: wgpu::MultisampleState::default(),
                    multiview: None,
                    cache: None,
                })
            });
            (
                h_opaque.join().expect("sun shadow opaque pipeline thread"),
                h_punch.join().expect("sun shadow punch pipeline thread"),
                h_int_opaque.join().expect("sun shadow interior opaque pipeline thread"),
                h_int_punch.join().expect("sun shadow interior punch pipeline thread"),
            )
        });

        Self {
            texture,
            view,
            sampler,
            globals_layout,
            globals_group,
            opaque_pipeline,
            punch_pipeline,
            opaque_interior_pipeline,
            punch_interior_pipeline,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compute_sun_view_proj_snaps_to_texel_grid_and_stays_finite() {
        let dir = Vec3::new(0.58, -0.42, 0.70).normalize();
        let half = 85.0;
        let texel = (2.0 * half) / (SHADOW_MAP_SIZE as f32);

        // Two focus points separated by a tiny sub-texel nudge along the light plane
        // should snap to the EXACT same texel-grid origin -> identical matrix!
        let f0 = Vec3::new(10.0, 20.0, 1.0);
        let right = dir.cross(Vec3::Z).normalize();
        let f_sub = f0 + right * (texel * 0.05);
        let m0 = compute_sun_view_proj(f0, dir, half);
        let m_sub = compute_sun_view_proj(f_sub, dir, half);
        for (a, b) in m0.to_cols_array().iter().zip(m_sub.to_cols_array().iter()) {
            assert!(a.is_finite());
            assert!((a - b).abs() < 1e-5, "sub-texel shift must snap to identical shadow matrix: {a} vs {b}");
        }

        // Near-vertical sun uses [0, 1, 0] fallback up vector cleanly without NaN.
        let m_zenith = compute_sun_view_proj(Vec3::ZERO, Vec3::new(0.0, 0.0, 1.0), 50.0);
        assert!(m_zenith.to_cols_array().iter().all(|v| v.is_finite()));
    }

    #[test]
    fn interior_ceiling_clip_z_tracks_focus_or_camera_deck() {
        let scene = Scene::blank();
        let cam = Camera::looking_at(Vec3::new(52.6, 72.0, 3.3), Vec3::new(52.6, 78.0, 2.5));
        assert_eq!(interior_ceiling_clip_z(&scene, &cam, 0.0), 0.0);
        let free_z = interior_ceiling_clip_z(&scene, &cam, 2.35);
        assert!((free_z - (3.3 - 1.5 + 2.35)).abs() < 1e-4, "expected deck-aligned clip z, got {free_z}");
    }

    #[test]
    fn globals_layout_matches_wgsl_256_bytes() {
        // 2 * mat4x4<f32> (128) + 8 * vec4<f32> (128) = 256 bytes, 16-byte aligned.
        assert_eq!(crate::gpu::GLOBALS_BYTE_SIZE, 256);
        assert_eq!(crate::gpu::DRAW_UNIFORM_BYTE_SIZE, 704);
        assert!(crate::gpu::DRAW_UNIFORM_BYTE_SIZE <= 768);
    }

    #[test]
    fn gpu_pass0_sun_shadow_renders_without_validation_errors() {
        use crate::area::{ObjectKind, Placed};
        use crate::camera::Camera;
        use crate::gpu::{FogMode, Gpu, Options};
        use crate::scene::{Blend, DrawItem, Geometry, Material};
        use std::rc::Rc;

        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let Ok(mut gpu) = pollster::block_on(Gpu::new(&instance, None, 1)) else {
            return;
        };
        let mut scene = Scene::blank();
        scene.lighting.sun_map_enabled = true;
        scene.lighting.sun_intensity = 1.1;
        scene.lighting.shadow_strength = 0.78;
        scene.lighting.diffuse = [0.95, 0.80, 0.55];
        scene.lighting.sun_direction = Vec3::new(0.58, -0.42, 0.70).normalize().to_array();
        scene.lighting.hemi_sky = [0.30, 0.36, 0.46];
        scene.lighting.hemi_ground = [0.22, 0.19, 0.14];
        scene.lighting.env_detail_strength = 0.28;

        let ascii = "newmodel test_room\nbeginmodelgeom test_room\nnode dummy test_room\nparent NULL\nendnode\nendmodelgeom test_room\ndonemodel test_room\n";
        let model = Rc::new(tsl_formats::mdl::Model::parse_ascii(ascii.as_bytes()).expect("mdl"));
        let placed = Placed {
            kind: ObjectKind::Room,
            object: None,
            model: "test_room".into(),
            position: [0.0; 3],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: "test_room".into(),
            weapons: Vec::new(),
            client: None,
        };
        let inst_idx = scene.add_instance_for_test(model, placed, None, false);
        // Add one opaque ground quad and one punch-through grate quad.
        scene.items.push(DrawItem {
            instance: inst_idx,
            node: 0,
            name: "ground".into(),
            geometry: Rc::new(Geometry {
                positions: vec![[-5.0, -5.0, 0.0], [5.0, -5.0, 0.0], [5.0, 5.0, 0.0], [-5.0, 5.0, 0.0]],
                normals: vec![[0.0, 0.0, 1.0]; 4],
                uv0: vec![[0.0, 0.0]; 4],
                uv1: vec![[0.0, 0.0]; 4],
                indices: vec![0, 1, 2, 0, 2, 3],
            }),
            skin: None,
            material: Material {
                blending: Blend::Opaque,
                background: true,
                ..Default::default()
            },
            is_object: false,
            tweak: None,
            affected_by_fog: true,
            grass: None,
            dangly: None,
            is_skybox_bg: false,
        });
        scene.items.push(DrawItem {
            instance: inst_idx,
            node: 0,
            name: "grate".into(),
            geometry: Rc::new(Geometry {
                positions: vec![[-1.0, -1.0, 2.0], [1.0, -1.0, 2.0], [1.0, 1.0, 2.0], [-1.0, 1.0, 2.0]],
                normals: vec![[0.0, 0.0, 1.0]; 4],
                uv0: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                uv1: vec![[0.0, 0.0]; 4],
                indices: vec![0, 1, 2, 0, 2, 3],
            }),
            skin: None,
            material: Material {
                blending: Blend::PunchThrough,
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
        let cam = Camera::looking_at(Vec3::new(0.0, -10.0, 5.0), Vec3::ZERO);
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
        let rgba = gpu.render_rgba(&scene, &cam, &opts, &mut |_, _, _, _| {}).expect("render_rgba");
        assert_eq!(rgba.len(), 64 * 64 * 4);
        assert!(!gpu.is_device_lost(), "Pass 0 sun shadow pass must succeed with zero wgpu validation errors");
        // Verify static opaque mesh (`gpu_item.vertices.is_empty()`) actually rendered pixels
        // distinct from the clear colour (`[25, 25, 38]`).
        let non_clear = rgba.chunks_exact(4).any(|px| px[0] > 40 || px[1] > 40 || px[2] > 50);
        assert!(non_clear, "static non-skinned meshes must render in main pass (regression check for gpu_item.vertices.is_empty())");

        // Also validate interior ceiling-clipped Pass 0 pipelines (`opaque_interior_pipeline` +
        // `punch_interior_pipeline`) + interior light-throw fragment branch run cleanly with zero
        // wgpu validation errors.
        scene.lighting.interior_ceiling_clip = 2.35;
        scene.lighting.interior_light_boost = 0.50;
        let rgba_int = gpu.render_rgba(&scene, &cam, &opts, &mut |_, _, _, _| {}).expect("interior render_rgba");
        assert_eq!(rgba_int.len(), 64 * 64 * 4);
        assert!(!gpu.is_device_lost(), "Pass 0 interior shadow pipelines must succeed cleanly");
    }

    #[test]
    fn sun_map_enabled_suppresses_gidy_sun_stencil_disc_but_keeps_local_lights() {
        use crate::area::{ObjectKind, Placed};
        use crate::scene::Light;
        use std::rc::Rc;

        let mut scene = Scene::blank();
        let ascii = "newmodel c_test\nclassification CHARACTER\nbeginmodelgeom c_test\nnode dummy c_test\nparent NULL\nendnode\nnode trimesh box\nparent c_test\nshadow 1\nverts 4\n0 0 0\n1 0 0\n0 1 0\n0 0 1\nfaces 1\n0 2 1 1 0 0 0 0\nendnode\nendmodelgeom c_test\ndonemodel c_test\n";
        let mut model = tsl_formats::mdl::Model::parse_ascii(ascii.as_bytes()).expect("mdl");
        if let tsl_formats::mdl::Part::Mesh(mesh) = &mut model.nodes[1].part {
            let s = 1.0 / 3f32.sqrt();
            mesh.vertices = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
            mesh.faces = vec![
                tsl_formats::mdl::Face { normal: [0.0, 0.0, -1.0], distance: 0.0, material: 0, adjacent: [1, 3, 2], vertices: [0, 2, 1] },
                tsl_formats::mdl::Face { normal: [-1.0, 0.0, 0.0], distance: 0.0, material: 0, adjacent: [2, 3, 0], vertices: [0, 3, 2] },
                tsl_formats::mdl::Face { normal: [0.0, -1.0, 0.0], distance: 0.0, material: 0, adjacent: [0, 3, 1], vertices: [0, 1, 3] },
                tsl_formats::mdl::Face { normal: [s, s, s], distance: -s, material: 0, adjacent: [0, 1, 2], vertices: [1, 2, 3] },
            ];
        }
        let model = Rc::new(model);
        let placed = Placed {
            kind: ObjectKind::Creature,
            object: None,
            model: "c_test".into(),
            position: [0.0; 3],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: "c_test".into(),
            weapons: Vec::new(),
            client: None,
        };
        let inst = scene.add_instance_for_test(model, placed, None, false);
        scene.light_rooms.rooms = vec![usize::MAX];
        scene.light_rooms.boxes = vec![crate::gob_lights::RoomBox { min: [-100.0, -100.0], max: [100.0, 100.0] }];
        scene.shadow_focus = Some(inst);
        scene.shadow_casters.push(crate::shadows::ShadowCaster::new(inst, 1, vec![], vec![], None));
        // gidy_sun_diff (owner == usize::MAX)
        scene.lights.push(Light {
            position: Vec3::new(0.0, 0.0, 10.0),
            colour: Vec3::ONE,
            plain: Vec3::ONE,
            radius: 10000.0,
            lights_objects: true,
            affect_dynamic: true,
            dynamic_type: true,
            dyn_type: 1,
            shadow: true,
            owner: usize::MAX,
            ..Default::default()
        });

        assert!(scene.shadow_light().is_some(), "shadow_light must be found");
        assert!(scene.shadow().is_some(), "vanilla mode keeps gidy_sun_diff stencil disc (volumes={:?})",
            {
                let l = scene.shadow_light().unwrap();
                let m = match &scene.instances[inst].model.nodes[1].part { tsl_formats::mdl::Part::Mesh(m) => m, _ => unreachable!() };
                crate::shadows::part_volume(m, glam::Mat4::IDENTITY, glam::Quat::IDENTITY, Vec3::ZERO, l.position, l.radius, [0.0, 0.0, -1.0, -0.1]).map(|v| v.len())
            }
        );
        scene.lighting.sun_map_enabled = true;
        assert!(scene.shadow().is_none(), "sun_map_enabled must suppress conflicting gidy_sun_diff stencil disc");

        // Local indoor point light (owner != usize::MAX) still casts stencil shadow when sun_map_enabled is false.
        scene.lighting.sun_map_enabled = false;
        scene.lights[0].owner = inst;
        scene.lights[0].radius = 12.0;
        assert!(scene.shadow().is_some());
    }
}
