//! The object compare step of the per-player update: (TestObjectUpdateDifferences
//! NWN's ComputeUpdateRequired) and its store step (UpdateLastUpdateObject), for
//! every object type the update sends.
//!
//! The compare finds the 'U' record's mask by comparing the object with the player's
//! last-update object (LUO, 0x3a0 bytes), the store copies the compared values into the LUO
//! after the record went out. Both are functions of plain values here: the adapter reads the
//! object through the game's getters (after the compare's own CSWSCreature::ComputeAIState
//! which rewrites + 0x1116 and + 0x1118), calls [`mask`] and, once the record is written, runs
//! [`store`] and the game operations it returns.
//!
//! What the standalone flow found that the notes lacked:
//! - The compare writes two things into the objects: it clears the creature's animation
//! object's + 0x23c when the path moved or that was set, and it copies a trigger's trap
//! creator's + 0x78 into the trigger's + 0x2f8 ([`Outcome`]).
//! - The class block (mask 0x1000) keeps the class ids at LUO + 0x112 + i and the class levels
//! at + 0x114 + i: the two arrays overlap, so for a creature with three classes the third
//! class id is also the first level and the block compares unequal on every update
//! ([`CreatureLuo::class_bytes`]).
//! - The effect lists are compared as sets by id, and for a beam effect (`GetIsBeam` of the
//! entry's id) by value too ([`effects_equal`]).
//! - The 0x8000 block asks the OBJECT's creature for its visible-list element of the PLAYER's
//! creature (the visibility step asks the other way round).

use super::visible::sub_f32;
use crate::update::animation_stationary;

pub const TYPE_CREATURE: u8 = 5;
pub const TYPE_ITEM: u8 = 6;
pub const TYPE_TRIGGER: u8 = 7;
pub const TYPE_PLACEABLE: u8 = 9;
pub const TYPE_DOOR: u8 = 10;
pub const TYPE_AREA_OF_EFFECT: u8 = 11;

const POSITION_EPSILON: f64 = 0.009999999776482582;
const ORIENTATION_LIMIT: f64 = 0.949999988079071;
const FLOAT_LIMIT: f64 = 10.0;

/// x87 dot product of two vectors, stored as `f32`.
pub fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    let p = |i: usize| f64::from(a[i]) * f64::from(b[i]);
    ((p(0) + p(1)) + p(2)) as f32
}

fn difference(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [sub_f32(a[0], b[0]), sub_f32(a[1], b[1]), sub_f32(a[2], b[2])]
}

/// `|a - b| > 10.0` the way callers test it: x87 subtract stored as `f32`, fabs
/// stored as `f32`, compared with the double 10.0 (a NaN is never greater).
fn far_apart(last: f32, current: f64) -> bool {
    let d = (f64::from(last) - current) as f32;
    f64::from(d.abs()) > FLOAT_LIMIT
}

/// The effect lists' equality, : every entry of each list has an entry in the other
/// with the same id and, when the id is a beam
/// the same value.
pub fn effects_equal(last: &[(u16, u32)], current: &[(u16, u32)]) -> bool {
    let has = |list: &[(u16, u32)], e: &(u16, u32)| {
        let beam = crate::rest::is_beam(e.0);
        list.iter().any(|x| x.0 == e.0 && (!beam || x.1 == e.1))
    };
    last.iter().all(|e| has(current, e)) && current.iter().all(|e| has(last, e))
}

/// : two DWORD lists are equal when they have the same length and entries.
pub fn lists_equal(a: &[u32], b: &[u32]) -> bool {
    a == b
}

/// The last-update object's fields the compare and store touch.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CreatureLuo {
    pub object_type: u8,
    /// + 0x30, + 0x3c (the area's + 0x124, 0x7f000000 for none), + 0x40, + 0x4c, + 0x50.
    pub position: [f32; 3],
    pub area: u32,
    pub orientation: [f32; 3],
    pub anim: u32,
    pub speed: f32,
    /// + 0x54, + 0x58, + 0x5c: the end of the path.
    pub path_end: [f32; 3],
    /// + 0x60.
    pub b60: u8,
    /// + 0x62, + 0x64, + 0x66, + 0x68, + 0x6c, + 0x70, + 0x74, + 0x78.
    pub w62: u16,
    pub b64: u8,
    pub w66: u16,
    pub d68: u32,
    pub b6c: u8,
    pub d70: u32,
    pub d74: u32,
    pub d78: u32,
    /// + 0x7c (CResRef) and + 0x8c.
    pub portrait_resref: [u8; 16],
    pub portrait: u16,
    /// + 0xa0, + 0xa4.
    pub floats: [f32; 2],
    /// + 0xa8: the effect list's entries (id, value, byte).
    pub effects: Vec<(u16, u32, u8)>,
    pub detect: u8,
    pub damage_level: u8,
    /// + 0xba (virtual + 0x9c), + 0xbc (+ 0xe4), + 0xbe (+ 0xe8), + 0xc0 (virtual + 0x98).
    pub hp: [i16; 4],
    /// + 0xc4, + 0xc8, + 0xcc, + 0xd0.
    pub flag_40: u32,
    pub leader: u32,
    pub singleton: u32,
    pub d1038: u32,
    /// + 0xd4: the door's or placeable's DWORD list; + 0xe0, + 0xe4, + 0xe8, + 0xec, + 0xf0.
    pub list: Vec<u32>,
    pub d_e0: u32,
    pub d_e4: u32,
    pub d_e8: u32,
    pub d_ec: u32,
    pub d_f0: u32,
    /// + 0xf4, + 0xf8, + 0xfc, + 0x100.
    pub reputation: u8,
    pub visible_bit_0: u32,
    pub visible_bit_1: u32,
    pub visible_bit_4: u32,
    /// + 0x104, + 0x108 (text), + 0x110, + 0x111.
    pub w104: u16,
    pub text_108: Vec<u8>,
    pub b110: u8,
    pub b111: u8,
    /// Bytes 0x112 to 0x117: the class ids at 0x112 + i and the levels at 0x114 + i, in the
    /// bytes they share.
    pub class_bytes: [u8; 6],
    /// + 0x118, + 0x11a, + 0x11c, + 0x120 (text), + 0x128, + 0x12c.
    pub w118: i16,
    pub w11a: i16,
    pub d11c: u32,
    pub text_120: Vec<u8>,
    pub d128: u32,
    pub d12c: u32,
    /// + 0x13c, + 0x13e, + 0x140, + 0x142.
    pub force: [i16; 4],
    /// + 0x154, + 0x158, + 0x15c.
    pub d154: u32,
    pub d158: u32,
    pub d15c: u32,
}

impl CreatureLuo {
    pub fn constructed() -> CreatureLuo {
        CreatureLuo { anim: 0x2711, speed: 1.0, class_bytes: [0xff, 0xff, 0xff, 0xff, 0, 0], ..Default::default() }
    }
}

/// One door's or placeable's part (virtual + 0x18 / + 0x48): + 0x304 / + 0x2a0, + 0xfc, + 0x338 /
/// + 0x2c8, the byte at + 0x344 / + 0x2dc and the list at + 0x32c / + 0x370.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lockable {
    /// The placeable's + 0x230, + 0x234, + 0x238 (the store's mask 1 copies them).
    pub d230: u32,
    pub d234: u32,
    pub d238: u32,
    pub d_a: u32,
    pub d_fc: u32,
    pub d_b: u32,
    pub b_c: u8,
    pub list: Vec<u32>,
}

/// A trigger's trap part (virtual + 0x40): + 0x2fc, + 0x308, + 0x328, + 0x2f8 and the faction
/// of the creature CServerExoApp::GetCreatureByGameObjectID(+ 0x328) finds (its stats' + 0x78).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Trap {
    pub armed: u32,
    pub d308: u32,
    pub d2f8: u32,
    /// None: no such creature.
    pub creator_78: Option<u32>,
}

/// What the compare reads of the object (the CSWSObject, `param_2`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ObjectNow {
    pub kind: u8,
    pub id: u32,
    /// + 0xdc, + 0xd8, + 0x94, + 0xa0.
    pub speed: f32,
    pub anim: u32,
    pub position: [f32; 3],
    pub orientation: [f32; 3],
    /// The object's area's + 0x124 (None: GetArea answers 0).
    pub area: Option<u32>,
    /// + 0x154: the effect list (id, value).
    pub effects: Vec<(u16, u32)>,
    /// Virtual + 0xd0; the CResRef virtual + 0xc8 gives.
    pub portrait: u16,
    pub portrait_resref: [u8; 16],
    pub door: Lockable,
    pub placeable: Lockable,
    pub trap: Option<Trap>,
}

/// What the compare reads of a creature (`local_28`, the object's virtual + 0x30 answer, its
/// stats block `s` at + 0x1198 and its animation object `x` at + 0x380).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CreatureNow {
    pub id: u32,
    /// + 0x154: the creature's effect list (id, value).
    pub effects: Vec<(u16, u32)>,
    /// + 0x1114, + 0x1116, + 0x1120, + 0x1118, + 0x520, + 0x511 (after ComputeAIState).
    pub w1114: u16,
    pub b1116: u8,
    pub w1120: u16,
    pub d1118: u32,
    pub d520: u32,
    pub b511: u8,
    /// The AI-state reputation: 2 with no player creature.
    pub reputation: u8,
    /// + 0xd8, + 0x548, virtual + 0xc4.
    pub anim: u32,
    pub d548: u32,
    pub v_c4: u32,
    /// + 0x94, + 0xa0 (the creature's own, which the position tests use).
    pub position: [f32; 3],
    pub orientation: [f32; 3],
    /// The creature's own area's + 0x124 (None: GetArea answers 0).
    pub area: Option<u32>,
    /// + 0x1138.
    pub d1138: u32,
    /// The animation object's + 0x8c, + 0x28 and + 0x23c.
    pub x_8c: i32,
    pub x_28: u32,
    pub x_23c: u32,
    /// The stats' class count (+ 0x8d), class ids (+ 0xab + i * 0x28) and.
    pub class_ids: Vec<u8>,
    pub class_levels: Vec<u8>,
    /// Stats + 0xe0, text at + 0xe4, + 0xec, + 0x64, + 0x18a, + 0x18c; + 0xf8, + 0x1110, text at + 0x18.
    pub s_e0: u16,
    pub s_text_e4: Vec<u8>,
    pub s_ec: u8,
    pub s_64: u8,
    pub s_18a: i16,
    pub s_18c: i16,
    pub d_f8: u32,
    pub d1110: u32,
    pub text_18: Vec<u8>,
    pub floats: [f64; 2],
    /// + 0xe4, + 0xe8 (words), virtual + 0x9c(1), virtual + 0x98(1).
    pub hp_e4: i16,
    pub hp_e8: i16,
    pub hp_9c: i16,
    pub hp_98: i16,
    /// Stats + 0x12e, + 0x130, + 0x132 and GetMaxForcePoints.
    pub s_12e: i16,
    pub s_130: i16,
    pub s_132: i16,
    pub max_force: i16,
    /// The word at 0x10e8, whether (0x1114 & 0x40) == 0x40, the faction's GetSingletonParty,
    /// the word at 0x1038, and whether the faction's GetLeader is this creature.
    pub d10e8: u32,
    pub flag_40: bool,
    pub singleton: u32,
    pub d1038: u32,
    pub leader_is_self: bool,
    /// CSWSObject::GetDamageLevel of the creature, and the byte gives (the store).
    pub damage_level: u8,
    pub detect: u8,
    /// The path's last point as the store reads it (the animation object's + 0x90 array, when
    /// it is not null and the count is not 0).
    pub stored_path_end: Option<[f32; 2]>,
    /// + 0x230, + 0x234, + 0x238.
    pub d230: u32,
    pub d234: u32,
    pub d238: u32,
}

/// The visibility group's inputs (0x8000).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VisibleGroup {
    /// The player's creature (None: the player has no game object or it is no creature) and the
    /// object's creature id.
    pub player_creature: Option<u32>,
    pub object_creature: Option<u32>,
    /// CServerExoApp::GetModule is not 0 and its list's count of the object creature's id.
    pub module_count: Option<u32>,
    /// The byte at + 4 of the object creature's visible-list element for the player's creature.
    pub element: Option<u8>,
}

/// The circumstances of one compare.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Context {
    /// `param_4`: the object is the player's own.
    pub own: bool,
    /// The player's creature's faction lists the object's creature.
    pub friendly: bool,
    /// CServerExoApp::GetClientObjectByObjectId(the object's id) is not 0.
    pub client_object: bool,
}

/// What the compare did besides finding the mask.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub mask: u32,
    /// The creature's animation object's + 0x23c was set to 0.
    pub clear_path_flag: bool,
    /// A trigger's + 0x2f8 was set to this.
    pub set_trap_2f8: Option<u32>,
}

/// . `last_point(n)` reads the creature's path point `n`
/// (the animation object's + 0x90 array, entry n * 2 - 2 and n * 2 - 1), asked only for a
/// moving creature whose path count is not 0; `visible` the 0x8000 group's inputs.
pub fn mask(
    object: &ObjectNow,
    creature: Option<&CreatureNow>,
    luo: &CreatureLuo,
    cx: &Context,
    visible: &VisibleGroup,
    last_point: impl FnOnce(u16) -> Option<[f32; 2]>,
) -> Outcome {
    let mut out = Outcome::default();
    let mut m = 0u32;
    if object.kind == TYPE_CREATURE {
        let Some(c) = creature else { return out };
        creature_mask(object, c, luo, cx, visible, last_point, &mut m, &mut out);
    }
    if matches!(object.kind, TYPE_ITEM | TYPE_DOOR | TYPE_AREA_OF_EFFECT | TYPE_PLACEABLE) {
        if !same_float(object.speed, luo.speed) {
            m |= 4;
        }
        if luo.anim != object.anim {
            m |= 4;
        }
        let d = difference(luo.position, object.position);
        if f64::from(dot(d, d)) >= POSITION_EPSILON {
            m |= 1;
        }
        if f64::from(dot(luo.orientation, object.orientation)) < ORIENTATION_LIMIT {
            m |= 2;
        }
        if luo.portrait != object.portrait || luo.portrait_resref != object.portrait_resref {
            m |= 0x20;
        }
        if let Some(a) = object.area
            && a != luo.area
        {
            m |= 3;
        }
        let luo_effects: Vec<(u16, u32)> = luo.effects.iter().map(|e| (e.0, e.1)).collect();
        if !effects_equal(&luo_effects, &object.effects) {
            m |= 8;
        }
        if object.kind == TYPE_DOOR {
            let d = &object.door;
            if !(d.d_a == luo.d_ec && d.d_fc == luo.d_f0 && d.d_b == luo.d_e0 && u32::from(d.b_c) == luo.d_e4 && lists_equal(&d.list, &luo.list)) {
                m |= 0x10;
            }
        } else if object.kind == TYPE_PLACEABLE {
            let p = &object.placeable;
            if !(p.d_a == luo.d_ec && p.d_fc == luo.d_f0 && p.d_b == luo.d_e0 && u32::from(p.b_c) == luo.d_e4 && lists_equal(&p.list, &luo.list)) {
                m |= 0x10;
            }
        }
    }
    if object.kind == TYPE_TRIGGER
        && let Some(t) = &object.trap
        && t.armed != 0
    {
        if t.d308 != luo.d_e4 {
            m |= 0x10;
        }
        match t.creator_78 {
            None => {
                if luo.d_e8 != t.d2f8 {
                    m |= 0x10;
                }
            }
            Some(v) => {
                if t.d2f8 != v {
                    out.set_trap_2f8 = Some(v);
                }
                if luo.d_e8 != v {
                    m |= 0x10;
                }
            }
        }
    }
    out.mask |= m;
    out
}

/// `fucompp` equality: unordered is "different".
fn same_float(a: f32, b: f32) -> bool {
    a == b
}

#[allow(clippy::too_many_arguments)]
fn creature_mask(
    o: &ObjectNow,
    c: &CreatureNow,
    luo: &CreatureLuo,
    cx: &Context,
    vis: &VisibleGroup,
    last_point: impl FnOnce(u16) -> Option<[f32; 2]>,
    m: &mut u32,
    out: &mut Outcome,
) {
    if luo.w62 != c.w1114 || luo.b64 != c.b1116 || luo.w66 != c.w1120 || luo.d70 != c.d1118 || luo.reputation != c.reputation || luo.d68 != c.d520 || luo.b6c != c.b511 {
        *m |= 0x40;
    }
    let luo_effects: Vec<(u16, u32)> = luo.effects.iter().map(|e| (e.0, e.1)).collect();
    // A creature's own effect list (its + 0x154), where the other types use the object's.
    if !effects_equal(&luo_effects, &c.effects) {
        *m |= 8;
    }
    if !same_float(o.speed, luo.speed) || luo.anim != c.anim {
        *m |= 4;
    }
    if (c.anim == 0x2719 || c.anim == 0x277d) && c.d548 != 0x7f00_0000 && c.d548 != luo.d78 {
        *m |= 6;
    }
    if c.v_c4 != luo.d74 {
        *m |= 2;
    }
    // The class block. The ids and the levels share bytes (see the module notes).
    let mut classes_differ = false;
    for (i, (&id, &level)) in c.class_ids.iter().zip(&c.class_levels).enumerate() {
        if id != luo.class_bytes.get(i).copied().unwrap_or(0) || level != luo.class_bytes.get(i + 2).copied().unwrap_or(0) {
            classes_differ = true;
            break;
        }
    }
    if classes_differ
        || c.s_e0 != luo.w104
        || c.s_text_e4 != luo.text_108
        || c.s_ec != luo.b110
        || c.s_64 != luo.b111
        || c.s_18a != luo.w118
        || c.s_18c != luo.w11a
        || c.d_f8 != luo.d128
        || c.d1110 != luo.d11c
        || c.text_18 != luo.text_120
    {
        *m |= 0x1000;
    }
    if !animation_stationary(c.anim as u16) {
        let n = (c.x_8c - (c.x_8c >> 31)) >> 1;
        let n = n as u16;
        if n != 0
            && let Some(p) = last_point(n)
        {
            let d = difference([p[0], p[1], 0.0], luo.path_end);
            if f64::from(dot(d, d)) >= POSITION_EPSILON || c.x_23c != 0 {
                out.clear_path_flag = true;
                *m |= 7;
            }
        }
        if c.d1138 == 1 && f64::from(dot(luo.orientation, c.orientation)) < ORIENTATION_LIMIT {
            *m |= 3;
        }
    } else if *m & 4 == 0 {
        let d = difference(luo.position, c.position);
        if f64::from(dot(d, d)) >= POSITION_EPSILON
            || c.area.is_some_and(|a| a != luo.area)
            || f64::from(dot(luo.orientation, c.orientation)) < ORIENTATION_LIMIT
        {
            *m |= 3;
        }
    } else {
        *m |= 3;
    }
    if far_apart(luo.floats[0], c.floats[0]) || far_apart(luo.floats[1], c.floats[1]) {
        *m |= 0x100;
    }
    if cx.own || cx.friendly {
        if luo.hp[1] != c.hp_e4 || luo.hp[0] != c.hp_9c || luo.hp[2] != c.hp_e8 || luo.hp[3] != c.hp_98 {
            *m |= 0x400;
        }
        if luo.force[1] != c.s_12e || luo.force[0] != c.s_130 || luo.force[2] != c.s_132 || luo.force[3] != c.max_force {
            *m |= 0x80000;
        }
    }
    if (cx.client_object || cx.own)
        && !(c.d10e8 == luo.d12c
            && u32::from(c.flag_40) == luo.flag_40
            && c.singleton == luo.singleton
            && c.d1038 == luo.d1038
            && u32::from(c.leader_is_self) == luo.leader)
    {
        *m |= 0x4000;
    }
    if let (Some(_), Some(oc)) = (vis.player_creature, vis.object_creature) {
        if vis.player_creature == Some(oc) {
            if vis.module_count.is_some_and(|n| n != luo.visible_bit_4) {
                *m |= 0x8000;
            }
        } else {
            match vis.element {
                None => {
                    if luo.visible_bit_1 == 1 || luo.visible_bit_0 == 1 || luo.visible_bit_4 == 1 {
                        *m |= 0x8000;
                    }
                }
                Some(e) => {
                    if u32::from((e >> 1) & 1) != luo.visible_bit_1 || u32::from(e & 1) != luo.visible_bit_0 || u32::from((e >> 4) & 1) != luo.visible_bit_4 {
                        *m |= 0x8000;
                    }
                }
            }
        }
    }
    if c.damage_level != luo.damage_level {
        *m |= 0x800;
    }
    if luo.portrait != o.portrait || luo.portrait_resref != o.portrait_resref {
        *m |= 0x20;
    }
    if cx.own && u32::from(luo.b60) != c.x_28 {
        *m |= 7;
    }
    if luo.d154 != c.d230 || luo.d15c != c.d238 || luo.d158 != c.d234 {
        *m |= 0x100000;
    }
    out.mask = *m;
}

/// A part of the store the game still does with its own functions (allocation, frees and
/// string assignment): the adapter calls them with the arguments given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreOp {
    /// : the LUO's effect list becomes the object's.
    Effects,
    /// on the door's list at + 0x32c and the LUO's + 0xd4.
    DoorList,
    /// on the placeable's list at + 0x370 and the LUO's + 0xd4.
    PlaceableList,
    /// CExoString::operator=(luo + 0x108) from the stats' + 0xe4.
    Text108,
    /// CExoString::operator=(luo + 0x120) from the creature's + 0x18.
    Text120,
}

/// : copies the compared values into the LUO for the
/// mask's bits. The effect list, the lockable lists and the two strings are returned as game
/// operations. `creature` is None for a non-creature, `vis` the 0x8000 group's inputs.
pub fn store(mask: u32, o: &ObjectNow, creature: Option<&CreatureNow>, vis: &VisibleGroup, luo: &mut CreatureLuo) -> Vec<StoreOp> {
    let mut ops = Vec::new();
    luo.object_type = o.kind;
    if mask & 4 != 0 {
        luo.speed = o.speed;
        luo.anim = o.anim;
    }
    if mask & 1 != 0 {
        luo.position = o.position;
        luo.area = o.area.unwrap_or(0x7f00_0000);
    }
    if mask & 2 != 0 {
        luo.orientation = o.orientation;
        if let (TYPE_CREATURE, Some(c)) = (o.kind, creature) {
            luo.d74 = c.v_c4;
        }
        if (o.anim == 0x2719 || o.anim == 0x277d)
            && let Some(c) = creature
        {
            luo.d78 = c.d548;
        }
    }
    if mask & 0x20 != 0 {
        luo.portrait = o.portrait;
        for (to, from) in luo.portrait_resref.iter_mut().zip(o.portrait_resref) {
            *to = from.to_ascii_lowercase();
        }
    }
    if mask & 8 != 0 {
        ops.push(StoreOp::Effects);
    }
    if mask & 0x10 != 0 {
        match o.kind {
            TYPE_DOOR => {
                ops.push(StoreOp::DoorList);
                luo.d_e0 = o.door.d_b;
                luo.d_e4 = u32::from(o.door.b_c);
                luo.d_ec = o.door.d_a;
                luo.d_f0 = o.door.d_fc;
            }
            TYPE_PLACEABLE => {
                ops.push(StoreOp::PlaceableList);
                luo.d_e0 = o.placeable.d_b;
                luo.d_e4 = u32::from(o.placeable.b_c);
                luo.d_ec = o.placeable.d_a;
                luo.d_f0 = o.placeable.d_fc;
            }
            TYPE_TRIGGER => {
                if let Some(t) = o.trap.as_ref().filter(|t| t.armed != 0) {
                    luo.d_e8 = t.d2f8;
                    luo.d_e4 = t.d308;
                }
            }
            _ => {}
        }
    }
    if o.kind == TYPE_PLACEABLE && mask & 1 != 0 {
        luo.d154 = o.placeable.d230;
        luo.d15c = o.placeable.d238;
        luo.d158 = o.placeable.d234;
    }
    let (TYPE_CREATURE, Some(c)) = (o.kind, creature) else { return ops };
    if mask & 4 != 0 {
        luo.b60 = c.x_28 as u8;
    }
    if mask & 0x40 != 0 {
        luo.w62 = c.w1114;
        luo.b64 = c.b1116;
        luo.w66 = c.w1120;
        luo.d70 = c.d1118;
        luo.d68 = c.d520;
        luo.b6c = c.b511;
        luo.reputation = c.reputation;
    }
    if mask & 4 != 0
        && !animation_stationary(luo.anim as u16)
        && let Some(p) = c.stored_path_end
    {
        luo.path_end = [p[0], p[1], 0.0];
    }
    if mask & 0x100 != 0 {
        luo.floats = [c.floats[0] as f32, c.floats[1] as f32];
    }
    if mask & 0x800 != 0 {
        luo.damage_level = c.damage_level;
    }
    if mask & 0x400 != 0 {
        luo.hp = [c.hp_9c, c.hp_e4, c.hp_e8, c.hp_98];
    }
    if mask & 0x80000 != 0 {
        luo.force = [c.s_130, c.s_12e, c.s_132, c.max_force];
    }
    if mask & 0x4000 != 0 {
        luo.d12c = c.d10e8;
        luo.flag_40 = u32::from(c.flag_40);
        luo.singleton = c.singleton;
        luo.leader = u32::from(c.leader_is_self);
        luo.d1038 = c.d1038;
    }
    if mask & 0x8000 != 0
        && let Some(pc) = vis.player_creature
    {
        if pc == c.id {
            if let Some(n) = vis.module_count {
                luo.visible_bit_4 = n;
            }
        } else {
            match vis.element {
                None => {
                    luo.visible_bit_1 = 0;
                    luo.visible_bit_0 = 0;
                    luo.visible_bit_4 = 0;
                }
                Some(e) => {
                    luo.visible_bit_1 = u32::from((e >> 1) & 1);
                    luo.visible_bit_0 = u32::from(e & 1);
                    luo.visible_bit_4 = u32::from((e >> 4) & 1);
                }
            }
        }
    }
    if mask & 0x20000 != 0 {
        luo.detect = c.detect;
    }
    if mask & 0x1000 != 0 {
        luo.w104 = c.s_e0;
        ops.push(StoreOp::Text108);
        luo.b110 = c.s_ec;
        luo.b111 = c.s_64;
        luo.w118 = c.s_18a;
        luo.w11a = c.s_18c;
        luo.d11c = c.d1110;
        ops.push(StoreOp::Text120);
        luo.d128 = c.d_f8;
        for (i, (&id, &level)) in c.class_ids.iter().zip(&c.class_levels).enumerate() {
            if let Some(b) = luo.class_bytes.get_mut(i) {
                *b = id;
            }
            if let Some(b) = luo.class_bytes.get_mut(i + 2) {
                *b = level;
            }
        }
    }
    if mask & 0x100000 != 0 {
        luo.d154 = c.d230;
        luo.d15c = c.d238;
        luo.d158 = c.d234;
    }
    ops
}

/// : the detect BYTE the store keeps at the LUO's + 0xb4 (mask 0x20000):
/// GetDetectMode is 1 (bit 0), + 0x511 is 1 (bit 1), + 0x512 is 1, 2, 3, 5, 6 or 4 (bits 2, 3
/// 4, 5, 6, 7). WORD without its last five bits.
pub fn detect_byte(s: &crate::player_update::Status) -> u8 {
    let mut b = u8::from(s.detect_mode == 1);
    if s.byte_511 == 1 {
        b |= 2;
    }
    for (value, bit) in [(1u8, 4u8), (2, 8), (3, 0x10), (5, 0x20), (6, 0x40), (4, 0x80)] {
        if s.byte_512 == value {
            b |= bit;
        }
    }
    b
}

/// ([`StoreOp::Effects`]): frees the LUO's entries and
/// empties its list (SetSize(0)), then walks the object's entries and adds a copy (id, value
/// BYTE + 8) of each one the list being rebuilt does not already hold: an entry is held when one
/// has its id and, for a beam (`GetIsBeam`), its value and BYTE too. So the LUO keeps one entry
/// per id (the first) for everything but beams; the compare ([`effects_equal`]) tests ids the
/// same way, so the dropped duplicates never make a difference there.
pub fn store_effects(object: &[(u16, u32, u8)]) -> Vec<(u16, u32, u8)> {
    let mut out: Vec<(u16, u32, u8)> = Vec::new();
    for &e in object {
        let held = out.iter().any(|x| x.0 == e.0 && (!crate::rest::is_beam(e.0) || (x.1 == e.1 && x.2 == e.2)));
        if !held {
            out.push(e);
        }
    }
    out
}

/// ([`StoreOp::DoorList`], [`StoreOp::PlaceableList`]): the LUO's
/// list emptied (SetSize(0)) and every DWORD of the source added.
pub fn store_list(source: &[u32]) -> Vec<u32> {
    source.to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_detect_byte_is_the_status_words_low_bits() {
        use crate::player_update::{Status, status_flags};
        for m in 0..3u8 {
            for b511 in 0..3u8 {
                for b512 in 0..8u8 {
                    let s = Status { detect_mode: m, byte_511: b511, byte_512: b512, ..Default::default() };
                    let w = status_flags(&s);
                    // The WORD's bit 9 (+ 0x512 == 4) is the BYTE's bit 7.
                    let want = (w & 0x7f) as u8 | if w & 0x200 != 0 { 0x80 } else { 0 };
                    assert_eq!(detect_byte(&s), want);
                }
            }
        }
    }

    #[test]
    fn the_effect_lists_compare_as_sets() {
        assert!(effects_equal(&[(1, 5), (2, 6)], &[(2, 9), (1, 7)]));
        assert!(!effects_equal(&[(1, 5)], &[(1, 5), (3, 1)]));
        assert!(effects_equal(&[], &[]));
        // A beam (2037) is compared by value as well.
        assert!(crate::rest::is_beam(0x7f5));
        assert!(!effects_equal(&[(0x7f5, 1)], &[(0x7f5, 2)]));
        assert!(effects_equal(&[(0x7f5, 1)], &[(0x7f5, 1)]));
    }

    #[test]
    fn three_classes_never_settle() {
        // The ids go to + 0x112.., the levels to + 0x114..: id 2 and level 0 share a byte.
        let c = CreatureNow { class_ids: vec![3, 4, 5], class_levels: vec![7, 8, 9], ..Default::default() };
        let mut bytes = [0u8; 6];
        for i in 0..3 {
            bytes[i] = c.class_ids[i];
            bytes[i + 2] = c.class_levels[i];
        }
        assert_eq!(bytes, [3, 4, 5, 8, 9, 0]);
        let luo = CreatureLuo { class_bytes: bytes, ..Default::default() };
        let o = ObjectNow { kind: 5, ..Default::default() };
        let out = mask(&o, Some(&c), &luo, &Context::default(), &VisibleGroup::default(), |_| None);
        assert_eq!(out.mask & 0x1000, 0x1000);
        // Two classes settle.
        let c2 = CreatureNow { class_ids: vec![3, 4], class_levels: vec![7, 8], ..Default::default() };
        let luo2 = CreatureLuo { class_bytes: [3, 4, 7, 8, 0, 0], ..Default::default() };
        let out = mask(&o, Some(&c2), &luo2, &Context::default(), &VisibleGroup::default(), |_| None);
        assert_eq!(out.mask & 0x1000, 0);
    }

    #[test]
    fn the_path_flag_clears_and_the_trap_syncs() {
        let o = ObjectNow { kind: 5, ..Default::default() };
        let c = CreatureNow { anim: 0x2712, x_8c: 4, x_23c: 1, ..Default::default() };
        let luo = CreatureLuo::default();
        let out = mask(&o, Some(&c), &luo, &Context::default(), &VisibleGroup::default(), |n| {
            assert_eq!(n, 2);
            Some([0.0, 0.0])
        });
        assert!(out.clear_path_flag);
        assert_eq!(out.mask & 7, 7);
        let t = ObjectNow { kind: 7, trap: Some(Trap { armed: 1, d308: 0, d2f8: 3, creator_78: Some(9) }), ..Default::default() };
        let out = mask(&t, None, &CreatureLuo { d_e8: 9, ..Default::default() }, &Context::default(), &VisibleGroup::default(), |_| None);
        assert_eq!((out.mask, out.set_trap_2f8), (0, Some(9)));
    }

    /// The own flag is an input of each compare (the game's passes object id == the player's game object
    /// id, read afresh on every pass), not a state kept per object: when a switch moves SetGameObject from one
    /// creature to another, the old one's next compare drops the own-only parts (hit points, Force points, the
    /// leader block, the player's own flag) and the new one's takes them up, against the same stored LUO.
    #[test]
    fn a_switch_moves_the_own_flag_with_the_players_game_object() {
        let o = ObjectNow { kind: 5, ..Default::default() };
        let luo = CreatureLuo::default();
        // The creature's hit points differ from what the player was last sent, and its leader block too.
        let c = CreatureNow { hp_e4: 90, hp_9c: 100, d10e8: 3, x_28: 2, ..Default::default() };
        let own = Context { own: true, ..Default::default() };
        let other = Context::default();
        let vis = VisibleGroup::default();
        // Before the switch the creature is the player's own: its hit points and the leader block are sent.
        let before = mask(&o, Some(&c), &luo, &own, &vis, |_| None).mask;
        assert_eq!(before & 0x400, 0x400);
        assert_eq!(before & 0x4000, 0x4000);
        assert_eq!(before & 7, 7, "the own byte differs: position, facing and animation follow");
        // After it, the same creature against the same LUO is not own: none of those, and a friendly one only the points.
        let after = mask(&o, Some(&c), &luo, &other, &vis, |_| None).mask;
        assert_eq!(after & (0x400 | 0x4000), 0);
        let friendly = mask(&o, Some(&c), &luo, &Context { friendly: true, ..Default::default() }, &vis, |_| None).mask;
        assert_eq!((friendly & 0x400, friendly & 0x4000), (0x400, 0));
        // The creature the player took gets the own parts from its next compare.
        let taken = mask(&o, Some(&c), &luo, &own, &vis, |_| None).mask;
        assert_eq!(taken, before);
    }
}
