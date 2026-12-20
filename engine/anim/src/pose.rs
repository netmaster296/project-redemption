//! Renderer-agnostic skeleton poses ([`AnimPose`]), controller samplers, and precompiled
//! [`ClipBinding`] bone-index maps.
//!
//! [`ClipBinding`] resolves `(anim_node_idx -> skel_node_idx)` once per `(skeleton, clip)`
//! pair in `O(N)` and evaluates frames in `O(keyed_nodes)` with zero per-frame string scans
//! (eliminating gap **B13** while respecting `model.head_root` gating and cumulative
//! `animation_scale`).

use std::collections::HashMap;

use glam::{Mat4, Quat, Vec3};
use tsl_formats::mdl::{Animation, Controller, Model};

use crate::mask::BoneMask;

/// Local TRS pose of every node in a skeleton [`Model`].
/// Layout mirrors `tsl_render::anim::Pose` so converting between the two is a direct move.
#[derive(Clone, Debug, PartialEq)]
pub struct AnimPose {
    pub local: Vec<(Vec3, Quat)>,
    pub scale: Vec<f32>,
}

/// Converts a node-header quaternion stored as `[w, x, y, z]` into a normalized `glam::Quat`.
#[inline]
pub fn header_quat(q: [f32; 4]) -> Quat {
    let q = Quat::from_xyzw(q[1], q[2], q[3], q[0]);
    if q.length_squared() > 0.0 { q.normalize() } else { Quat::IDENTITY }
}

/// Whether `model.head_root` allows animation keys on node `index` (mirrors `AnimateHierarchy`).
pub fn is_node_animated(model: &Model, index: usize) -> bool {
    let Some(gate) = model.head_root else { return true };
    let mut at = Some(index);
    let mut steps = 0usize;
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

/// Evaluates a 1-float linear or cubic Bezier controller at `time`.
pub fn sample_scalar(c: &Controller, time: f32) -> Option<f32> {
    let keys = c.keys();
    if keys == 0 {
        return None;
    }
    let val = |i: usize| c.key(i).first().copied().unwrap_or(0.0);
    if keys == 1 || time <= c.times[0] {
        return Some(val(0));
    }
    let last = keys - 1;
    if time >= c.times[last] {
        return Some(val(last));
    }
    let i = c.times.partition_point(|&t| t <= time).saturating_sub(1).min(last - 1);
    let (t0, t1) = (c.times[i], c.times[i + 1]);
    let f = if t1 > t0 { (time - t0) / (t1 - t0) } else { 0.0 };
    if c.is_bezier() && !c.is_packed() && (c.columns & 0xf) == 1 {
        let (k0, k1) = (c.key(i), c.key(i + 1));
        if k0.len() >= 3 && k1.len() >= 2 {
            let p0 = k0[0];
            let p1 = k1[0];
            let c0 = p0 + k0[2];
            let c1 = p1 + k1[1];
            return Some(cubic_bezier_1d(p0, p1, c0, c1, f));
        }
    }
    let (a, b) = (val(i), val(i + 1));
    Some(a + (b - a) * f)
}

/// Evaluates a 3-float linear or cubic Bezier controller at `time`.
pub fn sample_vec3(c: &Controller, time: f32) -> Option<Vec3> {
    let keys = c.keys();
    if keys == 0 {
        return None;
    }
    let val = |i: usize| -> Vec3 {
        let k = c.key(i);
        if k.len() >= 3 { Vec3::new(k[0], k[1], k[2]) } else { Vec3::ZERO }
    };
    if keys == 1 || time <= c.times[0] {
        return Some(val(0));
    }
    let last = keys - 1;
    if time >= c.times[last] {
        return Some(val(last));
    }
    let i = c.times.partition_point(|&t| t <= time).saturating_sub(1).min(last - 1);
    let (t0, t1) = (c.times[i], c.times[i + 1]);
    let f = if t1 > t0 { (time - t0) / (t1 - t0) } else { 0.0 };
    if c.is_bezier() && !c.is_packed() && (c.columns & 0xf) == 3 {
        let (k0, k1) = (c.key(i), c.key(i + 1));
        if k0.len() >= 9 && k1.len() >= 6 {
            let p0 = Vec3::new(k0[0], k0[1], k0[2]);
            let p1 = Vec3::new(k1[0], k1[1], k1[2]);
            let c0 = p0 + Vec3::new(k0[6], k0[7], k0[8]);
            let c1 = p1 + Vec3::new(k1[3], k1[4], k1[5]);
            return Some(Vec3::new(
                cubic_bezier_1d(p0.x, p1.x, c0.x, c1.x, f),
                cubic_bezier_1d(p0.y, p1.y, c0.y, c1.y, f),
                cubic_bezier_1d(p0.z, p1.z, c0.z, c1.z, f),
            ));
        }
    }
    Some(val(i).lerp(val(i + 1), f))
}

/// Evaluates an orientation controller at `time` via shortest-arc spherical linear interpolation.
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

#[inline]
fn cubic_bezier_1d(p0: f32, p1: f32, c0: f32, c1: f32, t: f32) -> f32 {
    let u = 1.0 - t;
    let uu = u * u;
    let tt = t * t;
    uu * u * p0 + 3.0 * uu * t * c0 + 3.0 * u * tt * c1 + tt * t * p1
}

impl AnimPose {
    /// Builds the rest pose from node headers overridden by static node controllers.
    pub fn rest(model: &Model) -> Self {
        let local = model
            .nodes
            .iter()
            .map(|n| {
                let p = n
                    .controller(Controller::POSITION)
                    .and_then(|c| sample_vec3(c, 0.0))
                    .unwrap_or_else(|| Vec3::from(n.position));
                let q = n
                    .controller(Controller::ORIENTATION)
                    .and_then(|c| sample_orientation(c, 0.0))
                    .unwrap_or_else(|| header_quat(n.orientation));
                (p, q)
            })
            .collect();
        let scale = model
            .nodes
            .iter()
            .map(|n| n.controller(Controller::SCALE).and_then(|c| sample_scalar(c, 0.0)).unwrap_or(1.0))
            .collect();
        Self { local, scale }
    }

    /// Resets `self` in place to `rest` without reallocating.
    pub fn reset_to(&mut self, rest: &AnimPose) {
        self.local.clear();
        self.local.extend_from_slice(&rest.local);
        self.scale.clear();
        self.scale.extend_from_slice(&rest.scale);
    }

    /// Blends `self` uniformly `weight` (`0..=1`) toward `other`.
    pub fn blend_to(&mut self, other: &AnimPose, weight: f32) {
        let w = weight.clamp(0.0, 1.0);
        if w <= 0.0 {
            return;
        }
        if w >= 1.0 {
            self.reset_to(other);
            return;
        }
        for (a, b) in self.local.iter_mut().zip(&other.local) {
            a.0 = a.0.lerp(b.0, w);
            a.1 = a.1.slerp(b.1, w);
        }
        for (a, b) in self.scale.iter_mut().zip(&other.scale) {
            *a += (*b - *a) * w;
        }
    }

    /// Override-blends `other` onto `self`, weighted per bone by `mask.weight(i) * weight`.
    pub fn blend_masked(&mut self, other: &AnimPose, mask: &BoneMask, weight: f32) {
        let base_w = weight.clamp(0.0, 1.0);
        if base_w <= 0.0 {
            return;
        }
        for i in 0..self.local.len().min(other.local.len()) {
            let w = (mask.weight(i) * base_w).clamp(0.0, 1.0);
            if w <= 0.0 {
                continue;
            }
            if w >= 1.0 {
                self.local[i] = other.local[i];
                if let (Some(a), Some(&b)) = (self.scale.get_mut(i), other.scale.get(i)) {
                    *a = b;
                }
            } else {
                self.local[i].0 = self.local[i].0.lerp(other.local[i].0, w);
                self.local[i].1 = self.local[i].1.slerp(other.local[i].1, w);
                if let (Some(a), Some(&b)) = (self.scale.get_mut(i), other.scale.get(i)) {
                    *a += (b - *a) * w;
                }
            }
        }
    }

    /// Additive-blends `(pose - reference)` onto `self`, weighted per bone by `mask.weight(i) * weight`.
    ///
    /// Used for non-interrupting hit flinches, blade recoils, and guard impacts so strikes
    /// visually jar the torso/shoulders without halting an active locomotion or combo layer.
    pub fn apply_additive_masked(&mut self, pose: &AnimPose, reference: &AnimPose, mask: &BoneMask, weight: f32) {
        let base_w = weight.clamp(0.0, 1.0);
        if base_w <= 0.0 {
            return;
        }
        let n = self.local.len().min(pose.local.len()).min(reference.local.len());
        for i in 0..n {
            let w = (mask.weight(i) * base_w).clamp(0.0, 1.0);
            if w <= 0.0 {
                continue;
            }
            let dp = pose.local[i].0 - reference.local[i].0;
            self.local[i].0 += dp * w;

            let mut dq = pose.local[i].1 * reference.local[i].1.conjugate();
            if dq.length_squared() > 0.0 {
                dq = dq.normalize();
                if dq.w < 0.0 {
                    dq = -dq;
                }
                let scaled_dq = Quat::IDENTITY.slerp(dq, w);
                self.local[i].1 = (scaled_dq * self.local[i].1).normalize();
            }

            if let (Some(s), Some(&ps), Some(&rs)) = (self.scale.get_mut(i), pose.scale.get(i), reference.scale.get(i))
            {
                *s += (ps - rs) * w;
            }
        }
    }

    /// Evaluates model-space forward kinematics matrices for every node in parent-before-child
    /// topological order (works even when a GLB-derived skeleton places root nodes at index > 0!).
    pub fn world(&self, model: &Model) -> Vec<Mat4> {
        let mut out = vec![Mat4::IDENTITY; model.nodes.len()];
        for index in topological_node_order(model) {
            let (p, q) = self.local[index];
            let s = self.scale.get(index).copied().unwrap_or(1.0);
            let local = if (s - 1.0).abs() < 1e-6 {
                Mat4::from_rotation_translation(q, p)
            } else {
                Mat4::from_scale_rotation_translation(Vec3::splat(s), q, p)
            };
            out[index] = match model.nodes[index].parent {
                Some(parent) => out[parent] * local,
                None => local,
            };
        }
        out
    }
}

/// Parent-before-child topological traversal over all nodes in `model` (starting from every
/// root node `parent.is_none`, not just index `0` — handles both stock `.mdl` and `.glb` trees).
pub(crate) fn topological_node_order(model: &Model) -> Vec<usize> {
    let n = model.nodes.len();
    let mut order = Vec::with_capacity(n);
    let mut visited = vec![false; n];
    let mut stack = Vec::with_capacity(n);
    for idx in (0..n).rev() {
        if model.nodes[idx].parent.is_none() {
            stack.push(idx);
        }
    }
    while let Some(idx) = stack.pop() {
        if idx >= n || visited[idx] {
            continue;
        }
        visited[idx] = true;
        order.push(idx);
        for &child in model.nodes[idx].children.iter().rev() {
            if child < n && !visited[child] {
                stack.push(child);
            }
        }
    }
    for idx in 0..n {
        if !visited[idx] {
            order.push(idx);
        }
    }
    order
}

/// One precompiled mapping from an animation node index to a skeleton node index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoundNode {
    pub anim_node: usize,
    pub skel_node: usize,
    pub is_rootdummy: bool,
}

/// Precompiled `(animation_node -> skeleton_node)` table eliminating per-frame `O(N)` string
/// scans and storing the exact chain-cumulative `animation_scale` for the owning clip.
#[derive(Clone, Debug, PartialEq)]
pub struct ClipBinding {
    pub clip_name: String,
    pub nodes: Vec<BoundNode>,
    pub animation_scale: f32,
    pub rootdummy_skel_index: Option<usize>,
}

impl ClipBinding {
    /// Compiles a bone-index binding for `animation` against `skeleton`.
    /// Only nodes permitted by `skeleton.head_root` are included.
    pub fn compile(skeleton: &Model, animation: &Animation, animation_scale: f32) -> Self {
        let mut by_name: HashMap<String, usize> = HashMap::with_capacity(skeleton.nodes.len());
        for (idx, node) in skeleton.nodes.iter().enumerate() {
            by_name.entry(node.name.to_ascii_lowercase()).or_insert(idx);
        }
        let mut nodes = Vec::with_capacity(animation.nodes.len());
        let mut rootdummy_skel_index = None;
        for (anim_idx, anim_node) in animation.nodes.iter().enumerate() {
            let key = anim_node.name.to_ascii_lowercase();
            let Some(&skel_idx) = by_name.get(&key) else { continue };
            if !is_node_animated(skeleton, skel_idx) {
                continue;
            }
            let is_rootdummy = key == "rootdummy";
            if is_rootdummy {
                rootdummy_skel_index = Some(skel_idx);
            }
            // Only bind nodes that actually carry at least one transform controller.
            let has_trs = anim_node.controller(Controller::POSITION).is_some()
                || anim_node.controller(Controller::ORIENTATION).is_some()
                || anim_node.controller(Controller::SCALE).is_some();
            if has_trs {
                nodes.push(BoundNode { anim_node: anim_idx, skel_node: skel_idx, is_rootdummy });
            }
        }
        Self {
            clip_name: animation.name.to_ascii_lowercase(),
            nodes,
            animation_scale: if animation_scale > 0.0 { animation_scale } else { 1.0 },
            rootdummy_skel_index,
        }
    }

    /// Evaluates `animation` at time `t` onto `out`, starting from `rest` so any unkeyed
    /// bones always return cleanly to their rest pose (fixing gap **B11**).
    ///
    /// When `strip_root_xy` is true, planar `(X, Y)` translation on `rootdummy` is zeroed
    /// while preserving vertical `Z` hop/bob and full rotation (for walkmesh-driven root motion).
    pub fn evaluate_from_rest(
        &self,
        rest: &AnimPose,
        animation: &Animation,
        t: f32,
        strip_root_xy: bool,
        out: &mut AnimPose,
    ) {
        out.reset_to(rest);
        self.apply_into(rest, animation, t, strip_root_xy, out);
    }

    /// Applies keyed tracks from `animation` at time `t` directly into `out` (using `rest`
    /// as the additive base for position tracks).
    pub fn apply_into(
        &self,
        rest: &AnimPose,
        animation: &Animation,
        t: f32,
        strip_root_xy: bool,
        out: &mut AnimPose,
    ) {
        let scale = self.animation_scale;
        for bn in &self.nodes {
            let anim_node = &animation.nodes[bn.anim_node];
            let idx = bn.skel_node;
            if let Some(ctrl) = anim_node.controller(Controller::POSITION)
                && let Some(mut delta) = sample_vec3(ctrl, t)
            {
                if strip_root_xy && bn.is_rootdummy {
                    delta.x = 0.0;
                    delta.y = 0.0;
                }
                out.local[idx].0 = rest.local[idx].0 + delta * scale;
            }
            if let Some(ctrl) = anim_node.controller(Controller::ORIENTATION)
                && let Some(q) = sample_orientation(ctrl, t)
            {
                out.local[idx].1 = q;
            }
            if let Some(ctrl) = anim_node.controller(Controller::SCALE)
                && let Some(s) = sample_scalar(ctrl, t)
            {
                out.scale[idx] = s;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mask::tests::test_humanoid_model;
    use tsl_formats::mdl::{Game, NODE_HEADER, Node, Part};

    #[test]
    fn clip_binding_evaluates_with_scale_and_strips_root_xy() {
        let model = test_humanoid_model();
        let rest = AnimPose::rest(&model);
        let anim = Animation {
            function_pointers: Game::KOTOR2_ANIMATION,
            name: "rk_lunge".into(),
            length: 1.0,
            transition: 0.15,
            root: "s_female02".into(),
            node_count: 2,
            events: Vec::new(),
            nodes: vec![Node {
                flags: NODE_HEADER,
                supernode: 2,
                name_index: 2,
                name: "rootdummy".into(),
                parent: Some(1),
                children: Vec::new(),
                position: [0.0; 3],
                orientation: [1.0, 0.0, 0.0, 0.0],
                controllers: vec![Controller {
                    kind: Controller::POSITION,
                    target: 0x10,
                    columns: 3,
                    times: vec![0.0, 1.0],
                    values: vec![0.0, 0.0, 0.0, 0.2, 1.0, 0.5],
                    packed_words: Vec::new(),
                }],
                part: Part::None,
            }],
        };

        let binding = ClipBinding::compile(&model, &anim, 1.06);
        assert_eq!(binding.nodes.len(), 1);
        assert!(binding.nodes[0].is_rootdummy);

        let mut pose = rest.clone();
        binding.evaluate_from_rest(&rest, &anim, 0.5, false, &mut pose);
        let rd = model.find("rootdummy").unwrap();
        assert!((pose.local[rd].0.x - 0.1 * 1.06).abs() < 1e-4);
        assert!((pose.local[rd].0.y - 0.5 * 1.06).abs() < 1e-4);
        assert!((pose.local[rd].0.z - (1.063 + 0.25 * 1.06)).abs() < 1e-4);

        // With strip_root_xy = true: XY returns to rest (0, 0), Z hop stays intact!
        binding.evaluate_from_rest(&rest, &anim, 0.5, true, &mut pose);
        assert!((pose.local[rd].0.x - 0.0).abs() < 1e-6);
        assert!((pose.local[rd].0.y - 0.0).abs() < 1e-6);
        assert!((pose.local[rd].0.z - (1.063 + 0.25 * 1.06)).abs() < 1e-4);
    }
}
