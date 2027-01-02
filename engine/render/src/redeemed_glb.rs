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
    /// Optional `[scroll_u_per_sec, scroll_v_per_sec, pulse_hz, emissive_boost]` from glTF material extras.
    pub uv_scroll_pulse: [f32; 4],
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
            uv_scroll_pulse: [0.0, 0.0, 0.0, 1.0],
        }
    }
}

/// Optional articulated lid/door/field transform specification for a glTF node (e.g. `pr_lid`,
/// `pr_lid_rot_z`, `pr_panel_z`, or any node with `extras.pr_lid == true`) on openable
/// `ObjectKind::Placeable` `.glb` containers and force cages.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlbLidSpec {
    /// Local rotation axis in KOTOR II `+Z`-up coordinates (unit length).
    pub hinge_axis: Vec3,
    /// Signed opening angle in degrees around `hinge_axis` at `t = 1.0` (fully open).
    pub open_deg: f32,
    /// Optional local translation offset in meters at `t = 1.0` (e.g. pop-up cylinder cap).
    pub open_offset: Vec3,
    /// Optional local non-uniform scale at `t = 1.0` (e.g. `[1.0, 1.0, 0.0]` for retracting
    /// Telos Force Cage energy fields; collapsed nodes with any axis `< 1e-4` hide cleanly).
    pub open_scale: Option<Vec3>,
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
    pub lid: Option<GlbLidSpec>,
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
        let lid = parse_node_lid_spec(&name, n.get("extras"), odyssey_z_up, basis_q);
        out.push(GlbNode { name, parent: None, children, rest_pos, rest_rot, rest_scale, mesh, skin, lid });
    }
    Ok(out)
}

fn parse_node_lid_spec(
    name: &str,
    extras: Option<&JsonValue>,
    odyssey_z_up: bool,
    basis_q: Quat,
) -> Option<GlbLidSpec> {
    let lower = name.trim().to_ascii_lowercase();
    let is_rot_z_panel = lower == "pr_lid_rot_z"
        || lower.starts_with("pr_lid_rot_z")
        || lower == "pr_panel_z"
        || lower.starts_with("pr_panel_z");
    let is_named_lid = is_rot_z_panel || lower == "pr_lid" || lower.starts_with("pr_lid");
    let extra_lid = extras
        .and_then(|e| e.get("pr_lid"))
        .and_then(JsonValue::as_bool)
        .unwrap_or(false);
    let has_hinge_rot_extra = extras.is_some_and(|e| {
        e.get("hinge_axis").is_some() || e.get("open_deg").is_some()
    });
    let has_open_scale = extras.is_some_and(|e| {
        e.get("open_scale").is_some() || e.get("pr_open_scale").is_some()
    });
    let has_hinge_extra = has_hinge_rot_extra
        || has_open_scale
        || extras.is_some_and(|e| e.get("open_offset").is_some());
    if !is_named_lid && !extra_lid && !has_hinge_extra {
        return None;
    }

    let default_axis = if is_rot_z_panel { Vec3::Z } else { Vec3::X };
    let default_open_deg = if is_rot_z_panel {
        100.0
    } else if has_open_scale && !has_hinge_rot_extra {
        0.0
    } else {
        95.0
    };

    let raw_axis = extras
        .and_then(|e| json_vec3(e.get("hinge_axis")))
        .filter(|v| v.is_finite() && v.length_squared() > 1e-8);
    let hinge_axis = match raw_axis {
        Some(ax) if odyssey_z_up => ax.normalize(),
        Some(ax) => (basis_q * ax).normalize_or_zero(),
        None => default_axis,
    };
    let hinge_axis = if hinge_axis.length_squared() > 1e-8 { hinge_axis } else { default_axis };

    let open_deg = extras
        .and_then(|e| e.get("open_deg"))
        .and_then(JsonValue::as_f32)
        .filter(|v| v.is_finite())
        .unwrap_or(default_open_deg);

    let raw_offset = extras
        .and_then(|e| json_vec3(e.get("open_offset")))
        .filter(|v| v.is_finite())
        .unwrap_or(Vec3::ZERO);
    let open_offset = if odyssey_z_up { raw_offset } else { basis_q * raw_offset };

    let parse_open_scale_val = |v: &JsonValue| -> Option<Vec3> {
        if let Some(vec) = json_vec3(Some(v)).filter(|s| s.is_finite()) {
            return Some(if odyssey_z_up { vec } else { Vec3::new(vec.x, vec.z, vec.y) });
        }
        // Also support object schema `pr_open_scale = { axis: "z", closed: 1.0, open: 0.0 }`.
        let obj = v.as_obj()?;
        let axis = obj.get("axis").and_then(JsonValue::as_str).unwrap_or("z").trim();
        let open_val = obj.get("open").and_then(JsonValue::as_f32).filter(|x| x.is_finite()).unwrap_or(0.0);
        let raw = if axis.eq_ignore_ascii_case("x") {
            Vec3::new(open_val, 1.0, 1.0)
        } else if axis.eq_ignore_ascii_case("y") {
            Vec3::new(1.0, open_val, 1.0)
        } else {
            Vec3::new(1.0, 1.0, open_val)
        };
        Some(if odyssey_z_up { raw } else { Vec3::new(raw.x, raw.z, raw.y) })
    };
    let open_scale = extras.and_then(|e| {
        e.get("open_scale")
            .and_then(parse_open_scale_val)
            .or_else(|| e.get("pr_open_scale").and_then(parse_open_scale_val))
    });

    Some(GlbLidSpec { hinge_axis, open_deg, open_offset, open_scale })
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
    enum RawImage<'a> {
        Slice(&'a [u8]),
        Owned(Vec<u8>),
        Placeholder,
    }
    let mut raw_items: Vec<RawImage<'_>> = Vec::with_capacity(arr.len());
    let mut decode_indices: Vec<usize> = Vec::new();
    for (idx, img) in arr.iter().enumerate() {
        if let Some(bv_idx) = img.get("bufferView").and_then(JsonValue::as_usize) {
            let bv = *views.get(bv_idx).ok_or_else(|| format!("image {idx} bufferView {bv_idx} out of bounds"))?;
            let end = bv.byte_offset + bv.byte_length;
            if end > bin.len() {
                return Err(format!("image {idx} bufferView exceeds BIN chunk"));
            }
            raw_items.push(RawImage::Slice(&bin[bv.byte_offset..end]));
            decode_indices.push(idx);
        } else if let Some(uri) = img.get("uri").and_then(JsonValue::as_str)
            && let Some((_, b64)) = uri.split_once(";base64,")
        {
            raw_items.push(RawImage::Owned(decode_base64(b64)?));
            decode_indices.push(idx);
        } else {
            // Graceful 1x1 white placeholder if an external URI isn't embedded.
            raw_items.push(RawImage::Placeholder);
        }
    }

    if decode_indices.len() <= 1 {
        let mut out = Vec::with_capacity(raw_items.len());
        for (idx, item) in raw_items.into_iter().enumerate() {
            match item {
                RawImage::Placeholder => out.push(GlbImage { width: 1, height: 1, rgba: vec![255, 255, 255, 255] }),
                RawImage::Slice(s) => out.push(decode_png_rgba(s).map_err(|e| format!("image {idx} PNG decode failed: {e}"))?),
                RawImage::Owned(v) => out.push(decode_png_rgba(&v).map_err(|e| format!("image {idx} PNG decode failed: {e}"))?),
            }
        }
        return Ok(out);
    }

    // Parallelize PNG decompression across images within a GLB (bounded to <= 4 workers per GLB
    // so nested parallelism under `load_overrides_filtered` scales smoothly without oversubscription).
    let next = std::sync::atomic::AtomicUsize::new(0);
    let workers = decode_indices.len().min(4);
    let batches: Vec<Vec<(usize, Result<GlbImage, String>)>> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                let next = &next;
                let decode_indices = &decode_indices;
                let raw_items = &raw_items;
                s.spawn(move || {
                    let mut local = Vec::new();
                    loop {
                        let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if k >= decode_indices.len() {
                            break;
                        }
                        let idx = decode_indices[k];
                        let bytes: &[u8] = match &raw_items[idx] {
                            RawImage::Slice(s) => s,
                            RawImage::Owned(v) => v.as_slice(),
                            RawImage::Placeholder => continue,
                        };
                        let res = decode_png_rgba(bytes).map_err(|e| format!("image {idx} PNG decode failed: {e}"));
                        local.push((idx, res));
                    }
                    local
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().expect("glb png worker")).collect()
    });

    let mut out: Vec<Option<GlbImage>> = (0..raw_items.len()).map(|_| None).collect();
    for (idx, item) in raw_items.iter().enumerate() {
        if matches!(item, RawImage::Placeholder) {
            out[idx] = Some(GlbImage { width: 1, height: 1, rgba: vec![255, 255, 255, 255] });
        }
    }
    for batch in batches {
        for (idx, res) in batch {
            out[idx] = Some(res?);
        }
    }
    Ok(out.into_iter().map(|o| o.unwrap_or(GlbImage { width: 1, height: 1, rgba: vec![255, 255, 255, 255] })).collect())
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
        let mut uv_scroll_pulse = [0.0f32, 0.0, 0.0, 1.0];
        if let Some(extras) = m.get("extras") {
            if let Some(arr) = extras.get("uv_scroll").and_then(JsonValue::as_arr) {
                if let Some(u) = arr.first().and_then(JsonValue::as_f32) {
                    uv_scroll_pulse[0] = u;
                }
                if let Some(v) = arr.get(1).and_then(JsonValue::as_f32) {
                    uv_scroll_pulse[1] = v;
                }
            }
            if let Some(hz) = extras.get("pulse_hz").and_then(JsonValue::as_f32) {
                uv_scroll_pulse[2] = hz;
            }
            if let Some(boost) = extras.get("emissive_boost").and_then(JsonValue::as_f32) {
                uv_scroll_pulse[3] = boost;
            }
        }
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
            uv_scroll_pulse,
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

/// Resolved opening state of a KOTOR II `ObjectKind::Placeable` container instance,
/// driving articulated `pr_lid*` nodes cleanly across `close2open` / `open` / `open2close` / `close`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum PlaceableLidTarget {
    /// Transitioning from closed -> open with normalized progress `0.0..=1.0`.
    Opening(f32),
    /// Transitioning from open -> closed with remaining openness `1.0..=0.0`.
    Closing(f32),
    /// Steady open state (`open` / `on`).
    Open,
    /// Steady closed state (`close` / `default` / `off` / idle).
    Closed,
}

fn is_container_anim_name(name: &str) -> bool {
    name.eq_ignore_ascii_case("close2open")
        || name.eq_ignore_ascii_case("open2close")
        || name.eq_ignore_ascii_case("open")
        || name.eq_ignore_ascii_case("close")
        || name.eq_ignore_ascii_case("off2on")
        || name.eq_ignore_ascii_case("on2off")
        || name.eq_ignore_ascii_case("on")
        || name.eq_ignore_ascii_case("off")
        || name.eq_ignore_ascii_case("powerup")
        || name.eq_ignore_ascii_case("powerdown")
        || name.eq_ignore_ascii_case("powered")
}

/// Resolves the live open/close target for a placeable instance from its active KOTOR II
/// animation channel (`inst.animations` + `inst.clock`), falling back to `requested_anim`
/// for containers whose vanilla carrier `.mdl` lacks `close2open`/`open`/`close` (e.g. `plc_bag02`).
pub(crate) fn resolve_placeable_lid_target(inst: &Instance, requested_anim: Option<&str>) -> PlaceableLidTarget {
    let active = inst
        .animations
        .first()
        .map(String::as_str)
        .filter(|n| is_container_anim_name(n))
        .or_else(|| requested_anim.filter(|n| is_container_anim_name(n)));
    let Some(name) = active else {
        return PlaceableLidTarget::Closed;
    };
    if name.eq_ignore_ascii_case("close2open")
        || name.eq_ignore_ascii_case("off2on")
        || name.eq_ignore_ascii_case("powerup")
    {
        let len = inst
            .find_anim_scaled(name)
            .map(|(a, _)| a.length)
            .filter(|&l| l.is_finite() && l > 0.05)
            .unwrap_or(0.65);
        PlaceableLidTarget::Opening((inst.clock / len).clamp(0.0, 1.0))
    } else if name.eq_ignore_ascii_case("open2close")
        || name.eq_ignore_ascii_case("on2off")
        || name.eq_ignore_ascii_case("powerdown")
    {
        let len = inst
            .find_anim_scaled(name)
            .map(|(a, _)| a.length)
            .filter(|&l| l.is_finite() && l > 0.05)
            .unwrap_or(0.65);
        PlaceableLidTarget::Closing((1.0 - inst.clock / len).clamp(0.0, 1.0))
    } else if name.eq_ignore_ascii_case("open")
        || name.eq_ignore_ascii_case("on")
        || name.eq_ignore_ascii_case("powered")
    {
        PlaceableLidTarget::Open
    } else {
        PlaceableLidTarget::Closed
    }
}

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
    /// Optional articulated placeable lid/door nodes (`pr_lid*` / `extras.pr_lid`).
    lid_nodes: Vec<(usize, GlbLidSpec)>,
    /// Current linear openness `0.0` (closed) ..= `1.0` (open) for articulated container lids.
    lid_open_t: f32,
    /// Tracks whether `lid_open_t` has synced to the container's initial spawn state.
    lid_initialized: bool,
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
    pose_scale_vec: Vec<Vec3>,
    node_hidden: Vec<bool>,
    glb_world: Vec<Mat4>,
    glb_world_rot: Vec<Quat>,
    skin_mats: Vec<Mat4>,
    /// True once a pure static rigid prop has synced its rest transforms (skips per-frame FK).
    static_ready: bool,
    /// Per-primitive skinned GPU vertex scratch buffers (allocated ONLY for skinned primitives!).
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
        let mut lid_nodes = Vec::new();
        let mut root_trans_pair = None;
        let mut r_drill_spin_idx = None;
        let mut l_drill_spin_idx = None;
        let mut r_drill_arm_idx = None;
        let mut l_drill_arm_idx = None;
        for (g_idx, g_node) in asset.nodes.iter().enumerate() {
            if let Some(spec) = g_node.lid {
                lid_nodes.push((g_idx, spec));
                continue;
            }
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
        let pose_scale_vec: Vec<Vec3> = asset.nodes.iter().map(|n| n.rest_scale).collect();
        let node_hidden = vec![false; asset.nodes.len()];
        let glb_world = asset.rest_world.clone();
        let glb_world_rot = asset.rest_world_rot.clone();
        let skin_mats = vec![Mat4::IDENTITY; asset.max_skin_joints];

        let skinned_verts: Vec<Vec<PbrVertex>> = asset
            .primitives
            .iter()
            .map(|p| {
                let is_skinned = p.skin_idx.is_some()
                    && p.joints.len() == p.positions.len()
                    && p.weights.len() == p.positions.len();
                if !is_skinned {
                    return Vec::new();
                }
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
            lid_nodes,
            lid_open_t: 0.0,
            lid_initialized: false,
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
            pose_scale_vec,
            node_hidden,
            glb_world,
            glb_world_rot,
            skin_mats,
            static_ready: false,
            skinned_verts,
        }
    }

    /// Advances the articulated container lid openness `0.0..=1.0` and returns the
    /// smoothstep-eased openness factor for clean mechanical acceleration & stop.
    pub(crate) fn step_lid_openness(&mut self, target: PlaceableLidTarget, dt: f32) -> f32 {
        let dt_safe = if dt.is_finite() && dt > 0.0 { dt } else { 0.0 };
        if !self.lid_initialized {
            self.lid_initialized = true;
            self.lid_open_t = match target {
                PlaceableLidTarget::Opening(u) | PlaceableLidTarget::Closing(u) => u.clamp(0.0, 1.0),
                PlaceableLidTarget::Open => 1.0,
                PlaceableLidTarget::Closed => 0.0,
            };
        } else {
            match target {
                PlaceableLidTarget::Opening(u) | PlaceableLidTarget::Closing(u) => {
                    self.lid_open_t = u.clamp(0.0, 1.0);
                }
                PlaceableLidTarget::Open => {
                    if dt_safe > 0.0 {
                        self.lid_open_t = (self.lid_open_t + dt_safe / 0.45).min(1.0);
                    }
                }
                PlaceableLidTarget::Closed => {
                    if dt_safe > 0.0 {
                        self.lid_open_t = (self.lid_open_t - dt_safe / 0.40).max(0.0);
                    }
                }
            }
        }
        let u = self.lid_open_t.clamp(0.0, 1.0);
        u * u * (3.0 - 2.0 * u)
    }

    /// Retargets the KOTOR II instance's live evaluated pose onto `asset`'s full extended skeleton,
    /// runs Tier-3 `ForearmTwist` + `MidSpineSplit` + 4/5-link `RobeClothSim`, applies articulated
    /// placeable `pr_lid*` hinge/slide transforms, and skins all primitive vertices in-place with
    /// **zero heap allocations**.
    pub fn skin_from_instance(
        &mut self,
        asset: &GlbAsset,
        inst: &Instance,
        root_world: Mat4,
        dt: f32,
    ) {
        self.skin_from_instance_with_requested(asset, inst, None, root_world, dt);
    }

    pub fn skin_from_instance_with_requested(
        &mut self,
        asset: &GlbAsset,
        inst: &Instance,
        requested_anim: Option<&str>,
        root_world: Mat4,
        dt: f32,
    ) {
        let lid_target = (!self.lid_nodes.is_empty())
            .then(|| resolve_placeable_lid_target(inst, requested_anim));
        self.skin_from_model_space_with_lid(asset, &inst.model_space, root_world, dt, lid_target);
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
        self.skin_from_model_space_with_lid(asset, k2_model_space, root_world, dt, None);
    }

    pub(crate) fn skin_from_model_space_with_lid(
        &mut self,
        asset: &GlbAsset,
        k2_model_space: &[Mat4],
        root_world: Mat4,
        dt: f32,
        lid_target: Option<PlaceableLidTarget>,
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
            self.pose_scale_vec[i] = nd.rest_scale;
            self.node_hidden[i] = false;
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

        // 4c. Live articulated placeable container lid/door animation (`pr_lid*` / `extras.pr_lid`).
        //     Applied in each lid node's local hinge frame (zero per-frame allocations, casts live shadows!).
        if !self.lid_nodes.is_empty() {
            let target = lid_target.unwrap_or(PlaceableLidTarget::Closed);
            let eased = self.step_lid_openness(target, dt);
            if eased > 1e-5 {
                for &(idx, spec) in &self.lid_nodes {
                    let angle = spec.open_deg.to_radians() * eased;
                    if angle.abs() > 1e-6 {
                        let dq = Quat::from_axis_angle(spec.hinge_axis, angle);
                        self.pose_local[idx].1 = (self.pose_local[idx].1 * dq).normalize();
                    }
                    if spec.open_offset.length_squared() > 1e-8 {
                        self.pose_local[idx].0 += spec.open_offset * eased;
                    }
                    if let Some(open_scale) = spec.open_scale {
                        self.pose_scale_vec[idx] = asset.nodes[idx].rest_scale.lerp(open_scale, eased);
                    }
                }
            }
        }

        // 5. Evaluate final GLB model-space FK matrices (zero heap allocations).
        for &g_idx in &asset.walk_order {
            let (lp, lq) = self.pose_local[g_idx];
            let ls = self.pose_scale_vec[g_idx];
            let collapsed = ls.x.abs() < 1e-4 || ls.y.abs() < 1e-4 || ls.z.abs() < 1e-4;
            let parent_hidden = asset.nodes[g_idx]
                .parent
                .is_some_and(|p| self.node_hidden[p]);
            self.node_hidden[g_idx] = collapsed || parent_hidden;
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
            let vcount = prim.positions.len();
            if dst.len() != vcount {
                continue;
            }
            let skin_mats = &self.skin_mats[..jc];
            if vcount >= 4096 {
                let threads = std::thread::available_parallelism()
                    .map_or(4, |n| n.get())
                    .min(6)
                    .max(1);
                let chunk_len = vcount.div_ceil(threads).max(1024);
                std::thread::scope(|s| {
                    for (ci, dst_chunk) in dst.chunks_mut(chunk_len).enumerate() {
                        let start = ci * chunk_len;
                        let end = start + dst_chunk.len();
                        let positions = &prim.positions[start..end];
                        let normals = &prim.normals[start..end];
                        let tangents = &prim.tangents[start..end];
                        let joints = &prim.joints[start..end];
                        let weights = &prim.weights[start..end];
                        s.spawn(move || {
                            skin_vertex_range(dst_chunk, positions, normals, tangents, joints, weights, skin_mats);
                        });
                    }
                });
            } else {
                skin_vertex_range(
                    dst,
                    &prim.positions,
                    &prim.normals,
                    &prim.tangents,
                    &prim.joints,
                    &prim.weights,
                    skin_mats,
                );
            }
        }
    }

    /// Returns `true` if this instance has no skinned meshes, no articulated lids, no rotary
    /// drills, no cloth chains, and no matched animated K2 bones — allowing `prepare_frame` to
    /// skip per-frame FK updates completely after initial sync.
    #[inline]
    pub(crate) fn is_pure_static(&self, asset: &GlbAsset) -> bool {
        self.lid_nodes.is_empty()
            && self.r_drill_spin_idx.is_none()
            && self.l_drill_spin_idx.is_none()
            && self.cloth_sim.is_empty()
            && !asset.primitives.iter().any(|p| p.skin_idx.is_some())
            && self.bone_map.iter().all(Option::is_none)
    }

    /// Returns `true` when this instance runs continuous per-frame cloth, rotary drill, or
    /// articulated container lid dynamics (cannot skip updates purely via static pose hash).
    #[inline]
    pub(crate) fn has_dynamic_physics(&self) -> bool {
        !self.cloth_sim.is_empty()
            || self.r_drill_spin_idx.is_some()
            || self.l_drill_spin_idx.is_some()
            || !self.lid_nodes.is_empty()
    }

    /// Returns the live model-space transform of GLB node `node_idx` after [`Self::skin_from_instance`].
    #[inline]
    pub fn node_world(&self, node_idx: usize) -> Mat4 {
        self.glb_world.get(node_idx).copied().unwrap_or(Mat4::IDENTITY)
    }

    /// Returns `true` when `node_idx` (or an ancestor) has been collapsed to zero scale
    /// (e.g. an open/deactivated force cage energy cylinder with `open_scale: [1, 1, 0]`).
    #[inline]
    pub fn node_is_hidden(&self, node_idx: usize) -> bool {
        self.node_hidden.get(node_idx).copied().unwrap_or(false)
    }
}

/// Skins a contiguous slice of PBR vertices against `skin_mats` in-place (used both single-threaded
/// for small meshes and in parallel `std::thread::scope` chunks for high-poly GLB rigs).
#[inline]
fn skin_vertex_range(
    dst: &mut [PbrVertex],
    positions: &[Vec3],
    normals: &[Vec3],
    tangents: &[Vec4],
    joints: &[[u32; 4]],
    weights: &[[f32; 4]],
    skin_mats: &[Mat4],
) {
    let jc = skin_mats.len();
    for v in 0..dst.len() {
        let js = joints[v];
        let ws = weights[v];
        let p_rest = positions[v];
        let n_rest = normals[v];
        let t_rest = tangents[v];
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
                let m = &skin_mats[j];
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
    uv_scroll_pulse: [f32; 4],
    polar_snow: [f32; 4],
    /// Force Sight pulsed highlight colour `[r, g, b, pulsed_alpha]` when bit 5 (`32u`) of
    /// `hemi_sky.w` is set; ignored outside Force Sight (`globals.misc.z <= 0.5`).
    sight_highlight: [f32; 4],
}

const _: () = assert!(size_of::<PbrDrawUniform>() as u64 <= PBR_DRAW_STRIDE);

/// Content-addressed key deduplicating identical embedded PNGs across GLB templates
/// `(width, height, mip_kind_tag, fnv1a_lo, fnv1a_hi)`.
type TextureContentKey = (u32, u32, u8, u64, u64);

/// Precomputed per-material runtime parameters eliminating per-frame string lowercasing,
/// material cloning, and redundant texture fetches in `redeemed_pbr.wgsl`.
#[derive(Clone, Copy, Debug)]
struct MaterialPrecomputed {
    base_color_factor: [f32; 4],
    emissive_factor: [f32; 3],
    alpha_cutoff: f32,
    metallic_factor: f32,
    roughness_factor: f32,
    /// `0.0` when `normal_image` is absent or collapsed to flat `[128,128,255]`, allowing
    /// `redeemed_pbr.wgsl` to skip `normal_tex` fetch + TBN multiply in uniform control flow!
    effective_normal_scale: f32,
    /// `0.0` when `occlusion_image` is absent or collapsed to `R >= 254`, skipping `occlusion_tex`!
    effective_occlusion_strength: f32,
    alpha_mode: GlbAlphaMode,
    double_sided: bool,
    skin_sss: f32,
    pulse_bit: u32,
    uv_scroll_pulse: [f32; 4],
}

/// Pre-linearized active scene light computed ONCE per frame (eliminates `N_inst * N_lights` `powf`!).
#[derive(Clone, Copy, Debug)]
struct CachedPbrLight {
    position: Vec3,
    col_lin: Vec3,
    lum: f32,
    k: f32,
    is_sun: bool,
    ambient_only: bool,
    priority_boost: f32,
}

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
    /// Shared per-material GPU bind groups (textures deduplicated across ALL GLB templates!).
    material_groups: Vec<wgpu::BindGroup>,
    /// Precomputed material uniforms & shader gate parameters (zero per-frame clones/lowercase!).
    material_meta: Vec<MaterialPrecomputed>,
    primitives: Vec<GlbPrimitiveGpu>,
    /// Precomputed local AABB across all rest primitives (for frustum, shadow-box & ceiling-clip culling).
    bounds_min: Vec3,
    bounds_max: Vec3,
    has_skinned: bool,
    /// Deduplicated image content keys + VRAM byte counts referenced by this template.
    image_vram_entries: Vec<(TextureContentKey, usize)>,
}

struct GlbInstanceGpu {
    resref: String,
    model_ptr: usize,
    template: Arc<GlbGpuTemplate>,
    state: GlbInstanceState,
    /// Per-primitive dynamic vertex buffers ONLY for skinned primitives (preallocated once).
    vertex_buffers: Vec<Option<wgpu::Buffer>>,
    /// Fast FNV-1a hash of the last skinned bone pose uploaded to `vertex_buffers` (`0` = never skinned).
    last_skin_hash: u64,
}

/// `PbrDrawUniform.hemi_sky.w` bit 0: scene fog enabled.
pub(crate) const PBR_FLAG_FOG: u32 = 1 << 0;
/// `PbrDrawUniform.hemi_sky.w` bit 1: Prototype Mining Furnace Boss emissive HDR overdrive.
pub(crate) const PBR_FLAG_FURNACE: u32 = 1 << 1;
/// `PbrDrawUniform.hemi_sky.w` bit 5: Force Sight `GobSight` highlight active.
pub(crate) const PBR_FLAG_FORCE_SIGHT: u32 = 1 << 5;
/// `PbrDrawUniform.hemi_sky.w` bit 6: Native KOTOR II Cyan Scanline Fresnel Hologram mode.
pub(crate) const PBR_FLAG_HOLOGRAM: u32 = 1 << 6;
/// `PbrDrawUniform.hemi_sky.w` bit 7: Stage 0 PBR Skybox Dome (unlit, unfogged, unshadowed).
pub(crate) const PBR_FLAG_SKYBOX: u32 = 1 << 7;

/// Per-instance compact item summary bitflags populated ONCE per frame in O(scene.items.len())
/// into `RedeemedPbrGpu::frame_item_flags` (eliminating O(instances * items) inner-loop scans!).
const ITEM_FLAG_HAS_ITEM: u8 = 0x01;
const ITEM_FLAG_HAS_VISIBLE_ITEM: u8 = 0x02;
const ITEM_FLAG_IS_SKYBOX_BG: u8 = 0x04;
const ITEM_FLAG_HAS_FOG_ITEM: u8 = 0x08;

/// Packs `PbrDrawUniform.hemi_sky.w` bitflags cleanly with zero bit collisions across fog (0),
/// furnace (1), water (2..3), weapon resonance (4), Force Sight (5), hologram (6), and skybox (7).
#[inline]
pub(crate) fn pack_pbr_hemi_flags(
    fog_on: bool,
    material_pulse_bit: u32,
    sight_active: bool,
    hologram: bool,
    skybox: bool,
) -> f32 {
    let mut bits = material_pulse_bit;
    if fog_on && !skybox {
        bits |= PBR_FLAG_FOG;
    }
    if sight_active && !skybox {
        bits |= PBR_FLAG_FORCE_SIGHT;
    }
    if hologram && !skybox {
        bits |= PBR_FLAG_HOLOGRAM;
    }
    if skybox {
        bits |= PBR_FLAG_SKYBOX;
    }
    bits as f32
}

#[derive(Clone, Copy)]
struct PendingPbrDraw {
    instance_idx: usize,
    prim_idx: usize,
    uniform_slot: u32,
    template_ptr: usize,
    blend: bool,
    alpha_mask: bool,
    double_sided: bool,
}

#[derive(Clone, Copy)]
struct PendingHologramPbrDraw {
    root_dist_mm: u32,
    root_instance: usize,
    instance_idx: usize,
    prim_idx: usize,
    uniform_slot: u32,
    template_ptr: usize,
    skip_depth_prepass: bool,
    double_sided: bool,
}

/// Per-frame diagnostic counters for `RedeemedPbrGpu` (used by `PR_PROFILE_FRAME=1`).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct PbrFrameStats {
    pub active_instances: usize,
    pub skinned_instances: usize,
    pub skinned_verts: usize,
    pub draws: usize,
    pub tris: usize,
    pub shadow_draws: usize,
    pub shadow_tris: usize,
    pub unique_templates: usize,
    pub unique_images: usize,
    pub image_vram_bytes: usize,
    pub skin_ms: f64,
    pub lights_ms: f64,
}

/// Opt-in Tier-3 `.glb` Cook-Torrance GGX PBR renderer owned by `Gpu` when `--redeemed-pack`
/// declares `[models]` overrides (`None` in 100% vanilla mode!).
pub struct RedeemedPbrGpu {
    shader: wgpu::ShaderModule,
    pipeline_layout: wgpu::PipelineLayout,
    shadow_opaque_layout: wgpu::PipelineLayout,
    shadow_mask_layout: wgpu::PipelineLayout,
    samples: u32,
    /// Lazily compiled PBR pipelines keyed by `(blend, double_sided)` — only variants actually
    /// used by loaded templates are compiled, in parallel via `std::thread::scope`.
    pbr_pipelines: HashMap<(bool, bool), wgpu::RenderPipeline>,
    /// Lazily compiled Stage 0 PBR skybox pipelines (`depth_write_enabled = false`) keyed by `double_sided`.
    skybox_pipelines: HashMap<bool, wgpu::RenderPipeline>,
    /// Lazily compiled Pass 1 hologram depth pre-pass pipelines keyed by `double_sided`.
    hologram_depth_pipelines: HashMap<bool, wgpu::RenderPipeline>,
    /// Lazily compiled Pass 2 hologram color pipelines keyed by `(force_sight, double_sided)`.
    hologram_color_pipelines: HashMap<(bool, bool), wgpu::RenderPipeline>,
    shadow_opaque: Option<wgpu::RenderPipeline>,
    shadow_mask: Option<wgpu::RenderPipeline>,
    shadow_globals_layout: wgpu::BindGroupLayout,
    shadow_globals_group: Option<wgpu::BindGroup>,
    draw_layout: wgpu::BindGroupLayout,
    material_layout: wgpu::BindGroupLayout,
    draw_buffer: wgpu::Buffer,
    draw_capacity: u64,
    draw_group: wgpu::BindGroup,
    white_tex: Arc<wgpu::TextureView>,
    flat_normal_tex: Arc<wgpu::TextureView>,
    /// Cross-GLB content-addressed texture view cache (eliminates ~220 MB duplicate Telos VRAM!).
    image_view_cache: HashMap<TextureContentKey, Arc<wgpu::TextureView>>,
    templates: HashMap<String, Arc<GlbGpuTemplate>>,
    /// Reusable lowercase key atoms (`Arc<str>`) matching `templates` keys for zero-alloc per-frame match cache.
    template_key_atoms: HashMap<String, Arc<str>>,
    path_cache: HashMap<PathBuf, Arc<GlbGpuTemplate>>,
    last_overrides: HashMap<String, PathBuf>,
    instances: HashMap<usize, GlbInstanceGpu>,
    /// Per-frame cached match table populated once by `collect_handled_instances` (zero per-frame allocs).
    frame_matched: Vec<Option<Arc<str>>>,
    /// Per-frame visibility flags (`(in_camera, in_shadow)`) for active PBR instances.
    frame_vis: Vec<(bool, bool)>,
    /// Per-frame compact item summary flags (`ITEM_FLAG_*`, 1 byte per instance) populated ONCE
    /// per frame in O(scene.items.len()) so Pass 1 & Pass 2 never linearly scan `scene.items`.
    frame_item_flags: Vec<u8>,
    /// Per-frame cached root world transforms populated in Pass 1 and reused in Pass 2.
    frame_root_world: Vec<Mat4>,
    /// Pre-linearized active lights cached once per frame for `collect_pbr_lights_cached`.
    cached_lights: Vec<CachedPbrLight>,
    /// Reusable scratch string avoiding `Vec<String>` allocations during template key lookup.
    match_scratch: String,
    draw_list: Vec<PendingPbrDraw>,
    skybox_draw_list: Vec<PendingPbrDraw>,
    hologram_draw_list: Vec<PendingHologramPbrDraw>,
    shadow_draw_list: Vec<PendingPbrDraw>,
    uniform_bytes: Vec<u8>,
    last_scene_time: Option<f32>,
    last_stats: PbrFrameStats,
    /// Cached template/image/VRAM totals updated on template mount/clear for zero-alloc `fast_frame_stats`.
    cached_unique_templates: usize,
    cached_unique_images: usize,
    cached_image_vram_bytes: usize,
    /// Monotonic prepare counter for distance-tiered PBR skinning cadence.
    frame_counter: u64,
    /// Pipelines compiled during the latest `prepare_frame` call (for hitch telemetry).
    last_frame_pso_compiles: u16,
}

fn build_pbr_pipeline(
    device: &wgpu::Device,
    pipeline_layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    samples: u32,
    blend: bool,
    double_sided: bool,
) -> wgpu::RenderPipeline {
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
        layout: Some(pipeline_layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_pbr"),
            compilation_options: Default::default(),
            buffers: std::slice::from_ref(&vertex_layout),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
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
}

fn build_pbr_skybox_pipeline(
    device: &wgpu::Device,
    pipeline_layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    samples: u32,
    double_sided: bool,
) -> wgpu::RenderPipeline {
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
        label: Some("redeemed_pbr_skybox"),
        layout: Some(pipeline_layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_pbr"),
            compilation_options: Default::default(),
            buffers: std::slice::from_ref(&vertex_layout),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_pbr"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: COLOUR_FORMAT,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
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
            depth_write_enabled: false,
            depth_compare: wgpu::CompareFunction::LessEqual,
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState { count: samples, mask: !0, alpha_to_coverage_enabled: false },
        multiview: None,
        cache: None,
    })
}

fn build_pbr_hologram_depth_pipeline(
    device: &wgpu::Device,
    pipeline_layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    samples: u32,
    double_sided: bool,
) -> wgpu::RenderPipeline {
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
        label: Some("redeemed_pbr_hologram_depth"),
        layout: Some(pipeline_layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_pbr"),
            compilation_options: Default::default(),
            buffers: std::slice::from_ref(&vertex_layout),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_pbr_hologram_depth"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: COLOUR_FORMAT,
                blend: None,
                write_mask: wgpu::ColorWrites::empty(),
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
            depth_write_enabled: true,
            depth_compare: wgpu::CompareFunction::LessEqual,
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState { count: samples, mask: !0, alpha_to_coverage_enabled: false },
        multiview: None,
        cache: None,
    })
}

fn build_pbr_hologram_color_pipeline(
    device: &wgpu::Device,
    pipeline_layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    samples: u32,
    force_sight: bool,
    double_sided: bool,
) -> wgpu::RenderPipeline {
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
    let color_blend = if force_sight {
        wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::SrcAlpha,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        }
    } else {
        wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::SrcAlpha,
            operation: wgpu::BlendOperation::Add,
        }
    };
    let blend = wgpu::BlendState {
        color: color_blend,
        alpha: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Zero,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        },
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(if force_sight { "redeemed_pbr_hologram_sight" } else { "redeemed_pbr_hologram" }),
        layout: Some(pipeline_layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_pbr"),
            compilation_options: Default::default(),
            buffers: std::slice::from_ref(&vertex_layout),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_pbr"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: COLOUR_FORMAT,
                blend: Some(blend),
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
            depth_write_enabled: false,
            depth_compare: wgpu::CompareFunction::LessEqual,
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState { count: samples, mask: !0, alpha_to_coverage_enabled: false },
        multiview: None,
        cache: None,
    })
}

fn build_pbr_shadow_opaque(
    device: &wgpu::Device,
    shadow_opaque_layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
) -> wgpu::RenderPipeline {
    let shadow_vertex_layout = wgpu::VertexBufferLayout {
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
        label: Some("redeemed_pbr_shadow_opaque"),
        layout: Some(shadow_opaque_layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_pbr_shadow"),
            compilation_options: Default::default(),
            buffers: std::slice::from_ref(&shadow_vertex_layout),
        },
        fragment: None,
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: crate::sun_shadow::SHADOW_DEPTH_FORMAT,
            depth_write_enabled: true,
            depth_compare: wgpu::CompareFunction::LessEqual,
            stencil: Default::default(),
            bias: wgpu::DepthBiasState {
                constant: 2,
                slope_scale: 1.5,
                clamp: 0.0,
            },
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    })
}

fn build_pbr_shadow_mask(
    device: &wgpu::Device,
    shadow_mask_layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
) -> wgpu::RenderPipeline {
    let shadow_vertex_layout = wgpu::VertexBufferLayout {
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
        label: Some("redeemed_pbr_shadow_mask"),
        layout: Some(shadow_mask_layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_pbr_shadow_mask"),
            compilation_options: Default::default(),
            buffers: std::slice::from_ref(&shadow_vertex_layout),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_pbr_shadow_mask"),
            compilation_options: Default::default(),
            targets: &[],
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: crate::sun_shadow::SHADOW_DEPTH_FORMAT,
            depth_write_enabled: true,
            depth_compare: wgpu::CompareFunction::LessEqual,
            stencil: Default::default(),
            bias: wgpu::DepthBiasState {
                constant: 2,
                slope_scale: 1.5,
                clamp: 0.0,
            },
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    })
}

impl RedeemedPbrGpu {
    /// Creates the PBR layouts, shader module & default textures sharing `Gpu`'s exact
    /// `globals_layout` and MSAA `samples`. Individual render pipelines are compiled lazily
    /// in parallel only for variants actually used by loaded GLB templates (or via `prewarm`).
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

        let shadow_globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("redeemed_pbr_shadow_globals"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: NonZeroU64::new(crate::gpu::GLOBALS_BYTE_SIZE as u64),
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
        let shadow_opaque_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("redeemed_pbr_shadow_opaque"),
            bind_group_layouts: &[&shadow_globals_layout, &draw_layout],
            push_constant_ranges: &[],
        });
        let shadow_mask_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("redeemed_pbr_shadow_mask"),
            bind_group_layouts: &[&shadow_globals_layout, &draw_layout, &material_layout],
            push_constant_ranges: &[],
        });

        let draw_capacity = 32;
        let (draw_buffer, draw_group) = create_pbr_draw_buffer(device, &draw_layout, draw_capacity);

        let white_tex = Arc::new(upload_rgba_texture(device, queue, "pbr_white", 1, 1, &[255, 255, 255, 255]));
        let flat_normal_tex = Arc::new(upload_rgba_texture(device, queue, "pbr_flat_normal", 1, 1, &[128, 128, 255, 255]));

        Self {
            shader,
            pipeline_layout,
            shadow_opaque_layout,
            shadow_mask_layout,
            samples,
            pbr_pipelines: HashMap::with_capacity(4),
            skybox_pipelines: HashMap::with_capacity(2),
            hologram_depth_pipelines: HashMap::with_capacity(2),
            hologram_color_pipelines: HashMap::with_capacity(4),
            shadow_opaque: None,
            shadow_mask: None,
            shadow_globals_layout,
            shadow_globals_group: None,
            draw_layout,
            material_layout,
            draw_buffer,
            draw_capacity,
            draw_group,
            white_tex,
            flat_normal_tex,
            image_view_cache: HashMap::new(),
            templates: HashMap::new(),
            template_key_atoms: HashMap::new(),
            path_cache: HashMap::new(),
            last_overrides: HashMap::new(),
            instances: HashMap::new(),
            frame_matched: Vec::new(),
            frame_vis: Vec::new(),
            frame_item_flags: Vec::new(),
            frame_root_world: Vec::new(),
            cached_lights: Vec::with_capacity(64),
            match_scratch: String::with_capacity(64),
            draw_list: Vec::with_capacity(64),
            skybox_draw_list: Vec::with_capacity(4),
            hologram_draw_list: Vec::with_capacity(16),
            shadow_draw_list: Vec::with_capacity(64),
            uniform_bytes: Vec::with_capacity((draw_capacity * PBR_DRAW_STRIDE) as usize),
            last_scene_time: None,
            last_stats: PbrFrameStats::default(),
            cached_unique_templates: 0,
            cached_unique_images: 0,
            cached_image_vram_bytes: 0,
            frame_counter: 0,
            last_frame_pso_compiles: 0,
        }
    }

    fn recompute_vram_summary(&mut self) {
        let mut seen_ptrs: HashSet<usize> = HashSet::new();
        let mut seen_imgs: HashSet<TextureContentKey> = HashSet::new();
        let mut tmpls = 0usize;
        let mut imgs = 0usize;
        let mut bytes = 0usize;
        for tmpl in self.templates.values() {
            let ptr = Arc::as_ptr(tmpl) as usize;
            if seen_ptrs.insert(ptr) {
                tmpls += 1;
                for &(key, vram) in &tmpl.image_vram_entries {
                    if seen_imgs.insert(key) {
                        imgs += 1;
                        bytes += vram;
                    }
                }
            }
        }
        self.cached_unique_templates = tmpls;
        self.cached_unique_images = imgs;
        self.cached_image_vram_bytes = bytes;
    }

    /// Compiles only the requested missing PBR / shadow pipelines concurrently across CPU cores.
    pub fn ensure_pipelines(
        &mut self,
        device: &wgpu::Device,
        pbr_keys: &[(bool, bool)],
        need_shadow_opaque: bool,
        need_shadow_mask: bool,
    ) {
        let mut missing_pbr: Vec<(bool, bool)> = Vec::new();
        for &k in pbr_keys {
            if !self.pbr_pipelines.contains_key(&k) && !missing_pbr.contains(&k) {
                missing_pbr.push(k);
            }
        }
        let miss_sh_op = need_shadow_opaque && self.shadow_opaque.is_none();
        let miss_sh_mk = need_shadow_mask && self.shadow_mask.is_none();
        let total = missing_pbr.len() + usize::from(miss_sh_op) + usize::from(miss_sh_mk);
        if total == 0 {
            return;
        }
        if total == 1 {
            if let Some(&(blend, ds)) = missing_pbr.first() {
                let p = build_pbr_pipeline(device, &self.pipeline_layout, &self.shader, self.samples, blend, ds);
                self.pbr_pipelines.insert((blend, ds), p);
            } else if miss_sh_op {
                self.shadow_opaque = Some(build_pbr_shadow_opaque(device, &self.shadow_opaque_layout, &self.shader));
            } else if miss_sh_mk {
                self.shadow_mask = Some(build_pbr_shadow_mask(device, &self.shadow_mask_layout, &self.shader));
            }
            return;
        }

        let pipeline_layout = &self.pipeline_layout;
        let shadow_opaque_layout = &self.shadow_opaque_layout;
        let shadow_mask_layout = &self.shadow_mask_layout;
        let shader = &self.shader;
        let samples = self.samples;
        let (built_pbr, built_op, built_mk) = std::thread::scope(|s| {
            let pbr_handles: Vec<_> = missing_pbr
                .iter()
                .map(|&(blend, ds)| {
                    s.spawn(move || {
                        ((blend, ds), build_pbr_pipeline(device, pipeline_layout, shader, samples, blend, ds))
                    })
                })
                .collect();
            let op_h = miss_sh_op.then(|| s.spawn(|| build_pbr_shadow_opaque(device, shadow_opaque_layout, shader)));
            let mk_h = miss_sh_mk.then(|| s.spawn(|| build_pbr_shadow_mask(device, shadow_mask_layout, shader)));
            let pbr_out: Vec<_> = pbr_handles
                .into_iter()
                .map(|h| h.join().expect("pbr pipeline worker"))
                .collect();
            let op_out = op_h.map(|h| h.join().expect("pbr shadow opaque worker"));
            let mk_out = mk_h.map(|h| h.join().expect("pbr shadow mask worker"));
            (pbr_out, op_out, mk_out)
        });
        for (k, p) in built_pbr {
            self.pbr_pipelines.insert(k, p);
        }
        if let Some(p) = built_op {
            self.shadow_opaque = Some(p);
        }
        if let Some(p) = built_mk {
            self.shadow_mask = Some(p);
        }
    }

    /// Lazily compiles missing Pass 1 depth pre-pass and Pass 2 color hologram PBR pipelines in parallel.
    fn ensure_hologram_pipelines(
        &mut self,
        device: &wgpu::Device,
        depth_keys: &[bool],
        color_keys: &[(bool, bool)],
    ) {
        let mut missing_depth: Vec<bool> = Vec::new();
        for &ds in depth_keys {
            if !self.hologram_depth_pipelines.contains_key(&ds) && !missing_depth.contains(&ds) {
                missing_depth.push(ds);
            }
        }
        let mut missing_color: Vec<(bool, bool)> = Vec::new();
        for &k in color_keys {
            if !self.hologram_color_pipelines.contains_key(&k) && !missing_color.contains(&k) {
                missing_color.push(k);
            }
        }
        let total = missing_depth.len() + missing_color.len();
        if total == 0 {
            return;
        }
        let pipeline_layout = &self.pipeline_layout;
        let shader = &self.shader;
        let samples = self.samples;
        if total == 1 {
            if let Some(&ds) = missing_depth.first() {
                let p = build_pbr_hologram_depth_pipeline(device, pipeline_layout, shader, samples, ds);
                self.hologram_depth_pipelines.insert(ds, p);
            } else if let Some(&(fs, ds)) = missing_color.first() {
                let p = build_pbr_hologram_color_pipeline(device, pipeline_layout, shader, samples, fs, ds);
                self.hologram_color_pipelines.insert((fs, ds), p);
            }
            return;
        }
        let (built_depth, built_color) = std::thread::scope(|s| {
            let depth_handles: Vec<_> = missing_depth
                .iter()
                .map(|&ds| {
                    s.spawn(move || {
                        (ds, build_pbr_hologram_depth_pipeline(device, pipeline_layout, shader, samples, ds))
                    })
                })
                .collect();
            let color_handles: Vec<_> = missing_color
                .iter()
                .map(|&(fs, ds)| {
                    s.spawn(move || {
                        (
                            (fs, ds),
                            build_pbr_hologram_color_pipeline(device, pipeline_layout, shader, samples, fs, ds),
                        )
                    })
                })
                .collect();
            let d_out: Vec<_> = depth_handles
                .into_iter()
                .map(|h| h.join().expect("pbr hologram depth pipeline worker"))
                .collect();
            let c_out: Vec<_> = color_handles
                .into_iter()
                .map(|h| h.join().expect("pbr hologram color pipeline worker"))
                .collect();
            (d_out, c_out)
        });
        for (ds, p) in built_depth {
            self.hologram_depth_pipelines.insert(ds, p);
        }
        for (k, p) in built_color {
            self.hologram_color_pipelines.insert(k, p);
        }
    }

    /// Lazily compiles missing Stage 0 PBR skybox pipelines (`depth_write = false`).
    fn ensure_skybox_pipelines(&mut self, device: &wgpu::Device, keys: &[bool]) {
        let mut missing: Vec<bool> = Vec::new();
        for &ds in keys {
            if !self.skybox_pipelines.contains_key(&ds) && !missing.contains(&ds) {
                missing.push(ds);
            }
        }
        if missing.is_empty() {
            return;
        }
        for ds in missing {
            let p = build_pbr_skybox_pipeline(device, &self.pipeline_layout, &self.shader, self.samples, ds);
            self.skybox_pipelines.insert(ds, p);
        }
    }

    /// Pre-compiles the 3 PBR pipeline variants actually used by `pack/models/*.glb`
    /// (`opaque_culled`, `opaque_twosided`, `blend_twosided`) + `shadow_opaque` in parallel
    /// (invoked from background GPU startup so FXC overlaps with CPU `Area::load` + `Scene::build`).
    pub fn prewarm_startup(&mut self, device: &wgpu::Device) {
        let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
        let keys: &[(bool, bool)] = if cores >= 8 {
            &[(false, false), (false, true), (true, true)]
        } else {
            &[(false, false), (false, true)]
        };
        self.ensure_pipelines(device, keys, true, false);
    }

    /// Clears active template bindings for a scene with no matching GLB overrides while preserving
    /// compiled pipelines and parsed `path_cache` across module transitions.
    pub fn clear_active_overrides(&mut self) {
        self.templates.clear();
        self.template_key_atoms.clear();
        self.instances.clear();
        self.last_overrides.clear();
        self.frame_matched.clear();
        self.frame_vis.clear();
        self.frame_item_flags.clear();
        self.frame_root_world.clear();
        self.draw_list.clear();
        self.skybox_draw_list.clear();
        self.hologram_draw_list.clear();
        self.shadow_draw_list.clear();
        self.last_scene_time = None;
        self.cached_unique_templates = 0;
        self.cached_unique_images = 0;
        self.cached_image_vram_bytes = 0;
    }

    /// Loads all `.glb` model overrides from `overrides` (lowercase resref -> `.glb` file path),
    /// deduplicating shared `.glb` files and parsing them in parallel.
    pub fn load_overrides(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        overrides: &HashMap<String, PathBuf>,
    ) {
        self.load_overrides_filtered_with_shadows(device, queue, overrides, None, true);
    }

    /// Loads `.glb` overrides filtered to `needed_keys` (or all keys when `None`), deduplicating
    /// canonical file paths so aliases share one `Arc<GlbGpuTemplate>`, parsing & mip-generating
    /// uncached `.glb`s in parallel via `std::thread::scope`, compiling only the required PBR
    /// pipeline variants in parallel, and skipping redundant reloads when unchanged.
    pub fn load_overrides_filtered(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        overrides: &HashMap<String, PathBuf>,
        needed_keys: Option<&HashSet<String>>,
    ) {
        self.load_overrides_filtered_with_shadows(device, queue, overrides, needed_keys, true);
    }

    pub fn load_overrides_filtered_with_shadows(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        overrides: &HashMap<String, PathBuf>,
        needed_keys: Option<&HashSet<String>>,
        need_shadows: bool,
    ) {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let timing = crate::planetary_lighting::log_load_timing();
        let t_start = timing.then(std::time::Instant::now);

        let mut target_map: HashMap<String, PathBuf> = HashMap::new();
        for (resref, path) in overrides {
            let key = resref.trim().to_ascii_lowercase();
            if key.is_empty() {
                continue;
            }
            if let Some(needed) = needed_keys
                && !needed.contains(&key)
            {
                continue;
            }
            let canon = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
            target_map.insert(key, canon);
        }

        if target_map == self.last_overrides && self.templates.len() == target_map.len() {
            if !self.templates.is_empty() {
                self.ensure_pipelines_for_active_templates(device, need_shadows);
            }
            if let Some(t0) = t_start {
                eprintln!(
                    "[load-timing] RedeemedPbrGpu::load_overrides_filtered: 0.0ms (diff-skip {} keys)",
                    target_map.len()
                );
                let _ = t0;
            }
            return;
        }

        self.templates.clear();
        self.template_key_atoms.clear();
        self.instances.clear();
        self.frame_matched.clear();
        self.frame_vis.clear();
        self.last_scene_time = None;

        // Deduplicate uncached canonical `.glb` paths so shared aliases parse & upload only once.
        let mut seen_uncached: HashSet<PathBuf> = HashSet::new();
        let mut to_parse: Vec<(PathBuf, String)> = Vec::new();
        for (key, canon) in &target_map {
            if !self.path_cache.contains_key(canon) && seen_uncached.insert(canon.clone()) {
                to_parse.push((canon.clone(), key.clone()));
            }
        }
        to_parse.sort_by(|a, b| a.0.cmp(&b.0));

        let t_prep = if !to_parse.is_empty() {
            let next_idx = AtomicUsize::new(0);
            let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
            let workers = cores.min(to_parse.len()).max(1);
            let compile_base_pbr = !self.pbr_pipelines.contains_key(&(false, false));
            let compile_ds_pbr = cores >= 4 && !self.pbr_pipelines.contains_key(&(false, true));
            let compile_blend_pbr = cores >= 6 && !self.pbr_pipelines.contains_key(&(true, true));
            let compile_base_sh = need_shadows && self.shadow_opaque.is_none();
            let compile_mask_sh = need_shadows && cores >= 6 && self.shadow_mask.is_none();
            let pipeline_layout = &self.pipeline_layout;
            let shadow_opaque_layout = &self.shadow_opaque_layout;
            let shadow_mask_layout = &self.shadow_mask_layout;
            let shader = &self.shader;
            let samples = self.samples;
            // Snapshot already-uploaded texture keys so worker threads skip redundant mipmap
            // generation for textures already cached in VRAM from earlier Telos/campaign modules!
            let known_image_keys: HashSet<TextureContentKey> =
                self.image_view_cache.keys().copied().collect();

            let (parsed_batches, base_pbr, ds_pbr, blend_pbr, base_sh, mask_sh): (
                Vec<Vec<(usize, Result<PreparedGlbUpload, String>)>>,
                Option<wgpu::RenderPipeline>,
                Option<wgpu::RenderPipeline>,
                Option<wgpu::RenderPipeline>,
                Option<wgpu::RenderPipeline>,
                Option<wgpu::RenderPipeline>,
            ) = std::thread::scope(|s| {
                let pbr_h = compile_base_pbr.then(|| {
                    s.spawn(|| build_pbr_pipeline(device, pipeline_layout, shader, samples, false, false))
                });
                let ds_h = compile_ds_pbr.then(|| {
                    s.spawn(|| build_pbr_pipeline(device, pipeline_layout, shader, samples, false, true))
                });
                let blend_h = compile_blend_pbr.then(|| {
                    s.spawn(|| build_pbr_pipeline(device, pipeline_layout, shader, samples, true, true))
                });
                let sh_h = compile_base_sh.then(|| {
                    s.spawn(|| build_pbr_shadow_opaque(device, shadow_opaque_layout, shader))
                });
                let mk_h = compile_mask_sh.then(|| {
                    s.spawn(|| build_pbr_shadow_mask(device, shadow_mask_layout, shader))
                });
                let handles: Vec<_> = (0..workers)
                    .map(|_| {
                        let next_idx = &next_idx;
                        let to_parse = &to_parse;
                        let known_keys = &known_image_keys;
                        s.spawn(move || {
                            let mut local = Vec::new();
                            loop {
                                let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                                if idx >= to_parse.len() {
                                    break;
                                }
                                local.push((idx, prepare_glb_upload_with_known(&to_parse[idx].0, known_keys)));
                            }
                            local
                        })
                    })
                    .collect();
                let batches = handles
                    .into_iter()
                    .map(|h| h.join().expect("glb parse worker"))
                    .collect();
                let pbr_pipe = pbr_h.map(|h| h.join().expect("pbr base pipeline worker"));
                let ds_pipe = ds_h.map(|h| h.join().expect("pbr twosided pipeline worker"));
                let blend_pipe = blend_h.map(|h| h.join().expect("pbr blend pipeline worker"));
                let sh_pipe = sh_h.map(|h| h.join().expect("pbr base shadow worker"));
                let mk_pipe = mk_h.map(|h| h.join().expect("pbr mask shadow worker"));
                (batches, pbr_pipe, ds_pipe, blend_pipe, sh_pipe, mk_pipe)
            });
            if let Some(p) = base_pbr {
                self.pbr_pipelines.insert((false, false), p);
            }
            if let Some(p) = ds_pbr {
                self.pbr_pipelines.insert((false, true), p);
            }
            if let Some(p) = blend_pbr {
                self.pbr_pipelines.insert((true, true), p);
            }
            if let Some(p) = base_sh {
                self.shadow_opaque = Some(p);
            }
            if let Some(p) = mask_sh {
                self.shadow_mask = Some(p);
            }
            let t_cpu_done = t_start.map(|t| t.elapsed());

            for batch in parsed_batches {
                for (idx, res) in batch {
                    let (canon, rep_key) = &to_parse[idx];
                    match res {
                        Ok(prepared) => {
                            let prim_count = prepared.asset.primitives.len();
                            let bone_count = prepared.asset.nodes.len();
                            let img_count = prepared.asset.images.len();
                            let template = Arc::new(self.upload_prepared_template(device, queue, prepared));
                            println!(
                                "redeemed glb: mounted [{rep_key}] <- {} ({prim_count} prims, {bone_count} bones, {img_count} PNGs)",
                                canon.display()
                            );
                            self.path_cache.insert(canon.clone(), template);
                        }
                        Err(e) => {
                            eprintln!("redeemed glb: failed loading [{rep_key}] ({}): {e}", canon.display());
                        }
                    }
                }
            }
            t_cpu_done
        } else {
            None
        };

        for (key, canon) in &target_map {
            if let Some(template) = self.path_cache.get(canon) {
                self.templates.insert(key.clone(), Arc::clone(template));
                self.template_key_atoms.insert(key.clone(), Arc::<str>::from(key.as_str()));
            }
        }
        self.last_overrides = target_map;
        self.recompute_vram_summary();

        if !self.templates.is_empty() {
            self.ensure_pipelines_for_active_templates(device, need_shadows);
        }

        if let Some(t0) = t_start {
            let total = t0.elapsed();
            let cpu_ms = t_prep.map_or(0.0, |d| d.as_secs_f64() * 1000.0);
            eprintln!(
                "[load-timing] RedeemedPbrGpu::load_overrides_filtered: parsed={} keys={} pipes={} cpu_prep={:.1}ms total={:.1}ms",
                to_parse.len(),
                self.templates.len(),
                self.pbr_pipelines.len(),
                cpu_ms,
                total.as_secs_f64() * 1000.0,
            );
        }
    }

    fn ensure_pipelines_for_active_templates(&mut self, device: &wgpu::Device, need_shadows: bool) {
        let mut pbr_keys: Vec<(bool, bool)> = Vec::new();
        let mut has_non_blend = false;
        let mut has_mask = false;
        for tmpl in self.templates.values() {
            for prim in &tmpl.primitives {
                let mat = tmpl.asset.materials.get(prim.material_idx);
                let (blend, mask, ds) = match mat {
                    Some(m) => (
                        m.alpha_mode == GlbAlphaMode::Blend,
                        m.alpha_mode == GlbAlphaMode::Mask,
                        m.double_sided,
                    ),
                    None => (false, false, false),
                };
                if !pbr_keys.contains(&(blend, ds)) {
                    pbr_keys.push((blend, ds));
                }
                if !blend {
                    has_non_blend = true;
                }
                if mask {
                    has_mask = true;
                }
            }
        }
        self.ensure_pipelines(device, &pbr_keys, need_shadows && has_non_blend, need_shadows && has_mask);
    }

    /// Pre-warms every PBR `GlbInstanceGpu` (skinned VBs + bone maps), `draw_buffer` capacity,
    /// and all required pipeline variants during `Gpu::load_scene` so spinning the camera 360°
    /// never triggers lazy per-instance GPU buffer creation or PSO stalls on first frustum entry.
    pub fn prewarm_scene(&mut self, device: &wgpu::Device, scene: &Scene) {
        if self.templates.is_empty() {
            return;
        }
        let mut handled = Vec::new();
        self.collect_handled_instances(scene, &mut handled);
        let mut total_prims: usize = 0;
        for inst_idx in 0..scene.instances.len() {
            let Some(resref_atom) = self.frame_matched.get(inst_idx).and_then(|o| o.clone()) else {
                continue;
            };
            let Some(template) = self.templates.get(resref_atom.as_ref()).cloned() else {
                continue;
            };
            total_prims += template.primitives.len();
            let inst = &scene.instances[inst_idx];
            let model_ptr = Rc::as_ptr(&inst.model) as usize;
            let needs_init = self
                .instances
                .get(&inst_idx)
                .is_none_or(|g| g.resref != resref_atom.as_ref() || g.model_ptr != model_ptr);
            if needs_init {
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
                    GlbInstanceGpu {
                        resref: resref_atom.to_string(),
                        model_ptr,
                        template,
                        state,
                        vertex_buffers,
                        last_skin_hash: 0,
                    },
                );
            }
        }
        let want_cap = ((total_prims * 2 + 64) as u64).next_power_of_two().max(128);
        if want_cap > self.draw_capacity {
            self.draw_capacity = want_cap;
            let (buf, grp) = create_pbr_draw_buffer(device, &self.draw_layout, self.draw_capacity);
            self.draw_buffer = buf;
            self.draw_group = grp;
            let need_bytes = (self.draw_capacity * PBR_DRAW_STRIDE) as usize;
            if self.uniform_bytes.capacity() < need_bytes {
                self.uniform_bytes.reserve(need_bytes - self.uniform_bytes.len());
            }
        }
        self.ensure_pipelines_for_active_templates(device, scene.lighting.sun_map_enabled);
    }

    /// Returns `true` when at least one Tier-3 `.glb` override is loaded.
    #[inline]
    pub fn has_overrides(&self) -> bool {
        !self.templates.is_empty()
    }

    /// Returns `true` if `key` (lowercase resref) is already mounted in active `self.templates`.
    #[inline]
    pub fn has_template(&self, key: &str) -> bool {
        self.templates.contains_key(key)
    }

    /// Lazily mounts a single additional `.glb` override at runtime (e.g. when `phase_c.rs` spawns
    /// `pr_dist_rift` via `add_sim_placeable` AFTER scene load), reusing `self.path_cache` when
    /// already parsed and compiling any missing PBR/shadow pipeline variant on demand.
    pub fn mount_additional_override(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        key: &str,
        path: &Path,
        need_shadows: bool,
    ) -> bool {
        let key = key.trim().to_ascii_lowercase();
        if key.is_empty() || self.templates.contains_key(&key) {
            return false;
        }
        let canon = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let template = if let Some(cached) = self.path_cache.get(&canon) {
            Arc::clone(cached)
        } else {
            match prepare_glb_upload(&canon) {
                Ok(prepared) => {
                    let prim_count = prepared.asset.primitives.len();
                    let bone_count = prepared.asset.nodes.len();
                    let img_count = prepared.asset.images.len();
                    let uploaded = Arc::new(self.upload_prepared_template(device, queue, prepared));
                    println!(
                        "redeemed glb: mounted dynamically [{key}] <- {} ({prim_count} prims, {bone_count} bones, {img_count} PNGs)",
                        canon.display()
                    );
                    self.path_cache.insert(canon.clone(), Arc::clone(&uploaded));
                    uploaded
                }
                Err(e) => {
                    eprintln!("redeemed glb: failed dynamic mount [{key}] ({}): {e}", canon.display());
                    return false;
                }
            }
        };
        self.templates.insert(key.clone(), template);
        self.template_key_atoms.insert(key.clone(), Arc::<str>::from(key.as_str()));
        self.last_overrides.insert(key, canon);
        self.recompute_vram_summary();
        self.ensure_pipelines_for_active_templates(device, need_shadows);
        true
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
                && let Some(parent_key) = self.matched_resref(scene, parent_idx)
                && self.templates.get(&parent_key).is_some_and(|t| t.asset.includes_head)
            {
                return None;
            }
            let key = match_override_resref(
                "",
                &inst.model.name,
                &inst.placed.model,
                |k| self.templates.contains_key(k),
            )?;
            if !is_valid_override_for_instance(&key, inst) {
                return None;
            }
            return Some(key);
        }
        let key = match_instance_override_resref(inst, |k| self.templates.contains_key(k))?;
        if !is_valid_override_for_instance(&key, inst) {
            return None;
        }
        Some(key)
    }

    /// Fast check used by `Gpu::render` to hide vanilla 2004 `.mdl` draw items for overridden instances
    /// while preserving `inst.world`, `rhand`, `lhand`, `headhook`, shadow volumes, and VFX.
    /// Also hides attached vanilla `headhook` child instances (`ObjectKind::Creature`) whenever the
    /// parent body GLB declares `extras.includes_head == true` (zero-seam unified full-body+head GLB!).
    #[inline]
    pub fn handles_instance(&self, scene: &Scene, instance_idx: usize) -> bool {
        if self.matched_resref(scene, instance_idx).is_some() {
            return true;
        }
        if let Some(inst) = scene.instances.get(instance_idx)
            && inst.placed.kind == crate::area::ObjectKind::Creature
            && let Some((parent_idx, _)) = inst.attach
            && let Some(parent_key) = self.matched_resref(scene, parent_idx)
            && self.templates.get(&parent_key).is_some_and(|t| t.asset.includes_head)
        {
            return true;
        }
        false
    }

    /// Zero-allocation lookup of the matching `Arc<str>` key for `inst` reusing `self.match_scratch`.
    fn lookup_instance_atom(&mut self, scene: &Scene, instance_idx: usize) -> Option<Arc<str>> {
        if self.templates.is_empty() {
            return None;
        }
        let inst = scene.instances.get(instance_idx)?;
        if let Some((parent_idx, _)) = inst.attach {
            if inst.placed.kind == crate::area::ObjectKind::Creature
                && let Some(parent_key) = self.lookup_instance_atom(scene, parent_idx)
                && self.templates.get(parent_key.as_ref()).is_some_and(|t| t.asset.includes_head)
            {
                return None;
            }
            for cand in [inst.model.name.as_str(), inst.placed.model.as_str()] {
                let t = cand.trim();
                if t.is_empty() {
                    continue;
                }
                self.match_scratch.clear();
                self.match_scratch.extend(t.bytes().map(|b| b.to_ascii_lowercase() as char));
                if let Some(atom) = self.template_key_atoms.get(self.match_scratch.as_str()) {
                    if is_valid_override_for_instance(atom.as_ref(), inst) {
                        return Some(Arc::clone(atom));
                    }
                    return None;
                }
            }
            return None;
        }
        // Root instance priority: placed.template -> "{head}__{texture}" -> placed.texture -> model.name -> placed.model.
        let try_key = |scratch: &mut String, atoms: &HashMap<String, Arc<str>>, raw: &str| -> Option<Arc<str>> {
            let t = raw.trim();
            if t.is_empty() {
                return None;
            }
            scratch.clear();
            scratch.extend(t.bytes().map(|b| b.to_ascii_lowercase() as char));
            atoms.get(scratch.as_str()).cloned()
        };
        if let Some(atom) = try_key(&mut self.match_scratch, &self.template_key_atoms, &inst.placed.template) {
            return is_valid_override_for_instance(atom.as_ref(), inst).then_some(atom);
        }
        if inst.placed.kind == crate::area::ObjectKind::Creature {
            let head_t = inst.placed.head.as_deref().map(str::trim).unwrap_or("");
            let tex_t = inst.placed.texture.as_deref().map(str::trim).unwrap_or("");
            if !head_t.is_empty() && !tex_t.is_empty() {
                self.match_scratch.clear();
                self.match_scratch.extend(head_t.bytes().map(|b| b.to_ascii_lowercase() as char));
                self.match_scratch.push_str("__");
                self.match_scratch.extend(tex_t.bytes().map(|b| b.to_ascii_lowercase() as char));
                if let Some(atom) = self.template_key_atoms.get(self.match_scratch.as_str()) {
                    return is_valid_override_for_instance(atom.as_ref(), inst).then(|| Arc::clone(atom));
                }
            }
            if !tex_t.is_empty()
                && let Some(atom) = try_key(&mut self.match_scratch, &self.template_key_atoms, tex_t)
            {
                return is_valid_override_for_instance(atom.as_ref(), inst).then_some(atom);
            }
        }
        for cand in [inst.model.name.as_str(), inst.placed.model.as_str()] {
            if let Some(atom) = try_key(&mut self.match_scratch, &self.template_key_atoms, cand) {
                return is_valid_override_for_instance(atom.as_ref(), inst).then_some(atom);
            }
        }
        None
    }

    /// Resolves ALL PBR-handled instances ONCE per frame (zero heap allocations!), populating
    /// `out[inst_idx] = true` for `Gpu::render` (covering both matched roots and `includes_head`
    /// attached vanilla head children) and caching matches for `prepare_frame`.
    pub fn collect_handled_instances(&mut self, scene: &Scene, out: &mut Vec<bool>) {
        let n = scene.instances.len();
        out.clear();
        out.resize(n, false);
        self.frame_matched.clear();
        if self.templates.is_empty() {
            return;
        }
        self.frame_matched.resize(n, None);
        for i in 0..n {
            if let Some(atom) = self.lookup_instance_atom(scene, i) {
                out[i] = true;
                self.frame_matched[i] = Some(atom);
            }
        }
        // Second pass: mark attached vanilla `headhook` Creature children hidden when their
        // parent body GLB declares `extras.includes_head == true`.
        for i in 0..n {
            if out[i] {
                continue;
            }
            let inst = &scene.instances[i];
            if inst.placed.kind == crate::area::ObjectKind::Creature
                && let Some((parent_idx, _)) = inst.attach
                && let Some(Some(parent_atom)) = self.frame_matched.get(parent_idx)
                && self.templates.get(parent_atom.as_ref()).is_some_and(|t| t.asset.includes_head)
            {
                out[i] = true;
            }
        }
    }

    /// Resets per-instance cached states (e.g. after `Gpu::load_scene` on module transition).
    pub fn clear_instances(&mut self) {
        self.instances.clear();
        self.frame_matched.clear();
        self.frame_vis.clear();
        self.frame_item_flags.clear();
        self.frame_root_world.clear();
        self.draw_list.clear();
        self.skybox_draw_list.clear();
        self.hologram_draw_list.clear();
        self.shadow_draw_list.clear();
        self.last_scene_time = None;
        self.last_stats = PbrFrameStats::default();
        self.last_frame_pso_compiles = 0;
    }

    /// Zero-allocation O(1) frame & VRAM summary (safe to call every frame!).
    #[inline]
    pub(crate) fn fast_frame_stats(&self) -> PbrFrameStats {
        let mut s = self.last_stats;
        s.unique_templates = self.cached_unique_templates;
        s.unique_images = self.cached_unique_images;
        s.image_vram_bytes = self.cached_image_vram_bytes;
        s
    }

    #[inline]
    pub(crate) fn last_frame_pso_compiles(&self) -> u16 {
        self.last_frame_pso_compiles
    }

    /// Scans every `ObjectKind::Placeable` instance in `scene` and reports any placeable whose
    /// resolved PBR key disagrees with its `model.name` / `placed.model` / `placed.template`.
    pub(crate) fn audit_placeable_integrity(
        &mut self,
        scene: &Scene,
        module: &str,
        reason: &str,
    ) -> crate::perf_telemetry::AssetIntegrityReport {
        let mut report = crate::perf_telemetry::AssetIntegrityReport {
            module: module.to_string(),
            reason: reason.to_string(),
            mounted_pbr_templates: self.cached_unique_templates,
            pbr_vram_mb: self.cached_image_vram_bytes as f32 / (1024.0 * 1024.0),
            placeable_count: 0,
            pbr_matched_placeables: 0,
            mismatches: Vec::new(),
        };
        for (idx, inst) in scene.instances.iter().enumerate() {
            if inst.placed.kind != crate::area::ObjectKind::Placeable || inst.attach.is_some() {
                continue;
            }
            report.placeable_count += 1;
            if let Some(atom) = self.lookup_instance_atom(scene, idx) {
                report.pbr_matched_placeables += 1;
                let key = atom.as_ref();
                let ok = crate::perf_telemetry::placeable_pbr_key_is_consistent(
                    &inst.model.name,
                    &inst.placed.template,
                    key,
                ) || crate::perf_telemetry::placeable_pbr_key_is_consistent(
                    &inst.placed.model,
                    &inst.placed.template,
                    key,
                );
                if !ok {
                    report.mismatches.push(crate::perf_telemetry::PlaceableMismatch {
                        instance_idx: idx,
                        object_id: inst.placed.object.map(|id| id.0),
                        model_name: inst.model.name.clone(),
                        placed_template: inst.placed.template.clone(),
                        resolved_pbr_key: key.to_string(),
                        position: inst.placed.position,
                    });
                }
            }
        }
        report
    }

    pub(crate) fn frame_stats(&self) -> PbrFrameStats {
        self.fast_frame_stats()
    }

    /// Skins all camera/shadow-visible overridden instances and stages state-sorted main & shadow
    /// draw lists (zero heap allocations in steady state!).
    #[allow(dead_code, clippy::too_many_arguments)]
    pub(crate) fn prepare_frame(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        scene: &Scene,
        options: &Options,
        camera_frustum: &crate::gpu::Frustum,
        sun_frustum: Option<&crate::gpu::Frustum>,
        interior_clip_z: f32,
        in_polar_vision: bool,
    ) {
        self.prepare_frame_with_cache(
            device,
            queue,
            scene,
            options,
            Vec3::ZERO,
            camera_frustum,
            sun_frustum,
            interior_clip_z,
            in_polar_vision,
            None,
        );
    }

    /// Optimized `prepare_frame` sharing `Gpu::render`'s `.vis` room-culling cache, camera
    /// position for interior off-camera static-prop shadow culling & distance-tiered skinning,
    /// and pose-hash skin skip caching for stationary skinned PBR characters (`ond_dip` 16K verts!).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn prepare_frame_with_cache(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        scene: &Scene,
        options: &Options,
        camera_pos: Vec3,
        camera_frustum: &crate::gpu::Frustum,
        sun_frustum: Option<&crate::gpu::Frustum>,
        interior_clip_z: f32,
        in_polar_vision: bool,
        mut top_culled: Option<&mut [[Option<bool>; 2]]>,
    ) {
        let mut stats = PbrFrameStats::default();
        self.last_frame_pso_compiles = 0;
        self.draw_list.clear();
        self.skybox_draw_list.clear();
        self.hologram_draw_list.clear();
        self.shadow_draw_list.clear();
        if self.templates.is_empty() {
            self.last_stats = stats;
            return;
        }
        self.frame_counter = self.frame_counter.wrapping_add(1);
        let frame_num = self.frame_counter;
        let has_camera_pos = camera_pos != Vec3::ZERO;

        let dt = match self.last_scene_time {
            Some(prev) if scene.time >= prev => (scene.time - prev).clamp(0.0, 0.05),
            _ => 0.0,
        };
        self.last_scene_time = Some(scene.time);

        // Prune instances that no longer exist (e.g. scene reset).
        let inst_count = scene.instances.len();
        self.instances.retain(|&idx, _| idx < inst_count);

        // Ensure `frame_matched` is populated even if a caller invoked `prepare_frame` directly.
        if self.frame_matched.len() != inst_count {
            let mut dummy = Vec::new();
            self.collect_handled_instances(scene, &mut dummy);
        }
        self.frame_vis.clear();
        self.frame_vis.resize(inst_count, (false, false));
        self.frame_root_world.clear();
        self.frame_root_world.resize(inst_count, Mat4::IDENTITY);

        // Single O(scene.items.len()) linear sweep summarizing per-instance item visibility,
        // skybox background, and fog flags into 1 byte per instance (zero O(instances * items) scans!).
        self.frame_item_flags.clear();
        self.frame_item_flags.resize(inst_count, 0);
        let any_hidden_items = scene.hidden_item_count() > 0;
        for (item_idx, item) in scene.items.iter().enumerate() {
            if let Some(slot) = self.frame_item_flags.get_mut(item.instance) {
                let mut bits = ITEM_FLAG_HAS_ITEM;
                if !any_hidden_items || !scene.item_hidden(item_idx) {
                    bits |= ITEM_FLAG_HAS_VISIBLE_ITEM;
                }
                if item.is_skybox_bg {
                    bits |= ITEM_FLAG_IS_SKYBOX_BG;
                }
                if item.affected_by_fog {
                    bits |= ITEM_FLAG_HAS_FOG_ITEM;
                }
                *slot |= bits;
            }
        }
        for (inst_idx, &is_sky) in scene.skybox_instances.iter().enumerate() {
            if is_sky && let Some(slot) = self.frame_item_flags.get_mut(inst_idx) {
                *slot |= ITEM_FLAG_IS_SKYBOX_BG;
            }
        }

        // First pass: test `.vis` + camera frustum + sun shadow frustum, initialize & skin ONLY
        // visible or shadow-casting dynamic instances (skipping static rigid prop FK AND
        // pose-unchanged skinned characters completely!).
        let mut active_draws: usize = 0;
        let interior_shadow = interior_clip_z > 0.001;
        for inst_idx in 0..inst_count {
            let Some(resref_atom) = self.frame_matched[inst_idx].clone() else {
                continue;
            };
            // Never draw the elevated `261tel` Polar Vision snowscape dome (`[400, 400, 120]`)
            // while the camera is outside the vision sphere (prevents a giant grey dome from
            // floating on the Polar Plateau skyline behind the eastern ridge rift).
            if !in_polar_vision && is_polar_vision_snowscape_resref(resref_atom.as_ref()) {
                continue;
            }
            let inst = &scene.instances[inst_idx];
            let item_flags = self.frame_item_flags[inst_idx];
            let all_items_hidden = (item_flags & (ITEM_FLAG_HAS_ITEM | ITEM_FLAG_HAS_VISIBLE_ITEM))
                == ITEM_FLAG_HAS_ITEM;
            if scene.instance_effectively_hidden(inst_idx) || all_items_hidden {
                continue;
            }
            let top_idx = scene.top_instance(inst_idx);
            let top_inst = scene.instances.get(top_idx);
            let force_vis = inst.force_visible || top_inst.is_some_and(|t| t.force_visible);
            let top_visible = force_vis || top_inst.is_some_and(|t| t.sight.visible);
            let root_out_of_place = inst.out_of_place || top_inst.is_some_and(|t| t.out_of_place);
            let top_flags = if top_idx == inst_idx {
                item_flags
            } else {
                self.frame_item_flags.get(top_idx).copied().unwrap_or(0)
            };
            let is_skybox = ((item_flags | top_flags) & ITEM_FLAG_IS_SKYBOX_BG) != 0
                || is_pbr_skybox_resref(resref_atom.as_ref());
            if is_skybox {
                self.frame_item_flags[inst_idx] |= ITEM_FLAG_IS_SKYBOX_BG;
            }
            let is_hologram = !is_skybox
                && (scene.gob_flags.hologram(inst_idx) || scene.gob_flags.hologram(top_idx));

            let Some(template) = self.templates.get(resref_atom.as_ref()).cloned() else {
                continue;
            };
            let root_world = resolve_instance_root_world(scene, inst_idx);
            let (in_camera, in_shadow) = if is_skybox {
                // Stage 0 PBR skybox domes are exempt from `.vis`/frustum culling and never cast shadows.
                (true, false)
            } else if root_out_of_place {
                (top_visible, !is_hologram && sun_frustum.is_some())
            } else {
                let pad = if template.has_skinned { 0.85 } else { 0.15 };
                let (wc, wr, wz_min, wz_max) = crate::gpu::Frustum::transform_bounds_sphere(
                    root_world,
                    template.bounds_min,
                    template.bounds_max,
                    pad,
                );
                let room_vis_ok = if force_vis {
                    true
                } else if let Some(cache) = top_culled.as_deref_mut()
                    && top_idx < cache.len()
                {
                    let is_room = top_inst.is_some_and(|t| t.placed.kind == crate::area::ObjectKind::Room);
                    let kind_slot = usize::from(is_room);
                    !*cache[top_idx][kind_slot].get_or_insert_with(|| scene.part_culled(top_idx, true))
                } else {
                    !scene.part_culled(inst_idx, true)
                };
                let vis_ok = top_visible && room_vis_ok;
                let cam_ok = vis_ok && camera_frustum.intersects_sphere(wc, wr);
                let mut sh_ok = !is_hologram
                    && sun_frustum.is_some_and(|sf| {
                        (!interior_shadow || room_vis_ok)
                            && sf.intersects_sphere(wc, wr)
                            && (!interior_shadow || wz_min <= interior_clip_z + 0.15)
                    });
                // Steep interior overhead fixtures (~65-75 deg) cast shadows horizontally by at
                // most ~0.45 * prop height; skip distant off-camera static placeables whose
                // shadows cannot project into the camera frustum (cuts 204tel's 510 PBR shadow
                // draws / 260K tris by >60% while keeping every visible & nearby shadow crisp!).
                if sh_ok
                    && interior_shadow
                    && !cam_ok
                    && has_camera_pos
                    && !template.has_skinned
                    && inst.placed.kind == crate::area::ObjectKind::Placeable
                {
                    let dist_sq = wc.distance_squared(camera_pos);
                    let height = (wz_max - wz_min).max(0.0);
                    let max_range = if height < 1.35 {
                        9.5 + wr * 2.0
                    } else {
                        14.0 + wr * 2.0
                    };
                    if dist_sq > max_range * max_range {
                        sh_ok = false;
                    }
                }
                (cam_ok, sh_ok)
            };
            if !in_camera && !in_shadow {
                continue;
            }
            self.frame_vis[inst_idx] = (in_camera, in_shadow);
            self.frame_root_world[inst_idx] = root_world;

            let model_ptr = Rc::as_ptr(&inst.model) as usize;
            let needs_init = self
                .instances
                .get(&inst_idx)
                .is_none_or(|g| g.resref != resref_atom.as_ref() || g.model_ptr != model_ptr);
            if needs_init {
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
                    GlbInstanceGpu {
                        resref: resref_atom.to_string(),
                        model_ptr,
                        template,
                        state,
                        vertex_buffers,
                        last_skin_hash: 0,
                    },
                );
            }

            let requested_anim = scene.requested_anim(inst_idx);
            let gpu_inst = self.instances.get_mut(&inst_idx).expect("just inserted");
            let is_static = gpu_inst.state.is_pure_static(&gpu_inst.template.asset);
            let mut did_skin_upload = false;
            if !is_static || !gpu_inst.state.static_ready {
                let can_pose_cache = gpu_inst.template.has_skinned && !gpu_inst.state.has_dynamic_physics();
                let mut skip_skin = false;
                let mut next_hash = 0u64;
                if can_pose_cache {
                    // Distance-tiered cadence for already-skinned distant/off-camera PBR characters.
                    if gpu_inst.last_skin_hash != 0
                        && !root_out_of_place
                        && Some(inst_idx) != scene.shadow_focus
                    {
                        let cadence: u64 = if !in_camera {
                            4
                        } else if has_camera_pos {
                            let dist_sq = root_world.w_axis.truncate().distance_squared(camera_pos);
                            if dist_sq > 32.0 * 32.0 {
                                3
                            } else if dist_sq > 16.0 * 16.0 {
                                2
                            } else {
                                1
                            }
                        } else {
                            1
                        };
                        if cadence > 1 && (frame_num.wrapping_add(inst_idx as u64) % cadence) != 0 {
                            skip_skin = true;
                        }
                    }
                    if !skip_skin {
                        next_hash = compute_pbr_pose_hash(inst);
                        if gpu_inst.last_skin_hash != 0 && gpu_inst.last_skin_hash == next_hash {
                            skip_skin = true;
                        }
                    }
                }
                if !skip_skin {
                    let t_skin = std::time::Instant::now();
                    gpu_inst.state.skin_from_instance_with_requested(
                        &gpu_inst.template.asset,
                        inst,
                        requested_anim,
                        root_world,
                        dt,
                    );
                    if is_static {
                        gpu_inst.state.static_ready = true;
                    }
                    if can_pose_cache {
                        gpu_inst.last_skin_hash = next_hash;
                    }
                    did_skin_upload = true;
                    stats.skin_ms += t_skin.elapsed().as_secs_f64() * 1000.0;
                }
            }
            stats.active_instances += 1;
            let mut inst_skinned = false;
            for (p_idx, prim) in gpu_inst.template.primitives.iter().enumerate() {
                if prim.skinned
                    && did_skin_upload
                    && let Some(vb) = &gpu_inst.vertex_buffers[p_idx]
                {
                    inst_skinned = true;
                    stats.skinned_verts += gpu_inst.state.skinned_verts[p_idx].len();
                    queue.write_buffer(vb, 0, bytemuck::cast_slice(&gpu_inst.state.skinned_verts[p_idx]));
                }
                active_draws += 1;
            }
            if inst_skinned {
                stats.skinned_instances += 1;
            }
        }

        if active_draws == 0 {
            self.last_stats = stats;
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

        // Pre-linearize all active lights ONCE per frame (instead of per-instance powf(1.8)!).
        fill_cached_pbr_lights(scene, &mut self.cached_lights);

        let fog_on = scene.lighting.fog_on && options.fog != FogMode::Off;
        let base_amb = Vec3::from(scene.lighting.dyn_ambient).max(Vec3::splat(0.14));
        let amb_lin = kotor_colour_to_linear(base_amb);
        let hemi_sky = amb_lin * Vec3::new(1.10, 1.12, 1.15);
        let hemi_ground = amb_lin * Vec3::new(0.58, 0.55, 0.52);

        let mut slot = 0u32;
        let mut lights_ns = 0u64;
        for inst_idx in 0..inst_count {
            let (in_camera, in_shadow) = self.frame_vis[inst_idx];
            if !in_camera && !in_shadow {
                continue;
            }
            let Some(gpu_inst) = self.instances.get(&inst_idx) else {
                continue;
            };
            let inst = &scene.instances[inst_idx];
            let top_idx = scene.top_instance(inst_idx);
            let item_flags = self.frame_item_flags[inst_idx];
            let is_skybox = (item_flags & ITEM_FLAG_IS_SKYBOX_BG) != 0;
            let is_hologram = !is_skybox
                && (scene.gob_flags.hologram(inst_idx) || scene.gob_flags.hologram(top_idx));
            let inst_affected_by_fog = if is_skybox {
                false
            } else if (item_flags & ITEM_FLAG_HAS_ITEM) != 0 {
                (item_flags & ITEM_FLAG_HAS_FOG_ITEM) != 0
            } else {
                inst.model.affected_by_fog
            };
            let inst_fog_on = fog_on && inst_affected_by_fog;
            let root_world = self.frame_root_world[inst_idx];
            let (gpu_lights, light_count) = if in_camera && !is_hologram && !is_skybox {
                let torso_center = root_world.w_axis.truncate() + Vec3::Z * 1.0;
                let t_lights = std::time::Instant::now();
                let res = collect_pbr_lights_cached(&self.cached_lights, torso_center);
                lights_ns += t_lights.elapsed().as_nanos() as u64;
                res
            } else {
                ([PbrLightGpu::zeroed(); MAX_PBR_LIGHTS], 0)
            };

            let tweak_factor = if !gpu_inst.resref.starts_with("pr_")
                && inst.placed.kind == crate::area::ObjectKind::Placeable
                && let Some(tweak) = inst.placed.tweak_colour
                && is_ambient_dimming_tweak(tweak)
            {
                Some(ambient_dimming_tweak_linear_factor(tweak))
            } else {
                None
            };
            let wounds = {
                let mut w = inst.trauma.wounds;
                if inst.trauma.is_head < 0.5
                    && let Some(sev) = inst.severed_limb.as_ref()
                    && let Some(ms) = inst.model_space.get(sev.stump_bone)
                {
                    let p = ms.w_axis.truncate();
                    w[0] = [p.x, p.y, p.z, -0.18];
                }
                w
            };
            let template_ptr = Arc::as_ptr(&gpu_inst.template) as usize;
            let is_nar = gpu_inst.resref.starts_with("pr_nar_");
            let gob_alpha = inst
                .gob
                .alpha
                .min(inst.gob.material.alpha)
                .min(scene.instances.get(top_idx).map_or(1.0, |t| t.gob.alpha.min(t.gob.material.alpha)))
                .clamp(0.0, 1.0);
            let gob_faded = gob_alpha < 0.99;
            let sight_time_ms = (scene.time.max(0.0) * 1000.0) as u32;
            let own_sight = scene.gob_flags.sight(inst_idx);
            let inst_sight = own_sight.or_else(|| {
                (inst.placed.kind == crate::area::ObjectKind::Creature)
                    .then(|| scene.gob_flags.sight(top_idx))
                    .flatten()
            });
            let (sight_highlight, sight_active) = match inst_sight.and_then(|s| s.pulsed_highlight(sight_time_ms)) {
                Some(col) => (col, true),
                None => ([0.0; 4], false),
            };
            let root_dist_mm = if is_hologram && has_camera_pos {
                let root_pos = scene
                    .instances
                    .get(top_idx)
                    .and_then(|t| t.world.first())
                    .map_or(root_world.w_axis.truncate(), |m| m.w_axis.truncate());
                (root_pos.distance(camera_pos).clamp(0.0, 1_000_000.0) * 1000.0) as u32
            } else {
                0
            };

            for (p_idx, prim) in gpu_inst.template.primitives.iter().enumerate() {
                if !prim.skinned && gpu_inst.state.node_is_hidden(prim.node_idx) {
                    continue;
                }
                let meta = gpu_inst
                    .template
                    .material_meta
                    .get(prim.material_idx)
                    .copied()
                    .unwrap_or(DEFAULT_MATERIAL_META);
                let is_blend = meta.alpha_mode == GlbAlphaMode::Blend || gob_faded;
                if !in_camera && (is_blend || is_hologram || is_skybox) {
                    continue;
                }
                let model_mat = if prim.skinned {
                    root_world
                } else {
                    root_world * gpu_inst.state.node_world(prim.node_idx)
                };
                let mut base_color = meta.base_color_factor;
                if let Some(tf) = tweak_factor {
                    base_color[0] *= tf[0];
                    base_color[1] *= tf[1];
                    base_color[2] *= tf[2];
                }
                if gob_faded {
                    base_color[3] *= gob_alpha;
                }
                let eff_alpha_cutoff = if meta.alpha_mode == GlbAlphaMode::Mask && gob_faded {
                    meta.alpha_cutoff * gob_alpha
                } else {
                    meta.alpha_cutoff
                };
                let uv_scroll_pulse = if is_nar && meta.uv_scroll_pulse == [0.0, 0.0, 0.0, 1.0] {
                    resolve_nar_uv_scroll_pulse(&gpu_inst.resref, meta.emissive_factor, meta.alpha_mode)
                } else {
                    meta.uv_scroll_pulse
                };
                let hemi_flags = pack_pbr_hemi_flags(
                    inst_fog_on,
                    meta.pulse_bit,
                    sight_active,
                    is_hologram,
                    is_skybox,
                );
                let uniform = PbrDrawUniform {
                    model: model_mat.to_cols_array_2d(),
                    base_color,
                    emissive_alpha: [
                        meta.emissive_factor[0],
                        meta.emissive_factor[1],
                        meta.emissive_factor[2],
                        eff_alpha_cutoff,
                    ],
                    pbr_params: [
                        meta.metallic_factor,
                        meta.roughness_factor,
                        meta.effective_normal_scale,
                        meta.effective_occlusion_strength,
                    ],
                    ambient_info: [amb_lin.x, amb_lin.y, amb_lin.z, light_count as f32],
                    hemi_sky: [hemi_sky.x, hemi_sky.y, hemi_sky.z, hemi_flags],
                    hemi_ground: [hemi_ground.x, hemi_ground.y, hemi_ground.z, meta.skin_sss],
                    lights: gpu_lights,
                    trauma: [
                        inst.trauma.blood,
                        inst.trauma.bruise,
                        inst.trauma.burn,
                        inst.trauma.is_head,
                    ],
                    wounds,
                    uv_scroll_pulse,
                    polar_snow: crate::weather::polar_snow::polar_snow_draw_params(
                        scene,
                        inst_idx,
                        inst.trauma.is_head > 0.5,
                    ),
                    sight_highlight,
                };
                let dst_off = slot as usize * PBR_DRAW_STRIDE as usize;
                self.uniform_bytes[dst_off..dst_off + size_of::<PbrDrawUniform>()]
                    .copy_from_slice(bytemuck::bytes_of(&uniform));
                let tris = (prim.index_count / 3) as usize;
                if is_skybox {
                    if in_camera {
                        self.skybox_draw_list.push(PendingPbrDraw {
                            instance_idx: inst_idx,
                            prim_idx: p_idx,
                            uniform_slot: slot,
                            template_ptr,
                            blend: is_blend,
                            alpha_mask: meta.alpha_mode == GlbAlphaMode::Mask,
                            double_sided: meta.double_sided,
                        });
                        stats.draws += 1;
                        stats.tris += tris;
                    }
                } else if is_hologram {
                    if in_camera {
                        self.hologram_draw_list.push(PendingHologramPbrDraw {
                            root_dist_mm,
                            root_instance: top_idx,
                            instance_idx: inst_idx,
                            prim_idx: p_idx,
                            uniform_slot: slot,
                            template_ptr,
                            skip_depth_prepass: meta.alpha_mode == GlbAlphaMode::Blend,
                            double_sided: meta.double_sided,
                        });
                        stats.draws += 1;
                        stats.tris += tris;
                    }
                } else {
                    let draw_rec = PendingPbrDraw {
                        instance_idx: inst_idx,
                        prim_idx: p_idx,
                        uniform_slot: slot,
                        template_ptr,
                        blend: is_blend,
                        alpha_mask: meta.alpha_mode == GlbAlphaMode::Mask,
                        double_sided: meta.double_sided,
                    };
                    if in_camera {
                        self.draw_list.push(draw_rec);
                        stats.draws += 1;
                        stats.tris += tris;
                    }
                    if in_shadow && !is_blend {
                        self.shadow_draw_list.push(draw_rec);
                        stats.shadow_draws += 1;
                        stats.shadow_tris += tris;
                    }
                }
                slot += 1;
            }
        }
        stats.lights_ms = lights_ns as f64 / 1e6;
        self.last_stats = stats;

        // Sort main draws by (blend, double_sided, template_ptr, prim_idx), Stage 0 skybox draws by
        // (blend, double_sided, template_ptr, prim_idx), hologram draws back-to-front grouped by
        // `root_instance` with `Blend` overlays (`skip_depth_prepass == true`) strictly AFTER
        // opaque/mask primitives under non-commutative `ONE, SRC_ALPHA`, and shadow draws by
        // (alpha_mask, template_ptr, prim_idx).
        self.draw_list.sort_unstable_by_key(|d| (d.blend, d.double_sided, d.template_ptr, d.prim_idx));
        self.skybox_draw_list.sort_unstable_by_key(|d| (d.blend, d.double_sided, d.template_ptr, d.prim_idx));
        self.hologram_draw_list.sort_unstable_by_key(|d| {
            (
                std::cmp::Reverse(d.root_dist_mm),
                d.root_instance,
                d.skip_depth_prepass,
                d.double_sided,
                d.template_ptr,
                d.prim_idx,
            )
        });
        self.shadow_draw_list.sort_unstable_by_key(|d| (d.alpha_mask, d.template_ptr, d.prim_idx));
        let upload_bytes = (slot as u64 * PBR_DRAW_STRIDE) as usize;
        if upload_bytes > 0 {
            queue.write_buffer(&self.draw_buffer, 0, &self.uniform_bytes[..upload_bytes]);
        }

        // Ensure every pipeline variant actually referenced by `self.draw_list` / `shadow_draw_list` is compiled.
        let mut need_sh_op = false;
        let mut need_sh_mk = false;
        let mut missing_any = false;
        for d in &self.draw_list {
            if !self.pbr_pipelines.contains_key(&(d.blend, d.double_sided)) {
                missing_any = true;
            }
        }
        for d in &self.shadow_draw_list {
            if d.alpha_mask {
                need_sh_mk = true;
                if self.shadow_mask.is_none() {
                    missing_any = true;
                }
            } else {
                need_sh_op = true;
                if self.shadow_opaque.is_none() {
                    missing_any = true;
                }
            }
        }
        if missing_any {
            let before = self.pbr_pipelines.len()
                + usize::from(self.shadow_opaque.is_some())
                + usize::from(self.shadow_mask.is_some());
            let keys: Vec<(bool, bool)> = self.draw_list.iter().map(|d| (d.blend, d.double_sided)).collect();
            self.ensure_pipelines(device, &keys, need_sh_op, need_sh_mk);
            let after = self.pbr_pipelines.len()
                + usize::from(self.shadow_opaque.is_some())
                + usize::from(self.shadow_mask.is_some());
            self.last_frame_pso_compiles = after.saturating_sub(before) as u16;
        }
        if !self.hologram_draw_list.is_empty() {
            let mut missing_holo_depth: Vec<bool> = Vec::new();
            let mut missing_holo_color: Vec<(bool, bool)> = Vec::new();
            for d in &self.hologram_draw_list {
                if !d.skip_depth_prepass
                    && !self.hologram_depth_pipelines.contains_key(&d.double_sided)
                    && !missing_holo_depth.contains(&d.double_sided)
                {
                    missing_holo_depth.push(d.double_sided);
                }
                for fs in [false, true] {
                    let key = (fs, d.double_sided);
                    if !self.hologram_color_pipelines.contains_key(&key)
                        && !missing_holo_color.contains(&key)
                    {
                        missing_holo_color.push(key);
                    }
                }
            }
            if !missing_holo_depth.is_empty() || !missing_holo_color.is_empty() {
                let before = self.hologram_depth_pipelines.len() + self.hologram_color_pipelines.len();
                self.ensure_hologram_pipelines(device, &missing_holo_depth, &missing_holo_color);
                let after = self.hologram_depth_pipelines.len() + self.hologram_color_pipelines.len();
                self.last_frame_pso_compiles = self
                    .last_frame_pso_compiles
                    .saturating_add(after.saturating_sub(before) as u16);
            }
        }
        if !self.skybox_draw_list.is_empty() {
            let mut missing_sky: Vec<bool> = Vec::new();
            for d in &self.skybox_draw_list {
                if !self.skybox_pipelines.contains_key(&d.double_sided) && !missing_sky.contains(&d.double_sided) {
                    missing_sky.push(d.double_sided);
                }
            }
            if !missing_sky.is_empty() {
                let before = self.skybox_pipelines.len();
                self.ensure_skybox_pipelines(device, &missing_sky);
                let after = self.skybox_pipelines.len();
                self.last_frame_pso_compiles = self
                    .last_frame_pso_compiles
                    .saturating_add(after.saturating_sub(before) as u16);
            }
        }
    }

    /// Binds `Gpu`'s `globals_buffer` and `tex_sampler` (without `sun_shadow_tex`) for Pass 0
    /// directional shadow depth rendering.
    pub fn bind_shadow_globals(
        &mut self,
        device: &wgpu::Device,
        globals_buffer: &wgpu::Buffer,
        tex_sampler: &wgpu::Sampler,
    ) {
        self.shadow_globals_group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("redeemed_pbr_shadow_globals"),
            layout: &self.shadow_globals_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: globals_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(tex_sampler) },
            ],
        }));
    }

    /// Casts Pass 0 directional sunlight shadows for all shadow-frustum-visible opaque & alpha-masked `.glb` primitives.
    pub fn draw_shadow<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        if self.shadow_draw_list.is_empty() {
            return;
        }
        let Some(shadow_globals) = &self.shadow_globals_group else {
            return;
        };
        pass.set_bind_group(0, shadow_globals, &[]);
        let mut last_mask: Option<bool> = None;
        let mut last_mat_ptr: usize = 0;
        let mut last_vb_ptr: usize = 0;
        let mut last_ib_ptr: usize = 0;
        for d in &self.shadow_draw_list {
            let Some(gpu_inst) = self.instances.get(&d.instance_idx) else {
                continue;
            };
            let prim = &gpu_inst.template.primitives[d.prim_idx];
            if prim.index_count == 0 {
                continue;
            }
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
            if last_mask != Some(d.alpha_mask) {
                let Some(pipe) = (if d.alpha_mask { self.shadow_mask.as_ref() } else { self.shadow_opaque.as_ref() }) else {
                    continue;
                };
                pass.set_pipeline(pipe);
                last_mask = Some(d.alpha_mask);
            }
            pass.set_bind_group(1, &self.draw_group, &[(d.uniform_slot as u64 * PBR_DRAW_STRIDE) as u32]);
            if d.alpha_mask {
                let mat_group = &gpu_inst.template.material_groups
                    [prim.material_idx.min(gpu_inst.template.material_groups.len() - 1)];
                let mat_ptr = mat_group as *const wgpu::BindGroup as usize;
                if mat_ptr != last_mat_ptr {
                    pass.set_bind_group(2, mat_group, &[]);
                    last_mat_ptr = mat_ptr;
                }
            }
            let vb_ptr = vb as *const wgpu::Buffer as usize;
            if vb_ptr != last_vb_ptr {
                pass.set_vertex_buffer(0, vb.slice(..));
                last_vb_ptr = vb_ptr;
            }
            let ib_ptr = &prim.index_buffer as *const wgpu::Buffer as usize;
            if ib_ptr != last_ib_ptr {
                pass.set_index_buffer(prim.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                last_ib_ptr = ib_ptr;
            }
            pass.draw_indexed(0..prim.index_count, 0, 0..1);
        }
    }

    /// Returns `true` when at least one Stage 0 PBR skybox primitive is staged this frame.
    #[inline]
    pub fn has_skybox_draws(&self) -> bool {
        !self.skybox_draw_list.is_empty()
    }

    /// Draws all staged Stage 0 PBR skybox domes (`depth_write_enabled = false`, unfogged,
    /// unshadowed) BEFORE Stage 1 rooms & cockpit glass (`003eboq::Plane06`).
    pub fn draw_skybox<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, globals_group: &'a wgpu::BindGroup) {
        if self.skybox_draw_list.is_empty() {
            return;
        }
        pass.set_bind_group(0, globals_group, &[]);
        let mut last_ds: Option<bool> = None;
        let mut last_mat_ptr: usize = 0;
        let mut last_vb_ptr: usize = 0;
        let mut last_ib_ptr: usize = 0;
        for d in &self.skybox_draw_list {
            let Some(gpu_inst) = self.instances.get(&d.instance_idx) else {
                continue;
            };
            let prim = &gpu_inst.template.primitives[d.prim_idx];
            if prim.index_count == 0 {
                continue;
            }
            if last_ds != Some(d.double_sided) {
                let Some(pipeline) = self.skybox_pipelines.get(&d.double_sided) else {
                    continue;
                };
                pass.set_pipeline(pipeline);
                last_ds = Some(d.double_sided);
            }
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
            let mat_ptr = mat_group as *const wgpu::BindGroup as usize;
            pass.set_bind_group(1, &self.draw_group, &[(d.uniform_slot as u64 * PBR_DRAW_STRIDE) as u32]);
            if mat_ptr != last_mat_ptr {
                pass.set_bind_group(2, mat_group, &[]);
                last_mat_ptr = mat_ptr;
            }
            let vb_ptr = vb as *const wgpu::Buffer as usize;
            if vb_ptr != last_vb_ptr {
                pass.set_vertex_buffer(0, vb.slice(..));
                last_vb_ptr = vb_ptr;
            }
            let ib_ptr = &prim.index_buffer as *const wgpu::Buffer as usize;
            if ib_ptr != last_ib_ptr {
                pass.set_index_buffer(prim.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                last_ib_ptr = ib_ptr;
            }
            pass.draw_indexed(0..prim.index_count, 0, 0..1);
        }
    }

    /// Draws all staged camera-visible Tier-3 PBR primitives inside `Gpu::render`'s main scene render pass.
    pub fn draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, globals_group: &'a wgpu::BindGroup) {
        if self.draw_list.is_empty() {
            return;
        }
        pass.set_bind_group(0, globals_group, &[]);
        let mut last_pipe_key: Option<(bool, bool)> = None;
        let mut last_mat_ptr: usize = 0;
        let mut last_vb_ptr: usize = 0;
        let mut last_ib_ptr: usize = 0;
        for d in &self.draw_list {
            let Some(gpu_inst) = self.instances.get(&d.instance_idx) else {
                continue;
            };
            let prim = &gpu_inst.template.primitives[d.prim_idx];
            if prim.index_count == 0 {
                continue;
            }
            let pipe_key = (d.blend, d.double_sided);
            if last_pipe_key != Some(pipe_key) {
                let Some(pipeline) = self.pbr_pipelines.get(&pipe_key) else {
                    continue;
                };
                pass.set_pipeline(pipeline);
                last_pipe_key = Some(pipe_key);
            }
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
            let mat_ptr = mat_group as *const wgpu::BindGroup as usize;
            pass.set_bind_group(1, &self.draw_group, &[(d.uniform_slot as u64 * PBR_DRAW_STRIDE) as u32]);
            if mat_ptr != last_mat_ptr {
                pass.set_bind_group(2, mat_group, &[]);
                last_mat_ptr = mat_ptr;
            }
            let vb_ptr = vb as *const wgpu::Buffer as usize;
            if vb_ptr != last_vb_ptr {
                pass.set_vertex_buffer(0, vb.slice(..));
                last_vb_ptr = vb_ptr;
            }
            let ib_ptr = &prim.index_buffer as *const wgpu::Buffer as usize;
            if ib_ptr != last_ib_ptr {
                pass.set_index_buffer(prim.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                last_ib_ptr = ib_ptr;
            }
            pass.draw_indexed(0..prim.index_count, 0, 0..1);
        }
    }

    /// Returns `true` when at least one camera-visible Hologram PBR primitive is staged this frame.
    #[inline]
    pub fn has_hologram_draws(&self) -> bool {
        !self.hologram_draw_list.is_empty()
    }

    /// Draws all staged camera-visible Hologram PBR instances in the post-opaque hologram slot:
    /// per hologram character root, Pass 1 writes depth-only (`ColorWrites::empty()`,
    /// `depth_write_enabled = true`, alpha-mask cutout preserved) so interior limbs/backfaces
    /// never double-blend, followed immediately by Pass 2 cyan scanline Fresnel blending
    /// (`ONE, SRC_ALPHA`, or `SRC_ALPHA, ONE` in Force Sight, `depth_write_enabled = false`).
    pub fn draw_holograms<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        globals_group: &'a wgpu::BindGroup,
        force_sight: bool,
    ) {
        if self.hologram_draw_list.is_empty() {
            return;
        }
        pass.set_bind_group(0, globals_group, &[]);
        let mut idx = 0usize;
        while idx < self.hologram_draw_list.len() {
            let root = self.hologram_draw_list[idx].root_instance;
            let mut end = idx + 1;
            while end < self.hologram_draw_list.len()
                && self.hologram_draw_list[end].root_instance == root
            {
                end += 1;
            }
            let slice = &self.hologram_draw_list[idx..end];

            // Pass 1: Depth-only pre-pass (`ColorWrites::empty()`, `depth_write_enabled = true`).
            let mut last_ds: Option<bool> = None;
            let mut last_mat_ptr: usize = 0;
            let mut last_vb_ptr: usize = 0;
            let mut last_ib_ptr: usize = 0;
            for d in slice {
                if d.skip_depth_prepass {
                    continue;
                }
                let Some(gpu_inst) = self.instances.get(&d.instance_idx) else {
                    continue;
                };
                let prim = &gpu_inst.template.primitives[d.prim_idx];
                if prim.index_count == 0 {
                    continue;
                }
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
                if last_ds != Some(d.double_sided) {
                    let Some(pipe) = self.hologram_depth_pipelines.get(&d.double_sided) else {
                        continue;
                    };
                    pass.set_pipeline(pipe);
                    last_ds = Some(d.double_sided);
                }
                let mat_group = &gpu_inst.template.material_groups
                    [prim.material_idx.min(gpu_inst.template.material_groups.len() - 1)];
                let mat_ptr = mat_group as *const wgpu::BindGroup as usize;
                pass.set_bind_group(
                    1,
                    &self.draw_group,
                    &[(d.uniform_slot as u64 * PBR_DRAW_STRIDE) as u32],
                );
                if mat_ptr != last_mat_ptr {
                    pass.set_bind_group(2, mat_group, &[]);
                    last_mat_ptr = mat_ptr;
                }
                let vb_ptr = vb as *const wgpu::Buffer as usize;
                if vb_ptr != last_vb_ptr {
                    pass.set_vertex_buffer(0, vb.slice(..));
                    last_vb_ptr = vb_ptr;
                }
                let ib_ptr = &prim.index_buffer as *const wgpu::Buffer as usize;
                if ib_ptr != last_ib_ptr {
                    pass.set_index_buffer(prim.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                    last_ib_ptr = ib_ptr;
                }
                pass.draw_indexed(0..prim.index_count, 0, 0..1);
            }

            // Pass 2: Cyan hologram color pass (`depth_write_enabled = false`, `LessEqual`).
            let mut last_color_ds: Option<bool> = None;
            last_mat_ptr = 0;
            last_vb_ptr = 0;
            last_ib_ptr = 0;
            for d in slice {
                let Some(gpu_inst) = self.instances.get(&d.instance_idx) else {
                    continue;
                };
                let prim = &gpu_inst.template.primitives[d.prim_idx];
                if prim.index_count == 0 {
                    continue;
                }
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
                if last_color_ds != Some(d.double_sided) {
                    let Some(pipe) = self.hologram_color_pipelines.get(&(force_sight, d.double_sided)) else {
                        continue;
                    };
                    pass.set_pipeline(pipe);
                    last_color_ds = Some(d.double_sided);
                }
                let mat_group = &gpu_inst.template.material_groups
                    [prim.material_idx.min(gpu_inst.template.material_groups.len() - 1)];
                let mat_ptr = mat_group as *const wgpu::BindGroup as usize;
                pass.set_bind_group(
                    1,
                    &self.draw_group,
                    &[(d.uniform_slot as u64 * PBR_DRAW_STRIDE) as u32],
                );
                if mat_ptr != last_mat_ptr {
                    pass.set_bind_group(2, mat_group, &[]);
                    last_mat_ptr = mat_ptr;
                }
                let vb_ptr = vb as *const wgpu::Buffer as usize;
                if vb_ptr != last_vb_ptr {
                    pass.set_vertex_buffer(0, vb.slice(..));
                    last_vb_ptr = vb_ptr;
                }
                let ib_ptr = &prim.index_buffer as *const wgpu::Buffer as usize;
                if ib_ptr != last_ib_ptr {
                    pass.set_index_buffer(prim.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                    last_ib_ptr = ib_ptr;
                }
                pass.draw_indexed(0..prim.index_count, 0, 0..1);
            }

            idx = end;
        }
    }

    fn upload_prepared_template(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        prepared: PreparedGlbUpload,
    ) -> GlbGpuTemplate {
        let PreparedGlbUpload { mut asset, images: prepared_images } = prepared;
        // Deduplicate every embedded PNG by `(w, h, mip_kind, 128-bit content hash)` across ALL
        // GLB templates (eliminating ~220 MB duplicate Telos VRAM + thrashing L2 texture cache!).
        let mut image_views: Vec<Arc<wgpu::TextureView>> = Vec::with_capacity(prepared_images.len());
        let mut image_vram_entries: Vec<(TextureContentKey, usize)> = Vec::with_capacity(prepared_images.len());
        let mut image_const_rgba: Vec<Option<[u8; 4]>> = Vec::with_capacity(prepared_images.len());
        for (idx, pimg) in prepared_images.iter().enumerate() {
            image_const_rgba.push(pimg.constant_rgba);
            image_vram_entries.push((pimg.key, pimg.vram_bytes));
            let view = if let Some(cached) = self.image_view_cache.get(&pimg.key) {
                Arc::clone(cached)
            } else {
                let fallback_mips;
                let mips: &[(u32, u32, Vec<u8>)] = if !pimg.mips.is_empty() {
                    &pimg.mips
                } else {
                    let img = &asset.images[idx];
                    fallback_mips = generate_mip_chain(img.width.max(1), img.height.max(1), &img.rgba, pimg.kind);
                    &fallback_mips
                };
                let uploaded = Arc::new(upload_precomputed_mips(
                    device,
                    queue,
                    &format!("pbr_{}_img{idx}", asset.name),
                    mips,
                ));
                self.image_view_cache.insert(pimg.key, Arc::clone(&uploaded));
                uploaded
            };
            image_views.push(view);
        }

        let make_mat_group = |mat: &GlbMaterial| -> wgpu::BindGroup {
            let pick = |img_idx: Option<usize>, fallback: &'static str| -> &wgpu::TextureView {
                img_idx
                    .and_then(|i| image_views.get(i))
                    .map(|v| &**v)
                    .unwrap_or(if fallback == "normal" { &*self.flat_normal_tex } else { &*self.white_tex })
            };
            // Follow glTF 2.0 spec strictly: when `occlusionTexture` is omitted, AO = 1.0 (white_tex).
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
        let mut material_meta: Vec<MaterialPrecomputed> = asset
            .materials
            .iter()
            .map(|mat| precompute_material_meta(mat, &image_const_rgba))
            .collect();
        if material_groups.is_empty() {
            let def = GlbMaterial::default();
            material_groups.push(make_mat_group(&def));
            material_meta.push(precompute_material_meta(&def, &image_const_rgba));
        }

        // Compute tight template rest AABB across all primitives (in template root space) BEFORE
        // releasing static CPU vertex buffers!
        let mut bounds_min = Vec3::splat(f32::MAX);
        let mut bounds_max = Vec3::splat(f32::MIN);
        let mut any_verts = false;
        let mut has_skinned = false;

        let primitives = asset
            .primitives
            .iter_mut()
            .map(|p| {
                let skinned = p.skin_idx.is_some()
                    && p.joints.len() == p.positions.len()
                    && p.weights.len() == p.positions.len();
                if skinned {
                    has_skinned = true;
                }
                let node_xf = if skinned {
                    Mat4::IDENTITY
                } else {
                    asset.rest_world.get(p.node_idx).copied().unwrap_or(Mat4::IDENTITY)
                };
                for &pos in &p.positions {
                    let wp = node_xf.transform_point3(pos);
                    bounds_min = bounds_min.min(wp);
                    bounds_max = bounds_max.max(wp);
                    any_verts = true;
                }
                let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("redeemed_pbr_ib"),
                    contents: bytemuck::cast_slice(&p.indices),
                    usage: wgpu::BufferUsages::INDEX,
                });
                let index_count = p.indices.len() as u32;
                let static_vertex_buffer = if !skinned {
                    let verts: Vec<PbrVertex> = (0..p.positions.len())
                        .map(|v| PbrVertex {
                            position: p.positions[v].to_array(),
                            normal: p.normals[v].to_array(),
                            tangent: p.tangents[v].to_array(),
                            uv0: p.uvs[v],
                        })
                        .collect();
                    // Drop static primitive CPU geometry arrays now that immutable GPU buffers hold them.
                    p.positions.clear();
                    p.positions.shrink_to_fit();
                    p.normals.clear();
                    p.normals.shrink_to_fit();
                    p.tangents.clear();
                    p.tangents.shrink_to_fit();
                    p.uvs.clear();
                    p.uvs.shrink_to_fit();
                    p.indices.clear();
                    p.indices.shrink_to_fit();
                    Some(device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("redeemed_pbr_static_vb"),
                        contents: bytemuck::cast_slice(&verts),
                        usage: wgpu::BufferUsages::VERTEX,
                    }))
                } else {
                    p.indices.clear();
                    p.indices.shrink_to_fit();
                    None
                };
                GlbPrimitiveGpu {
                    index_buffer,
                    index_count,
                    static_vertex_buffer,
                    material_idx: p.material_idx.unwrap_or(0),
                    skinned,
                    node_idx: p.node_idx,
                }
            })
            .collect();

        if !any_verts {
            bounds_min = Vec3::splat(-0.5);
            bounds_max = Vec3::splat(0.5);
        }
        // Release decoded CPU PNG RGBA buffers now that deduplicated mipmapped GPU textures are uploaded!
        asset.images.clear();
        asset.images.shrink_to_fit();

        GlbGpuTemplate {
            asset,
            material_groups,
            material_meta,
            primitives,
            bounds_min,
            bounds_max,
            has_skinned,
            image_vram_entries,
        }
    }
}

const DEFAULT_MATERIAL_META: MaterialPrecomputed = MaterialPrecomputed {
    base_color_factor: [1.0, 1.0, 1.0, 1.0],
    emissive_factor: [0.0, 0.0, 0.0],
    alpha_cutoff: -1.0,
    metallic_factor: 0.0,
    roughness_factor: 0.85,
    effective_normal_scale: 0.0,
    effective_occlusion_strength: 0.0,
    alpha_mode: GlbAlphaMode::Opaque,
    double_sided: false,
    skin_sss: 0.0,
    pulse_bit: 0,
    uv_scroll_pulse: [0.0, 0.0, 0.0, 1.0],
};

fn precompute_material_meta(mat: &GlbMaterial, const_rgba: &[Option<[u8; 4]>]) -> MaterialPrecomputed {
    let alpha_cutoff = match mat.alpha_mode {
        GlbAlphaMode::Mask => mat.alpha_cutoff,
        _ => -1.0,
    };
    let effective_normal_scale = match mat.normal_image {
        Some(idx) => {
            let is_flat = const_rgba.get(idx).copied().flatten().is_some_and(|px| {
                (127..=129).contains(&px[0]) && (127..=129).contains(&px[1]) && px[2] >= 250
            });
            if is_flat { 0.0 } else { mat.normal_scale }
        }
        None => 0.0,
    };
    let effective_occlusion_strength = match mat.occlusion_image {
        Some(idx) => {
            let is_white = const_rgba.get(idx).copied().flatten().is_some_and(|px| px[0] >= 254);
            if is_white { 0.0 } else { mat.occlusion_strength }
        }
        None => 0.0,
    };
    let skin_sss = material_skin_sss_weight(&mat.name);
    let mat_lower = mat.name.to_ascii_lowercase();
    let furnace_bit = if mat_lower.contains("furnace") || mat_lower.contains("magma") || mat_lower.contains("lava") {
        PBR_FLAG_FURNACE
    } else {
        0u32
    };
    let pulse_bit = furnace_bit | crate::weapon_overhaul::weapon_material_pulse_bit(&mat.name);
    MaterialPrecomputed {
        base_color_factor: mat.base_color_factor,
        emissive_factor: mat.emissive_factor,
        alpha_cutoff,
        metallic_factor: mat.metallic_factor,
        roughness_factor: mat.roughness_factor,
        effective_normal_scale,
        effective_occlusion_strength,
        alpha_mode: mat.alpha_mode,
        double_sided: mat.double_sided,
        skin_sss,
        pulse_bit,
        uv_scroll_pulse: mat.uv_scroll_pulse,
    }
}

#[inline]
fn resolve_nar_uv_scroll_pulse(resref_lower: &str, emissive_factor: [f32; 3], alpha_mode: GlbAlphaMode) -> [f32; 4] {
    let emissive_max = emissive_factor[0].max(emissive_factor[1]).max(emissive_factor[2]);
    if emissive_max <= 0.15 && alpha_mode != GlbAlphaMode::Blend {
        return [0.0, 0.0, 0.0, 1.0];
    }
    if resref_lower.starts_with("pr_nar_neon_marquee") || resref_lower.starts_with("pr_nar_bounty_kiosk") {
        [0.12, 0.0, 0.85, 1.40]
    } else if resref_lower.starts_with("pr_nar_neon_pillar")
        || resref_lower.starts_with("pr_nar_vent_stack")
        || resref_lower.starts_with("pr_nar_speeder")
    {
        [0.0, 0.0, 1.15, 1.30]
    } else {
        [0.0, 0.0, 0.0, 1.0]
    }
}

/// Returns `true` when `tweak` is a neutral or subtly-tinted room-ambient dimming tweak
/// (`max(r,g,b) - min(r,g,b) <= 0.18`), as Obsidian stamps on apartment beds (`0x6A6A6A`,
/// `0x888888`, `0x646464`), bay/TSF consoles, lockers, and force cages to match room lighting —
/// while excluding strong chromatic quest tints (bright red/green/purple).
#[inline]
pub(crate) fn is_ambient_dimming_tweak(tweak: [f32; 3]) -> bool {
    let cmax = tweak[0].max(tweak[1]).max(tweak[2]);
    let cmin = tweak[0].min(tweak[1]).min(tweak[2]);
    (cmax - cmin) <= 0.18
}

/// Converts a KOTOR II `UseTweakColor` value (`0.5` = `0x80` neutral offset in `tweak.rs`) into
/// a gentle linear albedo multiplier for PBR placeables so room-dimmed props match surrounding
/// room lighting without crushing to black or altering emissive channels.
#[inline]
fn ambient_dimming_tweak_linear_factor(tweak: [f32; 3]) -> [f32; 3] {
    tweak.map(|c| {
        let srgb_scale = (1.0 + (c - 0.5) * 1.15).clamp(0.58, 1.18);
        srgb_scale.powf(2.2)
    })
}

/// Enforces native R4 / Door / TweakColor isolation inside `RedeemedPbrGpu`:
/// Non-`pr_` (`env_models`) overrides NEVER apply to `Door`, `Creature`, `Item`, or
/// strong chromatic `use_tweak_color != 0` instances (`max - min > 0.18`), while neutral /
/// subtle room-ambient dimming tweaks (`<= 0.18`), explicit `pr_*` models, and explicit
/// `redeemed_anim.toml` hero/faction/swoop overrides (`ond_dip`, `sullustan`/`n_sullustan`,
/// `n_dolgrenh__n_tsfcmdr01`, faction armor textures/models, `plc_swpmon01`, `plc_pazaak`)
/// are strictly scoped to their exact kind & template/head/texture identity.
fn is_valid_override_for_instance(key: &str, inst: &crate::scene::Instance) -> bool {
    if key.starts_with("pr_") {
        return true;
    }
    if crate::weapon_overhaul::is_allowed_melee_weapon_key(key) {
        return crate::weapon_overhaul::is_valid_weapon_override_for_instance(key, inst);
    }
    let is_creature_root =
        inst.placed.kind == crate::area::ObjectKind::Creature && inst.attach.is_none();
    if key == "ond_dip" {
        return is_creature_root && inst.placed.template.trim().eq_ignore_ascii_case("ond_dip");
    }
    if key == "sullustan" || key == "n_sullustan" {
        return false;
    }
    if key == "n_dolgrenh__n_tsfcmdr01" {
        return is_creature_root
            && inst
                .placed
                .head
                .as_deref()
                .is_some_and(|h| h.trim().eq_ignore_ascii_case("n_dolgrenh"))
            && inst
                .placed
                .texture
                .as_deref()
                .is_some_and(|t| t.trim().eq_ignore_ascii_case("n_tsfcmdr01"));
    }
    if matches!(
        key,
        "n_tsfoff01"
            | "n_tsfoff_f01"
            | "n_tsfcmdr01"
            | "n_repsold01"
            | "n_czerkaoff01"
            | "n_sithsoldier01"
            | "n_mandalorian01"
            | "n_mandalorian02"
            | "n_mandalorian03"
            | "p_hk47_01"
            | "c_hk50"
            | "c_hk51"
    ) {
        return is_creature_root
            && inst
                .placed
                .texture
                .as_deref()
                .is_some_and(|t| t.trim().eq_ignore_ascii_case(key));
    }
    if key == "n_sithsoldier" {
        // Row 28 `Sith_Soldier_01` has blank `racetex` (uses model's own silver-chrome texture);
        // keep crimson (`n_sithsoldier02`) & gold (`n_sithsoldier03`) variants distinct!
        return is_creature_root
            && inst.placed.texture.as_deref().is_none_or(|t| {
                let low = t.trim();
                low.is_empty() || low.eq_ignore_ascii_case("n_sithsoldier01")
            });
    }
    if key == "n_ondsoldm1" {
        return is_creature_root;
    }
    if key == "plc_swpmon01" || key == "plc_pazaak" {
        return inst.placed.kind == crate::area::ObjectKind::Placeable;
    }
    !matches!(
        inst.placed.kind,
        crate::area::ObjectKind::Door | crate::area::ObjectKind::Creature | crate::area::ObjectKind::Item
    ) && inst.placed.tweak_colour.is_none_or(is_ambient_dimming_tweak)
}

/// Returns all ordered override lookup keys that `inst` may match in `RedeemedPbrGpu`, shared by
/// `Gpu::set_redeemed_models_for_scene`, `Gpu::sync_dynamic_redeemed_models`, and `matched_resref`.
///
/// For root instances (`inst.attach.is_none()`):
/// 1. `placed.template` (e.g. `ond_dip`, `sullustan`, `pr_106_boss`, `pr_ufc_sera`)
/// 2. `"{head}__{texture}"` for `Creature` (e.g. `n_dolgrenh__n_tsfcmdr01`)
/// 3. `placed.texture` for `Creature` (e.g. `n_tsfoff01`, `n_repsold01`, `n_mandalorian01`)
/// 4. `inst.model.name` & `inst.placed.model` (e.g. `n_sithsoldier`, `n_ondsoldm1`, `n_sullustan`, `plc_*`)
///
/// For attached child instances (`inst.attach.is_some()`, e.g. `headhook` heads or `rhand` weapons):
/// ONLY `inst.model.name` & `inst.placed.model` so body overrides never clone onto heads/weapons.
pub(crate) fn instance_override_candidate_keys(inst: &crate::scene::Instance) -> Vec<String> {
    let mut keys = Vec::with_capacity(5);
    let mut push_unique = |raw: &str| {
        let low = raw.trim().to_ascii_lowercase();
        if !low.is_empty() && !keys.contains(&low) {
            keys.push(low);
        }
    };
    if inst.attach.is_none() {
        push_unique(&inst.placed.template);
        if inst.placed.kind == crate::area::ObjectKind::Creature {
            let head_low = inst
                .placed
                .head
                .as_deref()
                .map(|s| s.trim().to_ascii_lowercase())
                .unwrap_or_default();
            let tex_low = inst
                .placed
                .texture
                .as_deref()
                .map(|s| s.trim().to_ascii_lowercase())
                .unwrap_or_default();
            if !head_low.is_empty() && !tex_low.is_empty() {
                push_unique(&format!("{head_low}__{tex_low}"));
            }
            if !tex_low.is_empty() {
                push_unique(&tex_low);
            }
        }
    }
    push_unique(&inst.model.name);
    push_unique(&inst.placed.model);
    keys
}

/// Priority-ordered `.glb` override resolver for a root `Instance`: checks
/// `placed.template` -> `"{head}__{texture}"` -> `placed.texture` -> `model.name` -> `placed.model`.
fn match_instance_override_resref<F: Fn(&str) -> bool>(
    inst: &crate::scene::Instance,
    has_key: F,
) -> Option<String> {
    for key in instance_override_candidate_keys(inst) {
        if has_key(&key) {
            return Some(key);
        }
    }
    None
}

/// Resolves `[scroll_u_per_sec, scroll_v_per_sec, pulse_hz, emissive_boost]` for a PBR
/// material, animating Nar Shaddaa `pr_nar_*` emissive/translucent signage when the GLB
/// omits explicit material `extras`.
#[cfg(test)]
fn resolve_pbr_uv_scroll_pulse(resref: &str, mat: &GlbMaterial) -> [f32; 4] {
    if mat.uv_scroll_pulse != [0.0, 0.0, 0.0, 1.0] {
        return mat.uv_scroll_pulse;
    }
    let key = resref.trim().to_ascii_lowercase();
    if !key.starts_with("pr_nar_") {
        return mat.uv_scroll_pulse;
    }
    resolve_nar_uv_scroll_pulse(&key, mat.emissive_factor, mat.alpha_mode)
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

/// Pre-linearizes active scene lights ONCE per frame into `out` (zero per-frame heap allocations).
fn fill_cached_pbr_lights(scene: &Scene, out: &mut Vec<CachedPbrLight>) {
    out.clear();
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
        let is_sun = light.radius > 500.0;
        let k = 9.0 / (2.0 * light.radius * light.radius);
        let priority_boost = if light.dynamic_type {
            1.40
        } else if is_sun {
            1.20
        } else {
            1.0
        };
        out.push(CachedPbrLight {
            position: light.position,
            col_lin,
            lum,
            k,
            is_sun,
            ambient_only: light.ambient_only,
            priority_boost,
        });
    }
}

/// Selects the top 6 live lights from pre-linearized `cached` for an instance at `center`.
fn collect_pbr_lights_cached(
    cached: &[CachedPbrLight],
    center: Vec3,
) -> ([PbrLightGpu; MAX_PBR_LIGHTS], usize) {
    let mut best: [(f32, PbrLightGpu); MAX_PBR_LIGHTS] = [(0.0, PbrLightGpu::zeroed()); MAX_PBR_LIGHTS];
    let mut count = 0usize;

    for light in cached {
        let d2 = (light.position - center).length_squared();
        let is_sun = light.is_sun || d2 > 1_000_000.0;
        let atten = if is_sun { 1.0 } else { 1.0 / (1.0 + light.k * d2) };
        if atten < 0.015 {
            continue;
        }
        let boost = if light.priority_boost > 1.0 {
            light.priority_boost
        } else if is_sun {
            1.20
        } else {
            1.0
        };
        let score = light.lum * atten * boost;
        let gpu_l = PbrLightGpu {
            position: [light.position.x, light.position.y, light.position.z, light.k],
            diffuse: if light.ambient_only {
                [0.0, 0.0, 0.0, 0.0]
            } else {
                [light.col_lin.x, light.col_lin.y, light.col_lin.z, if is_sun { 1.0 } else { 0.0 }]
            },
            ambient: if light.ambient_only {
                [light.col_lin.x, light.col_lin.y, light.col_lin.z, 0.0]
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

fn srgb_to_lin_lut() -> &'static [f32; 256] {
    static LUT: std::sync::OnceLock<[f32; 256]> = std::sync::OnceLock::new();
    LUT.get_or_init(|| std::array::from_fn(|i| (i as f32 / 255.0).powf(2.2)))
}

fn lin_to_srgb_lut() -> &'static [u8; 4096] {
    static LUT: std::sync::OnceLock<[u8; 4096]> = std::sync::OnceLock::new();
    LUT.get_or_init(|| {
        std::array::from_fn(|i| ((i as f32 / 4095.0).powf(1.0 / 2.2).clamp(0.0, 1.0) * 255.0).round() as u8)
    })
}

/// Generates a full mipmap chain (`mip 0 ..= floor(log2(max(w, h)))`) in the physically correct
/// signal space (linearized sRGB box filter for color via exact LUTs, renormalized unit vectors
/// for normal maps, linear box filter for ORM).
pub(crate) fn generate_mip_chain(
    width: u32,
    height: u32,
    rgba: &[u8],
    kind: TextureMipKind,
) -> Vec<(u32, u32, Vec<u8>)> {
    let mut w = width.max(1);
    let mut h = height.max(1);
    let max_levels = (32 - w.max(h).leading_zeros()) as usize;
    let mut levels = Vec::with_capacity(max_levels);
    let expected = (w as usize) * (h as usize) * 4;
    let first = if rgba.len() >= expected {
        rgba[..expected].to_vec()
    } else {
        let mut padded = vec![255u8; expected];
        padded[..rgba.len()].copy_from_slice(rgba);
        padded
    };
    levels.push((w, h, first));

    let to_lin = if kind == TextureMipKind::SrgbColor { Some(srgb_to_lin_lut()) } else { None };
    let to_srgb = if kind == TextureMipKind::SrgbColor { Some(lin_to_srgb_lut()) } else { None };

    while w > 1 || h > 1 {
        let cur = &levels.last().unwrap().2;
        let nw = (w / 2).max(1);
        let nh = (h / 2).max(1);
        let mut next = vec![0u8; (nw as usize) * (nh as usize) * 4];
        let wu = w as usize;
        let hu = h as usize;
        let nwu = nw as usize;

        for ny in 0..nh as usize {
            let sy0 = (ny * 2).min(hu - 1);
            let sy1 = (sy0 + 1).min(hu - 1);
            let row0 = sy0 * wu;
            let row1 = sy1 * wu;
            let dst_row = ny * nwu;

            match kind {
                TextureMipKind::SrgbColor => {
                    let tl = to_lin.unwrap();
                    let ts = to_srgb.unwrap();
                    for nx in 0..nwu {
                        let sx0 = (nx * 2).min(wu - 1);
                        let sx1 = (sx0 + 1).min(wu - 1);
                        let i00 = (row0 + sx0) * 4;
                        let i10 = (row0 + sx1) * 4;
                        let i01 = (row1 + sx0) * 4;
                        let i11 = (row1 + sx1) * 4;
                        let lr = (tl[cur[i00] as usize] + tl[cur[i10] as usize] + tl[cur[i01] as usize] + tl[cur[i11] as usize]) * 0.25;
                        let lg = (tl[cur[i00 + 1] as usize] + tl[cur[i10 + 1] as usize] + tl[cur[i01 + 1] as usize] + tl[cur[i11 + 1] as usize]) * 0.25;
                        let lb = (tl[cur[i00 + 2] as usize] + tl[cur[i10 + 2] as usize] + tl[cur[i01 + 2] as usize] + tl[cur[i11 + 2] as usize]) * 0.25;
                        let a = (cur[i00 + 3] as u32 + cur[i10 + 3] as u32 + cur[i01 + 3] as u32 + cur[i11 + 3] as u32 + 2) >> 2;
                        let dst = (dst_row + nx) * 4;
                        next[dst] = ts[(lr.clamp(0.0, 1.0) * 4095.0 + 0.5) as usize];
                        next[dst + 1] = ts[(lg.clamp(0.0, 1.0) * 4095.0 + 0.5) as usize];
                        next[dst + 2] = ts[(lb.clamp(0.0, 1.0) * 4095.0 + 0.5) as usize];
                        next[dst + 3] = a as u8;
                    }
                }
                TextureMipKind::LinearData => {
                    for nx in 0..nwu {
                        let sx0 = (nx * 2).min(wu - 1);
                        let sx1 = (sx0 + 1).min(wu - 1);
                        let i00 = (row0 + sx0) * 4;
                        let i10 = (row0 + sx1) * 4;
                        let i01 = (row1 + sx0) * 4;
                        let i11 = (row1 + sx1) * 4;
                        let dst = (dst_row + nx) * 4;
                        next[dst] = ((cur[i00] as u32 + cur[i10] as u32 + cur[i01] as u32 + cur[i11] as u32 + 2) >> 2) as u8;
                        next[dst + 1] = ((cur[i00 + 1] as u32 + cur[i10 + 1] as u32 + cur[i01 + 1] as u32 + cur[i11 + 1] as u32 + 2) >> 2) as u8;
                        next[dst + 2] = ((cur[i00 + 2] as u32 + cur[i10 + 2] as u32 + cur[i01 + 2] as u32 + cur[i11 + 2] as u32 + 2) >> 2) as u8;
                        next[dst + 3] = ((cur[i00 + 3] as u32 + cur[i10 + 3] as u32 + cur[i01 + 3] as u32 + cur[i11 + 3] as u32 + 2) >> 2) as u8;
                    }
                }
                TextureMipKind::TangentNormal => {
                    const INV_127_5: f32 = 1.0 / 127.5;
                    for nx in 0..nwu {
                        let sx0 = (nx * 2).min(wu - 1);
                        let sx1 = (sx0 + 1).min(wu - 1);
                        let idxs = [(row0 + sx0) * 4, (row0 + sx1) * 4, (row1 + sx0) * 4, (row1 + sx1) * 4];
                        let mut sum = Vec3::ZERO;
                        for i in idxs {
                            let v = Vec3::new(
                                cur[i] as f32 * INV_127_5 - 1.0,
                                cur[i + 1] as f32 * INV_127_5 - 1.0,
                                (cur[i + 2] as f32 * INV_127_5 - 1.0).max(0.05),
                            );
                            sum += v.normalize_or_zero();
                        }
                        let n = if sum.length_squared() > 1e-6 { sum.normalize() } else { Vec3::Z };
                        let dst = (dst_row + nx) * 4;
                        next[dst] = ((n.x * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                        next[dst + 1] = ((n.y * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                        next[dst + 2] = ((n.z * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                        next[dst + 3] = 255;
                    }
                }
            }
        }
        w = nw;
        h = nh;
        levels.push((w, h, next));
    }
    levels
}

struct PreparedImage {
    key: TextureContentKey,
    kind: TextureMipKind,
    mips: Vec<(u32, u32, Vec<u8>)>,
    constant_rgba: Option<[u8; 4]>,
    vram_bytes: usize,
}

struct PreparedGlbUpload {
    asset: GlbAsset,
    images: Vec<PreparedImage>,
}

/// Returns `Some([r, g, b, a])` when every 4-byte pixel in `rgba` is identical, enabling instant
/// `1x1` collapse before mip generation and GPU upload.
pub(crate) fn detect_constant_rgba(rgba: &[u8]) -> Option<[u8; 4]> {
    if rgba.len() < 4 || rgba.len() % 4 != 0 {
        return None;
    }
    let px0 = [rgba[0], rgba[1], rgba[2], rgba[3]];
    for px in rgba.chunks_exact(4).skip(1) {
        if px != px0 {
            return None;
        }
    }
    Some(px0)
}

/// Fast deterministic 128-bit content hash over `(width, height, mip_kind, rgba)` for zero-collision
/// cross-GLB GPU texture deduplication.
pub(crate) fn hash_texture_content(width: u32, height: u32, kind: TextureMipKind, rgba: &[u8]) -> TextureContentKey {
    let kind_tag: u8 = match kind {
        TextureMipKind::SrgbColor => 0,
        TextureMipKind::LinearData => 1,
        TextureMipKind::TangentNormal => 2,
    };
    let mut h1: u64 = 0xcbf2_9ce4_8422_2325 ^ (width as u64) ^ ((height as u64) << 32);
    let mut h2: u64 = 0x9e37_79b9_7f4a_7c15 ^ ((kind_tag as u64) << 56) ^ (rgba.len() as u64);
    let mut chunks = rgba.chunks_exact(8);
    for chunk in &mut chunks {
        let word = u64::from_le_bytes(chunk.try_into().unwrap());
        h1 ^= word;
        h1 = h1.wrapping_mul(0x1000_0000_01b3);
        h2 = h2.wrapping_add(word ^ 0x517c_c1b7_2722_0a95).rotate_left(27).wrapping_mul(0x94d0_49bb_1331_11eb);
    }
    for &b in chunks.remainder() {
        h1 ^= b as u64;
        h1 = h1.wrapping_mul(0x1000_0000_01b3);
        h2 = h2.wrapping_add(b as u64).rotate_left(13).wrapping_mul(0x94d0_49bb_1331_11eb);
    }
    (width, height, kind_tag, h1, h2)
}

/// Fast FNV-1a pose hash over an instance's current skeleton locals so stationary PBR skinned
/// characters (like `ond_dip` 16,479 verts!) skip CPU skinning & vertex-buffer upload completely.
#[inline]
fn compute_pbr_pose_hash(inst: &Instance) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mix = |h: &mut u64, v: u32| {
        *h ^= u64::from(v);
        *h = h.wrapping_mul(0x0100_0000_01b3);
    };
    let locals = if inst.skin_local.len() == inst.model.nodes.len() {
        &inst.skin_local
    } else {
        &inst.rest.local
    };
    for &(p, q) in locals {
        mix(&mut h, p.x.to_bits());
        mix(&mut h, p.y.to_bits());
        mix(&mut h, p.z.to_bits());
        mix(&mut h, q.x.to_bits());
        mix(&mut h, q.y.to_bits());
        mix(&mut h, q.z.to_bits());
        mix(&mut h, q.w.to_bits());
    }
    if let Some(sev) = inst.severed_limb.as_ref() {
        mix(&mut h, sev.stump_bone as u32 ^ 0xa5a5_5a5a);
    }
    h.max(1)
}

fn prepare_glb_upload(path: &Path) -> Result<PreparedGlbUpload, String> {
    prepare_glb_upload_with_known(path, &HashSet::new())
}

fn prepare_glb_upload_with_known(
    path: &Path,
    known_image_keys: &HashSet<TextureContentKey>,
) -> Result<PreparedGlbUpload, String> {
    let asset = GlbAsset::load(path)?;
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
    let images = asset
        .images
        .iter()
        .enumerate()
        .map(|(idx, img)| {
            let kind = image_kinds[idx];
            if let Some(px) = detect_constant_rgba(&img.rgba) {
                let key = hash_texture_content(1, 1, kind, &px);
                PreparedImage {
                    key,
                    kind,
                    mips: vec![(1, 1, px.to_vec())],
                    constant_rgba: Some(px),
                    vram_bytes: 4,
                }
            } else {
                let w = img.width.max(1);
                let h = img.height.max(1);
                let key = hash_texture_content(w, h, kind, &img.rgba);
                // If this exact texture content is already resident in `image_view_cache`, skip
                // CPU mip-chain generation completely!
                if known_image_keys.contains(&key) {
                    let vram_bytes = ((w as usize) * (h as usize) * 4 * 4) / 3;
                    PreparedImage { key, kind, mips: Vec::new(), constant_rgba: None, vram_bytes }
                } else {
                    let mips = generate_mip_chain(w, h, &img.rgba, kind);
                    let vram_bytes: usize =
                        mips.iter().map(|(mw, mh, _)| (*mw as usize) * (*mh as usize) * 4).sum();
                    PreparedImage { key, kind, mips, constant_rgba: None, vram_bytes }
                }
            }
        })
        .collect();
    Ok(PreparedGlbUpload { asset, images })
}

fn upload_precomputed_mips(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    mips: &[(u32, u32, Vec<u8>)],
) -> wgpu::TextureView {
    let (w0, h0) = mips.first().map_or((1, 1), |(w, h, _)| ((*w).max(1), (*h).max(1)));
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width: w0, height: h0, depth_or_array_layers: 1 },
        mip_level_count: mips.len().max(1) as u32,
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

fn upload_rgba_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> wgpu::TextureView {
    let mips = generate_mip_chain(width, height, rgba, TextureMipKind::LinearData);
    upload_precomputed_mips(device, queue, label, &mips)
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
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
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
                lid: None,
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
                lid: None,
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
                lid: None,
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
                lid: None,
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
                lid: None,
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

    #[test]
    fn env_model_guard_blocks_doors_creatures_items_and_tweak_colour_and_nar_signage_pulses() {
        let mut scene = crate::scene::Scene::blank();
        let ascii = "newmodel plc_crate\nbeginmodelgeom plc_crate\nnode dummy plc_crate\nparent NULL\nendnode\nendmodelgeom plc_crate\ndonemodel plc_crate\n";
        let model = Rc::new(tsl_formats::mdl::Model::parse_ascii(ascii.as_bytes()).expect("mdl"));

        let make_placed = |kind: crate::area::ObjectKind, tweak: Option<[f32; 3]>| crate::area::Placed {
            object: None,
            kind,
            model: "plc_crate".into(),
            position: [0.0; 3],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: tweak,
            animation: None,
            template: "plc_crate".into(),
            weapons: Vec::new(),
            client: None,
        };

        let i_plc = scene.add_instance_for_test(model.clone(), make_placed(crate::area::ObjectKind::Placeable, None), None, false);
        let i_tweak = scene.add_instance_for_test(model.clone(), make_placed(crate::area::ObjectKind::Placeable, Some([1.0, 0.2, 0.2])), None, false);
        let i_door = scene.add_instance_for_test(model.clone(), make_placed(crate::area::ObjectKind::Door, None), None, false);
        let i_creat = scene.add_instance_for_test(model.clone(), make_placed(crate::area::ObjectKind::Creature, None), None, false);
        let i_item = scene.add_instance_for_test(model, make_placed(crate::area::ObjectKind::Item, None), None, false);

        assert!(is_valid_override_for_instance("plc_crate", &scene.instances[i_plc]));
        assert!(!is_valid_override_for_instance("plc_crate", &scene.instances[i_tweak]));
        assert!(!is_valid_override_for_instance("plc_crate", &scene.instances[i_door]));
        assert!(!is_valid_override_for_instance("plc_crate", &scene.instances[i_creat]));
        assert!(!is_valid_override_for_instance("plc_crate", &scene.instances[i_item]));

        assert!(is_valid_override_for_instance("pr_nar_neon_marquee", &scene.instances[i_door]));
        assert!(is_valid_override_for_instance("pr_106_boss", &scene.instances[i_creat]));

        let mut neon_mat = GlbMaterial {
            emissive_factor: [0.8, 0.2, 0.9],
            ..Default::default()
        };
        assert_eq!(
            resolve_pbr_uv_scroll_pulse("pr_nar_neon_marquee", &neon_mat),
            [0.12, 0.0, 0.85, 1.40]
        );
        assert_eq!(
            resolve_pbr_uv_scroll_pulse("pr_nar_bounty_kiosk", &neon_mat),
            [0.12, 0.0, 0.85, 1.40]
        );
        assert_eq!(
            resolve_pbr_uv_scroll_pulse("pr_nar_neon_pillar", &neon_mat),
            [0.0, 0.0, 1.15, 1.30]
        );
        assert_eq!(
            resolve_pbr_uv_scroll_pulse("pr_nar_vent_stack", &neon_mat),
            [0.0, 0.0, 1.15, 1.30]
        );
        assert_eq!(
            resolve_pbr_uv_scroll_pulse("pr_nar_speeder", &neon_mat),
            [0.0, 0.0, 1.15, 1.30]
        );

        // Blend material with low emissive_factor still animates on pr_nar_*.
        neon_mat.emissive_factor = [0.0, 0.0, 0.0];
        neon_mat.alpha_mode = GlbAlphaMode::Blend;
        assert_eq!(
            resolve_pbr_uv_scroll_pulse("pr_nar_neon_marquee", &neon_mat),
            [0.12, 0.0, 0.85, 1.40]
        );

        // Opaque non-emissive frame stays static.
        neon_mat.alpha_mode = GlbAlphaMode::Opaque;
        assert_eq!(
            resolve_pbr_uv_scroll_pulse("pr_nar_neon_marquee", &neon_mat),
            [0.0, 0.0, 0.0, 1.0]
        );
    }

    #[test]
    fn load_overrides_deduplicates_aliases_and_filters_by_scene() {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let Ok(mut gpu) = pollster::block_on(crate::gpu::Gpu::new(&instance, None, 1)) else {
            return;
        };
        let glb_bytes = build_synthetic_tier3_glb(true);
        let tmp_a = std::env::temp_dir().join("tsl_render_test_dedup_a.glb");
        let tmp_b = std::env::temp_dir().join("tsl_render_test_dedup_b.glb");
        fs::write(&tmp_a, &glb_bytes).expect("write temp glb a");
        fs::write(&tmp_b, &glb_bytes).expect("write temp glb b");

        let globals_layout = gpu.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("test_globals_dedup"),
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
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
            ],
        });
        let mut pbr = RedeemedPbrGpu::new(&gpu.device, &gpu.queue, &globals_layout, 1);

        let mut overrides = HashMap::new();
        overrides.insert("plc_crate".to_string(), tmp_a.clone());
        overrides.insert("plc_plstcrat".to_string(), tmp_a.clone());
        overrides.insert("plc_chest".to_string(), tmp_a.clone());
        overrides.insert("plc_comppnl".to_string(), tmp_b.clone());

        pbr.load_overrides(&gpu.device, &gpu.queue, &overrides);
        assert_eq!(pbr.templates.len(), 4);
        assert_eq!(pbr.path_cache.len(), 2, "4 aliases across 2 files must parse/upload only 2 templates");
        assert!(
            Arc::ptr_eq(&pbr.templates["plc_crate"], &pbr.templates["plc_plstcrat"]),
            "alias keys pointing to same GLB must share one Arc<GlbGpuTemplate>"
        );
        assert!(
            Arc::ptr_eq(&pbr.templates["plc_crate"], &pbr.templates["plc_chest"]),
            "alias keys pointing to same GLB must share one Arc<GlbGpuTemplate>"
        );
        assert!(
            !Arc::ptr_eq(&pbr.templates["plc_crate"], &pbr.templates["plc_comppnl"]),
            "distinct GLB files must keep distinct templates"
        );

        // Filtered load mounts only needed keys and reuses cached template Arc.
        let mut needed = HashSet::new();
        needed.insert("plc_crate".to_string());
        pbr.load_overrides_filtered(&gpu.device, &gpu.queue, &overrides, Some(&needed));
        assert_eq!(pbr.templates.len(), 1);
        assert!(pbr.templates.contains_key("plc_crate"));

        // Gpu::set_redeemed_models_for_scene collects placed.template / placed.model / model.name.
        let mut scene = crate::scene::Scene::blank();
        let ascii = "newmodel plc_comppnl\nbeginmodelgeom plc_comppnl\nnode dummy plc_comppnl\nparent NULL\nendnode\nendmodelgeom plc_comppnl\ndonemodel plc_comppnl\n";
        let model = Rc::new(tsl_formats::mdl::Model::parse_ascii(ascii.as_bytes()).expect("mdl"));
        let placed = crate::area::Placed {
            object: None,
            kind: crate::area::ObjectKind::Placeable,
            model: "plc_comppnl".into(),
            position: [0.0; 3],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: "plc_comppnl".into(),
            weapons: Vec::new(),
            client: None,
        };
        scene.add_instance_for_test(model, placed, None, false);
        gpu.set_redeemed_models_for_scene(&overrides, &scene);

        // Runtime-spawned template override (e.g. `pr_dist_rift` spawned after `Scene::build`
        // carrying carrier model `plc_comppnl`) must lazily mount `pr_dist_rift` instead of
        // falling back to `plc_comppnl`!
        let mut overrides_with_rift = overrides.clone();
        overrides_with_rift.insert("pr_dist_rift".to_string(), tmp_a.clone());
        gpu.set_redeemed_models_for_scene(&overrides_with_rift, &scene);
        assert!(
            !gpu.redeemed_pbr.as_ref().unwrap().has_template("pr_dist_rift"),
            "startup filter must not eagerly mount unreferenced pr_dist_rift"
        );
        let rift_model = Rc::new(tsl_formats::mdl::Model::parse_ascii(ascii.as_bytes()).expect("mdl"));
        let rift_placed = crate::area::Placed {
            object: None,
            kind: crate::area::ObjectKind::Placeable,
            model: "plc_comppnl".into(),
            position: [2.0, 0.0, 0.0],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: "pr_dist_rift".into(),
            weapons: Vec::new(),
            client: None,
        };
        let rift_idx = scene.add_instance_for_test(rift_model, rift_placed, None, false);
        gpu.sync_dynamic_redeemed_models(&scene);
        assert!(
            gpu.redeemed_pbr.as_ref().unwrap().has_template("pr_dist_rift"),
            "runtime-spawned pr_dist_rift must be lazily mounted on first sync"
        );
        assert_eq!(
            gpu.redeemed_pbr.as_ref().unwrap().matched_resref(&scene, rift_idx).as_deref(),
            Some("pr_dist_rift"),
            "runtime-spawned pr_dist_rift must resolve to pr_dist_rift, NEVER carrier plc_comppnl"
        );

        let _ = fs::remove_file(&tmp_a);
        let _ = fs::remove_file(&tmp_b);
    }

    /// Builds a minimal container `.glb` containing a static `body` node and an articulated
    /// `pr_lid` node with hinge pivot at `(0.0, 0.3, 0.6)` and custom `extras`.
    fn build_synthetic_lid_container_glb(odyssey_z_up: bool) -> Vec<u8> {
        let mut bin: Vec<u8> = Vec::new();
        let mut push_bin = |data: &[u8]| -> (usize, usize) {
            pad4(&mut bin, 0);
            let off = bin.len();
            bin.extend_from_slice(data);
            (off, data.len())
        };
        // One triangle extending toward -Y front from the lid hinge origin (0, 0, 0).
        let positions: [[f32; 3]; 3] = if odyssey_z_up {
            [[-0.3, 0.0, 0.0], [0.3, 0.0, 0.0], [0.0, -0.6, 0.0]]
        } else {
            [[-0.3, 0.0, 0.0], [0.3, 0.0, 0.0], [0.0, 0.0, 0.6]]
        };
        let normals: [[f32; 3]; 3] = if odyssey_z_up {
            [[0.0, 0.0, 1.0]; 3]
        } else {
            [[0.0, 1.0, 0.0]; 3]
        };
        let uvs: [[f32; 2]; 3] = [[0.0, 0.0], [1.0, 0.0], [0.5, 1.0]];
        let indices: [u16; 3] = [0, 1, 2];

        let (bv_pos_off, bv_pos_len) = push_bin(bytemuck::cast_slice(&positions));
        let (bv_nrm_off, bv_nrm_len) = push_bin(bytemuck::cast_slice(&normals));
        let (bv_uv_off, bv_uv_len) = push_bin(bytemuck::cast_slice(&uvs));
        let (bv_idx_off, bv_idx_len) = push_bin(bytemuck::cast_slice(&indices));
        pad4(&mut bin, 0);

        let z_up_extra = if odyssey_z_up { r#", "extras": {"odyssey_z_up": true}"# } else { "" };
        let (lid_trans, lid_axis, lid_off) = if odyssey_z_up {
            ("[0.0, 0.3, 0.6]", "[1.0, 0.0, 0.0]", "[0.0, 0.0, 0.05]")
        } else {
            // Rx(-90 deg) equivalents in glTF Y-up: (x, y, z)_k2 -> (x, z, -y)_gltf
            ("[0.0, 0.6, -0.3]", "[1.0, 0.0, 0.0]", "[0.0, 0.05, 0.0]")
        };

        let json = format!(
            r#"{{
              "asset": {{"version": "2.0"{z_up_extra}}},
              "scene": 0,
              "scenes": [{{"nodes": [0, 1]}}],
              "nodes": [
                {{"name": "body", "mesh": 0}},
                {{
                  "name": "pr_lid",
                  "translation": {lid_trans},
                  "mesh": 0,
                  "extras": {{
                    "hinge_axis": {lid_axis},
                    "open_deg": -95.0,
                    "open_offset": {lid_off}
                  }}
                }}
              ],
              "meshes": [{{
                "name": "box_mesh",
                "primitives": [{{
                  "attributes": {{"POSITION": 0, "NORMAL": 1, "TEXCOORD_0": 2}},
                  "indices": 3
                }}]
              }}],
              "accessors": [
                {{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"}},
                {{"bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC3"}},
                {{"bufferView": 2, "componentType": 5126, "count": 3, "type": "VEC2"}},
                {{"bufferView": 3, "componentType": 5123, "count": 3, "type": "SCALAR"}}
              ],
              "bufferViews": [
                {{"buffer": 0, "byteOffset": {bv_pos_off}, "byteLength": {bv_pos_len}}},
                {{"buffer": 0, "byteOffset": {bv_nrm_off}, "byteLength": {bv_nrm_len}}},
                {{"buffer": 0, "byteOffset": {bv_uv_off}, "byteLength": {bv_uv_len}}},
                {{"buffer": 0, "byteOffset": {bv_idx_off}, "byteLength": {bv_idx_len}}}
              ],
              "buffers": [{{"byteLength": {bin_len}}}]
            }}"#,
            bin_len = bin.len()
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

    #[test]
    fn placeable_pr_lid_parses_extras_and_animates_open_close_and_fallback() {
        let asset_z = GlbAsset::from_bytes("pr_env_metal_crate", &build_synthetic_lid_container_glb(true))
            .expect("parse Z-up lid container");
        let asset_y = GlbAsset::from_bytes("pr_env_metal_crate_yup", &build_synthetic_lid_container_glb(false))
            .expect("parse Y-up lid container");

        assert!(asset_z.nodes[0].lid.is_none());
        let spec_z = asset_z.nodes[1].lid.expect("pr_lid spec parsed");
        let spec_y = asset_y.nodes[1].lid.expect("Y-up pr_lid spec parsed");
        assert!(spec_z.hinge_axis.distance(Vec3::X) < 1e-5);
        assert!((spec_z.open_deg + 95.0).abs() < 1e-4);
        assert!(spec_z.open_offset.distance(Vec3::new(0.0, 0.0, 0.05)) < 1e-5);
        assert!(spec_y.hinge_axis.distance(spec_z.hinge_axis) < 1e-4);
        assert!(spec_y.open_offset.distance(spec_z.open_offset) < 1e-4);

        let k2 = build_k2_stock_model();
        let k2_rest = tsl_anim::AnimPose::rest(&k2).world(&k2);
        let front_tip = Vec3::new(0.0, -0.6, 0.0);

        // 1. Closed -> Opening(0.5) -> Opening(1.0) -> Open -> Closing(0.5) -> Closing(0.0)
        let mut st = GlbInstanceState::new(&asset_z, &k2, &k2_rest);
        st.skin_from_model_space_with_lid(&asset_z, &k2_rest, Mat4::IDENTITY, 1.0 / 60.0, Some(PlaceableLidTarget::Closed));
        let p_closed = st.node_world(1).transform_point3(front_tip);
        assert!(p_closed.distance(Vec3::new(0.0, -0.3, 0.6)) < 1e-4, "closed front tip at rest: {p_closed:?}");

        st.skin_from_model_space_with_lid(&asset_z, &k2_rest, Mat4::IDENTITY, 1.0 / 60.0, Some(PlaceableLidTarget::Opening(0.5)));
        let p_mid = st.node_world(1).transform_point3(front_tip);
        assert!(p_mid.z > p_closed.z + 0.35, "half-open lid must swing UP (+Z): closed={p_closed:?} mid={p_mid:?}");

        st.skin_from_model_space_with_lid(&asset_z, &k2_rest, Mat4::IDENTITY, 1.0 / 60.0, Some(PlaceableLidTarget::Opening(1.0)));
        let p_open = st.node_world(1).transform_point3(front_tip);
        assert!(p_open.z > 1.20, "fully open (-95 deg around +X + 0.05m lift) must raise tip near z=1.248: {p_open:?}");
        assert!(p_open.y > 0.30, "past 90 deg lid must clear slightly behind hinge y=0.30: {p_open:?}");

        st.skin_from_model_space_with_lid(&asset_z, &k2_rest, Mat4::IDENTITY, 1.0 / 60.0, Some(PlaceableLidTarget::Closing(0.0)));
        let p_reclosed = st.node_world(1).transform_point3(front_tip);
        assert!(p_reclosed.distance(p_closed) < 1e-4, "re-closed lid must return cleanly to rest");

        // 2. Spawning directly in Open state snaps open immediately on frame 1 (already-looted save).
        let mut st_open = GlbInstanceState::new(&asset_z, &k2, &k2_rest);
        st_open.skin_from_model_space_with_lid(&asset_z, &k2_rest, Mat4::IDENTITY, 0.0, Some(PlaceableLidTarget::Open));
        let p_snap = st_open.node_world(1).transform_point3(front_tip);
        assert!(p_snap.distance(p_open) < 1e-4, "already-open container must snap open on frame 1");

        // 3. Container without vanilla close2open (e.g. plc_bag02) jumping Closed -> Open slews smoothly via dt!
        let mut st_bag = GlbInstanceState::new(&asset_z, &k2, &k2_rest);
        st_bag.skin_from_model_space_with_lid(&asset_z, &k2_rest, Mat4::IDENTITY, 0.016, Some(PlaceableLidTarget::Closed));
        st_bag.skin_from_model_space_with_lid(&asset_z, &k2_rest, Mat4::IDENTITY, 0.225, Some(PlaceableLidTarget::Open));
        let p_slew_mid = st_bag.node_world(1).transform_point3(front_tip);
        assert!(p_slew_mid.z > p_closed.z + 0.35 && p_slew_mid.z < p_open.z - 0.10, "plc_bag02 jump must slew smoothly: {p_slew_mid:?}");
        st_bag.skin_from_model_space_with_lid(&asset_z, &k2_rest, Mat4::IDENTITY, 0.30, Some(PlaceableLidTarget::Open));
        let p_slew_end = st_bag.node_world(1).transform_point3(front_tip);
        assert!(p_slew_end.distance(p_open) < 1e-4, "plc_bag02 slew must reach full open");
    }

    #[test]
    fn placeable_pr_lid_rot_z_and_pr_panel_z_retract_around_local_z_axis() {
        // Default naming convention (`pr_lid_rot_z` & `pr_panel_z`) rotates +100 deg around local +Z
        // without needing extras, while still honoring explicit `open_deg` / `hinge_axis` extras.
        let spec_rot_z = parse_node_lid_spec("pr_lid_rot_z", None, true, Quat::IDENTITY)
            .expect("pr_lid_rot_z recognized");
        assert!(spec_rot_z.hinge_axis.distance(Vec3::Z) < 1e-5);
        assert!((spec_rot_z.open_deg - 100.0).abs() < 1e-4);
        assert!(spec_rot_z.open_offset.length() < 1e-5);

        let spec_panel_z = parse_node_lid_spec("pr_panel_z", None, false, Quat::from_rotation_x(std::f32::consts::FRAC_PI_2))
            .expect("pr_panel_z recognized even for Y-up GLB");
        assert!(spec_panel_z.hinge_axis.distance(Vec3::Z) < 1e-5);
        assert!((spec_panel_z.open_deg - 100.0).abs() < 1e-4);

        let custom_extras = JsonParser::parse(r#"{"open_deg": -102.0}"#).unwrap();
        let spec_custom = parse_node_lid_spec("pr_lid_rot_z", Some(&custom_extras), true, Quat::IDENTITY)
            .expect("pr_lid_rot_z with custom open_deg");
        assert!(spec_custom.hinge_axis.distance(Vec3::Z) < 1e-5);
        assert!((spec_custom.open_deg + 102.0).abs() < 1e-4);

        // Verify live Z-axis quarter-panel retraction keeps radius & Z constant while sweeping 100 deg!
        let nodes = vec![
            GlbNode {
                name: "body".into(),
                parent: None,
                children: vec![],
                rest_pos: Vec3::ZERO,
                rest_rot: Quat::IDENTITY,
                rest_scale: Vec3::ONE,
                mesh: None,
                skin: None,
                lid: None,
            },
            GlbNode {
                name: "pr_lid_rot_z".into(),
                parent: None,
                children: vec![],
                rest_pos: Vec3::new(0.0, 0.0, 0.45),
                rest_rot: Quat::IDENTITY,
                rest_scale: Vec3::ONE,
                mesh: None,
                skin: None,
                lid: Some(spec_rot_z),
            },
        ];
        let walk_order = vec![0, 1];
        let (rest_world, rest_world_rot) = compute_rest_world(&nodes, &walk_order);
        let skel_model = build_skeleton_model("pr_env_plasteel_cyl", &nodes);
        let asset = GlbAsset {
            name: "pr_env_plasteel_cyl".into(),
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
        let k2_rest = tsl_anim::AnimPose::rest(&k2).world(&k2);
        let mut st = GlbInstanceState::new(&asset, &k2, &k2_rest);
        // Point on the front (-Y) curved quarter-panel at radius 0.34m:
        let panel_pt = Vec3::new(0.0, -0.34, 0.0);

        st.skin_from_model_space_with_lid(&asset, &k2_rest, Mat4::IDENTITY, 0.016, Some(PlaceableLidTarget::Closed));
        let p0 = st.node_world(1).transform_point3(panel_pt);
        assert!(p0.distance(Vec3::new(0.0, -0.34, 0.45)) < 1e-4);

        st.skin_from_model_space_with_lid(&asset, &k2_rest, Mat4::IDENTITY, 0.016, Some(PlaceableLidTarget::Opening(1.0)));
        let p1 = st.node_world(1).transform_point3(panel_pt);
        let rad = 100.0_f32.to_radians();
        let expected = Vec3::new(0.34 * rad.sin(), -0.34 * rad.cos(), 0.45);
        assert!(
            p1.distance(expected) < 1e-4,
            "100 deg Z-retraction must stay at constant radius & Z=0.45: got {p1:?}, expected {expected:?}"
        );

        st.skin_from_model_space_with_lid(&asset, &k2_rest, Mat4::IDENTITY, 0.016, Some(PlaceableLidTarget::Closing(0.0)));
        let p2 = st.node_world(1).transform_point3(panel_pt);
        assert!(p2.distance(p0) < 1e-4, "closing must retract panel smoothly back to front bay");
    }

    #[test]
    fn placeable_pr_lid_open_scale_retracts_force_cage_and_hides_at_zero() {
        let extras = JsonParser::parse(r#"{"pr_lid": true, "open_scale": [1.0, 1.0, 0.0]}"#).unwrap();
        let spec = parse_node_lid_spec("pr_lid", Some(&extras), true, Quat::IDENTITY)
            .expect("open_scale pr_lid parsed");
        assert!((spec.open_deg).abs() < 1e-5, "pure open_scale must default open_deg to 0.0 (no tilt)");
        assert_eq!(spec.open_scale, Some(Vec3::new(1.0, 1.0, 0.0)));

        let nodes = vec![
            GlbNode {
                name: "chassis".into(),
                parent: None,
                children: vec![],
                rest_pos: Vec3::ZERO,
                rest_rot: Quat::IDENTITY,
                rest_scale: Vec3::ONE,
                mesh: None,
                skin: None,
                lid: None,
            },
            GlbNode {
                name: "pr_lid".into(),
                parent: None,
                children: vec![],
                rest_pos: Vec3::new(0.0, 0.0, 0.12),
                rest_rot: Quat::IDENTITY,
                rest_scale: Vec3::ONE,
                mesh: None,
                skin: None,
                lid: Some(spec),
            },
        ];
        let walk_order = vec![0, 1];
        let (rest_world, rest_world_rot) = compute_rest_world(&nodes, &walk_order);
        let skel_model = build_skeleton_model("pr_tel_force_cage", &nodes);
        let asset = GlbAsset {
            name: "pr_tel_force_cage".into(),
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
        let k2_rest = tsl_anim::AnimPose::rest(&k2).world(&k2);
        let mut st = GlbInstanceState::new(&asset, &k2, &k2_rest);
        let top_pt = Vec3::new(0.0, 0.0, 2.5);

        // Closed (active force cage): full height, visible.
        st.skin_from_model_space_with_lid(&asset, &k2_rest, Mat4::IDENTITY, 0.016, Some(PlaceableLidTarget::Closed));
        assert!(!st.node_is_hidden(1));
        assert!(st.node_world(1).transform_point3(top_pt).distance(Vec3::new(0.0, 0.0, 2.62)) < 1e-4);

        // Half-retracted (close2open 50%): smoothstep(0.5) = 0.5 -> half height, zero tilt, still visible.
        st.skin_from_model_space_with_lid(&asset, &k2_rest, Mat4::IDENTITY, 0.016, Some(PlaceableLidTarget::Opening(0.5)));
        assert!(!st.node_is_hidden(1));
        assert!(st.node_world(1).transform_point3(top_pt).distance(Vec3::new(0.0, 0.0, 1.37)) < 1e-4);

        // Fully open (deactivated/empty cell): Z-scale = 0 -> hidden cleanly (no Z-fighting or NaN normals).
        st.skin_from_model_space_with_lid(&asset, &k2_rest, Mat4::IDENTITY, 0.016, Some(PlaceableLidTarget::Opening(1.0)));
        assert!(st.node_is_hidden(1), "collapsed open_scale=[1,1,0] force cage field must hide cleanly");
        assert!(st.node_world(1).transform_point3(top_pt).distance(Vec3::new(0.0, 0.0, 0.12)) < 1e-4);
    }

    #[test]
    fn ambient_dimming_tweak_allows_neutral_and_subtle_tint_and_blocks_chromatic() {
        let mut scene = crate::scene::Scene::blank();
        let model = Rc::new(build_k2_stock_model());
        let make_inst = |scene: &mut crate::scene::Scene, kind: crate::area::ObjectKind, tweak: Option<[f32; 3]>| -> usize {
            let placed = crate::area::Placed {
                kind,
                object: None,
                model: "plc_bed1".into(),
                position: [0.0; 3],
                facing: 0.0,
                head: None,
                head_texture: None,
                texture: None,
                tweak_colour: tweak,
                animation: None,
                template: "plc_bed1".into(),
                weapons: Vec::new(),
                client: None,
            };
            scene.add_instance_for_test(model.clone(), placed, None, false)
        };

        // 1. Neutral-gray room dimming (0x6A6A6A Exile beds, 0x888888, 0x646464) -> ALLOWED.
        let dim_bed = make_inst(&mut scene, crate::area::ObjectKind::Placeable, Some([0.416, 0.416, 0.416]));
        assert!(is_valid_override_for_instance("plc_bed1", &scene.instances[dim_bed]));
        let tf = ambient_dimming_tweak_linear_factor([0.416, 0.416, 0.416]);
        assert!(tf[0] > 0.72 && tf[0] < 0.88, "0x6A6A6A must gently dim (~0.80 linear), got {tf:?}");

        let bright_bed = make_inst(&mut scene, crate::area::ObjectKind::Placeable, Some([0.533, 0.533, 0.533]));
        assert!(is_valid_override_for_instance("plc_bed1", &scene.instances[bright_bed]));
        let tf_hi = ambient_dimming_tweak_linear_factor([0.533, 0.533, 0.533]);
        assert!(tf_hi[0] > 1.02 && tf_hi[0] < 1.15, "0x888888 must subtly lift (~1.09 linear), got {tf_hi:?}");

        // 2. Subtle room-ambient tint (delta 0.14 <= 0.18, e.g. TSF Comm Console / 7th Force Cage) -> ALLOWED.
        let subtle = make_inst(&mut scene, crate::area::ObjectKind::Placeable, Some([0.48, 0.50, 0.62]));
        assert!(is_valid_override_for_instance("plc_commpanel", &scene.instances[subtle]));

        // 3. Strong chromatic quest tints (delta > 0.18) -> STRICTLY BLOCKED on env_models keys.
        let red = make_inst(&mut scene, crate::area::ObjectKind::Placeable, Some([1.0, 0.1, 0.1]));
        let green = make_inst(&mut scene, crate::area::ObjectKind::Placeable, Some([0.2, 0.9, 0.2]));
        let purple = make_inst(&mut scene, crate::area::ObjectKind::Placeable, Some([0.8, 0.2, 0.9]));
        assert!(!is_valid_override_for_instance("plc_bed1", &scene.instances[red]));
        assert!(!is_valid_override_for_instance("plc_bed1", &scene.instances[green]));
        assert!(!is_valid_override_for_instance("plc_bed1", &scene.instances[purple]));
        // Explicit `pr_*` hero keys remain allowed even with chromatic tweaks.
        assert!(is_valid_override_for_instance("pr_dist_rift", &scene.instances[purple]));

        // 4. Doors / Creatures / Items remain strictly blocked for env_models keys.
        let door = make_inst(&mut scene, crate::area::ObjectKind::Door, None);
        let creature = make_inst(&mut scene, crate::area::ObjectKind::Creature, None);
        let item = make_inst(&mut scene, crate::area::ObjectKind::Item, None);
        assert!(!is_valid_override_for_instance("plc_bed1", &scene.instances[door]));
        assert!(!is_valid_override_for_instance("plc_bed1", &scene.instances[creature]));
        assert!(!is_valid_override_for_instance("plc_bed1", &scene.instances[item]));
    }

    #[test]
    fn ond_dip_hero_creature_override_scopes_strictly_to_template_not_carrier_commoners() {
        let mut scene = crate::scene::Scene::blank();
        let model = Rc::new(build_k2_stock_model());
        let make_npc = |scene: &mut crate::scene::Scene, kind: crate::area::ObjectKind, template: &str, model_name: &str| -> usize {
            let placed = crate::area::Placed {
                kind,
                object: None,
                model: model_name.into(),
                position: [0.0; 3],
                facing: 0.0,
                head: Some("p_maleh042".into()),
                head_texture: None,
                texture: None,
                tweak_colour: None,
                animation: None,
                template: template.into(),
                weapons: Vec::new(),
                client: None,
            };
            scene.add_instance_for_test(model.clone(), placed, None, false)
        };

        let has_key = |k: &str| k == "ond_dip";

        // 1. Named hero NPC `ond_dip` (carrier `n_ondcomm1`) matches strictly by `placed.template`.
        let envoy = make_npc(&mut scene, crate::area::ObjectKind::Creature, "ond_dip", "n_ondcomm1");
        let matched = match_override_resref(
            &scene.instances[envoy].placed.template,
            "n_ondcomm1",
            &scene.instances[envoy].placed.model,
            has_key,
        );
        assert_eq!(matched.as_deref(), Some("ond_dip"));
        assert!(is_valid_override_for_instance("ond_dip", &scene.instances[envoy]));

        // 2. Generic Onderon commoner sharing carrier `n_ondcomm1` NEVER matches or passes!
        let commoner = make_npc(&mut scene, crate::area::ObjectKind::Creature, "n_ondcomm1", "n_ondcomm1");
        let m_common = match_override_resref(
            &scene.instances[commoner].placed.template,
            "n_ondcomm1",
            &scene.instances[commoner].placed.model,
            has_key,
        );
        assert_eq!(m_common, None);
        assert!(!is_valid_override_for_instance("ond_dip", &scene.instances[commoner]));

        // 3. Attached headhook child (passed empty template by `matched_resref`) never clones the body.
        let m_head = match_override_resref("", "p_maleh042", "p_maleh042", has_key);
        assert_eq!(m_head, None);

        // 4. Non-Creature objects are strictly rejected even if template matches.
        let plc = make_npc(&mut scene, crate::area::ObjectKind::Placeable, "ond_dip", "plc_invis");
        assert!(!is_valid_override_for_instance("ond_dip", &scene.instances[plc]));

        // 5. Sullustans (`sullustan` / `n_sullustan`) were reverted to authentic vanilla KOTOR II
        //    alien models (`#346`) and must NEVER be overridden by PBR `.glb` replacements.
        let tel_sul = make_npc(&mut scene, crate::area::ObjectKind::Creature, "sullustan", "n_sullustan");
        let nien_ra = make_npc(&mut scene, crate::area::ObjectKind::Creature, "", "n_sullustan");
        assert!(!is_valid_override_for_instance("sullustan", &scene.instances[tel_sul]));
        assert!(!is_valid_override_for_instance("n_sullustan", &scene.instances[nien_ra]));
        assert!(!is_valid_override_for_instance("n_sullustan", &scene.instances[plc]));
        let sul_door = make_npc(&mut scene, crate::area::ObjectKind::Door, "n_sullustan", "n_sullustan");
        let sul_item = make_npc(&mut scene, crate::area::ObjectKind::Item, "n_sullustan", "n_sullustan");
        assert!(!is_valid_override_for_instance("n_sullustan", &scene.instances[sul_door]));
        assert!(!is_valid_override_for_instance("n_sullustan", &scene.instances[sul_item]));

        // 6. Swoop monitor (`plc_swpmon01`) applies strictly to Placeables (never Creatures/Doors/Items),
        //    and `pr_pit_*` swoop-pit prop templates remain allowed via `pr_` prefix.
        let mon_plc = make_npc(&mut scene, crate::area::ObjectKind::Placeable, "plc_swpmon01", "plc_swpmon01");
        let mon_cr = make_npc(&mut scene, crate::area::ObjectKind::Creature, "plc_swpmon01", "plc_swpmon01");
        assert!(is_valid_override_for_instance("plc_swpmon01", &scene.instances[mon_plc]));
        assert!(!is_valid_override_for_instance("plc_swpmon01", &scene.instances[mon_cr]));
        assert!(!is_valid_override_for_instance("plc_swpmon01", &scene.instances[sul_door]));
        assert!(!is_valid_override_for_instance("plc_swpmon01", &scene.instances[sul_item]));
        assert!(is_valid_override_for_instance("plc_pazaak", &scene.instances[mon_plc]));
        assert!(!is_valid_override_for_instance("plc_pazaak", &scene.instances[mon_cr]));
        assert!(!is_valid_override_for_instance("plc_pazaak", &scene.instances[sul_door]));
        assert!(!is_valid_override_for_instance("plc_pazaak", &scene.instances[sul_item]));
        assert!(is_valid_override_for_instance("pr_pit_comp", &scene.instances[mon_plc]));
        assert!(is_valid_override_for_instance("pr_pit_mon", &scene.instances[mon_plc]));
    }

    #[test]
    fn round8_hero_uniform_head_texture_scoping_and_headhook_preservation() {
        let mut scene = crate::scene::Scene::blank();
        let make_body_mdl = |name: &str| -> Rc<Model> {
            let mut m = build_k2_stock_model();
            m.name = name.into();
            Rc::new(m)
        };
        let add_char = |scene: &mut crate::scene::Scene,
                        kind: crate::area::ObjectKind,
                        template: &str,
                        model_name: &str,
                        head: Option<&str>,
                        texture: Option<&str>,
                        attach: Option<(usize, usize)>|
         -> usize {
            let placed = crate::area::Placed {
                kind,
                object: None,
                model: model_name.into(),
                position: [0.0; 3],
                facing: 0.0,
                head: head.map(str::to_string),
                head_texture: None,
                texture: texture.map(str::to_string),
                tweak_colour: None,
                animation: None,
                template: template.into(),
                weapons: Vec::new(),
                client: None,
            };
            scene.add_instance_for_test(make_body_mdl(model_name), placed, attach, false)
        };

        let catalog = [
            "n_dolgrenh__n_tsfcmdr01",
            "n_tsfcmdr01",
            "n_tsfoff01",
            "n_tsfoff_f01",
            "n_repsold01",
            "n_czerkaoff01",
            "n_sithsoldier",
            "n_sithsoldier01",
            "n_mandalorian01",
            "n_mandalorian02",
            "n_mandalorian03",
            "n_ondsoldm1",
        ];
        let has_key = |k: &str| catalog.contains(&k);

        // 1. Lt. Dol Grenn (`N_RepOff` + head `N_DolGrenH` + tex `N_TSFCmdr01`) -> strictly `n_dolgrenh__n_tsfcmdr01`!
        let grenn = add_char(
            &mut scene,
            crate::area::ObjectKind::Creature,
            "lt_grenn",
            "N_RepOff",
            Some("N_DolGrenH"),
            Some("N_TSFCmdr01"),
            None,
        );
        let k_grenn = match_instance_override_resref(&scene.instances[grenn], has_key);
        assert_eq!(k_grenn.as_deref(), Some("n_dolgrenh__n_tsfcmdr01"));
        assert!(is_valid_override_for_instance("n_dolgrenh__n_tsfcmdr01", &scene.instances[grenn]));

        // Attached `N_DolGrenH` head on `headhook` (inherits parent template in Scene::add_object)
        // AND attached blaster on `rhand` NEVER match the body override!
        let grenn_head = add_char(
            &mut scene,
            crate::area::ObjectKind::Creature,
            "lt_grenn",
            "N_DolGrenH",
            None,
            None,
            Some((grenn, 0)),
        );
        let grenn_gun = add_char(
            &mut scene,
            crate::area::ObjectKind::Item,
            "lt_grenn",
            "w_blstrpstl_001",
            None,
            None,
            Some((grenn, 0)),
        );
        assert_eq!(match_instance_override_resref(&scene.instances[grenn_head], has_key), None);
        assert_eq!(match_instance_override_resref(&scene.instances[grenn_gun], has_key), None);
        assert!(!is_valid_override_for_instance("n_dolgrenh__n_tsfcmdr01", &scene.instances[grenn_head]));

        // 2. Non-Grenn Male TSF Commander (`N_RepOff` + `N_TSFCmdrH` + `N_TSFCmdr01`) -> `n_tsfcmdr01` (NOT Dol Grenn!).
        let cmdr = add_char(
            &mut scene,
            crate::area::ObjectKind::Creature,
            "tsf_cmdr",
            "N_RepOff",
            Some("N_TSFCmdrH"),
            Some("N_TSFCmdr01"),
            None,
        );
        assert_eq!(match_instance_override_resref(&scene.instances[cmdr], has_key).as_deref(), Some("n_tsfcmdr01"));
        assert!(!is_valid_override_for_instance("n_dolgrenh__n_tsfcmdr01", &scene.instances[cmdr]));
        assert!(is_valid_override_for_instance("n_tsfcmdr01", &scene.instances[cmdr]));

        // 3. Male TSF Officer vs Male Republic Soldier vs Female TSF Officer vs Female Republic Soldier (strict isolation!).
        let tsf_m = add_char(&mut scene, crate::area::ObjectKind::Creature, "tsf_01", "N_RepSold", Some("N_TSFOffH"), Some("N_TSFOff01"), None);
        let rep_m = add_char(&mut scene, crate::area::ObjectKind::Creature, "rep_01", "N_RepSold", Some("N_RepSoldH"), Some("N_RepSold01"), None);
        let tsf_f = add_char(&mut scene, crate::area::ObjectKind::Creature, "tsf_f1", "N_RepSold_F", Some("N_TSFOff_FH"), Some("N_TSFOff_F01"), None);
        let rep_f = add_char(&mut scene, crate::area::ObjectKind::Creature, "rep_f1", "N_RepSold_F", Some("N_RepSold_FH01"), Some("N_RepSold_F01"), None);
        let rep_off = add_char(&mut scene, crate::area::ObjectKind::Creature, "rep_off", "N_RepOff", Some("N_RepOffH"), Some("N_RepOff01"), None);
        assert_eq!(match_instance_override_resref(&scene.instances[tsf_m], has_key).as_deref(), Some("n_tsfoff01"));
        assert_eq!(match_instance_override_resref(&scene.instances[rep_m], has_key).as_deref(), Some("n_repsold01"));
        assert_eq!(match_instance_override_resref(&scene.instances[tsf_f], has_key).as_deref(), Some("n_tsfoff_f01"));
        assert_eq!(match_instance_override_resref(&scene.instances[rep_f], has_key), None);
        assert_eq!(match_instance_override_resref(&scene.instances[rep_off], has_key), None);

        // 4. Sith Trooper Row 28 (blank `racetex`) matches `n_sithsoldier`, while red `N_SithSoldier02` stays distinct!
        let sith_1 = add_char(&mut scene, crate::area::ObjectKind::Creature, "sith_01", "N_SithSoldier", None, None, None);
        let sith_2 = add_char(&mut scene, crate::area::ObjectKind::Creature, "sith_02", "N_SithSoldier", None, Some("N_SithSoldier02"), None);
        assert_eq!(match_instance_override_resref(&scene.instances[sith_1], has_key).as_deref(), Some("n_sithsoldier"));
        assert!(is_valid_override_for_instance("n_sithsoldier", &scene.instances[sith_1]));
        assert!(!is_valid_override_for_instance("n_sithsoldier", &scene.instances[sith_2]));

        // 5. Onderon Soldier (blank `texa`, `modela = N_OndSoldM1`) & Mandalorian (`N_Mandalorian02`) match cleanly.
        let ond = add_char(&mut scene, crate::area::ObjectKind::Creature, "ond_grd", "N_OndSoldM1", Some("N_OndSoldMH1"), None, None);
        let mand = add_char(&mut scene, crate::area::ObjectKind::Creature, "mand_02", "N_Mandalorian", None, Some("N_Mandalorian02"), None);
        assert_eq!(match_instance_override_resref(&scene.instances[ond], has_key).as_deref(), Some("n_ondsoldm1"));
        assert!(is_valid_override_for_instance("n_ondsoldm1", &scene.instances[ond]));
        assert_eq!(match_instance_override_resref(&scene.instances[mand], has_key).as_deref(), Some("n_mandalorian02"));
        assert!(is_valid_override_for_instance("n_mandalorian02", &scene.instances[mand]));
    }

    #[test]
    fn round9_pr_open_scale_texture_dedup_and_parallel_skinning() {
        // 1. `pr_open_scale` object schema ({ axis: "z", closed: 1.0, open: 0.0 }) parses cleanly.
        let extras = JsonParser::parse(r#"{"pr_open_scale": {"axis": "z", "closed": 1.0, "open": 0.0}}"#)
            .expect("json");
        let spec = parse_node_lid_spec("shield_dome", Some(&extras), true, Quat::IDENTITY)
            .expect("pr_open_scale spec");
        assert_eq!(spec.open_deg, 0.0);
        assert_eq!(spec.open_scale, Some(Vec3::new(1.0, 1.0, 0.0)));

        // 2. Constant-color 1x1 collapse & 128-bit content hash deduplication.
        let flat = vec![128u8, 128, 255, 255].repeat(64);
        assert_eq!(detect_constant_rgba(&flat), Some([128, 128, 255, 255]));
        let mut varied = flat.clone();
        varied[4] = 200;
        assert_eq!(detect_constant_rgba(&varied), None);
        let k1 = hash_texture_content(8, 8, TextureMipKind::SrgbColor, &varied);
        let k2 = hash_texture_content(8, 8, TextureMipKind::SrgbColor, &varied);
        let k3 = hash_texture_content(8, 8, TextureMipKind::TangentNormal, &varied);
        assert_eq!(k1, k2);
        assert_ne!(k1, k3);

        // 3. `precompute_material_meta` zeroes normal_scale/occlusion_strength when flat/absent.
        let mat_flat = GlbMaterial {
            normal_image: Some(0),
            occlusion_image: Some(1),
            normal_scale: 1.0,
            occlusion_strength: 1.0,
            ..Default::default()
        };
        let meta = precompute_material_meta(&mat_flat, &[Some([128, 128, 255, 255]), Some([255, 255, 255, 255])]);
        assert_eq!(meta.effective_normal_scale, 0.0);
        assert_eq!(meta.effective_occlusion_strength, 0.0);

        // 4. Parallel large-mesh skinning (>= 4096 verts) matches scalar skinning bit-for-bit.
        let n = 4608usize;
        let positions: Vec<Vec3> = (0..n).map(|i| Vec3::new(i as f32 * 0.001, 0.25, -0.5)).collect();
        let normals = vec![Vec3::Z; n];
        let tangents = vec![Vec4::new(1.0, 0.0, 0.0, 1.0); n];
        let joints = vec![[0, 1, 0, 0]; n];
        let weights = vec![[0.6, 0.4, 0.0, 0.0]; n];
        let mats = [
            Mat4::from_translation(Vec3::new(1.0, 2.0, 3.0)),
            Mat4::from_rotation_z(0.5),
        ];
        let mut scalar = vec![PbrVertex::zeroed(); n];
        skin_vertex_range(&mut scalar, &positions, &normals, &tangents, &joints, &weights, &mats);
        let mut parallel = vec![PbrVertex::zeroed(); n];
        let chunk = n.div_ceil(4);
        std::thread::scope(|s| {
            for (ci, dst_chunk) in parallel.chunks_mut(chunk).enumerate() {
                let start = ci * chunk;
                let end = start + dst_chunk.len();
                let (ps, ns, ts, js, ws) = (
                    &positions[start..end],
                    &normals[start..end],
                    &tangents[start..end],
                    &joints[start..end],
                    &weights[start..end],
                );
                let mats_ref = &mats;
                s.spawn(move || skin_vertex_range(dst_chunk, ps, ns, ts, js, ws, mats_ref));
            }
        });
        for i in 0..n {
            assert_eq!(scalar[i].position, parallel[i].position);
            assert_eq!(scalar[i].normal, parallel[i].normal);
            assert_eq!(scalar[i].tangent, parallel[i].tangent);
        }
    }

    #[test]
    fn round10_polar_snowscape_emits_zero_draws_outside_vision_and_renders_inside() {
        use crate::area::{ObjectKind, Placed};
        use crate::camera::Camera;
        use crate::gpu::{FogMode, Frustum, Gpu, Options};

        assert!(is_polar_vision_snowscape_resref("pr_261_snow"));
        assert!(is_polar_vision_snowscape_resref("PR_261_SNOWSCAPE"));
        assert!(!is_polar_vision_snowscape_resref("pr_dist_rift"));

        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let Ok(mut gpu) = pollster::block_on(Gpu::new(&instance, None, 1)) else {
            return;
        };

        let tmp = std::env::temp_dir().join(format!(
            "pr_261_snowscape_test_{}.glb",
            std::process::id()
        ));
        std::fs::write(&tmp, build_synthetic_lid_container_glb(true)).expect("write test glb");
        let mut overrides = HashMap::new();
        overrides.insert("pr_261_snow".to_string(), tmp.clone());
        gpu.set_redeemed_models(&overrides);

        let ascii = "newmodel plc_comppnl\nbeginmodelgeom plc_comppnl\nnode dummy plc_comppnl\nparent NULL\nendnode\nendmodelgeom plc_comppnl\ndonemodel plc_comppnl\n";
        let model = Rc::new(tsl_formats::mdl::Model::parse_ascii(ascii.as_bytes()).expect("mdl"));
        let mut scene = Scene::blank();
        let placed = Placed {
            kind: ObjectKind::Placeable,
            object: None,
            model: "plc_comppnl".into(),
            position: [400.0, 400.0, 120.0],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: "pr_261_snow".into(),
            weapons: Vec::new(),
            client: None,
        };
        let snow_idx = scene.add_instance_for_test(model, placed, None, false);
        let xf = Mat4::from_translation(Vec3::new(400.0, 400.0, 120.0));
        scene.instances[snow_idx].base = xf;
        scene.instances[snow_idx].world[0] = xf;
        scene.instances[snow_idx].force_visible = true;
        gpu.load_scene(&scene);

        let opts = Options {
            width: 128,
            height: 72,
            samples: 1,
            fog: FogMode::Game,
            gamma: 1.0,
            clear: [0.1, 0.1, 0.15],
            glow: true,
            soft_shadows: false,
        };
        // 1. Camera on `261tel` Polar Plateau looking straight NE toward `[400, 400, 120]`:
        // even with `force_visible = true` and squarely inside the frustum, `pr_261_snow` MUST
        // emit 0 main draws and 0 shadow draws!
        let plateau_cam = Camera::looking_at(
            Vec3::new(40.0, 22.0, 18.5),
            Vec3::new(400.0, 400.0, 120.0),
        );
        let plateau_frustum = Frustum::from_view_proj(plateau_cam.projection(16.0 / 9.0) * plateau_cam.view());
        assert!(!crate::gpu::is_in_polar_vision(plateau_cam.position));
        {
            let pbr = gpu.redeemed_pbr.as_mut().expect("pbr mounted");
            let mut handled = Vec::new();
            pbr.collect_handled_instances(&scene, &mut handled);
            assert!(handled[snow_idx], "vanilla carrier must stay suppressed by PBR override");
            pbr.prepare_frame(
                &gpu.device,
                &gpu.queue,
                &scene,
                &opts,
                &plateau_frustum,
                Some(&plateau_frustum),
                0.0,
                false,
            );
            let st = pbr.frame_stats();
            assert_eq!(st.draws, 0, "pr_261_snow MUST emit 0 draws outside Polar Vision");
            assert_eq!(st.shadow_draws, 0, "pr_261_snow MUST emit 0 shadow draws outside Polar Vision");
        }

        // 2. Camera inside the Polar Vision arena at `[400, 391, 121.5]` -> `pr_261_snow` renders!
        let vision_cam = Camera::looking_at(
            Vec3::new(400.0, 391.0, 121.5),
            Vec3::new(400.0, 400.0, 120.0),
        );
        let vision_frustum = Frustum::from_view_proj(vision_cam.projection(16.0 / 9.0) * vision_cam.view());
        assert!(crate::gpu::is_in_polar_vision(vision_cam.position));
        {
            let pbr = gpu.redeemed_pbr.as_mut().expect("pbr mounted");
            pbr.prepare_frame(
                &gpu.device,
                &gpu.queue,
                &scene,
                &opts,
                &vision_frustum,
                None,
                0.0,
                true,
            );
            let st = pbr.frame_stats();
            assert!(st.draws > 0, "pr_261_snow MUST render inside Polar Vision, got draws=0");
        }

        let _ = std::fs::remove_file(&tmp);
    }

    /// Minimal unskinned opaque PBR quad GLB (facing `-Y` toward camera at `y < 0`, centered at
    /// `z = 0.65`, neutral grey albedo `[150, 150, 150, 255]`) for deterministic Force Sight GPU tests.
    fn build_synthetic_force_sight_quad_glb() -> Vec<u8> {
        let mut bin: Vec<u8> = Vec::new();
        let mut push_bin = |data: &[u8]| -> (usize, usize) {
            pad4(&mut bin, 0);
            let off = bin.len();
            bin.extend_from_slice(data);
            (off, data.len())
        };
        let positions: [[f32; 3]; 4] = [
            [-0.45, 0.0, 0.15],
            [0.45, 0.0, 0.15],
            [0.45, 0.0, 1.15],
            [-0.45, 0.0, 1.15],
        ];
        let normals: [[f32; 3]; 4] = [[0.0, -1.0, 0.0]; 4];
        let uvs: [[f32; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let indices: [u16; 6] = [0, 1, 2, 0, 2, 3];
        let albedo_png = encode_png_2x2(&[
            150, 150, 150, 255, 150, 150, 150, 255, 150, 150, 150, 255, 150, 150, 150, 255,
        ]);
        let (bv_pos_off, bv_pos_len) = push_bin(bytemuck::cast_slice(&positions));
        let (bv_nrm_off, bv_nrm_len) = push_bin(bytemuck::cast_slice(&normals));
        let (bv_uv_off, bv_uv_len) = push_bin(bytemuck::cast_slice(&uvs));
        let (bv_idx_off, bv_idx_len) = push_bin(bytemuck::cast_slice(&indices));
        let (bv_img_off, bv_img_len) = push_bin(&albedo_png);
        pad4(&mut bin, 0);

        let json = format!(
            r#"{{
              "asset": {{"version": "2.0", "extras": {{"odyssey_z_up": true}}}},
              "scene": 0,
              "scenes": [{{"nodes": [0]}}],
              "nodes": [{{"name": "body_quad", "mesh": 0}}],
              "meshes": [{{
                "name": "body_mesh",
                "primitives": [{{
                  "attributes": {{"POSITION": 0, "NORMAL": 1, "TEXCOORD_0": 2}},
                  "indices": 3,
                  "material": 0
                }}]
              }}],
              "materials": [{{
                "name": "body_mat",
                "pbrMetallicRoughness": {{
                  "baseColorFactor": [1.0, 1.0, 1.0, 1.0],
                  "metallicFactor": 0.0,
                  "roughnessFactor": 0.85,
                  "baseColorTexture": {{"index": 0}}
                }},
                "alphaMode": "OPAQUE",
                "doubleSided": true
              }}],
              "textures": [{{"source": 0}}],
              "images": [{{"bufferView": 4, "mimeType": "image/png"}}],
              "buffers": [{{"byteLength": {bin_len}}}],
              "bufferViews": [
                {{"buffer": 0, "byteOffset": {bv_pos_off}, "byteLength": {bv_pos_len}}},
                {{"buffer": 0, "byteOffset": {bv_nrm_off}, "byteLength": {bv_nrm_len}}},
                {{"buffer": 0, "byteOffset": {bv_uv_off}, "byteLength": {bv_uv_len}}},
                {{"buffer": 0, "byteOffset": {bv_idx_off}, "byteLength": {bv_idx_len}}},
                {{"buffer": 0, "byteOffset": {bv_img_off}, "byteLength": {bv_img_len}}}
              ],
              "accessors": [
                {{"bufferView": 0, "componentType": 5126, "count": 4, "type": "VEC3", "min": [-0.45, 0.0, 0.15], "max": [0.45, 0.0, 1.15]}},
                {{"bufferView": 1, "componentType": 5126, "count": 4, "type": "VEC3"}},
                {{"bufferView": 2, "componentType": 5126, "count": 4, "type": "VEC2"}},
                {{"bufferView": 3, "componentType": 5123, "count": 6, "type": "SCALAR"}}
              ]
            }}"#,
            bin_len = bin.len(),
        );
        let mut json_bytes = json.into_bytes();
        pad4(&mut json_bytes, b' ');
        let total = 12 + 8 + json_bytes.len() + 8 + bin.len();
        let mut out = Vec::with_capacity(total);
        out.extend_from_slice(&GLB_MAGIC.to_le_bytes());
        out.extend_from_slice(&GLB_VERSION_2.to_le_bytes());
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(&CHUNK_JSON.to_le_bytes());
        out.extend_from_slice(&json_bytes);
        out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
        out.extend_from_slice(&CHUNK_BIN.to_le_bytes());
        out.extend_from_slice(&bin);
        out
    }

    #[test]
    fn force_sight_pbr_character_receives_gob_sight_purple_blue_red_not_grey() {
        use crate::area::{ObjectKind, Placed};
        use crate::camera::Camera;
        use crate::gpu::{FogMode, Gpu, Options};
        use crate::part_draw::GobSight;

        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let Ok(mut gpu) = pollster::block_on(Gpu::new(&instance, None, 1)) else {
            return;
        };

        let tmp = std::env::temp_dir().join(format!(
            "pr_force_sight_pbr_body_{}.glb",
            std::process::id()
        ));
        std::fs::write(&tmp, build_synthetic_force_sight_quad_glb()).expect("write test glb");
        let mut overrides = HashMap::new();
        overrides.insert("pr_fs_pbr_body".to_string(), tmp.clone());
        gpu.set_redeemed_models(&overrides);

        let body_ascii = "newmodel pr_fs_pbr_body\nbeginmodelgeom pr_fs_pbr_body\nnode dummy pr_fs_pbr_body\nparent NULL\nendnode\nnode dummy headhook\nparent pr_fs_pbr_body\nposition 0.0 0.0 1.25\nendnode\nendmodelgeom pr_fs_pbr_body\ndonemodel pr_fs_pbr_body\n";
        let body_model = Rc::new(tsl_formats::mdl::Model::parse_ascii(body_ascii.as_bytes()).expect("body mdl"));
        // Attached vanilla head quad sitting right above the PBR body (z = 1.25..1.75) so we verify
        // PBR body + vanilla head match seamlessly in Force Sight!
        let head_ascii = "\
newmodel pr_fs_van_head
beginmodelgeom pr_fs_van_head
node dummy pr_fs_van_head
parent NULL
endnode
node trimesh head_face
parent pr_fs_van_head
diffuse 0.6 0.6 0.6
ambient 0.6 0.6 0.6
bitmap NULL
verts 4
-0.25 0.0 0.0
0.25 0.0 0.0
0.25 0.0 0.45
-0.25 0.0 0.45
faces 2
0 1 2 1 0 1 2 0
0 2 3 1 0 2 3 0
tverts 4
0.0 0.0 0.0
1.0 0.0 0.0
1.0 1.0 0.0
0.0 1.0 0.0
endnode
endmodelgeom pr_fs_van_head
donemodel pr_fs_van_head
";
        let head_model = Rc::new(tsl_formats::mdl::Model::parse_ascii(head_ascii.as_bytes()).expect("head mdl"));

        let mut scene = Scene::blank();
        scene.time = 0.512; // peak Force Sight pulse (~1.0)
        let body_placed = Placed {
            kind: ObjectKind::Creature,
            object: None,
            model: "pr_fs_pbr_body".into(),
            position: [0.0, 0.0, 0.0],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: "pr_fs_pbr_body".into(),
            weapons: Vec::new(),
            client: None,
        };
        let body_idx = scene.add_instance_for_test(body_model, body_placed, None, false);
        scene.instances[body_idx].force_visible = true;
        let head_placed = Placed {
            kind: ObjectKind::Creature,
            object: None,
            model: "pr_fs_van_head".into(),
            position: [0.0, 0.0, 0.0],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: "pr_fs_van_head".into(),
            weapons: Vec::new(),
            client: None,
        };
        let head_idx = scene.add_instance_for_test(head_model, head_placed, Some((body_idx, 1)), false);
        scene.instances[head_idx].force_visible = true;
        // Push the attached vanilla head's DrawItem with the exact same neutral-grey [150,150,150]
        // diffuse albedo as the PBR body so we verify pixel-accurate PBR-body + vanilla-head parity!
        let grey_tex = Rc::new(crate::resources::LoadedTexture {
            name: "pr_fs_test_grey".into(),
            has_alpha: false,
            alpha_mean: 1.0,
            texture: tsl_formats::texture::Texture {
                width: 1,
                height: 1,
                format: tsl_formats::texture::PixelFormat::Rgba,
                layers: vec![vec![vec![150, 150, 150, 255]]],
                cube: false,
                txi: None,
                alpha_test: 0.0,
            },
            txi: tsl_formats::txi::Txi::default(),
        });
        scene.items.push(crate::scene::DrawItem {
            instance: head_idx,
            node: 0,
            name: "head_face".into(),
            geometry: Rc::new(crate::scene::Geometry {
                positions: vec![
                    [-0.25, 0.0, 0.0],
                    [0.25, 0.0, 0.0],
                    [0.25, 0.0, 0.45],
                    [-0.25, 0.0, 0.45],
                ],
                normals: vec![[0.0, -1.0, 0.0]; 4],
                uv0: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                uv1: vec![[0.0, 0.0]; 4],
                indices: vec![0, 1, 2, 0, 2, 3],
            }),
            skin: None,
            material: crate::scene::Material {
                diffuse: Vec3::ONE,
                ambient: Vec3::ONE,
                self_illum: Vec3::ZERO,
                diffuse_texture: Some(grey_tex),
                blending: crate::scene::Blend::Opaque,
                ..Default::default()
            },
            is_object: true,
            tweak: None,
            affected_by_fog: false,
            grass: None,
            dangly: None,
            is_skybox_bg: false,
        });
        scene.update(scene.time);

        gpu.load_scene(&scene);
        gpu.frame_effects_mut().force_sight = true;

        let cam = Camera::looking_at(Vec3::new(0.0, -3.2, 0.95), Vec3::new(0.0, 0.0, 0.95));
        let opts = Options {
            width: 128,
            height: 160,
            samples: 1,
            fog: FogMode::Off,
            gamma: 1.0,
            clear: [0.02, 0.02, 0.02],
            glow: false,
            soft_shadows: false,
        };

        let sample_box = |rgba: &[u8], x0: u32, x1: u32, y0: u32, y1: u32| -> [f32; 3] {
            let (mut r, mut g, mut b, mut n) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = ((y * opts.width + x) * 4) as usize;
                    r += rgba[i] as f32 / 255.0;
                    g += rgba[i + 1] as f32 / 255.0;
                    b += rgba[i + 2] as f32 / 255.0;
                    n += 1.0;
                }
            }
            [r / n, g / n, b / n]
        };

        let mut render_with = |sight: GobSight| -> ([f32; 3], [f32; 3]) {
            scene.gob_flags.sight.resize(scene.instances.len(), None);
            scene.gob_flags.sight[body_idx] = Some(sight);
            scene.gob_flags.sight[head_idx] = Some(sight);
            let rgba = gpu.render_rgba(&scene, &cam, &opts, &mut |_, _, _, _| {}).expect("render_rgba");
            // Head quad (z=1.25..1.70) projects to y=44..66; PBR body (z=0.15..1.15) projects to y=70..118.
            let head_rgb = sample_box(&rgba, 56, 72, 48, 62);
            let body_rgb = sample_box(&rgba, 50, 78, 78, 112);
            (body_rgb, head_rgb)
        };

        let p0 = tsl_sim::undivided::balance_zone_purple_colour(0);
        let p50 = tsl_sim::undivided::balance_zone_purple_colour(50);
        let p100 = tsl_sim::undivided::balance_zone_purple_colour(100);

        let (b0, h0) = render_with(GobSight::creature_with_colour(50, 6, Some(p0)));
        let (b50, h50) = render_with(GobSight::creature_with_colour(50, 6, Some(p50)));
        let (b100, h100) = render_with(GobSight::creature_with_colour(50, 6, Some(p100)));
        let (b_ls, h_ls) = render_with(GobSight::creature(100, 6));
        let (b_ds, h_ds) = render_with(GobSight::creature(0, 6));
        let (b_droid, _) = render_with(GobSight::creature(50, 5));

        // 0-pts balanced PBR body & vanilla head: clearly subtle purple (NOT grey: B > R > G).
        assert!(b0[2] > b0[0] && b0[0] > b0[1] && (b0[2] - b0[1]) > 0.10, "0-pt PBR body must be subtle purple, got {b0:?}");
        assert!(h0[2] > h0[0] && h0[0] > h0[1] && (h0[2] - h0[1]) > 0.10, "0-pt vanilla head must be subtle purple, got {h0:?}");

        // Progressive glow & saturation: 0 -> 50 -> 100 strictly grows brighter & deeper royal amethyst (B > R > G)!
        assert!(b50[2] > b0[2] + 0.15 && b100[2] > b50[2] + 0.02, "PBR purple blue channel must grow 0({b0:?}) -> 50({b50:?}) -> 100({b100:?})");
        assert!(b100[0] > b50[0] + 0.10 && b50[0] > b0[0] + 0.10, "PBR purple red channel must grow 0({b0:?}) -> 50({b50:?}) -> 100({b100:?})");
        assert!(b100[2] > b100[0] && b100[0] > b100[1] && b100[1] < b0[1] - 0.08, "100-pt PBR body must stay rich royal amethyst (B>R>G), got {b100:?}");
        assert!(h100[2] > h0[2] + 0.15 && h100[0] > h0[0] + 0.15 && h100[1] < h0[1] && h100[2] > h100[0], "vanilla head must track body progression: 0={h0:?} 50={h50:?} 100={h100:?}");
        // PBR body and attached vanilla head with identical [150,150,150] albedo match within 0.06 per channel!
        for c in 0..3 {
            assert!((b0[c] - h0[c]).abs() < 0.06, "0-pt PBR body {b0:?} must match vanilla head {h0:?}");
            assert!((b100[c] - h100[c]).abs() < 0.06, "100-pt PBR body {b100:?} must match vanilla head {h100:?}");
        }

        // Pure LS (100) = blue, Pure DS (0) = red across BOTH PBR body and vanilla head!
        assert!(b_ls[2] > 0.80 && b_ls[0] < 0.10 && h_ls[2] > 0.80 && h_ls[0] < 0.10, "LS must be blue: body={b_ls:?} head={h_ls:?}");
        assert!(b_ds[0] > 0.80 && b_ds[2] < 0.10 && h_ds[0] > 0.80 && h_ds[2] < 0.10, "DS must be red: body={b_ds:?} head={h_ds:?}");

        // Droid (race == 5) stays monochrome grey!
        assert!(
            (b_droid[0] - b_droid[1]).abs() < 0.02 && (b_droid[1] - b_droid[2]).abs() < 0.02,
            "PBR droid must stay monochrome grey in Force Sight, got {b_droid:?}"
        );

        let _ = std::fs::remove_file(&tmp);
    }

    /// Builds a synthetic PBR GLB with configurable `includes_head` and either 1 or 2 overlapping
    /// quads (`y = 0.0` front, optional `y = 0.25` back) to test Pass 1 depth pre-pass zero bleed-through.
    fn build_synthetic_hologram_quad_glb(includes_head: bool, two_overlapping_layers: bool) -> Vec<u8> {
        let mut bin: Vec<u8> = Vec::new();
        let mut push_bin = |data: &[u8]| -> (usize, usize) {
            pad4(&mut bin, 0);
            let off = bin.len();
            bin.extend_from_slice(data);
            (off, data.len())
        };
        let mut positions: Vec<[f32; 3]> = vec![
            [-0.45, 0.0, 0.15],
            [0.45, 0.0, 0.15],
            [0.45, 0.0, 1.35],
            [-0.45, 0.0, 1.35],
        ];
        let mut normals: Vec<[f32; 3]> = vec![[0.0, -1.0, 0.0]; 4];
        let mut uvs: Vec<[f32; 2]> = vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let mut indices: Vec<u16> = vec![0, 1, 2, 0, 2, 3];
        if two_overlapping_layers {
            // Back layer placed 0.25m behind front layer; if Pass 1 depth pre-pass were missing,
            // both layers would blend additively and visibly double the cyan output!
            positions.extend_from_slice(&[
                [-0.45, 0.25, 0.15],
                [0.45, 0.25, 0.15],
                [0.45, 0.25, 1.35],
                [-0.45, 0.25, 1.35],
            ]);
            normals.extend_from_slice(&[[0.0, -1.0, 0.0]; 4]);
            uvs.extend_from_slice(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
            // Emit back layer first so even painter order would double-blend without Pass 1 depth pre-pass!
            indices = vec![4, 5, 6, 4, 6, 7, 0, 1, 2, 0, 2, 3];
        }
        let albedo_png = encode_png_2x2(&[
            175, 175, 175, 255, 175, 175, 175, 255, 175, 175, 175, 255, 175, 175, 175, 255,
        ]);
        let v_count = positions.len();
        let i_count = indices.len();
        let max_y = if two_overlapping_layers { 0.25 } else { 0.0 };
        let (bv_pos_off, bv_pos_len) = push_bin(bytemuck::cast_slice(&positions));
        let (bv_nrm_off, bv_nrm_len) = push_bin(bytemuck::cast_slice(&normals));
        let (bv_uv_off, bv_uv_len) = push_bin(bytemuck::cast_slice(&uvs));
        let (bv_idx_off, bv_idx_len) = push_bin(bytemuck::cast_slice(&indices));
        let (bv_img_off, bv_img_len) = push_bin(&albedo_png);
        pad4(&mut bin, 0);

        let inc_head_str = if includes_head { "true" } else { "false" };
        let json = format!(
            r#"{{
              "asset": {{"version": "2.0", "extras": {{"odyssey_z_up": true, "includes_head": {inc_head_str}}}}},
              "scene": 0,
              "scenes": [{{"nodes": [0]}}],
              "nodes": [{{"name": "holo_quad", "mesh": 0}}],
              "meshes": [{{
                "name": "holo_mesh",
                "primitives": [{{
                  "attributes": {{"POSITION": 0, "NORMAL": 1, "TEXCOORD_0": 2}},
                  "indices": 3,
                  "material": 0
                }}]
              }}],
              "materials": [{{
                "name": "holo_mat",
                "pbrMetallicRoughness": {{
                  "baseColorFactor": [1.0, 1.0, 1.0, 1.0],
                  "metallicFactor": 0.0,
                  "roughnessFactor": 0.70,
                  "baseColorTexture": {{"index": 0}}
                }},
                "alphaMode": "OPAQUE",
                "doubleSided": true
              }}],
              "textures": [{{"source": 0}}],
              "images": [{{"bufferView": 4, "mimeType": "image/png"}}],
              "buffers": [{{"byteLength": {bin_len}}}],
              "bufferViews": [
                {{"buffer": 0, "byteOffset": {bv_pos_off}, "byteLength": {bv_pos_len}}},
                {{"buffer": 0, "byteOffset": {bv_nrm_off}, "byteLength": {bv_nrm_len}}},
                {{"buffer": 0, "byteOffset": {bv_uv_off}, "byteLength": {bv_uv_len}}},
                {{"buffer": 0, "byteOffset": {bv_idx_off}, "byteLength": {bv_idx_len}}},
                {{"buffer": 0, "byteOffset": {bv_img_off}, "byteLength": {bv_img_len}}}
              ],
              "accessors": [
                {{"bufferView": 0, "componentType": 5126, "count": {v_count}, "type": "VEC3", "min": [-0.45, 0.0, 0.15], "max": [0.45, {max_y}, 1.35]}},
                {{"bufferView": 1, "componentType": 5126, "count": {v_count}, "type": "VEC3"}},
                {{"bufferView": 2, "componentType": 5126, "count": {v_count}, "type": "VEC2"}},
                {{"bufferView": 3, "componentType": 5123, "count": {i_count}, "type": "SCALAR"}}
              ]
            }}"#,
            bin_len = bin.len(),
        );
        let mut json_bytes = json.into_bytes();
        pad4(&mut json_bytes, b' ');
        let total = 12 + 8 + json_bytes.len() + 8 + bin.len();
        let mut out = Vec::with_capacity(total);
        out.extend_from_slice(&GLB_MAGIC.to_le_bytes());
        out.extend_from_slice(&GLB_VERSION_2.to_le_bytes());
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(&CHUNK_JSON.to_le_bytes());
        out.extend_from_slice(&json_bytes);
        out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
        out.extend_from_slice(&CHUNK_BIN.to_le_bytes());
        out.extend_from_slice(&bin);
        out
    }

    #[test]
    fn pbr_hologram_flag_bit_packing_has_zero_collisions_and_exact_wgsl_roundtrip() {
        let weapon_bit = crate::weapon_overhaul::VIBRO_RESONANCE_FLAG;
        let reserved_water = (1u32 << 2) | (1u32 << 3);
        let existing_mask = PBR_FLAG_FOG | PBR_FLAG_FURNACE | reserved_water | weapon_bit | PBR_FLAG_FORCE_SIGHT;

        assert_eq!(PBR_FLAG_FOG, 1);
        assert_eq!(PBR_FLAG_FURNACE, 2);
        assert_eq!(weapon_bit, 16);
        assert_eq!(PBR_FLAG_FORCE_SIGHT, 32);
        assert_eq!(PBR_FLAG_HOLOGRAM, 64);
        assert_eq!(PBR_FLAG_SKYBOX, 128);
        assert_eq!(
            PBR_FLAG_HOLOGRAM & existing_mask,
            0,
            "PBR_FLAG_HOLOGRAM (bit 6 = 64u) must have zero bit collisions with existing hemi_sky.w flags"
        );
        assert_eq!(
            PBR_FLAG_SKYBOX & (existing_mask | PBR_FLAG_HOLOGRAM),
            0,
            "PBR_FLAG_SKYBOX (bit 7 = 128u) must have zero bit collisions with bits 0..6"
        );

        // Exhaustively verify every combination of fog, furnace, weapon, Force Sight, hologram,
        // and skybox round-trips cleanly through WGSL's `u32(max(draw.hemi_sky.w, 0.0) + 0.5)`.
        for fog in [false, true] {
            for pulse in [0u32, PBR_FLAG_FURNACE, weapon_bit, PBR_FLAG_FURNACE | weapon_bit] {
                for sight in [false, true] {
                    for holo in [false, true] {
                        for skybox in [false, true] {
                            let packed = pack_pbr_hemi_flags(fog, pulse, sight, holo, skybox);
                            let unpacked = (packed.max(0.0) + 0.5) as u32;
                            assert_eq!((unpacked & PBR_FLAG_FOG) != 0, fog && !skybox);
                            assert_eq!((unpacked & PBR_FLAG_FURNACE) != 0, (pulse & PBR_FLAG_FURNACE) != 0);
                            assert_eq!((unpacked & weapon_bit) != 0, (pulse & weapon_bit) != 0);
                            assert_eq!((unpacked & PBR_FLAG_FORCE_SIGHT) != 0, sight && !skybox);
                            assert_eq!((unpacked & PBR_FLAG_HOLOGRAM) != 0, holo && !skybox);
                            assert_eq!((unpacked & PBR_FLAG_SKYBOX) != 0, skybox);
                        }
                    }
                }
            }
        }
    }

    fn test_pbr_globals_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("test_holo_globals"),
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
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
            ],
        })
    }

    #[test]
    fn hologram_pbr_handles_instance_and_hides_attached_headhook_when_includes_head() {
        use crate::area::{ObjectKind, Placed};

        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let Ok(gpu) = pollster::block_on(crate::gpu::Gpu::new(&instance, None, 1)) else {
            return;
        };

        let tmp = std::env::temp_dir().join(format!(
            "pr_holo_includes_head_{}.glb",
            std::process::id()
        ));
        std::fs::write(&tmp, build_synthetic_hologram_quad_glb(true, false)).expect("write test glb");

        let globals_layout = test_pbr_globals_layout(&gpu.device);
        let mut pbr = RedeemedPbrGpu::new(&gpu.device, &gpu.queue, &globals_layout, 1);
        let mut overrides = HashMap::new();
        overrides.insert("pr_tsf_korr".to_string(), tmp.clone());
        pbr.load_overrides(&gpu.device, &gpu.queue, &overrides);

        let body_ascii = "newmodel pfbam\nbeginmodelgeom pfbam\nnode dummy pfbam\nparent NULL\nendnode\nnode dummy headhook\nparent pfbam\nposition 0.0 0.0 1.45\nendnode\nendmodelgeom pfbam\ndonemodel pfbam\n";
        let head_ascii = "newmodel pfhb01\nbeginmodelgeom pfhb01\nnode dummy pfhb01\nparent NULL\nendnode\nendmodelgeom pfhb01\ndonemodel pfhb01\n";
        let body_model = Rc::new(tsl_formats::mdl::Model::parse_ascii(body_ascii.as_bytes()).expect("body mdl"));
        let head_model = Rc::new(tsl_formats::mdl::Model::parse_ascii(head_ascii.as_bytes()).expect("head mdl"));

        let mut scene = Scene::blank();
        let make_placed = |template: &str, model: &str| Placed {
            kind: ObjectKind::Creature,
            object: None,
            model: model.into(),
            position: [0.0; 3],
            facing: 0.0,
            head: Some("pfhb01".into()),
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: template.into(),
            weapons: Vec::new(),
            client: None,
        };
        let korr_body = scene.add_instance_for_test(body_model.clone(), make_placed("pr_tsf_korr", "pfbam"), None, false);
        let korr_head = scene.add_instance_for_test(
            head_model.clone(),
            make_placed("pr_tsf_korr", "pfhb01"),
            Some((korr_body, 1)),
            false,
        );
        let van_holo = scene.add_instance_for_test(body_model, make_placed("vanilla_holo", "pfbam"), None, false);
        scene.gob_flags.hologram = vec![true, true, true];

        assert_eq!(
            pbr.matched_resref(&scene, korr_body),
            Some("pr_tsf_korr".to_string()),
            "hologram PBR body must match its GLB override"
        );
        assert_eq!(
            pbr.matched_resref(&scene, korr_head),
            None,
            "attached headhook child of includes_head hologram must NOT clone parent body GLB"
        );
        assert!(
            pbr.handles_instance(&scene, korr_body),
            "handles_instance must return true for hologram PBR body"
        );
        assert!(
            pbr.handles_instance(&scene, korr_head),
            "handles_instance must hide attached vanilla headhook when hologram parent GLB has includes_head=true"
        );
        assert!(
            !pbr.handles_instance(&scene, van_holo),
            "non-overridden vanilla hologram must remain handled by vanilla renderer"
        );

        let mut handled = Vec::new();
        pbr.collect_handled_instances(&scene, &mut handled);
        assert_eq!(handled, vec![true, true, false]);
        assert_eq!(pbr.frame_matched[korr_body].as_deref(), Some("pr_tsf_korr"));
        assert_eq!(pbr.frame_matched[korr_head], None);
        assert_eq!(pbr.frame_matched[van_holo], None);

        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn hologram_pbr_routes_to_hologram_pass_excludes_shadows_and_validates_wgsl_pipelines() {
        use crate::area::{ObjectKind, Placed};
        use crate::gpu::{FogMode, Frustum, Options};

        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let Ok(gpu) = pollster::block_on(crate::gpu::Gpu::new(&instance, None, 1)) else {
            return;
        };

        gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);

        let tmp = std::env::temp_dir().join(format!(
            "pr_holo_routing_{}.glb",
            std::process::id()
        ));
        std::fs::write(&tmp, build_synthetic_hologram_quad_glb(true, false)).expect("write test glb");

        let globals_layout = test_pbr_globals_layout(&gpu.device);
        let mut pbr = RedeemedPbrGpu::new(&gpu.device, &gpu.queue, &globals_layout, 1);
        let mut overrides = HashMap::new();
        overrides.insert("pr_tsf_korr".to_string(), tmp.clone());
        overrides.insert("pr_solid_npc".to_string(), tmp.clone());
        pbr.load_overrides(&gpu.device, &gpu.queue, &overrides);

        // Compile ALL hologram depth + color pipeline variants (culled/double-sided x normal/Force Sight)
        // under the validation error scope to prove WGSL naga + wgpu layout parity!
        pbr.ensure_hologram_pipelines(
            &gpu.device,
            &[false, true],
            &[(false, false), (false, true), (true, false), (true, true)],
        );
        assert_eq!(pbr.hologram_depth_pipelines.len(), 2);
        assert_eq!(pbr.hologram_color_pipelines.len(), 4);

        let body_ascii = "newmodel pfbam\nbeginmodelgeom pfbam\nnode dummy pfbam\nparent NULL\nendnode\nendmodelgeom pfbam\ndonemodel pfbam\n";
        let body_model = Rc::new(tsl_formats::mdl::Model::parse_ascii(body_ascii.as_bytes()).expect("body mdl"));

        let mut scene = Scene::blank();
        let make_placed = |template: &str, pos: [f32; 3]| Placed {
            kind: ObjectKind::Creature,
            object: None,
            model: "pfbam".into(),
            position: pos,
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: template.into(),
            weapons: Vec::new(),
            client: None,
        };
        let holo_idx = scene.add_instance_for_test(body_model.clone(), make_placed("pr_tsf_korr", [0.0, 0.0, 0.0]), None, false);
        let solid_idx = scene.add_instance_for_test(body_model, make_placed("pr_solid_npc", [1.0, 0.0, 0.0]), None, false);
        scene.instances[holo_idx].force_visible = true;
        scene.instances[solid_idx].force_visible = true;
        scene.gob_flags.hologram = vec![true, false];
        scene.update(0.25);

        let vp = Mat4::perspective_rh(60f32.to_radians(), 1.0, 0.1, 100.0)
            * Mat4::look_at_rh(Vec3::new(0.5, -4.0, 0.8), Vec3::new(0.5, 0.0, 0.8), Vec3::Z);
        let frustum = Frustum::from_view_proj(vp);
        let opts = Options {
            width: 128,
            height: 128,
            samples: 1,
            fog: FogMode::Off,
            gamma: 1.0,
            clear: [0.0, 0.0, 0.0],
            glow: false,
            soft_shadows: false,
        };

        let mut handled = Vec::new();
        pbr.collect_handled_instances(&scene, &mut handled);
        pbr.prepare_frame(&gpu.device, &gpu.queue, &scene, &opts, &frustum, Some(&frustum), 0.0, false);

        assert!(pbr.has_hologram_draws(), "hologram PBR instance must stage hologram draws");
        assert_eq!(pbr.hologram_draw_list.len(), 1, "only hologram instance should be in hologram_draw_list");
        assert_eq!(pbr.hologram_draw_list[0].instance_idx, holo_idx);
        assert!(
            pbr.draw_list.iter().all(|d| d.instance_idx != holo_idx),
            "hologram PBR instance must NEVER be routed into opaque/normal draw_list"
        );
        assert!(
            pbr.shadow_draw_list.iter().all(|d| d.instance_idx != holo_idx),
            "hologram PBR instance must NEVER be routed into shadow_draw_list"
        );
        assert!(
            pbr.draw_list.iter().any(|d| d.instance_idx == solid_idx),
            "normal PBR instance must still route into draw_list"
        );
        assert!(
            pbr.shadow_draw_list.iter().any(|d| d.instance_idx == solid_idx),
            "normal PBR instance must still cast shadows"
        );

        // Verify uploaded PbrDrawUniform sets bit 6 (`PBR_FLAG_HOLOGRAM`) ONLY on the hologram slot!
        let holo_slot = pbr.hologram_draw_list[0].uniform_slot as usize * PBR_DRAW_STRIDE as usize;
        let holo_u: &PbrDrawUniform =
            bytemuck::from_bytes(&pbr.uniform_bytes[holo_slot..holo_slot + size_of::<PbrDrawUniform>()]);
        let holo_flags = (holo_u.hemi_sky[3].max(0.0) + 0.5) as u32;
        assert_ne!(holo_flags & PBR_FLAG_HOLOGRAM, 0, "hologram uniform must set PBR_FLAG_HOLOGRAM (64u)");

        let solid_slot = pbr.draw_list[0].uniform_slot as usize * PBR_DRAW_STRIDE as usize;
        let solid_u: &PbrDrawUniform =
            bytemuck::from_bytes(&pbr.uniform_bytes[solid_slot..solid_slot + size_of::<PbrDrawUniform>()]);
        let solid_flags = (solid_u.hemi_sky[3].max(0.0) + 0.5) as u32;
        assert_eq!(solid_flags & PBR_FLAG_HOLOGRAM, 0, "solid PBR uniform must NOT set PBR_FLAG_HOLOGRAM");

        let val_err = pollster::block_on(gpu.device.pop_error_scope());
        assert!(val_err.is_none(), "expected zero WGSL/wgpu validation errors, got: {val_err:?}");

        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn hologram_pbr_renders_translucent_cyan_scanlines_zero_bleedthrough_and_force_sight() {
        use crate::area::{ObjectKind, Placed};
        use crate::camera::Camera;
        use crate::gpu::{FogMode, Gpu, Options};
        use crate::part_draw::GobSight;

        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let Ok(mut gpu) = pollster::block_on(Gpu::new(&instance, None, 1)) else {
            return;
        };

        let tmp_single = std::env::temp_dir().join(format!(
            "pr_holo_render_single_{}.glb",
            std::process::id()
        ));
        let tmp_double = std::env::temp_dir().join(format!(
            "pr_holo_render_double_{}.glb",
            std::process::id()
        ));
        std::fs::write(&tmp_single, build_synthetic_hologram_quad_glb(true, false)).expect("write single glb");
        std::fs::write(&tmp_double, build_synthetic_hologram_quad_glb(true, true)).expect("write double glb");

        let body_ascii = "newmodel pr_holo_body\nbeginmodelgeom pr_holo_body\nnode dummy pr_holo_body\nparent NULL\nendnode\nendmodelgeom pr_holo_body\ndonemodel pr_holo_body\n";
        let body_model = Rc::new(tsl_formats::mdl::Model::parse_ascii(body_ascii.as_bytes()).expect("body mdl"));

        let mut scene = Scene::blank();
        scene.time = 0.0;
        let placed = Placed {
            kind: ObjectKind::Creature,
            object: None,
            model: "pr_holo_body".into(),
            position: [0.0, 0.0, 0.0],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: "pr_holo_body".into(),
            weapons: Vec::new(),
            client: None,
        };
        let body_idx = scene.add_instance_for_test(body_model, placed, None, false);
        scene.instances[body_idx].force_visible = true;
        scene.gob_flags.hologram = vec![true];
        scene.update(scene.time);

        let cam = Camera::looking_at(Vec3::new(0.0, -2.6, 0.75), Vec3::new(0.0, 0.0, 0.75));
        let make_opts = |clear: [f32; 3]| Options {
            width: 128,
            height: 160,
            samples: 1,
            fog: FogMode::Off,
            gamma: 1.0,
            clear,
            glow: false,
            soft_shadows: false,
        };
        let sample_box = |rgba: &[u8], x0: u32, x1: u32, y0: u32, y1: u32| -> [f32; 3] {
            let (mut r, mut g, mut b, mut n) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = ((y * 128 + x) * 4) as usize;
                    r += rgba[i] as f32 / 255.0;
                    g += rgba[i + 1] as f32 / 255.0;
                    b += rgba[i + 2] as f32 / 255.0;
                    n += 1.0;
                }
            }
            [r / n, g / n, b / n]
        };

        // 1. Single-layer hologram over pitch-black vs warm cockpit background.
        let mut overrides = HashMap::new();
        overrides.insert("pr_holo_body".to_string(), tmp_single.clone());
        gpu.set_redeemed_models(&overrides);
        gpu.load_scene(&scene);
        gpu.frame_effects_mut().force_sight = false;

        let rgba_black_t0 = gpu
            .render_rgba(&scene, &cam, &make_opts([0.0, 0.0, 0.0]), &mut |_, _, _, _| {})
            .expect("render black t0");
        let rgba_cockpit = gpu
            .render_rgba(&scene, &cam, &make_opts([0.28, 0.12, 0.08]), &mut |_, _, _, _| {})
            .expect("render cockpit");

        let black_avg = sample_box(&rgba_black_t0, 48, 80, 52, 108);
        let cockpit_avg = sample_box(&rgba_cockpit, 48, 80, 52, 108);

        // Unmistakable holographic cyan over black (B > G > R) and bloom-safe peak <= 0.72!
        assert!(
            black_avg[2] > black_avg[1] && black_avg[1] > black_avg[0] * 2.2 && black_avg[2] > 0.35,
            "hologram over black must be crisp cyan (B > G >> R), got {black_avg:?}"
        );
        let mut max_chan_over_black = 0.0f32;
        for y in 52..108 {
            for x in 48..80 {
                let i = ((y * 128 + x) * 4) as usize;
                for c in 0..3 {
                    max_chan_over_black = max_chan_over_black.max(rgba_black_t0[i + c] as f32 / 255.0);
                }
            }
        }
        assert!(
            max_chan_over_black <= 0.72,
            "hologram emission over black must stay bloom-safe <= 0.72, peak was {max_chan_over_black:.3}"
        );

        // True ONE, SRC_ALPHA background transmittance (24%..48%): warm cockpit softly shows
        // through without washing out the hologram, and framebuffer alpha stays preserved (255).
        assert!(
            cockpit_avg[0] > black_avg[0] + 0.06 && cockpit_avg[0] < black_avg[0] + 0.16,
            "warm cockpit background must softly show through translucent hologram (24%..48% trans): black={black_avg:?} cockpit={cockpit_avg:?}"
        );
        let center_px = ((80 * 128 + 64) * 4) as usize;
        assert_eq!(
            rgba_cockpit[center_px + 3],
            255,
            "alpha blend (Zero, One) must preserve opaque framebuffer alpha"
        );

        // Verify medium ([0.45, 0.45, 0.45]) and bright ([0.75, 0.72, 0.68]) backgrounds stay
        // unclipped (peak face center < 0.98) while preserving vertical scanline contrast (> 0.05)!
        for (label, bg) in [
            ("medium", [0.45f32, 0.45, 0.45]),
            ("bright", [0.75f32, 0.72, 0.68]),
        ] {
            let rgba_bg = gpu
                .render_rgba(&scene, &cam, &make_opts(bg), &mut |_, _, _, _| {})
                .expect("render over lit bg");
            let avg_bg = sample_box(&rgba_bg, 48, 80, 52, 108);
            assert!(
                avg_bg[2] > avg_bg[1] && avg_bg[1] > avg_bg[0],
                "hologram over {label} bg must retain clear cyan hue (B > G > R), got {avg_bg:?}"
            );
            let mut peak_center = 0.0f32;
            let mut min_b = 1.0f32;
            let mut max_b = 0.0f32;
            for y in 54..106 {
                let row_b = sample_box(&rgba_bg, 56, 72, y, y + 1)[2];
                min_b = min_b.min(row_b);
                max_b = max_b.max(row_b);
                for x in 56..72 {
                    let i = ((y * 128 + x) * 4) as usize;
                    for c in 0..3 {
                        peak_center = peak_center.max(rgba_bg[i + c] as f32 / 255.0);
                    }
                }
            }
            assert!(
                peak_center < 0.98,
                "hologram over {label} bg must not clip face center to 1.00 (peak={peak_center:.3})"
            );
            assert!(
                max_b - min_b > 0.05,
                "hologram over {label} bg must preserve vertical scanline contrast > 0.05 (min={min_b:.3}, max={max_b:.3})"
            );
        }

        // Scanline vertical modulation + time animation check!
        let mut min_row_b = 1.0f32;
        let mut max_row_b = 0.0f32;
        let mut rows_t0 = Vec::new();
        for y in 54..106 {
            let b = sample_box(&rgba_black_t0, 56, 72, y, y + 1)[2];
            min_row_b = min_row_b.min(b);
            max_row_b = max_row_b.max(b);
            rows_t0.push(b);
        }
        assert!(
            max_row_b - min_row_b > 0.08,
            "horizontal scanlines must create visible vertical luminance bands (min={min_row_b:.3}, max={max_row_b:.3})"
        );

        scene.time = 0.30;
        let rgba_black_t1 = gpu
            .render_rgba(&scene, &cam, &make_opts([0.0, 0.0, 0.0]), &mut |_, _, _, _| {})
            .expect("render black t1");
        let mut max_time_delta = 0.0f32;
        for (idx, y) in (54..106).enumerate() {
            let b1 = sample_box(&rgba_black_t1, 56, 72, y, y + 1)[2];
            max_time_delta = max_time_delta.max((b1 - rows_t0[idx]).abs());
        }
        assert!(
            max_time_delta > 0.05,
            "scanlines must animate smoothly with globals.misc.x (max delta={max_time_delta:.3})"
        );

        // 2. Two-layer overlapping hologram quad: Pass 1 depth pre-pass prevents back-layer bleed-through!
        scene.time = 0.0;
        overrides.insert("pr_holo_body".to_string(), tmp_double.clone());
        gpu.set_redeemed_models(&overrides);
        gpu.load_scene(&scene);
        let rgba_double_black = gpu
            .render_rgba(&scene, &cam, &make_opts([0.0, 0.0, 0.0]), &mut |_, _, _, _| {})
            .expect("render double black");
        let double_avg = sample_box(&rgba_double_black, 48, 80, 52, 108);
        for c in 0..3 {
            assert!(
                (double_avg[c] - black_avg[c]).abs() < 0.015,
                "Pass 1 depth pre-pass must prevent back-layer double-blending! single={black_avg:?} double={double_avg:?}"
            );
        }

        // 3. Force Sight (`globals.misc.z > 0.5`) smoothly applies Force Sight highlight (`SRC_ALPHA, ONE`)!
        scene.time = 0.512;
        gpu.frame_effects_mut().force_sight = true;
        scene.gob_flags.sight = vec![Some(GobSight::creature(0, 6))];
        let rgba_fs_ds = gpu
            .render_rgba(&scene, &cam, &make_opts([0.02, 0.02, 0.02]), &mut |_, _, _, _| {})
            .expect("render force sight dark side");
        let fs_ds = sample_box(&rgba_fs_ds, 48, 80, 52, 108);
        assert!(
            fs_ds[0] > 0.30 && fs_ds[0] > fs_ds[1] * 3.0 && fs_ds[0] > fs_ds[2] * 3.0,
            "dark-side hologram in Force Sight must glow red, got {fs_ds:?}"
        );

        scene.gob_flags.sight = vec![Some(GobSight::creature(50, 5))];
        let rgba_fs_droid = gpu
            .render_rgba(&scene, &cam, &make_opts([0.02, 0.02, 0.02]), &mut |_, _, _, _| {})
            .expect("render force sight droid");
        let fs_droid = sample_box(&rgba_fs_droid, 48, 80, 52, 108);
        assert!(
            fs_droid[0] > 0.15
                && (fs_droid[0] - fs_droid[1]).abs() < 0.02
                && (fs_droid[1] - fs_droid[2]).abs() < 0.02,
            "non-highlighted hologram in Force Sight must render monochrome, got {fs_droid:?}"
        );

        let _ = std::fs::remove_file(&tmp_single);
        let _ = std::fs::remove_file(&tmp_double);
    }

    #[test]
    fn hologram_pbr_skinned_meilin_korr_glb_renders_with_zero_shadows_and_zero_validation_errors() {
        use crate::area::{ObjectKind, Placed};
        use crate::camera::Camera;
        use crate::gpu::{FogMode, Frustum, Gpu, Options};

        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let Ok(mut gpu) = pollster::block_on(Gpu::new(&instance, None, 1)) else {
            return;
        };

        gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);

        // 1. Always verify a skinned PBR GLB routes exclusively to hologram pass (zero shadows, zero opaque).
        let tmp_skinned = std::env::temp_dir().join(format!(
            "pr_holo_skinned_{}.glb",
            std::process::id()
        ));
        std::fs::write(&tmp_skinned, build_synthetic_tier3_glb(true)).expect("write skinned glb");

        let body_ascii = "newmodel pfbam\nbeginmodelgeom pfbam\nnode dummy pfbam\nparent NULL\nendnode\nnode dummy rootdummy\nparent pfbam\nendnode\nnode dummy torso_g\nparent rootdummy\nposition 0.0 0.0 1.0\nendnode\nnode dummy headhook\nparent torso_g\nposition 0.0 0.0 0.45\nendnode\nendmodelgeom pfbam\ndonemodel pfbam\n";
        let head_ascii = "newmodel pfhb01\nbeginmodelgeom pfhb01\nnode dummy pfhb01\nparent NULL\nendnode\nendmodelgeom pfhb01\ndonemodel pfhb01\n";
        let body_model = Rc::new(tsl_formats::mdl::Model::parse_ascii(body_ascii.as_bytes()).expect("body mdl"));
        let head_model = Rc::new(tsl_formats::mdl::Model::parse_ascii(head_ascii.as_bytes()).expect("head mdl"));

        let mut scene = Scene::blank();
        scene.time = 0.4;
        let placed_body = Placed {
            kind: ObjectKind::Creature,
            object: None,
            model: "pfbam".into(),
            position: [0.0, 0.0, 0.0],
            facing: 0.0,
            head: Some("pfhb01".into()),
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: "pr_tsf_korr".into(),
            weapons: Vec::new(),
            client: None,
        };
        let placed_head = Placed {
            kind: ObjectKind::Creature,
            object: None,
            model: "pfhb01".into(),
            position: [0.0, 0.0, 0.0],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: "pr_tsf_korr".into(),
            weapons: Vec::new(),
            client: None,
        };
        let body_idx = scene.add_instance_for_test(body_model, placed_body, None, false);
        let head_idx = scene.add_instance_for_test(head_model, placed_head, Some((body_idx, 3)), false);
        scene.instances[body_idx].force_visible = true;
        scene.instances[head_idx].force_visible = true;
        scene.gob_flags.hologram = vec![true, true];
        scene.update(scene.time);

        let globals_layout = test_pbr_globals_layout(&gpu.device);
        let mut pbr = RedeemedPbrGpu::new(&gpu.device, &gpu.queue, &globals_layout, 1);
        let mut overrides = HashMap::new();
        overrides.insert("pr_tsf_korr".to_string(), tmp_skinned.clone());
        pbr.load_overrides(&gpu.device, &gpu.queue, &overrides);

        let vp = Mat4::perspective_rh(60f32.to_radians(), 1.0, 0.1, 100.0)
            * Mat4::look_at_rh(Vec3::new(0.0, -3.2, 0.9), Vec3::new(0.0, 0.0, 0.9), Vec3::Z);
        let frustum = Frustum::from_view_proj(vp);
        let opts = Options {
            width: 128,
            height: 160,
            samples: 1,
            fog: FogMode::Off,
            gamma: 1.0,
            clear: [0.0, 0.0, 0.0],
            glow: false,
            soft_shadows: false,
        };

        let mut handled = Vec::new();
        pbr.collect_handled_instances(&scene, &mut handled);
        assert!(handled[body_idx]);
        pbr.prepare_frame(&gpu.device, &gpu.queue, &scene, &opts, &frustum, Some(&frustum), 0.0, false);
        assert!(pbr.has_hologram_draws(), "skinned hologram PBR must stage hologram draws");
        assert!(pbr.draw_list.is_empty(), "skinned hologram PBR must not draw in opaque pass");
        assert!(pbr.shadow_draw_list.is_empty(), "skinned hologram PBR must cast zero shadows");
        assert_eq!(pbr.last_stats.shadow_draws, 0);

        // 2. Also validate real `pack/models/pr_npc_meilin_korr.glb` (includes_head + alpha-mask hair/lashes)!
        if let Some(pack_dir) = discover_test_pack_dir() {
            let korr_glb = pack_dir.join("models").join("pr_npc_meilin_korr.glb");
            if korr_glb.is_file() {
                let mut korr_ov = HashMap::new();
                korr_ov.insert("pr_tsf_korr".to_string(), korr_glb);
                pbr.load_overrides(&gpu.device, &gpu.queue, &korr_ov);
                pbr.collect_handled_instances(&scene, &mut handled);
                assert_eq!(
                    handled,
                    vec![true, true],
                    "pr_npc_meilin_korr.glb (includes_head=true) must handle hologram body AND hide attached headhook"
                );
                pbr.prepare_frame(&gpu.device, &gpu.queue, &scene, &opts, &frustum, Some(&frustum), 0.0, false);
                assert!(
                    pbr.hologram_draw_list.len() >= 6,
                    "expected all Mei-Lin Korr primitives in hologram_draw_list, got {}",
                    pbr.hologram_draw_list.len()
                );
                assert!(pbr.draw_list.is_empty());
                assert!(pbr.shadow_draw_list.is_empty());
                assert!(
                    pbr.hologram_depth_pipelines.contains_key(&false)
                        && pbr.hologram_depth_pipelines.contains_key(&true),
                    "Mei-Lin Korr must compile both culled and double-sided hologram depth pre-pass pipelines"
                );

                // Full offscreen render of `pr_npc_meilin_korr.glb` as a cyan hologram!
                gpu.set_redeemed_models(&korr_ov);
                gpu.load_scene(&scene);
                let cam = Camera::looking_at(Vec3::new(0.0, -2.4, 1.05), Vec3::new(0.0, 0.0, 1.05));
                let rgba = gpu.render_rgba(&scene, &cam, &opts, &mut |_, _, _, _| {}).expect("render Mei-Lin hologram");
                let mut cyan_pixels = 0usize;
                for px in rgba.chunks_exact(4) {
                    if px[2] > 60 && px[2] > px[1] && px[1] > px[0] {
                        cyan_pixels += 1;
                    }
                }
                assert!(
                    cyan_pixels > 50,
                    "expected visible cyan hologram silhouette for pr_npc_meilin_korr.glb, got {cyan_pixels} cyan px"
                );
            }
        }

        let val_err = pollster::block_on(gpu.device.pop_error_scope());
        assert!(val_err.is_none(), "expected zero WGSL/wgpu validation errors, got: {val_err:?}");

        let _ = std::fs::remove_file(&tmp_skinned);
    }

    /// Builds a synthetic double-sided unskinned emissive PBR skybox quad/dome GLB positioned at
    /// `y = y_dist` (e.g. `90.0 m`, matching `pr_tel_ascent_sky.glb`'s `R = 90 m` radius &
    /// `emissiveFactor = [0.72, 0.72, 0.72]` + `doubleSided: true`).
    fn build_synthetic_emissive_quad_glb(
        x_min: f32,
        x_max: f32,
        y_dist: f32,
        z_min: f32,
        z_max: f32,
        rgba: [u8; 4],
        emissive_factor: [f32; 3],
    ) -> Vec<u8> {
        let mut bin: Vec<u8> = Vec::new();
        let mut push_bin = |data: &[u8]| -> (usize, usize) {
            pad4(&mut bin, 0);
            let off = bin.len();
            bin.extend_from_slice(data);
            (off, data.len())
        };
        let positions: [[f32; 3]; 4] = [
            [x_min, y_dist, z_min],
            [x_max, y_dist, z_min],
            [x_max, y_dist, z_max],
            [x_min, y_dist, z_max],
        ];
        // Intentionally point normals +Y (inward-facing opposite camera) to prove `doubleSided: true`
        // renders cleanly from inside the dome with zero backface culling!
        let normals: [[f32; 3]; 4] = [[0.0, 1.0, 0.0]; 4];
        let uvs: [[f32; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let indices: [u16; 6] = [0, 2, 1, 0, 3, 2];
        let tex_png = encode_png_2x2(&[
            rgba[0], rgba[1], rgba[2], rgba[3], rgba[0], rgba[1], rgba[2], rgba[3],
            rgba[0], rgba[1], rgba[2], rgba[3], rgba[0], rgba[1], rgba[2], rgba[3],
        ]);
        let (bv_pos_off, bv_pos_len) = push_bin(bytemuck::cast_slice(&positions));
        let (bv_nrm_off, bv_nrm_len) = push_bin(bytemuck::cast_slice(&normals));
        let (bv_uv_off, bv_uv_len) = push_bin(bytemuck::cast_slice(&uvs));
        let (bv_idx_off, bv_idx_len) = push_bin(bytemuck::cast_slice(&indices));
        let (bv_img_off, bv_img_len) = push_bin(&tex_png);
        pad4(&mut bin, 0);

        let json = format!(
            r#"{{
              "asset": {{"version": "2.0", "extras": {{"odyssey_z_up": true}}}},
              "scene": 0,
              "scenes": [{{"nodes": [0]}}],
              "nodes": [{{"name": "sky_quad", "mesh": 0}}],
              "meshes": [{{
                "name": "sky_mesh",
                "primitives": [{{
                  "attributes": {{"POSITION": 0, "NORMAL": 1, "TEXCOORD_0": 2}},
                  "indices": 3,
                  "material": 0
                }}]
              }}],
              "materials": [{{
                "name": "sky_mat",
                "emissiveFactor": [{er}, {eg}, {eb}],
                "emissiveTexture": {{"index": 0}},
                "pbrMetallicRoughness": {{
                  "baseColorFactor": [1.0, 1.0, 1.0, 1.0],
                  "metallicFactor": 0.0,
                  "roughnessFactor": 1.0,
                  "baseColorTexture": {{"index": 0}}
                }},
                "alphaMode": "OPAQUE",
                "doubleSided": true
              }}],
              "textures": [{{"source": 0}}],
              "images": [{{"bufferView": 4, "mimeType": "image/png"}}],
              "buffers": [{{"byteLength": {bin_len}}}],
              "bufferViews": [
                {{"buffer": 0, "byteOffset": {bv_pos_off}, "byteLength": {bv_pos_len}}},
                {{"buffer": 0, "byteOffset": {bv_nrm_off}, "byteLength": {bv_nrm_len}}},
                {{"buffer": 0, "byteOffset": {bv_uv_off}, "byteLength": {bv_uv_len}}},
                {{"buffer": 0, "byteOffset": {bv_idx_off}, "byteLength": {bv_idx_len}}},
                {{"buffer": 0, "byteOffset": {bv_img_off}, "byteLength": {bv_img_len}}}
              ],
              "accessors": [
                {{"bufferView": 0, "componentType": 5126, "count": 4, "type": "VEC3", "min": [{x_min}, {y_dist}, {z_min}], "max": [{x_max}, {y_dist}, {z_max}]}},
                {{"bufferView": 1, "componentType": 5126, "count": 4, "type": "VEC3"}},
                {{"bufferView": 2, "componentType": 5126, "count": 4, "type": "VEC2"}},
                {{"bufferView": 3, "componentType": 5123, "count": 6, "type": "SCALAR"}}
              ]
            }}"#,
            er = emissive_factor[0],
            eg = emissive_factor[1],
            eb = emissive_factor[2],
            bin_len = bin.len(),
        );
        let mut json_bytes = json.into_bytes();
        pad4(&mut json_bytes, b' ');
        let total = 12 + 8 + json_bytes.len() + 8 + bin.len();
        let mut out = Vec::with_capacity(total);
        out.extend_from_slice(&GLB_MAGIC.to_le_bytes());
        out.extend_from_slice(&GLB_VERSION_2.to_le_bytes());
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(&CHUNK_JSON.to_le_bytes());
        out.extend_from_slice(&json_bytes);
        out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
        out.extend_from_slice(&CHUNK_BIN.to_le_bytes());
        out.extend_from_slice(&bin);
        out
    }

    fn make_solid_loaded_texture(name: &str, rgba: [u8; 4]) -> Rc<crate::resources::LoadedTexture> {
        Rc::new(crate::resources::LoadedTexture {
            name: name.into(),
            has_alpha: rgba[3] < 255,
            alpha_mean: rgba[3] as f32 / 255.0,
            texture: tsl_formats::texture::Texture {
                width: 1,
                height: 1,
                format: tsl_formats::texture::PixelFormat::Rgba,
                layers: vec![vec![vec![rgba[0], rgba[1], rgba[2], rgba[3]]]],
                cube: false,
                txi: None,
                alpha_test: 0.0,
            },
            txi: tsl_formats::txi::Txi::default(),
        })
    }

    fn make_quad_geometry(x_min: f32, x_max: f32, y: f32, z_min: f32, z_max: f32) -> crate::scene::Geometry {
        crate::scene::Geometry {
            positions: vec![
                [x_min, y, z_min],
                [x_max, y, z_min],
                [x_max, y, z_max],
                [x_min, y, z_max],
            ],
            normals: vec![[0.0, -1.0, 0.0]; 4],
            uv0: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
            uv1: vec![[0.0, 0.0]; 4],
            indices: vec![0, 1, 2, 0, 2, 3],
        }
    }

    #[test]
    fn pbr_skybox_stage0_renders_behind_cockpit_glass_unfogged_and_unshadowed() {
        use crate::area::{ObjectKind, Placed};
        use crate::camera::Camera;
        use crate::gpu::{FogMode, Frustum, Gpu, Options};

        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let Ok(mut gpu) = pollster::block_on(Gpu::new(&instance, None, 1)) else {
            return;
        };

        gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);

        let tmp_sky = std::env::temp_dir().join(format!(
            "pr_tel_ascent_sky_test_{}.glb",
            std::process::id()
        ));
        // Double-sided inward-facing R=90m emissive cobalt-cyan skybox dome (matches pr_tel_ascent_sky.glb).
        std::fs::write(
            &tmp_sky,
            build_synthetic_emissive_quad_glb(-120.0, 120.0, 90.0, -120.0, 120.0, [45, 165, 245, 255], [0.72; 3]),
        )
        .expect("write test skybox glb");

        let mut scene = Scene::blank();
        // Dense blinding bright-red fog at 1..8m to prove Stage 0 PBR skybox at R=90m is 100% unfogged!
        scene.lighting.fog_on = true;
        scene.lighting.fog_near = 1.0;
        scene.lighting.fog_far = 8.0;
        scene.lighting.fog_colour = [0.95, 0.08, 0.08];
        scene.lighting.sun_map_enabled = true;
        scene.lighting.sun_intensity = 1.0;

        // 1. Spawn `pr_tel_ascent_sky` as a zero-geometry synthetic Placeable anchor (exact pattern
        //    used by `env_overhaul::apply_room_replacements_list` for `pr_tel_ascent_sky`!).
        let sky_placed = Placed {
            kind: ObjectKind::Placeable,
            object: None,
            model: "pr_tel_ascent_sky".into(),
            position: [0.0, 0.0, 0.0],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: "pr_tel_ascent_sky".into(),
            weapons: Vec::new(),
            client: None,
        };
        let sky_inst = scene.add_synthetic_item(
            "pr_tel_ascent_sky",
            sky_placed,
            crate::scene::Geometry::default(),
            crate::scene::Material::default(),
            true,
            true,
            false,
        );
        assert!(scene.instance_is_skybox_bg(sky_inst));

        // 2. Stage 1 static room (`003eboq`-style) with BOTH:
        //    - Left-side opaque dark-red cockpit bulkhead (`x = -3.0..-0.55`, `y = 2.5`)
        //    - Right-side translucent emerald cockpit windshield `Plane06` (`x = +0.45..+3.0`, `y = 2.5`,
        //      `Blend::Normal`, `alpha = 0.30`, `depth_write_enabled = true`!)
        let room_ascii = "newmodel 003eboq\nbeginmodelgeom 003eboq\nnode dummy 003eboq\nparent NULL\nendnode\nendmodelgeom 003eboq\ndonemodel 003eboq\n";
        let room_model = Rc::new(tsl_formats::mdl::Model::parse_ascii(room_ascii.as_bytes()).expect("room mdl"));
        let room_placed = Placed {
            kind: ObjectKind::Room,
            object: None,
            model: "003eboq".into(),
            position: [0.0, 0.0, 0.0],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: "003eboq".into(),
            weapons: Vec::new(),
            client: None,
        };
        let room_inst = scene.add_instance_for_test(room_model, room_placed, None, false);
        scene.instances[room_inst].force_visible = true;

        // Left opaque cockpit bulkhead
        scene.items.push(crate::scene::DrawItem {
            instance: room_inst,
            node: 0,
            name: "cockpit_frame".into(),
            geometry: Rc::new(make_quad_geometry(-3.0, -0.55, 2.5, -2.0, 4.0)),
            skin: None,
            material: crate::scene::Material {
                diffuse: Vec3::ONE,
                ambient: Vec3::ONE,
                self_illum: Vec3::ONE,
                diffuse_texture: Some(make_solid_loaded_texture("frame_red", [165, 38, 32, 255])),
                blending: crate::scene::Blend::Opaque,
                receive_sun_shadow: false,
                ..Default::default()
            },
            is_object: false,
            tweak: None,
            affected_by_fog: false,
            grass: None,
            dangly: None,
            is_skybox_bg: false,
        });
        // Right translucent `Plane06` windshield glass (Stage 1 `Blend::Normal` with depth_write = true!)
        scene.items.push(crate::scene::DrawItem {
            instance: room_inst,
            node: 0,
            name: "Plane06".into(),
            geometry: Rc::new(make_quad_geometry(0.45, 3.0, 2.5, -2.0, 4.0)),
            skin: None,
            material: crate::scene::Material {
                diffuse: Vec3::ONE,
                ambient: Vec3::ONE,
                self_illum: Vec3::ONE,
                alpha: 0.30,
                diffuse_texture: Some(make_solid_loaded_texture("glass_tint", [55, 225, 115, 255])),
                blending: crate::scene::Blend::Normal,
                receive_sun_shadow: false,
                ..Default::default()
            },
            is_object: false,
            tweak: None,
            affected_by_fog: false,
            grass: None,
            dangly: None,
            is_skybox_bg: false,
        });
        scene.update(0.0);

        let cam = Camera::looking_at(Vec3::new(0.0, 0.0, 1.0), Vec3::new(0.0, 10.0, 1.0));
        let opts = Options {
            width: 128,
            height: 128,
            samples: 1,
            fog: FogMode::Game,
            gamma: 1.0,
            clear: [0.02, 0.02, 0.03],
            glow: false,
            soft_shadows: false,
        };

        // 3. Direct RedeemedPbrGpu routing & uniform bit verification (also verify zero-geometry
        //    non-skybox synthetic anchor with `affected_by_fog = false` clears PBR_FLAG_FOG!).
        let unfogged_anchor_placed = Placed {
            kind: ObjectKind::Placeable,
            object: None,
            model: "pr_unfogged_anchor".into(),
            position: [0.0, 4.0, 1.0],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: "pr_unfogged_anchor".into(),
            weapons: Vec::new(),
            client: None,
        };
        let unfogged_anchor_inst = scene.add_synthetic_item(
            "pr_unfogged_anchor",
            unfogged_anchor_placed,
            crate::scene::Geometry::default(),
            crate::scene::Material::default(),
            false,
            true,
            false,
        );
        assert!(
            !scene.instance_affected_by_fog(unfogged_anchor_inst),
            "zero-geometry synthetic PBR anchor with affected_by_fog=false must report instance_affected_by_fog == false"
        );
        scene.update(0.0);

        let globals_layout = test_pbr_globals_layout(&gpu.device);
        let mut pbr = RedeemedPbrGpu::new(&gpu.device, &gpu.queue, &globals_layout, 1);
        let mut overrides = HashMap::new();
        overrides.insert("pr_tel_ascent_sky".to_string(), tmp_sky.clone());
        overrides.insert("pr_unfogged_anchor".to_string(), tmp_sky.clone());
        pbr.load_overrides(&gpu.device, &gpu.queue, &overrides);

        let vp = cam.projection(1.0) * cam.view();
        let frustum = Frustum::from_view_proj(vp);
        let mut handled = Vec::new();
        pbr.collect_handled_instances(&scene, &mut handled);
        assert!(handled[sky_inst], "PBR skybox instance must be handled");
        pbr.prepare_frame(&gpu.device, &gpu.queue, &scene, &opts, &frustum, Some(&frustum), 0.0, false);

        assert!(pbr.has_skybox_draws(), "PBR skybox must stage Stage 0 skybox draws");
        assert_eq!(pbr.skybox_draw_list.len(), 1);
        assert!(
            pbr.draw_list.iter().all(|d| d.instance_idx != sky_inst),
            "PBR skybox must NEVER draw in post-room main draw_list"
        );
        assert!(
            pbr.shadow_draw_list.iter().all(|d| d.instance_idx != sky_inst),
            "PBR skybox must NEVER cast shadows"
        );
        let anchor_draw = pbr
            .draw_list
            .iter()
            .find(|d| d.instance_idx == unfogged_anchor_inst)
            .expect("zero-geometry non-skybox anchor must draw in main draw_list");
        let anchor_slot = anchor_draw.uniform_slot as usize * PBR_DRAW_STRIDE as usize;
        let anchor_u: &PbrDrawUniform =
            bytemuck::from_bytes(&pbr.uniform_bytes[anchor_slot..anchor_slot + size_of::<PbrDrawUniform>()]);
        let anchor_flags = (anchor_u.hemi_sky[3].max(0.0) + 0.5) as u32;
        assert_eq!(
            anchor_flags & PBR_FLAG_FOG,
            0,
            "zero-geometry synthetic PBR anchor with affected_by_fog=false must pack PBR_FLAG_FOG == 0"
        );
        assert_eq!(
            anchor_flags & PBR_FLAG_SKYBOX,
            0,
            "non-skybox unfogged anchor must NOT set PBR_FLAG_SKYBOX"
        );
        // Hide the non-skybox test anchor before the pixel render check so only the skybox & cockpit render.
        scene.instances[unfogged_anchor_inst].hidden = true;
        overrides.remove("pr_unfogged_anchor");

        let sky_slot = pbr.skybox_draw_list[0].uniform_slot as usize * PBR_DRAW_STRIDE as usize;
        let sky_u: &PbrDrawUniform =
            bytemuck::from_bytes(&pbr.uniform_bytes[sky_slot..sky_slot + size_of::<PbrDrawUniform>()]);
        let sky_flags = (sky_u.hemi_sky[3].max(0.0) + 0.5) as u32;
        assert_ne!(sky_flags & PBR_FLAG_SKYBOX, 0, "PBR skybox uniform must set PBR_FLAG_SKYBOX (128u)");
        assert_eq!(sky_flags & PBR_FLAG_FOG, 0, "PBR skybox uniform must clear PBR_FLAG_FOG");

        // 4. Full offscreen DX12 GPU pixel verification!
        gpu.set_redeemed_models(&overrides);
        gpu.load_scene(&scene);
        let rgba = gpu.render_rgba(&scene, &cam, &opts, &mut |_, _, _, _| {}).expect("render_rgba");

        let sample_box = |buf: &[u8], x0: u32, x1: u32, y0: u32, y1: u32| -> [f32; 3] {
            let (mut r, mut g, mut b, mut n) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = ((y * 128 + x) * 4) as usize;
                    r += buf[i] as f32 / 255.0;
                    g += buf[i + 1] as f32 / 255.0;
                    b += buf[i + 2] as f32 / 255.0;
                    n += 1.0;
                }
            }
            [r / n, g / n, b / n]
        };

        // Left: Stage 1 opaque red-brown cockpit bulkhead draws IN FRONT of Stage 0 PBR skybox.
        let left_frame = sample_box(&rgba, 8, 28, 48, 80);
        assert!(
            left_frame[0] > 0.50 && left_frame[0] > left_frame[2] * 2.0,
            "opaque Stage 1 cockpit bulkhead must occlude Stage 0 skybox on left, got {left_frame:?}"
        );

        // Center: unobstructed R=90m Stage 0 PBR skybox is crisp cobalt-cyan and 100% UNFOGGED (NOT red fog!).
        let center_sky = sample_box(&rgba, 50, 74, 48, 80);
        assert!(
            center_sky[2] > 0.70 && center_sky[1] > 0.45 && center_sky[0] < 0.25,
            "R=90m PBR skybox must render rich unfogged cobalt-cyan in center gap, got {center_sky:?}"
        );

        // Right: translucent Stage 1 `Plane06` cockpit glass (depth_write=true!) MUST blend OVER the
        // Stage 0 PBR skybox instead of depth-occluding it!
        let right_glass = sample_box(&rgba, 96, 120, 48, 80);
        assert!(
            right_glass[2] > 0.50 && right_glass[1] > center_sky[1] + 0.04,
            "Stage 0 PBR skybox must remain visibly rendered THROUGH translucent Plane06 cockpit glass: center={center_sky:?} right_glass={right_glass:?}"
        );

        let val_err = pollster::block_on(gpu.device.pop_error_scope());
        assert!(val_err.is_none(), "expected zero WGSL/wgpu validation errors, got: {val_err:?}");

        let _ = std::fs::remove_file(&tmp_sky);
    }

    #[test]
    fn live_scene_item_hidden_toggles_vanilla_and_pbr_without_mutating_geometry() {
        use crate::area::{ObjectKind, Placed};
        use crate::camera::Camera;
        use crate::gpu::{FogMode, Gpu, Options};

        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let Ok(mut gpu) = pollster::block_on(Gpu::new(&instance, None, 1)) else {
            return;
        };

        let tmp_pbr = std::env::temp_dir().join(format!(
            "pr_live_hide_pbr_{}.glb",
            std::process::id()
        ));
        let tmp_sky = std::env::temp_dir().join(format!(
            "pr_live_hide_sky_{}.glb",
            std::process::id()
        ));
        std::fs::write(
            &tmp_pbr,
            build_synthetic_emissive_quad_glb(0.55, 2.2, 3.0, -2.0, 4.0, [40, 120, 245, 255], [0.85; 3]),
        )
        .expect("write pbr glb");
        std::fs::write(
            &tmp_sky,
            build_synthetic_emissive_quad_glb(-120.0, 120.0, 90.0, -120.0, 120.0, [35, 195, 245, 255], [0.72; 3]),
        )
        .expect("write sky glb");

        let mut scene = Scene::blank();

        // 1. Single vanilla room `003eboq` holding BOTH `skybox_262TEL` (item 0, Stage 0) and
        //    `Plane06` (item 1, Stage 1 left) so we prove hiding item 0 preserves item 1!
        let room_ascii = "newmodel 003eboq\nbeginmodelgeom 003eboq\nnode dummy 003eboq\nparent NULL\nendnode\nendmodelgeom 003eboq\ndonemodel 003eboq\n";
        let room_model = Rc::new(tsl_formats::mdl::Model::parse_ascii(room_ascii.as_bytes()).expect("room mdl"));
        let room_placed = Placed {
            kind: ObjectKind::Room,
            object: None,
            model: "003eboq".into(),
            position: [0.0, 0.0, 0.0],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: "003eboq".into(),
            weapons: Vec::new(),
            client: None,
        };
        let room_inst = scene.add_instance_for_test(room_model, room_placed, None, false);
        scene.instances[room_inst].force_visible = true;

        let van_sky_item = scene.items.len();
        scene.items.push(crate::scene::DrawItem {
            instance: room_inst,
            node: 0,
            name: "skybox_262TEL".into(),
            geometry: Rc::new(make_quad_geometry(-30.0, 30.0, 20.0, -30.0, 30.0)),
            skin: None,
            material: crate::scene::Material {
                diffuse: Vec3::ONE,
                ambient: Vec3::ONE,
                self_illum: Vec3::ONE,
                diffuse_texture: Some(make_solid_loaded_texture("van_yellow", [235, 215, 35, 255])),
                blending: crate::scene::Blend::Normal,
                background: true,
                receive_sun_shadow: false,
                ..Default::default()
            },
            is_object: false,
            tweak: None,
            affected_by_fog: false,
            grass: None,
            dangly: None,
            is_skybox_bg: true,
        });
        scene.items.push(crate::scene::DrawItem {
            instance: room_inst,
            node: 0,
            name: "Plane06".into(),
            geometry: Rc::new(make_quad_geometry(-3.0, -0.55, 2.5, -2.0, 4.0)),
            skin: None,
            material: crate::scene::Material {
                diffuse: Vec3::ONE,
                ambient: Vec3::ONE,
                self_illum: Vec3::ONE,
                diffuse_texture: Some(make_solid_loaded_texture("plane_green", [35, 220, 55, 255])),
                blending: crate::scene::Blend::Opaque,
                receive_sun_shadow: false,
                ..Default::default()
            },
            is_object: false,
            tweak: None,
            affected_by_fog: false,
            grass: None,
            dangly: None,
            is_skybox_bg: false,
        });

        // 2. PBR item with a dummy DrawItem (item 2) on the right side.
        let pbr_placed = Placed {
            kind: ObjectKind::Placeable,
            object: None,
            model: "pr_live_hide_pbr".into(),
            position: [0.0, 0.0, 0.0],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: "pr_live_hide_pbr".into(),
            weapons: Vec::new(),
            client: None,
        };
        let pbr_item = scene.items.len();
        let _pbr_inst = scene.add_synthetic_item(
            "pr_live_hide_pbr",
            pbr_placed,
            make_quad_geometry(0.55, 2.2, 3.0, -2.0, 4.0),
            crate::scene::Material::default(),
            false,
            true,
            false,
        );

        // 3. Stage 0 PBR skybox (`pr_tel_ascent_sky`), initially hidden so vanilla skybox shows first.
        let sky_placed = Placed {
            kind: ObjectKind::Placeable,
            object: None,
            model: "pr_tel_ascent_sky".into(),
            position: [0.0, 0.0, 0.0],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: "pr_tel_ascent_sky".into(),
            weapons: Vec::new(),
            client: None,
        };
        let sky_inst = scene.add_synthetic_item(
            "pr_tel_ascent_sky",
            sky_placed,
            crate::scene::Geometry::default(),
            crate::scene::Material::default(),
            true,
            true,
            false,
        );
        scene.instances[sky_inst].hidden = true;
        scene.update(0.0);

        let mut overrides = HashMap::new();
        overrides.insert("pr_live_hide_pbr".to_string(), tmp_pbr.clone());
        overrides.insert("pr_tel_ascent_sky".to_string(), tmp_sky.clone());
        gpu.set_redeemed_models(&overrides);
        gpu.load_scene(&scene);

        let cam = Camera::looking_at(Vec3::new(0.0, 0.0, 1.0), Vec3::new(0.0, 10.0, 1.0));
        let opts = Options {
            width: 128,
            height: 128,
            samples: 1,
            fog: FogMode::Off,
            gamma: 1.0,
            clear: [0.04, 0.04, 0.06],
            glow: false,
            soft_shadows: false,
        };
        let sample_box = |buf: &[u8], x0: u32, x1: u32, y0: u32, y1: u32| -> [f32; 3] {
            let (mut r, mut g, mut b, mut n) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = ((y * 128 + x) * 4) as usize;
                    r += buf[i] as f32 / 255.0;
                    g += buf[i + 1] as f32 / 255.0;
                    b += buf[i + 2] as f32 / 255.0;
                    n += 1.0;
                }
            }
            [r / n, g / n, b / n]
        };

        // Frame 1: ALL visible -> left green Plane06, center yellow vanilla skybox, right blue PBR item.
        let f1 = gpu.render_rgba(&scene, &cam, &opts, &mut |_, _, _, _| {}).expect("f1");
        let f1_left = sample_box(&f1, 8, 28, 48, 80);
        let f1_mid = sample_box(&f1, 50, 74, 48, 80);
        let f1_right = sample_box(&f1, 96, 120, 48, 80);
        assert!(f1_left[1] > 0.70 && f1_left[0] < 0.25, "left Plane06 must be green, got {f1_left:?}");
        assert!(f1_mid[0] > 0.75 && f1_mid[1] > 0.70 && f1_mid[2] < 0.25, "center vanilla sky must be yellow, got {f1_mid:?}");
        assert!(f1_right[2] > 0.65 && f1_right[0] < 0.30, "right PBR item must be blue, got {f1_right:?}");

        // Frame 2: Live toggle `set_item_hidden(true)` on vanilla skybox AND PBR item (NO `load_scene`,
        // NO Geometry mutation!): Plane06 on the same room stays green while center & right drop to clear!
        assert_eq!(scene.hidden_item_count(), 0);
        scene.set_item_hidden(van_sky_item, true);
        scene.set_item_hidden(van_sky_item, true); // idempotent double-hide must not double-count
        scene.set_item_hidden(pbr_item, true);
        assert_eq!(scene.hidden_item_count(), 2);
        assert_eq!(scene.items[van_sky_item].geometry.indices.len(), 6, "Geometry must NOT be mutated");
        assert!(scene.item_hidden(van_sky_item));
        assert!(scene.instance_all_items_hidden(scene.items[pbr_item].instance));

        let f2 = gpu.render_rgba(&scene, &cam, &opts, &mut |_, _, _, _| {}).expect("f2");
        let f2_left = sample_box(&f2, 8, 28, 48, 80);
        let f2_mid = sample_box(&f2, 50, 74, 48, 80);
        let f2_right = sample_box(&f2, 96, 120, 48, 80);
        assert!(f2_left[1] > 0.70, "Plane06 on same 003eboq room must stay visible, got {f2_left:?}");
        assert!(f2_mid[0] < 0.08 && f2_mid[1] < 0.08 && f2_mid[2] < 0.10, "hidden vanilla skybox must clear to bg, got {f2_mid:?}");
        assert!(f2_right[0] < 0.08 && f2_right[1] < 0.08 && f2_right[2] < 0.10, "hidden PBR item must clear to bg, got {f2_right:?}");

        // Frame 3: Live restore `set_item_hidden(false)` (NO `load_scene`!) -> BOTH immediately reappear
        // AND `hidden_item_count()` returns strictly to 0 (O(1) short-circuit, zero sticky scan!).
        scene.set_item_hidden(van_sky_item, false);
        scene.set_item_hidden(van_sky_item, false); // idempotent double-show must not underflow
        scene.set_item_hidden(pbr_item, false);
        assert_eq!(
            scene.hidden_item_count(),
            0,
            "hidden_item_count must drop back to 0 after restore so O(1) short-circuit remains active"
        );
        assert!(!scene.instance_all_items_hidden(scene.items[pbr_item].instance));
        let f3 = gpu.render_rgba(&scene, &cam, &opts, &mut |_, _, _, _| {}).expect("f3");
        let f3_mid = sample_box(&f3, 50, 74, 48, 80);
        let f3_right = sample_box(&f3, 96, 120, 48, 80);
        assert!(f3_mid[0] > 0.75 && f3_mid[1] > 0.70 && f3_mid[2] < 0.25, "restored vanilla sky must be yellow again, got {f3_mid:?}");
        assert!(f3_right[2] > 0.65 && f3_right[0] < 0.30, "restored PBR item must be blue again, got {f3_right:?}");

        // Frame 4: Unhiding `pr_tel_ascent_sky` overrides even an unhidden vanilla Stage 0 skybox
        // cleanly, and re-hiding it reveals the vanilla skybox underneath!
        scene.instances[sky_inst].hidden = false;
        let f4 = gpu.render_rgba(&scene, &cam, &opts, &mut |_, _, _, _| {}).expect("f4");
        let f4_mid = sample_box(&f4, 50, 74, 48, 80);
        assert!(
            f4_mid[2] > 0.70 && f4_mid[0] < 0.25,
            "Stage 0 PBR skybox must layer cleanly over vanilla Stage 0 starfield, got {f4_mid:?}"
        );

        let _ = std::fs::remove_file(&tmp_pbr);
        let _ = std::fs::remove_file(&tmp_sky);
    }

    #[test]
    fn hk_series_tor_pbr_glbs_bind_retail_phk47_skeleton_and_scope_by_racetex() {
        use std::path::PathBuf;

        // 1. Verify strict RaceTex scoping in `is_valid_override_for_instance` & candidate keys.
        let mut scene = crate::scene::Scene::blank();
        let make_node = |idx: u16, name: &str, pos: [f32; 3]| tsl_formats::mdl::Node {
            flags: tsl_formats::mdl::NODE_HEADER,
            supernode: 0,
            name_index: idx,
            name: name.to_string(),
            parent: None,
            children: Vec::new(),
            position: pos,
            orientation: [1.0, 0.0, 0.0, 0.0],
            controllers: Vec::new(),
            part: tsl_formats::mdl::Part::None,
        };
        let retail_bones: &[(&str, [f32; 3])] = &[
            ("P_HK47", [0.0, 0.0, 0.0]),
            ("cutscenedummy", [0.0, 0.0, 0.0]),
            ("rootdummy", [0.0, 0.0, 1.2325]),
            ("InnerTorso", [0.0, 0.0, 1.2600]),
            ("Fore_body", [0.0, 0.0, 1.4200]),
            ("Neck", [0.0, 0.0, 1.7300]),
            ("Hturn_g", [0.0, 0.0100, 1.7800]),
            ("head", [0.0, 0.0100, 1.7800]),
            ("talkdummy", [0.0, 0.0100, 1.7800]),
            ("Mesh01", [0.0, 0.0100, 1.7800]),
            ("L_upper_arm", [-0.2600, 0.0100, 1.6000]),
            ("L_lower_arm", [-0.3700, 0.0100, 1.3200]),
            ("L_hand", [-0.4600, 0.0100, 1.0500]),
            ("lhand", [-0.4797, 0.0236, 0.9761]),
            ("LTrgrFngr", [-0.5400, 0.0600, 0.9100]),
            ("R_upper_arm", [0.2600, 0.0100, 1.6000]),
            ("R_lower_arm", [0.3600, 0.0100, 1.3200]),
            ("L_hand01", [0.4600, 0.0100, 1.0600]),
            ("rhand", [0.4863, 0.0183, 0.9841]),
            ("RTrgrFngr", [0.5000, 0.0600, 0.9000]),
            ("Pelvis", [0.0, 0.0100, 1.2600]),
            ("R_thigh", [0.1267, -0.0028, 1.1338]),
            ("R_calf", [0.1800, -0.0333, 0.5800]),
            ("R_foot", [0.2200, -0.0433, 0.0900]),
            ("R_Toe", [0.2500, 0.1300, 0.0300]),
            ("L_thigh", [-0.1278, -0.0028, 1.1301]),
            ("L_calf", [-0.1800, -0.0333, 0.5800]),
            ("L_foot", [-0.2300, -0.0333, 0.0900]),
            ("L_Toe", [-0.2600, 0.1300, 0.0300]),
        ];
        let phk47_mdl = Rc::new(tsl_formats::mdl::Model {
            game: tsl_formats::mdl::Game::Kotor2,
            function_pointers: tsl_formats::mdl::Game::KOTOR2_MODEL,
            name: "p_hk47".to_string(),
            classification: 0,
            subclassification: 0,
            unknown: 0,
            affected_by_fog: true,
            node_count: retail_bones.len() as u32,
            child_model_count: 0,
            bounding_box: [[-0.6, -0.3, 0.0], [0.6, 0.3, 2.0]],
            radius: 1.2,
            animation_scale: 1.0,
            supermodel: None,
            head_root: None,
            mdx_offset: 0,
            mdx_size: 0,
            names: retail_bones.iter().map(|(n, _)| (*n).to_string()).collect(),
            nodes: retail_bones
                .iter()
                .enumerate()
                .map(|(i, (n, p))| make_node(i as u16, n, *p))
                .collect(),
            animations: Vec::new(),
        });
        let k2_rest: Vec<Mat4> = retail_bones
            .iter()
            .map(|(_, p)| Mat4::from_translation(Vec3::from(*p)))
            .collect();

        let spawn_hk = |scene: &mut crate::scene::Scene,
                        kind: crate::area::ObjectKind,
                        racetex: Option<&str>,
                        attach: Option<(usize, usize)>|
         -> usize {
            let placed = crate::area::Placed {
                kind,
                object: None,
                model: "p_hk47".into(),
                position: [0.0; 3],
                facing: 0.0,
                head: None,
                head_texture: None,
                texture: racetex.map(str::to_string),
                tweak_colour: None,
                animation: None,
                template: "c_hk50_squad".into(),
                weapons: Vec::new(),
                client: None,
            };
            let idx = scene.add_instance_for_test(phk47_mdl.clone(), placed, None, false);
            scene.instances[idx].attach = attach;
            idx
        };

        let i_hk47 = spawn_hk(&mut scene, crate::area::ObjectKind::Creature, Some("P_HK47_01"), None);
        let i_hk50 = spawn_hk(&mut scene, crate::area::ObjectKind::Creature, Some("C_HK50"), None);
        let i_hk51 = spawn_hk(&mut scene, crate::area::ObjectKind::Creature, Some("C_HK51"), None);
        let i_none = spawn_hk(&mut scene, crate::area::ObjectKind::Creature, None, None);
        let i_wpn = spawn_hk(&mut scene, crate::area::ObjectKind::Creature, Some("P_HK47_01"), Some((i_hk47, 18)));
        let i_plc = spawn_hk(&mut scene, crate::area::ObjectKind::Placeable, Some("C_HK50"), None);
        let i_door = spawn_hk(&mut scene, crate::area::ObjectKind::Door, Some("C_HK51"), None);

        assert!(is_valid_override_for_instance("p_hk47_01", &scene.instances[i_hk47]));
        assert!(!is_valid_override_for_instance("p_hk47_01", &scene.instances[i_hk50]));
        assert!(!is_valid_override_for_instance("p_hk47_01", &scene.instances[i_hk51]));
        assert!(!is_valid_override_for_instance("p_hk47_01", &scene.instances[i_none]));
        assert!(!is_valid_override_for_instance("p_hk47_01", &scene.instances[i_wpn]));
        assert!(is_valid_override_for_instance("c_hk50", &scene.instances[i_hk50]));
        assert!(!is_valid_override_for_instance("c_hk50", &scene.instances[i_hk47]));
        assert!(!is_valid_override_for_instance("c_hk50", &scene.instances[i_plc]));
        assert!(is_valid_override_for_instance("c_hk51", &scene.instances[i_hk51]));
        assert!(!is_valid_override_for_instance("c_hk51", &scene.instances[i_hk50]));
        assert!(!is_valid_override_for_instance("c_hk51", &scene.instances[i_door]));
        // Bare `p_hk47` must NEVER be allowed so all 3 variants stay 100% isolated.
        assert!(!is_valid_override_for_instance("p_hk47", &scene.instances[i_hk47]));
        assert!(instance_override_candidate_keys(&scene.instances[i_hk47]).iter().any(|k| k == "p_hk47_01"));
        assert!(instance_override_candidate_keys(&scene.instances[i_hk50]).iter().any(|k| k == "c_hk50"));
        assert!(instance_override_candidate_keys(&scene.instances[i_hk51]).iter().any(|k| k == "c_hk51"));
        assert!(!instance_override_candidate_keys(&scene.instances[i_wpn]).iter().any(|k| k == "p_hk47_01"));

        // 2. Load ALL 3 real committed HK-series TOR GLBs and verify skeleton binding,
        //    weapon hook coordinates (`rhand`/`lhand`), bounds, tri budget, and emissive ceiling.
        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .to_path_buf();

        let toml_path = repo_root.join("tools").join("assets").join("wave7_hk_series_pbr.toml");
        let toml_src = std::fs::read_to_string(&toml_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", toml_path.display()));
        assert!(toml_src.bytes().all(|b| b.is_ascii()), "wave7_hk_series_pbr.toml must be pure ASCII");
        for expected_key in ["pr_npc_hk47", "p_hk47_01", "pr_npc_hk50", "c_hk50", "pr_npc_hk51", "c_hk51"] {
            assert!(toml_src.contains(&format!("{expected_key} = ")), "manifest missing key {expected_key}");
        }
        assert!(
            !toml_src.lines().any(|l| l.trim_start().starts_with("p_hk47 =")),
            "manifest must NEVER register bare p_hk47"
        );

        let expected_rhand = Vec3::new(0.4863, 0.0183, 0.9841);
        let expected_lhand = Vec3::new(-0.4797, 0.0236, 0.9761);

        for glb_name in ["pr_npc_hk47.glb", "pr_npc_hk50.glb", "pr_npc_hk51.glb"] {
            let glb_path = repo_root.join("pack").join("models").join(glb_name);
            assert!(glb_path.is_file(), "missing real HK GLB {}", glb_path.display());
            let asset = GlbAsset::load(&glb_path)
                .unwrap_or_else(|e| panic!("GlbAsset::load failed for {glb_name}: {e}"));
            assert!(asset.odyssey_z_up, "{glb_name} must declare extras.odyssey_z_up = true");
            assert!(asset.includes_head, "{glb_name} must declare extras.includes_head = true");
            assert!(!asset.primitives.is_empty(), "{glb_name} must contain primitives");

            let mut total_tris: usize = 0;
            let mut min_z = f32::INFINITY;
            let mut max_z = f32::NEG_INFINITY;
            for prim in &asset.primitives {
                total_tris += prim.indices.len() / 3;
                for p in &prim.positions {
                    min_z = min_z.min(p.z);
                    max_z = max_z.max(p.z);
                }
            }
            assert!(total_tris > 8_000 && total_tris <= 28_000, "{glb_name} tri budget out of range: {total_tris}");
            assert!(min_z.abs() <= 0.002, "{glb_name} must sit flush at min_z=0.000, got {min_z:.4}");
            assert!((1.97..=2.01).contains(&max_z), "{glb_name} height must match retail 1.99 m, got {max_z:.4}");

            for mat in &asset.materials {
                for c in mat.emissive_factor {
                    assert!(c <= 0.74 + 1e-4, "{glb_name} emissive exceeds bloom-safe 0.74 ceiling: {c}");
                }
            }

            let mut state = GlbInstanceState::new(&asset, &phk47_mdl, &k2_rest);
            assert!(state.root_trans_pair.is_some(), "{glb_name} must bind rootdummy root_trans_pair");

            // Verify 100% of all 29 core retail P_HK47.mdl bones bind cleanly into `bone_map`
            for (bone_name, _) in retail_bones {
                let g_idx = asset
                    .nodes
                    .iter()
                    .position(|n| n.name.eq_ignore_ascii_case(bone_name))
                    .unwrap_or_else(|| panic!("{glb_name} missing retail P_HK47 bone {bone_name}"));
                assert!(
                    state.bone_map[g_idx].is_some(),
                    "{glb_name} failed to bind retail bone {bone_name}"
                );
            }

            // Verify `rhand` & `lhand` weapon hook rest positions match retail P_HK47.mdl within 2 mm
            let r_idx = asset.nodes.iter().position(|n| n.name.eq_ignore_ascii_case("rhand")).unwrap();
            let l_idx = asset.nodes.iter().position(|n| n.name.eq_ignore_ascii_case("lhand")).unwrap();
            let r_pos = asset.rest_world[r_idx].w_axis.truncate();
            let l_pos = asset.rest_world[l_idx].w_axis.truncate();
            assert!(
                r_pos.distance(expected_rhand) < 0.002,
                "{glb_name} rhand drift: got {r_pos:?}, expected {expected_rhand:?}"
            );
            assert!(
                l_pos.distance(expected_lhand) < 0.002,
                "{glb_name} lhand drift: got {l_pos:?}, expected {expected_lhand:?}"
            );

            // Execute live zero-allocation skinning pass and verify all skinned vertices stay finite
            state.skin_from_model_space(&asset, &k2_rest, Mat4::IDENTITY, 1.0 / 60.0);
            let skinned_count: usize = state.skinned_verts.iter().map(Vec::len).sum();
            assert!(skinned_count > 5_000, "{glb_name} expected skinned vertices, got {skinned_count}");
            for buf in &state.skinned_verts {
                for v in buf {
                    assert!(v.position.iter().all(|c| c.is_finite()), "{glb_name} non-finite skinned vertex");
                }
            }
        }
    }
}

/// True when `resref` names a dedicated Stage 0 PBR skybox dome (such as `003ebo`'s
/// `pr_tel_ascent_sky` spawned via `[[room_replacements]]` with empty placeholder geometry).
#[inline]
pub(crate) fn is_pbr_skybox_resref(resref: &str) -> bool {
    resref.eq_ignore_ascii_case("pr_tel_ascent_sky")
}

/// True when `resref` names the isolated `261tel` Polar Vision snowscape dome (`pr_261_snow` /
/// `pr_261_snowscape`), which must ONLY render when the camera is inside the Polar Vision arena.
#[inline]
pub(crate) fn is_polar_vision_snowscape_resref(resref: &str) -> bool {
    resref.eq_ignore_ascii_case("pr_261_snow") || resref.eq_ignore_ascii_case("pr_261_snowscape")
}
