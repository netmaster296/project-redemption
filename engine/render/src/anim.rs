//! An animation's nodes name the model nodes they move; their position keys are offsets
//! from the node's rest position (scaled by the model's animation scale: a droid's root sits
//! at z 1.07 and its idle's keys hover around z -0.03) and their orientation keys replace
//! its rotation. Keys are interpolated linearly (slerp for rotations); Bezier keys of a float
//! or a vector (positions, scales, light and emitter keys) follow the readers' cubic
//! (src/material_anim.rs `bezier`), and Bezier orientations use their value column. Scale keys (controller
//! 36, the Part's ) replace the node's scale, which carries to its children: a
//! lightsaber's blade nodes rest at scale 0 and its "powered" animation sets them to 1.

use glam::{Mat4, Quat, Vec3};
use tsl_formats::mdl::{Animation, Controller, Model, Node};

/// The local transform of each model node.
#[derive(Clone, Debug)]
pub struct Pose {
    pub local: Vec<(Vec3, Quat)>,
    /// Each node's uniform scale (1 without a scale controller).
    pub scale: Vec<f32>,
}

/// (w, x, y, z) as stored in node headers.
pub fn header_quat(q: [f32; 4]) -> Quat {
    let q = Quat::from_xyzw(q[1], q[2], q[3], q[0]);
    if q.length_squared() > 0.0 { q.normalize() } else { Quat::IDENTITY }
}

/// A controller's value at `time`: key values interpolated, `width` of them.
pub fn sample(c: &Controller, time: f32, width: usize) -> Option<Vec<f32>> {
    // Bezier keys (column byte & 0xf0 == 0x10) of a float or a vector: the readers' cubic
    // (src/material_anim.rs `bezier`), whatever width the caller asked for.
    let columns = (c.columns & 0xf) as usize;
    if c.is_bezier() && !c.is_packed() && (columns == 1 || columns == 3) {
        return crate::material_anim::bezier(c, time, columns);
    }
    let keys = c.keys();
    if keys == 0 {
        return None;
    }
    let value = |i: usize| -> Vec<f32> { c.key(i).iter().take(width).copied().collect() };
    if keys == 1 || time <= c.times[0] {
        return Some(value(0));
    }
    let last = keys - 1;
    if time >= c.times[last] {
        return Some(value(last));
    }
    let i = c.times.partition_point(|&t| t <= time).saturating_sub(1).min(last - 1);
    let (t0, t1) = (c.times[i], c.times[i + 1]);
    let f = if t1 > t0 { (time - t0) / (t1 - t0) } else { 0.0 };
    let (a, b) = (value(i), value(i + 1));
    Some(a.iter().zip(&b).map(|(a, b)| a + (b - a) * f).collect())
}

/// An orientation controller at `time` (keys are x, y, z, w).
pub fn sample_orientation(c: &Controller, time: f32) -> Option<Quat> {
    let keys = c.keys();
    if keys == 0 {
        return None;
    }
    let q = |i: usize| -> Quat {
        let k = c.key(i);
        if k.len() < 4 {
            return Quat::IDENTITY;
        }
        let q = Quat::from_xyzw(k[0], k[1], k[2], k[3]);
        if q.length_squared() > 0.0 { q.normalize() } else { Quat::IDENTITY }
    };
    if keys == 1 || time <= c.times[0] {
        return Some(q(0));
    }
    let last = keys - 1;
    if time >= c.times[last] {
        return Some(q(last));
    }
    let i = c.times.partition_point(|&t| t <= time).saturating_sub(1).min(last - 1);
    let (t0, t1) = (c.times[i], c.times[i + 1]);
    let f = if t1 > t0 { (time - t0) / (t1 - t0) } else { 0.0 };
    Some(q(i).slerp(q(i + 1), f))
}

/// A single-valued controller of a node at its first key (model nodes carry one key).
pub fn static_value(node: &Node, kind: u32, width: usize) -> Option<Vec<f32>> {
    node.controller(kind).and_then(|c| sample(c, 0.0, width))
}

/// Whether the game's AnimateHierarchy gives node `index` its animation keys: it
/// starts a walk with the gate shut and opens it at the node the model header's points
/// at (`head_root`), and MdlNode::ControlDispatch runs only below that node, the node
/// itself included. A character body points at its root, so every node moves; a head model
/// points at neck_g, so its rootdummy, torso_g, torsoUpr_g and necklwr_g stay at rest and
/// the head follows the body's headhook (which already carries that motion) instead of
/// taking it a second time.
pub fn animated(model: &Model, index: usize) -> bool {
    let Some(gate) = model.head_root else { return true };
    let mut at = Some(index);
    let mut steps = 0;
    while let Some(i) = at {
        if i == gate {
            return true;
        }
        steps += 1;
        if steps > model.nodes.len() {
            break;
        }
        at = model.nodes.get(i).and_then(|n| n.parent);
    }
    false
}

impl Pose {
    /// The rest pose: node header positions and rotations, overridden by the node's own
    /// position and orientation controllers.
    pub fn rest(model: &Model) -> Pose {
        let local = model
            .nodes
            .iter()
            .map(|n| {
                let p = n
                    .controller(Controller::POSITION)
                    .and_then(|c| sample(c, 0.0, 3))
                    .map(|v| Vec3::new(v[0], v[1], v[2]))
                    .unwrap_or(Vec3::from(n.position));
                let q = n
                    .controller(Controller::ORIENTATION)
                    .and_then(|c| sample_orientation(c, 0.0))
                    .unwrap_or_else(|| header_quat(n.orientation));
                (p, q)
            })
            .collect();
        let scale = model.nodes.iter().map(|n| static_value(n, Controller::SCALE, 1).map_or(1.0, |v| v[0])).collect();
        Pose { local, scale }
    }

    /// Applies `animation` at `time` (seconds, wrapped to its length) to the model's nodes
    /// by name, on top of `rest`. `scale` is the animated model's animation scale.
    pub fn animate(&mut self, rest: &Pose, model: &Model, animation: &Animation, time: f32, scale: f32) {
        let t = if animation.length > 0.0 { time.rem_euclid(animation.length) } else { 0.0 };
        self.animate_at(rest, model, animation, t, scale);
    }

    /// The same at `t` as it is (a one-shot held at its end reads its last keys).
    pub fn animate_at(&mut self, rest: &Pose, model: &Model, animation: &Animation, t: f32, scale: f32) {
        for anim_node in &animation.nodes {
            let Some(index) = model.find(&anim_node.name) else { continue };
            if !animated(model, index) {
                continue;
            }
            if let Some(v) = anim_node.controller(Controller::POSITION).and_then(|c| sample(c, t, 3)) {
                self.local[index].0 = rest.local[index].0 + Vec3::new(v[0], v[1], v[2]) * scale;
            }
            if let Some(q) = anim_node.controller(Controller::ORIENTATION).and_then(|c| sample_orientation(c, t)) {
                self.local[index].1 = q;
            }
            if let Some(v) = anim_node.controller(Controller::SCALE).and_then(|c| sample(c, t, 1)) {
                self.scale[index] = v[0];
            }
        }
    }

    /// Moves this pose `w` (0..1) of the way to `to`: positions and scales linearly,
    /// rotations by slerp.
    pub fn blend_to(&mut self, to: &Pose, w: f32) {
        for (a, b) in self.local.iter_mut().zip(&to.local) {
            a.0 = a.0.lerp(b.0, w);
            a.1 = a.1.slerp(b.1, w);
        }
        for (a, b) in self.scale.iter_mut().zip(&to.scale) {
            *a += (b - *a) * w;
        }
    }

    /// Each node's transform into model space.
    pub fn world(&self, model: &Model) -> Vec<Mat4> {
        let mut out = vec![Mat4::IDENTITY; model.nodes.len()];
        for (index, _) in model.walk() {
            let (p, q) = self.local[index];
            let s = self.scale.get(index).copied().unwrap_or(1.0);
            let local = if s == 1.0 { Mat4::from_rotation_translation(q, p) } else { Mat4::from_scale_rotation_translation(Vec3::splat(s), q, p) };
            out[index] = match model.nodes[index].parent {
                Some(parent) => out[parent] * local,
                None => local,
            };
        }
        out
    }
}

/// The animation `name` on the model or the nearest supermodel that has it.
pub fn find_animation<'a>(chain: &'a [std::rc::Rc<Model>], name: &str) -> Option<&'a Animation> {
    chain.iter().find_map(|m| m.animations.iter().find(|a| a.name.eq_ignore_ascii_case(name)))
}

/// The animation `name` together with the index in `chain` of the model that owns it (for per-depth
/// cumulative `animation_scale`).
pub fn find_animation_indexed<'a>(chain: &'a [std::rc::Rc<Model>], name: &str) -> Option<(usize, &'a Animation)> {
    chain.iter().enumerate().find_map(|(k, m)| m.animations.iter().find(|a| a.name.eq_ignore_ascii_case(name)).map(|a| (k, a)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn controller(kind: u32, times: &[f32], values: &[f32], columns: u8) -> Controller {
        Controller { kind, target: 0x10, columns, times: times.to_vec(), values: values.to_vec(), packed_words: Vec::new() }
    }

    #[test]
    fn linear_keys() {
        let c = controller(Controller::POSITION, &[0.0, 1.0], &[0.0, 0.0, 0.0, 2.0, 4.0, 6.0], 3);
        assert_eq!(sample(&c, 0.5, 3).unwrap(), [1.0, 2.0, 3.0]);
        assert_eq!(sample(&c, 5.0, 3).unwrap(), [2.0, 4.0, 6.0]);
        assert_eq!(sample(&c, -1.0, 3).unwrap(), [0.0, 0.0, 0.0]);
        // Bezier keys: the value column first.
        let c = controller(Controller::POSITION, &[0.0], &[1.0, 2.0, 3.0, 9.0, 9.0, 9.0, 9.0, 9.0, 9.0], 0x13);
        assert_eq!(sample(&c, 0.0, 3).unwrap(), [1.0, 2.0, 3.0]);
        // Between two Bezier position keys cubic through P0, P0 + out(P0)
        // P1 + in(P1), P1: with zero tangents, smoothstep (0.5 at the middle, 0.15625 at a
        // quarter, not 0.25), and the caller's width (9 from Controller::width) doesn't matter.
        let c = controller(
            Controller::POSITION,
            &[0.0, 1.0],
            &[0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 4.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            0x13,
        );
        assert_eq!(sample(&c, 0.5, 3).unwrap(), [0.5, 1.0, 2.0]);
        assert_eq!(sample(&c, 0.25, 9).unwrap(), [0.15625, 0.3125, 0.625]);
    }

    #[test]
    fn orientation_keys() {
        let half = std::f32::consts::FRAC_1_SQRT_2;
        let c = controller(Controller::ORIENTATION, &[0.0, 2.0], &[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, half, half], 4);
        let q = sample_orientation(&c, 1.0).unwrap();
        let expected = Quat::from_rotation_z(std::f32::consts::FRAC_PI_4);
        assert!(q.angle_between(expected) < 1e-4);
        assert_eq!(header_quat([1.0, 0.0, 0.0, 0.0]), Quat::IDENTITY);
    }
}
