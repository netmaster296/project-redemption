//! Dangly meshes as PartDanglyMesh::Animate moves them: each vertex with a
//! constraint c > 0 keeps its world position from frame to frame (carried into the part's new
//! frame), is pulled back toward its rest position by a spring of strength
//! `tightness × 0.5 × dt × c`, damped by `period × 1.5 × dt`, and may stray at most
//! `(1 − c / 255) × displacement` from rest on each axis; dt is clamped to 0.0125..0.035. A
//! part that jumped more than 5 since the last frame starts again at rest. While the stored
//! orientation's x, y and z are all 0 (an identity turn), the game takes the part's current
//! position and orientation as the last ones, so such a part doesn't feel being moved. The
//! wind (src/wind.rs, at the part, by dt, turned into the part's frame) pushes each free
//! vertex by `wind × 20 × (1 − c / 255) × displacement` before the clamp.

use glam::{Mat4, Quat, Vec3};

/// A dangly mesh's settings and rest pose, per vertex of its draw geometry.
#[derive(Clone, Debug)]
pub struct DanglyBinding {
    pub constraints: Vec<f32>,
    pub rest: Vec<Vec3>,
    pub displacement: f32,
    pub tightness: f32,
    pub period: f32,
}

/// A dangly mesh's moving state (PartDanglyMesh positions, the vertex primitive's
/// velocities, / the part's last position and orientation).
#[derive(Clone, Debug)]
pub struct DanglyState {
    pub item: usize,
    pub binding: std::rc::Rc<DanglyBinding>,
    pub positions: Vec<Vec3>,
    pub velocities: Vec<Vec3>,
    pub last: Option<(Vec3, Quat)>,
    /// Whether the last step moved a vertex.
    pub moved: bool,
    /// Counts the steps that moved a vertex (the draw buffer keeps the count it holds).
    pub version: u32,
}

impl DanglyState {
    pub fn new(item: usize, binding: std::rc::Rc<DanglyBinding>) -> DanglyState {
        let n = binding.rest.len();
        DanglyState { item, positions: binding.rest.clone(), velocities: vec![Vec3::ZERO; n], last: None, moved: false, version: 0, binding }
    }

    /// One step with the part now at `world` (node to world) after `dt` seconds, in `wind`.
    pub fn step(&mut self, world: Mat4, dt: f32, wind: Option<&crate::wind::Wind>) {
        let dt = dt.clamp(0.0125, 0.035);
        let (_, q, p) = world.to_scale_rotation_translation();
        let (p0, q0) = self.last.unwrap_or((p, q));
        let b = &*self.binding;
        self.moved = false;
        if (p - p0).length() > 5.0 {
            self.moved = self.positions != b.rest;
            self.positions.clone_from(&b.rest);
            self.velocities.iter_mut().for_each(|v| *v = Vec3::ZERO);
        } else {
            let (p0, q0) = if q0.x == 0.0 && q0.y == 0.0 && q0.z == 0.0 { (p, q) } else { (p0, q0) };
            // The old frame's vertices seen from the new one: Q⁻¹ (Q0 v + P0 − P).
            let turn = q.inverse() * q0;
            let shift = q0.inverse() * (p0 - p);
            let pull = b.tightness * 0.5 * dt;
            let damp = b.period * 1.5 * dt;
            // The wind at the part, by the frame time, in the part's frame, times 20.
            let blow = wind.map_or(Vec3::ZERO, |w| q.inverse() * w.at(p, dt) * 20.0);
            for i in 0..self.positions.len() {
                let c = b.constraints.get(i).copied().unwrap_or(0.0);
                if c == 0.0 {
                    continue;
                }
                let rest = b.rest[i];
                let carried = turn * (self.positions[i] + shift);
                let v = turn * self.velocities[i];
                let v = v + ((rest - carried) * (pull * c) - v * damp);
                self.velocities[i] = v;
                let limit = (1.0 - c / 255.0) * b.displacement;
                let moved = (v * dt + carried) + blow * limit;
                let d = moved - rest;
                let next = if d.abs().max_element() > 1e10 { rest } else { rest + d.clamp(Vec3::splat(-limit), Vec3::splat(limit)) };
                self.moved |= next != self.positions[i];
                self.positions[i] = next;
            }
        }
        self.last = Some((p, q));
        if self.moved {
            self.version = self.version.wrapping_add(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn binding() -> std::rc::Rc<DanglyBinding> {
        std::rc::Rc::new(DanglyBinding {
            constraints: vec![0.0, 100.0],
            rest: vec![Vec3::ZERO, Vec3::new(0.0, 0.0, -1.0)],
            displacement: 0.5,
            tightness: 10.0,
            period: 5.0,
        })
    }

    #[test]
    fn still_parts_stay_at_rest() {
        let mut s = DanglyState::new(0, binding());
        for _ in 0..20 {
            s.step(Mat4::IDENTITY, 0.03, None);
        }
        assert_eq!(s.positions[1], Vec3::new(0.0, 0.0, -1.0));
    }

    #[test]
    fn a_moving_part_trails_and_settles() {
        // A part turned a quarter about Z (local +X is world +Y).
        let turned = Mat4::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let mut s = DanglyState::new(0, binding());
        s.step(turned, 0.03, None);
        // The part moves 0.2 along world +Y: the free vertex lags behind (local -X).
        let moved = Mat4::from_translation(Vec3::new(0.0, 0.2, 0.0)) * turned;
        s.step(moved, 0.03, None);
        assert!(s.positions[1].x < -0.1, "{:?}", s.positions[1]);
        assert!(s.moved);
        // Never more than (1 - 100 / 255) * 0.5 from rest; the held vertex doesn't move.
        assert!((s.positions[1].x).abs() <= (1.0 - 100.0 / 255.0) * 0.5 + 1e-6);
        assert_eq!(s.positions[0], Vec3::ZERO);
        for _ in 0..400 {
            s.step(moved, 0.03, None);
        }
        assert!((s.positions[1] - Vec3::new(0.0, 0.0, -1.0)).length() < 1e-3, "{:?}", s.positions[1]);
    }

    #[test]
    fn an_unturned_part_does_not_feel_a_move() {
        // The stored orientation's x, y, z are 0: the game takes the current pose as the last.
        let mut s = DanglyState::new(0, binding());
        s.step(Mat4::IDENTITY, 0.03, None);
        s.step(Mat4::from_translation(Vec3::new(0.2, 0.0, 0.0)), 0.03, None);
        assert_eq!(s.positions[1], Vec3::new(0.0, 0.0, -1.0));
        assert!(!s.moved);
    }
}
