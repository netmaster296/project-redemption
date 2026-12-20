//! Per-bone blend masks (`BoneMask`) derived directly from MDL skeleton topology.
//!
//! KOTOR II's humanoid rig (`s_female02` / `s_male02` / `pmbam` / `pfbam`) natively splits
//! directly beneath `rootdummy` (`#2`) into two sibling subtrees:
//! - `torso_g` (`#3`): spine, chest, shoulders, arms, hands, neck/head (plus optional robe tails)
//! - `pelvis_g` (`#86`): hips, legs, feet, and front robe panel
//!
//! Non-humanoid / droid skeletons lacking `torso_g` or `pelvis_g` automatically degrade
//! upper/lower masks cleanly to `FullBody` without panicking or dropping animation.

use tsl_formats::mdl::Model;

/// Standard anatomical mask presets resolved once against a skeleton [`Model`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MaskPreset {
    /// Every node in the skeleton (`weight = 1.0`).
    FullBody,
    /// `rootdummy` + `pelvis_g` subtree (`1.0`) + feathered robe tails (`0.5`), `torso_g` = `0.0`.
    LowerBody,
    /// `torso_g` subtree (`1.0`), excluding robe skirt tails (`rrobe*`, `lrobe*`, `mrobe*` = `0.0`),
    /// `pelvis_g` and `rootdummy` = `0.0`.
    UpperBody,
    /// `torso_g` subtree (`1.0`) with robe skirt tails feathered at `0.5`.
    UpperBodyWithFeatheredRobes,
    /// `rcollar_dum` and `lcollar_dum` subtrees (arms/shoulders/hands only, ideal for guard overlays).
    ArmsAndShoulders,
    /// `necklwr_g` subtree (or `neck_g` / `head_g` fallback).
    HeadAndFace,
    /// Only `rootdummy` (`weight = 1.0`).
    RootOnly,
}

/// Per-node blend weights (`0.0..=1.0`), indexed identically to `model.nodes`.
#[derive(Clone, Debug, PartialEq)]
pub struct BoneMask {
    pub weights: Vec<f32>,
}

impl BoneMask {
    /// Full-body mask (`1.0` for all `node_count` bones).
    pub fn all(node_count: usize) -> Self {
        Self { weights: vec![1.0; node_count] }
    }

    /// Empty mask (`0.0` for all `node_count` bones).
    pub fn none(node_count: usize) -> Self {
        Self { weights: vec![0.0; node_count] }
    }

    /// Whether `model` exhibits the canonical humanoid `rootdummy -> (torso_g, pelvis_g)` split.
    pub fn has_humanoid_split(model: &Model) -> bool {
        let Some(rd) = model.find("rootdummy") else { return false };
        let Some(torso) = model.find("torso_g") else { return false };
        let Some(pelvis) = model.find("pelvis_g") else { return false };
        model.nodes[torso].parent == Some(rd) && model.nodes[pelvis].parent == Some(rd)
    }

    /// Resolves a standard [`MaskPreset`] from `model`'s bone hierarchy.
    pub fn from_preset(model: &Model, preset: MaskPreset) -> Self {
        let n = model.nodes.len();
        match preset {
            MaskPreset::FullBody => Self::all(n),
            MaskPreset::LowerBody => {
                let Some(pelvis) = model.find("pelvis_g") else {
                    return Self::all(n);
                };
                let mut weights = vec![0.0; n];
                if let Some(rd) = model.find("rootdummy") {
                    weights[rd] = 1.0;
                }
                fill_subtree(model, pelvis, 1.0, &mut weights);
                // Feather lower robe tails hanging off torso_g at 0.5 so skirts follow leg stride.
                for (i, node) in model.nodes.iter().enumerate() {
                    if is_robe_skirt_node(&node.name) {
                        weights[i] = 0.5;
                    }
                }
                Self { weights }
            }
            MaskPreset::UpperBody => {
                let Some(torso) = model.find("torso_g") else {
                    return Self::all(n);
                };
                let mut weights = vec![0.0; n];
                fill_subtree(model, torso, 1.0, &mut weights);
                for (i, node) in model.nodes.iter().enumerate() {
                    if is_robe_skirt_node(&node.name) {
                        weights[i] = 0.0;
                    }
                }
                Self { weights }
            }
            MaskPreset::UpperBodyWithFeatheredRobes => {
                let Some(torso) = model.find("torso_g") else {
                    return Self::all(n);
                };
                let mut weights = vec![0.0; n];
                fill_subtree(model, torso, 1.0, &mut weights);
                for (i, node) in model.nodes.iter().enumerate() {
                    if is_robe_skirt_node(&node.name) {
                        weights[i] = 0.5;
                    }
                }
                Self { weights }
            }
            MaskPreset::ArmsAndShoulders => {
                let mut weights = vec![0.0; n];
                let mut found = false;
                for root_name in ["rcollar_dum", "lcollar_dum"] {
                    if let Some(idx) = model.find(root_name) {
                        fill_subtree(model, idx, 1.0, &mut weights);
                        found = true;
                    }
                }
                if !found {
                    for root_name in ["rcollar_g", "lcollar_g", "rbicep_g", "lbicep_g"] {
                        if let Some(idx) = model.find(root_name) {
                            fill_subtree(model, idx, 1.0, &mut weights);
                            found = true;
                        }
                    }
                }
                if found { Self { weights } } else { Self::from_preset(model, MaskPreset::UpperBody) }
            }
            MaskPreset::HeadAndFace => {
                let mut weights = vec![0.0; n];
                if let Some(idx) = model
                    .find("necklwr_g")
                    .or_else(|| model.find("neck_g"))
                    .or_else(|| model.find("hturn_g"))
                    .or_else(|| model.find("head_g"))
                {
                    fill_subtree(model, idx, 1.0, &mut weights);
                    Self { weights }
                } else {
                    Self::none(n)
                }
            }
            MaskPreset::RootOnly => {
                let mut weights = vec![0.0; n];
                if let Some(rd) = model.find("rootdummy") {
                    weights[rd] = 1.0;
                }
                Self { weights }
            }
        }
    }

    /// Builds a mask covering `root_name` and all of its descendants (`1.0`).
    pub fn from_subtree(model: &Model, root_name: &str) -> Self {
        let mut weights = vec![0.0; model.nodes.len()];
        if let Some(idx) = model.find(root_name) {
            fill_subtree(model, idx, 1.0, &mut weights);
        }
        Self { weights }
    }

    /// Weight for skeleton node `node_idx` (defaults to `0.0` if out of bounds).
    #[inline]
    pub fn weight(&self, node_idx: usize) -> f32 {
        self.weights.get(node_idx).copied().unwrap_or(0.0)
    }

    /// Sets the weight of a single node, clamped to `[0.0, 1.0]`.
    pub fn set_weight(&mut self, node_idx: usize, weight: f32) {
        if let Some(slot) = self.weights.get_mut(node_idx) {
            *slot = weight.clamp(0.0, 1.0);
        }
    }

    /// Returns the complement mask (`1.0 - w` per bone).
    pub fn invert(&self) -> Self {
        Self { weights: self.weights.iter().map(|&w| (1.0 - w).clamp(0.0, 1.0)).collect() }
    }
}

fn fill_subtree(model: &Model, root: usize, value: f32, weights: &mut [f32]) {
    let mut stack = vec![root];
    let mut visited = 0usize;
    let limit = model.nodes.len();
    while let Some(idx) = stack.pop() {
        if idx >= limit || visited > limit {
            continue;
        }
        visited += 1;
        weights[idx] = value;
        for &child in &model.nodes[idx].children {
            stack.push(child);
        }
    }
}

fn is_robe_skirt_node(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with("rrobe") || lower.starts_with("lrobe") || lower.starts_with("mrobe")
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use tsl_formats::mdl::{Game, NODE_HEADER, Node, Part};

    pub(crate) fn test_humanoid_model() -> Model {
        // Minimal faithful slice of s_female02 topology:
        // 0 root -> 1 cutscenedummy -> 2 rootdummy -> (3 torso_g, 8 pelvis_g)
        // 3 torso_g -> (4 torsoupr_g, 7 rrobe1_g)
        // 4 torsoupr_g -> (5 rcollar_dum -> 6 rhand, 11 necklwr_g -> 12 hturn_g)
        // 8 pelvis_g -> (9 rthigh_g -> 10 rfoot_g)
        let defs: &[(&str, Option<usize>)] = &[
            ("s_female02", None),         // 0
            ("cutscenedummy", Some(0)),   // 1
            ("rootdummy", Some(1)),       // 2
            ("torso_g", Some(2)),         // 3
            ("torsoupr_g", Some(3)),      // 4
            ("rcollar_dum", Some(4)),     // 5
            ("rhand", Some(5)),           // 6
            ("rrobe1_g", Some(3)),        // 7
            ("pelvis_g", Some(2)),        // 8
            ("rthigh_g", Some(8)),        // 9
            ("rfoot_g", Some(9)),         // 10
            ("necklwr_g", Some(4)),       // 11
            ("hturn_g", Some(11)),        // 12
        ];
        let mut nodes: Vec<Node> = defs
            .iter()
            .enumerate()
            .map(|(i, &(name, parent))| Node {
                flags: NODE_HEADER,
                supernode: i as u16,
                name_index: i as u16,
                name: name.into(),
                parent,
                children: Vec::new(),
                position: if name == "rootdummy" { [0.0, 0.0, 1.063] } else { [0.0; 3] },
                orientation: [1.0, 0.0, 0.0, 0.0],
                controllers: Vec::new(),
                part: Part::None,
            })
            .collect();
        for i in 0..nodes.len() {
            if let Some(p) = nodes[i].parent {
                nodes[p].children.push(i);
            }
        }
        Model {
            game: Game::Kotor2,
            function_pointers: Game::KOTOR2_MODEL,
            name: "s_female02".into(),
            classification: 4,
            subclassification: 0,
            unknown: 0,
            affected_by_fog: true,
            node_count: nodes.len() as u32,
            child_model_count: 0,
            bounding_box: [[0.0; 3]; 2],
            radius: 1.0,
            animation_scale: 1.0,
            supermodel: None,
            head_root: Some(0),
            mdx_offset: 0,
            mdx_size: 0,
            names: nodes.iter().map(|n| n.name.clone()).collect(),
            nodes,
            animations: Vec::new(),
        }
    }

    #[test]
    fn humanoid_upper_and_lower_masks_split_cleanly_at_rootdummy() {
        let m = test_humanoid_model();
        assert!(BoneMask::has_humanoid_split(&m));

        let upper = BoneMask::from_preset(&m, MaskPreset::UpperBody);
        assert_eq!(upper.weight(m.find("rootdummy").unwrap()), 0.0);
        assert_eq!(upper.weight(m.find("torso_g").unwrap()), 1.0);
        assert_eq!(upper.weight(m.find("torsoupr_g").unwrap()), 1.0);
        assert_eq!(upper.weight(m.find("rhand").unwrap()), 1.0);
        assert_eq!(upper.weight(m.find("hturn_g").unwrap()), 1.0);
        assert_eq!(upper.weight(m.find("rrobe1_g").unwrap()), 0.0);
        assert_eq!(upper.weight(m.find("pelvis_g").unwrap()), 0.0);
        assert_eq!(upper.weight(m.find("rfoot_g").unwrap()), 0.0);

        let lower = BoneMask::from_preset(&m, MaskPreset::LowerBody);
        assert_eq!(lower.weight(m.find("rootdummy").unwrap()), 1.0);
        assert_eq!(lower.weight(m.find("pelvis_g").unwrap()), 1.0);
        assert_eq!(lower.weight(m.find("rthigh_g").unwrap()), 1.0);
        assert_eq!(lower.weight(m.find("rfoot_g").unwrap()), 1.0);
        assert_eq!(lower.weight(m.find("rrobe1_g").unwrap()), 0.5);
        assert_eq!(lower.weight(m.find("torso_g").unwrap()), 0.0);
        assert_eq!(lower.weight(m.find("rhand").unwrap()), 0.0);

        let arms = BoneMask::from_preset(&m, MaskPreset::ArmsAndShoulders);
        assert_eq!(arms.weight(m.find("rcollar_dum").unwrap()), 1.0);
        assert_eq!(arms.weight(m.find("rhand").unwrap()), 1.0);
        assert_eq!(arms.weight(m.find("torso_g").unwrap()), 0.0);
        assert_eq!(arms.weight(m.find("hturn_g").unwrap()), 0.0);

        let head = BoneMask::from_preset(&m, MaskPreset::HeadAndFace);
        assert_eq!(head.weight(m.find("necklwr_g").unwrap()), 1.0);
        assert_eq!(head.weight(m.find("hturn_g").unwrap()), 1.0);
        assert_eq!(head.weight(m.find("rhand").unwrap()), 0.0);
    }
}
