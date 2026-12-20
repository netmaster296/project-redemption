use std::rc::Rc;

use glam::{Quat, Vec3};

use crate::particles::ParticleVertex;
use crate::resources::LoadedTexture;
use crate::scene::{Light, Scene};

/// : the flare size scale.
pub const SIZE_SCALE: f32 = 0.1;
/// The flares' plane in front of the camera (glTranslatef(0, 0, -2)).
pub const PLANE: f32 = 2.0;

/// One flare element of a light (the node's flare texture, size, position and colour shift).
#[derive(Clone, Debug, Default)]
pub struct Flare {
    pub texture: Option<Rc<LoadedTexture>>,
    pub size: f32,
    pub position: f32,
    pub shift: Vec3,
}

/// A room's walkmesh triangles in world space with their bounds, for the flares' view test.
#[derive(Clone, Debug, Default)]
pub struct Occluder {
    pub min: Vec3,
    pub max: Vec3,
    pub triangles: Vec<[Vec3; 3]>,
}

/// One flare quad to draw: its texture and its four vertices.
pub struct FlareQuad {
    pub texture: Option<Rc<LoadedTexture>>,
    pub vertices: [ParticleVertex; 4],
}

impl Occluder {
    /// Whether the segment from `a` to `b` passes through a triangle (strictly between).
    fn blocks(&self, a: Vec3, b: Vec3) -> bool {
        let (lo, hi) = (a.min(b), a.max(b));
        if hi.cmplt(self.min).any() || lo.cmpgt(self.max).any() {
            return false;
        }
        let d = b - a;
        self.triangles.iter().any(|t| segment_hits(a, d, t))
    }
}

/// Möller–Trumbore, for t strictly inside (0, 1).
fn segment_hits(origin: Vec3, d: Vec3, [v0, v1, v2]: &[Vec3; 3]) -> bool {
    let (e1, e2) = (*v1 - *v0, *v2 - *v0);
    let p = d.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-12 {
        return false;
    }
    let inv = 1.0 / det;
    let s = origin - *v0;
    let u = s.dot(p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return false;
    }
    let q = s.cross(e1);
    let v = d.dot(q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return false;
    }
    let t = e2.dot(q) * inv;
    t > 1e-4 && t < 1.0 - 1e-4
}

impl Scene {
    /// Whether the walkmesh hides `to` from `from`.
    pub fn blocked(&self, from: Vec3, to: Vec3) -> bool {
        self.occluders.iter().any(|o| o.blocks(from, to))
    }

    /// The frame's flare quads, in the lights' order, for a camera at `position` turned by
    /// `orientation` (its Gob quaternion: local -Z forward, +Y up).
    pub fn flares(&self, position: Vec3, orientation: Quat) -> Vec<FlareQuad> {
        let mut out = Vec::new();
        let inverse = orientation.inverse();
        for light in self.lights.iter().filter(|l| !l.flares.is_empty()) {
            let owner = &self.instances[light.owner];
            if owner.hidden || self.node_culled(light.owner, light.node) {
                continue;
            }
            let distance = (light.position - position).length();
            if distance > light.flare_radius || light.flare_radius <= 0.0 {
                continue;
            }
            if self.blocked(position, light.position) {
                continue;
            }
            quads(light, distance, inverse * (light.position - position), position, orientation, &mut out);
        }
        out
    }
}

/// The quads of one light whose camera-space offset is `local`.
fn quads(light: &Light, distance: f32, local: Vec3, position: Vec3, orientation: Quat, out: &mut Vec<FlareQuad>) {
    let length = local.length();
    let dir = if length == 0.0 { local } else { local / length };
    let cos = (-dir.z).max(0.0);
    if cos <= 0.0 {
        return;
    }
    // The light's image on the plane z = -2.
    let image = dir * (PLANE / -dir.z);
    let near = (light.flare_radius - distance) / light.flare_radius;
    let fade = 1.0;
    let (right, up, forward) = (orientation * Vec3::X, orientation * Vec3::Y, orientation * Vec3::NEG_Z);
    for flare in &light.flares {
        let centre = image.truncate() * flare.position;
        let colour = ((flare.shift + light.plain) * fade * (cos * cos) * (light.flare_radius - distance) / light.flare_radius)
            .clamp(Vec3::ZERO, Vec3::ONE);
        let byte = |v: f32| (v as f64 * 255.0).round_ties_even() as u8;
        let colour = [byte(colour.x), byte(colour.y), byte(colour.z), 255];
        let half = near * flare.size * SIZE_SCALE;
        let corner = |sx: f32, sy: f32, u: f32, v: f32| {
            let p = position + forward * PLANE + right * (centre.x + sx * half) + up * (centre.y + sy * half);
            ParticleVertex { position: p.to_array(), colour, uv: [u, v] }
        };
        out.push(FlareQuad {
            texture: flare.texture.clone(),
            vertices: [corner(-1.0, -1.0, 0.0, 0.0), corner(1.0, -1.0, 1.0, 0.0), corner(1.0, 1.0, 1.0, 1.0), corner(-1.0, 1.0, 0.0, 1.0)],
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_and_triangles() {
        let o = Occluder {
            min: Vec3::new(-1.0, -1.0, 0.0),
            max: Vec3::new(1.0, 1.0, 0.0),
            triangles: vec![[Vec3::new(-1.0, -1.0, 0.0), Vec3::new(1.0, -1.0, 0.0), Vec3::new(0.0, 1.0, 0.0)]],
        };
        assert!(o.blocks(Vec3::new(0.0, 0.0, 1.0), Vec3::new(0.0, 0.0, -1.0)));
        assert!(!o.blocks(Vec3::new(0.0, 0.0, 1.0), Vec3::new(0.0, 0.0, 0.5)));
        assert!(!o.blocks(Vec3::new(5.0, 0.0, 1.0), Vec3::new(5.0, 0.0, -1.0)));
    }

    #[test]
    fn a_flare_in_the_middle_of_the_view() {
        let light = Light {
            position: Vec3::new(0.0, 10.0, 0.0),
            plain: Vec3::new(0.5, 0.5, 0.5),
            flare_radius: 20.0,
            flares: vec![Flare { texture: None, size: 4.0, position: 1.0, shift: Vec3::ZERO }],
            ..Default::default()
        };
        // A camera at the origin looking along +Y (its -Z): forward is -Z turned onto +Y.
        let orientation = Quat::from_rotation_arc(Vec3::NEG_Z, Vec3::Y);
        let mut out = Vec::new();
        quads(&light, 10.0, orientation.inverse() * light.position, Vec3::ZERO, orientation, &mut out);
        assert_eq!(out.len(), 1);
        let v = &out[0].vertices;
        // Centred on the view axis 2 in front, half size (20 - 10) / 20 * 4 * 0.1 = 0.2.
        let centre = (Vec3::from(v[0].position) + Vec3::from(v[2].position)) * 0.5;
        assert!((centre - Vec3::new(0.0, 2.0, 0.0)).length() < 1e-5, "{centre}");
        assert!(((Vec3::from(v[1].position) - Vec3::from(v[0].position)).length() - 0.4).abs() < 1e-5);
        // Colour 0.5 * cos² 1 * 0.5.
        assert_eq!(v[0].colour, [64, 64, 64, 255]);
    }
}
