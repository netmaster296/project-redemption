//! Integration tests for Telos fountain GPU liquid-physics shader (`redeemed_pbr.wgsl`)
//! and upgraded fountain `.glb` geometry (`pr_tel_marble_fountain.glb`, `pr_tel_fountain.glb`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use tsl_render::redeemed_glb::{GlbAlphaMode, GlbAsset};

fn find_fountain_glb(filename: &str) -> Option<PathBuf> {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let repo_root = manifest_dir.parent().and_then(Path::parent)?;
    let local = repo_root.join("pack").join("models").join(filename);
    if local.is_file() {
        return Some(local);
    }
    None
}

fn measure_glb_bounds(asset: &GlbAsset) -> ([f32; 3], [f32; 3]) {
    let mut bmin = [f32::INFINITY; 3];
    let mut bmax = [f32::NEG_INFINITY; 3];
    for prim in &asset.primitives {
        let m = asset.rest_world.get(prim.node_idx).copied().unwrap_or(glam::Mat4::IDENTITY);
        for &p in &prim.positions {
            let wp = m.transform_point3(p);
            assert!(wp.is_finite(), "non-finite vertex in {}", asset.name);
            bmin[0] = bmin[0].min(wp.x);
            bmin[1] = bmin[1].min(wp.y);
            bmin[2] = bmin[2].min(wp.z);
            bmax[0] = bmax[0].max(wp.x);
            bmax[1] = bmax[1].max(wp.y);
            bmax[2] = bmax[2].max(wp.z);
        }
        for &n in &prim.normals {
            assert!(n.is_finite(), "non-finite normal in {}", asset.name);
        }
        for &t in &prim.tangents {
            assert!(t.is_finite(), "non-finite tangent in {}", asset.name);
        }
        for &[u, v] in &prim.uvs {
            assert!(u.is_finite() && v.is_finite(), "non-finite UV in {}", asset.name);
        }
    }
    (bmin, bmax)
}

#[test]
fn fountain_water_shader_and_glb_pipelines_compile_cleanly() {
    let wgsl = include_str!("../src/redeemed_pbr.wgsl");
    assert!(wgsl.contains("eval_fountain_basin_wave"), "basin ripple physics helper missing");
    assert!(wgsl.contains("water_caustics_rgb"), "Voronoi caustics helper missing");
    assert!(wgsl.contains("water_radial_ripple"), "radial impact ripple helper missing");

    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
    // Strictly validate WGSL parsing, uniformity, and pipeline compilation under a Validation error scope
    // so any WGSL parse/validation issue fails loudly instead of silently triggering uncaptured_error!
    if let Ok(adapter) = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())) {
        if let Ok((device, _queue)) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())) {
            device.push_error_scope(wgpu::ErrorFilter::Validation);
            let _module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("redeemed_pbr_strict_check"),
                source: wgpu::ShaderSource::Wgsl(wgsl.into()),
            });
            let err = pollster::block_on(device.pop_error_scope());
            assert!(err.is_none(), "redeemed_pbr.wgsl failed strict wgpu validation: {err:?}");
        }
    }

    let Ok(mut gpu) = pollster::block_on(tsl_render::gpu::Gpu::new(&instance, None, 1)) else {
        return;
    };

    let mut overrides = HashMap::new();
    if let Some(p) = find_fountain_glb("pr_tel_marble_fountain.glb") {
        overrides.insert("plc_fntnmrbl".to_string(), p);
    }
    if let Some(p) = find_fountain_glb("pr_tel_fountain.glb") {
        overrides.insert("plc_fntnmetl".to_string(), p);
    }
    if !overrides.is_empty() {
        gpu.set_redeemed_models(&overrides);
        gpu.set_redeemed_models(&HashMap::new());
    }
}

#[test]
fn telos_fountain_glbs_match_vanilla_bounds_and_liquid_modes() {
    let specs: &[(&str, [f32; 3], [f32; 3], f32)] = &[
        // (filename, expected_min_lo, expected_max_hi, expected_layout)
        ("pr_tel_marble_fountain.glb", [-2.02, -1.04, -0.005], [2.02, 1.74, 1.35], 1.0),
        ("pr_tel_fountain.glb", [-0.98, -0.98, -0.005], [0.98, 0.98, 0.62], 2.0),
    ];

    for &(fname, min_lo, max_hi, expected_layout) in specs {
        let Some(path) = find_fountain_glb(fname) else {
            continue;
        };
        let asset = GlbAsset::load(&path).unwrap_or_else(|e| panic!("load {fname}: {e}"));
        assert!(asset.odyssey_z_up, "{fname} must set odyssey_z_up = true");

        let (bmin, bmax) = measure_glb_bounds(&asset);
        assert!(
            bmin[2].abs() <= 0.005,
            "{fname} must be grounded at Z=0.0, got min_z={}",
            bmin[2]
        );
        for axis in 0..3 {
            assert!(
                bmin[axis] >= min_lo[axis] && bmax[axis] <= max_hi[axis],
                "{fname} axis {axis} bounds [{:.3}, {:.3}] exceed vanilla envelope [{:.3}, {:.3}]",
                bmin[axis],
                bmax[axis],
                min_lo[axis],
                max_hi[axis]
            );
        }

        let mut has_basin = false;
        let mut has_jets = false;
        let mut has_splash = false;
        let mut has_submerged = false;

        for prim in &asset.primitives {
            let Some(m_idx) = prim.material_idx else { continue };
            let mat = &asset.materials[m_idx];
            let mode = mat.uv_scroll_pulse[2];
            if mode < -0.5 && mode > -1.5 {
                assert_eq!(mat.alpha_mode, GlbAlphaMode::Blend, "{fname} basin water must be BLEND");
                assert!(!mat.double_sided, "{fname} basin water must be single-sided so it draws before jets/splashes");
                if (mat.uv_scroll_pulse[0] - expected_layout).abs() < 0.1 {
                    has_basin = true;
                    assert!(
                        prim.indices.len() / 3 >= 600,
                        "{fname} main basin water needs high-density mesh for live vertex ripples, got {} tris",
                        prim.indices.len() / 3
                    );
                }
            } else if mode < -1.5 && mode > -2.5 {
                has_jets = true;
                assert_eq!(mat.alpha_mode, GlbAlphaMode::Blend, "{fname} jets must be BLEND");
                assert!(mat.double_sided, "{fname} jets must be double-sided");
            } else if mode < -2.5 && mode > -3.5 {
                has_splash = true;
                assert_eq!(mat.alpha_mode, GlbAlphaMode::Blend, "{fname} splash crowns must be BLEND");
                assert!(mat.double_sided, "{fname} splash crowns must be double-sided");
            } else if mode <= -3.5 {
                has_submerged = true;
                assert_eq!(mat.alpha_mode, GlbAlphaMode::Opaque, "{fname} submerged caustic stone must be OPAQUE");
            }
        }

        assert!(has_basin, "{fname} missing main basin water surface (mode -1, layout {expected_layout})");
        assert!(has_jets, "{fname} missing parabolic falling jets/cascades (mode -2)");
        assert!(has_splash, "{fname} missing ballistic splash crowns (mode -3)");
        assert!(has_submerged, "{fname} missing submerged wet stone/pebbles caustics (mode -4)");
    }
}
