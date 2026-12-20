//! Which objects: a Gob is passed over when its model is an effect (classification bit 1, the
//! hit record's being clear) or carries 0x80, and, with set, when it is a character
//! (4) or a lightsaber (0x10), or a placeable (0x20) without the 0x400 bit (the high byte is
//! the model's subclassification: 343 of the install's 558 placeable models set it, the rest
//! e.g. 421dxn_h2 and the robes, don't). Doors and the other models are tested. Rooms are the
//! walkmesh's (follow.rs).
//!
//! How: Part::HitCheck down the Gob's part tree as posed (hit_check.rs, standalone, through
//! scene_hits.rs): each trimesh with vertices (HitCheckGeom's, the vertex count: an undrawn
//! mesh is hit too; not a lightsaber blade) in its part's
//! frame: a face is crossed when the segment's start is on its front (`n·a + d ≥ 0`), its end
//! behind (`n·b + d ≤ 0`), and the crossing lies within every edge
//! each crossing becomes the segment's new end, so the answer is the crossing nearest the start.

use glam::Vec3;

use crate::area::ObjectKind;
use crate::scene::Scene;

/// The model's class word: classification, subclassification above it.
pub fn class_word(model: &tsl_formats::mdl::Model) -> u16 {
    model.classification as u16 | (model.subclassification as u16) << 8
}

pub fn camera_tests(class: u16) -> bool {
    let mut info = crate::hit_check::HitInfo::new(0, crate::scene_hits::MATERIALS, 0);
    info.camera = 1;
    crate::hit_check::gob_tested(Some(class), false, &info)
}

/// on one triangle in its own space: where the segment `a`–`b` crosses it from its
/// front, if it does.
pub fn cross_face(corners: [Vec3; 3], normal: Vec3, distance: f32, a: Vec3, b: Vec3) -> Option<Vec3> {
    crate::aur_math::segment_polygon(&corners.map(|c| c.to_array()), normal.to_array(), distance, a.to_array(), b.to_array()).map(Vec3::from)
}

impl Scene {
    /// The first point of the segment `from`–`to` on a Gob the camera's rays meet, and what it
    /// is (for TSL_CAMERA_DEBUG).
    pub fn camera_ray(&self, from: Vec3, to: Vec3) -> Option<(Vec3, String)> {
        let mut best: Option<(f32, Vec3, String)> = None;
        for (i, inst) in self.instances.iter().enumerate() {
            if inst.attach.is_some() || inst.chunk_of.is_some() || inst.placed.kind == ObjectKind::Room {
                continue;
            }
            if !camera_tests(class_word(&inst.model)) {
                continue;
            }
            if let Some((p, node)) = self.instance_hit(i, from, to) {
                let d = p.distance_squared(from);
                if best.as_ref().is_none_or(|(bd, _, _)| d < *bd) {
                    best = Some((d, p, format!("{:?} {} ({i}) node {}", inst.placed.kind, inst.placed.model, node)));
                }
            }
        }
        best.map(|(_, p, what)| (p, what))
    }

    /// Gob virtual method (Part::HitCheck down the hierarchy) on one instance: the first point
    /// of the segment `from`–`to` on its drawn triangles as posed, if it meets them (the mouse's
    /// pick, pick.rs, uses it with its own filter).
    pub fn instance_ray(&self, i: usize, from: Vec3, to: Vec3) -> Option<Vec3> {
        self.instance_hit(i, from, to).map(|(p, _)| p)
    }

    fn instance_hit(&self, i: usize, from: Vec3, to: Vec3) -> Option<(Vec3, String)> {
        let inst = self.instances.get(i)?;
        let base = crate::scene_hits::gob_base(self, i)?;
        let (p, node) = crate::scene_hits::instance_hit(inst, base, from, to)?;
        Some((p, inst.model.nodes.get(node).map_or_else(String::new, |n| n.name.clone())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_class_filter() {
        assert!(camera_tests(0x8)); // a door
        assert!(camera_tests(0x208)); // a door with subclassification 2
        assert!(camera_tests(0x420)); // most placeables
        assert!(!camera_tests(0x20)); // a placeable without the bit
        assert!(!camera_tests(0x4)); // a character
        assert!(!camera_tests(0x204)); // the module cameras
        assert!(!camera_tests(0x10)); // a lightsaber
        assert!(!camera_tests(0x1)); // an effect
        assert!(camera_tests(0x0));
        // A tile.
        assert!(!camera_tests(0x2));
    }

    #[test]
    fn a_face_is_crossed_from_its_front_only() {
        // The unit triangle in z = 0 facing +Z: n·p + 0.
        let tri = [Vec3::ZERO, Vec3::X, Vec3::Y];
        let hit = cross_face(tri, Vec3::Z, 0.0, Vec3::new(0.2, 0.2, 1.0), Vec3::new(0.2, 0.2, -1.0));
        assert_eq!(hit, Some(Vec3::new(0.2, 0.2, 0.0)));
        // From behind: no.
        assert_eq!(cross_face(tri, Vec3::Z, 0.0, Vec3::new(0.2, 0.2, -1.0), Vec3::new(0.2, 0.2, 1.0)), None);
        // Outside an edge: no.
        assert_eq!(cross_face(tri, Vec3::Z, 0.0, Vec3::new(0.8, 0.8, 1.0), Vec3::new(0.8, 0.8, -1.0)), None);
        // Not reaching the plane: no.
        assert_eq!(cross_face(tri, Vec3::Z, 0.0, Vec3::new(0.2, 0.2, 1.0), Vec3::new(0.2, 0.2, 0.5)), None);
    }
}
