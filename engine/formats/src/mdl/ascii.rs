//! ASCII models: the text form of a model, read the way the game's ASCII loader reads it.
//!
//! This module is that code, ported offset for offset in the game's order, under the top-level
//! commands the community's tools (MDLOps, kotorblender) write, which are ours, not the game's:
//!
//! text
//! newmodel NAME
//! setsupermodel NAME SUPERMODEL|NULL
//! classification other|effect|tile|character|door|lightsaber|placeable|flyer|NUMBER
//! subclassification N (ours: the model header's byte after the classification)
//! ignorefog 0|1
//! setanimationscale F
//! headlink NODE (ours: the model header's head root; the root node otherwise)
//! beginmodelgeom NAME
//! bmin X Y Z / bmax X Y Z / radius R
//! node TYPE NAME... endnode
//! endmodelgeom NAME
//! newanim ANIM NAME
//! length L / transtime T / animroot NODE / event TIME NAME
//! node TYPE NAME... endnode
//! doneanim ANIM NAME
//! donemodel NAME
//!
//! Lines inside a node are read raw, as AurResGetNextLine
//! returns them: comments are not skipped and line ends are kept (they end every word anyway).
//!
//! section 4 lists the quirks kept here.

use super::ascii_scan::*;
use super::*;

pub use super::ascii_finish::Built;
pub use super::ascii_scan::{AsciiFace, SkinWeight};

/// the game's switches the parser reads.
#[derive(Clone, Copy, Debug)]
pub struct AsciiOptions {
    /// : orientation keys are packed into one word each, unless the
    /// model's subclassification has bit 2.
    pub compress_quaternions: bool,
    /// (1): runs of three equal orientation keys lose their middle key.
    pub reduce_keys: bool,
    /// : skip every field but `parent`, and the finishing.
    pub skip_geometry: bool,
}

impl Default for AsciiOptions {
    fn default() -> Self {
        AsciiOptions { compress_quaternions: true, reduce_keys: true, skip_geometry: false }
    }
}

/// A controller as AddGenericController* writes it (16 bytes) before the model is assembled.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RawController {
    pub kind: u32,
    pub target: u16,
    pub rows: u16,
    pub time_index: u16,
    pub data_index: u16,
    pub columns: u8,
}

/// The emitter fields as the parser writes them (MdlNodeEmitter, 0x50..0x130).
#[derive(Clone, Debug, Default)]
pub struct AsciiEmitter {
    pub dead_space: f32,
    pub blast_radius: f32,
    pub blast_length: f32,
    pub branch_count: i32,
    pub control_point_smoothing: i32,
    pub x_grid: i32,
    pub y_grid: i32,
    pub spawn_type: i32,
    pub update: Vec<u8>,
    pub render: Vec<u8>,
    pub blend: Vec<u8>,
    pub texture: Vec<u8>,
    pub chunk_name: Vec<u8>,
    pub two_sided_texture: i32,
    pub looping: i32,
    pub render_order: u16,
    pub frame_blending: bool,
    pub depth_texture: Vec<u8>,
    pub flags: u32,
}

/// The light fields (MdlNodeLight, 0x50..0xac), with the constructor's defaults.
#[derive(Clone, Debug)]
pub struct AsciiLight {
    pub flare_radius: f32,
    pub flare_sizes: Vec<f32>,
    pub flare_positions: Vec<f32>,
    pub flare_color_shifts: Vec<[f32; 3]>,
    pub textures: Vec<Vec<u8>>,
    pub priority: i32,
    pub ambient_only: i32,
    pub dynamic_type: i32,
    pub affect_dynamic: i32,
    pub shadow: i32,
    pub generate_flare: i32,
    pub fading: i32,
}

impl Default for AsciiLight {
    /// MdlNodeLight::MdlNodeLight.
    fn default() -> Self {
        AsciiLight {
            flare_radius: 0.0,
            flare_sizes: Vec::new(),
            flare_positions: Vec::new(),
            flare_color_shifts: Vec::new(),
            textures: Vec::new(),
            priority: 5,
            ambient_only: 0,
            dynamic_type: 1,
            affect_dynamic: 1,
            shadow: 1,
            generate_flare: 0,
            fading: 1,
        }
    }
}

/// A node of a walkmesh's AABB tree as reads it.
#[derive(Clone, Debug, Default)]
pub struct AsciiAabb {
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub face: i32,
    pub split: u32,
    pub children: [Option<Box<AsciiAabb>>; 2],
}

/// A mesh node's fields (MdlNodeTriMesh 0x50..0x1a4 and the parts after it), with the parse-time
/// lists of the game's temporary block the finishing builds the mesh from.
#[derive(Clone, Debug)]
pub struct AsciiMesh {
    pub texture0: Vec<u8>,
    pub texture1: Vec<u8>,
    pub diffuse: [f32; 3],
    pub ambient: [f32; 3],
    pub transparency_hint: i32,
    pub shadow: bool,
    pub beaming: bool,
    pub render: bool,
    pub rotate_texture: bool,
    pub lightmapped: bool,
    pub background: bool,
    pub dirt_enabled: bool,
    pub dirt_texture: u16,
    pub dirt_worldspace: u16,
    pub hologram: bool,
    pub bmin: [f32; 3],
    pub bmax: [f32; 3],
    pub radius: f32,
    pub average: [f32; 3],
    pub animate_uv: i32,
    pub uv_direction: [f32; 2],
    pub uv_jitter: f32,
    pub uv_jitter_speed: f32,
    pub verts: Vec<[f32; 3]>,
    pub tverts: [Vec<[f32; 3]>; 4],
    pub colors: Vec<[f32; 3]>,
    /// faces.
    pub faces: Vec<AsciiFace>,
    /// The ASCII lists the binary header's index arrays come from (vertexindicescount
    /// leftoverfaces, vertexindices ); the finishing appends to them.
    pub index_counts: Vec<i32>,
    pub leftover_faces: Vec<i32>,
    pub index_lists: Vec<Vec<i32>>,
    pub constraints: Vec<f32>,
    pub displacement: f32,
    pub tightness: f32,
    pub period: f32,
    pub sample_period: f32,
    pub anim_verts: Vec<[f32; 3]>,
    pub anim_tverts: Vec<[f32; 3]>,
    pub weights: Vec<SkinWeight>,
    pub qbones: Vec<[f32; 4]>,
    pub tbones: Vec<[f32; 3]>,
    pub bone_constants: Vec<i32>,
    pub aabb: Option<AsciiAabb>,
    /// What the finishing built, if it ran.
    pub built: Option<super::ascii_finish::Built>,
}

impl AsciiMesh {
    /// MdlNodeTriMesh::MdlNodeTriMesh and the node types' constructors after it.
    fn new(flags: u16) -> AsciiMesh {
        let aabb = flags & NODE_AABB != 0;
        AsciiMesh {
            texture0: Vec::new(),
            texture1: Vec::new(),
            diffuse: [0.8; 3],
            ambient: [0.2; 3],
            transparency_hint: 0,
            shadow: !aabb,
            beaming: false,
            render: !aabb,
            rotate_texture: false,
            lightmapped: false,
            background: false,
            dirt_enabled: false,
            dirt_texture: 1,
            dirt_worldspace: 1,
            hologram: false,
            bmin: [0.0; 3],
            bmax: [0.0; 3],
            radius: 0.0,
            average: [0.0; 3],
            animate_uv: 0,
            uv_direction: [0.0; 2],
            uv_jitter: 0.0,
            uv_jitter_speed: 0.0,
            verts: Vec::new(),
            tverts: Default::default(),
            colors: Vec::new(),
            faces: Vec::new(),
            index_counts: Vec::new(),
            leftover_faces: Vec::new(),
            index_lists: Vec::new(),
            constraints: Vec::new(),
            displacement: 0.0,
            tightness: 0.0,
            period: 0.0,
            sample_period: 0.0,
            anim_verts: Vec::new(),
            anim_tverts: Vec::new(),
            weights: Vec::new(),
            qbones: Vec::new(),
            tbones: Vec::new(),
            bone_constants: Vec::new(),
            aabb: None,
            built: None,
        }
    }
}

/// A node as ParseNode builds it.
#[derive(Clone, Debug)]
pub struct AsciiNode {
    pub flags: u16,
    pub name: Vec<u8>,
    pub name_index: u16,
    pub supernode: u16,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub position: [f32; 3],
    /// (w, x, y, z).
    pub orientation: [f32; 4],
    pub controllers: Vec<RawController>,
    pub data: Vec<u32>,
    pub light: AsciiLight,
    pub emitter: AsciiEmitter,
    /// refModel and reattachable: the constructor leaves both uninitialised (empty and 0 here).
    pub ref_model: Vec<u8>,
    pub reattachable: i32,
    pub mesh: Option<Box<AsciiMesh>>,
}

impl AsciiNode {
    fn new(flags: u16, name: Vec<u8>) -> AsciiNode {
        AsciiNode {
            flags,
            name,
            name_index: 0,
            supernode: 0,
            parent: None,
            children: Vec::new(),
            position: [0.0; 3],
            orientation: [1.0, 0.0, 0.0, 0.0],
            controllers: Vec::new(),
            data: Vec::new(),
            light: AsciiLight::default(),
            emitter: AsciiEmitter::default(),
            ref_model: Vec::new(),
            reattachable: 0,
            mesh: (flags & NODE_MESH != 0).then(|| Box::new(AsciiMesh::new(flags))),
        }
    }
}

/// A geometry (MaxTree) being read: its nodes, its root and its node counter.
#[derive(Default)]
pub struct AsciiGeometry {
    pub nodes: Vec<AsciiNode>,
    pub root: Option<usize>,
    pub count: u16,
    pub animation: bool,
}

/// An animation being read.
pub struct AsciiAnimation {
    pub name: Vec<u8>,
    pub length: f32,
    pub transition: f32,
    pub root: Vec<u8>,
    pub events: Vec<(f32, Vec<u8>)>,
    pub geometry: AsciiGeometry,
}

/// The node types ParseNode creates, by the word that names them; anything else is a dummy.
const PARSE_TYPES: [(&str, u16); 10] = [
    ("camera", NODE_HEADER | NODE_CAMERA),
    ("emitter", NODE_HEADER | NODE_EMITTER),
    ("light", NODE_HEADER | NODE_LIGHT),
    ("trimesh", NODE_HEADER | NODE_MESH),
    ("animmesh", NODE_HEADER | NODE_MESH | NODE_ANIM),
    ("danglymesh", NODE_HEADER | NODE_MESH | NODE_DANGLY),
    ("reference", NODE_HEADER | NODE_REFERENCE),
    ("aabb", NODE_HEADER | NODE_MESH | NODE_AABB),
    ("skin", NODE_HEADER | NODE_MESH | NODE_SKIN),
    ("lightsaber", NODE_HEADER | NODE_MESH | NODE_SABER),
];

/// The emitter's controllers, in the order it tests them.
pub const EMITTER_CONTROLLERS: [(&str, u32); 48] = [
    ("blurlength", 180),
    ("detonate", 502),
    ("velocity", 168),
    ("randvel", 140),
    ("birthrate", 88),
    ("m_fRandomBirthRate", 240),
    ("colorStart", 392),
    ("colorMid", 284),
    ("colorEnd", 380),
    ("percentStart", 220),
    ("percentMid", 224),
    ("percentEnd", 228),
    ("alphaStart", 84),
    ("alphaMid", 216),
    ("alphaEnd", 80),
    ("sizeStart", 144),
    ("sizeMid", 232),
    ("sizeEnd", 148),
    ("sizeStart_y", 152),
    ("sizeMid_y", 236),
    ("sizeEnd_y", 156),
    ("frameStart", 112),
    ("frameEnd", 108),
    ("lifeExp", 120),
    ("mass", 124),
    ("spread", 160),
    ("particleRot", 136),
    ("fps", 104),
    ("xsize", 172),
    ("ysize", 176),
    ("bounce_co", 92),
    ("lightningDelay", 184),
    ("lightningRadius", 188),
    ("lightningScale", 192),
    ("lightningSubDiv", 196),
    ("lightningZigzag", 200),
    ("p2p_bezier2", 128),
    ("p2p_bezier3", 132),
    ("combinetime", 96),
    ("drag", 100),
    ("grav", 116),
    ("threshold", 164),
    ("targetsize", 252),
    ("numcontrolpts", 256),
    ("controlptradius", 260),
    ("controlptdelay", 264),
    ("tangentspread", 268),
    ("tangentlength", 272),
];

/// The light's controllers.
pub const LIGHT_CONTROLLERS: [(&str, u32); 5] =
    [("color", 76), ("radius", 88), ("shadowradius", 96), ("verticaldisplacement", 100), ("multiplier", 140)];

/// The mesh's controllers.
pub const MESH_CONTROLLERS: [(&str, u32); 2] = [("selfillumcolor", 100), ("alpha", 132)];

/// The model classifications by the names the community's tools write.
pub const CLASSIFICATIONS: [(&str, u8); 8] = [
    ("other", 0),
    ("effect", 1),
    ("tile", 2),
    ("character", 4),
    ("door", 8),
    ("lightsaber", 0x10),
    ("placeable", 0x20),
    ("flyer", 0x40),
];

/// The reader: the text, its line cursor and what the model has so far.
pub(super) struct Reader<'a> {
    text: &'a [u8],
    at: usize,
    options: AsciiOptions,
    /// The model header's subclassification (its bit 2 stops the packing).
    pub subclassification: u8,
    /// The model's radius: the geometry's `radius` line, raised to 40 by emitters.
    pub radius: f32,
    /// The model's MDX extent so far.
    pub mdx_used: u32,
    /// The model's node-name table.
    pub names: Vec<Vec<u8>>,
    pub texindices: [Vec<[f32; 3]>; 3],
    pub geometry: AsciiGeometry,
}

impl<'a> Reader<'a> {
    pub fn new(text: &'a [u8], options: AsciiOptions) -> Reader<'a> {
        Reader {
            text,
            at: 0,
            options,
            subclassification: 0,
            radius: 0.0,
            mdx_used: 0,
            names: Vec::new(),
            texindices: Default::default(),
            geometry: AsciiGeometry::default(),
        }
    }

    /// AurResGetNextLine: the next line with its `\n`, None at the end.
    pub fn next_line(&mut self) -> Option<&'a [u8]> {
        if self.at >= self.text.len() {
            return None;
        }
        let rest = &self.text[self.at..];
        let len = rest.iter().position(|&b| b == b'\n').map_or(rest.len(), |i| i + 1);
        self.at += len;
        Some(c_str(&rest[..len]))
    }

    /// Input::Read's loop: the next line that isn't empty or a comment, trimmed at both ends.
    fn next_command(&mut self) -> Option<&'a [u8]> {
        while let Some(line) = self.next_line() {
            let line = advance(line);
            if line.is_empty() || line[0] == b'#' {
                continue;
            }
            let end = line.iter().rposition(|&b| !matches!(b, b'\n' | b'\r' | b'\t' | b' ')).map_or(0, |i| i + 1);
            return Some(&line[..end]);
        }
        None
    }

    fn list<T: Clone + Default>(&mut self, text: &[u8], list: &mut Vec<T>, mut parse: impl FnMut(&[u8], &mut T)) -> Result<()> {
        let (count, values) = sscanf(text, &[Conv::D, Conv::C]);
        if count < 1 {
            let mut i = 0;
            while let Some(line) = self.next_line() {
                if starts(advance(line), "endlist") {
                    break;
                }
                if list.is_empty() {
                    list.push(T::default());
                } else if list.len() == i {
                    let last = list[i - 1].clone();
                    list.push(last);
                }
                parse(line, &mut list[i]);
                i += 1;
            }
            return Ok(());
        }
        if count != 1 {
            return Err(bad("ASCII model: a list followed by data on its line"));
        }
        let Some(Value::D(n)) = values.first() else { return Ok(()) };
        if *n < 0 || *n > 0x100_0000 {
            return Err(bad(format!("ASCII model: list of {n} entries")));
        }
        let n = *n as usize;
        list.clear();
        let remaining_bytes = self.text.len().saturating_sub(self.at);
        list.reserve(n.min(remaining_bytes).min(65536));
        for _ in 0..n {
            let Some(line) = self.next_line() else { break };
            let mut item = T::default();
            parse(line, &mut item);
            list.push(item);
        }
        Ok(())
    }

    /// : a list of AurKeys.
    fn keys(&mut self, text: &[u8]) -> Result<Vec<AurKey>> {
        let mut keys = Vec::new();
        self.list(text, &mut keys, parse_key)?;
        Ok(keys)
    }

    /// AddGenericControllerSingle: one key at time 0 from the line's values; four
    /// values are an axis-angle turned into (x, y, z, w).
    fn add_single(node: &mut AsciiNode, text: &[u8], kind: u32, target: u16) -> Result<()> {
        let mut key = AurKey::default();
        parse_key(text, &mut key);
        let mut v = [0.0f32; 11];
        v[..10].copy_from_slice(&key.v);
        let mut n = key.count.min(9);
        if n == 4 {
            let [qw, x, y, z] = axis_angle([v[0], v[1], v[2]], v[3]);
            v[..4].copy_from_slice(&[x, y, z, qw]);
        }
        for c in (0..n.max(0) as usize).rev() {
            v[c + 1] = v[c];
        }
        v[0] = 0.0;
        // The column byte for other counts is the stack's (0 here).
        let columns = match n {
            1 | 3 | 4 => n as u8,
            _ => 0,
        };
        n += 1;
        let time_index = u16::try_from(node.data.len())
            .map_err(|_| bad("ASCII model: controller data exceeds 65535 words"))?;
        node.data.push(through_x87(v[0].to_bits()));
        let data_index = u16::try_from(node.data.len())
            .map_err(|_| bad("ASCII model: controller data exceeds 65535 words"))?;
        for value in v.iter().take(n.max(0) as usize).skip(1) {
            node.data.push(through_x87(value.to_bits()));
        }
        node.controllers.push(RawController { kind, target, rows: 1, time_index, data_index, columns });
        Ok(())
    }

    /// AddGenericController: the key list; orientation keys (four values) lose
    /// repeats and are packed as the switches say.
    fn add_generic(&mut self, node: &mut AsciiNode, text: &[u8], kind: u32, target: u16) -> Result<()> {
        let mut keys = self.keys(text)?;
        if keys.is_empty() {
            return Ok(());
        }
        let columns = match keys[0].count - 1 {
            1 => 1,
            3 => 3,
            4 => {
                if self.options.reduce_keys {
                    reduce_keys(&mut keys);
                }
                if self.options.compress_quaternions && self.subclassification & 2 == 0 {
                    pack_keys(&mut keys);
                    2
                } else {
                    4
                }
            }
            _ => 0,
        };
        push_keys(node, &keys, kind, target, columns)?;
        Ok(())
    }

    /// AddBezierController: the column byte is a third of the values, with bit 0x10.
    fn add_bezier(&mut self, node: &mut AsciiNode, text: &[u8], kind: u32, target: u16) -> Result<()> {
        let keys = self.keys(text)?;
        if keys.is_empty() {
            return Ok(());
        }
        let columns = (((keys[0].count - 1) / 3) as u8) | 0x10;
        push_keys(node, &keys, kind, target, columns)?;
        Ok(())
    }

    /// The three forms of a controller keyword: `NAME`, `NAMEkey`, `NAMEbezierkey`.
    fn controller(&mut self, node: &mut AsciiNode, line: &[u8], name: &str, kind: u32, key_target: u16) -> Result<()> {
        let word = firstword(line);
        if same(word, name) {
            Self::add_single(node, &line[word.len()..], kind, 0xffff)?;
        } else if word.len() == name.len() + 3 && same(&word[..name.len()], name) && same(&word[name.len()..], "key") {
            self.add_generic(node, &line[word.len()..], kind, key_target)?;
        } else if word.len() == name.len() + 9 && same(&word[..name.len()], name) && same(&word[name.len()..], "bezierkey") {
            self.add_bezier(node, &line[word.len()..], kind, key_target)?;
        }
        Ok(())
    }

    /// MdlNode::InternalParseField.
    fn base_field(&mut self, index: usize, node: &mut AsciiNode, line: &[u8]) -> Result<()> {
        if !self.options.skip_geometry {
            let word = firstword(line);
            if same(word, "position") {
                parse_vector(after(line, "position"), &mut node.position);
            }
            if same(word, "orientation") {
                node.orientation = parse_orientation(after(line, "orientation"));
            }
            self.controller(node, line, "position", Controller::POSITION, 0x10)?;
            self.controller(node, line, "orientation", Controller::ORIENTATION, 0x1c)?;
            // wirecolor is read into a local and dropped.
            self.controller(node, line, "scale", Controller::SCALE, 0xffff)?;
        }
        if starts(line, "parent") {
            let mut parent = Vec::new();
            parse_name(after(line, "parent"), &mut parent);
            if same(&parent, "NULL") {
                node.parent = None;
                self.geometry.root = Some(index);
            } else {
                node.parent = self.find(&parent);
                if let Some(p) = node.parent {
                    self.geometry.nodes[p].children.push(index);
                }
            }
        }
        Ok(())
    }

    /// / : the node of that name in the geometry's tree, depth first
    /// from the root.
    fn find(&self, name: &[u8]) -> Option<usize> {
        let mut stack = vec![self.geometry.root?];
        let mut seen = 0;
        while let Some(i) = stack.pop() {
            seen += 1;
            if seen > self.geometry.nodes.len() + 1 {
                return None;
            }
            let node = &self.geometry.nodes[i];
            if node.name.eq_ignore_ascii_case(name) {
                return Some(i);
            }
            stack.extend(node.children.iter().rev().copied());
        }
        None
    }

    /// MdlNodeLight::InternalParseField.
    fn light_field(&mut self, node: &mut AsciiNode, line: &[u8]) -> Result<()> {
        if !self.options.skip_geometry {
            for (name, kind) in LIGHT_CONTROLLERS {
                self.controller(node, line, name, kind, 0xffff)?;
            }
            let word = firstword(line);
            let light = &mut node.light;
            let ints: [(&str, &mut i32); 4] = [
                ("ambientonly", &mut light.ambient_only),
                ("shadow", &mut light.shadow),
                ("isdynamic", &mut light.dynamic_type),
                ("affectdynamic", &mut light.affect_dynamic),
            ];
            for (name, field) in ints {
                if same(word, name) {
                    parse_int(after(line, name), field);
                }
            }
            if same(word, "nDynamicType") {
                parse_int(after(line, "nDynamicType"), &mut light.dynamic_type);
            }
            if same(word, "lightpriority") {
                parse_int(after(line, "lightpriority"), &mut light.priority);
            }
            if same(word, "generateflare") {
                parse_int(after(line, "generateflare"), &mut light.generate_flare);
            }
            if same(word, "texturenames") {
                let mut names = std::mem::take(&mut node.light.textures);
                self.list(after(line, "texturenames"), &mut names, parse_name)?;
                node.light.textures = names;
            }
            if same(word, "flaresizes") {
                let mut v = std::mem::take(&mut node.light.flare_sizes);
                self.list(after(line, "flaresizes"), &mut v, parse_float)?;
                node.light.flare_sizes = v;
            }
            if same(word, "flarepositions") {
                let mut v = std::mem::take(&mut node.light.flare_positions);
                self.list(after(line, "flarepositions"), &mut v, parse_float)?;
                node.light.flare_positions = v;
            }
            if same(word, "flarecolorshifts") {
                let mut v = std::mem::take(&mut node.light.flare_color_shifts);
                self.list(after(line, "flarecolorshifts"), &mut v, parse_vector)?;
                node.light.flare_color_shifts = v;
            }
            if same(word, "flareradius") {
                parse_float(after(line, "flareradius"), &mut node.light.flare_radius);
            }
            if same(word, "fadingLight") {
                parse_int(after(line, "fadingLight"), &mut node.light.fading);
            }
        }
        Ok(())
    }

    /// MdlNodeEmitter::InternalParseField.
    fn emitter_field(&mut self, node: &mut AsciiNode, line: &[u8]) -> Result<()> {
        if self.options.skip_geometry {
            return Ok(());
        }
        let word = firstword(line);
        let e = &mut node.emitter;
        // The flag words, each into a local that only sets its bit (never clears it).
        let bools: [(&str, u32); 10] = [
            ("p2p", 0x1),
            ("affectedByWind", 0x4),
            ("m_isTinted", 0x8),
            ("bounce", 0x10),
            ("inherit", 0x40),
            ("inheritvel", 0x80),
            ("inherit_local", 0x100),
            ("splat", 0x200),
            ("inherit_part", 0x400),
            ("depth_texture", 0x800),
        ];
        let mut set = 0u32;
        for (name, bit) in bools {
            let mut on = false;
            if same(word, name) {
                parse_bool(after(line, name), &mut on);
            }
            if on {
                set |= bit;
            }
        }
        let mut p2p_sel = 0;
        if same(word, "p2p_sel") {
            parse_int(after(line, "p2p_sel"), &mut p2p_sel);
        }
        if p2p_sel == 1 {
            set |= 0x2;
        }
        let mut random = 0;
        if same(word, "random") {
            parse_int(after(line, "random"), &mut random);
        }
        if random & 1 != 0 {
            set |= 0x20;
        }
        if random & 2 != 0 {
            set |= 0x1000;
        }
        e.flags |= set;
        if same(word, "renderorder") {
            parse_word(after(line, "renderorder"), &mut e.render_order);
        }
        if same(word, "spawntype") {
            parse_int(after(line, "spawntype"), &mut e.spawn_type);
        }
        let names: [(&str, &mut Vec<u8>); 5] = [
            ("update", &mut e.update),
            ("render", &mut e.render),
            ("blend", &mut e.blend),
            ("texture", &mut e.texture),
            ("chunkName", &mut e.chunk_name),
        ];
        for (name, field) in names {
            if same(word, name) {
                parse_name(after(line, name), field);
            }
        }
        let ints: [(&str, &mut i32); 3] = [("xgrid", &mut e.x_grid), ("ygrid", &mut e.y_grid), ("loop", &mut e.looping)];
        for (name, field) in ints {
            if same(word, name) {
                parse_int(after(line, name), field);
            }
        }
        if same(word, "deadspace") {
            parse_float(after(line, "deadspace"), &mut e.dead_space);
        }
        if same(word, "twosidedtex") {
            parse_int(after(line, "twosidedtex"), &mut e.two_sided_texture);
        }
        if same(word, "blastRadius") {
            parse_float(after(line, "blastRadius"), &mut e.blast_radius);
        }
        if same(word, "blastLength") {
            parse_float(after(line, "blastLength"), &mut e.blast_length);
        }
        if same(word, "m_bFrameBlending") {
            parse_bool(after(line, "m_bFrameBlending"), &mut e.frame_blending);
        }
        if same(word, "m_sDepthTextureName") {
            parse_name(after(line, "m_sDepthTextureName"), &mut e.depth_texture);
        }
        if same(word, "numBranches") {
            parse_int(after(line, "numBranches"), &mut e.branch_count);
        }
        if same(word, "controlptsmoothing") {
            parse_int(after(line, "controlptsmoothing"), &mut e.control_point_smoothing);
        }
        for (name, kind) in EMITTER_CONTROLLERS {
            self.controller(node, line, name, kind, 0xffff)?;
        }
        Ok(())
    }

    /// MdlNodeReference::InternalParseField.
    fn reference_field(&mut self, node: &mut AsciiNode, line: &[u8]) {
        if self.options.skip_geometry {
            return;
        }
        let word = firstword(line);
        if same(word, "refModel") {
            parse_name(after(line, "refModel"), &mut node.ref_model);
        }
        if same(word, "reattachable") {
            parse_int(after(line, "reattachable"), &mut node.reattachable);
        }
    }

    /// MdlNodeTriMesh::InternalParseField.
    fn mesh_field(&mut self, node: &mut AsciiNode, line: &[u8]) -> Result<()> {
        let word = firstword(line);
        let mut mesh = node.mesh.take().expect("mesh node");
        if same(word, "texture0") {
            parse_name(after(line, "texture0"), &mut mesh.texture0);
        }
        if same(word, "texture1") {
            parse_name(after(line, "texture1"), &mut mesh.texture1);
        }
        let mut bitmap = Vec::new();
        if same(word, "bitmap") {
            parse_name(after(line, "bitmap"), &mut bitmap);
        }
        if !bitmap.is_empty() {
            mesh.texture0 = bitmap;
        }
        let result = if self.options.skip_geometry { Ok(()) } else { self.mesh_geometry(node, &mut mesh, line) };
        node.mesh = Some(mesh);
        result
    }

    fn mesh_geometry(&mut self, node: &mut AsciiNode, mesh: &mut AsciiMesh, line: &[u8]) -> Result<()> {
        let word = firstword(line);
        if same(word, "verts") {
            self.list(after(line, "verts"), &mut mesh.verts, parse_vector)?;
        }
        if same(word, "tverts") {
            self.list(after(line, "tverts"), &mut mesh.tverts[0], parse_vector)?;
        }
        let mut animate = 0;
        if same(word, "animateuv") {
            parse_int(after(line, "animateuv"), &mut animate);
        }
        if animate != 0 {
            mesh.animate_uv = 1;
        }
        if mesh.animate_uv != 0 {
            if same(word, "uvdirectionx") {
                parse_float(after(line, "uvdirectionx"), &mut mesh.uv_direction[0]);
            }
            if same(word, "uvdirectiony") {
                parse_float(after(line, "uvdirectiony"), &mut mesh.uv_direction[1]);
            }
            if same(word, "uvjitter") {
                parse_float(after(line, "uvjitter"), &mut mesh.uv_jitter);
            }
            if same(word, "uvjitterspeed") {
                parse_float(after(line, "uvjitterspeed"), &mut mesh.uv_jitter_speed);
            }
        }
        for (i, name) in ["tverts1", "tverts2", "tverts3"].into_iter().enumerate() {
            if same(word, name) {
                self.list(after(line, name), &mut mesh.tverts[i + 1], parse_vector)?;
            }
        }
        if same(word, "colors") {
            self.list(after(line, "colors"), &mut mesh.colors, parse_vector)?;
        }
        for (i, name) in ["texindices1", "texindices2", "texindices3"].into_iter().enumerate() {
            if same(word, name) {
                let mut list = std::mem::take(&mut self.texindices[i]);
                self.list(after(line, name), &mut list, parse_vector)?;
                self.texindices[i] = list;
            }
        }
        // With texture1 set and tverts1 given, the engine reads TEXTURE1.lmt (tverts1offset and
        // texture1 lines) on every further line; no resource is open here, which the engine answers
        // the same way when the.lmt doesn't exist.
        if mesh.faces.is_empty() && same(word, "faces") {
            // : the generic list's rules, the endlist form's copy being
            self.list(after(line, "faces"), &mut mesh.faces, parse_face)?;
        }
        if same(word, "diffuse") {
            parse_vector(after(line, "diffuse"), &mut mesh.diffuse);
        }
        if same(word, "ambient") {
            parse_vector(after(line, "ambient"), &mut mesh.ambient);
        }
        if same(word, "shadow") {
            parse_bool(after(line, "shadow"), &mut mesh.shadow);
        }
        if same(word, "transparencyhint") {
            parse_int(after(line, "transparencyhint"), &mut mesh.transparency_hint);
        }
        let bools: [(&str, &mut bool); 3] =
            [("beaming", &mut mesh.beaming), ("render", &mut mesh.render), ("rotatetexture", &mut mesh.rotate_texture)];
        for (name, field) in bools {
            if same(word, name) {
                parse_bool(after(line, name), field);
            }
        }
        if same(word, "bmin") {
            parse_vector(after(line, "bmin"), &mut mesh.bmin);
        }
        if same(word, "bmax") {
            parse_vector(after(line, "bmax"), &mut mesh.bmax);
        }
        if same(word, "vertexindicescount") {
            self.list(after(line, "vertexindicescount"), &mut mesh.index_counts, parse_int)?;
        }
        if same(word, "leftoverfaces") {
            self.list(after(line, "leftoverfaces"), &mut mesh.leftover_faces, parse_int)?;
        }
        if same(word, "vertexindices") {
            self.vertex_indices(after(line, "vertexindices"), &mut mesh.index_lists);
        }
        let bools: [(&str, &mut bool); 3] = [
            ("lightmapped", &mut mesh.lightmapped),
            ("m_bIsBackgroundGeometry", &mut mesh.background),
            ("dirt_enabled", &mut mesh.dirt_enabled),
        ];
        for (name, field) in bools {
            if same(word, name) {
                parse_bool(after(line, name), field);
            }
        }
        if same(word, "dirt_texture") {
            parse_word(after(line, "dirt_texture"), &mut mesh.dirt_texture);
        }
        if same(word, "dirt_worldspace") {
            parse_word(after(line, "dirt_worldspace"), &mut mesh.dirt_worldspace);
        }
        if same(word, "hologram_donotdraw") {
            parse_bool(after(line, "hologram_donotdraw"), &mut mesh.hologram);
        }
        for (name, kind) in MESH_CONTROLLERS {
            self.controller(node, line, name, kind, 0xffff)?;
        }
        Ok(())
    }

    /// : `vertexindices N`, then per list a line with its length k and k lines of one index.
    fn vertex_indices(&mut self, text: &[u8], lists: &mut Vec<Vec<i32>>) {
        let first = |line: &[u8]| match sscanf(line, &[Conv::D]) {
            (1, values) => match values.first() {
                Some(Value::D(v)) => Some(*v),
                _ => None,
            },
            _ => None,
        };
        let n = first(text).map_or(0, |v| v.clamp(0, 0x10000)) as usize;
        lists.clear();
        for _ in 0..n {
            let Some(line) = self.next_line() else { break };
            let k = first(line).map_or(0, |v| v.clamp(0, 0x10000)) as usize;
            let mut list = Vec::new();
            for _ in 0..k {
                let Some(line) = self.next_line() else { break };
                list.push(first(line).unwrap_or(0));
            }
            lists.push(list);
        }
    }

    fn mesh_kind_field(&mut self, node: &mut AsciiNode, line: &[u8]) -> Result<()> {
        if self.options.skip_geometry {
            return Ok(());
        }
        let word = firstword(line);
        let mut mesh = node.mesh.take().expect("mesh node");
        let result = (|| -> Result<()> {
            if node.flags & NODE_DANGLY != 0 {
                if same(word, "displacement") {
                    parse_float(after(line, "displacement"), &mut mesh.displacement);
                }
                if same(word, "period") {
                    parse_float(after(line, "period"), &mut mesh.period);
                }
                if same(word, "tightness") {
                    parse_float(after(line, "tightness"), &mut mesh.tightness);
                }
                if same(word, "constraints") {
                    self.list(after(line, "constraints"), &mut mesh.constraints, parse_float)?;
                }
            }
            if node.flags & NODE_ANIM != 0 {
                if same(word, "sampleperiod") {
                    parse_float(after(line, "sampleperiod"), &mut mesh.sample_period);
                }
                if same(word, "animverts") {
                    self.list(after(line, "animverts"), &mut mesh.anim_verts, parse_vector)?;
                }
                if same(word, "animtverts") {
                    self.list(after(line, "animtverts"), &mut mesh.anim_tverts, parse_vector)?;
                }
            }
            if node.flags & NODE_SKIN != 0 {
                if same(word, "weights") {
                    self.list(after(line, "weights"), &mut mesh.weights, parse_weights)?;
                }
                if same(word, "qbone_ref_inv") {
                    self.list(after(line, "qbone_ref_inv"), &mut mesh.qbones, |t, q| *q = parse_orientation(t))?;
                }
                if same(word, "tbone_ref_inv") {
                    self.list(after(line, "tbone_ref_inv"), &mut mesh.tbones, parse_vector)?;
                }
                if same(word, "boneconstantindices") {
                    self.list(after(line, "boneconstantindices"), &mut mesh.bone_constants, parse_int)?;
                }
            }
            if node.flags & NODE_AABB != 0 && same(word, "aabb") {
                mesh.aabb = Some(self.aabb(after(line, "aabb"), 0)?);
            }
            Ok(())
        })();
        node.mesh = Some(mesh);
        result
    }

    /// : an AABB node `min max face [split]`; a face of -1 is followed by its two
    /// children's lines. With seven values the split is the axis along which the children's
    /// boxes lie furthest apart.
    fn aabb(&mut self, text: &[u8], depth: usize) -> Result<AsciiAabb> {
        if depth > 64 {
            return Err(bad("ASCII model: AABB tree deeper than 64"));
        }
        let format = [Conv::F, Conv::F, Conv::F, Conv::F, Conv::F, Conv::F, Conv::D, Conv::D];
        let (count, values) = sscanf(advance(text), &format);
        let mut f = [0.0f32; 6];
        let mut ints = [0i32; 2];
        for (i, v) in values.iter().enumerate() {
            match v {
                Value::F(x) => f[i] = *x,
                Value::D(d) => ints[i - 6] = *d,
                _ => {}
            }
        }
        let mut node = AsciiAabb { min: [f[0], f[1], f[2]], max: [f[3], f[4], f[5]], face: ints[0], split: 0, children: [None, None] };
        if node.face == -1 {
            let line = self.next_line().unwrap_or(b"");
            let first = self.aabb(line, depth + 1)?;
            let line = self.next_line().unwrap_or(b"");
            let second = self.aabb(line, depth + 1)?;
            node.split = if count == 7 {
                let a = add(first.max, first.min);
                let b = add(second.max, second.min);
                split_axis(sub(b, a))
            } else {
                ints[1] as u32
            };
            node.children = [Some(Box::new(first)), Some(Box::new(second))];
        }
        Ok(node)
    }

    /// MdlNode::ParseFieldDispatch: the node type's parser, which calls its base's.
    fn dispatch(&mut self, index: usize, node: &mut AsciiNode, line: &[u8]) -> Result<()> {
        match node.flags {
            0x3 => self.light_field(node, line)?,
            0x5 => self.emitter_field(node, line)?,
            0x11 => self.reference_field(node, line),
            0x21 | 0x821 => self.mesh_field(node, line)?,
            0x61 | 0xa1 | 0x121 | 0x221 => {
                self.mesh_kind_field(node, line)?;
                self.mesh_field(node, line)?;
            }
            // Triggers have no parser.
            0x401 => return Ok(()),
            _ => {}
        }
        self.base_field(index, node, line)
    }

    /// ParseNode: `TYPE NAME` from the `node` line, the fields up to `endnode`, then
    /// (in an animation) the node replaced by a dummy holding its controllers, the name's index, the
    /// node's number and the finishing.
    pub fn parse_node(&mut self, text: &[u8]) -> Result<()> {
        let (_, values) = sscanf(text, &[Conv::S, Conv::S]);
        let word = |i: usize| match values.get(i) {
            Some(Value::S(s)) => s.clone(),
            _ => Vec::new(),
        };
        let (kind, name) = (word(0), word(1));
        let flags = PARSE_TYPES.iter().find(|(t, _)| same(&kind, t)).map_or(NODE_HEADER, |(_, f)| *f);
        let index = self.geometry.nodes.len();
        if index >= 0xffff {
            return Err(bad("ASCII model: more than 65535 nodes"));
        }
        self.geometry.nodes.push(AsciiNode::new(flags, name.clone()));
        let mut node = AsciiNode::new(flags, name.clone());
        while let Some(line) = self.next_line() {
            let line = advance(line);
            if starts(line, "endnode") {
                break;
            }
            // A stand-in holds the node's place in the geometry while its fields are read: `parent`
            // lines search the tree by name and link the node in by its index.
            self.dispatch(index, &mut node, line).map_err(|e| bad(format!("node {}: {e}", crate::text::decode(&name))))?;
        }
        if self.geometry.animation {
            let mut dummy = AsciiNode::new(NODE_HEADER, name.clone());
            dummy.controllers = std::mem::take(&mut node.controllers);
            dummy.data = std::mem::take(&mut node.data);
            dummy.supernode = node.supernode;
            dummy.parent = node.parent;
            dummy.children = std::mem::take(&mut node.children);
            if let Some(p) = node.parent {
                let children = &mut self.geometry.nodes[p].children;
                if let Some(at) = children.iter().position(|&c| c == index) {
                    children.remove(at);
                }
                children.push(index);
            }
            node = dummy;
            node.name_index = match self.names.iter().rposition(|n| n.eq_ignore_ascii_case(&name)) {
                Some(i) => u16::try_from(i).map_err(|_| bad("ASCII model: more than 65535 names"))?,
                None => {
                    self.names.push(name.clone());
                    u16::try_from(self.names.len() - 1).map_err(|_| bad("ASCII model: more than 65535 names"))?
                }
            };
        } else {
            self.names.push(name.clone());
            node.name_index = u16::try_from(self.names.len() - 1).map_err(|_| bad("ASCII model: more than 65535 names"))?;
        }
        if node.parent.is_none() && self.geometry.root != Some(index) {
            return Err(bad(format!("ASCII model: node {} has no parent", crate::text::decode(&name))));
        }
        node.supernode = self.geometry.count;
        self.geometry.count += 1;
        if !self.options.skip_geometry {
            super::ascii_finish::finish(self, &mut node)?;
        }
        self.geometry.nodes[index] = node;
        Ok(())
    }

    /// : a `node` line.
    fn node_line(&mut self, line: &[u8]) -> Result<()> {
        if starts(line, "node") {
            self.parse_node(after(line, "node"))?;
        }
        Ok(())
    }
}

/// : from the last key but one down to the third, a key whose neighbours both hold
/// its four values (each difference under 1e-4, taken as a float) is removed.
fn reduce_keys(keys: &mut Vec<AurKey>) {
    // the float 1e-4.
    const EPSILON: f32 = 1e-4;
    let close = |a: &AurKey, b: &AurKey| (1..5).all(|j| r(w(a.v[j]) - w(b.v[j])).abs() < EPSILON);
    let mut i = keys.len() as isize - 2;
    while i > 1 {
        let k = i as usize;
        if k < keys.len() && close(&keys[k], &keys[k - 1]) && close(&keys[k - 2], &keys[k - 1]) {
            keys.remove(k - 1);
        }
        i -= 1;
    }
}

/// One quaternion part's quantization: `(v + 1) * max / 2` in doubles, clamped
/// to 0..max, stored as a float and rounded to the nearest integer (ties to even).
fn quantize(v: f32, max: f64) -> u32 {
    let scaled = (w(v) + 1.0) * max / 2.0;
    let clamped = if scaled > max { max } else { scaled };
    let stored: f32 = if clamped >= 0.0 { r(clamped) } else { 0.0 };
    stored.round_ties_even() as i32 as u32
}

/// : each orientation key (time, x, y, z, w) becomes (time, packed word); a key with
/// a negative w is negated first.
// `x * -1.0` is the game's (it keeps a NaN's sign where `-x` flips it).
#[allow(clippy::neg_multiply)]
fn pack_keys(keys: &mut [AurKey]) {
    for key in keys.iter_mut() {
        let [mut x, mut y, mut z, qw] = [key.v[1], key.v[2], key.v[3], key.v[4]];
        if qw < 0.0 {
            x = r(w(x) * -1.0);
            y = r(w(y) * -1.0);
            z = r(w(z) * -1.0);
        }
        let word = quantize(y, 2046.0) << 11 | quantize(x, 2046.0) | quantize(z, 1022.0) << 22;
        let time = key.v[0];
        *key = AurKey::default();
        key.v[0] = time;
        key.v[1] = f32::from_bits(word);
        key.count = 2;
    }
}

pub fn through_x87(word: u32) -> u32 {
    let nan = word & 0x7f80_0000 == 0x7f80_0000 && word & 0x007f_ffff != 0;
    if nan { word | 0x0040_0000 } else { word }
}

/// The controller record and its data: every key's time, then every key's values after the time.
fn push_keys(node: &mut AsciiNode, keys: &[AurKey], kind: u32, target: u16, columns: u8) -> Result<()> {
    let rows = u16::try_from(keys.len()).map_err(|_| bad("ASCII model: controller exceeds 65535 keys"))?;
    let time_index = u16::try_from(node.data.len())
        .map_err(|_| bad("ASCII model: controller data exceeds 65535 words"))?;
    node.data.extend(keys.iter().map(|k| through_x87(k.v[0].to_bits())));
    let data_index = u16::try_from(node.data.len())
        .map_err(|_| bad("ASCII model: controller data exceeds 65535 words"))?;
    for key in keys {
        for j in 1..key.count.clamp(0, 10) as usize {
            node.data.push(through_x87(key.v[j].to_bits()));
        }
    }
    node.controllers.push(RawController { kind, target, rows, time_index, data_index, columns });
    Ok(())
}

fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [r(w(a[0]) + w(b[0])), r(w(a[1]) + w(b[1])), r(w(a[2]) + w(b[2]))]
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [r(w(a[0]) - w(b[0])), r(w(a[1]) - w(b[1])), r(w(a[2]) - w(b[2]))]
}

/// split for seven-value nodes: x (1, or 8 for -x) when |d.x| beats both others
/// else z (4 or 32) when |d.y| <= |d.z|, else y (2 or 16).
fn split_axis(d: [f32; 3]) -> u32 {
    let [x, y, z] = d.map(f32::abs);
    if y < x && z < x {
        return if d[0] <= 0.0 { 1 << 3 } else { 1 };
    }
    if y <= z {
        if d[2] <= 0.0 { 1 << 5 } else { 1 << 2 }
    } else if d[1] <= 0.0 {
        1 << 4
    } else {
        1 << 1
    }
}

pub struct AsciiParse {
    pub name: Vec<u8>,
    pub supermodel: Option<Vec<u8>>,
    pub classification: u8,
    pub subclassification: u8,
    pub affected_by_fog: bool,
    pub animation_scale: f32,
    pub head_link: Option<Vec<u8>>,
    pub bounding_box: [[f32; 3]; 2],
    pub radius: f32,
    pub mdx_used: u32,
    pub names: Vec<Vec<u8>>,
    pub geometry: AsciiGeometry,
    pub animations: Vec<AsciiAnimation>,
}

pub fn commands(text: &[u8]) -> Vec<&[u8]> {
    let mut reader = Reader::new(text, AsciiOptions::default());
    let mut out = Vec::new();
    while let Some(line) = reader.next_command() {
        out.push(line);
    }
    out
}

/// Reads an ASCII model as far as the game's code takes it (see [`AsciiParse`]).
pub fn parse_ascii_raw(text: &[u8], options: AsciiOptions) -> Result<AsciiParse> {
    let mut reader = Reader::new(text, options);
    let mut name = Vec::new();
    let mut supermodel: Option<Vec<u8>> = None;
    let mut classification = 0u8;
    let mut affected_by_fog = true;
    let mut animation_scale = 1.0f32;
    let mut head_link: Option<Vec<u8>> = None;
    let mut bounding_box = [[0.0f32; 3]; 2];
    let mut model_geometry: Option<AsciiGeometry> = None;
    let mut animations: Vec<AsciiAnimation> = Vec::new();
    #[derive(PartialEq)]
    enum Block {
        Top,
        Geometry,
        Animation,
    }
    let mut block = Block::Top;
    while let Some(line) = reader.next_command() {
        let word = firstword(line);
        match block {
            Block::Geometry => {
                if same(word, "endmodelgeom") {
                    model_geometry = Some(std::mem::take(&mut reader.geometry));
                    block = Block::Top;
                    continue;
                }
                // the model geometry's ParseField.
                if same(word, "radius") {
                    parse_float(after(line, "radius"), &mut reader.radius);
                }
                if same(word, "bmin") {
                    parse_vector(after(line, "bmin"), &mut bounding_box[0]);
                }
                if same(word, "bmax") {
                    parse_vector(after(line, "bmax"), &mut bounding_box[1]);
                }
                reader.node_line(line)?;
            }
            Block::Animation => {
                if same(word, "doneanim") {
                    let geometry = std::mem::take(&mut reader.geometry);
                    if let Some(anim) = animations.last_mut() {
                        anim.geometry = geometry;
                    }
                    block = Block::Top;
                    continue;
                }
                let anim = animations.last_mut().expect("an animation is open");
                // Animation::InternalParseField.
                if starts(line, "animlength") {
                    let (_, values) = sscanf(after(line, "animlength"), &[Conv::S, Conv::F]);
                    if let Some(Value::F(v)) = values.get(1) {
                        anim.length = *v;
                    }
                }
                if starts(line, "event") {
                    let (time, event) = parse_event(after(line, "event"));
                    // the game's test: on while the event's time is below the new one (a NaN stops it).
                    #[allow(clippy::neg_cmp_op_on_partial_ord)]
                    let at = anim.events.iter().position(|(t, _)| !(*t < time)).unwrap_or(anim.events.len());
                    anim.events.insert(at, (time, event));
                }
                if same(word, "length") {
                    parse_float(after(line, "length"), &mut anim.length);
                }
                if same(word, "transtime") {
                    parse_float(after(line, "transtime"), &mut anim.transition);
                }
                if same(word, "animroot") {
                    parse_name(after(line, "animroot"), &mut anim.root);
                }
                reader.node_line(line)?;
            }
            Block::Top => {
                let rest = after(line, std::str::from_utf8(word).unwrap_or(""));
                let (_, values) = sscanf(rest, &[Conv::S, Conv::S]);
                let arg = |i: usize| match values.get(i) {
                    Some(Value::S(s)) => s.clone(),
                    _ => Vec::new(),
                };
                if same(word, "newmodel") {
                    name = arg(0);
                } else if same(word, "setsupermodel") {
                    let s = arg(1);
                    supermodel = (!s.is_empty() && !same(&s, "NULL")).then_some(s);
                } else if same(word, "classification") {
                    let value = arg(0);
                    classification = CLASSIFICATIONS
                        .iter()
                        .find(|(n, _)| same(&value, n))
                        .map(|(_, c)| *c)
                        .or_else(|| std::str::from_utf8(&value).ok().and_then(|v| v.parse().ok()))
                        .unwrap_or(0);
                } else if same(word, "subclassification") {
                    let mut v = 0;
                    parse_int(rest, &mut v);
                    reader.subclassification = v as u8;
                } else if same(word, "ignorefog") {
                    let mut v = 0;
                    parse_int(rest, &mut v);
                    affected_by_fog = v == 0;
                } else if same(word, "setanimationscale") {
                    parse_float(rest, &mut animation_scale);
                } else if same(word, "headlink") {
                    head_link = Some(arg(0));
                } else if same(word, "beginmodelgeom") {
                    reader.geometry = AsciiGeometry::default();
                    block = Block::Geometry;
                } else if same(word, "newanim") {
                    reader.geometry = AsciiGeometry { animation: true, ..Default::default() };
                    animations.push(AsciiAnimation {
                        name: arg(0),
                        length: 0.0,
                        transition: 0.0,
                        root: Vec::new(),
                        events: Vec::new(),
                        geometry: AsciiGeometry::default(),
                    });
                    block = Block::Animation;
                } else if same(word, "donemodel") {
                    break;
                }
            }
        }
    }
    if block == Block::Geometry {
        model_geometry = Some(std::mem::take(&mut reader.geometry));
    }
    let geometry = model_geometry.ok_or_else(|| bad("ASCII model: no beginmodelgeom"))?;
    Ok(AsciiParse {
        name,
        supermodel,
        classification,
        subclassification: reader.subclassification,
        affected_by_fog,
        animation_scale,
        head_link,
        bounding_box,
        radius: reader.radius,
        mdx_used: reader.mdx_used,
        names: reader.names,
        geometry,
        animations,
    })
}

/// Reads an ASCII model into the structure the binary reader gives (see the module comment).
pub fn parse_ascii(text: &[u8], options: AsciiOptions) -> Result<Model> {
    let p = parse_ascii_raw(text, options)?;
    let geometry = &p.geometry;
    let names: Vec<String> = p.names.iter().map(|n| crate::text::decode(n)).collect();
    let (nodes, order) = assemble(geometry, &names)?;
    let head_root = match &p.head_link {
        Some(link) => order.iter().position(|&i| geometry.nodes[i].name.eq_ignore_ascii_case(link)),
        None => (!nodes.is_empty()).then_some(0),
    };
    let mut model_animations = Vec::new();
    for anim in &p.animations {
        let (anim_nodes, _) = assemble(&anim.geometry, &names)?;
        model_animations.push(Animation {
            function_pointers: Game::KOTOR2_ANIMATION,
            name: crate::text::decode(&anim.name),
            length: anim.length,
            transition: anim.transition,
            root: crate::text::decode(&anim.root),
            node_count: u32::from(anim.geometry.count),
            events: anim.events.iter().map(|(t, n)| Event { time: *t, name: crate::text::decode(n) }).collect(),
            nodes: anim_nodes,
        });
    }
    Ok(Model {
        game: Game::Kotor2,
        function_pointers: Game::KOTOR2_MODEL,
        name: crate::text::decode(&p.name),
        classification: p.classification,
        subclassification: p.subclassification,
        unknown: 0,
        affected_by_fog: p.affected_by_fog,
        node_count: u32::from(geometry.count),
        child_model_count: 0,
        bounding_box: p.bounding_box,
        radius: p.radius,
        animation_scale: p.animation_scale,
        supermodel: p.supermodel.as_ref().map(|s| crate::text::decode(s)),
        head_root,
        mdx_offset: 0,
        mdx_size: p.mdx_used,
        names,
        nodes,
        animations: model_animations,
    })
}

/// The geometry's tree as the binary reader lists it: depth first from the root, children in order.
fn assemble(geometry: &AsciiGeometry, names: &[String]) -> Result<(Vec<Node>, Vec<usize>)> {
    let Some(root) = geometry.root else { return Ok((Vec::new(), Vec::new())) };
    let mut order = Vec::new();
    let mut place = vec![usize::MAX; geometry.nodes.len()];
    let mut stack = vec![(root, None::<usize>)];
    let mut nodes: Vec<Node> = Vec::new();
    while let Some((i, parent)) = stack.pop() {
        if place[i] != usize::MAX {
            return Err(bad("ASCII model: a node is reached twice (two parent lines)"));
        }
        place[i] = nodes.len();
        if let Some(p) = parent {
            let index = nodes.len();
            nodes[p].children.push(index);
        }
        let mut node = convert(&geometry.nodes[i], names)?;
        node.parent = parent;
        nodes.push(node);
        order.push(i);
        let me = nodes.len() - 1;
        stack.extend(geometry.nodes[i].children.iter().rev().map(|&c| (c, Some(me))));
    }
    Ok((nodes, order))
}

/// A parsed node as the binary reader's `Node`.
fn convert(node: &AsciiNode, names: &[String]) -> Result<Node> {
    let name = crate::text::decode(&node.name);
    let mut controllers = Vec::new();
    for c in &node.controllers {
        let words = |at: usize, count: usize| node.data.get(at..at + count);
        let rows = c.rows as usize;
        let times: Vec<f32> = words(c.time_index as usize, rows)
            .ok_or_else(|| bad(format!("{name}: controller {} times past its data", c.kind)))?
            .iter()
            .map(|&b| f32::from_bits(b))
            .collect();
        let packed = c.kind == Controller::ORIENTATION && c.columns & 0xf == 2;
        let (values, packed_words) = if packed {
            let packed_words = words(c.data_index as usize, rows)
                .ok_or_else(|| bad(format!("{name}: packed keys past the data")))?
                .to_vec();
            (packed_words.iter().flat_map(|&w| unpack_quaternion(w)).collect(), packed_words)
        } else {
            let width = (c.columns & 0xf) as usize * if c.columns & 0x10 != 0 { 3 } else { 1 };
            let values = words(c.data_index as usize, rows * width)
                .ok_or_else(|| bad(format!("{name}: controller {} values past its data", c.kind)))?;
            (values.iter().map(|&b| f32::from_bits(b)).collect(), Vec::new())
        };
        controllers.push(Controller { kind: c.kind, target: c.target, columns: c.columns, times, values, packed_words });
    }
    let text = |b: &[u8]| crate::text::decode(b);
    let part = if node.flags & NODE_LIGHT != 0 {
        let l = &node.light;
        Part::Light(Light {
            flare_radius: l.flare_radius,
            flare_sizes: l.flare_sizes.clone(),
            flare_positions: l.flare_positions.clone(),
            flare_color_shifts: l.flare_color_shifts.clone(),
            flare_textures: l.textures.iter().map(|t| text(t)).collect(),
            priority: l.priority as u32,
            ambient_only: l.ambient_only as u32,
            dynamic_type: l.dynamic_type as u32,
            affect_dynamic: l.affect_dynamic as u32,
            shadow: l.shadow as u32,
            generate_flare: l.generate_flare as u32,
            fading: l.fading as u32,
        })
    } else if node.flags & NODE_EMITTER != 0 {
        let e = &node.emitter;
        Part::Emitter(Box::new(Emitter {
            dead_space: e.dead_space,
            blast_radius: e.blast_radius,
            blast_length: e.blast_length,
            branch_count: e.branch_count as u32,
            control_point_smoothing: e.control_point_smoothing as u32,
            x_grid: e.x_grid as u32,
            y_grid: e.y_grid as u32,
            spawn_type: e.spawn_type as u32,
            update: text(&e.update),
            render: text(&e.render),
            blend: text(&e.blend),
            texture: text(&e.texture),
            chunk_name: text(&e.chunk_name),
            two_sided_texture: e.two_sided_texture as u32,
            looping: e.looping as u32,
            render_order: e.render_order,
            frame_blending: e.frame_blending,
            depth_texture: text(&e.depth_texture),
            flags: e.flags,
        }))
    } else if node.flags & NODE_REFERENCE != 0 {
        Part::Reference(Reference { model: text(&node.ref_model), reattachable: node.reattachable as u32 })
    } else if let Some(mesh) = &node.mesh {
        Part::Mesh(Box::new(super::ascii_finish::to_mesh(node.flags, mesh)))
    } else {
        Part::None
    };
    let _ = names;
    Ok(Node {
        flags: node.flags,
        supernode: node.supernode,
        name_index: node.name_index,
        name,
        parent: None,
        children: Vec::new(),
        position: node.position,
        orientation: node.orientation,
        controllers,
        part,
    })
}

impl Model {
    /// Reads a model from text (see [`parse_ascii`]) with the game's switches.
    pub fn parse_ascii(text: &[u8]) -> Result<Model> {
        parse_ascii(text, AsciiOptions::default())
    }

    /// Input::Read's choice: a model whose first byte is NUL is binary, else text.
    pub fn load(mdl: &[u8], mdx: &[u8]) -> Result<Model> {
        match mdl.first() {
            Some(0) => Model::parse(mdl, mdx),
            Some(_) => Model::parse_ascii(mdl),
            None => Err(bad("MDL: empty file")),
        }
    }
}
