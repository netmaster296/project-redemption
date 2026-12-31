//! Rooms as the engine spawns and draws them ( "Room Gobs, the draw order and
//! the static parts' lights"):
//!
//! - **Room Gobs**: a room model with a node named exactly its
//! name plus "a" becomes a Gob
//! (NewCAurObject) placed at the LYT position (internal field). then flattens every
//! other part into world-space **static parts** (internal field = 0) and hangs only the "<model>a"
//! subtree under the model root as the Gob's tree. Only that subtree is a Gob part: it shades
//! as an object (PartTriMesh::Mat: env[93] = self-illumination + material ambient ×
//! DynAmbientColor), takes the lights chosen for the Gob at its position and radius, and
//! animates (CSWCArea::LoadArea plays animloop1..3 on the Gob only); static parts never move.

use glam::{Quat, Vec3};
use tsl_formats::mdl::Model;

/// the factor Gob::virtual method grows the bounding sphere's radius by.
pub const GOB_RADIUS_SCALE: f32 = 1.35;

/// Model classification bits the Gob sort reads (internal field).
pub const CLASS_EFFECT: u8 = 1;
pub const CLASS_CHARACTER: u8 = 4;
pub const CLASS_DOOR: u8 = 8;

/// A room model's Gob node: the first node, pre-order from the root, named exactly the model's
/// name plus "a".
pub fn gob_node(model: &Model) -> Option<usize> {
    let want = format!("{}a", model.name);
    let mut stack = vec![0usize];
    while let Some(i) = stack.pop() {
        let node = model.nodes.get(i)?;
        if node.name == want {
            return Some(i);
        }
        stack.extend(node.children.iter().rev().copied());
    }
    None
}

/// Which nodes lie in `node`'s subtree (itself included).
pub fn subtree(model: &Model, node: usize) -> Vec<bool> {
    let mut inside = vec![false; model.nodes.len()];
    let mut stack = vec![node];
    while let Some(i) = stack.pop() {
        if let Some(n) = model.nodes.get(i).filter(|_| !inside[i]) {
            inside[i] = true;
            stack.extend(n.children.iter().copied());
        }
    }
    inside
}

/// The nodes in pre-order: each node's rank.
pub fn preorder_ranks(model: &Model) -> Vec<u32> {
    let mut rank = vec![u32::MAX; model.nodes.len()];
    let mut stack = vec![0usize];
    let mut next = 0u32;
    while let Some(i) = stack.pop() {
        if i >= rank.len() || rank[i] != u32::MAX {
            continue;
        }
        rank[i] = next;
        next += 1;
        stack.extend(model.nodes[i].children.iter().rev().copied());
    }
    rank
}

/// The nodes breadth first from the root (the list builds and virtual method files
/// the room's static meshes from): each node's rank.
pub fn breadth_ranks(model: &Model) -> Vec<u32> {
    let mut rank = vec![u32::MAX; model.nodes.len()];
    let mut queue = std::collections::VecDeque::from([0usize]);
    let mut next = 0u32;
    while let Some(i) = queue.pop_front() {
        if i >= rank.len() || rank[i] != u32::MAX {
            continue;
        }
        rank[i] = next;
        next += 1;
        queue.extend(model.nodes[i].children.iter().copied());
    }
    rank
}

/// x87 work stored to a float local.
fn f(x: f64) -> f64 {
    x as f32 as f64
}

pub(crate) type V = [f64; 3];

/// vector_magnitude: the sum of squares (z² + (y² + x²)) stored as a float, then
/// its square root as a float.
fn magnitude(v: V) -> f64 {
    let s = f(v[2] * v[2] + (v[1] * v[1] + v[0] * v[0]));
    f(s.sqrt())
}

/// A part's local rotation of a point as the sphere code writes it out (w, x, y, z
/// after it), skipped for w = ±1.
pub(crate) fn rotate(q: Quat, p: V) -> V {
    let (w, x, y, z) = (q.w as f64, q.x as f64, q.y as f64, q.z as f64);
    if w == 1.0 || w == -1.0 {
        return p;
    }
    let (f2, f3, f4) = (f(x * x), f(y * y), f(z * z));
    let (f5, f6, f7, f8, f9, f10) = (f(x * y), f(x * z), f(x * w), f(y * z), f(y * w), f(z * w));
    [
        f((1.0 - (f4 + f3) * 2.0) * p[0] + (f5 - f10) * 2.0 * p[1] + (f9 + f6) * 2.0 * p[2]),
        f((f10 + f5) * 2.0 * p[0] + (1.0 - (f4 + f2) * 2.0) * p[1] + (f8 - f7) * 2.0 * p[2]),
        f((f6 - f9) * 2.0 * p[0] + (f7 + f8) * 2.0 * p[1] + (1.0 - (f3 + f2) * 2.0) * p[2]),
    ]
}

pub(crate) fn add(a: V, b: V) -> V {
    [f(a[0] + b[0]), f(a[1] + b[1]), f(a[2] + b[2])]
}

fn sub(a: V, b: V) -> V {
    [f(a[0] - b[0]), f(a[1] - b[1]), f(a[2] - b[2])]
}

fn scale(s: f64, a: V) -> V {
    [f(s * a[0]), f(s * a[1]), f(s * a[2])]
}

/// Part::GetMinimumSphere's step for one child: the sphere so far (`acc`, `acc_r`) and the
/// child's (in this part's space) become the smallest sphere around both.
pub fn merge_child(acc: (V, f64), child: (V, f64)) -> (V, f64) {
    let ((ac, ar), (cc, cr)) = (acc, child);
    let (big, small, big_c) = if cr <= ar { (ar, cr, ac) } else { (cr, ar, cc) };
    let d = magnitude(sub(ac, cc));
    if small + d <= big || d == 0.0 {
        return (big_c, big);
    }
    let l50 = f(-cr / d);
    let l4c = f(ar / d);
    let t = f((l50 + 1.0 + l4c) / 2.0);
    let l44 = f((l4c + 1.0) - t);
    (add(cc, scale(t, sub(ac, cc))), f(l44 * d))
}

/// PartTriMesh::GetMinimumSphere's last step: the children's sphere and the mesh's own (its
/// MDL radius and centre ). When the mesh's radius is at least the children's
/// the engine overwrites the children's centre with the mesh's before measuring, so the result
/// is the mesh's sphere alone (the children are dropped).
pub fn merge_mesh(parts: (V, f64), mesh: (V, f64)) -> (V, f64) {
    let ((pc, pr), (mc, mr)) = (parts, mesh);
    if pr <= mr {
        return (mc, mr);
    }
    let d = magnitude(sub(mc, pc));
    if mr + d <= pr || d == 0.0 {
        return (pc, pr);
    }
    let l2c = f(((d - pr) + mr) * 0.5);
    (add(pc, scale(f(l2c / d), sub(mc, pc))), f((d + pr) - l2c))
}

pub fn minimum_sphere(model: &Model, local: &[(Vec3, Quat)], node: usize, children: &dyn Fn(usize) -> Vec<usize>, has_mesh: &[bool]) -> (V, f64) {
    let mut acc: (V, f64) = ([0.0; 3], 0.0);
    if has_mesh.get(node).copied().unwrap_or(false) {
        for c in children(node) {
            let (cc, cr) = minimum_sphere(model, local, c, children, has_mesh);
            let (p, q) = local.get(c).copied().unwrap_or((Vec3::ZERO, Quat::IDENTITY));
            let at = add(rotate(q, cc), [p.x as f64, p.y as f64, p.z as f64]);
            acc = merge_child(acc, (at, cr));
        }
    }
    match model.nodes.get(node).and_then(|n| n.mesh()) {
        Some(mesh) => {
            let c = mesh.average;
            merge_mesh(acc, ([c[0] as f64, c[1] as f64, c[2] as f64], mesh.radius as f64))
        }
        None => acc,
    }
}

/// A Gob's bounding sphere as Gob::virtual method leaves it: the centre (internal field, in the Gob's
/// space) and the radius (internal field, grown by 1.35). `only` limits the root's children to the
/// one node a room Gob keeps (its "<model>a" node); None takes the whole tree.
pub fn gob_sphere(model: &Model, local: &[(Vec3, Quat)], only: Option<usize>, gob_scale: f32) -> (Vec3, f32) {
    let n = model.nodes.len();
    if n == 0 {
        return (Vec3::ZERO, 0.0);
    }
    let in_tree = match only {
        Some(a) => {
            let mut t = subtree(model, a);
            t[0] = true;
            t
        }
        None => vec![true; n],
    };
    let children = |i: usize| -> Vec<usize> {
        match only {
            Some(a) if i == 0 => vec![a],
            _ => model.nodes[i].children.iter().copied().filter(|&c| c < n && in_tree[c]).collect(),
        }
    };
    // internal field: the part or a part below it (in the Gob's tree) is a mesh.
    let mut has_mesh = vec![false; n];
    fn mark(model: &Model, i: usize, children: &dyn Fn(usize) -> Vec<usize>, has_mesh: &mut [bool], depth: usize) -> bool {
        let mut any = model.nodes[i].mesh().is_some();
        if depth < 512 {
            for c in children(i) {
                any |= mark(model, c, children, has_mesh, depth + 1);
            }
        }
        has_mesh[i] = any;
        any
    }
    mark(model, 0, &children, &mut has_mesh, 0);
    let (c, r) = minimum_sphere(model, local, 0, &children, &has_mesh);
    let root = local.first().map_or(Vec3::ZERO, |l| l.0);
    let c = add([root.x as f64, root.y as f64, root.z as f64], c);
    let s = gob_scale as f64;
    let centre = Vec3::new(f(c[0] * s) as f32, f(c[1] * s) as f32, f(c[2] * s) as f32);
    (centre, f(r * s * GOB_RADIUS_SCALE as f64) as f32)
}

/// What the scene keeps per instance for the Gob rules: a room's Gob node and the nodes it
/// keeps, the sphere, the parts' draw ranks and the sort's translucency flag.
#[derive(Clone, Debug)]
pub struct GobInfo {
    /// A room Gob's "<model>a" node (None for a static room and every other instance).
    pub node: Option<usize>,
    /// The nodes of the Gob's tree: a room Gob's root and "<model>a" subtree, every node of
    /// any other instance's model, none of a static room's.
    pub tree: Vec<bool>,
    /// internal field (centre, in the instance's space) and internal field (radius).
    pub sphere: (Vec3, f32),
    /// Each node's place depth first (a Gob's parts) and breadth first (a room's static parts).
    pub preorder: Vec<u32>,
    pub breadth: Vec<u32>,
    /// internal field: a mesh of the Gob's tree has an alpha below 1 (rendered or not).
    pub translucent: bool,
    /// internal field, the Gob's alpha: 1.0 from Gob::Gob; SetColorShifting (Gob dispatch table
    /// ) writes it, which CSWCAnimBase::RefreshHilite calls with CSWCAnimBase::SetAlpha's
    /// value. 1.0 unless `--state` sets it from the capture (the
    /// sidecar's `material.alpha`, the same value as `material.alpha`).
    pub alpha: f32,
    /// Gob : what DynamicPartCalculateMaterial does to the Gob's parts
    /// (gob_material.rs); Gob::Gob's values unless `--state` sets them.
    pub material: crate::gob_material::GobMaterial,
}

impl GobInfo {
    /// For a room (`room` true: a Gob only with the "<model>a" node) or any other instance,
    /// from the model and its rest pose.
    pub fn new(model: &Model, local: &[(Vec3, Quat)], room: bool) -> GobInfo {
        let n = model.nodes.len();
        let node = if room { gob_node(model) } else { None };
        let tree = match (room, node) {
            (false, _) => vec![true; n],
            (true, None) => vec![false; n],
            (true, Some(a)) => {
                let mut t = subtree(model, a);
                if let Some(r) = t.first_mut() {
                    *r = true;
                }
                t
            }
        };
        let sphere = if room && node.is_none() { (Vec3::ZERO, 0.0) } else { gob_sphere(model, local, None, 1.0) };
        let translucent = (0..n).any(|i| {
            tree[i] && model.nodes[i].mesh().is_some() && crate::anim::static_value(&model.nodes[i], 132, 1).is_some_and(|v| v[0] < 1.0)
        });
        GobInfo { node, tree, sphere, preorder: preorder_ranks(model), breadth: breadth_ranks(model), translucent, alpha: 1.0, material: crate::gob_material::GobMaterial::NEW }
    }

    /// Whether the node is a Gob part (for a room: in the kept subtree; the root is a dummy).
    pub fn is_gob_part(&self, node: usize) -> bool {
        self.tree.get(node).copied().unwrap_or(false)
    }
}

/// What the Gob sort compares, for one Gob.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GobKey {
    /// internal field, the Gob's alpha (compared first).
    pub alpha: f32,
    /// The model's classification byte.
    pub class: u8,
    /// internal field: a mesh part of its tree has an alpha below 1.
    pub translucent: bool,
    /// internal field: the camera's distance to the sphere's centre in the world.
    pub distance: f32,
}

pub fn gob_cmp(a: &GobKey, b: &GobKey) -> std::cmp::Ordering {
    use std::cmp::Ordering::*;
    // `if (b <= a) { if (a <= b) { the rest } else 1 } else -1`: a NaN compares as less.
    if !(b.alpha <= a.alpha) {
        return Less;
    }
    if !(a.alpha <= b.alpha) {
        return Greater;
    }
    let effect = |k: &GobKey| k.class & CLASS_EFFECT != 0;
    let door = |k: &GobKey| k.class & CLASS_DOOR != 0;
    let character = |k: &GobKey| k.class & CLASS_CHARACTER != 0;
    if effect(a) != effect(b) {
        return if effect(a) { Less } else { Greater };
    }
    if a.translucent != b.translucent {
        return if a.translucent { Less } else { Greater };
    }
    if door(a) != door(b) {
        return if door(a) { Greater } else { Less };
    }
    if character(a) != character(b) {
        return if character(a) { Less } else { Greater };
    }
    if a.distance <= b.distance { Less } else { Greater }
}

/// The order virtual method draws Gobs in: sorted by `gob_cmp`, then walked from the end. Returns
/// indices into `keys`, first drawn first.
pub fn gob_draw_order(keys: &[GobKey]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..keys.len()).collect();
    order.sort_by(|&a, &b| gob_cmp(&keys[a], &keys[b]).then(a.cmp(&b)));
    order.reverse();
    order
}

/// The camera's distance to a Gob's sphere centre: the centre turned by the
/// Gob's orientation, at its position.
pub fn gob_distance(camera: Vec3, position: Vec3, orientation: Quat, centre: Vec3) -> f32 {
    let c = rotate(orientation, [centre.x as f64, centre.y as f64, centre.z as f64]);
    let at = add(c, [position.x as f64, position.y as f64, position.z as f64]);
    magnitude(sub([camera.x as f64, camera.y as f64, camera.z as f64], at)) as f32
}

pub fn texture_alpha_mean(extension: &str, texture: &tsl_formats::texture::Texture, txi: &tsl_formats::txi::Txi) -> f32 {
    use tsl_formats::texture::PixelFormat;
    let mut value = -1.0f32;
    if let Some(mean) = txi.number("alphamean") {
        value = mean;
    }
    if extension.eq_ignore_ascii_case("tpc") || extension.eq_ignore_ascii_case("dds") {
        value = texture.alpha_test;
    }
    if value as f64 != -1.0 {
        return value;
    }
    if !matches!(texture.format, PixelFormat::Rgba | PixelFormat::Bgra) {
        return 1.0;
    }
    // The pixels as the file holds them (the layers' mip chains in order); the engine reads the
    // first width × height of them (its height counts every layer: a cube's six faces, a
    // flipbook's frames), byte 3 of each 4.
    let pixels = (texture.width as usize * texture.height as usize) * texture.layers.len().max(1);
    let bytes = texture.layers.iter().flatten().flat_map(|level| level.iter().copied());
    alpha_mean(bytes.skip(3).step_by(4).take(pixels), pixels)
}

/// loop: each alpha / 255.0 (a double) added to a float sum, then the sum over
/// the pixel count, stored as a float.
pub fn alpha_mean(alphas: impl Iterator<Item = u8>, pixels: usize) -> f32 {
    mean(alphas, pixels as f64)
}

fn mean(alphas: impl Iterator<Item = u8>, count: f64) -> f32 {
    let mut sum = 0.0f32;
    for a in alphas {
        sum = (a as f64 / 255.0 + sum as f64) as f32;
    }
    (sum as f64 / count) as f32
}

/// : 1.0 below 4 bytes a pixel, else
/// [`alpha_mean`] of byte 3 of each of the first `width * height` pixels (the product a wrapping int; none when it is
/// below 1, the sum 0 then divided by it). Bytes past `pixels` read as 0.
pub fn room_gob_sync(pixels: &[u8], width: i32, height: i32, bpp: i32) -> f32 {
    if bpp < 4 {
        return 1.0;
    }
    let n = width.wrapping_mul(height);
    let alphas = (0..n.max(0)).map(|i| pixels.get(i.wrapping_mul(bpp).wrapping_add(3) as u32 as usize).copied().unwrap_or(0));
    if n < 0 {
        return mean(alphas, f64::from(n));
    }
    alpha_mean(alphas, n as usize)
}

/// What AurTextureGetTID calls: CAurTexture::IsNull, a virtual of an object
/// and a dword of memory.
pub trait TidHost {
    fn is_null(&mut self, texture: u32) -> bool;
    fn virtual_call(&mut self, object: u32, slot: u32) -> u32;
    fn read(&mut self, address: u32) -> u32;
}

/// AurTextureGetTID: 0 for no texture or one CAurTexture::IsNull calls null; else
/// the texture's dispatch table +8 answers an object, that object's dispatch table +4 another, and the id is that one's.
/// (The standalone engine keys its textures by name: [`texture_key`].)
pub fn aur_texture_get_tid(h: &mut impl TidHost, texture: u32) -> u32 {
    if texture == 0 || h.is_null(texture) {
        return 0;
    }
    let first = h.virtual_call(texture, 8);
    let second = h.virtual_call(first, 4);
    h.read(second.wrapping_add(0x58))
}

/// the registry sort AurTextureBuildAndStoreAll runs: an insertion sort that
/// moves a texture up past every one before it with a smaller (`<`, so equal keys keep
/// their order). Highest key first.
pub fn registry_sort<T>(items: &mut [(T, f32)]) {
    for c in 1..items.len() {
        let mut j = c;
        while j > 0 && items[j - 1].1 < items[j].1 {
            items.swap(j - 1, j);
            j -= 1;
        }
    }
}

/// The room pass's texture groups (virtual method walks the keys lists from the
/// texture registry ): the textures in creation order, taken as the order their
/// meshes load (rooms in layout order, each model's nodes pre-order as the MDL loader reads
/// them), then sorted by `registry_sort` on `texture_alpha_mean`. Names are lowercased.
#[derive(Default, Debug, Clone)]
pub struct TextureOrder {
    /// Creation order with each texture's.
    created: Vec<(String, f32)>,
    ranks: std::collections::HashMap<String, u32>,
}

impl TextureOrder {
    /// Registers a room model's textures; `alpha` gives a texture's (None: not found
    /// which the engine never registers a group for either; it ranks with the untextured).
    pub fn add_model(&mut self, model: &Model, alpha: &mut dyn FnMut(&str) -> Option<f32>) {
        let ranks = preorder_ranks(model);
        let mut nodes: Vec<usize> = (0..model.nodes.len()).filter(|&i| ranks[i] != u32::MAX).collect();
        nodes.sort_by_key(|&i| ranks[i]);
        for i in nodes {
            if let Some(name) = model.nodes[i].mesh().and_then(|m| texture_key(&m.textures[0])) {
                if self.created.iter().any(|(n, _)| *n == name) {
                    continue;
                }
                if let Some(a) = alpha(&name) {
                    self.created.push((name, a));
                }
            }
        }
        let mut sorted = self.created.clone();
        registry_sort(&mut sorted);
        self.ranks = sorted.into_iter().enumerate().map(|(i, (n, _))| (n, i as u32)).collect();
    }

    /// The group a static part draws in: its texture's rank, untextured parts after every
    /// texture.
    pub fn rank(&self, texture: &str) -> u32 {
        texture_key(texture).and_then(|k| self.ranks.get(&k).copied()).unwrap_or(u32::MAX - 1)
    }
}

/// A texture slot's name as a key, or None for "NULL" and blanks.
pub fn texture_key(name: &str) -> Option<String> {
    let n = name.trim();
    (!n.is_empty() && !n.eq_ignore_ascii_case("null")).then(|| n.to_ascii_lowercase())
}

/// One draw's place in the frame, compared as a tuple: (stage, group, then three ranks).
/// Stage 0 is background geometry, stage 1 the rest; group 0 the static parts (the room pass,
/// grass after them), group 1 the Gob parts (the shadows go between the two). Stage
/// [`SABER_STAGE`] is drawn after the particles.
pub type DrawKey = (u8, u8, u32, u32, u32, u32);

/// The stage of a lightsaber-class Gob's parts (the model's class word has bit 0x10):
/// files such a Gob in the saber list instead of the main one, and Scene::virtual method
/// draws that list with virtual method after virtual method's particles, in the scene's Gob order
/// (scene_frame.rs `draw_sabers`).
pub const SABER_STAGE: u8 = 2;

pub const CLASS_SABER: u16 = 0x10;

/// A static part's group rank for grass.
const GRASS: u32 = u32::MAX;

impl crate::scene::Scene {
    /// The instance whose Gob draws this one (the top of its attachments).
    fn gob_root(&self, mut i: usize) -> usize {
        for _ in 0..64 {
            match self.instances.get(i).and_then(|inst| inst.attach) {
                Some((parent, _)) => i = parent,
                None => break,
            }
        }
        i
    }

    /// Each draw's key in the engine's order for a camera at `camera` (see the module notes):
    /// `draws` are (item, transform) pairs, a chunk model's item once per particle.
    pub fn draw_keys(&self, draws: &[(usize, glam::Mat4)], camera: Vec3) -> Vec<DrawKey> {
        use crate::area::ObjectKind;
        // The Gobs: every instance not attached to another, rooms only when they kept a Gob.
        let roots: Vec<usize> = (0..self.instances.len())
            .filter(|&i| {
                let inst = &self.instances[i];
                inst.attach.is_none() && (inst.placed.kind != ObjectKind::Room || inst.gob.node.is_some())
            })
            .collect();
        let keys: Vec<GobKey> = roots
            .iter()
            .map(|&i| {
                let inst = &self.instances[i];
                let (_, rotation, translation) = inst.base.to_scale_rotation_translation();
                GobKey { alpha: inst.gob.alpha, class: inst.model.classification, translucent: inst.gob.translucent, distance: gob_distance(camera, translation, rotation, inst.gob.sphere.0) }
            })
            .collect();
        let mut rank = vec![u32::MAX; self.instances.len()];
        for (place, &k) in gob_draw_order(&keys).iter().enumerate() {
            rank[roots[k]] = place as u32;
        }
        let walk = self.walk_ranks();
        let mut seen: Vec<u32> = vec![0; self.items.len()];
        draws
            .iter()
            .map(|&(i, _)| {
                let k = seen[i];
                seen[i] += 1;
                let item = &self.items[i];
                let inst = &self.instances[item.instance];
                let node = item.node;
                let breadth = inst.gob.breadth.get(node).copied().unwrap_or(u32::MAX);
                let preorder = inst.gob.preorder.get(node).copied().unwrap_or(u32::MAX);
                if item.grass.is_some() {
                    return (1, 0, GRASS, item.instance as u32, i as u32, k);
                }
                if !item.is_object {
                    // Static room meshes queue into the background geometry list only for true
                    // unlightmapped skyboxes/starfields (stage 0, no depth writes). Playable
                    // terrain/ground/hill meshes exported with `background_geometry=1` (e.g.,
                    // 601dan's `groundroom1..5` and `hill*Top` using `DAN_grass07`, which appear
                    // before skybox `601dane` in the LYT) MUST stay in stage 1 with normal depth
                    // writes so the skybox never overwrites hills and occluded objects stay hidden.
                    if item.material.background && is_skybox_background_mesh(item, inst) {
                        return (0, 0, item.instance as u32, breadth, i as u32, k);
                    }
                    let texture = inst.model.nodes.get(node).and_then(|n| n.mesh()).map_or("", |m| m.textures[0].as_str());
                    return (1, 0, self.texture_order.rank(texture), walk[item.instance], breadth, i as u32);
                }
                let root = self.gob_root(item.instance);
                // A wielded saber is a Gob of its own in the engine (an attached instance here): its
                // model's class sends it to the saber list, drawn after the particles.
                // Chaos storm plumes and faded/stealthed creatures (`gob.alpha < 0.99`) also draw in
                // `SABER_STAGE` (after `redeemed_pbr` & `telos_water_draws`) so stealthed characters
                // render visibly translucent over water, PBR props, and terrain alike!
                let faded_gob = inst.gob.alpha < 0.99
                    || inst.gob.material.alpha < 0.99
                    || self
                        .instances
                        .get(root)
                        .is_some_and(|r| r.gob.alpha < 0.99 || r.gob.material.alpha < 0.99);
                if crate::gobhits::class_word(&inst.model) & CLASS_SABER != 0
                    || item.name.starts_with("__pr_tel_surf_chaos_")
                    || faded_gob
                {
                    return (SABER_STAGE, 1, item.instance as u32, item.instance as u32, preorder, k);
                }
                (1, 1, rank.get(root).copied().unwrap_or(u32::MAX), item.instance as u32, preorder, k)
            })
            .collect()
    }
}

/// Distinguishes true skybox/starfield background meshes (stage 0, no depth writes) from
/// playable terrain/ground/hill meshes exported with `background_geometry = 1` (e.g., 601dan's
/// `groundroom*` / `hill*Top` using `DAN_grass07`, which must write depth in stage 1).
pub(crate) fn is_skybox_background_mesh(item: &crate::scene::DrawItem, inst: &crate::scene::Instance) -> bool {
    if item.material.lightmap.is_some() {
        return false;
    }
    let node_lc = inst.model.nodes.get(item.node).map(|n| n.name.to_ascii_lowercase()).unwrap_or_default();
    let tex_lc = item.material.diffuse_texture.as_ref().map(|t| t.name.to_ascii_lowercase()).unwrap_or_default();
    let is_terrain = node_lc.contains("ground")
        || node_lc.contains("hill")
        || node_lc.contains("terrain")
        || node_lc.contains("floor")
        || node_lc.contains("wall")
        || node_lc.contains("npiece")
        || node_lc.starts_with("object")
        || tex_lc.contains("grass")
        || tex_lc.contains("dirt")
        || tex_lc.contains("rock")
        || tex_lc.contains("flr")
        || tex_lc.contains("stone")
        || tex_lc.contains("sand");
    !is_terrain
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: V, b: V) -> bool {
        (0..3).all(|k| (a[k] - b[k]).abs() < 1e-6)
    }

    /// Part::GetMinimumSphere's merge: the point at the origin (the part's own start, radius 0)
    /// and a child sphere at (3, 4, 0) of radius 1: d = 5, t = (-1/5 + 1 + 0) / 2 = 0.4, the
    /// radius (0 + 1 - 0.4) × 5 = 3, the centre (3, 4, 0) + 0.4 × (-3, -4, 0) = (1.8, 2.4, 0).
    #[test]
    fn a_child_sphere_merges_with_the_origin_point() {
        let (c, r) = merge_child(([0.0; 3], 0.0), ([3.0, 4.0, 0.0], 1.0));
        assert!(close(c, [1.8, 2.4, 0.0]), "{c:?}");
        assert!((r - 3.0).abs() < 1e-6, "{r}");
        // A child inside the sphere so far leaves it; one at the same centre takes the bigger.
        assert_eq!(merge_child(([0.0; 3], 5.0), ([1.0, 0.0, 0.0], 1.0)), ([0.0; 3], 5.0));
        assert_eq!(merge_child(([2.0, 0.0, 0.0], 1.0), ([2.0, 0.0, 0.0], 3.0)), ([2.0, 0.0, 0.0], 3.0));
    }

    /// PartTriMesh::GetMinimumSphere: a mesh whose radius is at least the children's sphere
    /// replaces it outright, so
    /// a child sphere 5 away is lost; a smaller mesh merges: children (0,0,0) r 2 with a mesh
    /// at (4, 0, 0) r 1: d = 4, l2c = ((4 - 2) + 1) / 2 = 1.5, r = 4 + 2 - 1.5 = 4.5, centre
    /// 1.5 / 4 of the way, (1.5, 0, 0).
    #[test]
    fn the_mesh_sphere_replaces_smaller_children_as_expected() {
        assert_eq!(merge_mesh(([5.0, 0.0, 0.0], 1.0), ([0.0; 3], 2.0)), ([0.0; 3], 2.0));
        assert_eq!(merge_mesh(([5.0, 0.0, 0.0], 2.0), ([0.0; 3], 2.0)), ([0.0; 3], 2.0));
        let (c, r) = merge_mesh(([0.0; 3], 2.0), ([4.0, 0.0, 0.0], 1.0));
        assert!(close(c, [1.5, 0.0, 0.0]), "{c:?}");
        assert!((r - 4.5).abs() < 1e-6, "{r}");
        assert_eq!(merge_mesh(([0.0; 3], 3.0), ([1.0, 0.0, 0.0], 1.0)), ([0.0; 3], 3.0));
    }

    /// The sphere rotation skips w = ±1 and otherwise turns as the quaternion does.
    #[test]
    fn the_sphere_rotation_is_the_quaternion_turn() {
        let q = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let r = rotate(q, [1.0, 0.0, 0.0]);
        assert!(close(r, [0.0, 1.0, 0.0]), "{r:?}");
        assert_eq!(rotate(Quat::IDENTITY, [1.0, 2.0, 3.0]), [1.0, 2.0, 3.0]);
    }

    /// walked from the end: doors first, then the other plain Gobs and then the
    /// characters, each far to near; then every Gob with a translucent part (same order among
    /// them); effects last.
    #[test]
    fn gobs_draw_in_the_sort_order_from_the_end() {
        let k = |class: u8, translucent: bool, distance: f32| GobKey { alpha: 1.0, class, translucent, distance };
        let keys = [
            k(CLASS_CHARACTER, false, 3.0), // 0 near character
            k(CLASS_CHARACTER, false, 9.0), // 1 far character
            k(0x20, false, 2.0),            // 2 near placeable
            k(0x20, false, 8.0),            // 3 far placeable
            k(CLASS_DOOR, false, 1.0),      // 4 near door
            k(0, true, 1.0),                // 5 a room Gob with translucent glass, nearest
            k(CLASS_CHARACTER, true, 20.0), // 6 a translucent character
            k(CLASS_EFFECT, false, 30.0),   // 7 an effect
            k(CLASS_DOOR, false, 7.0),      // 8 far door
        ];
        assert_eq!(gob_draw_order(&keys), vec![8, 4, 3, 2, 1, 0, 5, 6, 7]);
    }

    /// compares (the Gob's alpha) before anything else, lower first: a
    /// creature fading or in stealth (alpha 0.5) sorts before even an effect, so it draws
    /// last; equal alphas fall through to the rest of the rules.
    #[test]
    fn a_gob_with_lower_alpha_draws_after_every_other() {
        let k = |alpha: f32, class: u8, translucent: bool, distance: f32| GobKey { alpha, class, translucent, distance };
        let keys = [
            k(0.5, CLASS_CHARACTER, false, 2.0), // 0 a stealthed character, near
            k(1.0, CLASS_EFFECT, false, 30.0),   // 1 an effect
            k(1.0, 0, true, 1.0),                // 2 a translucent room Gob
            k(1.0, CLASS_CHARACTER, false, 3.0), // 3 a plain character
            k(0.25, 0x20, false, 9.0),           // 4 a placeable faded further
        ];
        assert_eq!(gob_draw_order(&keys), vec![3, 2, 1, 0, 4]);
        assert_eq!(gob_cmp(&keys[0], &keys[1]), std::cmp::Ordering::Less);
        assert_eq!(gob_cmp(&keys[1], &keys[0]), std::cmp::Ordering::Greater);
    }

    /// : an insertion sort that moves an item up while the one before it has a
    /// smaller key (`<`): highest first, equal keys in their creation order.
    #[test]
    fn the_registry_sorts_by_falling_alpha_keeping_ties_in_order() {
        let mut items = vec![("a", 1.0), ("glass", 0.49), ("b", 1.0), ("floor", 0.93), ("c", 1.0), ("blip", 0.19), ("floor2", 0.93)];
        registry_sort(&mut items);
        let names: Vec<&str> = items.iter().map(|i| i.0).collect();
        assert_eq!(names, vec!["a", "b", "c", "floor", "floor2", "glass", "blip"]);
    }

    /// internal field (AurTextureBuildAndStoreAll's key): a TPC's header float wins over the TXI
    /// "alphamean" (read before the image); a TGA keeps alphamean; a key still -1.0 becomes
    /// 1.0 for compressed or 3-byte pixels and mean of alpha / 255 otherwise.
    #[test]
    fn the_texture_alpha_key_follows_the_build() {
        use tsl_formats::texture::{PixelFormat, Texture};
        use tsl_formats::txi::Txi;
        let tex = |format: PixelFormat, alpha_test: f32, layer: Vec<u8>, w: u32, h: u32| Texture { width: w, height: h, format, layers: vec![vec![layer]], cube: false, txi: None, alpha_test };
        let none = Txi::default();
        let mean_txi = Txi::parse("alphamean 0.25
");
        let dxt5 = tex(PixelFormat::Dxt5, 0.4901961, vec![0; 16], 4, 4);
        assert_eq!(texture_alpha_mean("tpc", &dxt5, &none), 0.4901961);
        assert_eq!(texture_alpha_mean("tpc", &dxt5, &mean_txi), 0.4901961);
        let unset = tex(PixelFormat::Dxt5, -1.0, vec![0; 16], 4, 4);
        assert_eq!(texture_alpha_mean("tpc", &unset, &none), 1.0);
        // A 2x1 BGRA TGA with alphas 255 and 0: (1.0 + 0.0) / 2.
        let tga = tex(PixelFormat::Bgra, 0.0, vec![1, 2, 3, 255, 4, 5, 6, 0], 2, 1);
        assert_eq!(texture_alpha_mean("tga", &tga, &none), 0.5);
        assert_eq!(texture_alpha_mean("tga", &tga, &mean_txi), 0.25);
        let rgb = tex(PixelFormat::Rgb, 0.0, vec![0; 6], 2, 1);
        assert_eq!(texture_alpha_mean("tga", &rgb, &none), 1.0);
        // The float sum: 3 × (128 / 255) summed as floats, over 3.
        let a = 128.0f64 / 255.0;
        let sum = ((a + ((a + (a + 0.0) as f32 as f64) as f32 as f64)) as f32) as f64;
        assert_eq!(alpha_mean([128u8, 128, 128].into_iter(), 3), (sum / 3.0) as f32);
    }

    #[test]
    fn the_alpha_mean_of_no_pixels_is_expected_nan() {
        assert!(alpha_mean(std::iter::empty(), 0).is_nan());
        assert!(room_gob_sync(&[0; 8], 0, 5, 4).is_nan());
        // Below 4 bytes a pixel: 1; a negative pixel count: 0 / it, a negative zero.
        assert_eq!(room_gob_sync(&[0; 8], 2, 1, 3), 1.0);
        assert_eq!(room_gob_sync(&[0; 8], -1, 1, 4).to_bits(), (-0.0f32).to_bits());
        // Byte 3 of each pixel at the stride: 5 bytes a pixel, alphas 255 and 0.
        assert_eq!(room_gob_sync(&[0, 0, 0, 255, 0, 0, 0, 0, 0, 0], 2, 1, 5), 0.5);
    }

    #[test]
    fn texture_keys_skip_null_and_fold_case() {
        assert_eq!(texture_key(" PER_Kolto "), Some("per_kolto".into()));
        assert_eq!(texture_key("NULL"), None);
        assert_eq!(texture_key(""), None);
    }

    fn real(module: &str) -> Option<(crate::resources::Resources, crate::scene::Scene)> {
        let game = crate::steam_install()?;
        let mut res = crate::resources::Resources::new(&game, Some(module), crate::resources::DEFAULT_TEXTURE_PACK).ok()?;
        let area = crate::area::Area::load(&mut res, module, true).ok()?;
        let scene = crate::scene::Scene::build(&mut res, &area, 0.0);
        Some((res, scene))
    }

    /// 101PER (from the install; skipped without one): 101PER2a keeps only "101PER2aa" (the
    /// kolto tank glass) as its Gob; every other part of it, the tank cabinets with PER_Kolto
    /// among them, is static. The glass draws in the Gob pass after every static part and,
    /// having a part with alpha 0.66 (internal field), after every creature; the static HoloArt
    /// discs take no lights (no 101PER room light has affect dynamic).
    #[test]
    fn the_101per_tank_glass_is_the_room_gob() {
        let Some((_res, scene)) = real("101per") else {
            eprintln!("skipped: no install");
            return;
        };
        let room = scene.instances.iter().position(|i| i.model.name == "101PER2a").expect("101PER2a");
        let inst = &scene.instances[room];
        assert_eq!(inst.gob.node.map(|n| inst.model.nodes[n].name.as_str()), Some("101PER2aa"));
        assert!(inst.gob.translucent);
        let objects: Vec<&str> = scene.items.iter().filter(|i| i.instance == room && i.is_object).map(|i| i.name.as_str()).collect();
        assert_eq!(objects, vec!["dyn_kolto_glass"]);
        let glass = scene.items.iter().position(|i| i.instance == room && i.name == "dyn_kolto_glass").unwrap();
        let kolto = scene
            .items
            .iter()
            .position(|i| i.instance == room && i.material.diffuse_texture.as_ref().is_some_and(|t| t.name.eq_ignore_ascii_case("per_kolto")))
            .expect("a PER_Kolto mesh");
        assert!(!scene.items[kolto].is_object);
        let draws: Vec<(usize, glam::Mat4)> = (0..scene.items.len()).map(|i| (i, glam::Mat4::IDENTITY)).collect();
        let camera = Vec3::new(30.0, 25.0, 11.0);
        let keys = scene.draw_keys(&draws, camera);
        assert!(keys[glass] > keys[kolto], "the glass after the static cabinet");
        for (i, item) in scene.items.iter().enumerate() {
            if scene.instances[item.instance].placed.kind == crate::area::ObjectKind::Creature && !item.material.background {
                assert!(keys[glass] > keys[i], "the glass after the creature part {}", item.name);
            }
        }
        for item in scene.items.iter().filter(|i| !i.is_object && i.grass.is_none() && i.name.starts_with("mesh64")) {
            assert!(scene.lights_for(item, Vec3::ZERO, 1.0).is_empty(), "{} takes no lights", item.name);
        }
    }

    /// The room pass's texture groups from the install (skipped without one): the registry
    /// sort puts every opaque texture (TPC header float 1.0) first, then the rest by falling
    /// mean alpha. 501OND's OND_tr04 (0.710, DXT5) comes after the floors OND_fl07 (0.933) and
    /// OND_fl06 (0.867); 101PER's kolto glass (0.490) after PER_Kolto and the opaque walls.
    #[test]
    fn the_texture_groups_follow_the_registry_sort() {
        let Some((_res, scene)) = real("501ond") else {
            eprintln!("skipped: no install");
            return;
        };
        let o = &scene.texture_order;
        assert!(o.rank("OND_tr04") > o.rank("OND_fl07"));
        assert!(o.rank("OND_fl07") > o.rank("OND_wl02"));
        assert!(o.rank("ond_fl06") > o.rank("ond_fl07"));
        assert!(o.rank("ond_tr04") > o.rank("ond_fl05"));
        assert!(o.rank("ond_tr04") < o.rank("ond_wn02"));
        // Drawn that late it would blend over the walls; it doesn't, because its
        // "bumpyshinytexture CM_ond" fills internal field, so it is drawn environment mapped
        // with the part's alpha.
        let pillar = scene
            .items
            .iter()
            .find(|i| i.material.diffuse_texture.as_ref().is_some_and(|t| t.name == "ond_tr04"))
            .expect("an OND_tr04 mesh");
        assert_eq!(pillar.material.envmap.as_ref().map(|t| t.name.as_str()), Some("cm_ond"));
        assert!(!pillar.material.translucent());
        let Some((_res, scene)) = real("101per") else { return };
        let o = &scene.texture_order;
        assert!(o.rank("per_koltoglass2") > o.rank("per_kolto"));
        assert!(o.rank("per_koltoglass2") > o.rank("per_wn01"));
        assert!(o.rank("per_blip") > o.rank("per_blp2"));
        assert!(o.rank("per_gr01") > o.rank("per_kolto2"));
    }

    /// strcmp, not stricmp: 202TEL13's node "202TEL13A" doesn't make it a Gob.
    #[test]
    fn the_gob_node_name_is_case_sensitive() {
        let Some((_res, scene)) = real("202tel") else {
            eprintln!("skipped: no install");
            return;
        };
        let room = scene.instances.iter().find(|i| i.model.name == "202TEL13").expect("202TEL13");
        assert!(room.model.nodes.iter().any(|n| n.name == "202TEL13A"));
        assert_eq!(room.gob.node, None);
        assert!(scene.items.iter().filter(|i| scene.instances[i.instance].model.name == "202TEL13").all(|i| !i.is_object));
    }

    /// background geometry list (stage 0, no depth writes) holds static room meshes
    /// only. A Gob mesh that ships with `background_geometry = true` (like DOR_PER03's door1/door2)
    /// must still draw in the Gob pass (stage 1, group 1) after the rooms, with depth writes on.
    #[test]
    fn gob_meshes_with_background_flag_stay_in_gob_pass() {
        let mut scene = crate::scene::Scene::blank();
        let make_model = |name: &str, class: &str, bg: u8| {
            let ascii = format!(
                "newmodel {name}\n\
                 classification {class}\n\
                 beginmodelgeom {name}\n\
                 node dummy {name}\n\
                   parent NULL\n\
                 endnode\n\
                 node trimesh {name}_leaf\n\
                   parent {name}\n\
                   background_geometry {bg}\n\
                   verts 3\n\
                     0 0 0\n\
                     1 0 0\n\
                     0 1 0\n\
                   faces 1\n\
                     0 1 2 1 0 0 0 0\n\
                 endnode\n\
                 endmodelgeom {name}\n\
                 donemodel {name}\n"
            );
            std::rc::Rc::new(tsl_formats::mdl::Model::parse_ascii(ascii.as_bytes()).expect("valid ascii mdl"))
        };
        let push_inst = |scene: &mut crate::scene::Scene, kind: crate::area::ObjectKind, model: std::rc::Rc<tsl_formats::mdl::Model>, bg: bool| -> usize {
            let rest = crate::anim::Pose::rest(&model);
            let rest_model = rest.world(&model);
            let gob = GobInfo::new(&model, &rest.local, kind == crate::area::ObjectKind::Room);
            let is_object = gob.is_gob_part(1);
            let inst_idx = scene.instances.len();
            scene.instances.push(crate::scene::Instance {
                placed: crate::area::Placed {
                    kind,
                    object: None,
                    model: model.name.clone(),
                    position: [0.0; 3],
                    facing: 0.0,
                    head: None,
                    head_texture: None,
                    texture: None,
                    tweak_colour: None,
                    animation: None,
                    template: model.name.clone(),
                    weapons: Vec::new(),
                    client: None,
                },
                chain: vec![model.clone()],
                chain_scales: vec![1.0],
                stunt_chain: Vec::new(),
                stunt_scales: Vec::new(),
                visual_slide: None,
                model,
                base: glam::Mat4::IDENTITY,
                attach: None,
                animations: Vec::new(),
                started: 0.0,
                clock: 0.0,
                rate: 1.0,
                weight: 1.0,
                transition: 0.0,
                once: false,
                pose: None,
                overlay: None,
                then: None,
                world: rest_model.clone(),
                model_space: rest_model.clone(),
                skin_local: Vec::new(),
                rest_model,
                rest,
                chunk_of: None,
                scale: 1.0,
                gob_sphere: 1.0,
                client: None,
                gob,
                gob_node: false,
                hidden: false,
                force_visible: false,
                unrendered: false,
                attach_mode: 0,
                pins: Vec::new(),
                pin_points: Vec::new(),
                out_of_place: false,
                anim_base: crate::animbase::AnimBase::default(),
                gob_state: crate::animbase::GobState::default(),
                sight: crate::scene_rooms::Occlusion::default(),
                tilt_up: Vec3::Z,
                hit_cache: std::cell::OnceCell::new(),
                external_control: false,
                trauma: crate::scene::CreatureTrauma::default(),
                severed_limb: None,
                hit_recoil: None,
            });
            let item_idx = scene.items.len();
            scene.items.push(crate::scene::DrawItem {
                instance: inst_idx,
                node: 1,
                name: "leaf".into(),
                geometry: std::rc::Rc::new(crate::scene::Geometry::default()),
                skin: None,
                material: crate::scene::Material {
                    diffuse_texture: None,
                    lightmap: None,
                    envmap: None,
                    blending: crate::scene::Blend::Normal,
                    diffuse: Vec3::ONE,
                    ambient: Vec3::ONE,
                    self_illum: Vec3::ZERO,
                    alpha: 1.0,
                    water_alpha: 1.0,
                    transparency_hint: 0,
                    background: bg,
                    uv_scroll: None,
                    flipbook: None,
                    two_sided: false,
                    ..Default::default()
                },
                is_object,
                tweak: None,
                affected_by_fog: true,
                grass: None,
                dangly: None,
                is_skybox_bg: false,
            });
            item_idx
        };
        let sky = push_inst(&mut scene, crate::area::ObjectKind::Room, make_model("skyroom", "TILE", 1), true);
        let wall = push_inst(&mut scene, crate::area::ObjectKind::Room, make_model("wallroom", "TILE", 0), false);
        let door = push_inst(&mut scene, crate::area::ObjectKind::Door, make_model("dor_per03", "DOOR", 1), true);
        let draws = vec![(sky, glam::Mat4::IDENTITY), (wall, glam::Mat4::IDENTITY), (door, glam::Mat4::IDENTITY)];
        let keys = scene.draw_keys(&draws, Vec3::ZERO);
        assert_eq!((keys[sky].0, keys[sky].1), (0, 0), "static room background stays stage 0");
        assert_eq!((keys[wall].0, keys[wall].1), (1, 0), "static room mesh stays stage 1 group 0");
        assert_eq!((keys[door].0, keys[door].1), (1, 1), "Gob door with background=true stays in Gob pass stage 1 group 1");
        assert!(keys[door] > keys[wall], "door draws after the room behind it");
    }
}
