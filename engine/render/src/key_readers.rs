//! The controller key readers and the channel blend, store for store ( section 4
//! "Animation"): what MdlNode::ControlDispatch hands an animation node to.
//!
//! - [`find_key`] is : the first key whose time is not under `t` (an ordered `<`: a
//! NaN stops the walk) and the place between it and the key before.
//! - [`blend`] is : the field moved `weight` of the way from what it holds (a `from`
//! under -95: the channel's first frame) or from the key at `from` to the key at `to`; the
//! rest value is added to a float's `to` key only, to both of a vector's keys; a scale (type
//! 0x24) on a trimesh node of a model with flag 0x10 marks the mesh.

// The transcriptions keep the game's compare order (it decides what a NaN gives).
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::aur_math::{self, Q4, V3};

/// A controller record as the node's list holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Record {
    /// +0: the controller type, the offset of the part field it writes.
    pub kind: u32,
    /// +4: the rest value's offset in the part's model node, -1 for none.
    pub rest: i16,
    /// +6
    pub count: u16,
    /// +8
    pub time_index: u16,
    pub data_index: u16,
    pub columns: u8,
}

impl Record {
    /// The record from its 16 bytes.
    pub fn from_bytes(b: &[u8; 16]) -> Record {
        Record {
            kind: u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
            rest: i16::from_le_bytes([b[4], b[5]]),
            count: u16::from_le_bytes([b[6], b[7]]),
            time_index: u16::from_le_bytes([b[8], b[9]]),
            data_index: u16::from_le_bytes([b[10], b[11]]),
            columns: b[12],
        }
    }

    fn width(&self) -> u8 {
        self.columns & 0xf
    }

    fn bezier(&self) -> bool {
        self.columns & 0xf0 == 0x10
    }
}

/// The animation node's floats.
pub trait NodeData {
    fn data(&self, index: usize) -> f32;
    /// The same dword as an integer (a packed quaternion).
    fn word(&self, index: usize) -> u32 {
        self.data(index).to_bits()
    }
}

impl NodeData for [f32] {
    fn data(&self, index: usize) -> f32 {
        self[index]
    }
}

impl NodeData for Vec<f32> {
    fn data(&self, index: usize) -> f32 {
        self[index]
    }
}

#[inline]
fn w(v: f32) -> f64 {
    f64::from(v)
}

/// `fld dword; fstp dword`: a signalling NaN comes out quiet.
#[inline]
pub fn through_fpu(v: f32) -> f32 {
    if v.is_nan() { f32::from_bits(v.to_bits() | 0x0040_0000) } else { v }
}

/// The double -95.0 at the readers' callers compare from with: fcomp; test ah, 5
/// jp takes the key at from for a from not under it, a NaN included.
const FIRST_FRAME: f64 = -95.0;

/// Whether `from` is a time (not under -95, or a NaN), as the game's `fcomp` decides it.
pub fn from_is_time(from: f32) -> bool {
    !(w(from) < FIRST_FRAME)
}

pub fn find_key(r: &Record, t: f32, node: &(impl NodeData + ?Sized)) -> (i32, f32) {
    let count = i32::from(r.count);
    let ti = usize::from(r.time_index);
    let mut k: i32 = 0;
    // `fld t; fld time; fcompp; test ah, 5; jp out`: on while the time is under t.
    while k < count && node.data(k as usize + ti) < t {
        k += 1;
    }
    let mut f = 1.0f32;
    if k != 0 && k != count {
        let t0 = node.data(k as usize + ti - 1);
        let t1 = node.data(k as usize + ti);
        f = ((w(t) - w(t0)) / (w(t1) - w(t0))) as f32;
    }
    (k, f)
}

/// through aur_math (the cubic the float reader calls).
fn bezier(p0: f32, p3: f32, p1: f32, p2: f32, t: f32) -> f32 {
    aur_math::bezier(p0, p3, p1, p2, t)
}

pub fn read_float(r: &Record, t: f32, node: &(impl NodeData + ?Sized)) -> Option<f32> {
    if r.width() != 1 {
        return None;
    }
    let (k, f) = find_key(r, t, node);
    let di = usize::from(r.data_index);
    let count = i32::from(r.count);
    let d = |i: usize| node.data(i);
    let v = if k == 0 {
        through_fpu(d(di))
    } else if k == count {
        if r.bezier() { through_fpu(d(di + (k as usize - 1) * 3)) } else { through_fpu(d(count as usize - 1 + di)) }
    } else if r.bezier() {
        let i = di + (k as usize - 1) * 3;
        let c0 = (w(d(i)) + w(d(i + 3))) as f32;
        let c1 = (w(d(i + 2)) + w(d(i + 4))) as f32;
        bezier(d(i), d(i + 2), c0, c1, f)
    } else {
        // `fld f; fmul [k]; fld f; fld1; fsubrp; fmul [k - 1]; faddp`.
        ((w(f) * w(d(di + k as usize))) + ((1.0 - w(f)) * w(d(k as usize - 1 + di)))) as f32
    };
    Some(v)
}

/// `s * v` per component, each stored.
fn scale(s: f32, v: V3) -> V3 {
    v.map(|c| (w(s) * w(c)) as f32)
}

/// operator*: `b + a` per component, each stored.
fn add(a: V3, b: V3) -> V3 {
    [0, 1, 2].map(|i| (w(b[i]) + w(a[i])) as f32)
}

/// : `b t + a (1 - t)`: `b t` first, `1 - t` stored, then
/// operator*(out, a (1 - t), b t).
pub fn lerp(a: V3, b: V3, t: f32) -> V3 {
    let bt = scale(t, b);
    let u = (1.0 - w(t)) as f32;
    let au = scale(u, a);
    add(au, bt)
}

pub fn read_vector(r: &Record, t: f32, node: &(impl NodeData + ?Sized), channel_scale: f32) -> Option<V3> {
    if r.width() != 3 {
        return None;
    }
    let (k, f) = find_key(r, t, node);
    let s = if r.kind == 8 { through_fpu(channel_scale) } else { 1.0 };
    let di = usize::from(r.data_index);
    let count = i32::from(r.count);
    let d = |i: usize| through_fpu(node.data(i));
    let three = |i: usize| [d(i), d(i + 1), d(i + 2)];
    let v = if k == 0 {
        three(di)
    } else if r.bezier() {
        if k == count {
            three((k as usize - 1) * 9 + di)
        } else {
            let i = di + (k as usize - 1) * 9;
            let p0 = three(i);
            let p3 = three(i + 9);
            let out_tangent = three(i + 6);
            let in_tangent = three(i + 12);
            // `fld local; fadd [global]`: the tangent plus the key, each stored.
            let p1 = [0, 1, 2].map(|j| (w(out_tangent[j]) + w(p0[j])) as f32);
            let p2 = [0, 1, 2].map(|j| (w(in_tangent[j]) + w(p3[j])) as f32);
            aur_math::bezier_vector(p0, p3, p1, p2, f)
        }
    } else if k == count {
        three((k as usize - 1) * 3 + di)
    } else {
        let i = (k as usize - 1) * 3 + di;
        lerp(three(i), three(i + 3), f)
    };
    Some(v.map(|c| (w(s) * w(c)) as f32))
}

/// - 1, 0) as (w, x, y, z): four floats x, y, z, w (width 4), or a packed word (width 2):
/// `x = 2i / 2046 - 1` of the low 11 bits, y the next 11, z the top 10 over 1022, then w =
/// `sqrt(1 - |v|²)` when that is not over 1, else the axis divided by its length and w 0.
///
/// None (out untouched) for any other width.
pub fn quaternion_key(r: &Record, index: i32, node: &(impl NodeData + ?Sized)) -> Option<Q4> {
    let key = if index - 1 < 0 { 0 } else { (index - 1) as usize };
    let di = usize::from(r.data_index);
    match r.width() {
        4 => {
            let i = di + key * 4;
            Some([through_fpu(node.data(i + 3)), through_fpu(node.data(i)), through_fpu(node.data(i + 1)), through_fpu(node.data(i + 2))])
        }
        2 => {
            let word = node.word(di + key);
            let x = (((2 * (word & 0x7ff)) as f64 / 2046.0) - 1.0) as f32;
            let y = (((2 * ((word >> 11) & 0x7ff)) as f64 / 2046.0) - 1.0) as f32;
            let z = (((2 * (word >> 22)) as f64 / 1022.0) - 1.0) as f32;
            let m = (((w(x) * w(x)) + (w(y) * w(y))) + (w(z) * w(z))) as f32;
            // `fcomp 1.0; test ah, 0x41; jp`: not over 1 takes w from the rest.
            if m <= 1.0 {
                let rest = (1.0 - w(m)) as f32;
                let qw = w(rest).sqrt() as f32;
                Some([qw, x, y, z])
            } else {
                let length = w(m).sqrt() as f32;
                let inv = (1.0 / w(length)) as f32;
                Some([0.0, (w(x) * w(inv)) as f32, (w(y) * w(inv)) as f32, (w(z) * w(inv)) as f32])
            }
        }
        _ => None,
    }
}

/// What the orientation reader and the blend ask outside the node: slerp (out
/// q0 by value, &q1, t).
pub trait Slerp {
    fn slerp(&mut self, q0: Q4, q1: Q4, t: f32) -> Q4;
}

pub fn read_orientation(r: &Record, t: f32, node: &(impl NodeData + ?Sized), host: &mut impl Slerp) -> Option<Q4> {
    if r.width() != 4 && r.width() != 2 {
        return None;
    }
    let (k, f) = find_key(r, t, node);
    let count = i32::from(r.count);
    if k == 0 {
        quaternion_key(r, 0, node)
    } else if k == count {
        quaternion_key(r, count, node)
    } else {
        let q0 = quaternion_key(r, k, node).unwrap_or([1.0, 0.0, 0.0, 0.0]);
        let q1 = quaternion_key(r, k + 1, node).unwrap_or([1.0, 0.0, 0.0, 0.0]);
        Some(host.slerp(q0, q1, f))
    }
}

/// What the blend and the node's control reach beyond the node's floats.
pub trait BlendHost: Slerp {
    /// The part's float at a byte offset (the record's type).
    fn part(&self, offset: u32) -> f32;
    fn set_part(&mut self, offset: u32, v: f32);
    /// The part's model node (+4)'s float at a byte offset (the record's rest).
    fn rest(&self, offset: i32) -> f32;
    /// : the channel's animation scale.
    fn channel_scale(&self) -> f32;
    /// MdlNode::AsMdlNodeTriMesh on the part's model node: the mesh, or 0.
    fn as_trimesh(&mut self) -> u32;
    /// MaxTree::AsModel on the mesh's +8: the model, or 0.
    fn as_model(&mut self, trimesh: u32) -> u32;
    /// The model's flags.
    fn model_flags(&self, model: u32) -> u16;
    /// `mesh + 0x189 = 1`.
    fn mark_mesh(&mut self, trimesh: u32);
}

/// The kind of a scale controller.
pub const SCALE: u32 = 0x24;

pub fn blend(r: &Record, node: &(impl NodeData + ?Sized), from: f32, to: f32, weight: f32, host: &mut impl BlendHost) {
    let kind = r.kind;
    let u = |weight: f32| 1.0 - w(weight);
    match r.width() {
        1 => {
            let saved = through_fpu(host.part(kind));
            let mut to_key = read_float(r, to, node).unwrap_or(0.0);
            if r.rest != -1 {
                to_key = (w(to_key) + w(host.rest(i32::from(r.rest)))) as f32;
            }
            let other = if from_is_time(from) { read_float(r, from, node).unwrap_or(0.0) } else { saved };
            let v = ((w(weight) * w(to_key)) + (u(weight) * w(other))) as f32;
            host.set_part(kind, v);
            if kind == SCALE {
                let mesh = host.as_trimesh();
                if mesh != 0 {
                    let model = host.as_model(mesh);
                    if model != 0 && host.model_flags(model) & 0x10 != 0 {
                        host.mark_mesh(mesh);
                    }
                }
            }
        }
        3 => {
            let saved = [host.part(kind), host.part(kind + 4), host.part(kind + 8)];
            let scale_now = host.channel_scale();
            let rest = (r.rest != -1).then(|| {
                let at = i32::from(r.rest);
                [host.rest(at), host.rest(at + 4), host.rest(at + 8)]
            });
            let with_rest = |v: V3| match rest {
                Some(p) => [0, 1, 2].map(|j| (w(v[j]) + w(p[j])) as f32),
                None => v,
            };
            let to_key = with_rest(read_vector(r, to, node, scale_now).unwrap_or([0.0; 3]));
            let other = if from_is_time(from) { with_rest(read_vector(r, from, node, scale_now).unwrap_or([0.0; 3])) } else { saved };
            let t = scale(weight, to_key);
            let o = scale(u(weight) as f32, other);
            let v = add(o, t);
            for (j, c) in v.iter().enumerate() {
                host.set_part(kind + 4 * j as u32, *c);
            }
        }
        4 | 2 => {
            let saved = [host.part(kind), host.part(kind + 4), host.part(kind + 8), host.part(kind + 12)];
            let identity = [1.0, 0.0, 0.0, 0.0];
            let to_key = read_orientation(r, to, node, host).unwrap_or(identity);
            let v = if from_is_time(from) {
                let from_key = read_orientation(r, from, node, host).unwrap_or(identity);
                host.slerp(from_key, to_key, weight)
            } else {
                host.slerp(saved, to_key, weight)
            };
            for (j, c) in v.iter().enumerate() {
                host.set_part(kind + 4 * j as u32, *c);
            }
        }
        _ => {}
    }
}

/// The calls and the per-kind wrappers make besides the blend.
pub trait ControlHost: BlendHost {
    fn records(&self) -> i32;
    fn record(&self, k: usize) -> Record;
    fn part_virtual(&mut self, offset: u32) -> u32;
    /// : a channel reporting its keys.
    fn reporting(&self) -> bool;
    fn report_keys(&mut self, k: usize, from: f32, to: f32);
    /// PartEmitter::CalculateRadius on what the emitter cast answered.
    fn calculate_radius(&mut self, emitter: u32);
}

pub fn control(node: &(impl NodeData + ?Sized), from: f32, to: f32, weight: f32, host: &mut impl ControlHost) {
    host.part_virtual(0x2c);
    let mut k = 0i32;
    while k < host.records() {
        let r = host.record(k as usize);
        blend(&r, node, from, to, weight, host);
        if host.reporting() {
            if from_is_time(from) {
                host.report_keys(k as usize, from, to);
            } else {
                // `fld from; fsubr qword -100.0; fstp`.
                host.report_keys(k as usize, (-100.0 - w(from)) as f32, to);
            }
        }
        k += 1;
    }
}

/// The wrappers ControlDispatch picks by node type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wrapper {
    Light,
    Emitter,
    Camera,
    Reference,
    Mesh,
}

impl Wrapper {
    /// The wrapper's address.
    pub fn address(self) -> u32 {
        match self {
            Wrapper::Light => 0x004d_f010,
            Wrapper::Emitter => 0x004d_f050,
            Wrapper::Camera => 0x004d_f0a0,
            Wrapper::Reference => 0x004d_f0e0,
            Wrapper::Mesh => 0x004d_f120,
        }
    }

    /// The part's dispatch table slot it calls first.
    pub fn slot(self) -> u32 {
        match self {
            Wrapper::Light => 0x24,
            Wrapper::Emitter => 0x34,
            Wrapper::Camera => 0x28,
            Wrapper::Reference => 0x38,
            Wrapper::Mesh => 0x2c,
        }
    }

    pub fn of(function: u32) -> Option<Wrapper> {
        [Wrapper::Light, Wrapper::Emitter, Wrapper::Camera, Wrapper::Reference, Wrapper::Mesh].into_iter().find(|w| w.address() == function)
    }
}

pub fn dispatch(wrapper: Wrapper, node: &(impl NodeData + ?Sized), from: f32, to: f32, weight: f32, host: &mut impl ControlHost) {
    let cast = host.part_virtual(wrapper.slot());
    control(node, from, to, weight, host);
    if wrapper == Wrapper::Emitter {
        host.calculate_radius(cast);
    }
}

/// ControlDispatch's route for a node of `node_type` (gob.rs `control_function`):
/// itself or a wrapper (true), nothing for a type without a function (true), or false for the
/// animmesh's, which is not modelled here.
pub fn control_dispatch(node_type: i16, node: &(impl NodeData + ?Sized), from: f32, to: f32, weight: f32, host: &mut impl ControlHost) -> bool {
    match crate::gob::control_function(node_type) {
        Some(0x004d_ef00) => {
            control(node, from, to, weight, host);
            true
        }
        Some(f) => match Wrapper::of(f) {
            Some(wr) => {
                dispatch(wr, node, from, to, weight, host);
                true
            }
            None => false,
        },
        None => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(kind: u32, count: u16, time_index: u16, data_index: u16, columns: u8) -> Record {
        Record { kind, rest: -1, count, time_index, data_index, columns }
    }

    /// : the walk stops at the first time not under t; equal times stop it too.
    #[test]
    fn the_key_search_stops_at_the_first_time_not_under_t() {
        let data = vec![0.0f32, 1.0, 2.0];
        let r = record(8, 3, 0, 3, 3);
        assert_eq!(find_key(&r, -1.0, data.as_slice()), (0, 1.0));
        assert_eq!(find_key(&r, 0.0, data.as_slice()), (0, 1.0));
        assert_eq!(find_key(&r, 0.5, data.as_slice()), (1, 0.5));
        assert_eq!(find_key(&r, 1.0, data.as_slice()), (1, 1.0));
        assert_eq!(find_key(&r, 9.0, data.as_slice()), (3, 1.0));
        assert_eq!(find_key(&r, f32::NAN, data.as_slice()), (0, 1.0));
    }

    /// linear float and its ends.
    #[test]
    fn a_float_key_is_held_at_the_ends_and_lerped_between() {
        let data = vec![0.0f32, 2.0, 10.0, 20.0];
        let r = record(0x84, 2, 0, 2, 1);
        assert_eq!(read_float(&r, -1.0, data.as_slice()), Some(10.0));
        assert_eq!(read_float(&r, 1.0, data.as_slice()), Some(15.0));
        assert_eq!(read_float(&r, 5.0, data.as_slice()), Some(20.0));
        assert_eq!(read_float(&record(0x84, 2, 0, 2, 3), 1.0, data.as_slice()), None);
    }

    /// : a position is scaled by the channel's scale, another vector is not.
    #[test]
    fn a_position_key_takes_the_channel_scale() {
        let data = vec![0.0f32, 1.0, 1.0, 2.0, 3.0, 3.0, 4.0, 5.0];
        let r = record(8, 2, 0, 2, 3);
        assert_eq!(read_vector(&r, 0.5, data.as_slice(), 2.0), Some([4.0, 6.0, 8.0]));
        let r = record(100, 2, 0, 2, 3);
        assert_eq!(read_vector(&r, 0.5, data.as_slice(), 2.0), Some([2.0, 3.0, 4.0]));
    }

    /// : x, y, z, w in the file; a packed word with |v| over 1 is normalized, w 0.
    #[test]
    fn quaternion_keys_read_w_last_and_packed_ones_rebuild_w() {
        let data = vec![0.1f32, 0.2, 0.3, 0.9];
        assert_eq!(quaternion_key(&record(0x14, 1, 0, 0, 4), 1, data.as_slice()), Some([0.9, 0.1, 0.2, 0.3]));
        // The middle of every field: (0, 0, 0) gives w = 1.
        let word = 1023 | (1023 << 11) | (511 << 22);
        let packed = vec![f32::from_bits(word)];
        let q = quaternion_key(&record(0x14, 1, 0, 0, 2), 0, packed.as_slice()).unwrap();
        assert!((q[0] - 1.0).abs() < 1e-5 && q[1].abs() < 1e-3, "{q:?}");
        // All ones: (2047, 2047, 1023) read as (1.00098, 1.00098, 1.00196), over 1: the axis
        // divided by its length (1.73430), w 0.
        let packed = vec![f32::from_bits(u32::MAX)];
        let q = quaternion_key(&record(0x14, 1, 0, 0, 2), 0, packed.as_slice()).unwrap();
        assert_eq!(q[0], 0.0);
        assert!((q[1] - 0.577_16).abs() < 1e-4 && (q[3] - 0.577_73).abs() < 1e-4, "{q:?}");
    }

    struct Host {
        part: std::collections::HashMap<u32, f32>,
        calls: Vec<String>,
    }

    impl Slerp for Host {
        fn slerp(&mut self, q0: Q4, q1: Q4, t: f32) -> Q4 {
            self.calls.push(format!("slerp {q0:?} {q1:?} {t}"));
            q1
        }
    }

    impl BlendHost for Host {
        fn part(&self, offset: u32) -> f32 {
            self.part.get(&offset).copied().unwrap_or(0.0)
        }
        fn set_part(&mut self, offset: u32, v: f32) {
            self.part.insert(offset, v);
        }
        fn rest(&self, _offset: i32) -> f32 {
            1.0
        }
        fn channel_scale(&self) -> f32 {
            1.0
        }
        fn as_trimesh(&mut self) -> u32 {
            self.calls.push("trimesh".into());
            7
        }
        fn as_model(&mut self, _trimesh: u32) -> u32 {
            self.calls.push("model".into());
            9
        }
        fn model_flags(&self, _model: u32) -> u16 {
            0x10
        }
        fn mark_mesh(&mut self, _trimesh: u32) {
            self.calls.push("mark".into());
        }
    }

    /// : the rest is added to a float's `to` key only; a `from` under -95 blends from
    /// the field; a scale on a model with flag 0x10 marks the mesh.
    #[test]
    fn the_blend_moves_the_field_toward_the_key() {
        let data = vec![0.0f32, 1.0, 4.0, 8.0];
        let mut host = Host { part: Default::default(), calls: Vec::new() };
        host.part.insert(SCALE, 2.0);
        let mut r = record(SCALE, 2, 0, 2, 1);
        r.rest = 0x10;
        // to = 1.0: key 8 + rest 1 = 9; from under -95: the field 2. Half way: 5.5.
        blend(&r, data.as_slice(), -100.0, 1.0, 0.5, &mut host);
        assert_eq!(host.part[&SCALE], 5.5);
        assert_eq!(host.calls, ["trimesh", "model", "mark"]);
        // from 0 (key 4, no rest) to 1 (9): 6.5.
        blend(&r, data.as_slice(), 0.0, 1.0, 0.5, &mut host);
        assert_eq!(host.part[&SCALE], 6.5);
    }

    #[test]
    fn from_under_minus_95_is_the_first_frame() {
        assert!(from_is_time(-95.0));
        assert!(from_is_time(f32::NAN));
        assert!(!from_is_time(-95.000_01));
        assert!(!from_is_time(-101.0));
    }

    #[test]
    fn the_wrappers_and_their_casts() {
        assert_eq!(Wrapper::of(0x004d_f050), Some(Wrapper::Emitter));
        assert_eq!(Wrapper::Emitter.slot(), 0x34);
        assert_eq!(Wrapper::of(0x004d_ef00), None);
        assert_eq!(Wrapper::of(0x004d_f160), None);
    }
}
