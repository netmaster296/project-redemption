//! Animated material controllers: selfillumcolor (100) and alpha (132) keyed in an animation, as
//! Gob::Animate applies them to a model's parts.
//!
//! The game:
//! - So with several channels keying one node (151HAR02's Aniamted_lights in animloop1 and
//! animloop2), the channel applied last wins where it keys the node at all, and a channel that
//! does not key it leaves the field as the others left it. PlayAnimation
//! inserts a new channel played with flag 8 at the front of the array (after any with flag
//! 0x200), so LoadArea's animloop1, 2, 3 (flag 8) end up as [3, 2, 1] and are applied 1, 2, 3:
//! the highest-numbered animloop that keys a node decides its value.
//! - A part with no Gob (a static room part, a room model without the "<model>a" node) is never
//! animated: its fields keep the node's first keys.
//!
//! redemption keeps the item's `material.self_illum` and `material.alpha` as the part's fields:
//! they start at the node's static values (scene.rs `material`), and each `Scene::update` moves
//! them by the instance's playing animations the same way. An instance's animations are the one
//! base set at `Instance::weight` and the overlay at its own weight, as its pose is blended.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use glam::Vec3;
use tsl_formats::mdl::{Animation, Controller};

use crate::anim;
use crate::area::ObjectKind;
use crate::scene::{Scene, channel_time};

pub const SELF_ILLUM: u32 = 100;
pub const ALPHA: u32 = 132;

/// The items whose materials can animate, and for each instance the lower-cased names of the
/// nodes any of its models' animations key a material controller on.
#[derive(Default)]
pub struct MaterialAnims {
    /// Items looked at so far (items are only ever added at the end).
    seen: usize,
    /// Items with a material controller somewhere in their instance's animations:
    /// `(item_index, rest_self_illum, rest_alpha)`.
    pub entries: Vec<(usize, Vec3, f32)>,
    keyed: HashMap<usize, Rc<HashSet<String>>>,
}

/// `field = (1 - w) * field + w * key`.
pub fn blend(field: f32, key: f32, w: f32) -> f32 {
    (1.0 - w) * field + w * key
}

/// A material controller's value at `t`: [`anim::sample`] for linear keys, and for Bezier keys
/// (column byte & 0xf0 == 0x10) what the key readers compute.
///
/// A key is `[value, in tangent, out tangent]` (so 9 floats for a vector, 3 for a float). The
/// reader finds the first key after `t` (the index of the first key whose time is
/// greater than `t`, and the fraction `f = (t - time[k]) / (time[k+1] - time[k])` of the segment
/// before it); before the first key and after the last it returns that key's value.
/// - A vector evaluates the Bezier from `P0` = value of key k
/// `P1` = value of key k+1, through `P0 + out(k)` and `P1 + in(k+1)` (it reads them at +6 and
/// +12 floats from key k) with, the vector form of.
/// - A float calls with a = float 0 of key k, b = float 2, c = the sum
/// of floats 0 and 3, d = float 2 + float 4, which is not the same wiring (the end point is key k's
/// out-tangent slot and the control points use key k+1's value): this is what the engine does, so
/// it is copied as it is (no float Bezier alpha is keyed in the rooms of the install).
pub fn sample_key(c: &Controller, t: f32, width: usize) -> Option<Vec<f32>> {
    anim::sample(c, t, width)
}

/// The Bezier half of the key readers (see [`sample_key`]) for a controller whose column byte
/// has 0x10 set and whose value width (`columns & 0xf`) is `width`, 1 or 3
/// . runs every controller of every animated node through these two
/// (width 1 and 3) or the orientation reader (2 and 4), so this applies to positions (8), scales
/// (36), light colours, radii and multipliers (76, 88, 140) and emitter keys as much as to the
/// material's; `anim::sample` sends them here.
pub fn bezier(c: &Controller, t: f32, width: usize) -> Option<Vec<f32>> {
    if c.keys() == 0 {
        return None;
    }
    let last = c.keys() - 1;
    let after = c.times.iter().take_while(|&&k| t >= k).count();
    let value = |i: usize| -> Vec<f32> { c.key(i).iter().take(width).copied().collect() };
    if after == 0 {
        return Some(value(0));
    }
    if after > last {
        return Some(value(last));
    }
    let k = after - 1;
    let (t0, t1) = (c.times[k], c.times[k + 1]);
    let f = if t1 > t0 { (t - t0) / (t1 - t0) } else { 0.0 };
    let (key, next) = (c.key(k), c.key(k + 1));
    if width == 1 {
        // The float reader's wiring, floats read flat from key k: +0, +2, +3 (key k+1's value)
        // and +4 (its in tangent).
        let (f0, f2, f3, f4) = (key[0], key[2], next[0], next[1]);
        return Some(vec![crate::aur_math::bezier(f0, f2, f0 + f3, f2 + f4, f)]);
    }
    // the vector form (its products stored before they are summed).
    let p0 = [key[0], key[1], key[2]];
    let p1 = [next[0], next[1], next[2]];
    let c0 = [0, 1, 2].map(|j| p0[j] + key[6 + j]);
    let c1 = [0, 1, 2].map(|j| p1[j] + next[3 + j]);
    Some(crate::aur_math::bezier_vector(p0, p1, c0, c1, f).to_vec())
}

/// One animation's keys for a node at `t`: the self-illumination colour and the alpha, each
/// only when the animation keys that controller on the node. Scans all matching nodes so
/// models with duplicate node names (e.g., `v_mngas`'s two `Sphere02` nodes) still find the
/// keyed material controllers.
pub fn keys(animation: &Animation, node: &str, t: f32) -> (Option<Vec3>, Option<f32>) {
    let mut colour = None;
    let mut alpha = None;
    for n in animation.nodes.iter().filter(|n| n.name.eq_ignore_ascii_case(node)) {
        if let Some(c) = n
            .controller(SELF_ILLUM)
            .and_then(|c| sample_key(c, t, 3))
            .filter(|v| v.len() == 3)
            .map(|v| Vec3::new(v[0], v[1], v[2]))
        {
            colour = Some(c);
        }
        if let Some(a) = n.controller(ALPHA).and_then(|c| sample_key(c, t, 1)).and_then(|v| v.first().copied()) {
            alpha = Some(a);
        }
    }
    (colour, alpha)
}

impl Scene {
    /// Registers new items, then moves every animated item's self-illumination and alpha to this
    /// frame's value (after the instances' clocks and weights have moved).
    pub(crate) fn refresh_materials(&mut self) {
        while self.material_anims.seen < self.items.len() {
            let i = self.material_anims.seen;
            self.material_anims.seen += 1;
            let item = &self.items[i];
            // Sabers draw white whatever the material says (PartLightsaber::Draw), grass has
            // no animation, and a decal's self-illumination is the constant white.
            if item.grass.is_some() || item.material.two_sided {
                continue;
            }
            // A room's static parts (all of a room without the "<model>a" node, the rest of one with
            // it: keeps only that subtree in the Gob) never animate: nothing plays on
            // them (src/room_gob.rs).
            let instance = item.instance;
            if self.instances[instance].placed.kind == ObjectKind::Room && !item.is_object {
                continue;
            }
            let keyed = match self.material_anims.keyed.get(&instance) {
                Some(k) => k.clone(),
                None => {
                    let inst = &self.instances[instance];
                    let mut names = HashSet::new();
                    for model in &inst.chain {
                        for animation in &model.animations {
                            for n in &animation.nodes {
                                if n.controller(SELF_ILLUM).is_some() || n.controller(ALPHA).is_some() {
                                    names.insert(n.name.to_ascii_lowercase());
                                }
                            }
                        }
                    }
                    let names = Rc::new(names);
                    self.material_anims.keyed.insert(instance, names.clone());
                    names
                }
            };
            if keyed.contains(&self.items[i].name.to_ascii_lowercase()) {
                // When a model contains duplicate node names (e.g., `v_mngas` has two `Sphere02`
                // meshes: the translucent `fx_static` bubble with c100/c132 and the opaque mine
                // casing without them), only bind animated material controllers to the mesh node
                // that actually declares material controllers (or all matching nodes if unique).
                let inst = &self.instances[instance];
                let name = &self.items[i].name;
                let dup_name = inst.model.nodes.iter().filter(|n| n.name.eq_ignore_ascii_case(name)).count() > 1;
                let has_own_mat_ctrl = inst
                    .model
                    .nodes
                    .get(self.items[i].node)
                    .is_some_and(|n| n.controller(SELF_ILLUM).is_some() || n.controller(ALPHA).is_some());
                if !dup_name || has_own_mat_ctrl {
                    let m = &self.items[i].material;
                    self.material_anims.entries.push((i, m.self_illum, m.alpha));
                }
            }
        }
        let mut moved: Vec<(usize, Vec3, f32)> = Vec::new();
        for &(i, rest_colour, rest_alpha) in &self.material_anims.entries {
            let item = &self.items[i];
            let inst = &self.instances[item.instance];
            let decal = item.material.diffuse_texture.as_ref().is_some_and(|t| t.txi.flag("decal") == Some(true));
            let (mut colour, mut alpha) = (rest_colour, rest_alpha);
            // The base channels, applied in order (the later wins), at the instance's weight.
            let (mut base_colour, mut base_alpha) = (None, None);
            for name in &inst.animations {
                let Some(animation) = anim::find_animation(&inst.chain, name) else { continue };
                let (c, a) = keys(animation, &item.name, channel_time(inst.clock, animation.length, inst.once));
                base_colour = c.or(base_colour);
                base_alpha = a.or(base_alpha);
            }
            let mut keyed_colour = base_colour.is_some();
            if let Some(c) = base_colour {
                colour += (c - colour) * inst.weight;
            }
            if let Some(a) = base_alpha {
                alpha = blend(alpha, a, inst.weight);
            }
            // The overlay channel over it, at its own weight.
            if let Some(ov) = &inst.overlay
                && let Some(animation) = anim::find_animation(&inst.chain, &ov.name)
            {
                let (c, a) = keys(animation, &item.name, channel_time(ov.clock, animation.length, ov.flags & 1 != 0));
                if let Some(c) = c {
                    keyed_colour = true;
                    colour += (c - colour) * ov.weight;
                }
                if let Some(a) = a {
                    alpha = blend(alpha, a, ov.weight);
                }
            }
            let mut out_colour = if decal && !keyed_colour { item.material.self_illum } else { colour };
            let mut out_alpha = alpha;
            // Vanilla mine detection bubbles (`v_mn*` `fx_static` dome meshes):
            // 1. Tint warm red/orange detection domes to authentic KOTOR II translucent pink.
            // 2. When a mine is disarmed or recovered, drop its bubble immediately (`alpha = 0`)
            //    while the mine body (`Cylinder06`) plays its `deactivate` upward pop-up animation!
            if inst.model.name.to_ascii_lowercase().starts_with("v_mn")
                && let Some(tsl_formats::mdl::Part::Mesh(m)) = inst.model.nodes.get(item.node).map(|n| &n.part)
                && m.textures[0].eq_ignore_ascii_case("fx_static")
            {
                let trap_disarmed = self
                    .combat_fx
                    .trap_models
                    .iter()
                    .any(|t| t.instance == Some(item.instance) && t.disarmed);
                if trap_disarmed {
                    out_alpha = 0.0;
                } else if out_colour.x > 0.35 && out_colour.z < 0.35 {
                    out_colour = Vec3::new(1.0, 0.32, 0.72);
                }
            }
            moved.push((i, out_colour, out_alpha));
        }
        for (i, colour, alpha) in moved {
            let m = &mut self.items[i].material;
            m.self_illum = colour;
            m.alpha = alpha;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_formats::mdl::{Controller, Node};

    fn ctl(kind: u32, times: &[f32], values: &[f32], columns: u8) -> Controller {
        Controller { kind, target: 0x10, columns, times: times.to_vec(), values: values.to_vec(), packed_words: Vec::new() }
    }

    fn node(name: &str, controllers: Vec<Controller>) -> Node {
        Node {
            flags: 1,
            supernode: 0,
            name_index: 0,
            name: name.into(),
            parent: None,
            children: Vec::new(),
            position: Default::default(),
            orientation: Default::default(),
            controllers,
            part: tsl_formats::mdl::Part::None,
        }
    }

    fn animation(nodes: Vec<Node>) -> Animation {
        Animation {
            function_pointers: [0; 2],
            name: "animloop2".into(),
            length: 3.0,
            transition: 0.25,
            root: String::new(),
            node_count: 0,
            events: Vec::new(),
            nodes,
        }
    }

    /// 151HAR02's `Aniamted_lights` keys in animloop2 (read from override/151har02.mdl: times
    /// 1.1667, 1.3333, 2.6667; values 0.177451, 1, 1): the first key holds before it and the last
    /// after it, so at the game's 3 s capture (clock mod 3 = 0) the red panel is at 0.177 and at
    /// 8 s (mod 3 = 2) at 1.
    #[test]
    fn the_first_and_last_keys_hold_outside_the_keyed_range() {
        let node = node("Aniamted_lights", vec![ctl(SELF_ILLUM, &[1.1666666, 1.3333334, 2.6666667], &[0.177451; 3].iter().chain(&[1.0; 6]).copied().collect::<Vec<_>>(), 3)]);
        let a = animation(vec![node]);
        let at = |t: f32| keys(&a, "aniamted_lights", t).0.unwrap();
        assert_eq!(at(0.0), Vec3::splat(0.177451));
        assert_eq!(at(1.0), Vec3::splat(0.177451));
        assert_eq!(at(1.25), Vec3::splat(0.177451 + (1.0 - 0.177451) * 0.5));
        assert_eq!(at(2.0), Vec3::ONE);
        assert_eq!(at(3.0), Vec3::ONE);
        assert_eq!(keys(&a, "other", 1.0), (None, None));
        assert_eq!(keys(&a, "Aniamted_lights", 1.0).1, None, "no alpha key: the alpha stays");
    }

    /// 222TEL's `222tel14` animloop2 `ANIMATED_bulbs01` keys selfillum as a Bezier (columns 0x13)
    /// from 1.0 at 0.4 s to 0.117647 at 0.5 s with every tangent 0. The game's curve (
    /// on P0, P0, P1, P1) is the smoothstep 3f^2 - 2f^3, not the straight line.
    #[test]
    fn bezier_selfillum_keys_follow_the_games_curve() {
        let key = |v: f32| [v, v, v, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        let values: Vec<f32> = key(1.0).iter().chain(&key(0.117647)).copied().collect();
        let a = animation(vec![node("bulb", vec![ctl(SELF_ILLUM, &[0.4, 0.5], &values, 0x13)])]);
        let at = |t: f32| keys(&a, "bulb", t).0.unwrap();
        assert_eq!(at(0.3), Vec3::ONE);
        assert_eq!(at(0.4), Vec3::ONE);
        assert_eq!(at(0.6), Vec3::splat(0.117647));
        // A quarter of the way: smoothstep(0.25) = 0.15625 (the straight line would be 0.25).
        let want = 1.0 + (0.117647 - 1.0) * 0.15625;
        assert!((at(0.425).x - want).abs() < 1e-5, "{} vs {want}", at(0.425).x);
        assert!((at(0.45).x - (1.0 + (0.117647 - 1.0) * 0.5)).abs() < 1e-5);
    }

    /// Non-zero tangents: P0 = 0 with out tangent 3, P1 = 1 with in tangent -3 gives the control
    /// points 0, 3, -2, 1 (P0 + out, P1 + in); B(0.1) = 3 * 0.81 * 0.1 * 3 + 3 * 0.9 * 0.01 * -2
    /// + 0.001 = 0.676 and B(0.5) = (9 - 6 + 1) / 8 = 0.5.
    #[test]
    fn bezier_tangents_are_added_to_their_key_values() {
        let values = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 3.0, 3.0, 3.0, 1.0, 1.0, 1.0, -3.0, -3.0, -3.0, 0.0, 0.0, 0.0];
        let a = animation(vec![node("p", vec![ctl(SELF_ILLUM, &[0.0, 1.0], &values, 0x13)])]);
        let at = |t: f32| keys(&a, "p", t).0.unwrap();
        assert!((at(0.1).y - 0.676).abs() < 1e-5, "{:?}", at(0.1));
        assert!((at(0.5).z - 0.5).abs() < 1e-6);
        assert_eq!(at(1.5), Vec3::ONE, "the last key's value holds after it");
    }

    /// float Bezier (alpha): a = float 0, b = float 2, c = float 0 + float 3
    /// d = float 2 + float 4 of the flat key array, evaluated in the order a, c, d, b. With keys
    /// [0.2, 0.1, 0.4] and [0.9, 0.3, 0.5]: a = 0.2, b = 0.4, c = 1.1, d = 0.7; at f = 0.5 that is
    /// (0.2 + 3 * 1.1 + 3 * 0.7 + 0.4) / 8 = 0.75.
    #[test]
    fn a_bezier_float_key_is_wired_as_expected() {
        let a = animation(vec![node("p", vec![ctl(ALPHA, &[0.0, 2.0], &[0.2, 0.1, 0.4, 0.9, 0.3, 0.5], 0x11)])]);
        let v = keys(&a, "p", 1.0).1.unwrap();
        assert!((v - 0.75).abs() < 1e-6, "{v}");
        assert_eq!(keys(&a, "p", -1.0).1, Some(0.2));
        assert_eq!(keys(&a, "p", 5.0).1, Some(0.9));
    }

    #[test]
    fn a_channel_is_a_blend_from_the_field_to_the_key() {
        // : (1 - w) * field + w * key.
        assert_eq!(blend(1.0, 0.0, 1.0), 0.0);
        assert_eq!(blend(1.0, 0.0, 0.0), 1.0);
        assert_eq!(blend(1.0, 0.25, 0.5), 0.625);
    }

    #[test]
    fn duplicate_anim_node_names_still_surface_material_controllers() {
        // Mirrors v_mngas's `detect` animation, where the first `Sphere02` node carries only
        // position keys and the second `Sphere02` carries the bubble's alpha (132) + selfillum (100).
        let a = animation(vec![
            node("Sphere02", vec![]),
            node(
                "Sphere02",
                vec![
                    ctl(ALPHA, &[0.0, 0.367], &[1.0, 1.0], 1),
                    ctl(SELF_ILLUM, &[0.0, 0.367], &[0.847, 0.18, 0.0, 0.847, 0.18, 0.0], 3),
                ],
            ),
        ]);
        let (c, alpha) = keys(&a, "sphere02", 0.1);
        assert_eq!(alpha, Some(1.0));
        assert_eq!(c, Some(Vec3::new(0.847, 0.18, 0.0)));
    }
}
