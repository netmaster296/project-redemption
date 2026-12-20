//! What every server object has (CGameObject / CSWSObject): its id, tag, area, position and
//! orientation, and the dirty flags that tell clients what changed; the setters the loaders go
//! through; and the vector arithmetic they do, rounded as the game's x87 code rounds it.

use crate::gff::Reads;
use crate::rules::{self, Rules, Table};

/// A game object id. The server numbers its objects (CGameObjectArray); OBJECT_INVALID is
/// 0x7f000000.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ObjectId(pub u32);

/// OBJECT_INVALID.
pub const INVALID: ObjectId = ObjectId(0x7f00_0000);

/// The CSWSObject fields the loaders read and write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Object {
    pub id: ObjectId,
    /// Lowercased, as the loaders store it.
    pub tag: Vec<u8>,
    /// The area's object id (CSWSObject::SetArea).
    pub area: ObjectId,
    /// Float bits.
    pub position: [u32; 3],
    /// A unit vector's float bits: the way the object faces.
    pub orientation: [u32; 3],
    /// CSWSObject::SetDirtyFlag's bits (the first DWORD of them).
    pub dirty: u32,
    /// The portrait (a CResRef, lowercased) and its portraits.2da row (0xffff: none).
    pub portrait: [u8; 16],
    pub portrait_id: u16,
    /// The animation it plays (CSWSObject::SetAnimation's numbers).
    pub animation: u32,
    /// Hit points: current (an int), maximum, bonus.
    pub current_hp: u32,
    pub max_hp: u32,
    pub bonus_hp: u32,
    pub plot: u32,
    pub not_blastable: u32,
    pub min_one_hp: u32,
}

const ZERO: u32 = 0;
const ONE: u32 = 0x3f80_0000;

impl Object {
    /// CSWSObject's constructor: SetPosition(0, 0, 0), SetOrientation(1, 0, 0)
    /// an empty tag, no area or portrait, animation 0x2710, 1 of 1 hit points, and the dirty
    /// flags cleared after those set them. (The id is the one asked for; OBJECT_INVALID has
    /// CGameObjectArray hand out a new one.)
    pub fn new(id: ObjectId) -> Object {
        Object {
            id,
            tag: Vec::new(),
            area: INVALID,
            position: [ZERO; 3],
            orientation: [ONE, ZERO, ZERO],
            dirty: 0,
            portrait: [0; 16],
            portrait_id: 0xffff,
            animation: 0x2710,
            current_hp: 1,
            max_hp: 1,
            bonus_hp: 0,
            plot: 0,
            not_blastable: 0,
            min_one_hp: 0,
        }
    }

    /// CSWSObject::SetAnimation: the dirty flag 0, then the animation.
    pub fn set_animation(&mut self, animation: u32) {
        self.set_dirty(0);
        self.animation = animation;
    }

    /// CSWSObject::SetCurrentHitPoints: the value
    /// at least 1 if Min1HP is set.
    pub fn set_current_hp(&mut self, v: i32) {
        self.current_hp = if self.min_one_hp != 0 && v < 1 { 1 } else { v } as u32;
    }

    /// CSWSObject::GetCurrentHitPoints(0): current plus bonus hit points.
    pub fn current_hit_points(&self) -> u32 {
        self.current_hp.wrapping_add(self.bonus_hp)
    }

    /// CSWSObject::SetPortrait: the CResRef, through operator= (lowercased).
    pub fn set_portrait(&mut self, name: [u8; 16]) {
        self.portrait = name.map(|b| b.to_ascii_lowercase());
    }

    /// CSWSObject::SetPortraitId: up an empty portrait; below, "po_"
    /// and portraits.2da's BaseResRef for the id (as a CResRef: 16 bytes, lowercased); then the
    /// id.
    pub fn set_portrait_id(&mut self, id: u16, rules: &dyn Rules) {
        if id >= 0xfffe {
            self.set_portrait([0; 16]);
        } else {
            let (base, _) = rules::string_or(rules, Table::Portraits, id as i32, "BaseResRef", b"");
            self.set_portrait(resref_of_text(&[&b"po_"[..], &base].concat()));
        }
        self.portrait_id = id;
    }

    /// CSWSObject::SetDirtyFlag, for the flags in the first DWORD.
    pub fn set_dirty(&mut self, flag: u32) {
        debug_assert!(flag < 32, "dirty flag {flag} isn't in the first DWORD");
        self.dirty |= 1 << (flag & 0x1f);
    }

    /// CSWSObject::SetPosition(position, 1, update, quiet): nothing if the position
    /// is the same (compared as floats); else the dirty flag 1 (unless `quiet`) and the
    /// position. (The area's sorted object list it updates isn't the object's.)
    pub fn set_position(&mut self, position: [u32; 3], quiet: bool) {
        if self.position.map(f32::from_bits) == position.map(f32::from_bits) {
            return;
        }
        if !quiet {
            self.set_dirty(1);
        }
        self.position = position;
    }

    /// CSWSObject::SetOrientation: the vector, then the dirty flag 2.
    pub fn set_orientation(&mut self, orientation: [u32; 3]) {
        self.orientation = orientation;
        self.set_dirty(2);
    }

    /// The position as floats.
    pub fn position(&self) -> [f32; 3] {
        self.position.map(f32::from_bits)
    }

    /// The orientation as floats.
    pub fn orientation(&self) -> [f32; 3] {
        self.orientation.map(f32::from_bits)
    }
}

/// CResRef(CExoString const &) and CResRef(char const *): the first 16
/// bytes of the text (up to its NUL), lowercased.
pub fn resref_of_text(text: &[u8]) -> [u8; 16] {
    let mut name = [0u8; 16];
    for (n, &b) in name.iter_mut().zip(text.iter().take_while(|&&b| b != 0)) {
        *n = b.to_ascii_lowercase();
    }
    name
}

/// CResRef::CopyToString: the name bytes up to the first NUL.
pub fn resref_text(name: &[u8; 16]) -> Vec<u8> {
    name[..name.iter().position(|&b| b == 0).unwrap_or(16)].to_vec()
}

/// The tag as the loaders read it: ReadFieldCExoString("Tag", default), lowercased.
pub fn read_tag<R: Reads + ?Sized>(r: &R, s: u32, default: &[u8]) -> Vec<u8> {
    r.text(s, "Tag", default).1.to_ascii_lowercase()
}

/// Three float fields (each defaulting to 0.0).
pub fn read_vector<R: Reads + ?Sized>(r: &R, s: u32, labels: [&str; 3]) -> [u32; 3] {
    labels.map(|l| r.float(s, l, 0).1)
}

pub const POSITION_LABELS: [&str; 3] = ["XPosition", "YPosition", "ZPosition"];
pub const ORIENTATION_LABELS: [&str; 3] = ["XOrientation", "YOrientation", "ZOrientation"];

/// x*x + y*y + z*z at double precision, stored as a float (the loaders' "is it a unit vector"
/// test stores the sum to a float before comparing it with 1.0).
pub fn sum_of_squares(v: [f32; 3]) -> f32 {
    let [x, y, z] = v.map(f64::from);
    ((x * x + y * y) + z * z) as f32
}

/// dotProd: (a.x * b.x + a.y * b.y) + a.z * b.z at double precision, stored as a
/// float.
pub fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    let (a, b) = (a.map(f64::from), b.map(f64::from));
    ((a[0] * b[0] + a[1] * b[1]) + a[2] * b[2]) as f32
}

/// Vector::Normalize: vector_magnitude (the squares' sum z + (y + x) as a float
/// then sqrt at double precision, as a float); unless below 1e-9 (a NaN isn't) it scales by
/// 1 / magnitude (a float), else (1, 0, 0).
pub fn normalize(v: [f32; 3]) -> [f32; 3] {
    let [x, y, z] = v.map(f64::from);
    let squares = (z * z + (y * y + x * x)) as f32;
    let magnitude = (squares as f64).sqrt() as f32;
    if (magnitude as f64) >= 1e-9 || magnitude.is_nan() {
        let scale = (1.0 / magnitude as f64) as f32;
        v.map(|c| (c as f64 * scale as f64) as f32)
    } else {
        [1.0, 0.0, 0.0]
    }
}

/// Quaternion::Quaternion(axis, angle): the rotation by `angle` (radians) about
/// `axis`, as (w, x, y, z): (1, 0, 0, 0) for an angle of 0; otherwise w = cos(angle / 2) and the
/// normalized axis times sin(angle / 2), each stored as a float. (The engine's CRT cos and sin
/// here the platform's, both at double precision before the rounding to a float.)
pub fn quaternion(axis: [f32; 3], angle: f32) -> [f32; 4] {
    if angle == 0.0 {
        return [1.0, 0.0, 0.0, 0.0];
    }
    let axis = normalize(axis);
    let half = (angle as f64 / 2.0) as f32;
    let cos = (half as f64).cos() as f32;
    let sin = (half as f64).sin() as f32;
    let [x, y, z] = axis.map(|a| (sin as f64 * a as f64) as f32);
    [cos, x, y, z]
}

/// Quaternion::ydir: where the quaternion (w, x, y, z) turns the y axis, each
/// component stored as a float.
pub fn ydir(q: [f32; 4]) -> [f32; 3] {
    let [w, x, y, z] = q.map(f64::from);
    [((y * x - z * w) * 2.0) as f32, (1.0 - (z * z + x * x) * 2.0) as f32, ((x * w + z * y) * 2.0) as f32]
}

/// Yaw: a direction's heading in degrees, the CRT's atan2(-x, y) as a float times
/// 57.2957763671875 (180 / pi as a float), stored as a float; 0 when x and y are both 0.
pub fn yaw(v: [f32; 3]) -> f32 {
    if v[1] == 0.0 && v[0] == 0.0 {
        return 0.0;
    }
    let heading = ((-v[0]) as f64).atan2(v[1] as f64) as f32;
    (heading as f64 * 57.2957763671875) as f32
}

/// The loaders' unit-vector test: x² + y² + z² stored as a float and compared with 1.0;
/// anything else (or a NaN) is normalized (Vector::Normalize).
pub fn unit(v: [u32; 3]) -> [u32; 3] {
    let f = v.map(f32::from_bits);
    if sum_of_squares(f) == 1.0 { v } else { normalize(f).map(f32::to_bits) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constructed_and_moved() {
        let mut o = Object::new(ObjectId(5));
        assert_eq!((o.position(), o.orientation(), o.dirty, o.area), ([0.0; 3], [1.0, 0.0, 0.0], 0, INVALID));
        o.set_position([0; 3], false);
        assert_eq!(o.dirty, 0, "the same position changes nothing");
        // -0.0 equals 0.0 as a float: still nothing.
        o.set_position([0x8000_0000, 0, 0], false);
        assert_eq!((o.dirty, o.position[0]), (0, 0));
        o.set_position([ONE, 0, 0], false);
        o.set_orientation([0, ONE, 0]);
        assert_eq!(o.dirty, 0b110);
    }

    #[test]
    fn unit_vectors() {
        let v = [3.0f32, 0.0, 4.0].map(f32::to_bits);
        assert_eq!(unit(v).map(f32::from_bits), [0.6, 0.0, 0.8]);
        let zero = [0u32; 3];
        assert_eq!(unit(zero).map(f32::from_bits), [1.0, 0.0, 0.0]);
        let already = [0.0f32, 1.0, 0.0].map(f32::to_bits);
        assert_eq!(unit(already), already);
    }
}
