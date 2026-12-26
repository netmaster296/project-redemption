//! Binary models: the MDL/MDX pair every creature, placeable, door, area room, weapon and
//! visual effect is drawn from.
//!
//! The.mdl holds a 12-byte wrapper (a zero word that marks the file as binary rather than
//! ASCII, then the sizes of the model data and of the.mdx) followed by the model data, which
//! is the engine's in-memory layout: InputBinary::Read copies it whole, and
//! InputBinary::Reset and ResetMdlNode turn every offset in it into a
//! pointer by adding the base address. Offsets below are relative to the model data, after
//! the wrapper. The.mdx holds the per-vertex rows of the meshes; Reset copies all of it into
//! one vertex buffer.
//!
//! The model data is:
//! - the geometry header (80 bytes, shared with animations): two function-pointer words, the
//! name, the root node, the node count and the geometry type (2 model, 5 animation)
//! - the model header: classification, bounding box, radius, animation scale, supermodel
//! the animations and the node-name table
//! - the node tree: each node is an 80-byte header (type flags, name index, position
//! orientation, children, controllers) followed by the part its type adds (light, emitter
//! reference, mesh, and for meshes the skin, animmesh, dangly, AABB or lightsaber part)
//! - each animation: a geometry header, its length, transition time, root and events, and a
//! node tree of its own whose nodes carry the keys for the model's nodes of the same name.
//!
//! # KOTOR I
//!
//! The function-pointer words are where the two games' files differ visibly: they are the
//! addresses of the model compiler's own methods, so each game's files carry its compiler's
//! values (see [`Game`]). The engine never reads them (Reset overwrites them), and it never
//! checks which game a file is from, so KOTOR II reads a KOTOR I model's meshes 8 bytes off
//! KOTOR I models have to be rebuilt in this layout before the game can use them. This
//! reader takes the layout from those words: KOTOR I's values select KOTOR I's layout and
//! anything else is read as KOTOR II does. The values are the ones community tools
//! (kotorblender) document, and every file agrees: all 3,543 binary models of the KOTOR II
//! install carry KOTOR II's, all 3,072 of the KOTOR I install (Steam) carry KOTOR I's, and
//! the KOTOR I ones read in KOTOR I's layout with every mesh's MDX positions equal to its
//! MDL vertices and its MDX rows ending in the end row, as in KOTOR II's.
//!
//! [`Model::write`] writes a model back in either layout, and [`Model::for_game`] gives a
//! model the other game's layout and words: that is the whole conversion of a KOTOR I model
//! for KOTOR II (the MDX is the same in both games).

pub mod ascii;
mod ascii_finish;
pub mod ascii_scan;
mod ascii_write;
mod controller;
mod mesh;
mod write;

use std::collections::HashSet;

use crate::bytes::{Reader, slice};
use crate::{Result, bad, text};

pub use ascii::{AsciiOptions, CLASSIFICATIONS, parse_ascii};
pub use ascii_write::{RoundTrip, Tally, compare as compare_round_trip, write_ascii};
pub use controller::{Controller, controller_name, pack_quaternion, unpack_quaternion};
pub use mesh::{
    AabbNode, AnimMesh, Dangly, Face, Lightsaber, Mesh, MeshKind, Skin, VertexData, VertexLayout,
};

pub type Vec3 = [f32; 3];
/// A rotation as (w, x, y, z), the order node headers store it in.
pub type Quat = [f32; 4];

/// The wrapper before the model data: a zero word, the model data's size, the MDX's size.
pub const WRAPPER_SIZE: usize = 12;

const GEOMETRY_HEADER_SIZE: usize = 0x50;
const NODE_HEADER_SIZE: usize = 0x50;
const EVENT_SIZE: usize = 36;
/// Deeper node trees than this are treated as malformed.
const MAX_DEPTH: usize = 256;

/// `geometry_type` of a model and of an animation (MaxTree::AsModel and
/// AsAnimation test the low seven bits; the loader sets the top bit).
pub const MODEL_GEOMETRY: u8 = 2;
pub const ANIMATION_GEOMETRY: u8 = 5;

/// Node type flags. A node's type is one of the combinations ResetMdlNode accepts: a header
/// alone (dummy), or the header with a light, emitter, camera, reference, trigger or mesh
/// part, and a mesh with at most one of skin, animmesh, dangly, AABB or lightsaber.
pub const NODE_HEADER: u16 = 0x1;
pub const NODE_LIGHT: u16 = 0x2;
pub const NODE_EMITTER: u16 = 0x4;
pub const NODE_CAMERA: u16 = 0x8;
pub const NODE_REFERENCE: u16 = 0x10;
pub const NODE_MESH: u16 = 0x20;
pub const NODE_SKIN: u16 = 0x40;
pub const NODE_ANIM: u16 = 0x80;
pub const NODE_DANGLY: u16 = 0x100;
pub const NODE_AABB: u16 = 0x200;
pub const NODE_TRIGGER: u16 = 0x400;
pub const NODE_SABER: u16 = 0x800;

/// Every node type the engine loads, with the name the ASCII format gives it.
pub const NODE_TYPES: [(u16, &str); 12] = [
    (NODE_HEADER, "dummy"),
    (NODE_HEADER | NODE_LIGHT, "light"),
    (NODE_HEADER | NODE_EMITTER, "emitter"),
    (NODE_HEADER | NODE_CAMERA, "camera"),
    (NODE_HEADER | NODE_REFERENCE, "reference"),
    (NODE_HEADER | NODE_TRIGGER, "trigger"),
    (NODE_HEADER | NODE_MESH, "trimesh"),
    (NODE_HEADER | NODE_MESH | NODE_SKIN, "skin"),
    (NODE_HEADER | NODE_MESH | NODE_ANIM, "animmesh"),
    (NODE_HEADER | NODE_MESH | NODE_DANGLY, "danglymesh"),
    (NODE_HEADER | NODE_MESH | NODE_AABB, "aabb"),
    (NODE_HEADER | NODE_MESH | NODE_SABER, "lightsaber"),
];

/// The name of a node type, or None if the engine doesn't load nodes of that type.
pub fn node_type_name(flags: u16) -> Option<&'static str> {
    NODE_TYPES.iter().find(|(f, _)| *f == flags).map(|(_, name)| *name)
}

/// Which game's model compiler wrote a file, from the first function-pointer word of the
/// model's geometry header.
///
/// The words in each game's files (every one of the KOTOR II install's 3,543 models and
/// the KOTOR I install's 3,072 agrees):
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Game {
    Kotor1,
    Kotor2,
}

impl Game {
    pub const KOTOR2_MODEL: [u32; 2] = [0x416310, 0x405600];
    pub const KOTOR1_MODEL: [u32; 2] = [0x413670, 0x405520];
    pub const KOTOR2_ANIMATION: [u32; 2] = [0x416190, 0x4503b0];
    pub const KOTOR1_ANIMATION: [u32; 2] = [0x4134f0, 0x43ece0];

    /// KOTOR I for KOTOR I's value; anything else is read as KOTOR II reads it.
    pub fn detect(function_pointer: u32) -> Game {
        if function_pointer == Game::KOTOR1_MODEL[0] { Game::Kotor1 } else { Game::Kotor2 }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    /// The game whose layout the file was read with.
    pub game: Game,
    /// The geometry header's two function-pointer words, as stored.
    pub function_pointers: [u32; 2],
    pub name: String,
    /// What the model is for, by the names community tools give the values: 0 other (area
    /// rooms are 0), 1 effect, 2 "tile" (a few effects and a door in the game's files),
    /// 4 character, 8 door, 0x10 lightsaber, 0x20 placeable, 0x40 flyer (only c_brith).
    pub classification: u8,
    pub subclassification: u8,
    /// The byte after `subclassification`; always 0 in the game's files.
    pub unknown: u8,
    /// Whether area fog applies to the model.
    pub affected_by_fog: bool,
    /// The geometry header's node count: the number of nodes in a model without a
    /// supermodel; with one, more than every `supernode` number (it counts across the
    /// supermodel chain).
    pub node_count: u32,
    /// Stored as 0 in every file; the engine counts the model's references here.
    pub child_model_count: u32,
    pub bounding_box: [Vec3; 2],
    pub radius: f32,
    /// Scales the position keys of animations played on the model ( multiplies
    /// position controllers by it).
    pub animation_scale: f32,
    /// The model whose animations this one uses (and whose nodes its own nodes extend), if
    /// any; files store "NULL" for none.
    pub supermodel: Option<String>,
    /// The node the model header's points at, below which the engine animates
    /// : neck_g in the head
    /// models (PFHC06, PMHC01,...), the root node in the bodies and every other model.
    pub head_root: Option<usize>,
    /// Where the model's rows start in the MDX, and how many bytes of the MDX it uses.
    pub mdx_offset: u32,
    pub mdx_size: u32,
    /// The node-name table: the nodes of the model and of its animations name themselves by
    /// index into it. It has one name per model node, plus any names only animations use
    /// (door models animate a few nodes they lack).
    pub names: Vec<String>,
    /// The node tree, root first; each node lists its children by index.
    pub nodes: Vec<Node>,
    pub animations: Vec<Animation>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Animation {
    /// The geometry header's two function-pointer words, as stored.
    pub function_pointers: [u32; 2],
    pub name: String,
    /// Seconds.
    pub length: f32,
    /// Seconds spent blending in from the previous animation.
    pub transition: f32,
    /// The node the animation is rooted at (usually the model's root).
    pub root: String,
    /// The geometry header's node count; the model's name count in all but a few door
    /// models.
    pub node_count: u32,
    pub events: Vec<Event>,
    /// The animation's own node tree, root first. Its nodes name the model nodes they move;
    /// their controllers hold the keys.
    pub nodes: Vec<Node>,
}

/// A named moment in an animation (footsteps, hits, sounds) the engine reports to the
/// object playing it.
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub time: f32,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    /// The type flags ([`NODE_TYPES`]).
    pub flags: u16,
    /// The node's number across the model and its supermodel chain. Equal to `name_index` in
    /// the game's models without a supermodel (models rebuilt by mod tools number them
    /// otherwise).
    pub supernode: u16,
    /// Index into the model's name table.
    pub name_index: u16,
    pub name: String,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    /// Relative to the parent.
    pub position: Vec3,
    pub orientation: Quat,
    pub controllers: Vec<Controller>,
    pub part: Part,
}

/// What a node's type adds to the header.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    /// Dummy, camera and trigger nodes have no more than the header.
    None,
    Light(Light),
    Emitter(Box<Emitter>),
    Reference(Reference),
    Mesh(Box<Mesh>),
}

impl Node {
    pub fn type_name(&self) -> &'static str {
        node_type_name(self.flags).unwrap_or("?")
    }

    pub fn mesh(&self) -> Option<&Mesh> {
        match &self.part {
            Part::Mesh(mesh) => Some(mesh),
            _ => None,
        }
    }

    /// The controller of type `kind`, if the node has one.
    pub fn controller(&self, kind: u32) -> Option<&Controller> {
        self.controllers.iter().find(|c| c.kind == kind)
    }
}

/// A light (header 0x50..0xac; MdlNodeLight::InternalParseField names the fields).
#[derive(Clone, Debug, PartialEq)]
pub struct Light {
    pub flare_radius: f32,
    pub flare_sizes: Vec<f32>,
    pub flare_positions: Vec<f32>,
    pub flare_color_shifts: Vec<Vec3>,
    pub flare_textures: Vec<String>,
    pub priority: u32,
    pub ambient_only: u32,
    pub dynamic_type: u32,
    pub affect_dynamic: u32,
    pub shadow: u32,
    pub generate_flare: u32,
    pub fading: u32,
}

/// A particle emitter (header 0x50..0x130; MdlNodeEmitter::InternalParseField names the
/// fields). Most of its settings are controllers.
#[derive(Clone, Debug, PartialEq)]
pub struct Emitter {
    pub dead_space: f32,
    pub blast_radius: f32,
    pub blast_length: f32,
    pub branch_count: u32,
    pub control_point_smoothing: u32,
    pub x_grid: u32,
    pub y_grid: u32,
    pub spawn_type: u32,
    pub update: String,
    pub render: String,
    pub blend: String,
    pub texture: String,
    pub chunk_name: String,
    pub two_sided_texture: u32,
    pub looping: u32,
    pub render_order: u16,
    pub frame_blending: bool,
    pub depth_texture: String,
    /// [`EMITTER_FLAGS`] bits.
    pub flags: u32,
}

/// The emitter flag bits and their ASCII names (set by.. from
/// MdlNodeEmitter's parser). "random" sets two bits.
pub const EMITTER_FLAGS: [(u32, &str); 13] = [
    (0x1, "p2p"),
    (0x2, "p2p_sel"),
    (0x4, "affectedByWind"),
    (0x8, "m_isTinted"),
    (0x10, "bounce"),
    (0x20, "random"),
    (0x40, "inherit"),
    (0x80, "inheritvel"),
    (0x100, "inherit_local"),
    (0x200, "splat"),
    (0x400, "inherit_part"),
    (0x800, "depth_texture"),
    (0x1000, "random (second bit)"),
];

/// A reference node: another model drawn at the node.
#[derive(Clone, Debug, PartialEq)]
pub struct Reference {
    pub model: String,
    pub reattachable: u32,
}

impl Model {
    /// Reads a model from its .mdl and .mdx bytes (an empty MDX for models without one).
    pub fn parse(mdl: &[u8], mdx: &[u8]) -> Result<Model> {
        let mut r = Reader::new(mdl);
        let binary = r.u32()?;
        if binary != 0 {
            return Err(bad("MDL: not a binary model (ASCII models start with text)"));
        }
        let mdl_size = r.usize()?;
        let _mdx_size = r.usize()?;
        let data = slice(mdl, WRAPPER_SIZE, mdl_size, "MDL model data")?;
        // Per-mesh vertex rows are bounds-checked directly against `mdx.len()` in `mesh::read_rows`.
        // Some KOTOR II / TSLRCM mod compilers emit a wrapper `mdx_size` that disagrees with the
        // actual `.mdx` byte length (e.g. omitting the trailing 1e7 end-marker row); retail KOTOR II
        // reads per-mesh MDX offsets without rejecting a wrapper-length mismatch.
        let geometry = Geometry::read(data, 0)?;
        if geometry.kind & 0x7f != MODEL_GEOMETRY {
            return Err(bad(format!("MDL: geometry type {} is not a model", geometry.kind)));
        }
        let game = Game::detect(geometry.function_pointers[0]);

        let mut r = Reader::at(data, GEOMETRY_HEADER_SIZE);
        let classification = r.u8()?;
        let subclassification = r.u8()?;
        let unknown = r.u8()?;
        let affected_by_fog = r.u8()? != 0;
        let child_model_count = r.u32()?;
        let (animations_at, animation_count) = array(&mut r)?;
        let _supermodel_pointer = r.u32()?;
        let bounding_box = [vec3(&mut r)?, vec3(&mut r)?];
        let radius = r.f32()?;
        let animation_scale = r.f32()?;
        let supermodel = fixed_string(r.take(32)?);
        let head_root_at = r.usize()?;
        let mdx_offset = r.u32()?;
        let mdx_used = r.u32()?;
        let _mdx_pointer = r.u32()?;
        let (names_at, name_count) = array(&mut r)?;

        let mut t = table(data, "name table", names_at, name_count, 4)?;
        let names = (0..name_count).map(|_| c_string(data, t.usize()?)).collect::<Result<Vec<_>>>()?;

        let file = File { data, mdx, game, names: &names };
        let (nodes, offsets) = file.read_tree(geometry.root)?;
        let head_root = match head_root_at {
            0 => None,
            at => Some(offsets.iter().position(|&o| o == at).ok_or_else(|| {
                bad(format!("MDL: head root {at:#x} is not one of the model's nodes"))
            })?),
        };

        let mut t = table(data, "animation list", animations_at, animation_count, 4)?;
        let animations = (0..animation_count).map(|_| file.read_animation(t.usize()?)).collect::<Result<Vec<_>>>()?;

        let supermodel = Some(supermodel).filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("NULL"));
        Ok(Model {
            game,
            function_pointers: geometry.function_pointers,
            name: geometry.name,
            classification,
            subclassification,
            unknown,
            affected_by_fog,
            node_count: geometry.node_count,
            child_model_count,
            bounding_box,
            radius,
            animation_scale,
            supermodel,
            head_root,
            mdx_offset,
            mdx_size: mdx_used,
            names,
            nodes,
            animations,
        })
    }

    /// The model's nodes in tree order with their depth below the root.
    pub fn walk(&self) -> Vec<(usize, usize)> {
        walk(&self.nodes)
    }

    /// The model node with this name, matched case-insensitively.
    pub fn find(&self, name: &str) -> Option<usize> {
        self.nodes.iter().position(|n| n.name.eq_ignore_ascii_case(name))
    }

    /// The transform from node `index`'s space to the model's: its position and orientation
    /// composed with its parents', as a column-major 4x4 matrix.
    pub fn node_transform(&self, index: usize) -> [[f32; 4]; 4] {
        let mut chain = Vec::new();
        let mut at = Some(index);
        while let Some(i) = at.filter(|&i| i < self.nodes.len() && chain.len() <= self.nodes.len()) {
            chain.push(i);
            at = self.nodes[i].parent;
        }
        chain.iter().rev().fold(IDENTITY, |m, &i| {
            let node = &self.nodes[i];
            multiply(&m, &local_transform(node.position, node.orientation))
        })
    }

    /// Problems the engine would not stop at but a renderer should know of: faces or index
    /// lists naming vertices past the mesh's, and index lists that disagree with the faces.
    /// Empty for every model in the game's files.
    pub fn check(&self) -> Vec<String> {
        let mut problems = Vec::new();
        for node in &self.nodes {
            if let Some(mesh) = node.mesh() {
                mesh.check(&node.name, &mut problems);
            }
        }
        problems
    }

    /// Animation nodes naming no node of the model, as (animation, node name): their keys
    /// move nothing. Door models in the game's files have some (their walkmesh and "trans"
    /// nodes), which is why the name table can be longer than the node list.
    pub fn unmatched_animation_nodes(&self) -> Vec<(&str, &str)> {
        let mut unmatched = Vec::new();
        for anim in &self.animations {
            for node in &anim.nodes {
                if self.find(&node.name).is_none() {
                    unmatched.push((anim.name.as_str(), node.name.as_str()));
                }
            }
        }
        unmatched
    }
}

/// The fields of the 80-byte geometry header the reader uses.
struct Geometry {
    function_pointers: [u32; 2],
    name: String,
    root: usize,
    node_count: u32,
    kind: u8,
}

impl Geometry {
    fn read(data: &[u8], at: usize) -> Result<Geometry> {
        let mut r = Reader::at(data, at);
        let function_pointers = [r.u32()?, r.u32()?];
        let name = fixed_string(r.take(32)?);
        let root = r.usize()?;
        let node_count = r.u32()?;
        r.take(24)?; // two runtime arrays
        let _references = r.u32()?;
        let kind = r.u8()?;
        Ok(Geometry { function_pointers, name, root, node_count, kind })
    }
}

/// The model data being read, with what node parsing needs.
struct File<'a> {
    data: &'a [u8],
    mdx: &'a [u8],
    game: Game,
    names: &'a [String],
}

impl File<'_> {
    fn read_animation(&self, at: usize) -> Result<Animation> {
        let geometry = Geometry::read(self.data, at)?;
        if geometry.kind & 0x7f != ANIMATION_GEOMETRY {
            return Err(bad(format!("MDL: animation at {at:#x} has geometry type {}", geometry.kind)));
        }
        let mut r = Reader::at(self.data, at + GEOMETRY_HEADER_SIZE);
        let length = r.f32()?;
        let transition = r.f32()?;
        let root = fixed_string(r.take(32)?);
        let (events_at, event_count) = array(&mut r)?;
        let mut t = table(self.data, "animation events", events_at, event_count, EVENT_SIZE)?;
        let events = (0..event_count)
            .map(|_| Ok(Event { time: t.f32()?, name: fixed_string(t.take(32)?) }))
            .collect::<Result<Vec<_>>>()?;
        let (nodes, _) = self
            .read_tree(geometry.root)
            .map_err(|e| bad(format!("animation {}: {e}", geometry.name)))?;
        Ok(Animation {
            function_pointers: geometry.function_pointers,
            name: geometry.name,
            length,
            transition,
            root,
            node_count: geometry.node_count,
            events,
            nodes,
        })
    }

    /// Reads the tree under `root` depth first, children in order. Returns the nodes and
    /// each one's offset. A node reached twice (a cycle, or two parents) is an error.
    fn read_tree(&self, root: usize) -> Result<(Vec<Node>, Vec<usize>)> {
        let mut nodes: Vec<Node> = Vec::new();
        let mut offsets = Vec::new();
        let mut seen = HashSet::new();
        // (offset, parent index, depth); children are pushed reversed to keep their order.
        let mut stack = vec![(root, None, 0)];
        while let Some((at, parent, depth)) = stack.pop() {
            if !seen.insert(at) {
                return Err(bad(format!("MDL: node at {at:#x} is reached twice (the tree has a cycle)")));
            }
            if depth > MAX_DEPTH {
                return Err(bad(format!("MDL: node tree deeper than {MAX_DEPTH}")));
            }
            let (mut node, children) = self.read_node(at).map_err(|e| bad(format!("node at {at:#x}: {e}")))?;
            let index = nodes.len();
            node.parent = parent;
            if let Some(p) = parent {
                nodes[p].children.push(index);
            }
            nodes.push(node);
            offsets.push(at);
            stack.extend(children.into_iter().rev().map(|child| (child, Some(index), depth + 1)));
        }
        Ok((nodes, offsets))
    }

    /// One node and its children's offsets.
    fn read_node(&self, at: usize) -> Result<(Node, Vec<usize>)> {
        let data = self.data;
        let mut r = Reader::at(data, at);
        let flags = r.u16()?;
        let supernode = r.u16()?;
        let name_index = r.u16()?;
        let _padding = r.u16()?;
        let _geometry = r.u32()?;
        let _parent = r.u32()?;
        let position = vec3(&mut r)?;
        let orientation = [r.f32()?, r.f32()?, r.f32()?, r.f32()?];
        let (children_at, child_count) = array(&mut r)?;
        let (controllers_at, controller_count) = array(&mut r)?;
        let (values_at, value_count) = array(&mut r)?;

        let name = self
            .names
            .get(name_index as usize)
            .cloned()
            .ok_or_else(|| bad(format!("name index {name_index} past the {} names", self.names.len())))?;
        let type_name = node_type_name(flags).ok_or_else(|| bad(format!("{name}: unknown node type {flags:#x}")))?;
        let mut t = table(data, "children", children_at, child_count, 4)?;
        let children = (0..child_count).map(|_| t.usize()).collect::<Result<Vec<_>>>()?;
        let mut t = table(data, "controller data", values_at, value_count, 4)?;
        let values = (0..value_count).map(|_| t.u32()).collect::<Result<Vec<_>>>()?;
        let mut t = table(data, "controllers", controllers_at, controller_count, controller::SIZE)?;
        let controllers = (0..controller_count)
            .map(|_| Controller::read(&mut t, &values))
            .collect::<Result<Vec<_>>>()
            .map_err(|e| bad(format!("{name}: {e}")))?;

        let body = at + NODE_HEADER_SIZE;
        let part = if flags & NODE_LIGHT != 0 {
            Part::Light(self.read_light(body)?)
        } else if flags & NODE_EMITTER != 0 {
            Part::Emitter(Box::new(read_emitter(data, body)?))
        } else if flags & NODE_REFERENCE != 0 {
            let mut r = Reader::at(data, body);
            Part::Reference(Reference { model: fixed_string(r.take(32)?), reattachable: r.u32()? })
        } else if flags & NODE_MESH != 0 {
            let mesh = mesh::read(data, self.mdx, body, flags, self.game);
            Part::Mesh(Box::new(mesh.map_err(|e| bad(format!("{type_name} {name}: {e}")))?))
        } else {
            Part::None
        };
        let node = Node {
            flags,
            supernode,
            name_index,
            name,
            parent: None,
            children: Vec::new(),
            position,
            orientation,
            controllers,
            part,
        };
        Ok((node, children))
    }

    fn read_light(&self, at: usize) -> Result<Light> {
        let data = self.data;
        let mut r = Reader::at(data, at);
        let flare_radius = r.f32()?;
        let _unknown = array(&mut r)?;
        let (sizes_at, sizes) = array(&mut r)?;
        let (positions_at, positions) = array(&mut r)?;
        let (shifts_at, shifts) = array(&mut r)?;
        let (textures_at, textures) = array(&mut r)?;
        let mut t = table(data, "flare sizes", sizes_at, sizes, 4)?;
        let flare_sizes = (0..sizes).map(|_| t.f32()).collect::<Result<_>>()?;
        let mut t = table(data, "flare positions", positions_at, positions, 4)?;
        let flare_positions = (0..positions).map(|_| t.f32()).collect::<Result<_>>()?;
        let mut t = table(data, "flare colour shifts", shifts_at, shifts, 12)?;
        let flare_color_shifts = (0..shifts).map(|_| vec3(&mut t)).collect::<Result<_>>()?;
        let mut t = table(data, "flare textures", textures_at, textures, 4)?;
        let flare_textures = (0..textures).map(|_| c_string(data, t.usize()?)).collect::<Result<_>>()?;
        Ok(Light {
            flare_radius,
            flare_sizes,
            flare_positions,
            flare_color_shifts,
            flare_textures,
            priority: r.u32()?,
            ambient_only: r.u32()?,
            dynamic_type: r.u32()?,
            affect_dynamic: r.u32()?,
            shadow: r.u32()?,
            generate_flare: r.u32()?,
            fading: r.u32()?,
        })
    }
}

fn read_emitter(data: &[u8], at: usize) -> Result<Emitter> {
    let mut r = Reader::at(data, at);
    Ok(Emitter {
        dead_space: r.f32()?,
        blast_radius: r.f32()?,
        blast_length: r.f32()?,
        branch_count: r.u32()?,
        control_point_smoothing: r.u32()?,
        x_grid: r.u32()?,
        y_grid: r.u32()?,
        spawn_type: r.u32()?,
        update: fixed_string(r.take(32)?),
        render: fixed_string(r.take(32)?),
        blend: fixed_string(r.take(32)?),
        texture: fixed_string(r.take(32)?),
        chunk_name: fixed_string(r.take(16)?),
        two_sided_texture: r.u32()?,
        looping: r.u32()?,
        render_order: r.u16()?,
        frame_blending: r.u8()? != 0,
        depth_texture: fixed_string(r.take(32)?),
        flags: {
            r.u8()?; // padding
            r.u32()?
        },
    })
}

/// Nodes in tree order (children in order) with their depth.
fn walk(nodes: &[Node]) -> Vec<(usize, usize)> {
    let mut order = Vec::with_capacity(nodes.len());
    let mut stack = if nodes.is_empty() { vec![] } else { vec![(0, 0)] };
    // The reader builds trees; the bound only keeps a hand-made cyclic one from looping.
    while let Some((i, depth)) = stack.pop().filter(|_| order.len() < nodes.len()) {
        order.push((i, depth));
        stack.extend(nodes[i].children.iter().rev().filter(|&&c| c < nodes.len()).map(|&c| (c, depth + 1)));
    }
    order
}

const IDENTITY: [[f32; 4]; 4] = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];

/// Rotation by `q` (w, x, y, z) then translation by `p`, column-major.
fn local_transform(p: Vec3, q: Quat) -> [[f32; 4]; 4] {
    let [w, x, y, z] = q;
    let len = (w * w + x * x + y * y + z * z).sqrt();
    let [w, x, y, z] = if len > 0.0 { [w / len, x / len, y / len, z / len] } else { [1.0, 0.0, 0.0, 0.0] };
    [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y + w * z), 2.0 * (x * z - w * y), 0.0],
        [2.0 * (x * y - w * z), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z + w * x), 0.0],
        [2.0 * (x * z + w * y), 2.0 * (y * z - w * x), 1.0 - 2.0 * (x * x + y * y), 0.0],
        [p[0], p[1], p[2], 1.0],
    ]
}

fn multiply(a: &[[f32; 4]; 4], b: &[[f32; 4]; 4]) -> [[f32; 4]; 4] {
    std::array::from_fn(|col| std::array::from_fn(|row| (0..4).map(|k| a[k][row] * b[col][k]).sum()))
}

/// Applies a column-major transform to a point.
pub fn transform_point(m: &[[f32; 4]; 4], p: Vec3) -> Vec3 {
    std::array::from_fn(|row| m[0][row] * p[0] + m[1][row] * p[1] + m[2][row] * p[2] + m[3][row])
}

/// Applies a transform's rotation to a direction.
pub fn transform_direction(m: &[[f32; 4]; 4], v: Vec3) -> Vec3 {
    std::array::from_fn(|row| m[0][row] * v[0] + m[1][row] * v[1] + m[2][row] * v[2])
}

/// An array definition: offset, count and capacity (the capacity is the runtime
/// CExoArrayList's and equals the count in files).
fn array(r: &mut Reader) -> Result<(usize, usize)> {
    let at = r.usize()?;
    let count = r.usize()?;
    r.u32()?;
    Ok((at, count))
}

/// `count` records of `size` bytes at `at`, or an error naming `what` if they run past the
/// end. An empty table may have any offset.
fn table<'a>(data: &'a [u8], what: &str, at: usize, count: usize, size: usize) -> Result<Reader<'a>> {
    if count == 0 {
        return Ok(Reader::new(&[]));
    }
    let len = count.checked_mul(size).ok_or_else(|| bad(format!("MDL {what}: count {count} too large")))?;
    Ok(Reader::new(slice(data, at, len, &format!("MDL {what}"))?))
}

/// A NUL-padded name field.
fn fixed_string(raw: &[u8]) -> String {
    let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
    text::decode(&raw[..end])
}

/// The NUL-terminated string at `at`.
fn c_string(data: &[u8], at: usize) -> Result<String> {
    let rest = data.get(at..).ok_or_else(|| bad(format!("MDL: string at {at:#x} is past the end")))?;
    let end = rest.iter().position(|&b| b == 0).ok_or_else(|| bad(format!("MDL: string at {at:#x} has no end")))?;
    Ok(text::decode(&rest[..end]))
}

fn vec3(r: &mut Reader) -> Result<Vec3> {
    Ok([r.f32()?, r.f32()?, r.f32()?])
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod ascii_tests;
