//! Controllers: a node's animatable values, as one key (in a model) or a run of timed keys
//! (in an animation). Each controller is 16 bytes naming its slice of the node's controller
//! data: `rows` times starting at `time_index`, and the rows' values starting at
//! `data_index`. and (float and vector keys) and
//! (orientation keys) read them.

use crate::Result;
use crate::bad;
use crate::bytes::Reader;

use super::{NODE_EMITTER, NODE_LIGHT, NODE_MESH};

pub(super) const SIZE: usize = 16;

/// Bit of the column byte marking Bezier keys: each column then has three values (the
/// value, then the in and out tangents), so a vector key is 9 floats.
const BEZIER: u8 = 0x10;

#[derive(Clone, Debug, PartialEq)]
pub struct Controller {
    /// What the controller drives; the meaning depends on the node type ([`controller_name`]).
    pub kind: u32,
    /// In animation nodes, the byte offset of the node-header field the keys drive (0x10
    /// for position, 0x1c for orientation; MdlNode::InternalParseField passes these for key
    /// controllers); 0xffff for every other controller, and for all of a model's own.
    pub target: u16,
    /// As stored: the low four bits are the values per column set, 0x10 marks Bezier
    /// keys, and 2 on an orientation marks packed keys.
    pub columns: u8,
    /// Seconds, one per key.
    pub times: Vec<f32>,
    /// `width` values per key. Orientation keys are (x, y, z, w); packed ones are
    /// unpacked into the same form, as the engine reads them.
    pub values: Vec<f32>,
    /// Packed keys as stored, one word each (empty for other controllers), so a writer can
    /// store them again exactly: unpacking normalizes some, which packing can't undo.
    pub packed_words: Vec<u32>,
}

impl Controller {
    pub const POSITION: u32 = 8;
    pub const ORIENTATION: u32 = 20;
    pub const SCALE: u32 = 36;

    pub(super) fn read(r: &mut Reader, data: &[u32]) -> Result<Controller> {
        let kind = r.u32()?;
        let target = r.u16()?;
        let rows = r.u16()? as usize;
        let time_index = r.u16()? as usize;
        let data_index = r.u16()? as usize;
        let columns = r.u8()?;
        r.take(3)?; // padding (left uninitialised by the compiler)
        let words = |at: usize, count: usize, what: &str| {
            data.get(at..at + count).ok_or_else(|| {
                bad(format!("controller {kind}: {count} {what} at {at} run past the {} data words", data.len()))
            })
        };
        let times = words(time_index, rows, "times")?.iter().map(|&w| f32::from_bits(w)).collect();
        let packed = kind == Controller::ORIENTATION && columns & 0xf == 2;
        let (values, packed_words) = if packed {
            let packed_words = words(data_index, rows, "packed orientations")?.to_vec();
            (packed_words.iter().flat_map(|&w| unpack_quaternion(w)).collect(), packed_words)
        } else {
            let width = value_width(columns);
            (words(data_index, rows * width, "values")?.iter().map(|&w| f32::from_bits(w)).collect(), Vec::new())
        };
        Ok(Controller { kind, target, columns, times, values, packed_words })
    }

    pub fn is_bezier(&self) -> bool {
        self.columns & BEZIER != 0
    }

    /// Whether the keys were stored packed into one word each.
    pub fn is_packed(&self) -> bool {
        self.kind == Controller::ORIENTATION && self.columns & 0xf == 2
    }

    /// Values per key in `values`.
    pub fn width(&self) -> usize {
        if self.is_packed() { 4 } else { value_width(self.columns) }
    }

    pub fn keys(&self) -> usize {
        self.times.len()
    }

    /// The values of key `i`.
    pub fn key(&self, i: usize) -> &[f32] {
        let width = self.width();
        self.values.get(i * width..(i + 1) * width).unwrap_or(&[])
    }
}

fn value_width(columns: u8) -> usize {
    let width = (columns & 0xf) as usize;
    if columns & BEZIER != 0 { width * 3 } else { width }
}

/// A packed orientation key as (x, y, z, w): x and y in 11 bits each and z in 10, each
/// mapped from 0..max to -1..1, and w whatever makes a unit quaternion (when
/// x, y and z are already too long, they are normalized and w is 0).
pub fn unpack_quaternion(word: u32) -> [f32; 4] {
    let x = ((word & 0x7ff) as f32 * 2.0) / 2046.0 - 1.0;
    let y = (((word >> 11) & 0x7ff) as f32 * 2.0) / 2046.0 - 1.0;
    let z = ((word >> 22) as f32 * 2.0) / 1022.0 - 1.0;
    let length2 = z * z + y * y + x * x;
    if length2 < 1.0 {
        [x, y, z, (1.0 - length2).sqrt()]
    } else {
        let scale = 1.0 / length2.sqrt();
        [x * scale, y * scale, z * scale, 0.0]
    }
}

/// Packs an orientation key (x, y, z, w) the way [`unpack_quaternion`] reads it: x, y and
/// z quantized from -1..1, w left to be derived (so a key with negative w is negated first;
/// it is the same rotation).
pub fn pack_quaternion(q: [f32; 4]) -> u32 {
    let [x, y, z, _] = if q[3] < 0.0 { q.map(|v| -v) } else { q };
    let quantize = |v: f32, max: f32| ((v.clamp(-1.0, 1.0) + 1.0) * max / 2.0).round() as u32;
    quantize(x, 2046.0) | quantize(y, 2046.0) << 11 | quantize(z, 1022.0) << 22
}

/// The ASCII name of a controller type on a node of type `flags`, from the engine's ASCII
/// parsers (MdlNode, MdlNodeLight, MdlNodeEmitter and MdlNodeTriMesh::InternalParseField).
pub fn controller_name(flags: u16, kind: u32) -> Option<&'static str> {
    let table: &[(u32, &str)] = match kind {
        8 | 20 | 36 => &[(8, "position"), (20, "orientation"), (36, "scale")],
        _ if flags & NODE_LIGHT != 0 => LIGHT,
        _ if flags & NODE_EMITTER != 0 => EMITTER,
        _ if flags & NODE_MESH != 0 => &[(100, "selfillumcolor"), (132, "alpha")],
        _ => &[],
    };
    table.iter().find(|(k, _)| *k == kind).map(|(_, name)| *name)
}

const LIGHT: &[(u32, &str)] =
    &[(76, "color"), (88, "radius"), (96, "shadowradius"), (100, "verticaldisplacement"), (140, "multiplier")];

const EMITTER: &[(u32, &str)] = &[
    (80, "alphaEnd"),
    (84, "alphaStart"),
    (88, "birthrate"),
    (92, "bounce_co"),
    (96, "combinetime"),
    (100, "drag"),
    (104, "fps"),
    (108, "frameEnd"),
    (112, "frameStart"),
    (116, "grav"),
    (120, "lifeExp"),
    (124, "mass"),
    (128, "p2p_bezier2"),
    (132, "p2p_bezier3"),
    (136, "particleRot"),
    (140, "randvel"),
    (144, "sizeStart"),
    (148, "sizeEnd"),
    (152, "sizeStart_y"),
    (156, "sizeEnd_y"),
    (160, "spread"),
    (164, "threshold"),
    (168, "velocity"),
    (172, "xsize"),
    (176, "ysize"),
    (180, "blurlength"),
    (184, "lightningDelay"),
    (188, "lightningRadius"),
    (192, "lightningScale"),
    (196, "lightningSubDiv"),
    (200, "lightningZigzag"),
    (216, "alphaMid"),
    (220, "percentStart"),
    (224, "percentMid"),
    (228, "percentEnd"),
    (232, "sizeMid"),
    (236, "sizeMid_y"),
    (240, "m_fRandomBirthRate"),
    (252, "targetsize"),
    (256, "numcontrolpts"),
    (260, "controlptradius"),
    (264, "controlptdelay"),
    (268, "tangentspread"),
    (272, "tangentlength"),
    (284, "colorMid"),
    (380, "colorEnd"),
    (392, "colorStart"),
    (502, "detonate"),
];
