//! Opt-in Pure-Rust Binary glTF 2.0 (`.glb`) Tier-3 PBR Character Loader & Renderer (`redeemed_glb`).
//!
//! Strictly opt-in under `--redeemed-pack` `[models]` overrides; 100% zero-cost no-op in vanilla
//! mode (zero new Cargo dependencies — built solely on `std`, `glam`, `bytemuck`, `png`, `wgpu`,
//! `tsl-anim`, and `tsl-formats`).
//!
//! ## Blender 4.5 Export Conventions (100% Aligned)
//! - **Coordinate System (`odyssey_z_up`):**
//!   - Recommended: export from Blender with `export_yup=False` (native KOTOR II `+Z` up, `+Y` forward)
//!     and set glTF asset `extras: {"odyssey_z_up": true}` (or root/scene `extras.odyssey_z_up = true`)
//!     so positions, normals, tangents, joint TRS, and `inverseBindMatrices` load 1:1 with zero rotation!
//!   - Standard glTF `+Y` up (`odyssey_z_up` absent/false) is also converted cleanly via exact
//!     right-handed `Rx(+90°)` basis conjugation `(x, y, z)_gltf -> (x, -z, y)_odyssey`.
//! - **Skeleton & Tier-3 Extended Bones (`PR_Human_v1`):**
//!   - Joint names match KOTOR II case-insensitively (`rootdummy`, `pelvis_g`, `torso_g`, `torsoUpr_g`,
//!     `Rcollar_g`, `Rbicep_g`, `RbicepL_g`, `Rforearm_g`, `Rhand_g`, `rhand`, legs, head/jaw, etc.).
//!   - Unlimited joint count (`128+` bones supported cleanly).
//!   - Optional Tier-3 bones (`RforearmL_g`, `LforearmL_g`, `torsoMid_g`) are driven live by
//!     [`tsl_anim::ExtendedRigSolver`] right on the GLB skeleton!
//!   - Optional Tier-3 cloth/appendage chains (`fRobe1..5_g`, `mRobe1..5_g`, `lRobe1..5_g`,
//!     `rRobe1..5_g`, `lSleeve1..3_g`, `rSleeve1..3_g`, `cape1..5_g`/`cloak1..5_g`,
//!     `lekkuL1..4_g`, `lekkuR1..4_g`, `tentacle1..4_g`) are driven live by
//!     [`tsl_anim::RobeClothSim`] directly on the GLB skeleton!
//! - **PBR Materials & Embedded PNG Textures:**
//!   - `baseColorTexture` (sRGB RGBA8), `normalTexture` (tangent-space OpenGL `+Y` normal),
//!     `metallicRoughnessTexture` (linear `G = roughness`, `B = metallic`), `occlusionTexture` (`R = AO`),
//!     `emissiveTexture` (sRGB), plus `alphaMode` (`OPAQUE`/`MASK`/`BLEND`) and `doubleSided`.
//!   - If `TANGENT` is absent, UV-aligned smooth tangents + handedness `w` are computed automatically.
//!
//! ## Reasonable-PC & 32-Bit x86 Efficiency
//! - Shared `Rc<GlbGpuTemplate>` deduplicates textures (by glTF image index!), index buffers, and
//!   unskinned vertex buffers across all instances sharing a model resref.
//! - Per-instance CPU skinning & GPU uniform staging use preallocated scratch buffers (zero heap
//!   allocations per frame in steady state) and skip hidden/unrendered/occluded instances completely.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::num::NonZeroU64;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::rc::Rc;

use bytemuck::{Pod, Zeroable};
use glam::{Mat3, Mat4, Quat, Vec3, Vec4};
use tsl_anim::{ExtendedRigSolver, RobeClothSim};
use tsl_formats::mdl::{Game, Model, NODE_HEADER, Node, Part};
use wgpu::util::DeviceExt;

use crate::gpu::{COLOUR_FORMAT, FogMode, Options};
use crate::scene::{Instance, Scene};

const GLB_MAGIC: u32 = 0x4654_6C67; // "glTF"
const GLB_VERSION_2: u32 = 2;
const CHUNK_JSON: u32 = 0x4E4F_534A; // "JSON"
const CHUNK_BIN: u32 = 0x004E_4942; // "BIN\0"

/// Matches `gpu.rs::DEPTH_FORMAT`.
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth24PlusStencil8;
/// Dynamic uniform buffer stride (multiple of 256 bytes, >= `size_of::<PbrDrawUniform>()` = 448).
const PBR_DRAW_STRIDE: u64 = 768;
const MAX_PBR_LIGHTS: usize = 6;

// ============================================================================
// 1. Minimal Clean-Room RFC 8259 JSON Parser (Zero External Dependencies)
// ============================================================================

#[derive(Clone, Debug, PartialEq)]
enum JsonValue {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<JsonValue>),
    Object(HashMap<String, JsonValue>),
}

impl JsonValue {
    fn get(&self, key: &str) -> Option<&JsonValue> {
        match self {
            Self::Object(map) => map.get(key),
            _ => None,
        }
    }

    fn as_obj(&self) -> Option<&HashMap<String, JsonValue>> {
        match self {
            Self::Object(map) => Some(map),
            _ => None,
        }
    }

    fn as_arr(&self) -> Option<&[JsonValue]> {
        match self {
            Self::Array(arr) => Some(arr),
            _ => None,
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s),
            _ => None,
        }
    }

    fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }

    fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Number(n) => Some(*n),
            _ => None,
        }
    }

    fn as_f32(&self) -> Option<f32> {
        self.as_f64().map(|n| n as f32)
    }

    fn as_usize(&self) -> Option<usize> {
        self.as_f64().and_then(|n| if n >= 0.0 && n.is_finite() { Some(n as usize) } else { None })
    }

    fn as_u32(&self) -> Option<u32> {
        self.as_f64().and_then(|n| if n >= 0.0 && n <= u32::MAX as f64 { Some(n as u32) } else { None })
    }
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn parse(input: &'a str) -> Result<JsonValue, String> {
        let mut p = Self { bytes: input.as_bytes(), pos: 0 };
        let val = p.parse_value()?;
        p.skip_ws();
        if p.pos < p.bytes.len() && p.bytes[p.pos] != 0 {
            return Err(format!("trailing JSON token at byte {}", p.pos));
        }
        Ok(val)
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b' ' | b'\t' | b'\r' | b'\n' => self.pos += 1,
                _ => break,
            }
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_value(&mut self) -> Result<JsonValue, String> {
        self.skip_ws();
        let Some(b) = self.peek() else {
            return Err("unexpected end of JSON".into());
        };
        match b {
            b'{' => self.parse_object(),
            b'[' => self.parse_array(),
            b'"' => self.parse_string().map(JsonValue::String),
            b't' => self.consume_literal(b"true", JsonValue::Bool(true)),
            b'f' => self.consume_literal(b"false", JsonValue::Bool(false)),
            b'n' => self.consume_literal(b"null", JsonValue::Null),
            b'-' | b'0'..=b'9' => self.parse_number(),
            _ => Err(format!("unexpected JSON byte 0x{b:02x} at {}", self.pos)),
        }
    }

    fn consume_literal(&mut self, lit: &[u8], out: JsonValue) -> Result<JsonValue, String> {
        if self.bytes.get(self.pos..self.pos + lit.len()) == Some(lit) {
            self.pos += lit.len();
            Ok(out)
        } else {
            Err(format!("invalid JSON literal at byte {}", self.pos))
        }
    }

    fn parse_object(&mut self) -> Result<JsonValue, String> {
        self.pos += 1; // '{'
        self.skip_ws();
        let mut map = HashMap::new();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonValue::Object(map));
        }
        loop {
            self.skip_ws();
            if self.peek() != Some(b'"') {
                return Err(format!("expected JSON string key at byte {}", self.pos));
            }
            let key = self.parse_string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err(format!("expected ':' at byte {}", self.pos));
            }
            self.pos += 1;
            let val = self.parse_value()?;
            map.insert(key, val);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JsonValue::Object(map));
                }
                _ => return Err(format!("expected ',' or '}}' at byte {}", self.pos)),
            }
        }
    }

    fn parse_array(&mut self) -> Result<JsonValue, String> {
        self.pos += 1; // '['
        self.skip_ws();
        let mut arr = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonValue::Array(arr));
        }
        loop {
            arr.push(self.parse_value()?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JsonValue::Array(arr));
                }
                _ => return Err(format!("expected ',' or ']' at byte {}", self.pos)),
            }
        }
    }

    fn parse_string(&mut self) -> Result<String, String> {
        self.pos += 1; // '"'
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            match b {
                b'"' => return Ok(out),
                b'\\' => {
                    if self.pos >= self.bytes.len() {
                        return Err("unterminated JSON string escape".into());
                    }
                    let esc = self.bytes[self.pos];
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000C}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let code = self.parse_hex4()?;
                            if (0xD800..=0xDBFF).contains(&code) {
                                if self.bytes.get(self.pos..self.pos + 2) != Some(b"\\u") {
                                    return Err("missing low surrogate in JSON string".into());
                                }
                                self.pos += 2;
                                let low = self.parse_hex4()?;
                                if !(0xDC00..=0xDFFF).contains(&low) {
                                    return Err("invalid low surrogate in JSON string".into());
                                }
                                let cp = 0x10000 + (((code as u32 - 0xD800) << 10) | (low as u32 - 0xDC00));
                                out.push(char::from_u32(cp).ok_or("invalid Unicode scalar")?);
                            } else {
                                out.push(char::from_u32(code as u32).ok_or("invalid Unicode scalar")?);
                            }
                        }
                        _ => return Err(format!("unknown JSON escape '\\{}'", esc as char)),
                    }
                }
                0x00..=0x1F => return Err("unescaped control character in JSON string".into()),
                _ => {
                    // Decode full UTF-8 slice up to the next quote or backslash.
                    let start = self.pos - 1;
                    while self.pos < self.bytes.len() {
                        let c = self.bytes[self.pos];
                        if c == b'"' || c == b'\\' || c < 0x20 {
                            break;
                        }
                        self.pos += 1;
                    }
                    let s = std::str::from_utf8(&self.bytes[start..self.pos])
                        .map_err(|_| "invalid UTF-8 in JSON string".to_string())?;
                    out.push_str(s);
                }
            }
        }
        Err("unterminated JSON string".into())
    }

    fn parse_hex4(&mut self) -> Result<u16, String> {
        if self.pos + 4 > self.bytes.len() {
            return Err("truncated \\uXXXX escape".into());
        }
        let s = std::str::from_utf8(&self.bytes[self.pos..self.pos + 4])
            .map_err(|_| "non-ASCII \\uXXXX escape".to_string())?;
        self.pos += 4;
        u16::from_str_radix(s, 16).map_err(|_| format!("invalid hex escape '\\u{s}'"))
    }

    fn parse_number(&mut self) -> Result<JsonValue, String> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| "invalid UTF-8 in JSON number".to_string())?;
        let n = s.parse::<f64>().map_err(|e| format!("invalid JSON number '{s}': {e}"))?;
        Ok(JsonValue::Number(n))
    }
}

// ============================================================================
// 2. Parsed glTF 2.0 Asset Data Structures
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlbAlphaMode {
    Opaque,
    Mask,
    Blend,
}

#[derive(Clone, Debug)]
pub struct GlbImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct GlbMaterial {
    pub name: String,
    pub base_color_factor: [f32; 4],
    pub metallic_factor: f32,
    pub roughness_factor: f32,
    pub emissive_factor: [f32; 3],
    pub normal_scale: f32,
    pub occlusion_strength: f32,
    pub alpha_mode: GlbAlphaMode,
    pub alpha_cutoff: f32,
    pub double_sided: bool,
    pub base_color_image: Option<usize>,
    pub normal_image: Option<usize>,
    pub metallic_roughness_image: Option<usize>,
    pub occlusion_image: Option<usize>,
    pub emissive_image: Option<usize>,
}

impl Default for GlbMaterial {
    fn default() -> Self {
        Self {
            name: String::new(),
            base_color_factor: [1.0, 1.0, 1.0, 1.0],
            metallic_factor: 0.0,
            roughness_factor: 0.85,
            emissive_factor: [0.0, 0.0, 0.0],
            normal_scale: 1.0,
            occlusion_strength: 1.0,
            alpha_mode: GlbAlphaMode::Opaque,
            alpha_cutoff: 0.5,
            double_sided: false,
            base_color_image: None,
            normal_image: None,
            metallic_roughness_image: None,
            occlusion_image: None,
            emissive_image: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct GlbNode {
    pub name: String,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub rest_pos: Vec3,
    pub rest_rot: Quat,
    pub rest_scale: Vec3,
    pub mesh: Option<usize>,
    pub skin: Option<usize>,
}

#[derive(Clone, Debug)]
pub struct GlbSkin {
    pub joints: Vec<usize>,
    pub inverse_bind: Vec<Mat4>,
}

#[derive(Clone, Debug)]
pub struct GlbPrimitive {
    pub node_idx: usize,
    pub skin_idx: Option<usize>,
    pub material_idx: Option<usize>,
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub tangents: Vec<Vec4>,
    pub uvs: Vec<[f32; 2]>,
    pub joints: Vec<[u32; 4]>,
    pub weights: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
}

/// GPU vertex format for Tier-3 PBR character rendering (48 bytes tightly packed).
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct PbrVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub tangent: [f32; 4],
    pub uv0: [f32; 2],
}

/// Complete CPU-side parsed `.glb` Tier-3 character asset (converted to KOTOR II `+Z` up / `+Y` forward).
#[derive(Clone, Debug)]
pub struct GlbAsset {
    pub name: String,
    /// `true` if the GLB explicitly declared `extras.odyssey_z_up == true` (`export_yup=False`).
    pub odyssey_z_up: bool,
    /// `true` if this full-body character GLB includes a unified seamless head (`extras.includes_head == true`)
    /// so any attached vanilla KOTOR II `headhook` child instance is automatically hidden.
    pub includes_head: bool,
    pub nodes: Vec<GlbNode>,
    pub walk_order: Vec<usize>,
    pub rest_world: Vec<Mat4>,
    pub rest_world_rot: Vec<Quat>,
    /// Lightweight skeleton-only `Model` mirror enabling native `ExtendedRigSolver` & `RobeClothSim`!
    pub skel_model: Model,
    pub skins: Vec<GlbSkin>,
    pub images: Vec<GlbImage>,
    pub materials: Vec<GlbMaterial>,
    pub primitives: Vec<GlbPrimitive>,
    pub max_skin_joints: usize,
}

impl GlbAsset {
    /// Loads and parses a binary `.glb` file from disk.
    pub fn load(path: &Path) -> Result<Self, String> {
        let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("glb_model");
        Self::from_bytes(stem, &bytes).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Parses a binary glTF 2.0 (`.glb`) buffer into a KOTOR II–aligned [`GlbAsset`].
    pub fn from_bytes(name: &str, bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < 12 {
            return Err("GLB too short (< 12 bytes)".into());
        }
        let magic = read_u32_le(bytes, 0)?;
        if magic != GLB_MAGIC {
            return Err(format!("invalid GLB magic 0x{magic:08x} (expected 0x{GLB_MAGIC:08x})"));
        }
        let version = read_u32_le(bytes, 4)?;
        if version != GLB_VERSION_2 {
            return Err(format!("unsupported GLB version {version} (expected 2)"));
        }
        let total_len = read_u32_le(bytes, 8)? as usize;
        if total_len > bytes.len() {
            return Err(format!("GLB header length {total_len} exceeds file size {}", bytes.len()));
        }

        let mut json_slice: Option<&[u8]> = None;
        let mut bin_slice: &[u8] = &[];
        let mut offset = 12usize;
        while offset + 8 <= total_len {
            let chunk_len = read_u32_le(bytes, offset)? as usize;
            let chunk_type = read_u32_le(bytes, offset + 4)?;
            offset += 8;
            if offset + chunk_len > total_len {
                return Err("GLB chunk exceeds declared total length".into());
            }
            let data = &bytes[offset..offset + chunk_len];
            offset += chunk_len;
            match chunk_type {
                CHUNK_JSON if json_slice.is_none() => json_slice = Some(data),
                CHUNK_BIN if bin_slice.is_empty() => bin_slice = data,
                _ => {}
            }
        }

        let json_bytes = json_slice.ok_or("GLB missing JSON chunk")?;
        let json_str = std::str::from_utf8(json_bytes).map_err(|e| format!("GLB JSON not UTF-8: {e}"))?;
        let root = JsonParser::parse(json_str.trim_end_matches('\0'))?;

        // Detect KOTOR II native +Z-up flag (`extras.odyssey_z_up == true` on asset, root, or active scene)
        // and full-body unified head flag (`extras.includes_head == true`).
        let odyssey_z_up = detect_bool_extra(&root, "odyssey_z_up");
        let includes_head = detect_bool_extra(&root, "includes_head");
        let basis_q = if odyssey_z_up {
            Quat::IDENTITY
        } else {
            // Exact inverse of Blender's Y-up glTF export `Rx(-90 deg)`:
            // maps glTF (x, y_up, -z_fwd) -> KOTOR II (x, +y_fwd, +z_up), det = +1.
            Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)
        };
        let basis_m = Mat4::from_quat(basis_q);
        let basis_m_inv = Mat4::from_quat(basis_q.conjugate());

        // 1. Parse bufferViews and accessors.
        let buffer_views = parse_buffer_views(&root)?;
        let accessors = parse_accessors(&root)?;

        // 2. Parse nodes and parent/child hierarchy.
        let mut nodes = parse_nodes(&root, odyssey_z_up, basis_q, basis_m, basis_m_inv)?;
        for i in 0..nodes.len() {
            let children = nodes[i].children.clone();
            for c in children {
                if c < nodes.len() {
                    nodes[c].parent = Some(i);
                }
            }
        }
        let walk_order = build_walk_order(&nodes);
        let (rest_world, rest_world_rot) = compute_rest_world(&nodes, &walk_order);

        // 3. Parse skins (unlimited joint count!).
        let skins = parse_skins(&root, &accessors, &buffer_views, bin_slice, odyssey_z_up, basis_m, basis_m_inv)?;
        let max_skin_joints = skins.iter().map(|s| s.joints.len()).max().unwrap_or(0);

        // 4. Decode embedded PNG images (deduplicated by glTF image index).
        let images = parse_images(&root, &buffer_views, bin_slice)?;

        // 5. Parse texture -> image source lookup & PBR materials.
        let tex_sources = parse_texture_sources(&root);
        let materials = parse_materials(&root, &tex_sources);

        // 6. Parse mesh definitions and instantiate per mesh-bearing node.
        let raw_meshes = parse_meshes(&root, &accessors, &buffer_views, bin_slice, odyssey_z_up, basis_q)?;
        let mut primitives = Vec::new();
        for (node_idx, node) in nodes.iter().enumerate() {
            let Some(mesh_idx) = node.mesh else { continue };
            let Some(mesh_prims) = raw_meshes.get(mesh_idx) else { continue };
            for p in mesh_prims {
                let mut prim = p.clone();
                prim.node_idx = node_idx;
                prim.skin_idx = node.skin.filter(|&s| s < skins.len());
                primitives.push(prim);
            }
        }
        // Fallback: if a GLB defines meshes without referencing them from any node, still expose them.
        if primitives.is_empty() && !raw_meshes.is_empty() {
            for mesh_prims in raw_meshes {
                primitives.extend(mesh_prims);
            }
        }

        // 7. Build lightweight skeleton-only `tsl_formats::mdl::Model` mirror for ExtendedRigSolver & RobeClothSim!
        let skel_model = build_skeleton_model(name, &nodes);

        Ok(Self {
            name: name.to_string(),
            odyssey_z_up,
            includes_head,
            nodes,
            walk_order,
            rest_world,
            rest_world_rot,
            skel_model,
            skins,
            images,
            materials,
            primitives,
            max_skin_joints,
        })
    }
}

fn detect_bool_extra(root: &JsonValue, key: &str) -> bool {
    let check_extras = |v: Option<&JsonValue>| -> bool {
        v.and_then(|x| x.get("extras"))
            .and_then(|e| e.get(key))
            .and_then(JsonValue::as_bool)
            .unwrap_or(false)
    };
    if check_extras(Some(root)) || check_extras(root.get("asset")) {
        return true;
    }
    if let Some(scenes) = root.get("scenes").and_then(JsonValue::as_arr) {
        let active = root.get("scene").and_then(JsonValue::as_usize).unwrap_or(0);
        if check_extras(scenes.get(active)) {
            return true;
        }
    }
    false
}

#[derive(Clone, Copy, Debug)]
struct BufferViewDef {
    byte_offset: usize,
    byte_length: usize,
    byte_stride: Option<usize>,
}

#[derive(Clone, Copy, Debug)]
struct AccessorDef {
    buffer_view: Option<usize>,
    byte_offset: usize,
    component_type: u32,
    normalized: bool,
    count: usize,
    components: usize,
}

fn parse_buffer_views(root: &JsonValue) -> Result<Vec<BufferViewDef>, String> {
    let Some(arr) = root.get("bufferViews").and_then(JsonValue::as_arr) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::with_capacity(arr.len());
    for bv in arr {
        let byte_offset = bv.get("byteOffset").and_then(JsonValue::as_usize).unwrap_or(0);
        let byte_length = bv.get("byteLength").and_then(JsonValue::as_usize).ok_or("bufferView missing byteLength")?;
        let byte_stride = bv.get("byteStride").and_then(JsonValue::as_usize);
        out.push(BufferViewDef { byte_offset, byte_length, byte_stride });
    }
    Ok(out)
}

fn parse_accessors(root: &JsonValue) -> Result<Vec<AccessorDef>, String> {
    let Some(arr) = root.get("accessors").and_then(JsonValue::as_arr) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::with_capacity(arr.len());
    for acc in arr {
        let buffer_view = acc.get("bufferView").and_then(JsonValue::as_usize);
        let byte_offset = acc.get("byteOffset").and_then(JsonValue::as_usize).unwrap_or(0);
        let component_type = acc.get("componentType").and_then(JsonValue::as_u32).ok_or("accessor missing componentType")?;
        let normalized = acc.get("normalized").and_then(JsonValue::as_bool).unwrap_or(false);
        let count = acc.get("count").and_then(JsonValue::as_usize).ok_or("accessor missing count")?;
        let ty = acc.get("type").and_then(JsonValue::as_str).ok_or("accessor missing type")?;
        let components = match ty {
            "SCALAR" => 1,
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" => 4,
            "MAT2" => 4,
            "MAT3" => 9,
            "MAT4" => 16,
            _ => return Err(format!("unsupported glTF accessor type '{ty}'")),
        };
        out.push(AccessorDef { buffer_view, byte_offset, component_type, normalized, count, components });
    }
    Ok(out)
}

fn component_size(component_type: u32) -> Result<usize, String> {
    match component_type {
        5120 | 5121 => Ok(1),
        5122 | 5123 => Ok(2),
        5125 | 5126 => Ok(4),
        _ => Err(format!("unsupported glTF componentType {component_type}")),
    }
}

fn accessor_slice<'a>(
    acc: AccessorDef,
    views: &[BufferViewDef],
    bin: &'a [u8],
) -> Result<(&'a [u8], usize, usize), String> {
    let elem_size = component_size(acc.component_type)? * acc.components;
    let Some(bv_idx) = acc.buffer_view else {
        return Ok((&[], elem_size, 0));
    };
    let bv = *views.get(bv_idx).ok_or_else(|| format!("bufferView {bv_idx} out of bounds"))?;
    let start = bv.byte_offset + acc.byte_offset;
    let stride = bv.byte_stride.unwrap_or(elem_size);
    if acc.count > 0 {
        let needed = start + (acc.count - 1) * stride + elem_size;
        if needed > bin.len() || start + elem_size > bv.byte_offset + bv.byte_length {
            return Err("accessor slice out of BIN chunk bounds".into());
        }
    }
    Ok((&bin[start..], stride, elem_size))
}

fn read_comp_f32(data: &[u8], off: usize, comp_ty: u32, normalized: bool) -> Result<f32, String> {
    let v = match comp_ty {
        5126 => f32::from_le_bytes(data[off..off + 4].try_into().map_err(|_| "short f32")?),
        5121 => {
            let x = data[off] as f32;
            if normalized { x / 255.0 } else { x }
        }
        5123 => {
            let x = u16::from_le_bytes(data[off..off + 2].try_into().map_err(|_| "short u16")?) as f32;
            if normalized { x / 65535.0 } else { x }
        }
        5120 => {
            let x = (data[off] as i8) as f32;
            if normalized { (x / 127.0).max(-1.0) } else { x }
        }
        5122 => {
            let x = i16::from_le_bytes(data[off..off + 2].try_into().map_err(|_| "short i16")?) as f32;
            if normalized { (x / 32767.0).max(-1.0) } else { x }
        }
        5125 => u32::from_le_bytes(data[off..off + 4].try_into().map_err(|_| "short u32")?) as f32,
        _ => return Err(format!("unsupported float componentType {comp_ty}")),
    };
    Ok(v)
}

fn read_comp_u32(data: &[u8], off: usize, comp_ty: u32) -> Result<u32, String> {
    match comp_ty {
        5121 => Ok(data[off] as u32),
        5123 => Ok(u16::from_le_bytes(data[off..off + 2].try_into().map_err(|_| "short u16")?) as u32),
        5125 => Ok(u32::from_le_bytes(data[off..off + 4].try_into().map_err(|_| "short u32")?)),
        _ => Err(format!("unsupported index/joint componentType {comp_ty}")),
    }
}

fn read_vec2_accessor(acc: AccessorDef, views: &[BufferViewDef], bin: &[u8]) -> Result<Vec<[f32; 2]>, String> {
    let (data, stride, _) = accessor_slice(acc, views, bin)?;
    if data.is_empty() {
        return Ok(vec![[0.0; 2]; acc.count]);
    }
    let cs = component_size(acc.component_type)?;
    let mut out = Vec::with_capacity(acc.count);
    for i in 0..acc.count {
        let base = i * stride;
        let x = read_comp_f32(data, base, acc.component_type, acc.normalized)?;
        let y = read_comp_f32(data, base + cs, acc.component_type, acc.normalized)?;
        out.push([x, y]);
    }
    Ok(out)
}

fn read_vec3_accessor(acc: AccessorDef, views: &[BufferViewDef], bin: &[u8]) -> Result<Vec<Vec3>, String> {
    let (data, stride, _) = accessor_slice(acc, views, bin)?;
    if data.is_empty() {
        return Ok(vec![Vec3::ZERO; acc.count]);
    }
    let cs = component_size(acc.component_type)?;
    let mut out = Vec::with_capacity(acc.count);
    for i in 0..acc.count {
        let base = i * stride;
        let x = read_comp_f32(data, base, acc.component_type, acc.normalized)?;
        let y = read_comp_f32(data, base + cs, acc.component_type, acc.normalized)?;
        let z = read_comp_f32(data, base + cs * 2, acc.component_type, acc.normalized)?;
        out.push(Vec3::new(x, y, z));
    }
    Ok(out)
}

fn read_vec4_accessor(acc: AccessorDef, views: &[BufferViewDef], bin: &[u8]) -> Result<Vec<Vec4>, String> {
    let (data, stride, _) = accessor_slice(acc, views, bin)?;
    if data.is_empty() {
        return Ok(vec![Vec4::ZERO; acc.count]);
    }
    let cs = component_size(acc.component_type)?;
    let mut out = Vec::with_capacity(acc.count);
    for i in 0..acc.count {
        let base = i * stride;
        let x = read_comp_f32(data, base, acc.component_type, acc.normalized)?;
        let y = read_comp_f32(data, base + cs, acc.component_type, acc.normalized)?;
        let z = read_comp_f32(data, base + cs * 2, acc.component_type, acc.normalized)?;
        let w = read_comp_f32(data, base + cs * 3, acc.component_type, acc.normalized)?;
        out.push(Vec4::new(x, y, z, w));
    }
    Ok(out)
}

fn read_joints_accessor(acc: AccessorDef, views: &[BufferViewDef], bin: &[u8]) -> Result<Vec<[u32; 4]>, String> {
    let (data, stride, _) = accessor_slice(acc, views, bin)?;
    if data.is_empty() {
        return Ok(vec![[0; 4]; acc.count]);
    }
    let cs = component_size(acc.component_type)?;
    let mut out = Vec::with_capacity(acc.count);
    for i in 0..acc.count {
        let base = i * stride;
        let j0 = read_comp_u32(data, base, acc.component_type)?;
        let j1 = read_comp_u32(data, base + cs, acc.component_type)?;
        let j2 = read_comp_u32(data, base + cs * 2, acc.component_type)?;
        let j3 = read_comp_u32(data, base + cs * 3, acc.component_type)?;
        out.push([j0, j1, j2, j3]);
    }
    Ok(out)
}

fn read_weights_accessor(acc: AccessorDef, views: &[BufferViewDef], bin: &[u8]) -> Result<Vec<[f32; 4]>, String> {
    let (data, stride, _) = accessor_slice(acc, views, bin)?;
    if data.is_empty() {
        return Ok(vec![[1.0, 0.0, 0.0, 0.0]; acc.count]);
    }
    let cs = component_size(acc.component_type)?;
    // glTF 2.0 spec: u8/u16 WEIGHTS_0 are always normalized in [0..1] even if `normalized` flag omitted.
    let norm = acc.normalized || matches!(acc.component_type, 5121 | 5123);
    let mut out = Vec::with_capacity(acc.count);
    for i in 0..acc.count {
        let base = i * stride;
        let mut w = [
            read_comp_f32(data, base, acc.component_type, norm)?,
            read_comp_f32(data, base + cs, acc.component_type, norm)?,
            read_comp_f32(data, base + cs * 2, acc.component_type, norm)?,
            read_comp_f32(data, base + cs * 3, acc.component_type, norm)?,
        ];
        let sum = w[0] + w[1] + w[2] + w[3];
        if sum > 1e-6 {
            let inv = 1.0 / sum;
            for c in &mut w {
                *c *= inv;
            }
        } else {
            w = [1.0, 0.0, 0.0, 0.0];
        }
        out.push(w);
    }
    Ok(out)
}

fn read_indices_accessor(acc: AccessorDef, views: &[BufferViewDef], bin: &[u8]) -> Result<Vec<u32>, String> {
    let (data, stride, _) = accessor_slice(acc, views, bin)?;
    let mut out = Vec::with_capacity(acc.count);
    for i in 0..acc.count {
        out.push(read_comp_u32(data, i * stride, acc.component_type)?);
    }
    Ok(out)
}

fn read_mat4_accessor(acc: AccessorDef, views: &[BufferViewDef], bin: &[u8]) -> Result<Vec<Mat4>, String> {
    let (data, stride, _) = accessor_slice(acc, views, bin)?;
    if data.is_empty() {
        return Ok(vec![Mat4::IDENTITY; acc.count]);
    }
    let cs = component_size(acc.component_type)?;
    let mut out = Vec::with_capacity(acc.count);
    for i in 0..acc.count {
        let base = i * stride;
        let mut cols = [0.0f32; 16];
        for (k, slot) in cols.iter_mut().enumerate() {
            *slot = read_comp_f32(data, base + k * cs, acc.component_type, acc.normalized)?;
        }
        out.push(Mat4::from_cols_array(&cols));
    }
    Ok(out)
}

fn parse_nodes(
    root: &JsonValue,
    odyssey_z_up: bool,
    basis_q: Quat,
    basis_m: Mat4,
    basis_m_inv: Mat4,
) -> Result<Vec<GlbNode>, String> {
    let Some(arr) = root.get("nodes").and_then(JsonValue::as_arr) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::with_capacity(arr.len());
    for (idx, n) in arr.iter().enumerate() {
        let name = n
            .get("name")
            .and_then(JsonValue::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| format!("node_{idx}"));
        let children = n
            .get("children")
            .and_then(JsonValue::as_arr)
            .map(|a| a.iter().filter_map(JsonValue::as_usize).collect())
            .unwrap_or_default();
        let mesh = n.get("mesh").and_then(JsonValue::as_usize);
        let skin = n.get("skin").and_then(JsonValue::as_usize);

        let (mut rest_scale, mut rest_rot, mut rest_pos) = if let Some(m_arr) = n.get("matrix").and_then(JsonValue::as_arr)
            && m_arr.len() == 16
        {
            let mut cols = [0.0f32; 16];
            for (k, v) in m_arr.iter().enumerate() {
                cols[k] = v.as_f32().unwrap_or(0.0);
            }
            let mat = Mat4::from_cols_array(&cols);
            let mat = if odyssey_z_up { mat } else { basis_m * mat * basis_m_inv };
            mat.to_scale_rotation_translation()
        } else {
            let t = json_vec3(n.get("translation")).unwrap_or(Vec3::ZERO);
            let r = json_quat_xyzw(n.get("rotation")).unwrap_or(Quat::IDENTITY);
            let s = json_vec3(n.get("scale")).unwrap_or(Vec3::ONE);
            if odyssey_z_up {
                (s, r, t)
            } else {
                // Exact basis conjugation `C * TRS * C^-1`:
                let t2 = basis_q * t;
                let r2 = (basis_q * r * basis_q.conjugate()).normalize();
                let s2 = Vec3::new(s.x, s.z, s.y);
                (s2, r2, t2)
            }
        };
        if !rest_rot.is_finite() || rest_rot.length_squared() < 1e-12 {
            rest_rot = Quat::IDENTITY;
        } else {
            rest_rot = rest_rot.normalize();
        }
        if !rest_pos.is_finite() {
            rest_pos = Vec3::ZERO;
        }
        if !rest_scale.is_finite() {
            rest_scale = Vec3::ONE;
        }
        out.push(GlbNode { name, parent: None, children, rest_pos, rest_rot, rest_scale, mesh, skin });
    }
    Ok(out)
}

fn parse_skins(
    root: &JsonValue,
    accessors: &[AccessorDef],
    views: &[BufferViewDef],
    bin: &[u8],
    odyssey_z_up: bool,
    basis_m: Mat4,
    basis_m_inv: Mat4,
) -> Result<Vec<GlbSkin>, String> {
    let Some(arr) = root.get("skins").and_then(JsonValue::as_arr) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::with_capacity(arr.len());
    for s in arr {
        let joints: Vec<usize> = s
            .get("joints")
            .and_then(JsonValue::as_arr)
            .ok_or("skin missing joints array")?
            .iter()
            .filter_map(JsonValue::as_usize)
            .collect();
        let mut inverse_bind = if let Some(acc_idx) = s.get("inverseBindMatrices").and_then(JsonValue::as_usize) {
            let acc = *accessors.get(acc_idx).ok_or("inverseBindMatrices accessor out of bounds")?;
            read_mat4_accessor(acc, views, bin)?
        } else {
            vec![Mat4::IDENTITY; joints.len()]
        };
        if inverse_bind.len() < joints.len() {
            inverse_bind.resize(joints.len(), Mat4::IDENTITY);
        }
        if !odyssey_z_up {
            for m in &mut inverse_bind {
                *m = basis_m * *m * basis_m_inv;
            }
        }
        out.push(GlbSkin { joints, inverse_bind });
    }
    Ok(out)
}

fn parse_images(root: &JsonValue, views: &[BufferViewDef], bin: &[u8]) -> Result<Vec<GlbImage>, String> {
    let Some(arr) = root.get("images").and_then(JsonValue::as_arr) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::with_capacity(arr.len());
    for (idx, img) in arr.iter().enumerate() {
        let raw_bytes: Vec<u8> = if let Some(bv_idx) = img.get("bufferView").and_then(JsonValue::as_usize) {
            let bv = *views.get(bv_idx).ok_or_else(|| format!("image {idx} bufferView {bv_idx} out of bounds"))?;
            let end = bv.byte_offset + bv.byte_length;
            if end > bin.len() {
                return Err(format!("image {idx} bufferView exceeds BIN chunk"));
            }
            bin[bv.byte_offset..end].to_vec()
        } else if let Some(uri) = img.get("uri").and_then(JsonValue::as_str)
            && let Some((_, b64)) = uri.split_once(";base64,")
        {
            decode_base64(b64)?
        } else {
            // Graceful 1x1 white placeholder if an external URI isn't embedded.
            out.push(GlbImage { width: 1, height: 1, rgba: vec![255, 255, 255, 255] });
            continue;
        };

        let decoded = decode_png_rgba(&raw_bytes)
            .map_err(|e| format!("image {idx} PNG decode failed: {e}"))?;
        out.push(decoded);
    }
    Ok(out)
}

fn decode_png_rgba(bytes: &[u8]) -> Result<GlbImage, String> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let buf_size = reader.output_buffer_size().ok_or("PNG buffer size overflow")?;
    let mut buf = vec![0u8; buf_size];
    let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let src = &buf[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => src.to_vec(),
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
            for px in src.chunks_exact(3) {
                out.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
            out
        }
        png::ColorType::GrayscaleAlpha => {
            let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
            for px in src.chunks_exact(2) {
                out.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
            }
            out
        }
        png::ColorType::Grayscale => {
            let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
            for &g in src {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            out
        }
        png::ColorType::Indexed => return Err("unexpected unexpanded indexed PNG".into()),
    };
    Ok(GlbImage { width: info.width, height: info.height, rgba })
}

fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf = [0u8; 4];
    let mut n = 0usize;
    let mut pad = 0usize;
    for b in input.bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => {
                pad += 1;
                0
            }
            _ => return Err(format!("invalid base64 byte 0x{b:02x}")),
        };
        buf[n] = val;
        n += 1;
        if n == 4 {
            out.push((buf[0] << 2) | (buf[1] >> 4));
            if pad < 2 {
                out.push((buf[1] << 4) | (buf[2] >> 2));
            }
            if pad < 1 {
                out.push((buf[2] << 6) | buf[3]);
            }
            n = 0;
            pad = 0;
        }
    }
    Ok(out)
}

fn parse_texture_sources(root: &JsonValue) -> Vec<Option<usize>> {
    let Some(arr) = root.get("textures").and_then(JsonValue::as_arr) else {
        return Vec::new();
    };
    arr.iter().map(|t| t.get("source").and_then(JsonValue::as_usize)).collect()
}

fn parse_materials(root: &JsonValue, tex_sources: &[Option<usize>]) -> Vec<GlbMaterial> {
    let Some(arr) = root.get("materials").and_then(JsonValue::as_arr) else {
        return Vec::new();
    };
    let tex_img = |info: Option<&JsonValue>| -> Option<usize> {
        let tid = info?.get("index")?.as_usize()?;
        tex_sources.get(tid).copied().flatten()
    };
    let mut out = Vec::with_capacity(arr.len());
    for (idx, m) in arr.iter().enumerate() {
        let name = m
            .get("name")
            .and_then(JsonValue::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| format!("mat_{idx}"));
        let pbr = m.get("pbrMetallicRoughness");
        let base_color_factor = pbr
            .and_then(|p| json_vec4(p.get("baseColorFactor")))
            .map(|v| v.to_array())
            .unwrap_or([1.0, 1.0, 1.0, 1.0]);
        let metallic_factor = pbr.and_then(|p| p.get("metallicFactor")).and_then(JsonValue::as_f32).unwrap_or(1.0);
        let roughness_factor = pbr.and_then(|p| p.get("roughnessFactor")).and_then(JsonValue::as_f32).unwrap_or(1.0);
        let base_color_image = tex_img(pbr.and_then(|p| p.get("baseColorTexture")));
        let metallic_roughness_image = tex_img(pbr.and_then(|p| p.get("metallicRoughnessTexture")));
        let normal_info = m.get("normalTexture");
        let normal_image = tex_img(normal_info);
        let normal_scale = normal_info.and_then(|n| n.get("scale")).and_then(JsonValue::as_f32).unwrap_or(1.0);
        let occ_info = m.get("occlusionTexture");
        let occlusion_image = tex_img(occ_info);
        let occlusion_strength = occ_info.and_then(|o| o.get("strength")).and_then(JsonValue::as_f32).unwrap_or(1.0);
        let emissive_image = tex_img(m.get("emissiveTexture"));
        let emissive_factor = json_vec3(m.get("emissiveFactor"))
            .map(|v| v.to_array())
            .unwrap_or([0.0, 0.0, 0.0]);
        let alpha_mode = match m.get("alphaMode").and_then(JsonValue::as_str) {
            Some("MASK") => GlbAlphaMode::Mask,
            Some("BLEND") => GlbAlphaMode::Blend,
            _ => GlbAlphaMode::Opaque,
        };
        let alpha_cutoff = m.get("alphaCutoff").and_then(JsonValue::as_f32).unwrap_or(0.5);
        let double_sided = m.get("doubleSided").and_then(JsonValue::as_bool).unwrap_or(false);
        out.push(GlbMaterial {
            name,
            base_color_factor,
            metallic_factor,
            roughness_factor,
            emissive_factor,
            normal_scale,
            occlusion_strength,
            alpha_mode,
            alpha_cutoff,
            double_sided,
            base_color_image,
            normal_image,
            metallic_roughness_image,
            occlusion_image,
            emissive_image,
        });
    }
    out
}

fn parse_meshes(
    root: &JsonValue,
    accessors: &[AccessorDef],
    views: &[BufferViewDef],
    bin: &[u8],
    odyssey_z_up: bool,
    basis_q: Quat,
) -> Result<Vec<Vec<GlbPrimitive>>, String> {
    let Some(arr) = root.get("meshes").and_then(JsonValue::as_arr) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::with_capacity(arr.len());
    for mesh in arr {
        let Some(prims) = mesh.get("primitives").and_then(JsonValue::as_arr) else {
            out.push(Vec::new());
            continue;
        };
        let mut mesh_out = Vec::with_capacity(prims.len());
        for prim in prims {
            // Only standard TRIANGLES (mode 4 or omitted).
            let mode = prim.get("mode").and_then(JsonValue::as_u32).unwrap_or(4);
            if mode != 4 {
                continue;
            }
            let attrs = prim.get("attributes").and_then(JsonValue::as_obj).ok_or("primitive missing attributes")?;
            let pos_acc = attrs
                .get("POSITION")
                .and_then(JsonValue::as_usize)
                .and_then(|i| accessors.get(i).copied())
                .ok_or("primitive missing POSITION accessor")?;
            let mut positions = read_vec3_accessor(pos_acc, views, bin)?;
            let v_count = positions.len();
            if !odyssey_z_up {
                for p in &mut positions {
                    *p = basis_q * *p;
                }
            }

            let indices = if let Some(idx_i) = prim.get("indices").and_then(JsonValue::as_usize) {
                let acc = *accessors.get(idx_i).ok_or("primitive indices accessor out of bounds")?;
                read_indices_accessor(acc, views, bin)?
            } else {
                (0..v_count as u32).collect()
            };

            let mut normals = if let Some(n_i) = attrs.get("NORMAL").and_then(JsonValue::as_usize) {
                let acc = *accessors.get(n_i).ok_or("primitive NORMAL accessor out of bounds")?;
                let mut ns = read_vec3_accessor(acc, views, bin)?;
                if !odyssey_z_up {
                    for n in &mut ns {
                        *n = (basis_q * *n).normalize_or_zero();
                    }
                } else {
                    for n in &mut ns {
                        *n = n.normalize_or_zero();
                    }
                }
                ns
            } else {
                compute_smooth_normals(&positions, &indices)
            };
            normals.resize(v_count, Vec3::Z);

            let mut uvs = if let Some(uv_i) = attrs.get("TEXCOORD_0").and_then(JsonValue::as_usize) {
                let acc = *accessors.get(uv_i).ok_or("primitive TEXCOORD_0 accessor out of bounds")?;
                read_vec2_accessor(acc, views, bin)?
            } else {
                vec![[0.0, 0.0]; v_count]
            };
            uvs.resize(v_count, [0.0, 0.0]);

            let mut tangents = if let Some(t_i) = attrs.get("TANGENT").and_then(JsonValue::as_usize) {
                let acc = *accessors.get(t_i).ok_or("primitive TANGENT accessor out of bounds")?;
                let mut ts = read_vec4_accessor(acc, views, bin)?;
                for t in &mut ts {
                    let xyz = if odyssey_z_up { t.truncate() } else { basis_q * t.truncate() }.normalize_or_zero();
                    let w = if t.w < 0.0 { -1.0 } else { 1.0 };
                    *t = xyz.extend(w);
                }
                ts
            } else {
                compute_fallback_tangents(&positions, &normals, &uvs, &indices)
            };
            tangents.resize(v_count, Vec4::new(1.0, 0.0, 0.0, 1.0));

            let joints = if let Some(j_i) = attrs.get("JOINTS_0").and_then(JsonValue::as_usize) {
                let acc = *accessors.get(j_i).ok_or("primitive JOINTS_0 accessor out of bounds")?;
                read_joints_accessor(acc, views, bin)?
            } else {
                Vec::new()
            };

            let weights = if let Some(w_i) = attrs.get("WEIGHTS_0").and_then(JsonValue::as_usize) {
                let acc = *accessors.get(w_i).ok_or("primitive WEIGHTS_0 accessor out of bounds")?;
                read_weights_accessor(acc, views, bin)?
            } else {
                Vec::new()
            };

            let material_idx = prim.get("material").and_then(JsonValue::as_usize);
            mesh_out.push(GlbPrimitive {
                node_idx: 0,
                skin_idx: None,
                material_idx,
                positions,
                normals,
                tangents,
                uvs,
                joints,
                weights,
                indices,
            });
        }
        out.push(mesh_out);
    }
    Ok(out)
}

/// Computes area-weighted smooth vertex normals when a glTF primitive omits `NORMAL`.
fn compute_smooth_normals(positions: &[Vec3], indices: &[u32]) -> Vec<Vec3> {
    let mut accum = vec![Vec3::ZERO; positions.len()];
    for tri in indices.chunks_exact(3) {
        let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        if i0 >= positions.len() || i1 >= positions.len() || i2 >= positions.len() {
            continue;
        }
        let n = (positions[i1] - positions[i0]).cross(positions[i2] - positions[i0]);
        accum[i0] += n;
        accum[i1] += n;
        accum[i2] += n;
    }
    accum
        .into_iter()
        .map(|n| if n.length_squared() > 1e-12 { n.normalize() } else { Vec3::Z })
        .collect()
}

/// Computes Lengyel/MikkTSpace-style smooth per-vertex UV tangents & handedness `w` when a
/// glTF primitive omits `TANGENT`.
pub fn compute_fallback_tangents(
    positions: &[Vec3],
    normals: &[Vec3],
    uvs: &[[f32; 2]],
    indices: &[u32],
) -> Vec<Vec4> {
    let n = positions.len();
    let mut tan1 = vec![Vec3::ZERO; n];
    let mut tan2 = vec![Vec3::ZERO; n];

    for tri in indices.chunks_exact(3) {
        let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        if i0 >= n || i1 >= n || i2 >= n {
            continue;
        }
        let p0 = positions[i0];
        let p1 = positions[i1];
        let p2 = positions[i2];
        let uv0 = uvs[i0];
        let uv1 = uvs[i1];
        let uv2 = uvs[i2];

        let e1 = p1 - p0;
        let e2 = p2 - p0;
        let du1 = uv1[0] - uv0[0];
        let dv1 = uv1[1] - uv0[1];
        let du2 = uv2[0] - uv0[0];
        let dv2 = uv2[1] - uv0[1];
        let det = du1 * dv2 - du2 * dv1;
        if det.abs() < 1e-9 {
            continue;
        }
        let r = 1.0 / det;
        let sdir = (e1 * dv2 - e2 * dv1) * r;
        let tdir = (e2 * du1 - e1 * du2) * r;

        tan1[i0] += sdir;
        tan1[i1] += sdir;
        tan1[i2] += sdir;
        tan2[i0] += tdir;
        tan2[i1] += tdir;
        tan2[i2] += tdir;
    }

    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let norm = normals[i].normalize_or_zero();
        let t = tan1[i];
        // Gram-Schmidt orthogonalize T against N.
        let ortho = t - norm * norm.dot(t);
        let (dir, w) = if ortho.length_squared() > 1e-10 {
            let dir = ortho.normalize();
            let w = if norm.cross(t).dot(tan2[i]) < 0.0 { -1.0 } else { 1.0 };
            (dir, w)
        } else {
            let fallback = if norm.x.abs() < 0.85 { Vec3::X } else { Vec3::Y };
            let dir = (fallback - norm * norm.dot(fallback)).normalize_or_zero();
            (if dir.length_squared() > 1e-6 { dir } else { Vec3::X }, 1.0)
        };
        out.push(dir.extend(w));
    }
    out
}

fn build_walk_order(nodes: &[GlbNode]) -> Vec<usize> {
    let mut order = Vec::with_capacity(nodes.len());
    let mut visited = vec![false; nodes.len()];
    fn dfs(idx: usize, nodes: &[GlbNode], visited: &mut [bool], order: &mut Vec<usize>) {
        if idx >= nodes.len() || visited[idx] {
            return;
        }
        visited[idx] = true;
        order.push(idx);
        for &c in &nodes[idx].children {
            dfs(c, nodes, visited, order);
        }
    }
    for i in 0..nodes.len() {
        if nodes[i].parent.is_none() {
            dfs(i, nodes, &mut visited, &mut order);
        }
    }
    for i in 0..nodes.len() {
        if !visited[i] {
            dfs(i, nodes, &mut visited, &mut order);
        }
    }
    order
}

fn compute_rest_world(nodes: &[GlbNode], walk_order: &[usize]) -> (Vec<Mat4>, Vec<Quat>) {
    let mut world = vec![Mat4::IDENTITY; nodes.len()];
    let mut world_rot = vec![Quat::IDENTITY; nodes.len()];
    for &idx in walk_order {
        let n = &nodes[idx];
        let local = Mat4::from_scale_rotation_translation(n.rest_scale, n.rest_rot, n.rest_pos);
        if let Some(p) = n.parent {
            world[idx] = world[p] * local;
            world_rot[idx] = (world_rot[p] * n.rest_rot).normalize();
        } else {
            world[idx] = local;
            world_rot[idx] = n.rest_rot.normalize();
        }
    }
    (world, world_rot)
}

/// Builds a lightweight skeleton-only `tsl_formats::mdl::Model` mirror of the GLB's node tree so
/// `ExtendedRigSolver::from_model` and `RobeClothSim::from_model` run identically on GLB hierarchies!
fn build_skeleton_model(name: &str, nodes: &[GlbNode]) -> Model {
    let mut mdl_nodes = Vec::with_capacity(nodes.len());
    let mut names = Vec::with_capacity(nodes.len());
    for (idx, n) in nodes.iter().enumerate() {
        names.push(n.name.clone());
        mdl_nodes.push(Node {
            flags: NODE_HEADER,
            supernode: idx as u16,
            name_index: idx as u16,
            name: n.name.clone(),
            parent: n.parent,
            children: n.children.clone(),
            position: n.rest_pos.to_array(),
            orientation: [n.rest_rot.w, n.rest_rot.x, n.rest_rot.y, n.rest_rot.z],
            controllers: Vec::new(),
            part: Part::None,
        });
    }
    let head_root = nodes.iter().position(|n| n.parent.is_none());
    Model {
        game: Game::Kotor2,
        function_pointers: Game::KOTOR2_MODEL,
        name: name.to_string(),
        classification: 4,
        subclassification: 0,
        unknown: 0,
        affected_by_fog: true,
        node_count: mdl_nodes.len() as u32,
        child_model_count: 0,
        bounding_box: [[-0.5, -0.5, 0.0], [0.5, 0.5, 1.9]],
        radius: 1.0,
        animation_scale: 1.0,
        supermodel: None,
        head_root,
        mdx_offset: 0,
        mdx_size: 0,
        names,
        nodes: mdl_nodes,
        animations: Vec::new(),
    }
}

fn read_u32_le(bytes: &[u8], off: usize) -> Result<u32, String> {
    let arr: [u8; 4] = bytes
        .get(off..off + 4)
        .ok_or("unexpected EOF reading u32")?
        .try_into()
        .map_err(|_| "u32 slice error")?;
    Ok(u32::from_le_bytes(arr))
}

fn json_vec3(v: Option<&JsonValue>) -> Option<Vec3> {
    let a = v?.as_arr()?;
    if a.len() < 3 {
        return None;
    }
    Some(Vec3::new(a[0].as_f32()?, a[1].as_f32()?, a[2].as_f32()?))
}

fn json_vec4(v: Option<&JsonValue>) -> Option<Vec4> {
    let a = v?.as_arr()?;
    if a.len() < 4 {
        return None;
    }
    Some(Vec4::new(a[0].as_f32()?, a[1].as_f32()?, a[2].as_f32()?, a[3].as_f32()?))
}

fn json_quat_xyzw(v: Option<&JsonValue>) -> Option<Quat> {
    let v = json_vec4(v)?;
    let q = Quat::from_xyzw(v.x, v.y, v.z, v.w);
    Some(if q.length_squared() > 1e-12 { q.normalize() } else { Quat::IDENTITY })
}

// ============================================================================
// 3. Live Skeleton Retargeting + Tier-3 ExtendedRigSolver + 4/5-Link Cloth Sim
// ============================================================================

/// Zero-allocation per-instance CPU retargeting, Tier-3 bone-control, cloth physics, and skinning state.
pub struct GlbInstanceState {
    /// Precomputed `(glb_node_idx, k2_node_idx)` bone mapping (excludes cloth-driven chains so
    /// `RobeClothSim` simulates 4–5 link robes, capes, sleeves, and lekku directly on the GLB rig!).
    bone_map: Vec<Option<usize>>,
    /// Matching root translation node pair `(glb_node_idx, k2_node_idx)` (e.g. `rootdummy`).
    root_trans_pair: Option<(usize, usize)>,
    /// Precomputed KOTOR II rest model-space rotations (one per K2 node).
    k2_rest_rot: Vec<Quat>,
    /// Precomputed KOTOR II rest model-space positions (one per K2 node).
    k2_rest_pos: Vec<Vec3>,
    /// Tier-3 `ForearmTwist` (`R/LforearmL_g`) & `MidSpineSplit` (`torsoMid_g`) solver on the GLB rig.
    pub ext_rig: ExtendedRigSolver,
    /// Tier-3 4–5 link robe, cape, sleeve, lekku & tendril Verlet cloth solver on the GLB rig.
    pub cloth_sim: RobeClothSim,
    /// Optional live counter-rotating rotary drill nodes (`r_drill_spin`, `l_drill_spin`).
    r_drill_spin_idx: Option<usize>,
    l_drill_spin_idx: Option<usize>,
    /// Optional forearm nodes (`rforearm_g`, `lforearm_g`) tracked to surge drill RPM during attacks.
    r_drill_arm_idx: Option<usize>,
    l_drill_arm_idx: Option<usize>,
    /// Accumulated rotary drill spin angle (rad) & smoothed spin velocity (rad/s).
    drill_spin_angle: f32,
    drill_spin_speed: f32,
    prev_root_pos: Option<Vec3>,
    prev_r_arm_rot: Option<Quat>,
    prev_l_arm_rot: Option<Quat>,
    drill_still_accum_s: f32,
    /// Scratch buffers (allocated ONCE, zero per-frame allocations!).
    pose_local: Vec<(Vec3, Quat)>,
    pose_scale: Vec<f32>,
    glb_world: Vec<Mat4>,
    glb_world_rot: Vec<Quat>,
    skin_mats: Vec<Mat4>,
    /// Per-primitive skinned GPU vertex scratch buffers (allocated once).
    pub skinned_verts: Vec<Vec<PbrVertex>>,
}

impl GlbInstanceState {
    /// Initializes zero-allocation retargeting & skinning buffers pairing `asset` with a KOTOR II `Instance`.
    pub fn new(asset: &GlbAsset, k2_model: &Model, k2_rest_model: &[Mat4]) -> Self {
        let ext_rig = ExtendedRigSolver::from_model(&asset.skel_model);
        let cloth_sim = RobeClothSim::from_model(&asset.skel_model);

        // Identify GLB bones owned by `RobeClothSim` so we do not overwrite their physics with
        // stock 2004 cloth bone keys when Tier-3 cloth simulation is active on the GLB skeleton!
        let cloth_owned_names: HashSet<&'static str> = if !cloth_sim.is_empty() {
            [
                "frobe1_g", "frobe2_g", "frobe3_g", "frobe4_g", "frobe5_g",
                "mrobe1_g", "mrobe2_g", "mrobe3_g", "mrobe4_g", "mrobe5_g",
                "lrobe1_g", "lrobe2_g", "lrobe3_g", "lrobe4_g", "lrobe5_g",
                "rrobe1_g", "rrobe2_g", "rrobe3_g", "rrobe4_g", "rrobe5_g",
                "lsleeve1_g", "lsleeve2_g", "lsleeve3_g",
                "rsleeve1_g", "rsleeve2_g", "rsleeve3_g",
                "cape1_g", "cape2_g", "cape3_g", "cape4_g", "cape5_g",
                "cloak1_g", "cloak2_g", "cloak3_g", "cloak4_g", "cloak5_g",
                "lekkul1_g", "lekkul2_g", "lekkul3_g", "lekkul4_g",
                "lekkur1_g", "lekkur2_g", "lekkur3_g", "lekkur4_g",
                "tentacle1_g", "tentacle2_g", "tentacle3_g", "tentacle4_g",
            ]
            .into_iter()
            .collect()
        } else {
            HashSet::new()
        };

        let mut k2_by_name: HashMap<String, usize> = HashMap::with_capacity(k2_model.nodes.len());
        for (i, n) in k2_model.nodes.iter().enumerate() {
            k2_by_name.entry(n.name.to_ascii_lowercase()).or_insert(i);
        }

        let mut bone_map = vec![None; asset.nodes.len()];
        let mut root_trans_pair = None;
        let mut r_drill_spin_idx = None;
        let mut l_drill_spin_idx = None;
        let mut r_drill_arm_idx = None;
        let mut l_drill_arm_idx = None;
        for (g_idx, g_node) in asset.nodes.iter().enumerate() {
            let lower = g_node.name.to_ascii_lowercase();
            if lower == "r_drill_spin" {
                r_drill_spin_idx = Some(g_idx);
                continue;
            }
            if lower == "l_drill_spin" {
                l_drill_spin_idx = Some(g_idx);
                continue;
            }
            if lower == "rforearm_g" || (lower == "rforearm" && r_drill_arm_idx.is_none()) {
                r_drill_arm_idx = Some(g_idx);
            }
            if lower == "lforearm_g" || (lower == "lforearm" && l_drill_arm_idx.is_none()) {
                l_drill_arm_idx = Some(g_idx);
            }
            if cloth_owned_names.contains(lower.as_str()) {
                continue;
            }
            if let Some(&k_idx) = k2_by_name.get(&lower) {
                bone_map[g_idx] = Some(k_idx);
                if lower == "rootdummy" {
                    root_trans_pair = Some((g_idx, k_idx));
                }
            }
        }
        // Fallback root translation pair if `rootdummy` is absent (e.g. head/creature models).
        if root_trans_pair.is_none() {
            for &g_idx in &asset.walk_order {
                if let Some(k_idx) = bone_map[g_idx] {
                    root_trans_pair = Some((g_idx, k_idx));
                    break;
                }
            }
        }

        let k2_rest_rot: Vec<Quat> = k2_rest_model.iter().map(mat4_rotation).collect();
        let k2_rest_pos: Vec<Vec3> = k2_rest_model.iter().map(|m| m.w_axis.truncate()).collect();

        let pose_local: Vec<(Vec3, Quat)> = asset.nodes.iter().map(|n| (n.rest_pos, n.rest_rot)).collect();
        let pose_scale: Vec<f32> = asset
            .nodes
            .iter()
            .map(|n| (n.rest_scale.x + n.rest_scale.y + n.rest_scale.z) / 3.0)
            .collect();
        let glb_world = asset.rest_world.clone();
        let glb_world_rot = asset.rest_world_rot.clone();
        let skin_mats = vec![Mat4::IDENTITY; asset.max_skin_joints];

        let skinned_verts: Vec<Vec<PbrVertex>> = asset
            .primitives
            .iter()
            .map(|p| {
                (0..p.positions.len())
                    .map(|v| PbrVertex {
                        position: p.positions[v].to_array(),
                        normal: p.normals[v].to_array(),
                        tangent: p.tangents[v].to_array(),
                        uv0: p.uvs[v],
                    })
                    .collect()
            })
            .collect();

        Self {
            bone_map,
            root_trans_pair,
            k2_rest_rot,
            k2_rest_pos,
            ext_rig,
            cloth_sim,
            r_drill_spin_idx,
            l_drill_spin_idx,
            r_drill_arm_idx,
            l_drill_arm_idx,
            drill_spin_angle: 0.0,
            drill_spin_speed: 10.0,
            prev_root_pos: None,
            prev_r_arm_rot: None,
            prev_l_arm_rot: None,
            drill_still_accum_s: 0.0,
            pose_local,
            pose_scale,
            glb_world,
            glb_world_rot,
            skin_mats,
            skinned_verts,
        }
    }

    /// Retargets the KOTOR II instance's live evaluated pose onto `asset`'s full extended skeleton,
    /// runs Tier-3 `ForearmTwist` + `MidSpineSplit` + 4/5-link `RobeClothSim`, and skins all
    /// primitive vertices in-place with **zero heap allocations**.
    pub fn skin_from_instance(
        &mut self,
        asset: &GlbAsset,
        inst: &Instance,
        root_world: Mat4,
        dt: f32,
    ) {
        self.skin_from_model_space(asset, &inst.model_space, root_world, dt);
    }

    /// Pure slice entry point taking the KOTOR II instance's live `model_space` node matrices
    /// and actor world transform `root_world` (easy to unit-test headlessly without a `Scene`!).
    pub fn skin_from_model_space(
        &mut self,
        asset: &GlbAsset,
        k2_model_space: &[Mat4],
        root_world: Mat4,
        dt: f32,
    ) {
        let n_nodes = asset.nodes.len();
        if n_nodes == 0 {
            return;
        }

        // 1. Reset GLB local pose to rest (zero allocations).
        for i in 0..n_nodes {
            let nd = &asset.nodes[i];
            self.pose_local[i] = (nd.rest_pos, nd.rest_rot);
            self.pose_scale[i] = (nd.rest_scale.x + nd.rest_scale.y + nd.rest_scale.z) / 3.0;
        }

        // 2. Retarget matching animated bones in topological parent-before-child order using
        //    basis-invariant model-space rotation deltas (`D_w = R_k2_cur * R_k2_rest^-1`).
        //    Works identically whether the GLB uses KOTOR II empty axes OR Blender armature rolls!
        let k2_len = k2_model_space.len().min(self.k2_rest_rot.len());
        for &g_idx in &asset.walk_order {
            let parent_rot = asset.nodes[g_idx]
                .parent
                .map_or(Quat::IDENTITY, |p| self.glb_world_rot[p]);

            if let Some(k_idx) = self.bone_map[g_idx]
                && k_idx < k2_len
            {
                let r_k2_cur = mat4_rotation(&k2_model_space[k_idx]);
                let r_k2_rest = self.k2_rest_rot[k_idx];
                let d_w = (r_k2_cur * r_k2_rest.conjugate()).normalize();
                let target_glb_w = (d_w * asset.rest_world_rot[g_idx]).normalize();
                let local_q = (parent_rot.conjugate() * target_glb_w).normalize();
                self.pose_local[g_idx].1 = local_q;
                self.glb_world_rot[g_idx] = target_glb_w;
            } else {
                self.glb_world_rot[g_idx] = (parent_rot * self.pose_local[g_idx].1).normalize();
            }
        }

        // Transfer live root translation delta (e.g. `rootdummy` hop/crouch/bob).
        if let Some((g_root, k_root)) = self.root_trans_pair
            && k_root < k2_len
        {
            let delta_pos = k2_model_space[k_root].w_axis.truncate() - self.k2_rest_pos[k_root];
            if delta_pos.is_finite() && delta_pos.length_squared() > 1e-10 {
                let parent_rot = asset.nodes[g_root]
                    .parent
                    .map_or(Quat::IDENTITY, |p| self.glb_world_rot[p]);
                self.pose_local[g_root].0 = asset.nodes[g_root].rest_pos + parent_rot.conjugate() * delta_pos;
            }
        }

        // 3. Run Tier-3 ExtendedRigSolver (`R/LforearmL_g` 50/50 twist + `torsoMid_g` 45/55 spine)
        //    directly on the GLB skeleton!
        self.ext_rig.solve_local(&mut self.pose_local);

        // 4. Run Tier-3 4–5 link RobeClothSim (robes, capes, sleeves, lekku, tendrils) directly
        //    on the GLB's extended skeleton in live world space!
        if !self.cloth_sim.is_empty() {
            let world_pos = root_world.w_axis.truncate();
            let fwd_xy = root_world.y_axis.truncate();
            let model_yaw = if fwd_xy.length_squared() > 1e-6 {
                fwd_xy.y.atan2(fwd_xy.x) - std::f32::consts::FRAC_PI_2
            } else {
                0.0
            };
            self.cloth_sim.step_local(
                &asset.skel_model,
                &mut self.pose_local,
                &self.pose_scale,
                world_pos,
                model_yaw,
                world_pos.z,
                dt,
                false,
            );
        }

        // 4b. Live counter-rotating rotary arm-drill spin (`r_drill_spin` +angle, `l_drill_spin` -angle)
        //     applied in each drill node's own local `+Y` shaft axis (right-multiply preserves `rest_rot`
        //     alignment along `+X`/`-X` forearms with zero wobble!).
        if self.r_drill_spin_idx.is_some() || self.l_drill_spin_idx.is_some() {
            let cur_root_pos = root_world.w_axis.truncate();
            let cur_r_arm = self.r_drill_arm_idx.map(|i| self.glb_world_rot[i]);
            let cur_l_arm = self.l_drill_arm_idx.map(|i| self.glb_world_rot[i]);

            if dt > 0.0 && dt.is_finite() {
                let root_speed = self.prev_root_pos.map_or(0.0, |prev| {
                    let d = cur_root_pos.distance(prev);
                    if d.is_finite() && d < 12.0 { d / dt } else { 0.0 }
                });
                let r_arm_vel = match (cur_r_arm, self.prev_r_arm_rot) {
                    (Some(c), Some(p)) => c.angle_between(p) / dt,
                    _ => 0.0,
                };
                let l_arm_vel = match (cur_l_arm, self.prev_l_arm_rot) {
                    (Some(c), Some(p)) => c.angle_between(p) / dt,
                    _ => 0.0,
                };
                let arm_ang_vel = r_arm_vel.max(l_arm_vel);

                if root_speed < 0.08 && arm_ang_vel < 0.25 {
                    self.drill_still_accum_s = (self.drill_still_accum_s + dt).min(3.0);
                } else {
                    self.drill_still_accum_s = (self.drill_still_accum_s - dt * 4.0).max(0.0);
                }

                let target_speed = if self.drill_still_accum_s > 0.75 {
                    let t = ((self.drill_still_accum_s - 0.75) / 0.75).clamp(0.0, 1.0);
                    10.0 + (2.5 - 10.0) * t
                } else {
                    let surge = (root_speed * 2.2 + arm_ang_vel * 5.2).clamp(0.0, 26.0);
                    (10.0 + surge).min(36.0)
                };
                let slew = (dt * 7.5).clamp(0.0, 1.0);
                self.drill_spin_speed += (target_speed - self.drill_spin_speed) * slew;
                self.drill_spin_angle = (self.drill_spin_angle + self.drill_spin_speed * dt)
                    .rem_euclid(std::f32::consts::TAU);
            }

            self.prev_root_pos = Some(cur_root_pos);
            self.prev_r_arm_rot = cur_r_arm;
            self.prev_l_arm_rot = cur_l_arm;

            if let Some(idx) = self.r_drill_spin_idx {
                self.pose_local[idx].1 = (self.pose_local[idx].1
                    * Quat::from_rotation_y(self.drill_spin_angle))
                .normalize();
            }
            if let Some(idx) = self.l_drill_spin_idx {
                self.pose_local[idx].1 = (self.pose_local[idx].1
                    * Quat::from_rotation_y(-self.drill_spin_angle))
                .normalize();
            }
        }

        // 5. Evaluate final GLB model-space FK matrices (zero heap allocations).
        for &g_idx in &asset.walk_order {
            let (lp, lq) = self.pose_local[g_idx];
            let ls = asset.nodes[g_idx].rest_scale;
            let local_m = Mat4::from_scale_rotation_translation(ls, lq, lp);
            self.glb_world[g_idx] = match asset.nodes[g_idx].parent {
                Some(p) => self.glb_world[p] * local_m,
                None => local_m,
            };
        }

        // 6. Skin all skinned primitives into preallocated `self.skinned_verts` buffers!
        for (prim_idx, prim) in asset.primitives.iter().enumerate() {
            let Some(skin_idx) = prim.skin_idx else { continue };
            let Some(skin) = asset.skins.get(skin_idx) else { continue };
            if prim.joints.len() != prim.positions.len() || prim.weights.len() != prim.positions.len() {
                continue;
            }

            let jc = skin.joints.len();
            if self.skin_mats.len() < jc {
                self.skin_mats.resize(jc, Mat4::IDENTITY);
            }
            for j in 0..jc {
                let node_idx = skin.joints[j];
                let world_j = self.glb_world.get(node_idx).copied().unwrap_or(Mat4::IDENTITY);
                self.skin_mats[j] = world_j * skin.inverse_bind[j];
            }

            let dst = &mut self.skinned_verts[prim_idx];
            for v in 0..prim.positions.len() {
                let js = prim.joints[v];
                let ws = prim.weights[v];
                let p_rest = prim.positions[v];
                let n_rest = prim.normals[v];
                let t_rest = prim.tangents[v];
                let t_xyz = t_rest.truncate();

                let mut pos = Vec3::ZERO;
                let mut norm = Vec3::ZERO;
                let mut tang = Vec3::ZERO;

                for k in 0..4 {
                    let w = ws[k];
                    if w <= 1e-6 {
                        continue;
                    }
                    let j = js[k] as usize;
                    if j < jc {
                        let m = &self.skin_mats[j];
                        pos += m.transform_point3(p_rest) * w;
                        norm += m.transform_vector3(n_rest) * w;
                        tang += m.transform_vector3(t_xyz) * w;
                    }
                }

                let norm = if norm.length_squared() > 1e-10 { norm.normalize() } else { n_rest };
                let tang = if tang.length_squared() > 1e-10 { tang.normalize() } else { t_xyz };
                dst[v].position = pos.to_array();
                dst[v].normal = norm.to_array();
                dst[v].tangent = [tang.x, tang.y, tang.z, t_rest.w];
            }
        }
    }

    /// Returns the live model-space transform of GLB node `node_idx` after [`Self::skin_from_instance`].
    #[inline]
    pub fn node_world(&self, node_idx: usize) -> Mat4 {
        self.glb_world.get(node_idx).copied().unwrap_or(Mat4::IDENTITY)
    }
}

/// Extracts a clean unit rotation quaternion from an affine `Mat4` (handles scaled matrices safely).
#[inline]
fn mat4_rotation(m: &Mat4) -> Quat {
    let x = m.x_axis.truncate().normalize_or_zero();
    let y = m.y_axis.truncate().normalize_or_zero();
    let z = m.z_axis.truncate().normalize_or_zero();
    if x.length_squared() < 1e-6 || y.length_squared() < 1e-6 || z.length_squared() < 1e-6 {
        return Quat::IDENTITY;
    }
    Quat::from_mat3(&Mat3::from_cols(x, y, z)).normalize()
}

// ============================================================================
// 4. GPU PBR Renderer (`RedeemedPbrGpu`)
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct PbrLightGpu {
    position: [f32; 4],
    diffuse: [f32; 4],
    ambient: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct PbrDrawUniform {
    model: [[f32; 4]; 4],
    base_color: [f32; 4],
    emissive_alpha: [f32; 4],
    pbr_params: [f32; 4],
    ambient_info: [f32; 4],
    hemi_sky: [f32; 4],
    hemi_ground: [f32; 4],
    lights: [PbrLightGpu; MAX_PBR_LIGHTS],
    trauma: [f32; 4],
    wounds: [[f32; 4]; 4],
}

const _: () = assert!(size_of::<PbrDrawUniform>() as u64 <= PBR_DRAW_STRIDE);

struct GlbPrimitiveGpu {
    index_buffer: wgpu::Buffer,
    index_count: u32,
    /// Immutable vertex buffer used only for unskinned/rigid primitives (shared across instances!).
    static_vertex_buffer: Option<wgpu::Buffer>,
    material_idx: usize,
    skinned: bool,
    node_idx: usize,
}

struct GlbGpuTemplate {
    asset: GlbAsset,
    /// Shared per-material GPU bind groups (textures deduplicated by glTF image index!).
    material_groups: Vec<wgpu::BindGroup>,
    primitives: Vec<GlbPrimitiveGpu>,
}

struct GlbInstanceGpu {
    resref: String,
    model_ptr: usize,
    template: Arc<GlbGpuTemplate>,
    state: GlbInstanceState,
    /// Per-primitive dynamic vertex buffers ONLY for skinned primitives (preallocated once).
    vertex_buffers: Vec<Option<wgpu::Buffer>>,
}

struct PendingPbrDraw {
    instance_idx: usize,
    prim_idx: usize,
    uniform_slot: u32,
    blend: bool,
    double_sided: bool,
}

/// Opt-in Tier-3 `.glb` Cook-Torrance GGX PBR renderer owned by `Gpu` when `--redeemed-pack`
/// declares `[models]` overrides (`None` in 100% vanilla mode!).
pub struct RedeemedPbrGpu {
    opaque_culled: wgpu::RenderPipeline,
    opaque_twosided: wgpu::RenderPipeline,
    blend_culled: wgpu::RenderPipeline,
    blend_twosided: wgpu::RenderPipeline,
    draw_layout: wgpu::BindGroupLayout,
    material_layout: wgpu::BindGroupLayout,
    draw_buffer: wgpu::Buffer,
    draw_capacity: u64,
    draw_group: wgpu::BindGroup,
    white_tex: wgpu::TextureView,
    flat_normal_tex: wgpu::TextureView,
    templates: HashMap<String, Arc<GlbGpuTemplate>>,
    instances: HashMap<usize, GlbInstanceGpu>,
    draw_list: Vec<PendingPbrDraw>,
    uniform_bytes: Vec<u8>,
    last_scene_time: Option<f32>,
}

impl RedeemedPbrGpu {
    /// Creates the PBR pipelines & default textures sharing `Gpu`'s exact `globals_layout` and MSAA `samples`.
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        globals_layout: &wgpu::BindGroupLayout,
        samples: u32,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("redeemed_pbr"),
            source: wgpu::ShaderSource::Wgsl(include_str!("redeemed_pbr.wgsl").into()),
        });

        let draw_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("redeemed_pbr_draw"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: NonZeroU64::new(size_of::<PbrDrawUniform>() as u64),
                },
                count: None,
            }],
        });

        let tex_entry = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let material_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("redeemed_pbr_material"),
            entries: &[tex_entry(0), tex_entry(1), tex_entry(2), tex_entry(3), tex_entry(4)],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("redeemed_pbr"),
            bind_group_layouts: &[globals_layout, &draw_layout, &material_layout],
            push_constant_ranges: &[],
        });

        let build_pipe = |blend: bool, double_sided: bool| -> wgpu::RenderPipeline {
            let vertex_layout = wgpu::VertexBufferLayout {
                array_stride: size_of::<PbrVertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &wgpu::vertex_attr_array![
                    0 => Float32x3,
                    1 => Float32x3,
                    2 => Float32x4,
                    3 => Float32x2
                ],
            };
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("redeemed_pbr"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_pbr"),
                    compilation_options: Default::default(),
                    buffers: std::slice::from_ref(&vertex_layout),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_pbr"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: COLOUR_FORMAT,
                        blend: Some(if blend { wgpu::BlendState::ALPHA_BLENDING } else { wgpu::BlendState::REPLACE }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: if double_sided { None } else { Some(wgpu::Face::Back) },
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: !blend,
                    depth_compare: wgpu::CompareFunction::LessEqual,
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState { count: samples, mask: !0, alpha_to_coverage_enabled: false },
                multiview: None,
                cache: None,
            })
        };

        let opaque_culled = build_pipe(false, false);
        let opaque_twosided = build_pipe(false, true);
        let blend_culled = build_pipe(true, false);
        let blend_twosided = build_pipe(true, true);

        let draw_capacity = 32;
        let (draw_buffer, draw_group) = create_pbr_draw_buffer(device, &draw_layout, draw_capacity);

        let white_tex = upload_rgba_texture(device, queue, "pbr_white", 1, 1, &[255, 255, 255, 255]);
        let flat_normal_tex = upload_rgba_texture(device, queue, "pbr_flat_normal", 1, 1, &[128, 128, 255, 255]);

        Self {
            opaque_culled,
            opaque_twosided,
            blend_culled,
            blend_twosided,
            draw_layout,
            material_layout,
            draw_buffer,
            draw_capacity,
            draw_group,
            white_tex,
            flat_normal_tex,
            templates: HashMap::new(),
            instances: HashMap::new(),
            draw_list: Vec::with_capacity(32),
            uniform_bytes: Vec::with_capacity((draw_capacity * PBR_DRAW_STRIDE) as usize),
            last_scene_time: None,
        }
    }

    /// Loads all `.glb` model overrides from `overrides` (lowercase resref -> `.glb` file path).
    pub fn load_overrides(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        overrides: &HashMap<String, PathBuf>,
    ) {
        self.templates.clear();
        self.instances.clear();
        self.last_scene_time = None;
        for (resref, path) in overrides {
            let key = resref.trim().to_ascii_lowercase();
            match GlbAsset::load(path) {
                Ok(asset) => {
                    let prim_count = asset.primitives.len();
                    let bone_count = asset.nodes.len();
                    let img_count = asset.images.len();
                    let template = self.upload_template(device, queue, asset);
                    println!(
                        "redeemed glb: mounted [{key}] <- {} ({prim_count} prims, {bone_count} bones, {img_count} PNGs)",
                        path.display()
                    );
                    self.templates.insert(key, Arc::new(template));
                }
                Err(e) => {
                    eprintln!("redeemed glb: failed loading [{key}] ({}): {e}", path.display());
                }
            }
        }
    }

    /// Returns `true` when at least one Tier-3 `.glb` override is loaded.
    #[inline]
    pub fn has_overrides(&self) -> bool {
        !self.templates.is_empty()
    }

    /// Returns the matching resref key if `scene.instances[instance_idx]` is overridden by a loaded `.glb`.
    /// Checks `placed.template` **FIRST** (e.g. `pr_106_boss`, `pr_ufc_sera` template-isolated override)
    /// for root instances before falling back to `model.name` and `placed.model`, leaving vanilla
    /// instances sharing the same carrier model untouched.
    ///
    /// Attached child instances (`inst.attach.is_some()`, such as `headhook` heads or `rhand` weapons)
    /// inherit their parent's `placed.template` in `Scene::add_object`, so they NEVER match by
    /// `placed.template` (preventing a full-body template override from cloning itself onto `headhook`!)
    /// and never mount a head override when their parent body GLB declares `extras.includes_head == true`.
    fn matched_resref(&self, scene: &Scene, instance_idx: usize) -> Option<String> {
        if self.templates.is_empty() {
            return None;
        }
        let inst = scene.instances.get(instance_idx)?;
        if let Some((parent_idx, _)) = inst.attach {
            if inst.placed.kind == crate::area::ObjectKind::Creature
                && !scene.gob_flags.hologram(parent_idx)
                && let Some(parent_key) = self.matched_resref(scene, parent_idx)
                && self.templates.get(&parent_key).is_some_and(|t| t.asset.includes_head)
            {
                return None;
            }
            return match_override_resref(
                "",
                &inst.model.name,
                &inst.placed.model,
                |k| self.templates.contains_key(k),
            );
        }
        match_override_resref(
            &inst.placed.template,
            &inst.model.name,
            &inst.placed.model,
            |k| self.templates.contains_key(k),
        )
    }

    /// Fast check used by `Gpu::render` to hide vanilla 2004 `.mdl` draw items for overridden instances
    /// while preserving `inst.world`, `rhand`, `lhand`, `headhook`, shadow volumes, and VFX.
    /// Also hides attached vanilla `headhook` child instances (`ObjectKind::Creature`) whenever the
    /// parent body GLB declares `extras.includes_head == true` (zero-seam unified full-body+head GLB!).
    #[inline]
    pub fn handles_instance(&self, scene: &Scene, instance_idx: usize) -> bool {
        if scene.gob_flags.hologram(instance_idx) {
            return false;
        }
        if self.matched_resref(scene, instance_idx).is_some() {
            return true;
        }
        if let Some(inst) = scene.instances.get(instance_idx)
            && inst.placed.kind == crate::area::ObjectKind::Creature
            && let Some((parent_idx, _)) = inst.attach
            && !scene.gob_flags.hologram(parent_idx)
            && let Some(parent_key) = self.matched_resref(scene, parent_idx)
            && self.templates.get(&parent_key).is_some_and(|t| t.asset.includes_head)
        {
            return true;
        }
        false
    }

    /// Resets per-instance cached states (e.g. after `Gpu::load_scene` on module transition).
    pub fn clear_instances(&mut self) {
        self.instances.clear();
        self.draw_list.clear();
        self.last_scene_time = None;
    }

    /// Skins all visible overridden instances and stages GPU draw uniforms (zero heap allocations in steady state!).
    pub fn prepare_frame(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        scene: &Scene,
        options: &Options,
    ) {
        self.draw_list.clear();
        if self.templates.is_empty() {
            return;
        }

        let dt = match self.last_scene_time {
            Some(prev) if scene.time >= prev => (scene.time - prev).clamp(0.0, 0.05),
            _ => 0.0,
        };
        self.last_scene_time = Some(scene.time);

        // Prune instances that no longer exist (e.g. scene reset).
        let inst_count = scene.instances.len();
        self.instances.retain(|&idx, _| idx < inst_count);

        // First pass: ensure live runtime states exist & skin only VISIBLE overridden instances!
        let mut active_draws: usize = 0;
        for (inst_idx, inst) in scene.instances.iter().enumerate() {
            if scene.gob_flags.hologram(inst_idx) {
                continue;
            }
            let Some(resref) = self.matched_resref(scene, inst_idx) else {
                continue;
            };
            let top_idx = scene.top_instance(inst_idx);
            let top_inst = scene.instances.get(top_idx);
            let force_vis = inst.force_visible || top_inst.is_some_and(|t| t.force_visible);
            let top_visible = force_vis || top_inst.is_some_and(|t| t.sight.visible);
            if scene.instance_effectively_hidden(inst_idx) || !top_visible {
                continue;
            }
            let model_ptr = Rc::as_ptr(&inst.model) as usize;
            let needs_init = self
                .instances
                .get(&inst_idx)
                .is_none_or(|g| g.resref != resref || g.model_ptr != model_ptr);
            if needs_init {
                let template = Arc::clone(&self.templates[&resref]);
                let state = GlbInstanceState::new(&template.asset, &inst.model, &inst.rest_model);
                let vertex_buffers = template
                    .primitives
                    .iter()
                    .enumerate()
                    .map(|(p_idx, prim)| {
                        if prim.skinned {
                            Some(device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                                label: Some("redeemed_pbr_skinned_vb"),
                                contents: bytemuck::cast_slice(&state.skinned_verts[p_idx]),
                                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                            }))
                        } else {
                            None
                        }
                    })
                    .collect();
                self.instances.insert(
                    inst_idx,
                    GlbInstanceGpu { resref, model_ptr, template, state, vertex_buffers },
                );
            }

            let root_world = resolve_instance_root_world(scene, inst_idx);
            let gpu_inst = self.instances.get_mut(&inst_idx).expect("just inserted");
            gpu_inst.state.skin_from_instance(&gpu_inst.template.asset, inst, root_world, dt);

            for (p_idx, prim) in gpu_inst.template.primitives.iter().enumerate() {
                if prim.skinned
                    && let Some(vb) = &gpu_inst.vertex_buffers[p_idx]
                {
                    queue.write_buffer(vb, 0, bytemuck::cast_slice(&gpu_inst.state.skinned_verts[p_idx]));
                }
                active_draws += 1;
            }
        }

        if active_draws == 0 {
            return;
        }

        // Grow dynamic draw uniform buffer only if needed.
        let needed = active_draws as u64;
        if needed > self.draw_capacity {
            self.draw_capacity = needed.next_power_of_two();
            let (buf, grp) = create_pbr_draw_buffer(device, &self.draw_layout, self.draw_capacity);
            self.draw_buffer = buf;
            self.draw_group = grp;
        }
        let byte_len = (active_draws as u64 * PBR_DRAW_STRIDE) as usize;
        self.uniform_bytes.resize(byte_len, 0);

        let fog_bit = if scene.lighting.fog_on && options.fog != FogMode::Off { 1u32 } else { 0u32 };
        let base_amb = Vec3::from(scene.lighting.dyn_ambient).max(Vec3::splat(0.14));
        let amb_lin = kotor_colour_to_linear(base_amb);
        // Stronger sky-to-ground hemisphere separation grounds custom `.glb` props & bosses in
        // KOTOR II rooms instead of washing them out with flat uniform fill.
        let hemi_sky = amb_lin * Vec3::new(1.10, 1.12, 1.15);
        let hemi_ground = amb_lin * Vec3::new(0.58, 0.55, 0.52);

        let mut slot = 0u32;
        for (inst_idx, inst) in scene.instances.iter().enumerate() {
            let top_idx = scene.top_instance(inst_idx);
            let top_inst = scene.instances.get(top_idx);
            let force_vis = inst.force_visible || top_inst.is_some_and(|t| t.force_visible);
            let top_visible = force_vis || top_inst.is_some_and(|t| t.sight.visible);
            if scene.instance_effectively_hidden(inst_idx) || !top_visible || scene.gob_flags.hologram(inst_idx) {
                continue;
            }
            let Some(gpu_inst) = self.instances.get(&inst_idx) else {
                continue;
            };
            let root_world = resolve_instance_root_world(scene, inst_idx);
            let torso_center = root_world.w_axis.truncate() + Vec3::Z * 1.0;
            let (gpu_lights, light_count) = collect_pbr_lights(scene, torso_center);

            for (p_idx, prim) in gpu_inst.template.primitives.iter().enumerate() {
                let mat = gpu_inst
                    .template
                    .asset
                    .materials
                    .get(prim.material_idx)
                    .cloned()
                    .unwrap_or_default();
                let model_mat = if prim.skinned {
                    root_world
                } else {
                    root_world * gpu_inst.state.node_world(prim.node_idx)
                };
                let alpha_cutoff = match mat.alpha_mode {
                    GlbAlphaMode::Mask => mat.alpha_cutoff,
                    _ => -1.0,
                };
                let skin_sss = material_skin_sss_weight(&mat.name);
                // Gate the 2.8 Hz furnace-heart HDR emissive pulse strictly to Furnace Boss
                // materials (`furnace` / `magma` / `lava`) so HoloNet kiosks, bazaar stalls,
                // swoop terminals, and stages emit steady, grounded hardware light.
                let mat_lower = mat.name.to_ascii_lowercase();
                let pulse_bit = if mat_lower.contains("furnace") || mat_lower.contains("magma") || mat_lower.contains("lava") {
                    2u32
                } else {
                    0u32
                };
                let hemi_flags = (fog_bit | pulse_bit) as f32;
                let uniform = PbrDrawUniform {
                    model: model_mat.to_cols_array_2d(),
                    base_color: mat.base_color_factor,
                    emissive_alpha: [
                        mat.emissive_factor[0],
                        mat.emissive_factor[1],
                        mat.emissive_factor[2],
                        alpha_cutoff,
                    ],
                    pbr_params: [
                        mat.metallic_factor,
                        mat.roughness_factor,
                        mat.normal_scale,
                        mat.occlusion_strength,
                    ],
                    ambient_info: [amb_lin.x, amb_lin.y, amb_lin.z, light_count as f32],
                    hemi_sky: [hemi_sky.x, hemi_sky.y, hemi_sky.z, hemi_flags],
                    hemi_ground: [hemi_ground.x, hemi_ground.y, hemi_ground.z, skin_sss],
                    lights: gpu_lights,
                    trauma: [
                        inst.trauma.blood,
                        inst.trauma.bruise,
                        inst.trauma.burn,
                        inst.trauma.is_head,
                    ],
                    wounds: {
                        let mut w = inst.trauma.wounds;
                        if inst.trauma.is_head < 0.5
                            && let Some(sev) = inst.severed_limb.as_ref()
                            && let Some(ms) = inst.model_space.get(sev.stump_bone)
                        {
                            let p = ms.w_axis.truncate();
                            w[0] = [p.x, p.y, p.z, -0.18];
                        }
                        w
                    },
                };
                let dst_off = slot as usize * PBR_DRAW_STRIDE as usize;
                self.uniform_bytes[dst_off..dst_off + size_of::<PbrDrawUniform>()]
                    .copy_from_slice(bytemuck::bytes_of(&uniform));
                self.draw_list.push(PendingPbrDraw {
                    instance_idx: inst_idx,
                    prim_idx: p_idx,
                    uniform_slot: slot,
                    blend: mat.alpha_mode == GlbAlphaMode::Blend,
                    double_sided: mat.double_sided,
                });
                slot += 1;
            }
        }

        // Draw opaque/masked primitives before alpha-blended primitives for clean depth occlusion.
        self.draw_list.sort_by_key(|d| d.blend);
        queue.write_buffer(&self.draw_buffer, 0, &self.uniform_bytes[..byte_len]);
    }

    /// Draws all staged Tier-3 PBR character primitives inside `Gpu::render`'s main scene render pass.
    pub fn draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, globals_group: &'a wgpu::BindGroup) {
        if self.draw_list.is_empty() {
            return;
        }
        pass.set_bind_group(0, globals_group, &[]);
        for d in &self.draw_list {
            let Some(gpu_inst) = self.instances.get(&d.instance_idx) else {
                continue;
            };
            let prim = &gpu_inst.template.primitives[d.prim_idx];
            let pipeline = match (d.blend, d.double_sided) {
                (false, false) => &self.opaque_culled,
                (false, true) => &self.opaque_twosided,
                (true, false) => &self.blend_culled,
                (true, true) => &self.blend_twosided,
            };
            let vb = if prim.skinned {
                match &gpu_inst.vertex_buffers[d.prim_idx] {
                    Some(b) => b,
                    None => continue,
                }
            } else {
                match &prim.static_vertex_buffer {
                    Some(b) => b,
                    None => continue,
                }
            };
            let mat_group = &gpu_inst.template.material_groups
                [prim.material_idx.min(gpu_inst.template.material_groups.len() - 1)];

            pass.set_pipeline(pipeline);
            pass.set_bind_group(1, &self.draw_group, &[(d.uniform_slot as u64 * PBR_DRAW_STRIDE) as u32]);
            pass.set_bind_group(2, mat_group, &[]);
            pass.set_vertex_buffer(0, vb.slice(..));
            pass.set_index_buffer(prim.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..prim.index_count, 0, 0..1);
        }
    }

    fn upload_template(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        asset: GlbAsset,
    ) -> GlbGpuTemplate {
        // Classify each embedded image so mipmaps downsample in the physically correct space
        // (linear-light sRGB for color, unit-renormalized tangent vectors for normals, linear for ORM).
        let mut image_kinds = vec![TextureMipKind::SrgbColor; asset.images.len()];
        for mat in &asset.materials {
            if let Some(i) = mat.normal_image
                && let Some(k) = image_kinds.get_mut(i)
            {
                *k = TextureMipKind::TangentNormal;
            }
            if let Some(i) = mat.metallic_roughness_image
                && let Some(k) = image_kinds.get_mut(i)
            {
                *k = TextureMipKind::LinearData;
            }
            if let Some(i) = mat.occlusion_image
                && let Some(k) = image_kinds.get_mut(i)
            {
                *k = TextureMipKind::LinearData;
            }
        }

        // Upload each embedded PNG ONCE with a full mipmap chain (eliminates gameplay shimmer/aliasing!).
        let image_views: Vec<wgpu::TextureView> = asset
            .images
            .iter()
            .enumerate()
            .map(|(idx, img)| {
                upload_rgba_texture_mipmapped(
                    device,
                    queue,
                    &format!("pbr_{}_img{idx}", asset.name),
                    img.width.max(1),
                    img.height.max(1),
                    &img.rgba,
                    image_kinds[idx],
                )
            })
            .collect();

        let make_mat_group = |mat: &GlbMaterial| -> wgpu::BindGroup {
            let pick = |img_idx: Option<usize>, fallback: &'static str| -> &wgpu::TextureView {
                img_idx
                    .and_then(|i| image_views.get(i))
                    .unwrap_or(if fallback == "normal" { &self.flat_normal_tex } else { &self.white_tex })
            };
            // Follow glTF 2.0 spec strictly: when `occlusionTexture` is omitted, AO = 1.0 (white_tex).
            // Never fall back to `metallicRoughnessTexture` (whose unused R channel is often 0.0!).
            let occ_idx = mat.occlusion_image;
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(&mat.name),
                layout: &self.material_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(pick(mat.base_color_image, "white")),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(pick(mat.normal_image, "normal")),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(pick(mat.metallic_roughness_image, "white")),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(pick(occ_idx, "white")),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::TextureView(pick(mat.emissive_image, "white")),
                    },
                ],
            })
        };

        let mut material_groups: Vec<wgpu::BindGroup> =
            asset.materials.iter().map(make_mat_group).collect();
        if material_groups.is_empty() {
            material_groups.push(make_mat_group(&GlbMaterial::default()));
        }

        let primitives = asset
            .primitives
            .iter()
            .map(|p| {
                let skinned = p.skin_idx.is_some()
                    && p.joints.len() == p.positions.len()
                    && p.weights.len() == p.positions.len();
                let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("redeemed_pbr_ib"),
                    contents: bytemuck::cast_slice(&p.indices),
                    usage: wgpu::BufferUsages::INDEX,
                });
                let static_vertex_buffer = if !skinned {
                    let verts: Vec<PbrVertex> = (0..p.positions.len())
                        .map(|v| PbrVertex {
                            position: p.positions[v].to_array(),
                            normal: p.normals[v].to_array(),
                            tangent: p.tangents[v].to_array(),
                            uv0: p.uvs[v],
                        })
                        .collect();
                    Some(device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("redeemed_pbr_static_vb"),
                        contents: bytemuck::cast_slice(&verts),
                        usage: wgpu::BufferUsages::VERTEX,
                    }))
                } else {
                    None
                };
                GlbPrimitiveGpu {
                    index_buffer,
                    index_count: p.indices.len() as u32,
                    static_vertex_buffer,
                    material_idx: p.material_idx.unwrap_or(0),
                    skinned,
                    node_idx: p.node_idx,
                }
            })
            .collect();

        GlbGpuTemplate { asset, material_groups, primitives }
    }
}

/// Pure template-first `.glb` override resolver: checks `placed_template` BEFORE `model_name`
/// and `placed_model`, enabling single-NPC custom boss models (`pr_106_boss`) without affecting
/// vanilla instances sharing the same carrier model (`c_condrdm`).
fn match_override_resref<F: Fn(&str) -> bool>(
    placed_template: &str,
    model_name: &str,
    placed_model: &str,
    has_key: F,
) -> Option<String> {
    let t_name = placed_template.trim().to_ascii_lowercase();
    if !t_name.is_empty() && has_key(&t_name) {
        return Some(t_name);
    }
    let m_name = model_name.trim().to_ascii_lowercase();
    if !m_name.is_empty() && has_key(&m_name) {
        return Some(m_name);
    }
    let p_name = placed_model.trim().to_ascii_lowercase();
    if !p_name.is_empty() && has_key(&p_name) {
        return Some(p_name);
    }
    None
}

/// Resolves an instance's world transform, cleanly supporting body instances, out-of-place cutscenes,
/// AND attached head overrides (e.g. `pmha01_tier3.glb` mounted onto `body.world[headhook]`)!
fn resolve_instance_root_world(scene: &Scene, instance_idx: usize) -> Mat4 {
    let inst = &scene.instances[instance_idx];
    match inst.attach {
        Some((parent, node)) => {
            let parent_m = scene
                .instances
                .get(parent)
                .and_then(|p| p.world.get(node).copied())
                .unwrap_or(inst.base);
            let m = if inst.attach_mode == 3 {
                Mat4::from_translation(parent_m.w_axis.truncate())
            } else {
                parent_m
            };
            if (inst.scale - 1.0).abs() > 1e-4 {
                m * Mat4::from_scale(Vec3::splat(inst.scale))
            } else {
                m
            }
        }
        None if inst.out_of_place => Mat4::IDENTITY,
        None => inst.base,
    }
}

/// Converts KOTOR II non-linear lighting colour values into balanced linear radiance matching room exposure.
#[inline]
fn kotor_colour_to_linear(c: Vec3) -> Vec3 {
    Vec3::new(c.x.max(0.0).powf(1.8), c.y.max(0.0).powf(1.8), c.z.max(0.0).powf(1.8))
}

/// Selects the top 6 live lights from `scene.lights` (area sun, room lights, AND dynamic lightsaber lights!).
fn collect_pbr_lights(scene: &Scene, center: Vec3) -> ([PbrLightGpu; MAX_PBR_LIGHTS], usize) {
    let mut best: [(f32, PbrLightGpu); MAX_PBR_LIGHTS] = [(0.0, PbrLightGpu::zeroed()); MAX_PBR_LIGHTS];
    let mut count = 0usize;

    for light in &scene.lights {
        if !light.lights_objects || light.radius <= 1e-3 {
            continue;
        }
        if scene.instances.get(light.owner).is_some_and(|o| o.hidden) {
            continue;
        }
        let col_lin = kotor_colour_to_linear(light.plain);
        let lum = col_lin.x * 0.2126 + col_lin.y * 0.7152 + col_lin.z * 0.0722;
        if lum < 1e-4 {
            continue;
        }
        let d2 = (light.position - center).length_squared();
        let is_sun = light.radius > 500.0 || d2 > 1_000_000.0;
        let k = 9.0 / (2.0 * light.radius * light.radius);
        let atten = if is_sun { 1.0 } else { 1.0 / (1.0 + k * d2) };
        if atten < 0.015 {
            continue;
        }
        let priority_boost = if light.dynamic_type { 1.40 } else if is_sun { 1.20 } else { 1.0 };
        let score = lum * atten * priority_boost;
        let gpu_l = PbrLightGpu {
            position: [light.position.x, light.position.y, light.position.z, k],
            diffuse: if light.ambient_only {
                [0.0, 0.0, 0.0, 0.0]
            } else {
                [col_lin.x, col_lin.y, col_lin.z, if is_sun { 1.0 } else { 0.0 }]
            },
            ambient: if light.ambient_only {
                [col_lin.x, col_lin.y, col_lin.z, 0.0]
            } else {
                [0.0; 4]
            },
        };

        if count < MAX_PBR_LIGHTS {
            best[count] = (score, gpu_l);
            count += 1;
        } else {
            let mut min_i = 0;
            for j in 1..MAX_PBR_LIGHTS {
                if best[j].0 < best[min_i].0 {
                    min_i = j;
                }
            }
            if score > best[min_i].0 {
                best[min_i] = (score, gpu_l);
            }
        }
    }

    let mut out = [PbrLightGpu::zeroed(); MAX_PBR_LIGHTS];
    for i in 0..count {
        out[i] = best[i].1;
    }
    (out, count)
}

fn create_pbr_draw_buffer(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    capacity: u64,
) -> (wgpu::Buffer, wgpu::BindGroup) {
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("redeemed_pbr_draws"),
        size: capacity.max(1) * PBR_DRAW_STRIDE,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("redeemed_pbr_draws"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                buffer: &buffer,
                offset: 0,
                size: NonZeroU64::new(size_of::<PbrDrawUniform>() as u64),
            }),
        }],
    });
    (buffer, group)
}

/// Returns per-material dermal subsurface scattering weight (`1.0` strictly on living skin
/// materials; `0.0` on leather, wool robes, hair, eyes, and metal so boots/belts never glow orange!).
pub(crate) fn material_skin_sss_weight(mat_name: &str) -> f32 {
    let lower = mat_name.to_ascii_lowercase();
    let is_excluded = lower.contains("hair")
        || lower.contains("lash")
        || lower.contains("brow")
        || lower.contains("eye")
        || lower.contains("cloth")
        || lower.contains("robe")
        || lower.contains("tunic")
        || lower.contains("veil")
        || lower.contains("leather")
        || lower.contains("boot")
        || lower.contains("belt")
        || lower.contains("metal")
        || lower.contains("buckle")
        || lower.contains("glove");
    if is_excluded {
        return 0.0;
    }
    if lower.contains("skin")
        || lower.contains("head")
        || lower.contains("face")
        || lower.contains("hand")
        || lower.contains("neck")
        || lower.contains("lip")
    {
        1.0
    } else {
        0.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TextureMipKind {
    SrgbColor,
    LinearData,
    TangentNormal,
}

/// Generates a full mipmap chain (`mip 0 ..= floor(log2(max(w, h)))`) in the physically correct
/// signal space (linearized sRGB box filter for color, renormalized unit vectors for normal maps,
/// linear box filter for ORM).
pub(crate) fn generate_mip_chain(
    width: u32,
    height: u32,
    rgba: &[u8],
    kind: TextureMipKind,
) -> Vec<(u32, u32, Vec<u8>)> {
    let mut levels = Vec::new();
    let mut w = width.max(1);
    let mut h = height.max(1);
    let expected = (w as usize) * (h as usize) * 4;
    let mut cur = if rgba.len() >= expected {
        rgba[..expected].to_vec()
    } else {
        let mut padded = vec![255u8; expected];
        padded[..rgba.len()].copy_from_slice(rgba);
        padded
    };
    levels.push((w, h, cur.clone()));

    while w > 1 || h > 1 {
        let nw = (w / 2).max(1);
        let nh = (h / 2).max(1);
        let mut next = vec![0u8; (nw as usize) * (nh as usize) * 4];

        for ny in 0..nh {
            let sy0 = (ny * 2).min(h - 1);
            let sy1 = (sy0 + 1).min(h - 1);
            for nx in 0..nw {
                let sx0 = (nx * 2).min(w - 1);
                let sx1 = (sx0 + 1).min(w - 1);
                let coords = [(sx0, sy0), (sx1, sy0), (sx0, sy1), (sx1, sy1)];
                let dst = ((ny * nw + nx) * 4) as usize;

                match kind {
                    TextureMipKind::SrgbColor => {
                        let (mut lr, mut lg, mut lb, mut a) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
                        for (sx, sy) in coords {
                            let i = ((sy * w + sx) * 4) as usize;
                            lr += (cur[i] as f32 / 255.0).powf(2.2);
                            lg += (cur[i + 1] as f32 / 255.0).powf(2.2);
                            lb += (cur[i + 2] as f32 / 255.0).powf(2.2);
                            a += cur[i + 3] as f32 / 255.0;
                        }
                        next[dst] = ((lr * 0.25).powf(1.0 / 2.2).clamp(0.0, 1.0) * 255.0).round() as u8;
                        next[dst + 1] = ((lg * 0.25).powf(1.0 / 2.2).clamp(0.0, 1.0) * 255.0).round() as u8;
                        next[dst + 2] = ((lb * 0.25).powf(1.0 / 2.2).clamp(0.0, 1.0) * 255.0).round() as u8;
                        next[dst + 3] = ((a * 0.25).clamp(0.0, 1.0) * 255.0).round() as u8;
                    }
                    TextureMipKind::LinearData => {
                        let (mut r, mut g, mut b, mut a) = (0u32, 0u32, 0u32, 0u32);
                        for (sx, sy) in coords {
                            let i = ((sy * w + sx) * 4) as usize;
                            r += cur[i] as u32;
                            g += cur[i + 1] as u32;
                            b += cur[i + 2] as u32;
                            a += cur[i + 3] as u32;
                        }
                        next[dst] = ((r + 2) / 4) as u8;
                        next[dst + 1] = ((g + 2) / 4) as u8;
                        next[dst + 2] = ((b + 2) / 4) as u8;
                        next[dst + 3] = ((a + 2) / 4) as u8;
                    }
                    TextureMipKind::TangentNormal => {
                        let mut sum = Vec3::ZERO;
                        for (sx, sy) in coords {
                            let i = ((sy * w + sx) * 4) as usize;
                            let v = Vec3::new(
                                cur[i] as f32 / 127.5 - 1.0,
                                cur[i + 1] as f32 / 127.5 - 1.0,
                                (cur[i + 2] as f32 / 127.5 - 1.0).max(0.05),
                            );
                            sum += v.normalize_or_zero();
                        }
                        let n = if sum.length_squared() > 1e-6 {
                            sum.normalize()
                        } else {
                            Vec3::Z
                        };
                        next[dst] = ((n.x * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
                        next[dst + 1] = ((n.y * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
                        next[dst + 2] = ((n.z * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
                        next[dst + 3] = 255;
                    }
                }
            }
        }
        w = nw;
        h = nh;
        cur = next;
        levels.push((w, h, cur.clone()));
    }
    levels
}

fn upload_rgba_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> wgpu::TextureView {
    upload_rgba_texture_mipmapped(device, queue, label, width, height, rgba, TextureMipKind::LinearData)
}

fn upload_rgba_texture_mipmapped(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    width: u32,
    height: u32,
    rgba: &[u8],
    kind: TextureMipKind,
) -> wgpu::TextureView {
    let mips = generate_mip_chain(width, height, rgba, kind);
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width: width.max(1), height: height.max(1), depth_or_array_layers: 1 },
        mip_level_count: mips.len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: COLOUR_FORMAT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (level, (mw, mh, data)) in mips.iter().enumerate() {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: level as u32,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(mw * 4),
                rows_per_image: Some(*mh),
            },
            wgpu::Extent3d { width: *mw, height: *mh, depth_or_array_layers: 1 },
        );
    }
    tex.create_view(&Default::default())
}

// ============================================================================
// 5. Thorough Unit Tests (In-Memory GLB Builder, Embedded PNGs, Skinning, Tier-3)
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_anim::ClothChainKind;

    fn encode_png_2x2(rgba: &[u8; 16]) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, 2, 2);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut writer = enc.write_header().expect("png header");
            writer.write_image_data(rgba).expect("png pixels");
        }
        out
    }

    fn pad4(v: &mut Vec<u8>, fill: u8) {
        while v.len() % 4 != 0 {
            v.push(fill);
        }
    }

    /// Builds a complete valid binary `.glb` in memory containing:
    /// - Tier-3 extended skeleton (`rootdummy -> torso_g -> torsoMid_g -> torsoUpr_g`,
    ///   `Rforearm_g -> RforearmL_g -> Rhand_g`, plus 4-link `mRobe1..4_g`!)
    /// - Skinned triangle mesh (with `POSITION`, `NORMAL`, `TEXCOORD_0`, `JOINTS_0` u8, `WEIGHTS_0` f32,
    ///   NO `TANGENT` so auto-tangent generation is verified too!)
    /// - 2 embedded 2x2 PNG textures (`baseColorTexture` + `normalTexture`) + PBR material!
    fn build_synthetic_tier3_glb(odyssey_z_up: bool) -> Vec<u8> {
        let mut bin: Vec<u8> = Vec::new();

        // Helper appending aligned bytes and returning (offset, len).
        let mut push_bin = |data: &[u8]| -> (usize, usize) {
            pad4(&mut bin, 0);
            let off = bin.len();
            bin.extend_from_slice(data);
            (off, data.len())
        };

        // 3 vertices forming one triangle bound to RforearmL_g (joint 5) and mRobe4_g (joint 10).
        let positions: [[f32; 3]; 3] = if odyssey_z_up {
            [[0.0, 0.0, 1.0], [0.2, 0.0, 1.0], [0.0, 0.2, 1.2]]
        } else {
            // Same vertices rotated by Rx(-90 deg): (x, y, z) -> (x, z, -y).
            [[0.0, 1.0, 0.0], [0.2, 1.0, 0.0], [0.0, 1.2, -0.2]]
        };
        let normals: [[f32; 3]; 3] = if odyssey_z_up {
            [[0.0, -1.0, 0.0]; 3]
        } else {
            [[0.0, 0.0, 1.0]; 3]
        };
        let uvs: [[f32; 2]; 3] = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]];
        let joints: [[u8; 4]; 3] = [[5, 0, 0, 0], [5, 0, 0, 0], [10, 0, 0, 0]];
        let weights: [[f32; 4]; 3] = [
            [1.0, 0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0, 0.0],
        ];
        let indices: [u16; 3] = [0, 1, 2];

        // 11 identity inverseBindMatrices (simplified bind at rest).
        let ibms: Vec<f32> = (0..11).flat_map(|_| Mat4::IDENTITY.to_cols_array()).collect();

        let albedo_png = encode_png_2x2(&[
            200, 120, 60, 255, 200, 120, 60, 255, 180, 100, 50, 255, 180, 100, 50, 255,
        ]);
        let normal_png = encode_png_2x2(&[
            128, 128, 255, 255, 128, 128, 255, 255, 128, 128, 255, 255, 128, 128, 255, 255,
        ]);

        let (bv_pos_off, bv_pos_len) = push_bin(bytemuck::cast_slice(&positions));
        let (bv_nrm_off, bv_nrm_len) = push_bin(bytemuck::cast_slice(&normals));
        let (bv_uv_off, bv_uv_len) = push_bin(bytemuck::cast_slice(&uvs));
        let (bv_jnt_off, bv_jnt_len) = push_bin(bytemuck::cast_slice(&joints));
        let (bv_wgt_off, bv_wgt_len) = push_bin(bytemuck::cast_slice(&weights));
        let (bv_idx_off, bv_idx_len) = push_bin(bytemuck::cast_slice(&indices));
        let (bv_ibm_off, bv_ibm_len) = push_bin(bytemuck::cast_slice(&ibms));
        let (bv_img0_off, bv_img0_len) = push_bin(&albedo_png);
        let (bv_img1_off, bv_img1_len) = push_bin(&normal_png);
        pad4(&mut bin, 0);

        let z_up_extra = if odyssey_z_up {
            r#", "extras": {"odyssey_z_up": true}"#
        } else {
            ""
        };
        // Node indices:
        // 0: rootdummy, 1: torso_g, 2: torsoMid_g, 3: torsoUpr_g,
        // 4: Rforearm_g, 5: RforearmL_g, 6: Rhand_g,
        // 7: mRobe1_g, 8: mRobe2_g, 9: mRobe3_g, 10: mRobe4_g,
        // 11: mesh_body (mesh=0, skin=0)
        let q_down = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        let json = format!(
            r#"{{
              "asset": {{"version": "2.0"{z_up_extra}}},
              "scene": 0,
              "scenes": [{{"nodes": [0, 11]}}],
              "nodes": [
                {{"name": "rootdummy", "translation": [0.0, 0.0, 1.12], "children": [1]}},
                {{"name": "torso_g", "translation": [0.0, 0.0, 0.02], "children": [2, 7]}},
                {{"name": "torsoMid_g", "translation": [0.0, 0.0, 0.05], "children": [3]}},
                {{"name": "torsoUpr_g", "translation": [0.0, 0.0, 0.06], "children": [4]}},
                {{"name": "Rforearm_g", "translation": [0.25, 0.0, 0.0], "children": [5]}},
                {{"name": "RforearmL_g", "translation": [0.0, 0.0, -0.13], "children": [6]}},
                {{"name": "Rhand_g", "translation": [0.0, 0.0, -0.13]}},
                {{"name": "mRobe1_g", "translation": [0.0, -0.10, 0.0], "rotation": [{qx}, {qy}, {qz}, {qw}], "children": [8]}},
                {{"name": "mRobe2_g", "translation": [0.0, -0.22, 0.0], "children": [9]}},
                {{"name": "mRobe3_g", "translation": [0.0, -0.22, 0.0], "children": [10]}},
                {{"name": "mRobe4_g", "translation": [0.0, -0.22, 0.0]}},
                {{"name": "mesh_body", "mesh": 0, "skin": 0}}
              ],
              "skins": [{{
                "joints": [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10],
                "inverseBindMatrices": 6
              }}],
              "meshes": [{{
                "name": "jedi_robe_mesh",
                "primitives": [{{
                  "attributes": {{
                    "POSITION": 0,
                    "NORMAL": 1,
                    "TEXCOORD_0": 2,
                    "JOINTS_0": 3,
                    "WEIGHTS_0": 4
                  }},
                  "indices": 5,
                  "material": 0
                }}]
              }}],
              "materials": [{{
                "name": "jedi_wool",
                "pbrMetallicRoughness": {{
                  "baseColorFactor": [0.9, 0.85, 0.8, 1.0],
                  "metallicFactor": 0.05,
                  "roughnessFactor": 0.82,
                  "baseColorTexture": {{"index": 0}}
                }},
                "normalTexture": {{"index": 1, "scale": 1.0}},
                "alphaMode": "OPAQUE",
                "doubleSided": true
              }}],
              "textures": [
                {{"source": 0}},
                {{"source": 1}}
              ],
              "images": [
                {{"bufferView": 7, "mimeType": "image/png"}},
                {{"bufferView": 8, "mimeType": "image/png"}}
              ],
              "accessors": [
                {{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"}},
                {{"bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC3"}},
                {{"bufferView": 2, "componentType": 5126, "count": 3, "type": "VEC2"}},
                {{"bufferView": 3, "componentType": 5121, "count": 3, "type": "VEC4"}},
                {{"bufferView": 4, "componentType": 5126, "count": 3, "type": "VEC4"}},
                {{"bufferView": 5, "componentType": 5123, "count": 3, "type": "SCALAR"}},
                {{"bufferView": 6, "componentType": 5126, "count": 11, "type": "MAT4"}}
              ],
              "bufferViews": [
                {{"buffer": 0, "byteOffset": {bv_pos_off}, "byteLength": {bv_pos_len}}},
                {{"buffer": 0, "byteOffset": {bv_nrm_off}, "byteLength": {bv_nrm_len}}},
                {{"buffer": 0, "byteOffset": {bv_uv_off}, "byteLength": {bv_uv_len}}},
                {{"buffer": 0, "byteOffset": {bv_jnt_off}, "byteLength": {bv_jnt_len}}},
                {{"buffer": 0, "byteOffset": {bv_wgt_off}, "byteLength": {bv_wgt_len}}},
                {{"buffer": 0, "byteOffset": {bv_idx_off}, "byteLength": {bv_idx_len}}},
                {{"buffer": 0, "byteOffset": {bv_ibm_off}, "byteLength": {bv_ibm_len}}},
                {{"buffer": 0, "byteOffset": {bv_img0_off}, "byteLength": {bv_img0_len}}},
                {{"buffer": 0, "byteOffset": {bv_img1_off}, "byteLength": {bv_img1_len}}}
              ],
              "buffers": [{{"byteLength": {bin_len}}}]
            }}"#,
            qx = q_down.x,
            qy = q_down.y,
            qz = q_down.z,
            qw = q_down.w,
            bin_len = bin.len(),
        );

        let mut json_bytes = json.into_bytes();
        pad4(&mut json_bytes, b' ');

        let total_len = 12 + 8 + json_bytes.len() + 8 + bin.len();
        let mut glb = Vec::with_capacity(total_len);
        glb.extend_from_slice(&GLB_MAGIC.to_le_bytes());
        glb.extend_from_slice(&GLB_VERSION_2.to_le_bytes());
        glb.extend_from_slice(&(total_len as u32).to_le_bytes());
        glb.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
        glb.extend_from_slice(&CHUNK_JSON.to_le_bytes());
        glb.extend_from_slice(&json_bytes);
        glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
        glb.extend_from_slice(&CHUNK_BIN.to_le_bytes());
        glb.extend_from_slice(&bin);
        glb
    }

    fn build_k2_stock_model() -> Model {
        let mut nodes: Vec<Node> = Vec::new();
        let mut add = |name: &str, parent: Option<usize>, pos: [f32; 3]| -> usize {
            let idx = nodes.len();
            nodes.push(Node {
                flags: NODE_HEADER,
                supernode: idx as u16,
                name_index: idx as u16,
                name: name.into(),
                parent,
                children: Vec::new(),
                position: pos,
                orientation: [1.0, 0.0, 0.0, 0.0],
                controllers: Vec::new(),
                part: Part::None,
            });
            if let Some(p) = parent {
                nodes[p].children.push(idx);
            }
            idx
        };
        let r = add("rootdummy", None, [0.0, 0.0, 1.12]);
        let t = add("torso_g", Some(r), [0.0, 0.0, 0.02]);
        let tu = add("torsoUpr_g", Some(t), [0.0, 0.0, 0.11]);
        let rf = add("Rforearm_g", Some(tu), [0.25, 0.0, 0.0]);
        let _rh = add("Rhand_g", Some(rf), [0.0, 0.0, -0.26]);
        let names = nodes.iter().map(|n| n.name.clone()).collect();
        Model {
            game: Game::Kotor2,
            function_pointers: Game::KOTOR2_MODEL,
            name: "pmbim".into(),
            classification: 4,
            subclassification: 0,
            unknown: 0,
            affected_by_fog: true,
            node_count: nodes.len() as u32,
            child_model_count: 0,
            bounding_box: [[-0.5, -0.5, 0.0], [0.5, 0.5, 1.8]],
            radius: 1.0,
            animation_scale: 1.06,
            supermodel: None,
            head_root: Some(0),
            mdx_offset: 0,
            mdx_size: 0,
            names,
            nodes,
            animations: Vec::new(),
        }
    }

    #[test]
    fn json_parser_handles_nested_objects_escapes_and_scientific_numbers() {
        let s = r#"{"a": [1, -2.5e-2, true, false, null], "s": "hi\n\"\\\/ \u0041"}"#;
        let v = JsonParser::parse(s).expect("parse json");
        let arr = v.get("a").unwrap().as_arr().unwrap();
        assert_eq!(arr[0].as_usize(), Some(1));
        assert!((arr[1].as_f64().unwrap() + 0.025).abs() < 1e-9);
        assert_eq!(arr[2].as_bool(), Some(true));
        assert_eq!(arr[3].as_bool(), Some(false));
        assert_eq!(arr[4], JsonValue::Null);
        assert_eq!(v.get("s").unwrap().as_str(), Some("hi\n\"\\/ A"));
    }

    #[test]
    fn glb_parse_embedded_png_tangents_coord_alignment_and_tier3_retarget_skinning() {
        // 1. Parse native odyssey_z_up=true GLB AND standard Y-up GLB -> verify identical K2 geometry!
        let glb_z = build_synthetic_tier3_glb(true);
        let glb_y = build_synthetic_tier3_glb(false);
        let asset_z = GlbAsset::from_bytes("pmbim_tier3", &glb_z).expect("parse Z-up GLB");
        let asset_y = GlbAsset::from_bytes("pmbim_tier3_yup", &glb_y).expect("parse Y-up GLB");

        assert!(asset_z.odyssey_z_up);
        assert!(!asset_y.odyssey_z_up);
        assert_eq!(asset_z.nodes.len(), 12);
        assert_eq!(asset_z.skins.len(), 1);
        assert_eq!(asset_z.skins[0].joints.len(), 11);
        assert_eq!(asset_z.images.len(), 2);
        assert_eq!(asset_z.images[0].width, 2);
        assert_eq!(asset_z.images[0].height, 2);
        assert_eq!(asset_z.images[0].rgba[0..4], [200, 120, 60, 255]);
        assert_eq!(asset_z.images[1].rgba[0..4], [128, 128, 255, 255]);
        assert_eq!(asset_z.materials.len(), 1);
        assert!(asset_z.materials[0].double_sided);
        assert_eq!(asset_z.materials[0].base_color_image, Some(0));
        assert_eq!(asset_z.materials[0].normal_image, Some(1));

        // Verify Y-up -> Z-up conversion matched Z-up geometry identically!
        for i in 0..3 {
            assert!(
                asset_z.primitives[0].positions[i].distance(asset_y.primitives[0].positions[i]) < 1e-5,
                "vertex {i} coord conversion mismatch"
            );
            assert!(
                asset_z.primitives[0].normals[i].distance(asset_y.primitives[0].normals[i]) < 1e-5,
                "normal {i} coord conversion mismatch"
            );
            // Auto-computed tangents must be unit length and orthogonal to normals!
            let t = asset_z.primitives[0].tangents[i];
            let n = asset_z.primitives[0].normals[i];
            assert!((t.truncate().length() - 1.0).abs() < 1e-4, "tangent must be unit length");
            assert!(t.truncate().dot(n).abs() < 1e-4, "tangent must be orthogonal to normal");
            assert!(t.w.abs() == 1.0);
        }

        // 2. Retarget from a stock 2004 KOTOR II model (no torsoMid_g, no RforearmL_g, no 4-link mRobe)
        //    onto the Tier-3 GLB skeleton and verify ExtendedRigSolver + 4-link RobeClothSim + skinning!
        let k2 = build_k2_stock_model();
        let k2_rest_pose = tsl_anim::AnimPose::rest(&k2);
        let k2_rest_world = k2_rest_pose.world(&k2);

        let mut state = GlbInstanceState::new(&asset_z, &k2, &k2_rest_world);
        assert!(state.ext_rig.has_right_forearm_twist());
        assert!(state.ext_rig.has_mid_spine());
        assert_eq!(state.cloth_sim.chain_link_count(ClothChainKind::BackCenter), 4);

        // Animate stock K2 torsoUpr_g (+40 deg yaw) and Rforearm_g (+80 deg pronation around Z)!
        let mut anim_pose = k2_rest_pose.clone();
        anim_pose.local[k2.find("torsoUpr_g").unwrap()].1 = Quat::from_rotation_z(40.0_f32.to_radians());
        anim_pose.local[k2.find("Rforearm_g").unwrap()].1 = Quat::from_rotation_z(80.0_f32.to_radians());
        let k2_anim_world = anim_pose.world(&k2);

        let v0_before = Vec3::from(state.skinned_verts[0][0].position);
        state.skin_from_model_space(&asset_z, &k2_anim_world, Mat4::IDENTITY, 1.0 / 60.0);
        let v0_after = Vec3::from(state.skinned_verts[0][0].position);

        // Verify torsoMid_g received 45% (18 deg) and torsoUpr_g received 55% (22 deg) automatically!
        let mid_ang = state.pose_local[2].1.angle_between(Quat::IDENTITY).to_degrees();
        let upr_ang = state.pose_local[3].1.angle_between(Quat::IDENTITY).to_degrees();
        assert!((mid_ang - 18.0).abs() < 0.2, "GLB torsoMid_g should get 18 deg, got {mid_ang:.2}");
        assert!((upr_ang - 22.0).abs() < 0.2, "GLB torsoUpr_g should get 22 deg, got {upr_ang:.2}");

        // Verify Rforearm_g & RforearmL_g split 80 deg pronation 50/50 (40 deg each)!
        let fore_u = state.pose_local[4].1.angle_between(Quat::IDENTITY).to_degrees();
        let fore_l = state.pose_local[5].1.angle_between(Quat::IDENTITY).to_degrees();
        assert!((fore_u - 40.0).abs() < 0.2, "GLB Rforearm_g should get 40 deg, got {fore_u:.2}");
        assert!((fore_l - 40.0).abs() < 0.2, "GLB RforearmL_g should get 40 deg, got {fore_l:.2}");

        // Verify vertex actually moved under skinning and kept finite unit normal & tangent!
        assert!(v0_after.distance(v0_before) > 0.05, "skinned vertex must deform with animated skeleton");
        let sk_v = state.skinned_verts[0][0];
        assert!((Vec3::from(sk_v.normal).length() - 1.0).abs() < 1e-3);
        assert!((Vec3::from_slice(&sk_v.tangent[..3]).length() - 1.0).abs() < 1e-3);
    }

    #[test]
    fn redeemed_pbr_wgsl_and_gpu_pipeline_compile_and_upload_cleanly() {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let Ok(mut gpu) = pollster::block_on(crate::gpu::Gpu::new(&instance, None, 1)) else {
            return;
        };
        let glb_bytes = build_synthetic_tier3_glb(true);
        let tmp_path = std::env::temp_dir().join("tsl_render_test_pmbim_tier3.glb");
        fs::write(&tmp_path, &glb_bytes).expect("write temp glb");

        let mut overrides = HashMap::new();
        overrides.insert("pmbim".to_string(), tmp_path.clone());
        gpu.set_redeemed_models(&overrides);
        let _ = fs::remove_file(&tmp_path);

        // Clearing with empty map restores 100% vanilla no-op state.
        gpu.set_redeemed_models(&HashMap::new());
    }

    #[test]
    fn mipmap_generation_and_skin_only_sss_gating_work_cleanly() {
        // 1. Skin-only SSS gating: skin/face/hand = 1.0; leather/robe/hair/eye/metal = 0.0!
        assert_eq!(material_skin_sss_weight("exile_head_skin"), 1.0);
        assert_eq!(material_skin_sss_weight("visas_face"), 1.0);
        assert_eq!(material_skin_sss_weight("exile_hands_skin"), 1.0);
        assert_eq!(material_skin_sss_weight("exile_leather_boots"), 0.0);
        assert_eq!(material_skin_sss_weight("exile_outer_robe"), 0.0);
        assert_eq!(material_skin_sss_weight("exile_hair_cards"), 0.0);
        assert_eq!(material_skin_sss_weight("exile_eyes"), 0.0);
        assert_eq!(material_skin_sss_weight("belt_metal_buckle"), 0.0);

        // 2. Full 4x4 -> 2x2 -> 1x1 mipmap chain in linear sRGB and renormalized tangent normal space!
        let mut srgb_4x4 = vec![0u8; 4 * 4 * 4];
        for px in srgb_4x4.chunks_exact_mut(4) {
            px.copy_from_slice(&[200, 100, 50, 255]);
        }
        let srgb_mips = generate_mip_chain(4, 4, &srgb_4x4, TextureMipKind::SrgbColor);
        assert_eq!(srgb_mips.len(), 3);
        assert_eq!((srgb_mips[0].0, srgb_mips[0].1), (4, 4));
        assert_eq!((srgb_mips[1].0, srgb_mips[1].1), (2, 2));
        assert_eq!((srgb_mips[2].0, srgb_mips[2].1), (1, 1));
        assert!((srgb_mips[2].2[0] as i32 - 200).abs() <= 1);

        let mut nm_4x4 = vec![0u8; 4 * 4 * 4];
        for (idx, px) in nm_4x4.chunks_exact_mut(4).enumerate() {
            // Alternating +X and -X tilted normals average straight back to unit +Z (128, 128, 255)!
            if idx % 2 == 0 {
                px.copy_from_slice(&[218, 128, 218, 255]);
            } else {
                px.copy_from_slice(&[38, 128, 218, 255]);
            }
        }
        let nm_mips = generate_mip_chain(4, 4, &nm_4x4, TextureMipKind::TangentNormal);
        assert_eq!(nm_mips.len(), 3);
        assert!((nm_mips[2].2[0] as i32 - 128).abs() <= 2);
        assert!((nm_mips[2].2[2] as i32 - 255).abs() <= 2, "renormalized normal mip must stay unit length");
    }

    #[test]
    fn matched_resref_isolates_template_before_model_name() {
        // 1. Pure template-first isolation: `[models] pr_106_boss` matches ONLY template `pr_106_boss`,
        //    never a vanilla `c_condrdm` warehouse worker with template `droid_maint`!
        let mut keys = HashSet::new();
        keys.insert("pr_106_boss".to_string());

        assert_eq!(
            match_override_resref("pr_106_boss", "c_condrdm", "C_CondrdM", |k| keys.contains(k)),
            Some("pr_106_boss".to_string()),
            "Superboss #1 template `pr_106_boss` must match its dedicated GLB override"
        );
        assert_eq!(
            match_override_resref("PR_106_BOSS", "c_condrdm", "c_condrdm", |k| keys.contains(k)),
            Some("pr_106_boss".to_string()),
            "Template matching must be ASCII case-insensitive"
        );
        assert_eq!(
            match_override_resref("droid_maint", "c_condrdm", "c_condrdm", |k| keys.contains(k)),
            None,
            "Vanilla C_CondrdM (`droid_maint`) must NEVER receive the pr_106_boss override!"
        );

        // Even when a carrier model override also exists, template override wins FIRST!
        keys.insert("c_condrdm".to_string());
        assert_eq!(
            match_override_resref("pr_106_boss", "c_condrdm", "c_condrdm", |k| keys.contains(k)),
            Some("pr_106_boss".to_string()),
            "Template override must take priority over carrier model name"
        );
        assert_eq!(
            match_override_resref("droid_maint", "c_condrdm", "c_condrdm", |k| keys.contains(k)),
            Some("c_condrdm".to_string())
        );

        // 2. End-to-end RedeemedPbrGpu::matched_resref check on real C_CondrdM scene instances when game dir & GPU exist!
        let Some(game) = std::env::var_os("TSL_GAME_DIR")
            .map(std::path::PathBuf::from)
            .or_else(crate::steam_install)
        else {
            return;
        };
        let Ok(mut res) = crate::resources::Resources::new(&game, None, crate::resources::DEFAULT_TEXTURE_PACK) else {
            return;
        };
        if res.model("c_condrdm").is_none() {
            return;
        }
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let Ok(adapter) = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())) else {
            return;
        };
        let Ok((device, queue)) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())) else {
            return;
        };
        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("test_globals"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let mut pbr = RedeemedPbrGpu::new(&device, &queue, &globals_layout, 1);
        let glb_bytes = build_synthetic_tier3_glb(true);
        let tmp_path = std::env::temp_dir().join("tsl_render_test_pr_106_boss_iso.glb");
        fs::write(&tmp_path, &glb_bytes).expect("write temp glb");
        let mut overrides = HashMap::new();
        overrides.insert("pr_106_boss".to_string(), tmp_path.clone());
        pbr.load_overrides(&device, &queue, &overrides);
        let _ = fs::remove_file(&tmp_path);

        let mut scene = crate::scene::Scene::blank();
        let make_placed = |template: &str| crate::area::Placed {
            object: None,
            kind: crate::area::ObjectKind::Creature,
            model: "c_condrdm".to_string(),
            position: [0.0; 3],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: template.to_string(),
            weapons: Vec::new(),
            client: None,
        };
        let boss_i = scene.add(&mut res, make_placed("pr_106_boss"), None).expect("add boss c_condrdm");
        let vanilla_i = scene.add(&mut res, make_placed("droid_maint"), None).expect("add vanilla c_condrdm");

        assert_eq!(pbr.matched_resref(&scene, boss_i), Some("pr_106_boss".to_string()));
        assert_eq!(pbr.matched_resref(&scene, vanilla_i), None);
        assert!(pbr.handles_instance(&scene, boss_i));
        assert!(!pbr.handles_instance(&scene, vanilla_i));

        // 3. Attached headhook child inherits parent's `placed.template` in `Scene::add_object`:
        //    it must NEVER clone a full-body template override onto `headhook` (zero +1.44m totem-pole!),
        //    AND must stay hidden by `handles_instance` whenever the parent GLB sets `includes_head: true`!
        if let Some(pack_dir) = discover_test_pack_dir()
            && pack_dir.join("models").join("pr_sera_vane.glb").is_file()
            && res.model("pfbam").is_some()
            && res.model("pfhb01").is_some()
        {
            let mut sera_ov = HashMap::new();
            sera_ov.insert("pr_ufc_sera".to_string(), pack_dir.join("models").join("pr_sera_vane.glb"));
            pbr.load_overrides(&device, &queue, &sera_ov);

            let sera_placed = crate::area::Placed {
                object: None,
                kind: crate::area::ObjectKind::Creature,
                model: "pfbam".to_string(),
                position: [316.0, 96.0, 6.783],
                facing: 0.45,
                head: Some("pfhb01".to_string()),
                head_texture: None,
                texture: None,
                tweak_colour: None,
                animation: None,
                template: "pr_ufc_sera".to_string(),
                weapons: Vec::new(),
                client: None,
            };
            let sera_body = scene.add_object(&mut res, &sera_placed).expect("add Sera body+head");
            let sera_head = scene
                .instances
                .iter()
                .position(|i| i.attach.is_some_and(|(p, _)| p == sera_body))
                .expect("attached pfhb01 head instance");

            assert_eq!(
                pbr.matched_resref(&scene, sera_body),
                Some("pr_ufc_sera".to_string()),
                "body instance must mount pr_sera_vane.glb"
            );
            assert_eq!(
                pbr.matched_resref(&scene, sera_head),
                None,
                "attached headhook child must NEVER clone parent template override onto headhook"
            );
            assert!(
                pbr.handles_instance(&scene, sera_body),
                "body vanilla MDL must be hidden by GLB override"
            );
            assert!(
                pbr.handles_instance(&scene, sera_head),
                "attached vanilla headhook MDL must be hidden when parent GLB has includes_head=true"
            );
        }
    }

    #[test]
    fn rotary_drills_counter_rotate_around_local_y_and_surge_with_motion() {
        // Build a synthetic Furnace Boss GLB hierarchy:
        // 0: rootdummy -> 1: rforearm_g -> 2: r_drill_spin (local +Y aligned along +X via Rz(-90 deg))
        //              -> 3: lforearm_g -> 4: l_drill_spin (local +Y aligned along -X via Rz(+90 deg))
        let r_rest_rot = Quat::from_rotation_z(-std::f32::consts::FRAC_PI_2);
        let l_rest_rot = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let nodes = vec![
            GlbNode {
                name: "rootdummy".into(),
                parent: None,
                children: vec![1, 3],
                rest_pos: Vec3::ZERO,
                rest_rot: Quat::IDENTITY,
                rest_scale: Vec3::ONE,
                mesh: None,
                skin: None,
            },
            GlbNode {
                name: "rforearm_g".into(),
                parent: Some(0),
                children: vec![2],
                rest_pos: Vec3::new(0.5, 0.0, 1.3),
                rest_rot: Quat::IDENTITY,
                rest_scale: Vec3::ONE,
                mesh: None,
                skin: None,
            },
            GlbNode {
                name: "r_drill_spin".into(),
                parent: Some(1),
                children: vec![],
                rest_pos: Vec3::new(0.35, 0.0, 0.0),
                rest_rot: r_rest_rot,
                rest_scale: Vec3::ONE,
                mesh: None,
                skin: None,
            },
            GlbNode {
                name: "lforearm_g".into(),
                parent: Some(0),
                children: vec![4],
                rest_pos: Vec3::new(-0.5, 0.0, 1.3),
                rest_rot: Quat::IDENTITY,
                rest_scale: Vec3::ONE,
                mesh: None,
                skin: None,
            },
            GlbNode {
                name: "l_drill_spin".into(),
                parent: Some(3),
                children: vec![],
                rest_pos: Vec3::new(-0.35, 0.0, 0.0),
                rest_rot: l_rest_rot,
                rest_scale: Vec3::ONE,
                mesh: None,
                skin: None,
            },
        ];
        let walk_order = vec![0, 1, 2, 3, 4];
        let mut rest_world = vec![Mat4::IDENTITY; 5];
        let mut rest_world_rot = vec![Quat::IDENTITY; 5];
        for &i in &walk_order {
            let m = Mat4::from_scale_rotation_translation(
                nodes[i].rest_scale,
                nodes[i].rest_rot,
                nodes[i].rest_pos,
            );
            rest_world[i] = match nodes[i].parent {
                Some(p) => rest_world[p] * m,
                None => m,
            };
            rest_world_rot[i] = match nodes[i].parent {
                Some(p) => (rest_world_rot[p] * nodes[i].rest_rot).normalize(),
                None => nodes[i].rest_rot,
            };
        }
        let skel_model = build_k2_stock_model();
        let asset = GlbAsset {
            name: "pr_furnace_boss".into(),
            odyssey_z_up: true,
            includes_head: false,
            nodes,
            walk_order,
            rest_world,
            rest_world_rot,
            skel_model,
            skins: Vec::new(),
            images: Vec::new(),
            materials: Vec::new(),
            primitives: Vec::new(),
            max_skin_joints: 0,
        };
        let k2 = build_k2_stock_model();
        let k2_rest_pose = tsl_anim::AnimPose::rest(&k2);
        let k2_rest_world = k2_rest_pose.world(&k2);

        let mut state = GlbInstanceState::new(&asset, &k2, &k2_rest_world);
        assert_eq!(state.r_drill_spin_idx, Some(2));
        assert_eq!(state.l_drill_spin_idx, Some(4));

        // 1. dt == 0.0 keeps drills completely static at rest!
        state.skin_from_model_space(&asset, &k2_rest_world, Mat4::IDENTITY, 0.0);
        assert_eq!(state.drill_spin_angle, 0.0);
        assert!(state.pose_local[2].1.angle_between(r_rest_rot) < 1e-5);
        assert!(state.pose_local[4].1.angle_between(l_rest_rot) < 1e-5);

        // 2. Step live frames -> right drill spins +angle, left drill counter-rotates -angle strictly
        //    around local +Y (so the shaft axis in parent space stays dead-true with ZERO wobble!).
        let dt = 1.0 / 60.0;
        for _ in 0..10 {
            state.skin_from_model_space(&asset, &k2_rest_world, Mat4::IDENTITY, dt);
        }
        let angle = state.drill_spin_angle;
        assert!(angle > 1.0, "drill_spin_angle must advance live, got {angle}");

        // Verify local +Y axis of r_drill_spin stays mapped identically to parent +X (zero wobble!)
        let r_shaft = state.pose_local[2].1 * Vec3::Y;
        let l_shaft = state.pose_local[4].1 * Vec3::Y;
        assert!(r_shaft.distance(Vec3::X) < 1e-4, "right drill axis must stay dead-true +X, got {r_shaft:?}");
        assert!(l_shaft.distance(Vec3::NEG_X) < 1e-4, "left drill axis must stay dead-true -X, got {l_shaft:?}");

        // Verify counter-rotation: right local delta = +angle around +Y, left local delta = -angle around +Y!
        let r_delta = (r_rest_rot.conjugate() * state.pose_local[2].1).normalize();
        let l_delta = (l_rest_rot.conjugate() * state.pose_local[4].1).normalize();
        let expected_r = Quat::from_rotation_y(angle);
        let expected_l = Quat::from_rotation_y(-angle);
        assert!(r_delta.angle_between(expected_r) < 1e-4, "right drill must rotate +angle around local +Y");
        assert!(l_delta.angle_between(expected_l) < 1e-4, "left drill must counter-rotate -angle around local +Y");

        // 3. Fast root movement (11.8 m/s Lightning Ram!) surges drill RPM sharply toward 36 rad/s!
        let base_speed = state.drill_spin_speed;
        for step in 1..=25 {
            let root_w = Mat4::from_translation(Vec3::new(0.0, step as f32 * 11.8 * dt, 0.0));
            state.skin_from_model_space(&asset, &k2_rest_world, root_w, dt);
        }
        assert!(
            state.drill_spin_speed > base_speed + 12.0 && state.drill_spin_speed <= 36.1,
            "fast ram motion must surge drill_spin_speed (base={base_speed:.1} -> surged={:.1})",
            state.drill_spin_speed
        );

        // 4. Extended stillness (dormant/dead) slows drill RPM down toward ~2.5 rad/s!
        let final_root = Mat4::from_translation(Vec3::new(0.0, 25.0 * 11.8 * dt, 0.0));
        for _ in 0..150 {
            state.skin_from_model_space(&asset, &k2_rest_world, final_root, dt);
        }
        assert!(
            state.drill_spin_speed < 4.0,
            "stationary/dormant boss must slow drill spin toward ~2.5 rad/s, got {:.2}",
            state.drill_spin_speed
        );
    }

    fn discover_test_pack_dir() -> Option<PathBuf> {
        if let Some(env_path) = std::env::var_os("REDEMPTION_REDEEMED_PACK") {
            let p = PathBuf::from(env_path);
            if p.is_file() {
                if let Some(parent) = p.parent() {
                    return Some(parent.to_path_buf());
                }
            } else if p.is_dir() {
                return Some(p);
            }
        }
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        for base in [
            std::env::current_dir().ok(),
            Some(manifest_dir.clone()),
            manifest_dir.parent().map(Path::to_path_buf),
            manifest_dir.parent().and_then(Path::parent).map(Path::to_path_buf),
        ]
        .into_iter()
        .flatten()
        {
            for rel in ["pack", "redeemed_pack", "assets/redeemed_pack"] {
                let candidate = base.join(rel);
                if candidate.join("redeemed_anim.toml").is_file() || candidate.join("models").is_dir() {
                    return Some(candidate);
                }
            }
        }
        None
    }

    #[test]
    fn real_pmbim_hand_grip_wraps_fingers_onto_hilt_in_glb() {
        let Some(pack_dir) = discover_test_pack_dir() else {
            return;
        };
        let glb_p = pack_dir.join("models").join("pmbim_tier3.glb");
        if !glb_p.is_file() {
            return;
        }
        let ref_dir = std::env::var_os("REDEMPTION_REF_MODELS_DIR")
            .map(PathBuf::from)
            .or_else(|| pack_dir.parent().map(|p| p.join("work").join("anim-v2").join("ref_models")));
        let Some(ref_dir) = ref_dir else {
            return;
        };
        let mdl_p = ref_dir.join("pmbim.mdl");
        let mdx_p = ref_dir.join("pmbim.mdx");
        if !mdl_p.is_file() || !mdx_p.is_file() {
            return;
        }
        let k2 = Model::parse(&fs::read(&mdl_p).unwrap(), &fs::read(&mdx_p).unwrap()).unwrap();
        let asset = GlbAsset::load(&glb_p).unwrap();
        let mut pose = crate::anim::Pose::rest(&k2);
        let k2_rest_world = pose.world(&k2);
        let solver = tsl_anim::HandGripPoseSolver::from_model(&k2);
        println!("solver.is_empty = {}", solver.is_empty());
        solver.apply_hand_local(tsl_anim::HandSide::Right, tsl_anim::HandGripMode::SaberGrip, 1.0, &mut pose.local);
        solver.apply_hand_local(tsl_anim::HandSide::Left, tsl_anim::HandGripMode::SaberGrip, 1.0, &mut pose.local);
        let k2_cur_world = pose.world(&k2);

        let mut state = GlbInstanceState::new(&asset, &k2, &k2_rest_world);
        let rbf_g = asset.nodes.iter().position(|n| n.name.eq_ignore_ascii_case("RbFngrB_g")).unwrap();
        let rbt_g = asset.nodes.iter().position(|n| n.name.eq_ignore_ascii_case("RbFngrT_g")).unwrap();
        let rh_g = asset.nodes.iter().position(|n| n.name.eq_ignore_ascii_case("rhand")).unwrap();
        println!("bone_map[RbFngrB_g]={:?}, bone_map[RbFngrT_g]={:?}", state.bone_map[rbf_g], state.bone_map[rbt_g]);

        // Rest skinning
        state.skin_from_model_space(&asset, &k2_rest_world, Mat4::IDENTITY, 0.0);
        let rest_rbt = state.glb_world[rbt_g].w_axis.truncate();
        let rest_rh = state.glb_world[rh_g].w_axis.truncate();
        let rest_v: Vec<Vec3> = state.skinned_verts[1].iter().map(|v| Vec3::from(v.position)).collect();

        // Curled skinning
        state.skin_from_model_space(&asset, &k2_cur_world, Mat4::IDENTITY, 0.0);
        let cur_rbt = state.glb_world[rbt_g].w_axis.truncate();
        let cur_v: Vec<Vec3> = state.skinned_verts[1].iter().map(|v| Vec3::from(v.position)).collect();
        let max_move = rest_v.iter().zip(cur_v.iter()).map(|(a, b)| a.distance(*b)).fold(0.0f32, f32::max);
        println!("rhand={rest_rh:?} | RbFngrT_g rest={rest_rbt:?} -> cur={cur_rbt:?} | max_hand_vert_move={max_move:.4}m");
        println!("k2 RbFngrB_g delta_deg={:.2}", (mat4_rotation(&k2_cur_world[k2.find("RbFngrB_g").unwrap()]) * mat4_rotation(&k2_rest_world[k2.find("RbFngrB_g").unwrap()]).conjugate()).angle_between(Quat::IDENTITY).to_degrees());
        println!("glb RbFngrB_g local_delta_deg={:.2}", (state.pose_local[rbf_g].1 * asset.nodes[rbf_g].rest_rot.conjugate()).angle_between(Quat::IDENTITY).to_degrees());
        assert!(max_move > 0.03, "fingers must move under SaberGrip, got {max_move:.4}m");
    }

    #[test]
    fn real_sera_vane_glb_grounded_on_pfbam_rest_and_idle() {
        let Some(pack_dir) = discover_test_pack_dir() else {
            return;
        };
        let glb_p = pack_dir.join("models").join("pr_sera_vane.glb");
        if !glb_p.is_file() {
            return;
        }
        let game = std::env::var_os("TSL_GAME_DIR")
            .map(PathBuf::from)
            .or_else(crate::steam_install)
            .filter(|p| p.join("chitin.key").is_file());
        let Some(game) = game else {
            return;
        };
        let mut res = crate::resources::Resources::new(&game, None, crate::resources::DEFAULT_TEXTURE_PACK)
            .expect("open game resources");
        let pfbam = res.model("pfbam").expect("load pfbam");
        let s_fem = res.model("s_female03").expect("load s_female03");
        let asset = GlbAsset::load(&glb_p).expect("load pr_sera_vane.glb");
        let rest_pose = crate::anim::Pose::rest(&pfbam);
        let k2_rest_world = rest_pose.world(&pfbam);

        let mut state = GlbInstanceState::new(&asset, &pfbam, &k2_rest_world);
        println!(
            "asset.odyssey_z_up={} includes_head={} root_trans_pair={:?}",
            asset.odyssey_z_up, asset.includes_head, state.root_trans_pair
        );
        if let Some((g_r, k_r)) = state.root_trans_pair {
            println!(
                "GLB root '{}' rest_pos={:?} | K2 root '{}' rest_pos={:?}",
                asset.nodes[g_r].name, asset.nodes[g_r].rest_pos, pfbam.nodes[k_r].name, state.k2_rest_pos[k_r]
            );
        }

        // 1. Rest pose
        state.skin_from_model_space(&asset, &k2_rest_world, Mat4::IDENTITY, 0.0);
        let (min_z_rest, max_z_rest) = state.skinned_verts.iter().flatten().fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), v| {
            (lo.min(v.position[2]), hi.max(v.position[2]))
        });
        println!("REST skinned Z: min={min_z_rest:.4} max={max_z_rest:.4}");

        // 2. S_Female03 pause1 idle pose
        let pause1 = s_fem.animations.iter().find(|a| a.name.eq_ignore_ascii_case("pause1")).expect("pause1");
        let mut idle_pose = rest_pose.clone();
        idle_pose.animate(&rest_pose, &pfbam, pause1, 0.25, pfbam.animation_scale);
        let k2_idle_world = idle_pose.world(&pfbam);
        if let Some((_, k_r)) = state.root_trans_pair {
            println!(
                "PAUSE1 K2 root_world={:?} (delta={:?}) anim_scale={}",
                k2_idle_world[k_r].w_axis.truncate(),
                k2_idle_world[k_r].w_axis.truncate() - state.k2_rest_pos[k_r],
                pfbam.animation_scale
            );
        }
        state.skin_from_model_space(&asset, &k2_idle_world, Mat4::IDENTITY, 1.0 / 60.0);
        let (min_z_idle, max_z_idle) = state.skinned_verts.iter().flatten().fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), v| {
            (lo.min(v.position[2]), hi.max(v.position[2]))
        });
        println!("PAUSE1 skinned Z: min={min_z_idle:.4} max={max_z_idle:.4}");
        assert!(min_z_rest.abs() < 0.05, "Sera rest boot soles must sit at Z~0, got {min_z_rest:.4}");
        assert!(min_z_idle.abs() < 0.08, "Sera pause1 boot soles must sit at Z~0, got {min_z_idle:.4}");
    }

    #[test]
    fn real_furnace_boss_glb_has_exact_condrdm_rig_grounded_feet_and_nonzero_pbr_maps() {
        let glb_p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("pack")
            .join("models")
            .join("pr_furnace_boss.glb");
        if !glb_p.exists() {
            return;
        }
        let asset = GlbAsset::load(&glb_p).expect("load photoreal pr_furnace_boss.glb");
        assert!(asset.odyssey_z_up, "pr_furnace_boss.glb must declare extras.odyssey_z_up = true");
        assert_eq!(asset.materials.len(), 9, "pr_furnace_boss.glb must have 9 distinct PBR materials");
        assert!(
            asset.materials.iter().any(|m| m.name.eq_ignore_ascii_case("M_Furnace_Magma")),
            "Must include M_Furnace_Magma so HDR 2.8Hz furnace-heart pulse activates!"
        );
        assert!(asset.nodes.len() >= 32, "Must preserve full 32-joint C_CondrdM skeleton");
        let (min_z, max_z) = asset
            .primitives
            .iter()
            .flat_map(|p| p.positions.iter())
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), v| {
                (lo.min(v[2]), hi.max(v[2]))
            });
        assert!(min_z.abs() < 0.03, "Furnace droid feet must sit flush at Z=0, got {min_z:.4}");
        assert!(max_z > 2.45 && max_z < 2.90, "Furnace droid height must match C_CondrdM (~2.68m), got {max_z:.4}");
        assert!(
            asset.images.iter().all(|img| img.rgba.chunks_exact(4).any(|px| px[0] > 0 || px[1] > 0 || px[2] > 0)),
            "Every embedded PBR texture in pr_furnace_boss.glb must contain non-zero pixel data!"
        );
    }
}
