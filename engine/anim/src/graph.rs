//! 5-layer skeleton [`PoseGraph`] with true dual-clip rest-pose crossfades, per-layer
//! [`BoneMask`] isolation, additive flinch/recoil blending, and procedural head-turn/viseme
//! overlays.
//!
//! Fixes three structural limitations of vanilla `Scene::update`:
//! 1. **Rest-pose initialization (fixes B11)**: every clip evaluates cleanly on top of `rest`
//! and crossfades via dual-clip evaluation (`outgoing -> incoming`), so unkeyed bones never
//! freeze permanently in an earlier clip's pose.
//! 2. **5 explicit layers (fixes B10)**:
//! - `0` [`LayerSlot::BaseLocomotion`]: idle, form stances (`g2r2..g2r7`), walk/run/strafe
//! - `1` [`LayerSlot::FullAction`]: combo swings, dodges, flips, knockdowns, counters
//! - `2` [`LayerSlot::UpperBody`]: moving guard, Force cast, quick-draw (`torso_g` mask)
//! - `3` [`LayerSlot::AdditiveReact`]: non-interrupting flinch / blade recoil (additive delta)
//! - `4` [`LayerSlot::Procedural`]: `hturn_g` look-at + `"talk"` lip-sync viseme + overrides
//! 3. **Compiled [`ClipBinding`] cache (fixes B12 & B13)**: bone indices and cumulative
//! supermodel `animation_scale` are compiled once per clip instead of scanning node names
//! linearly every frame.

use std::collections::HashMap;
use std::rc::Rc;

use glam::{Quat, Vec3};
use tsl_formats::mdl::{Animation, Model};

use crate::manifest::plain_chain_animation_scales;
use crate::mask::{BoneMask, MaskPreset};
use crate::pose::{AnimPose, ClipBinding};

/// The 5 ordered evaluation layers of [`PoseGraph`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum LayerSlot {
    /// Base locomotion / idle / lightsaber form stance.
    BaseLocomotion = 0,
    /// Full-body combat action (combo attacks, evades, knockdowns, paired counters).
    FullAction = 1,
    /// Upper-body masked overlay (moving guard, Force cast, weapon draw on `torso_g`).
    UpperBody = 2,
    /// Additive hit flinch / blade recoil / guard impact (`sample(t) - sample(0)`).
    AdditiveReact = 3,
    /// Procedural post-pass (`hturn_g` head-turn, lip-sync `"talk"` viseme, direct overrides).
    Procedural = 4,
}

/// How a clip layer combines with the accumulated pose below it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlendMode {
    /// Lerp positions/scales and slerp rotations toward the layer's pose.
    Override,
    /// Apply `(sample(t) - sample(0.0))` additively onto the pose below.
    Additive,
}

/// Active playback cursor for one clip inside a layer.
#[derive(Clone, Debug, PartialEq)]
pub struct ClipPlayback {
    pub clip_name: String,
    pub time: f32,
    pub rate: f32,
    pub looping: bool,
    /// When true, planar XY translation on `rootdummy` is stripped (keeping Z hop/bob).
    pub strip_root_xy: bool,
}

impl ClipPlayback {
    pub fn new(clip_name: impl Into<String>, looping: bool) -> Self {
        Self {
            clip_name: clip_name.into().to_ascii_lowercase(),
            time: 0.0,
            rate: 1.0,
            looping,
            strip_root_xy: false,
        }
    }

    pub fn with_rate(mut self, rate: f32) -> Self {
        self.rate = rate;
        self
    }

    pub fn with_strip_root_xy(mut self, strip: bool) -> Self {
        self.strip_root_xy = strip;
        self
    }

    fn sample_time(&self, clip_length: f32) -> f32 {
        if clip_length <= 0.0 {
            return 0.0;
        }
        if self.looping {
            self.time.rem_euclid(clip_length)
        } else {
            self.time.clamp(0.0, clip_length)
        }
    }
}

/// Smooth cubic Hermite interpolation (`3u^2 - 2u^3`) clamped to `0.0..=1.0`.
///
/// Guarantees zero velocity derivative at both endpoints (`u = 0` and `u = 1`).
#[inline]
pub fn smoothstep(u: f32) -> f32 {
    let t = u.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Ken Perlin's C² quintic smootherstep (`6t^5 - 15t^4 + 10t^3`) clamped to `0.0..=1.0`.
///
/// Guarantees BOTH zero velocity derivative AND zero acceleration derivative at both endpoints
/// (`u = 0` and `u = 1`) so clip crossfades and layer weight fades have silky ease-in/out with
/// zero abrupt velocity snaps.
#[inline]
pub fn smootherstep(u: f32) -> f32 {
    let t = u.clamp(0.0, 1.0);
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// Runtime state of one clip-driven layer (slots 0..=3).
#[derive(Clone, Debug)]
pub struct LayerState {
    pub incoming: Option<ClipPlayback>,
    pub outgoing: Option<ClipPlayback>,
    pub crossfade_elapsed: f32,
    pub crossfade_duration: f32,
    pub weight: f32,
    pub target_weight: f32,
    pub weight_fade_rate: f32,
    pub blend_mode: BlendMode,
    pub mask: BoneMask,
}

impl LayerState {
    fn new(mask: BoneMask, blend_mode: BlendMode, initial_weight: f32) -> Self {
        Self {
            incoming: None,
            outgoing: None,
            crossfade_elapsed: 0.0,
            crossfade_duration: 0.0,
            weight: initial_weight,
            target_weight: initial_weight,
            weight_fade_rate: 0.0,
            blend_mode,
            mask,
        }
    }

    /// Starts playing `playback`, smoothly crossfading from the previously active clip over
    /// `transition_s` seconds (e.g. `0.040` for buffered combo chains, `0.250` for form stances).
    pub fn play(&mut self, playback: ClipPlayback, transition_s: f32) {
        let transition_s = transition_s.max(0.0);
        if transition_s > 0.0 && self.incoming.is_some() {
            self.outgoing = self.incoming.take();
            self.crossfade_elapsed = 0.0;
            self.crossfade_duration = transition_s;
        } else {
            self.outgoing = None;
            self.crossfade_elapsed = 0.0;
            self.crossfade_duration = 0.0;
        }
        self.incoming = Some(playback);
        if self.weight < 1.0 {
            self.target_weight = 1.0;
            if transition_s > 0.0 {
                self.weight_fade_rate = 1.0 / transition_s;
            } else {
                self.weight = 1.0;
                self.weight_fade_rate = 0.0;
            }
        } else {
            self.target_weight = 1.0;
            self.weight_fade_rate = 0.0;
        }
    }

    /// Fades this layer out to weight `0.0` over `fade_out_s` seconds, clearing its clips on completion.
    pub fn stop(&mut self, fade_out_s: f32) {
        self.target_weight = 0.0;
        if fade_out_s <= 0.0 {
            self.weight = 0.0;
            self.weight_fade_rate = 0.0;
            self.incoming = None;
            self.outgoing = None;
        } else {
            self.weight_fade_rate = 1.0 / fade_out_s;
        }
    }

    /// Advances playback clocks, crossfade alpha, and layer fade-in/out by `dt` seconds.
    pub fn step(&mut self, dt: f32) {
        if dt <= 0.0 {
            return;
        }
        if let Some(inc) = &mut self.incoming {
            inc.time += dt * inc.rate;
        }
        if let Some(out) = &mut self.outgoing {
            out.time += dt * out.rate;
            self.crossfade_elapsed += dt;
            if self.crossfade_duration <= 0.0 || self.crossfade_elapsed >= self.crossfade_duration {
                self.outgoing = None;
                self.crossfade_elapsed = 0.0;
                self.crossfade_duration = 0.0;
            }
        }
        if self.weight_fade_rate > 0.0 {
            let delta = dt * self.weight_fade_rate;
            if self.weight < self.target_weight {
                self.weight = (self.weight + delta).min(self.target_weight);
            } else if self.weight > self.target_weight {
                self.weight = (self.weight - delta).max(self.target_weight);
            }
            if (self.weight - self.target_weight).abs() <= 1e-6 {
                self.weight = self.target_weight;
                self.weight_fade_rate = 0.0;
                if self.weight <= 0.0 {
                    self.incoming = None;
                    self.outgoing = None;
                }
            }
        }
    }

    /// Current C² smootherstep crossfade progress `0.0..=1.0` from `outgoing` to `incoming`.
    pub fn crossfade_alpha(&self) -> f32 {
        if self.outgoing.is_none() || self.crossfade_duration <= 0.0 {
            1.0
        } else {
            smootherstep(self.crossfade_elapsed / self.crossfade_duration)
        }
    }

    /// Current C² smootherstep layer blend weight `0.0..=1.0` (eliminates velocity/accel pops on fade-in/out).
    pub fn effective_weight(&self) -> f32 {
        if self.weight <= 0.0 {
            0.0
        } else if self.weight >= 1.0 {
            1.0
        } else {
            smootherstep(self.weight)
        }
    }
}

/// Slot 4 procedural overrides (head-turn look-at, lip-sync viseme, and direct bone tweaks).
#[derive(Clone, Debug, Default)]
pub struct ProceduralOverlay {
    /// Local rotation override applied to `hturn_g` (look-at).
    pub head_turn: Option<Quat>,
    /// Lip-sync viseme clip name (typically `"talk"`) and normalized fraction `0.0..=1.0`.
    pub viseme: Option<(String, f32)>,
    /// Optional direct per-bone local overrides `(skel_node, pos_override, ori_override)`.
    pub bone_overrides: Vec<(usize, Option<Vec3>, Option<Quat>)>,
}

/// 5-layer skeleton pose evaluator with cached [`ClipBinding`]s and scratch pose buffers.
#[derive(Clone, Debug)]
pub struct PoseGraph {
    rest: AnimPose,
    layers: [LayerState; 4],
    pub procedural: ProceduralOverlay,
    bindings: HashMap<String, ClipBinding>,
    hturn_node: Option<usize>,
    scratch_a: AnimPose,
    scratch_b: AnimPose,
    scratch_ref: AnimPose,
}

impl PoseGraph {
    /// Builds a [`PoseGraph`] initialized for `skeleton` with default KOTOR II humanoid masks:
    /// - Slot 0 (`BaseLocomotion`): `FullBody`, `Override`, weight `1.0`
    /// - Slot 1 (`FullAction`): `FullBody`, `Override`, weight `0.0` (fades in on `play`)
    /// - Slot 2 (`UpperBody`): `UpperBody` (`torso_g` subtree), `Override`, weight `0.0`
    /// - Slot 3 (`AdditiveReact`): `UpperBody`, `Additive`, weight `0.0`
    pub fn new(skeleton: &Model) -> Self {
        let rest = AnimPose::rest(skeleton);
        let full = BoneMask::from_preset(skeleton, MaskPreset::FullBody);
        let upper = BoneMask::from_preset(skeleton, MaskPreset::UpperBody);
        let hturn_node = skeleton.find("hturn_g");
        let scratch_a = rest.clone();
        let scratch_b = rest.clone();
        let scratch_ref = rest.clone();
        Self {
            rest,
            layers: [
                LayerState::new(full.clone(), BlendMode::Override, 1.0),
                LayerState::new(full, BlendMode::Override, 0.0),
                LayerState::new(upper.clone(), BlendMode::Override, 0.0),
                LayerState::new(upper, BlendMode::Additive, 0.0),
            ],
            procedural: ProceduralOverlay::default(),
            bindings: HashMap::new(),
            hturn_node,
            scratch_a,
            scratch_b,
            scratch_ref,
        }
    }

    pub fn rest_pose(&self) -> &AnimPose {
        &self.rest
    }

    /// Number of compiled [`ClipBinding`] entries currently cached (avoids string scans).
    pub fn cached_binding_count(&self) -> usize {
        self.bindings.len()
    }

    /// Clears cached bindings (call if the underlying supermodel chain is hot-reloaded).
    pub fn invalidate_bindings(&mut self) {
        self.bindings.clear();
    }

    /// Mutable access to one of the four clip layers (`BaseLocomotion`..`AdditiveReact`).
    pub fn layer(&self, slot: LayerSlot) -> Option<&LayerState> {
        self.layers.get(slot as usize)
    }

    /// Mutable access to one of the four clip layers (`BaseLocomotion`..`AdditiveReact`).
    pub fn layer_mut(&mut self, slot: LayerSlot) -> Option<&mut LayerState> {
        self.layers.get_mut(slot as usize)
    }

    /// Plays `clip_name` on `slot`, crossfading over `transition_s` seconds.
    pub fn play(&mut self, slot: LayerSlot, clip_name: impl Into<String>, transition_s: f32, looping: bool) {
        if let Some(layer) = self.layer_mut(slot) {
            layer.play(ClipPlayback::new(clip_name, looping), transition_s);
        }
    }

    /// Plays a fully configured [`ClipPlayback`] on `slot` with optional mask / blend mode update.
    pub fn play_with_options(
        &mut self,
        slot: LayerSlot,
        playback: ClipPlayback,
        transition_s: f32,
        mask: Option<BoneMask>,
        blend_mode: Option<BlendMode>,
    ) {
        if let Some(layer) = self.layer_mut(slot) {
            if let Some(m) = mask {
                layer.mask = m;
            }
            if let Some(mode) = blend_mode {
                layer.blend_mode = mode;
            }
            layer.play(playback, transition_s);
        }
    }

    /// Stops `slot`, fading its weight smoothly to `0.0` over `fade_out_s`.
    pub fn stop(&mut self, slot: LayerSlot, fade_out_s: f32) {
        if let Some(layer) = self.layer_mut(slot) {
            layer.stop(fade_out_s);
        }
    }

    pub fn set_layer_mask(&mut self, slot: LayerSlot, mask: BoneMask) {
        if let Some(layer) = self.layer_mut(slot) {
            layer.mask = mask;
        }
    }

    pub fn set_layer_weight(&mut self, slot: LayerSlot, weight: f32) {
        if let Some(layer) = self.layer_mut(slot) {
            let w = weight.clamp(0.0, 1.0);
            layer.weight = w;
            layer.target_weight = w;
            layer.weight_fade_rate = 0.0;
        }
    }

    pub fn set_head_turn(&mut self, q: Option<Quat>) {
        self.procedural.head_turn = q;
    }

    pub fn set_viseme(&mut self, viseme: Option<(String, f32)>) {
        self.procedural.viseme = viseme;
    }

    /// Advances all 4 clip layers by `dt` seconds.
    pub fn step(&mut self, dt: f32) {
        for layer in &mut self.layers {
            layer.step(dt);
        }
    }

    /// Evaluates all 5 layers against `skeleton` and `chain` (`&[&Model]`, nearest-first),
    /// using cumulative `animation_scale` computed along `chain`.
    pub fn evaluate(&mut self, skeleton: &Model, chain: &[&Model]) -> AnimPose {
        let scales = plain_chain_animation_scales(chain);
        self.evaluate_with_scales(skeleton, chain, &scales)
    }

    /// Convenience wrapper for `Rc<Model>` supermodel chains (as returned by `Resources::model_chain`).
    pub fn evaluate_rc(&mut self, skeleton: &Model, chain: &[Rc<Model>], chain_scales: Option<&[f32]>) -> AnimPose {
        let refs: Vec<&Model> = chain.iter().map(Rc::as_ref).collect();
        match chain_scales {
            Some(scales) => self.evaluate_with_scales(skeleton, &refs, scales),
            None => self.evaluate(skeleton, &refs),
        }
    }

    /// Evaluates all 5 layers with explicit per-chain-slot `animation_scale` multipliers.
    pub fn evaluate_with_scales(&mut self, skeleton: &Model, chain: &[&Model], scales: &[f32]) -> AnimPose {
        let mut final_pose = self.rest.clone();

        for slot_idx in 0..self.layers.len() {
            let weight = self.layers[slot_idx].effective_weight();
            if weight <= 0.0 {
                continue;
            }
            let Some(incoming) = self.layers[slot_idx].incoming.clone() else {
                continue;
            };
            let outgoing = self.layers[slot_idx].outgoing.clone();
            let alpha = self.layers[slot_idx].crossfade_alpha();
            let blend_mode = self.layers[slot_idx].blend_mode;
            let mask = self.layers[slot_idx].mask.clone();

            match blend_mode {
                BlendMode::Override => {
                    let has_inc = self.sample_playback_into(skeleton, chain, scales, &incoming, SampleTarget::A);
                    if !has_inc {
                        continue;
                    }
                    if let Some(out_pb) = &outgoing
                        && alpha < 1.0
                        && self.sample_playback_into(skeleton, chain, scales, out_pb, SampleTarget::B)
                    {
                        // True dual-clip crossfade: outgoing (from rest) -> incoming (from rest).
                        self.scratch_b.blend_to(&self.scratch_a, alpha);
                        if slot_idx == 0 && weight >= 1.0 {
                            final_pose.reset_to(&self.scratch_b);
                        } else {
                            final_pose.blend_masked(&self.scratch_b, &mask, weight);
                        }
                    } else if slot_idx == 0 && weight >= 1.0 {
                        final_pose.reset_to(&self.scratch_a);
                    } else {
                        final_pose.blend_masked(&self.scratch_a, &mask, weight);
                    }
                }
                BlendMode::Additive => {
                    let Some((anim, scale)) = find_clip_with_scale(chain, scales, &incoming.clip_name) else {
                        continue;
                    };
                    let binding = self.binding_for(skeleton, anim, scale).clone();
                    let t = incoming.sample_time(anim.length);
                    binding.evaluate_from_rest(&self.rest, anim, t, incoming.strip_root_xy, &mut self.scratch_a);
                    binding.evaluate_from_rest(&self.rest, anim, 0.0, incoming.strip_root_xy, &mut self.scratch_ref);
                    final_pose.apply_additive_masked(&self.scratch_a, &self.scratch_ref, &mask, weight);
                }
            }
        }

        // Layer 4: Procedural post-pass (head-turn look-at, viseme clip, direct bone overrides).
        if let (Some(hturn), Some(q)) = (self.hturn_node, self.procedural.head_turn)
            && hturn < final_pose.local.len()
        {
            final_pose.local[hturn].1 = q.normalize();
        }
        if let Some((clip_name, frac)) = self.procedural.viseme.clone()
            && let Some((anim, scale)) = find_clip_with_scale(chain, scales, &clip_name)
            && anim.length > 0.0
        {
            let binding = self.binding_for(skeleton, anim, scale).clone();
            let t = (frac * anim.length).clamp(0.0, anim.length);
            binding.apply_into(&self.rest, anim, t, false, &mut final_pose);
        }
        for &(node_idx, pos, ori) in &self.procedural.bone_overrides {
            if node_idx < final_pose.local.len() {
                if let Some(p) = pos {
                    final_pose.local[node_idx].0 = p;
                }
                if let Some(q) = ori {
                    final_pose.local[node_idx].1 = q.normalize();
                }
            }
        }

        final_pose
    }

    fn sample_playback_into(
        &mut self,
        skeleton: &Model,
        chain: &[&Model],
        scales: &[f32],
        pb: &ClipPlayback,
        target: SampleTarget,
    ) -> bool {
        let Some((anim, scale)) = find_clip_with_scale(chain, scales, &pb.clip_name) else {
            return false;
        };
        let binding = self.binding_for(skeleton, anim, scale).clone();
        let t = pb.sample_time(anim.length);
        let out = match target {
            SampleTarget::A => &mut self.scratch_a,
            SampleTarget::B => &mut self.scratch_b,
        };
        binding.evaluate_from_rest(&self.rest, anim, t, pb.strip_root_xy, out);
        true
    }

    fn binding_for(&mut self, skeleton: &Model, anim: &Animation, scale: f32) -> &ClipBinding {
        let key = anim.name.to_ascii_lowercase();
        let entry = self.bindings.entry(key).or_insert_with(|| ClipBinding::compile(skeleton, anim, scale));
        if (entry.animation_scale - scale).abs() > 1e-6 {
            entry.animation_scale = if scale > 0.0 { scale } else { 1.0 };
        }
        entry
    }
}

#[derive(Clone, Copy)]
enum SampleTarget {
    A,
    B,
}

fn find_clip_with_scale<'a>(chain: &[&'a Model], scales: &[f32], name: &str) -> Option<(&'a Animation, f32)> {
    for (idx, model) in chain.iter().enumerate() {
        if let Some(anim) = model.animations.iter().find(|a| a.name.eq_ignore_ascii_case(name)) {
            let scale = scales.get(idx).copied().unwrap_or(1.0);
            return Some((anim, scale));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mask::tests::test_humanoid_model;
    use tsl_formats::mdl::{Controller, Game, NODE_HEADER, Node, Part};

    fn rot_node(name: &str, q0: Quat, q1: Quat, len: f32) -> Node {
        Node {
            flags: NODE_HEADER,
            supernode: 0,
            name_index: 0,
            name: name.into(),
            parent: None,
            children: Vec::new(),
            position: [0.0; 3],
            orientation: [1.0, 0.0, 0.0, 0.0],
            controllers: vec![Controller {
                kind: Controller::ORIENTATION,
                target: 0x1c,
                columns: 4,
                times: vec![0.0, len],
                values: vec![q0.x, q0.y, q0.z, q0.w, q1.x, q1.y, q1.z, q1.w],
                packed_words: Vec::new(),
            }],
            part: Part::None,
        }
    }

    fn clip(name: &str, len: f32, nodes: Vec<Node>) -> Animation {
        Animation {
            function_pointers: Game::KOTOR2_ANIMATION,
            name: name.into(),
            length: len,
            transition: 0.2,
            root: "s_female02".into(),
            node_count: nodes.len() as u32,
            events: Vec::new(),
            nodes,
        }
    }

    #[test]
    fn rest_pose_crossfade_fixes_unkeyed_bone_drift() {
        let mut model = test_humanoid_model();
        let q90 = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let q45 = Quat::from_rotation_x(std::f32::consts::FRAC_PI_4);
        // Clip A keys rhand (90 deg Z) and rthigh_g (identity).
        // Clip B keys ONLY rthigh_g (45 deg X) and does NOT key rhand!
        model.animations.push(clip("clip_a", 1.0, vec![rot_node("rhand", q90, q90, 1.0)]));
        model.animations.push(clip("clip_b", 1.0, vec![rot_node("rthigh_g", q45, q45, 1.0)]));

        let mut graph = PoseGraph::new(&model);
        let rhand = model.find("rhand").unwrap();
        let rthigh = model.find("rthigh_g").unwrap();

        graph.play(LayerSlot::BaseLocomotion, "clip_a", 0.0, true);
        let p0 = graph.evaluate(&model, &[&model]);
        assert!(p0.local[rhand].1.angle_between(q90) < 1e-4);

        // Crossfade to clip_b over 0.2s: halfway through, rhand is at 45 deg Z; at completion,
        // unkeyed rhand returns cleanly to rest (IDENTITY) instead of freezing at 90 deg!
        graph.play(LayerSlot::BaseLocomotion, "clip_b", 0.2, true);
        graph.step(0.1);
        let mid = graph.evaluate(&model, &[&model]);
        assert!((mid.local[rhand].1.angle_between(Quat::IDENTITY) - std::f32::consts::FRAC_PI_4).abs() < 1e-3);
        assert!((mid.local[rthigh].1.angle_between(Quat::IDENTITY) - std::f32::consts::FRAC_PI_8).abs() < 1e-3);

        graph.step(0.15);
        let done = graph.evaluate(&model, &[&model]);
        assert!(done.local[rhand].1.angle_between(Quat::IDENTITY) < 1e-4, "unkeyed bone must return to rest");
        assert!(done.local[rthigh].1.angle_between(q45) < 1e-4);
        // Bindings were compiled and cached once per clip.
        assert_eq!(graph.cached_binding_count(), 2);
    }

    #[test]
    fn upper_body_layer_and_additive_flinch_and_head_turn_compose_cleanly() {
        let mut model = test_humanoid_model();
        let q_leg = Quat::from_rotation_x(0.5);
        let q_guard = Quat::from_rotation_y(0.6);
        let q_flinch = Quat::from_rotation_x(-0.4);
        let q_look = Quat::from_rotation_z(0.35);

        model.animations.push(clip(
            "run_cycle",
            1.0,
            vec![rot_node("rthigh_g", q_leg, q_leg, 1.0), rot_node("rhand", Quat::IDENTITY, Quat::IDENTITY, 1.0)],
        ));
        // Upper-body guard tries to zero legs too, but UpperBody mask must keep legs untouched!
        model.animations.push(clip(
            "guard_upper",
            1.0,
            vec![rot_node("rthigh_g", Quat::IDENTITY, Quat::IDENTITY, 1.0), rot_node("rhand", q_guard, q_guard, 1.0)],
        ));
        // Additive flinch ramps torso_g from identity at t=0 to q_flinch at t=0.5.
        model.animations.push(clip("flinch_add", 0.5, vec![rot_node("torso_g", Quat::IDENTITY, q_flinch, 0.5)]));

        let mut graph = PoseGraph::new(&model);
        graph.play(LayerSlot::BaseLocomotion, "run_cycle", 0.0, true);
        graph.play(LayerSlot::UpperBody, "guard_upper", 0.0, true);
        graph.play(LayerSlot::AdditiveReact, "flinch_add", 0.0, false);
        graph.set_head_turn(Some(q_look));
        graph.step(0.5);

        let pose = graph.evaluate(&model, &[&model]);
        let rthigh = model.find("rthigh_g").unwrap();
        let rhand = model.find("rhand").unwrap();
        let torso = model.find("torso_g").unwrap();
        let hturn = model.find("hturn_g").unwrap();

        // Lower body preserves run_cycle!
        assert!(pose.local[rthigh].1.angle_between(q_leg) < 1e-4);
        // Upper body plays guard_upper!
        assert!(pose.local[rhand].1.angle_between(q_guard) < 1e-4);
        // Additive flinch layered onto torso_g!
        assert!(pose.local[torso].1.angle_between(q_flinch) < 1e-4);
        // Procedural Layer 4 overrides hturn_g!
        assert!(pose.local[hturn].1.angle_between(q_look) < 1e-4);
    }

    #[test]
    fn smoothstep_crossfade_and_layer_weight_ease_without_linear_pops() {
        let mut model = test_humanoid_model();
        let q90 = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        model.animations.push(clip("stance", 1.0, vec![rot_node("rhand", Quat::IDENTITY, Quat::IDENTITY, 1.0)]));
        model.animations.push(clip("slash", 1.0, vec![rot_node("rhand", q90, q90, 1.0)]));

        let mut graph = PoseGraph::new(&model);
        let rhand = model.find("rhand").unwrap();

        // Crossfade on BaseLocomotion over 0.4s: at u = 0.25, C² smootherstep = 0.103515625 (silkier ease-in than cubic/linear!).
        let q1_expected = smootherstep(0.25);
        assert!((q1_expected - 0.103515625).abs() < 1e-6);
        graph.play(LayerSlot::BaseLocomotion, "stance", 0.0, true);
        graph.play(LayerSlot::BaseLocomotion, "slash", 0.4, true);
        graph.step(0.1);
        let alpha_q1 = graph.layer(LayerSlot::BaseLocomotion).unwrap().crossfade_alpha();
        assert!((alpha_q1 - q1_expected).abs() < 1e-5, "u=0.25 smootherstep expected {q1_expected}, got {alpha_q1}");
        let p_q1 = graph.evaluate(&model, &[&model]);
        assert!(
            (p_q1.local[rhand].1.angle_between(Quat::IDENTITY) - std::f32::consts::FRAC_PI_2 * q1_expected).abs() < 1e-3
        );

        // At u = 0.75, C² smootherstep = 0.896484375 (silky ease-out before completion!).
        let q3_expected = smootherstep(0.75);
        assert!((q3_expected - 0.896484375).abs() < 1e-6);
        graph.step(0.2);
        let alpha_q3 = graph.layer(LayerSlot::BaseLocomotion).unwrap().crossfade_alpha();
        assert!((alpha_q3 - q3_expected).abs() < 1e-5, "u=0.75 smootherstep expected {q3_expected}, got {alpha_q3}");

        // Layer weight fade-in on FullAction over 0.4s also follows C² smootherstep S-curve!
        graph.play(LayerSlot::BaseLocomotion, "stance", 0.0, true);
        graph.play(LayerSlot::FullAction, "slash", 0.4, false);
        graph.step(0.1); // raw weight = 0.25 -> effective_weight = 0.103515625
        let eff_w = graph.layer(LayerSlot::FullAction).unwrap().effective_weight();
        assert!((eff_w - q1_expected).abs() < 1e-5, "layer fade-in expected {q1_expected}, got {eff_w}");
        let p_layer = graph.evaluate(&model, &[&model]);
        assert!(
            (p_layer.local[rhand].1.angle_between(Quat::IDENTITY) - std::f32::consts::FRAC_PI_2 * q1_expected).abs() < 1e-3
        );
    }

    #[test]
    fn c2_smootherstep_curve_is_monotonic_with_zero_endpoint_slopes() {
        assert_eq!(smootherstep(-0.5), 0.0);
        assert_eq!(smootherstep(0.0), 0.0);
        assert!((smootherstep(0.5) - 0.5).abs() < 1e-6);
        assert_eq!(smootherstep(1.0), 1.0);
        assert_eq!(smootherstep(1.5), 1.0);

        // Strictly monotonic across [0, 1] and symmetric: f(1 - u) = 1 - f(u).
        let mut prev = -1.0f32;
        for i in 0..=100 {
            let u = i as f32 / 100.0;
            let v = smootherstep(u);
            assert!(v >= prev, "smootherstep must be monotonic at u={u}: {v} < {prev}");
            assert!((v + smootherstep(1.0 - u) - 1.0).abs() < 1e-5, "symmetry broken at u={u}");
            prev = v;
        }

        // First derivative (velocity) approaches 0 at both endpoints (10*eps^2 = 1e-3 vs linear 1.0, cubic 0.03)!
        let eps = 1e-2f32;
        let slope_start = (smootherstep(eps) - smootherstep(0.0)) / eps;
        let slope_end = (smootherstep(1.0) - smootherstep(1.0 - eps)) / eps;
        assert!(slope_start.abs() < 2e-3, "endpoint slope at 0 must be ~0, got {slope_start}");
        assert!(slope_end.abs() < 2e-3, "endpoint slope at 1 must be ~0, got {slope_end}");
        // Verify C² curvature is dramatically flatter near endpoints than cubic smoothstep!
        assert!(smootherstep(0.05) < smoothstep(0.05) * 0.25);
        assert!((1.0 - smootherstep(0.95)) < (1.0 - smoothstep(0.95)) * 0.25);
    }
}
