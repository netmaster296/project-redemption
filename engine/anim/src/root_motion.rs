//! Phase 4A — `rootdummy` Walkmesh Root-Motion Extraction & Visual XY Stripping.
//!
//! Extracts per-frame world-space `(dx, dy, dz)` displacement from `rootdummy` (`#2`) position
//! curves (or parametric lunge curves), respecting:
//! - Actor facing yaw (`Quat::from_rotation_z(facing_yaw)` where local `+Y` is forward, `+X` is right)
//! - Cumulative supermodel `animation_scale` (e.g. `1.06` on `pmbam`, turning `rk_evade_l`'s
//!   `1.2264 m` `s_female02` curve into the exact `1.30 m` lateral bound!)
//! - Looping clip wrap boundaries (zero backward teleport spike on loop wrap!)
//! - Active crossfade / layer blend weights
//!
//! Pairs extracted root motion with a pure [`WalkmeshClamp`] trait (plus built-in
//! [`TriWalkmeshClamp`], [`AabbWalkmeshClamp`], and [`UnclampedWalkmesh`]) so lunges
//! (`rk_juyo_hvy`), spins (`rk_juyo_spin`), and evades (`rk_evade_l`/`rk_evade_r`) move cleanly
//! across walkable faces and slide smoothly along non-walkable walls/cliffs without ever
//! clipping out of bounds.
//!
//! Finally, [`strip_root_xy_from_pose`] strips extracted horizontal `(X, Y)` translation from
//! `rootdummy` while preserving vertical `Z` height (crouch/jump/knee-lift/foot-plant) so the
//! visual skeleton never double-translates!

use glam::{Quat, Vec2, Vec3};
use tsl_formats::mdl::Model;

use crate::catalog::{ClipMetadataCatalog, RootMotionCurve, RootMotionSpec};
use crate::graph::{LayerSlot, PoseGraph};
use crate::pose::AnimPose;

/// One weighted clip sample contributing to a frame's blended root motion.
#[derive(Clone, Debug, PartialEq)]
pub struct WeightedRootClip<'a> {
    pub clip_name: &'a str,
    pub prev_time_s: f32,
    pub next_time_s: f32,
    pub length_s: f32,
    pub looping: bool,
    pub weight: f32,
}

/// Extracted per-frame root-motion displacement in both actor-local and world space.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RootMotionDelta {
    /// Actor-local displacement `(right, forward, up)` scaled by `animation_scale`.
    pub local: Vec3,
    /// World-space displacement `(dx, dy, dz)` rotated by actor `facing_yaw`.
    pub world: Vec3,
}

impl RootMotionDelta {
    /// Planar horizontal `(dx, dy, 0.0)` world displacement applied to walkmesh movement
    /// (vertical `dz` stays on `rootdummy` visual height unless caller explicitly integrates Z).
    #[inline]
    pub fn world_xy(&self) -> Vec3 {
        Vec3::new(self.world.x, self.world.y, 0.0)
    }
}

/// Rotates an actor-local `(dx, dy, dz)` root-motion delta into world space using KOTOR II's
/// yaw convention (`facing_yaw` radians CCW around `+Z`, model forward `+Y`, right `+X`).
#[inline]
pub fn local_delta_to_world(local_delta: Vec3, facing_yaw: f32) -> Vec3 {
    Quat::from_rotation_z(facing_yaw) * local_delta
}

/// Wrap-safe local `(dx, dy, dz)` delta sampled from a [`RootMotionCurve`] between
/// `prev_time_s` and `next_time_s`, scaled by `animation_scale`.
///
/// Guarantees ZERO backward teleport spike across loop wraps — supports both:
/// - **Unwrapped monotonic clocks** (e.g. `prev = 0.90, next = 1.10` with `length = 1.0`), and
/// - **Pre-wrapped clocks** (e.g. `prev = 0.90, next = 0.10` with `length = 1.0`).
pub fn sample_curve_delta_3d(
    curve: &RootMotionCurve,
    prev_time_s: f32,
    next_time_s: f32,
    clip_length_s: f32,
    looping: bool,
    animation_scale: f32,
) -> Vec3 {
    let scale = if animation_scale.is_finite() && animation_scale > 0.0 { animation_scale } else { 1.0 };
    if curve.offsets.len() < 2 || !prev_time_s.is_finite() || !next_time_s.is_finite() {
        return Vec3::ZERO;
    }
    let len = if clip_length_s > 0.0 {
        clip_length_s
    } else {
        curve.times.last().copied().unwrap_or(0.0)
    };
    if len <= 0.0 {
        return Vec3::ZERO;
    }

    if !looping {
        let t0 = prev_time_s.clamp(0.0, len);
        let t1 = next_time_s.clamp(0.0, len);
        if t1 <= t0 {
            return Vec3::ZERO;
        }
        return (curve.sample(t1) - curve.sample(t0)) * scale;
    }

    // Looping clip: handle pre-wrapped (next < prev) and unwrapped multi-loop spans cleanly!
    let full_cycle = curve.sample(len) - curve.sample(0.0);
    if next_time_s < prev_time_s {
        // Pre-wrapped single boundary crossing: prev -> len, then 0 -> next.
        let t0 = prev_time_s.rem_euclid(len);
        let t1 = next_time_s.rem_euclid(len);
        let tail = curve.sample(len) - curve.sample(t0);
        let head = curve.sample(t1) - curve.sample(0.0);
        return (tail + head) * scale;
    }

    let loop0 = (prev_time_s / len).floor();
    let loop1 = (next_time_s / len).floor();
    let t0 = (prev_time_s - loop0 * len).clamp(0.0, len);
    let t1 = (next_time_s - loop1 * len).clamp(0.0, len);

    if (loop1 - loop0).abs() < 0.5 {
        (curve.sample(t1) - curve.sample(t0)) * scale
    } else {
        let whole_loops = (loop1 - loop0 - 1.0).max(0.0);
        let tail = curve.sample(len) - curve.sample(t0);
        let head = curve.sample(t1) - curve.sample(0.0);
        (tail + full_cycle * whole_loops + head) * scale
    }
}

/// Evaluates a smooth ease-out-quad parametric lunge progress `0..=1` at time `t` within `[start, end]`.
#[inline]
fn parametric_lunge_progress(t: f32, start_s: f32, end_s: f32) -> f32 {
    if end_s <= start_s {
        return if t >= start_s { 1.0 } else { 0.0 };
    }
    let u = ((t - start_s) / (end_s - start_s)).clamp(0.0, 1.0);
    // Ease-out quadratic: crisp launch that settles smoothly into stance.
    1.0 - (1.0 - u) * (1.0 - u)
}

/// Extracts local `(dx, dy, dz)` delta from any [`RootMotionSpec`] between `prev_time_s` and
/// `next_time_s`.
pub fn sample_spec_delta_3d(
    spec: &RootMotionSpec,
    prev_time_s: f32,
    next_time_s: f32,
    clip_length_s: f32,
    looping: bool,
    animation_scale: f32,
) -> Vec3 {
    match spec {
        RootMotionSpec::None => Vec3::ZERO,
        RootMotionSpec::RootDummy(curve) => {
            sample_curve_delta_3d(curve, prev_time_s, next_time_s, clip_length_s, looping, animation_scale)
        }
        RootMotionSpec::ParametricCurve { distance, start_s, end_s } => {
            if !prev_time_s.is_finite() || !next_time_s.is_finite() || next_time_s <= prev_time_s {
                return Vec3::ZERO;
            }
            let p0 = parametric_lunge_progress(prev_time_s, *start_s, *end_s);
            let p1 = parametric_lunge_progress(next_time_s, *start_s, *end_s);
            let scale = if animation_scale.is_finite() && animation_scale > 0.0 { animation_scale } else { 1.0 };
            Vec3::new(0.0, (p1 - p0) * (*distance) * scale, 0.0)
        }
    }
}

/// Tracks previous sample times for incoming/outgoing clips so per-frame world-space root motion
/// can be extracted cleanly across transitions, crossfades, and loop wraps.
#[derive(Clone, Debug, Default)]
pub struct RootMotionExtractor {
    last_incoming: Option<(String, f32)>,
    last_outgoing: Option<(String, f32)>,
}

impl RootMotionExtractor {
    pub fn new() -> Self {
        Self::default()
    }

    /// Resets tracked sample cursors (call when teleporting or hard-resetting an actor).
    pub fn reset(&mut self) {
        self.last_incoming = None;
        self.last_outgoing = None;
    }

    /// Extracts a single clip's world-space delta between `prev_time_s` and `next_time_s`.
    pub fn extract_clip_delta(
        catalog: &ClipMetadataCatalog,
        clip_name: &str,
        prev_time_s: f32,
        next_time_s: f32,
        looping: bool,
        facing_yaw: f32,
        animation_scale: f32,
    ) -> RootMotionDelta {
        let Some(meta) = catalog.get(clip_name) else {
            return RootMotionDelta::default();
        };
        let local = sample_spec_delta_3d(
            &meta.root_motion,
            prev_time_s,
            next_time_s,
            meta.length_s,
            looping,
            animation_scale,
        );
        RootMotionDelta { local, world: local_delta_to_world(local, facing_yaw) }
    }

    /// Extracts the blend-weighted sum of root-motion deltas across one or more active clips
    /// (e.g. incoming + outgoing clips during a 40 ms combo crossfade).
    pub fn extract_blended_delta(
        catalog: &ClipMetadataCatalog,
        clips: &[WeightedRootClip<'_>],
        facing_yaw: f32,
        animation_scale: f32,
    ) -> RootMotionDelta {
        let mut local_sum = Vec3::ZERO;
        for c in clips {
            let w = c.weight.clamp(0.0, 1.0);
            if w <= 0.0 {
                continue;
            }
            if let Some(meta) = catalog.get(c.clip_name) {
                let len = if c.length_s > 0.0 { c.length_s } else { meta.length_s };
                let d = sample_spec_delta_3d(
                    &meta.root_motion,
                    c.prev_time_s,
                    c.next_time_s,
                    len,
                    c.looping,
                    animation_scale,
                );
                local_sum += d * w;
            }
        }
        RootMotionDelta { local: local_sum, world: local_delta_to_world(local_sum, facing_yaw) }
    }

    /// Stateful extraction reading a [`PoseGraph`] layer (typically [`LayerSlot::FullAction`])
    /// immediately after `graph.step(dt)`: automatically tracks `prev_time` for both `incoming`
    /// and `outgoing` clips across crossfades and applies `layer.weight` + `crossfade_alpha()`.
    pub fn extract_from_pose_graph_layer(
        &mut self,
        graph: &PoseGraph,
        slot: LayerSlot,
        catalog: &ClipMetadataCatalog,
        facing_yaw: f32,
        animation_scale: f32,
    ) -> RootMotionDelta {
        let Some(layer) = graph.layer(slot) else {
            self.reset();
            return RootMotionDelta::default();
        };
        if layer.weight <= 0.0 || layer.incoming.is_none() {
            self.reset();
            return RootMotionDelta::default();
        }

        // When a layer is stopping (`target_weight <= 0.0`, e.g. ReturnToStance fade-out), keep
        // playback cursors synced so subsequent clips start cleanly without ever leaking residual
        // fade-out root motion (zero post-recovery skating or snap-back!).
        if layer.target_weight <= 0.0 {
            self.last_incoming = layer.incoming.as_ref().map(|inc| (inc.clip_name.clone(), inc.time));
            self.last_outgoing = layer.outgoing.as_ref().map(|out| (out.clip_name.clone(), out.time));
            return RootMotionDelta::default();
        }

        let alpha = layer.crossfade_alpha();
        let layer_w = layer.weight.clamp(0.0, 1.0);
        let mut local_sum = Vec3::ZERO;
        let prev_incoming = self.last_incoming.clone();

        // Incoming clip contribution (weight = alpha * layer_weight).
        if let Some(inc) = &layer.incoming {
            let prev_t = match &prev_incoming {
                Some((name, t)) if name.eq_ignore_ascii_case(&inc.clip_name) => {
                    // Non-looping clip restarted cleanly from 0.0 (e.g. chained identical move/evade).
                    if !inc.looping && inc.time < *t { 0.0 } else { *t }
                }
                _ => 0.0,
            };
            if let Some(meta) = catalog.get(&inc.clip_name) {
                let d = sample_spec_delta_3d(
                    &meta.root_motion,
                    prev_t,
                    inc.time,
                    meta.length_s,
                    inc.looping,
                    animation_scale,
                );
                local_sum += d * (alpha * layer_w);
            }
            self.last_incoming = Some((inc.clip_name.clone(), inc.time));
        } else {
            self.last_incoming = None;
        }

        // Outgoing clip contribution during crossfade (weight = (1 - alpha) * layer_weight).
        if let Some(out) = &layer.outgoing
            && alpha < 1.0
        {
            let prev_t = match &self.last_outgoing {
                Some((name, t)) if name.eq_ignore_ascii_case(&out.clip_name) => *t,
                _ => match &prev_incoming {
                    // If outgoing was just promoted from previous incoming, resume from its tracked cursor!
                    Some((name, t)) if name.eq_ignore_ascii_case(&out.clip_name) => *t,
                    _ => out.time,
                },
            };
            if let Some(meta) = catalog.get(&out.clip_name) {
                let d = sample_spec_delta_3d(
                    &meta.root_motion,
                    prev_t,
                    out.time,
                    meta.length_s,
                    out.looping,
                    animation_scale,
                );
                local_sum += d * ((1.0 - alpha) * layer_w);
            }
            self.last_outgoing = Some((out.clip_name.clone(), out.time));
        } else {
            self.last_outgoing = None;
        }

        RootMotionDelta { local: local_sum, world: local_delta_to_world(local_sum, facing_yaw) }
    }
}

/// Strips extracted horizontal `(X, Y)` translation from `rootdummy` on a rendered [`AnimPose`],
/// preserving vertical `Z` height (crouch/jump/knee-lift/foot-plant) and full orientation so the
/// visual skeleton NEVER double-translates.
///
/// Returns the stripped local `(dx, dy, 0.0)` offset relative to `rest`.
pub fn strip_root_xy_from_pose(pose: &mut AnimPose, rest: &AnimPose, rootdummy_idx: usize) -> Vec3 {
    if rootdummy_idx >= pose.local.len() || rootdummy_idx >= rest.local.len() {
        return Vec3::ZERO;
    }
    let cur = pose.local[rootdummy_idx].0;
    let base = rest.local[rootdummy_idx].0;
    let stripped = Vec3::new(cur.x - base.x, cur.y - base.y, 0.0);
    pose.local[rootdummy_idx].0.x = base.x;
    pose.local[rootdummy_idx].0.y = base.y;
    // Vertical Z (`pose.local[rootdummy_idx].0.z`) and orientation (`pose.local[rootdummy_idx].1`) stay intact!
    stripped
}

/// Convenience helper locating `rootdummy` on `model` and stripping horizontal `(X, Y)` from `pose`.
pub fn strip_root_xy_for_model(pose: &mut AnimPose, rest: &AnimPose, model: &Model) -> Option<Vec3> {
    let idx = model.find("rootdummy")?;
    Some(strip_root_xy_from_pose(pose, rest, idx))
}

// ============================================================================
// Walkmesh Clamping & Wall-Slide Interface (`WalkmeshClamp`)
// ============================================================================

/// Outcome of clamping a desired world-space root-motion displacement against a walkmesh.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WalkmeshMoveResult {
    /// Resulting walkable world-space position `(x, y, z)`.
    pub position: Vec3,
    /// Actual world-space displacement applied (`position - start`).
    pub applied_delta: Vec3,
    /// Whether the move encountered a non-walkable wall or cliff perimeter.
    pub hit_wall: bool,
    /// Whether the move slid along a wall/cliff edge rather than hard-stopping completely.
    pub slid: bool,
    /// Inward unit XY normal of the blocking boundary edge, if any.
    pub wall_normal: Option<Vec3>,
}

/// Pure walkmesh clamping & wall-sliding contract for root-motion combat displacement.
///
/// Implementations ensure lunges (`rk_juyo_hvy`), spins (`rk_juyo_spin`), and evades
/// (`rk_evade_l`/`rk_evade_r`, 1.30 m lateral bound) displace cleanly across walkable faces and
/// slide smoothly along non-walkable walls or cliff edges without ever clipping out of bounds.
pub trait WalkmeshClamp {
    /// Clamps `start + desired_delta` against walkable geometry with personal-space `actor_radius`.
    fn clamp_move(&self, start: Vec3, desired_delta: Vec3, actor_radius: f32) -> WalkmeshMoveResult;
}

/// Pass-through clamper that applies `desired_delta` unconditionally (for open-void previews).
#[derive(Clone, Copy, Debug, Default)]
pub struct UnclampedWalkmesh;

impl WalkmeshClamp for UnclampedWalkmesh {
    fn clamp_move(&self, start: Vec3, desired_delta: Vec3, _actor_radius: f32) -> WalkmeshMoveResult {
        let position = start + desired_delta;
        WalkmeshMoveResult {
            position,
            applied_delta: desired_delta,
            hit_wall: false,
            slid: false,
            wall_normal: None,
        }
    }
}

/// Simple axis-aligned rectangular arena walkmesh clamper (`[min_x..=max_x] x [min_y..=max_y]`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AabbWalkmeshClamp {
    pub min_x: f32,
    pub max_x: f32,
    pub min_y: f32,
    pub max_y: f32,
    pub ground_z: f32,
}

impl WalkmeshClamp for AabbWalkmeshClamp {
    fn clamp_move(&self, start: Vec3, desired_delta: Vec3, actor_radius: f32) -> WalkmeshMoveResult {
        let r = actor_radius.max(0.0);
        let lo_x = (self.min_x + r).min((self.min_x + self.max_x) * 0.5);
        let hi_x = (self.max_x - r).max((self.min_x + self.max_x) * 0.5);
        let lo_y = (self.min_y + r).min((self.min_y + self.max_y) * 0.5);
        let hi_y = (self.max_y - r).max((self.min_y + self.max_y) * 0.5);

        let raw_x = start.x + desired_delta.x;
        let raw_y = start.y + desired_delta.y;
        let clamped_x = raw_x.clamp(lo_x, hi_x);
        let clamped_y = raw_y.clamp(lo_y, hi_y);

        let hit_x = (clamped_x - raw_x).abs() > 1e-5;
        let hit_y = (clamped_y - raw_y).abs() > 1e-5;
        let hit_wall = hit_x || hit_y;

        let wall_normal = if hit_wall {
            let nx = if raw_x < lo_x { 1.0 } else if raw_x > hi_x { -1.0 } else { 0.0 };
            let ny = if raw_y < lo_y { 1.0 } else if raw_y > hi_y { -1.0 } else { 0.0 };
            let n = Vec3::new(nx, ny, 0.0);
            Some(if n.length_squared() > 0.0 { n.normalize() } else { Vec3::ZERO })
        } else {
            None
        };

        let position = Vec3::new(clamped_x, clamped_y, self.ground_z + desired_delta.z);
        let applied_delta = position - start;
        let moved_xy = Vec2::new(applied_delta.x, applied_delta.y).length();
        let slid = hit_wall && moved_xy > 1e-4;

        WalkmeshMoveResult { position, applied_delta, hit_wall, slid, wall_normal }
    }
}

/// One perimeter wall/cliff edge of a [`TriWalkmeshClamp`].
#[derive(Clone, Copy, Debug)]
struct BoundaryEdge {
    a: Vec2,
    b: Vec2,
    /// Unit XY normal pointing strictly *inward* toward walkable ground.
    inward_normal: Vec2,
}

/// Pure triangle walkmesh clamper modeling KOTOR II's `.wok` BWM walkable/non-walkable faces,
/// sloped ground height interpolation, and swept circle-vs-perimeter wall sliding.
#[derive(Clone, Debug)]
pub struct TriWalkmeshClamp {
    /// Walkable triangles normalized to CCW XY winding.
    walkable_tris: Vec<[Vec3; 3]>,
    /// Non-shared perimeter edges (walls, doors, cliff edges) with inward XY normals.
    boundary_edges: Vec<BoundaryEdge>,
}

impl TriWalkmeshClamp {
    /// Builds a [`TriWalkmeshClamp`] from a list of walkable 3D triangles.
    pub fn from_walkable_triangles(triangles: &[[Vec3; 3]]) -> Self {
        let mut walkable_tris = Vec::with_capacity(triangles.len());
        let mut raw_edges: Vec<(Vec2, Vec2, Vec2)> = Vec::new();

        for &tri in triangles {
            let [a, b, c] = tri;
            let area2 = cross2(b.truncate() - a.truncate(), c.truncate() - a.truncate());
            if area2.abs() < 1e-8 {
                continue;
            }
            let ccw = if area2 > 0.0 { [a, b, c] } else { [a, c, b] };
            walkable_tris.push(ccw);
            for (u, v) in [(ccw[0], ccw[1]), (ccw[1], ccw[2]), (ccw[2], ccw[0])] {
                let p0 = u.truncate();
                let p1 = v.truncate();
                let e = p1 - p0;
                let len = e.length();
                if len > 1e-6 {
                    // For CCW triangles, inward normal is left perpendicular (-e.y, e.x).
                    let inward = Vec2::new(-e.y / len, e.x / len);
                    raw_edges.push((p0, p1, inward));
                }
            }
        }

        // Any edge shared with another walkable triangle is an interior seam; unshared edges are walls/cliffs.
        const VERT_EPS_SQ: f32 = 1e-4;
        let mut boundary_edges = Vec::new();
        for i in 0..raw_edges.len() {
            let (a0, b0, n0) = raw_edges[i];
            let mut shared = false;
            for j in 0..raw_edges.len() {
                if i == j {
                    continue;
                }
                let (a1, b1, _) = raw_edges[j];
                let same_dir = a0.distance_squared(a1) <= VERT_EPS_SQ && b0.distance_squared(b1) <= VERT_EPS_SQ;
                let rev_dir = a0.distance_squared(b1) <= VERT_EPS_SQ && b0.distance_squared(a1) <= VERT_EPS_SQ;
                if same_dir || rev_dir {
                    shared = true;
                    break;
                }
            }
            if !shared {
                boundary_edges.push(BoundaryEdge { a: a0, b: b0, inward_normal: n0 });
            }
        }

        Self { walkable_tris, boundary_edges }
    }

    /// Builds a [`TriWalkmeshClamp`] from mixed walkable and non-walkable faces (matching
    /// `tsl-walkmesh`'s `surfacemat.2da` walkable bitmask filtering).
    pub fn from_faces(faces: &[([Vec3; 3], bool)]) -> Self {
        let walkable: Vec<[Vec3; 3]> = faces.iter().filter(|&&(_, w)| w).map(|&(t, _)| t).collect();
        Self::from_walkable_triangles(&walkable)
    }

    pub fn walkable_face_count(&self) -> usize {
        self.walkable_tris.len()
    }

    pub fn boundary_edge_count(&self) -> usize {
        self.boundary_edges.len()
    }

    /// Returns interpolated walkable ground height `Z` at `(x, y)`, or `None` if non-walkable.
    pub fn ground_height(&self, x: f32, y: f32) -> Option<f32> {
        let p = Vec2::new(x, y);
        let mut best: Option<f32> = None;
        for tri in &self.walkable_tris {
            if let Some(z) = barycentric_z(tri, p) {
                best = Some(match best {
                    Some(prev) => prev.max(z),
                    None => z,
                });
            }
        }
        best
    }

    /// Whether point `p` is inside walkable geometry AND at least `radius` away from all walls
    /// (with tiny numerical slack).
    fn is_valid_position(&self, p: Vec2, radius: f32) -> Option<f32> {
        let z = self.ground_height(p.x, p.y)?;
        let r = radius.max(0.0);
        if r > 0.0 {
            let min_dist_sq = (r - 1e-3).max(0.0).powi(2);
            for edge in &self.boundary_edges {
                let d_sq = point_segment_dist_sq(p, edge.a, edge.b);
                if d_sq < min_dist_sq {
                    return None;
                }
            }
        }
        Some(z)
    }

    /// Sweeps a 2D displacement `start -> start + delta` against all perimeter wall/cliff edges,
    /// returning the earliest blocking edge `(t_hit, inward_normal)` if blocked.
    fn sweep_walls(&self, start: Vec2, delta: Vec2, radius: f32) -> Option<(f32, Vec2)> {
        let len = delta.length();
        if len < 1e-6 {
            return None;
        }
        let r = radius.max(0.0);
        let mut earliest: Option<(f32, Vec2)> = None;

        for edge in &self.boundary_edges {
            let end = start + delta;
            let mut hit_t: Option<f32> = None;

            // 1. Direct segment crossing of the boundary edge itself.
            if let Some(t) = segment_intersect_t(start, end, edge.a, edge.b)
                && delta.dot(edge.inward_normal) < 0.0
            {
                // Back off by actor_radius projected onto the path direction.
                let approach = -delta.dot(edge.inward_normal);
                let backoff = if approach > 1e-6 { (r / approach).min(t) } else { t };
                hit_t = Some((t - backoff).clamp(0.0, 1.0));
            }

            // 2. Circle-radius approach into the edge's offset line (if moving toward the edge).
            if delta.dot(edge.inward_normal) < -1e-6 {
                let d0 = (start - edge.a).dot(edge.inward_normal);
                let d1 = (end - edge.a).dot(edge.inward_normal);
                if d1 < r && d0 >= d1 {
                    let t_plane = if (d0 - d1).abs() > 1e-6 { ((d0 - r) / (d0 - d1)).clamp(0.0, 1.0) } else { 0.0 };
                    let contact = start + delta * t_plane;
                    // Verify contact projects onto the segment (extended by radius at corners).
                    let ab = edge.b - edge.a;
                    let ab_len = ab.length();
                    if ab_len > 1e-6 {
                        let proj = (contact - edge.a).dot(ab) / ab_len;
                        if proj >= -r && proj <= ab_len + r {
                            hit_t = Some(match hit_t {
                                Some(prev) => prev.min(t_plane),
                                None => t_plane,
                            });
                        }
                    }
                }
            }

            if let Some(t) = hit_t
                && earliest.is_none_or(|(best_t, _)| t < best_t)
            {
                earliest = Some((t, edge.inward_normal));
            }
        }

        earliest
    }
}

impl WalkmeshClamp for TriWalkmeshClamp {
    fn clamp_move(&self, start: Vec3, desired_delta: Vec3, actor_radius: f32) -> WalkmeshMoveResult {
        if self.walkable_tris.is_empty() {
            return WalkmeshMoveResult {
                position: start,
                applied_delta: Vec3::ZERO,
                hit_wall: true,
                slid: false,
                wall_normal: None,
            };
        }

        let r = actor_radius.max(0.0);
        let mut cur = start.truncate();
        let mut remaining = desired_delta.truncate();
        let mut hit_wall = false;
        let mut first_normal: Option<Vec2> = None;

        // Iterative sweep-and-slide (up to 3 passes handles wall + 90-degree corners cleanly).
        for _ in 0..3 {
            if remaining.length_squared() < 1e-10 {
                break;
            }
            if let Some((t_hit, normal)) = self.sweep_walls(cur, remaining, r) {
                hit_wall = true;
                if first_normal.is_none() {
                    first_normal = Some(normal);
                }
                let advance = remaining * (t_hit * 0.999).max(0.0);
                let next_pt = cur + advance;
                if self.ground_height(next_pt.x, next_pt.y).is_some() {
                    cur = next_pt;
                }
                let leftover = remaining * (1.0 - t_hit).max(0.0);
                // Project remaining travel onto the wall tangent (remove inward/outward normal penetration).
                let into = leftover.dot(normal);
                remaining = if into < 0.0 { leftover - normal * into } else { leftover };
                // Tiny inward nudge to prevent re-triggering the same boundary due to FP rounding.
                let nudged = cur + normal * 1e-4;
                if self.ground_height(nudged.x, nudged.y).is_some() {
                    cur = nudged;
                }
            } else {
                let candidate = cur + remaining;
                if self.is_valid_position(candidate, r).is_some() {
                    cur = candidate;
                    break;
                }
                // Fallback binary search along `cur -> candidate` if a sharp concave corner or
                // non-walkable gap wasn't caught by linear edge offset.
                hit_wall = true;
                let mut lo = 0.0f32;
                let mut hi = 1.0f32;
                for _ in 0..12 {
                    let mid = 0.5 * (lo + hi);
                    let probe = cur + remaining * mid;
                    if self.is_valid_position(probe, r).is_some() {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                cur += remaining * lo;
                break;
            }
        }

        // Final strict safety guarantee: output point MUST sit on a walkable triangle!
        let final_z = if let Some(z) = self.ground_height(cur.x, cur.y) {
            z
        } else {
            cur = start.truncate();
            hit_wall = true;
            self.ground_height(cur.x, cur.y).unwrap_or(start.z)
        };

        let position = Vec3::new(cur.x, cur.y, final_z + desired_delta.z);
        let applied_delta = position - start;
        let start_xy = start.truncate();
        let moved_xy = (cur - start_xy).length();
        let slid = hit_wall && moved_xy > 1e-3;

        WalkmeshMoveResult {
            position,
            applied_delta,
            hit_wall,
            slid,
            wall_normal: first_normal.map(|n| Vec3::new(n.x, n.y, 0.0)),
        }
    }
}

#[inline]
fn cross2(a: Vec2, b: Vec2) -> f32 {
    a.x * b.y - a.y * b.x
}

fn barycentric_z(tri: &[Vec3; 3], p: Vec2) -> Option<f32> {
    let a = tri[0].truncate();
    let b = tri[1].truncate();
    let c = tri[2].truncate();
    let v0 = b - a;
    let v1 = c - a;
    let v2 = p - a;
    let denom = cross2(v0, v1);
    if denom.abs() < 1e-8 {
        return None;
    }
    let inv = 1.0 / denom;
    let u = cross2(v2, v1) * inv;
    let v = cross2(v0, v2) * inv;
    let w = 1.0 - u - v;
    const EPS: f32 = -1e-4;
    if u >= EPS && v >= EPS && w >= EPS {
        Some(tri[0].z * w + tri[1].z * u + tri[2].z * v)
    } else {
        None
    }
}

fn point_segment_dist_sq(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let len_sq = ab.length_squared();
    if len_sq < 1e-10 {
        return p.distance_squared(a);
    }
    let t = ((p - a).dot(ab) / len_sq).clamp(0.0, 1.0);
    let proj = a + ab * t;
    p.distance_squared(proj)
}

fn segment_intersect_t(p0: Vec2, p1: Vec2, q0: Vec2, q1: Vec2) -> Option<f32> {
    let r = p1 - p0;
    let s = q1 - q0;
    let denom = cross2(r, s);
    if denom.abs() < 1e-8 {
        return None;
    }
    let qp = q0 - p0;
    let t = cross2(qp, s) / denom;
    let u = cross2(qp, r) / denom;
    if (-1e-5..=1.0 + 1e-5).contains(&t) && (-1e-5..=1.0 + 1e-5).contains(&u) {
        Some(t.clamp(0.0, 1.0))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mask::tests::test_humanoid_model;
    use tsl_formats::mdl::{Animation, Controller, Game, NODE_HEADER, Node, Part};

    fn make_root_anim(name: &str, length: f32, keys: &[(f32, [f32; 3])]) -> Animation {
        let mut times = Vec::with_capacity(keys.len());
        let mut values = Vec::with_capacity(keys.len() * 3);
        for &(t, p) in keys {
            times.push(t);
            values.extend_from_slice(&p);
        }
        Animation {
            function_pointers: Game::KOTOR2_ANIMATION,
            name: name.into(),
            length,
            transition: 0.15,
            root: "s_female02".into(),
            node_count: 1,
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
                    times,
                    values,
                    packed_words: Vec::new(),
                }],
                part: Part::None,
            }],
        }
    }

    fn square_walkmesh(half: f32) -> TriWalkmeshClamp {
        let a = Vec3::new(-half, -half, 0.0);
        let b = Vec3::new(half, -half, 0.0);
        let c = Vec3::new(half, half, 0.0);
        let d = Vec3::new(-half, half, 0.0);
        TriWalkmeshClamp::from_walkable_triangles(&[[a, b, c], [a, c, d]])
    }

    #[test]
    fn extracts_world_delta_respecting_yaw_scale_and_loop_wrap_without_teleport_spike() {
        let anim = make_root_anim(
            "rk_run_cycle",
            1.0,
            &[(0.0, [0.0, 0.0, 0.0]), (0.5, [0.0, 0.5, 0.10]), (1.0, [0.0, 1.0, 0.0])],
        );
        let curve = RootMotionCurve::extract(&anim).unwrap();

        // Loop wrap (unwrapped clock 0.90 -> 1.15): must be +0.25m forward, NOT -0.75m backward!
        let d_unwrapped = sample_curve_delta_3d(&curve, 0.90, 1.15, 1.0, true, 1.0);
        assert!((d_unwrapped.y - 0.25).abs() < 1e-4, "expected +0.25m across wrap, got {d_unwrapped:?}");

        // Loop wrap (pre-wrapped clock 0.90 -> 0.15): identical +0.25m forward!
        let d_wrapped = sample_curve_delta_3d(&curve, 0.90, 0.15, 1.0, true, 1.0);
        assert!((d_wrapped.y - 0.25).abs() < 1e-4, "expected +0.25m across pre-wrap, got {d_wrapped:?}");

        // Multi-loop spike (0.90 -> 2.15): +1.25m forward!
        let d_multi = sample_curve_delta_3d(&curve, 0.90, 2.15, 1.0, true, 1.0);
        assert!((d_multi.y - 1.25).abs() < 1e-4, "expected +1.25m across 2 wraps, got {d_multi:?}");

        // Actor facing yaw = +90 deg CCW (facing -X): local +Y forward rotates to world -X!
        let world = local_delta_to_world(d_unwrapped, std::f32::consts::FRAC_PI_2);
        assert!((world.x + 0.25).abs() < 1e-4, "expected -0.25 X, got {world:?}");
        assert!(world.y.abs() < 1e-4);

        // Evade left (-1.2264m on s_female02) * pmbam scale (1.06) == -1.30m lateral!
        let evade = make_root_anim("rk_evade_l", 0.6, &[(0.0, [0.0, 0.0, 0.0]), (0.6, [-1.2264, 0.0, 0.0])]);
        let ev_curve = RootMotionCurve::extract(&evade).unwrap();
        let ev_delta = sample_curve_delta_3d(&ev_curve, 0.0, 0.6, 0.6, false, 1.06);
        assert!((ev_delta.x + 1.30).abs() < 1e-3, "expected -1.30m lateral evade, got {ev_delta:?}");
    }

    #[test]
    fn blended_root_motion_weights_crossfading_clips_smoothly() {
        let mut model = test_humanoid_model();
        model.animations.push(make_root_anim("lunge_a", 1.0, &[(0.0, [0.0, 0.0, 0.0]), (1.0, [0.0, 2.0, 0.0])]));
        model.animations.push(make_root_anim("evade_b", 1.0, &[(0.0, [0.0, 0.0, 0.0]), (1.0, [-1.0, 0.0, 0.0])]));
        let cat = ClipMetadataCatalog::from_model(&model);

        // 50/50 crossfade between +2m/s lunge and -1m/s left evade over 0.1s -> (-0.05, +0.10, 0.0).
        let blended = RootMotionExtractor::extract_blended_delta(
            &cat,
            &[
                WeightedRootClip {
                    clip_name: "lunge_a",
                    prev_time_s: 0.2,
                    next_time_s: 0.3,
                    length_s: 1.0,
                    looping: false,
                    weight: 0.5,
                },
                WeightedRootClip {
                    clip_name: "evade_b",
                    prev_time_s: 0.0,
                    next_time_s: 0.1,
                    length_s: 1.0,
                    looping: false,
                    weight: 0.5,
                },
            ],
            0.0,
            1.0,
        );
        assert!((blended.world.x + 0.05).abs() < 1e-4);
        assert!((blended.world.y - 0.10).abs() < 1e-4);
    }

    #[test]
    fn walkmesh_clamp_slides_smoothly_along_walls_and_cliffs_without_escaping() {
        let wm = square_walkmesh(5.0);
        assert_eq!(wm.walkable_face_count(), 2);
        assert_eq!(wm.boundary_edge_count(), 4);

        // Diagonal lunge into the +X wall at x=5.0 (actor radius 0.35):
        // Starts at (4.4, 0.0, 0.0), desires (+1.2, +1.0, 0.0) -> clamps X <= 4.65 and slides +Y!
        let res = wm.clamp_move(Vec3::new(4.4, 0.0, 0.0), Vec3::new(1.2, 1.0, 0.0), 0.35);
        assert!(res.hit_wall, "must detect +X wall");
        assert!(res.slid, "diagonal hit must slide along +Y wall");
        assert!(res.position.x <= 4.66, "actor must stay inside wall minus radius: {:?}", res.position);
        assert!(res.position.y > 0.70, "actor should slide smoothly along +Y: {:?}", res.position);
        assert!(wm.ground_height(res.position.x, res.position.y).is_some(), "must remain on walkable face");

        // 1.30m lateral evade straight into the -X cliff edge at x=-5.0: never clips out of bounds!
        let ev = wm.clamp_move(Vec3::new(-4.5, 1.0, 0.0), Vec3::new(-1.30, 0.0, 0.0), 0.35);
        assert!(ev.hit_wall);
        assert!(ev.position.x >= -4.66 && ev.position.x <= 5.0, "evade must stop before cliff: {:?}", ev.position);
        assert!(wm.ground_height(ev.position.x, ev.position.y).is_some());

        // Corner shove (+2.0, +2.0) near (4.5, 4.5) stays strictly inside both walls!
        let corner = wm.clamp_move(Vec3::new(4.5, 4.5, 0.0), Vec3::new(2.0, 2.0, 0.0), 0.35);
        assert!(corner.hit_wall);
        assert!(corner.position.x <= 4.66 && corner.position.y <= 4.66);
        assert!(wm.ground_height(corner.position.x, corner.position.y).is_some());
    }

    #[test]
    fn strip_root_xy_removes_horizontal_offset_while_preserving_vertical_z_and_rotation() {
        let model = test_humanoid_model();
        let rest = AnimPose::rest(&model);
        let rd = model.find("rootdummy").unwrap();
        let mut pose = rest.clone();
        let q = Quat::from_rotation_z(0.5);
        pose.local[rd].0 = rest.local[rd].0 + Vec3::new(-1.30, 0.56, 0.1406);
        pose.local[rd].1 = q;

        let stripped = strip_root_xy_for_model(&mut pose, &rest, &model).unwrap();
        assert!((stripped.x + 1.30).abs() < 1e-5);
        assert!((stripped.y - 0.56).abs() < 1e-5);
        assert_eq!(stripped.z, 0.0);

        // Visual XY returned to rest (no double-translation!), vertical Z hop & rotation preserved!
        assert!((pose.local[rd].0.x - rest.local[rd].0.x).abs() < 1e-6);
        assert!((pose.local[rd].0.y - rest.local[rd].0.y).abs() < 1e-6);
        assert!((pose.local[rd].0.z - (rest.local[rd].0.z + 0.1406)).abs() < 1e-5);
        assert!(pose.local[rd].1.angle_between(q) < 1e-6);
    }

    #[test]
    fn stateful_pose_graph_extractor_tracks_crossfade_and_sloped_walkmesh_height() {
        let mut model = test_humanoid_model();
        model.animations.push(make_root_anim("rk_juyo_l1", 1.0, &[(0.0, [0.0, 0.0, 0.0]), (1.0, [0.0, 1.0, 0.0])]));
        model.animations.push(make_root_anim("rk_evade_r", 1.0, &[(0.0, [0.0, 0.0, 0.0]), (1.0, [1.0, 0.0, 0.0])]));
        let cat = ClipMetadataCatalog::from_model(&model);

        let mut graph = PoseGraph::new(&model);
        let mut ext = RootMotionExtractor::new();
        graph.play(LayerSlot::FullAction, "rk_juyo_l1", 0.0, false);
        graph.step(0.2);
        let d1 = ext.extract_from_pose_graph_layer(&graph, LayerSlot::FullAction, &cat, 0.0, 1.0);
        assert!((d1.world.y - 0.2).abs() < 1e-4);

        // Start 40ms crossfade into rk_evade_r and step 20ms (alpha = 0.5):
        // incoming contributes 0.5 * (+0.02 X), outgoing contributes 0.5 * (+0.02 Y).
        graph.play(LayerSlot::FullAction, "rk_evade_r", 0.04, false);
        graph.step(0.02);
        let d2 = ext.extract_from_pose_graph_layer(&graph, LayerSlot::FullAction, &cat, 0.0, 1.0);
        assert!((d2.world.x - 0.01).abs() < 1e-4, "expected blended +0.01 X, got {:?}", d2.world);
        assert!((d2.world.y - 0.01).abs() < 1e-4, "expected blended +0.01 Y, got {:?}", d2.world);

        // Sloped ramp walkmesh (z rises linearly from 0 at y=0 to 2 at y=4) projects ground Z cleanly!
        let ramp = TriWalkmeshClamp::from_walkable_triangles(&[
            [Vec3::new(-2.0, 0.0, 0.0), Vec3::new(2.0, 0.0, 0.0), Vec3::new(2.0, 4.0, 2.0)],
            [Vec3::new(-2.0, 0.0, 0.0), Vec3::new(2.0, 4.0, 2.0), Vec3::new(-2.0, 4.0, 2.0)],
        ]);
        let res = ramp.clamp_move(Vec3::new(0.0, 1.0, 0.5), Vec3::new(0.0, 1.0, 0.0), 0.3);
        assert!(!res.hit_wall);
        assert!((res.position.y - 2.0).abs() < 1e-4);
        assert!((res.position.z - 1.0).abs() < 1e-4, "ramp Z must interpolate to 1.0, got {}", res.position.z);
    }
}
