//! The material a static part (a room part with no Gob) is drawn with: `PartTriMesh::Mat`
//! and `StaticPartNeedsMat`, section 5.
use glam::Vec3;

use crate::scene::Material;

/// Whether `StaticPartNeedsMat` says the static part needs its own material: its
/// diffuse isn't white, its alpha isn't 1, or its self-illumination isn't black (a decal's is
/// white, scene.rs `material`), each compared exactly.
pub fn needs_mat(m: &Material) -> bool {
    m.diffuse != Vec3::ONE || m.alpha != 1.0 || m.self_illum != Vec3::ZERO
}

/// The material `PartTriMesh::Mat` draws a static part with: its own when it needs
/// one, else diffuse = ambient = (1, 1, 1) and self-illumination 0.
pub fn apply(m: &mut Material) {
    if !needs_mat(m) {
        m.diffuse = Vec3::ONE;
        m.ambient = Vec3::ONE;
        m.self_illum = Vec3::ZERO;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Blend;

    fn plain(ambient: Vec3) -> Material {
        Material {
            diffuse_texture: None,
            lightmap: None,
            envmap: None,
            blending: Blend::Normal,
            diffuse: Vec3::ONE,
            ambient,
            self_illum: Vec3::ZERO,
            alpha: 1.0,
            water_alpha: 1.0,
            transparency_hint: 0,
            background: false,
            uv_scroll: None,
            flipbook: None,
            two_sided: false,
            ..Default::default()
        }
    }

    #[test]
    fn a_plain_static_part_is_lit_with_white_ambient() {
        // 401DXN's DXN_EH1_a: diffuse 1, ambient 0, self-illumination 0, alpha 1. Mat loads
        // (1, 1, 1) into env[95], so the sun's ambient light reaches it.
        let mut m = plain(Vec3::ZERO);
        apply(&mut m);
        assert_eq!(m.ambient, Vec3::ONE);
        assert_eq!(m.diffuse, Vec3::ONE);
        assert_eq!(m.self_illum, Vec3::ZERO);
        // 601DAN's 101PER01_EH1 (ambient 0.98): the same.
        let mut m = plain(Vec3::splat(0.980392));
        apply(&mut m);
        assert_eq!(m.ambient, Vec3::ONE);
    }

    #[test]
    fn a_part_that_differs_keeps_its_own_material() {
        // Each of StaticPartNeedsMat's tests, exact: a diffuse a hair off white, an alpha a hair
        // under 1, any self-illumination (a decal's white included).
        for change in [
            |m: &mut Material| m.diffuse = Vec3::new(1.0, 1.0, 0.999_999),
            |m: &mut Material| m.alpha = 0.999_999,
            |m: &mut Material| m.self_illum = Vec3::new(0.0, 0.0, 1e-6),
            |m: &mut Material| m.self_illum = Vec3::ONE,
        ] {
            let mut m = plain(Vec3::new(0.2, 0.3, 0.4));
            change(&mut m);
            let before = (m.diffuse, m.ambient, m.self_illum);
            apply(&mut m);
            assert_eq!((m.diffuse, m.ambient, m.self_illum), before);
        }
    }
}
