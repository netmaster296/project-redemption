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

use glam::{Mat4, Vec3};
use tsl_formats::mdl::{MeshKind, Part};

use crate::area::ObjectKind;
use crate::scene::{Blend, Scene};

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

/// Double-sided Möller–Trumbore segment-vs-triangle hit test in local space.
/// Returns `(t, outward_unit_normal)` for the first intersection along `from + dir * t` with
/// `t in [0.0, 1.0]`, flipping the normal so it always faces back toward the incoming ray.
fn segment_triangle_hit(from: Vec3, dir: Vec3, v0: Vec3, v1: Vec3, v2: Vec3) -> Option<(f32, Vec3)> {
    const EPS: f32 = 1e-6;
    let e1 = v1 - v0;
    let e2 = v2 - v0;
    let pvec = dir.cross(e2);
    let det = e1.dot(pvec);
    if det.abs() < EPS {
        return None;
    }
    let inv_det = 1.0 / det;
    let tvec = from - v0;
    let u = tvec.dot(pvec) * inv_det;
    if !(-1e-4..=1.0001).contains(&u) {
        return None;
    }
    let qvec = tvec.cross(e1);
    let v = dir.dot(qvec) * inv_det;
    if v < -1e-4 || u + v > 1.0001 {
        return None;
    }
    let t = e2.dot(qvec) * inv_det;
    if !(0.0..=1.0).contains(&t) {
        return None;
    }
    let mut n = e1.cross(e2).normalize_or_zero();
    if n.length_squared() < 1e-6 {
        n = (-dir).normalize_or_zero();
    } else if n.dot(dir) > 0.0 {
        n = -n;
    }
    Some((t, n))
}

impl Scene {
    /// Raycasts a projectile segment `[from, to]` against all solid rendered level geometry:
    /// rooms (walls, floors, ceilings, pillars, consoles), live-posed doors (closed panels &
    /// solid doorframes; open doorways pass cleanly through), and solid placeables (crates,
    /// terminals, benches, barricades). Skips creatures, items, grass, skyboxes, additive light
    /// shafts, and low-alpha fog/FX cards.
    ///
    /// Returns `(hit_point, outward_world_normal)` for the closest intersection along `[from, to]`.
    pub fn projectile_ray(&self, from: Vec3, to: Vec3) -> Option<(Vec3, Vec3)> {
        let world_dir = to - from;
        if world_dir.length_squared() < 1e-10 {
            return None;
        }
        let mut best_t = f32::MAX;
        let mut best_hit: Option<(Vec3, Vec3)> = None;

        for item in &self.items {
            if item.grass.is_some()
                || item.material.background
                || item.material.blending == Blend::Additive
                || item.material.alpha < 0.35
            {
                continue;
            }
            let Some(inst) = self.instances.get(item.instance) else {
                continue;
            };
            if inst.hidden
                || inst.unrendered
                || inst.attach.is_some()
                || inst.chunk_of.is_some()
                || !matches!(
                    inst.placed.kind,
                    ObjectKind::Room | ObjectKind::Door | ObjectKind::Placeable
                )
            {
                continue;
            }
            if inst.gob.material.alpha <= 0.25 || inst.gob.material.fade <= 0.25 {
                continue;
            }
            let class = class_word(&inst.model);
            // Skip effects (0x01), lightsabers (0x10), non-colliding FX (0x80), and disabled gobs (0x100).
            if class & 0x191 != 0 {
                continue;
            }
            let mesh_info = inst.model.nodes.get(item.node).and_then(|n| match &n.part {
                Part::Mesh(m) => Some(m),
                _ => None,
            });
            if let Some(m) = mesh_info
                && (!m.render
                    || m.beaming
                    || m.background_geometry
                    || matches!(m.kind, MeshKind::Aabb(_) | MeshKind::Lightsaber(_)))
            {
                continue;
            }
            let world_m = inst
                .world
                .get(item.node)
                .copied()
                .or_else(|| inst.rest_model.get(item.node).map(|rm| inst.base * *rm))
                .unwrap_or(inst.base);
            if world_m.determinant().abs() < 1e-10 {
                continue;
            }
            let inv_world = world_m.inverse();
            let local_from = inv_world.transform_point3(from);
            let local_to = inv_world.transform_point3(to);

            if let Some(m) = mesh_info {
                let lo = Vec3::from(m.bounding_box[0]);
                let hi = Vec3::from(m.bounding_box[1]);
                if lo.x <= hi.x
                    && lo.y <= hi.y
                    && lo.z <= hi.z
                    && (hi - lo).length_squared() > 1e-6
                {
                    let pad = Vec3::splat(0.02);
                    if !crate::aur_math::box_intersect(
                        local_from.to_array(),
                        local_to.to_array(),
                        (lo - pad).to_array(),
                        (hi + pad).to_array(),
                    ) {
                        continue;
                    }
                }
            }

            let local_dir = local_to - local_from;
            let positions = &item.geometry.positions;
            let indices = &item.geometry.indices;
            for tri in indices.chunks_exact(3) {
                let (Some(&p0), Some(&p1), Some(&p2)) = (
                    positions.get(tri[0] as usize),
                    positions.get(tri[1] as usize),
                    positions.get(tri[2] as usize),
                ) else {
                    continue;
                };
                if let Some((t, local_n)) = segment_triangle_hit(
                    local_from,
                    local_dir,
                    Vec3::from(p0),
                    Vec3::from(p1),
                    Vec3::from(p2),
                ) && t < best_t
                {
                    best_t = t;
                    let hit_pos = from + world_dir * t;
                    let normal_m = Mat4::from_mat3(glam::Mat3::from_mat4(inv_world).transpose());
                    let mut world_n = normal_m.transform_vector3(local_n).normalize_or_zero();
                    if world_n.length_squared() < 1e-6 {
                        world_n = (-world_dir).normalize_or_zero();
                    } else if world_n.dot(world_dir) > 0.0 {
                        world_n = -world_n;
                    }
                    best_hit = Some((hit_pos, world_n));
                }
            }
        }
        best_hit
    }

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

    #[test]
    fn projectile_ray_stops_at_solid_room_wall_with_outward_normal() {
        use std::rc::Rc;
        use crate::area::Placed;
        use crate::scene::{DrawItem, Geometry, Material};

        let mut scene = Scene::blank();
        let model = tsl_formats::mdl::Model::parse_ascii(
            b"newmodel 001eboa\nbeginmodelgeom 001eboa\nnode dummy 001eboa\nparent NULL\nendnode\nendmodelgeom 001eboa\ndonemodel 001eboa\n",
        )
        .expect("room model");
        let placed = Placed {
            kind: ObjectKind::Room,
            object: None,
            model: "001eboa".into(),
            position: [0.0; 3],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: String::new(),
            weapons: Vec::new(),
            client: None,
        };
        let inst_idx = scene.add_instance_for_test(model.into(), placed, None, false);
        // Solid vertical wall quad at x = 3.0 spanning y in [-2, 2], z in [0, 3].
        scene.items.push(DrawItem {
            instance: inst_idx,
            node: 0,
            name: "wall_quad".into(),
            geometry: Rc::new(Geometry {
                positions: vec![
                    [3.0, -2.0, 0.0],
                    [3.0, 2.0, 0.0],
                    [3.0, 2.0, 3.0],
                    [3.0, -2.0, 3.0],
                ],
                normals: vec![[-1.0, 0.0, 0.0]; 4],
                uv0: vec![[0.0, 0.0]; 4],
                uv1: vec![[0.0, 0.0]; 4],
                indices: vec![0, 1, 2, 0, 2, 3],
            }),
            skin: None,
            material: Material {
                diffuse: Vec3::ONE,
                ambient: Vec3::ONE,
                self_illum: Vec3::ZERO,
                alpha: 1.0,
                diffuse_texture: None,
                lightmap: None,
                envmap: None,
                blending: Blend::Opaque,
                water_alpha: 1.0,
                transparency_hint: 0,
                background: false,
                uv_scroll: None,
                flipbook: None,
                two_sided: false,
                ..Default::default()
            },
            is_object: false,
            affected_by_fog: true,
            dangly: None,
            grass: None,
            tweak: None,
            is_skybox_bg: false,
        });

        let (hit, normal) = scene
            .projectile_ray(Vec3::new(0.0, 0.0, 1.0), Vec3::new(6.0, 0.0, 1.0))
            .expect("T3 blaster bolt must stop on solid room wall");
        assert!((hit.x - 3.0).abs() < 1e-4, "expected hit at x=3.0, got {hit:?}");
        assert!((normal.x + 1.0).abs() < 1e-4, "outward normal must face back toward shooter (-X), got {normal:?}");

        // Shots parallel to or stopping before the wall pass freely.
        assert!(scene.projectile_ray(Vec3::new(0.0, 0.0, 1.0), Vec3::new(2.5, 0.0, 1.0)).is_none());

        // Solid hangar deck floor at z = 0.0 occludes particles/embers beneath the floor from camera above.
        scene.items.push(DrawItem {
            instance: inst_idx,
            node: 0,
            name: "hangar_floor".into(),
            geometry: Rc::new(Geometry {
                positions: vec![
                    [-5.0, -5.0, 0.0],
                    [5.0, -5.0, 0.0],
                    [5.0, 5.0, 0.0],
                    [-5.0, 5.0, 0.0],
                ],
                normals: vec![[0.0, 0.0, 1.0]; 4],
                uv0: vec![[0.0, 0.0]; 4],
                uv1: vec![[0.0, 0.0]; 4],
                indices: vec![0, 1, 2, 0, 2, 3],
            }),
            skin: None,
            material: Material {
                diffuse: Vec3::ONE,
                ambient: Vec3::ONE,
                self_illum: Vec3::ZERO,
                alpha: 1.0,
                diffuse_texture: None,
                lightmap: None,
                envmap: None,
                blending: Blend::Opaque,
                water_alpha: 1.0,
                transparency_hint: 0,
                background: false,
                uv_scroll: None,
                flipbook: None,
                two_sided: false,
                ..Default::default()
            },
            is_object: false,
            affected_by_fog: true,
            dangly: None,
            grass: None,
            tweak: None,
            is_skybox_bg: false,
        });
        let cam_above = Vec3::new(0.0, 0.0, 2.5);
        assert!(
            scene.projectile_ray(cam_above, Vec3::new(0.0, 0.0, -1.5)).is_some(),
            "Solid hangar floor must block LOS to embers below the floor!"
        );
        assert!(
            scene.projectile_ray(cam_above, Vec3::new(0.0, 0.0, 0.8)).is_none(),
            "Visible embers above floor in direct camera LOS must remain unoccluded!"
        );
    }
}
