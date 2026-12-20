//! The game-object update records (major 5 minor 1, CSWSMessage's GameObjUpdate machinery).
//!
//! A 5/1 frame is a run of records the per-player update appends to one
//! message: 'A' (an object the player sees for the first time), 'U' (what changed on one)
//! 'D' (gone), 'P' 5 (appearance), 'I' (the player's own sheet), 'G' records (inventory
//! character sheet). Each record writer appends to the message object; the frame is sent once
//! at the end. So the standalone flow works per record: the runtime compares the bytes one writer call
//! appended (the message's write offset before and after) with what this module builds.
//!
//! The writers compare against per-player "last update" objects (LUOs) and the compare and
//! store steps around them mutate those; the writers themselves are nearly pure. This module
//! holds the 'U' record, (WriteGameObjUpdate_UpdateObject), whose only state
//! change is the path flag below, as a function of the values it reads.

use crate::ids::ClientId;
use crate::loc::LocWire;
use crate::write::{Writer, x87_round_trip};

/// CGameObject's type byte (+8) of a creature.
pub const CREATURE: u8 = 5;
pub const RECORD_UPDATE: u8 = b'U';

// --- the 0x4 bit's animation sets --------------------------------------------------------

/// The attack animations, which send the combat round's attacks.
pub fn anim_sends_attacks(anim: u16) -> bool {
    anim == 0x2719 || anim == 0x277d
}

/// The animations that send the creature's action and its object.
pub fn anim_sends_action(anim: u16) -> bool {
    matches!(anim, 0x271f | 0x2720 | 0x2af8 | 0x2721 | 0x2722 | 0x2723 | 0x2724 | 0x274d | 0x28a1)
}

/// The animations that also send the action's target (object or point) and.
pub fn anim_sends_target(anim: u16) -> bool {
    matches!(anim, 0x2721 | 0x2722 | 0x2723 | 0x2724 | 0x274d | 0x28a1)
}

/// CSWSObject::AnimationStationary: 0 for the moving animations.
pub fn animation_stationary(anim: u16) -> bool {
    !matches!(anim, 0x2712 | 0x2713 | 0x2714 | 0x275e | 0x275f | 0x2765 | 0x2764 | 0x2767 | 0x2766 | 0x276d | 0x276e | 0x2795)
}

/// One CSWSAttack of the combat round (GetAttack(i) = round + 4 + i * 0x17c).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Attack {
    /// at + 0xc (an object id, in the wire form), + 0x12, + 0x14, + 8 (WORDs), + 0x5c (BYTE), + 0x64 (WORD).
    pub target: ClientId,
    pub w12: u16,
    pub w14: u16,
    pub w08: u16,
    pub b5c: u8,
    pub w64: u16,
    /// : the sum of the 14 shorts at + 0x1c that aren't negative, as a WORD.
    pub damage: u16,
    /// at + 0x40, + 0x48 (BOOLs), + 0x3a (BYTE).
    pub b40: u32,
    pub b48: u32,
    pub b3a: u8,
}

/// over the attack's 14 shorts at + 0x1c.
pub fn attack_damage(shorts: &[i16; 14]) -> u16 {
    shorts.iter().filter(|&&s| s > -1).map(|&s| s as i32).sum::<i32>() as u16
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionTarget {
    /// at + 0x1e0 when it isn't OBJECT_INVALID: BYTE 1, OBJID (wire form).
    Object(ClientId),
    /// Otherwise BYTE 2 and the point at + 0x1d4.
    Point([u32; 3]),
}

/// The creature part of the 0x4 bit's first block (after the animation WORD).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CreatureAnimation {
    /// The combat round's BYTE at + 0xabc; `attacks` holds that many plus one.
    pub attack_byte: u8,
    pub attacks: Vec<Attack>,
    /// at + 0x1e4; for action 0x31 the item in inventory slot 0x10 (its + 0x14, or
    /// OBJECT_INVALID), else + 0x1064.
    pub action: u32,
    pub action_object: ClientId,
    pub target: Option<ActionTarget>,
    pub dword_1ec: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Vfx {
    pub key: u32,
    pub id: u16,
    pub object: ClientId,
    pub byte8: u8,
    pub beam: bool,
}

fn same(a: &Vfx, b: &Vfx, beam: bool) -> bool {
    if beam { a.id == b.id && a.byte8 == b.byte8 && a.object == b.object } else { a.id == b.id }
}

/// The 0x8 bit's delta: every current entry the LUO doesn't
/// have is added ('A'), unless it is a beam already pending or a non-beam whose id was already
/// added; then every LUO entry the object no longer has is deleted ('D'). Pending entries are
/// unique by (entry, kind).
pub fn effect_delta(current: &[Vfx], last: &[Vfx]) -> Vec<(u8, Vfx)> {
    let mut pending: Vec<(u8, Vfx)> = Vec::new();
    let mut added_ids: Vec<u16> = Vec::new();
    let add = |pending: &mut Vec<(u8, Vfx)>, kind: u8, v: Vfx| {
        if !pending.iter().any(|(k, p)| *k == kind && p.key == v.key) {
            pending.push((kind, v));
        }
    };
    for c in current {
        if c.beam {
            if pending.iter().any(|(_, p)| same(p, c, true)) {
                continue;
            }
        } else if added_ids.contains(&c.id) {
            continue;
        }
        if !last.iter().any(|l| same(l, c, c.beam)) {
            add(&mut pending, b'A', *c);
            added_ids.push(c.id);
        }
    }
    for l in last {
        if !current.iter().any(|c| same(c, l, l.beam)) {
            add(&mut pending, b'D', *l);
        }
    }
    pending
}

/// The 0x10 bit's inputs: a trigger, a door (+ 0x18) or a
/// placeable (+ 0x48). `reputation` is CSWSObject::GetReputation(object, player creature
/// 0); `faction` the object's, `player_faction` the player
/// creature's stats + 0x78.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lockable {
    #[default]
    None,
    /// at + 0x2fc (trapped), then the BOOL is sent only when it is set.
    Trigger { trapped: u32, reputation: i32, faction: u32, player_faction: u32 },
    /// Door: flag BYTE + 0x344, + 0x338, the detected-by count ( list, the player
    /// creature's id), + 0x304, + 0xfc. Placeable: + 0x2dc, + 0x2c8, its list, + 0x2a0, + 0xfc.
    DoorOrPlaceable { reputation: i32, faction: u32, player_faction: u32, flag: u8, detectable: u32, detected_by_player: u32, locked: u32, dword_fc: u32 },
    /// What a decoder returns: the BOOLs as the wire carried them (the first `count` of
    /// `bools`). A trapped trigger: hostile. A door or placeable: hostile, shows, locked,
    /// dword_fc == 1. (The inputs those four are computed from are the server's; the client
    /// never sees them.)
    Wire { count: u8, bools: [u32; 4] },
}

impl Lockable {
    /// The wire BOOLs of a decoded 0x10 block, from the first `bools.len` (at most 4) values.
    pub fn from_wire(bools: &[u32]) -> Lockable {
        let mut out = [0; 4];
        let n = bools.len().min(4);
        out[..n].copy_from_slice(&bools[..n]);
        Lockable::Wire { count: n as u8, bools: out }
    }
}

fn lockable_bools(l: &Lockable) -> Vec<u32> {
    match *l {
        Lockable::Wire { count, bools } => bools[..(count as usize).min(4)].to_vec(),
        Lockable::None => vec![],
        Lockable::Trigger { trapped, reputation, faction, player_faction } => {
            if trapped == 0 {
                vec![]
            } else {
                vec![(reputation < 0x5a && faction != player_faction) as u32]
            }
        }
        Lockable::DoorOrPlaceable { reputation, faction, player_faction, flag, detectable, detected_by_player, locked, dword_fc } => {
            let hostile = reputation < 0x5a && faction != player_faction;
            let shows = flag != 0 || reputation > 0x59 || faction == player_faction || detected_by_player != 0;
            vec![hostile as u32, (shows && detectable != 0) as u32, (locked == 1) as u32, (dword_fc == 1) as u32]
        }
    }
}

/// The creature path (CSWSCreature + 0x380) the 0x4 bit sends after the 0x10 block.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Path {
    /// The path's + 0x28 low byte, sent only for the player's own creature; a set byte with
    /// the creature's + 0x113c == 1 clears that flag (the writer's one state change) and sends 0.
    pub byte_28: u8,
    pub own_creature: bool,
    pub flag_113c: u32,
    pub stationary: bool,
    /// at + 0x8c and + 0x9c (halved, as ints), + 0x1138 (BOOL) and + 0x1130 (FLOAT).
    pub count_8c: i32,
    pub start_9c: i32,
    pub bool_1138: u32,
    pub float_1130: u32,
    /// The points at + 0x90 (x, y; 8 bytes each), from start to count.
    pub points: Vec<(u32, u32)>,
    /// The third DWORD of each point on the wire. The writer sends 0 for every point (this is
    /// empty); a decoder keeps what the frame carried so the record builds back exactly.
    pub point_z: Vec<u32>,
}

impl Path {
    /// The first BYTE and whether the writer clears + 0x113c.
    pub fn flag(&self) -> (u8, bool) {
        let b = if self.own_creature { self.byte_28 } else { 0 };
        if b != 0 && self.flag_113c == 1 { (0, true) } else { (b, false) }
    }

    /// The point range the writer sends (start..end, as the game's ints).
    pub fn range(&self) -> (i32, i32) {
        let n = (self.count_8c / 2) as u16;
        let s = self.start_9c / 2;
        (s, n as i32)
    }
}

/// The creature-only fields after the path.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CreatureFields {
    /// 0x40: WORD + 0x1114, BYTE + 0x1116, WORD + 0x1120, BYTE the player's AI-state
    /// reputation of it (2 without a player creature), BYTE + 0x511, BOOL + 0x11e4, BOOL
    /// at + 0x520, and OBJID + 0x1118 when the + 0x1116 BYTE is 2.
    pub w1114: u16,
    pub b1116: u8,
    pub w1120: u16,
    pub ai_reputation: u8,
    pub b511: u8,
    pub bool_11e4: u32,
    pub bool_520: u32,
    pub id_1118: ClientId,
    pub floats_100: [u32; 2],
    /// 0x40000: + 0x90 (the area).
    pub area: ClientId,
    /// 0x200: the position's x and y through `_ftol2`.
    pub tile: [u32; 2],
    /// 0x400: dispatch table + 0x9c(1), + 0xe4, + 0xe8, dispatch table + 0x98(1).
    pub hit_points: [u16; 4],
    /// 0x80000: stats + 0x130, + 0x12e, + 0x132, GetMaxForcePoints.
    pub force_points: [u16; 4],
    /// 0x10000: stats + 0x34 and + 0x3c.
    pub names: Option<(LocWire, LocWire)>,
    /// 0x4000.
    pub party: Party,
    /// 0x8000: None without a player creature (nothing sent).
    pub visibility: Option<[u32; 3]>,
    /// 0x20000: byte (`detect_byte`).
    pub detect: u8,
    /// 0x800: CSWSObject::GetDamageLevel.
    pub damage_level: u8,
    /// 0x1000.
    pub sheet: Sheet,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Party {
    pub bool_10e8: u32,
    /// (+ 0x1114 & 0x40) == 0x40.
    pub flag_40: bool,
    pub singleton: u32,
    pub leader: bool,
    pub bool_1038: u32,
    /// at + 0x1034 and that creature's names, when + 0x1038 is set.
    pub commander: Option<(ClientId, LocWire, LocWire)>,
    pub bool_10f8: u32,
    pub bool_10f4: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sheet {
    /// WORD stats + 0xe0, STR stats + 0xe4, BYTE stats + 0xec, BYTE stats + 0x64, WORD stats
    /// at + 0x18a, WORD stats + 0x18c, DWORD + 0x1110, STR the tag (+ 0x18), BOOL + 0xf8.
    pub w0e0: u16,
    pub s0e4: Vec<u8>,
    pub b0ec: u8,
    pub b064: u8,
    pub w18a: u16,
    pub w18c: u16,
    pub d1110: u32,
    pub tag: Vec<u8>,
    pub bool_f8: u32,
    /// Per class (stats + 0x8d of them): the class BYTE (+ 0xab + i * 0x28) and the level
    /// (+ 0xac + i * 0x28).
    pub classes: Vec<(u8, u8)>,
}

/// : bit 0 detect mode 1 (CSWSCreature::GetDetectMode), bit 1 + 0x511 == 1
/// then + 0x512's values 1, 2, 3, 5, 6, 4 as bits 2..7.
pub fn detect_byte(detect_mode: u8, b511: u8, b512: u8) -> u8 {
    let mut b = (detect_mode == 1) as u8;
    if b511 == 1 {
        b |= 2;
    }
    b |= match b512 {
        1 => 4,
        2 => 8,
        3 => 0x10,
        5 => 0x20,
        6 => 0x40,
        4 => 0x80,
        _ => 0,
    };
    b
}

/// What writes for one object.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UpdateObject {
    pub object_type: u8,
    /// The object, in the wire form (`ServerId::client` of the server's id).
    pub id: ClientId,
    pub mask: u32,
    /// 0x1: + 0x94; 0x2: + 0xa0 and, for a creature, its GetLockOrientationToObject (dispatch table
    /// at + 0xc4): BYTE 0 for OBJECT_INVALID, else BYTE 1 and the id (wire form).
    pub position: [u32; 3],
    pub orientation: [u32; 3],
    pub orientation_target: Option<ClientId>,
    /// 0x20: GetPortraitId and, for 0xfffe and up, GetPortrait's resref.
    pub portrait: u16,
    pub portrait_resref: [u8; 16],
    /// 0x4: FLOAT + 0xdc, WORD + 0xd8, the creature's extras.
    pub anim_speed: u32,
    pub animation: u16,
    pub creature_animation: Option<CreatureAnimation>,
    /// 0x8.
    pub effects: Vec<(u8, Vfx)>,
    /// 0x10.
    pub lockable: Lockable,
    /// For a creature: the path (0x4) and the rest.
    pub path: Path,
    pub creature: CreatureFields,
}

fn x87(w: &mut Writer, bits: u32) {
    w.dword(x87_round_trip(bits));
}

/// The 'U' record's bytes.
pub fn update_object(u: &UpdateObject) -> Vec<u8> {
    let mut w = Writer::new();
    let m = u.mask;
    w.byte(RECORD_UPDATE);
    w.byte(u.object_type);
    w.client_object(u.id);
    w.dword(m);
    if m & 1 != 0 {
        u.position.iter().for_each(|&b| x87(&mut w, b));
    }
    if m & 2 != 0 {
        u.orientation.iter().for_each(|&b| x87(&mut w, b));
        if let Some(target) = u.orientation_target {
            if target.is_invalid() {
                w.byte(0);
            } else {
                w.byte(1);
                w.client_object(target);
            }
        }
    }
    if m & 0x20 != 0 {
        w.word(u.portrait);
        if u.portrait >= 0xfffe {
            w.resref(&u.portrait_resref, 16);
        }
    }
    if m & 4 != 0 {
        x87(&mut w, u.anim_speed);
        w.word(u.animation);
        if let Some(c) = &u.creature_animation {
            if anim_sends_attacks(u.animation) {
                w.byte(c.attack_byte.wrapping_add(1));
                for a in &c.attacks {
                    w.client_object(a.target);
                    w.word(a.w12);
                    w.word(a.w14);
                    w.word(a.w08);
                    w.byte(a.b5c);
                    w.word(a.w64);
                    w.word(a.damage);
                    w.boolean(a.b40);
                    w.boolean(a.b48);
                    w.byte(a.b3a);
                }
            }
            if anim_sends_action(u.animation) {
                w.dword(c.action);
                w.client_object(c.action_object);
            }
            if anim_sends_target(u.animation) {
                match c.target {
                    Some(ActionTarget::Object(id)) => {
                        w.byte(1);
                        w.client_object(id);
                    }
                    Some(ActionTarget::Point(p)) => {
                        w.byte(2);
                        p.iter().for_each(|&b| x87(&mut w, b));
                    }
                    None => {}
                }
                w.dword(c.dword_1ec);
            }
        }
    }
    if m & 8 != 0 {
        w.word(u.effects.len() as u16);
        for (kind, v) in &u.effects {
            w.byte(*kind);
            w.word(v.id);
            if v.beam {
                w.client_object(v.object);
                w.byte(v.byte8);
            }
        }
    }
    if m & 0x10 != 0 {
        lockable_bools(&u.lockable).into_iter().for_each(|b| w.boolean(b));
    }
    if u.object_type != CREATURE {
        return w.body().to_vec();
    }
    let p = &u.path;
    if m & 4 != 0 {
        w.byte(p.flag().0);
        if p.stationary {
            w.word(0);
        } else {
            let (s, n) = p.range();
            if n < s {
                w.word(0);
            } else {
                let count = (n - s) as u16;
                w.word(count);
                if count != 0 {
                    w.boolean(p.bool_1138);
                    if p.bool_1138 != 0 {
                        x87(&mut w, p.float_1130);
                    }
                }
            }
            if n != 0 {
                for (i, &(x, y)) in p.points.iter().enumerate() {
                    x87(&mut w, x);
                    x87(&mut w, y);
                    w.dword(p.point_z.get(i).copied().unwrap_or(0));
                }
            }
        }
    }
    let c = &u.creature;
    if m & 0x40 != 0 {
        w.word(c.w1114);
        w.byte(c.b1116);
        w.word(c.w1120);
        w.byte(c.ai_reputation);
        w.byte(c.b511);
        w.boolean(c.bool_11e4);
        w.boolean(c.bool_520);
        if c.b1116 == 2 {
            w.client_object(c.id_1118);
        }
    }
    if m & 0x100 != 0 {
        c.floats_100.iter().for_each(|&b| x87(&mut w, b));
    }
    if m & 0x40000 != 0 {
        w.client_object(c.area);
    }
    if m & 0x200 != 0 {
        c.tile.iter().for_each(|&v| w.dword(v));
    }
    if m & 0x400 != 0 {
        c.hit_points.iter().for_each(|&v| w.word(v));
    }
    if m & 0x80000 != 0 {
        c.force_points.iter().for_each(|&v| w.word(v));
    }
    if m & 0x10000 != 0
        && let Some((first, last)) = &c.names
    {
        w.loc(first);
        w.loc(last);
    }
    if m & 0x4000 != 0 {
        let p = &c.party;
        w.boolean(p.bool_10e8);
        w.boolean(p.flag_40 as u32);
        w.boolean(p.singleton);
        w.boolean(p.leader as u32);
        w.boolean(p.bool_1038);
        if let Some((id, first, last)) = &p.commander {
            w.client_object(*id);
            w.loc(first);
            w.loc(last);
        }
        w.boolean(p.bool_10f8);
        w.boolean(p.bool_10f4);
    }
    if m & 0x8000 != 0
        && let Some(v) = c.visibility
    {
        v.iter().for_each(|&b| w.boolean(b));
    }
    if m & 0x20000 != 0 {
        w.byte(c.detect);
    }
    if m & 0x800 != 0 {
        w.byte(c.damage_level);
    }
    if m & 0x1000 != 0 {
        let s = &c.sheet;
        w.word(s.w0e0);
        w.exo_string(&s.s0e4);
        w.byte(s.b0ec);
        w.byte(s.b064);
        w.word(s.w18a);
        w.word(s.w18c);
        w.dword(s.d1110);
        w.exo_string(&s.tag);
        w.boolean(s.bool_f8);
        w.byte(s.classes.len() as u8);
        for &(class, level) in &s.classes {
            w.byte(class);
            w.byte(level);
        }
    }
    w.body().to_vec()
}

// --- the appearance record and the item packers ----------------------------

pub const RECORD_APPEARANCE: u8 = b'P';
pub const RECORD_EQUIP: u8 = b'A';
pub const RECORD_UNEQUIP: u8 = b'D';
/// The equipment slots the appearance record follows, in the order the full block sends them.
pub const SLOTS: [u32; 4] = [2, 1, 0x20, 0x10];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ItemLook {
    pub base_item: u32,
    /// None without a base item; Some((b2a4, Some((b2a5, b2a6)))) with the variations.
    pub look: Option<(u8, Option<(u8, u8)>)>,
}

/// : the item's details.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ItemDetails {
    /// The WORD at 0x284 for a base item whose BYTE at 0xac is 0x1f..=0x26.
    pub word_284: Option<u16>,
    /// The name.
    pub name: LocWire,
    /// CSWSItem::GetCost, + 0x2cc.
    pub cost: u32,
    pub dword_2cc: u32,
    /// (0 without a creature).
    pub usable: u32,
    /// Bit 5 of + 0x2c8.
    pub flag_2c8: u32,
    /// The active properties: WORD + 0, + 2, + 6, BYTE + 9.
    pub properties: Vec<(u16, u16, u16, u8)>,
    pub byte_278: u8,
    pub bytes_279: [u8; 8],
}

pub(crate) fn item_look(w: &mut Writer, l: &ItemLook) {
    w.dword(l.base_item);
    if let Some((b, variation)) = l.look {
        w.byte(b);
        if let Some((x, y)) = variation {
            w.byte(x);
            w.byte(y);
        }
    }
}

pub(crate) fn item_details(w: &mut Writer, d: &ItemDetails) {
    if let Some(v) = d.word_284 {
        w.word(v);
    }
    w.loc(&d.name);
    w.boolean(1);
    w.dword(d.cost);
    w.dword(d.dword_2cc);
    w.boolean(d.usable);
    w.boolean(d.flag_2c8);
    w.byte(d.properties.len() as u8);
    for &(a, b, c, e) in &d.properties {
        w.word(a);
        w.word(b);
        w.word(c);
        w.byte(e);
    }
    w.byte(d.byte_278);
    w.byte(0xff);
    d.bytes_279.iter().for_each(|&b| w.byte(b));
}

/// bytes alone.
pub fn item_look_bytes(l: &ItemLook) -> Vec<u8> {
    let mut w = Writer::new();
    item_look(&mut w, l);
    w.body().to_vec()
}

/// bytes alone.
pub fn item_details_bytes(d: &ItemDetails) -> Vec<u8> {
    let mut w = Writer::new();
    item_details(&mut w, d);
    w.body().to_vec()
}

/// An item in an equipment slot as the equip record sends it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EquippedItem {
    pub id: u32,
    pub look: ItemLook,
    pub details: ItemDetails,
}

/// One record of the appearance's equipment block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EquipRecord {
    /// : 'D', OBJECT_INVALID, DWORD slot, and for slots 0x10 and 0x20 BOOL the
    /// creature's last-instant-equip flag.
    Unequip { slot: u32, last_instant: u32 },
    /// : 'A', OBJID the item, DWORD slot, the flag as above, the look and
    /// the details.
    Equip { slot: u32, last_instant: u32, item: EquippedItem },
}

fn equip_record(w: &mut Writer, r: &EquipRecord) {
    let instant = |w: &mut Writer, slot: u32, flag: u32| {
        if slot == 0x10 || slot == 0x20 {
            w.boolean(flag);
        }
    };
    match r {
        EquipRecord::Unequip { slot, last_instant } => {
            w.byte(RECORD_UNEQUIP);
            w.object_id(crate::write::INVALID_OBJECT);
            w.dword(*slot);
            instant(w, *slot, *last_instant);
        }
        EquipRecord::Equip { slot, last_instant, item } => {
            w.byte(RECORD_EQUIP);
            w.object_id(item.id);
            w.dword(*slot);
            instant(w, *slot, *last_instant);
            item_look(w, &item.look);
            item_details(w, &item.details);
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EquipmentState {
    pub current: [u32; 4],
    pub last: [u32; 4],
    pub body_same: bool,
    /// CSWInventory::GetItemInSlot for slots 2, 1, 0x20, 0x10 (None: empty).
    pub items: [Option<EquippedItem>; 4],
    /// The last-instant-equip flags for 0x10 and 0x20.
    pub instant_10: u32,
    pub instant_20: u32,
}

impl EquipmentState {
    pub fn item(&self, slot: u32) -> Option<&EquippedItem> {
        SLOTS.iter().position(|&s| s == slot).and_then(|i| self.items[i].as_ref())
    }

    fn instant(&self, slot: u32) -> u32 {
        match slot {
            0x10 => self.instant_10,
            0x20 => self.instant_20,
            _ => 0,
        }
    }
}

/// The equipment block's count BYTE, its records, and the last-instant flags it clears
/// ([0x10, 0x20]), for the full block (appearance flags 0xffffffff) or the 0x200 delta.
/// None when the delta equips a changed slot that has no item (the game dereferences it).
pub fn equipment(state: &EquipmentState, full: bool) -> Option<(u8, Vec<EquipRecord>, [bool; 2])> {
    let unequip = |slot| EquipRecord::Unequip { slot, last_instant: state.instant(slot) };
    let equip = |slot, item: &EquippedItem| EquipRecord::Equip { slot, last_instant: state.instant(slot), item: item.clone() };
    let mut records = Vec::new();
    if full {
        let mut n: u8 = if state.item(2).is_some() { 5 } else { 4 };
        for slot in [1, 0x20, 0x10] {
            if state.item(slot).is_some() {
                n = n.wrapping_add(1);
            }
        }
        SLOTS.iter().for_each(|&slot| records.push(unequip(slot)));
        for slot in SLOTS {
            if let Some(item) = state.item(slot) {
                records.push(equip(slot, item));
            }
        }
        return Some((n, records, [true, true]));
    }
    let invalid = crate::write::INVALID_OBJECT;
    let step = |cur: u32| if cur == invalid { 1u8 } else { 2 };
    let changed = |i: usize| state.current[i] != state.last[i];
    let slot_of = [0x20u32, 0x10, 2, 1];
    let mut n: u8 = 0;
    for i in [0, 1] {
        if changed(i) {
            n = n.wrapping_add(step(state.current[i]));
        }
    }
    if state.body_same {
        for i in [2, 3] {
            if changed(i) {
                n = n.wrapping_add(step(state.current[i]));
            }
        }
    } else {
        n = n.wrapping_add(if state.item(1).is_some() { 3 } else { 2 });
        if state.item(2).is_some() {
            n = n.wrapping_add(1);
        }
    }
    let mut later = Vec::new();
    let mut follow = |records: &mut Vec<EquipRecord>, i: usize| {
        if changed(i) {
            records.push(unequip(slot_of[i]));
            if state.current[i] != invalid {
                later.push(slot_of[i]);
            }
        }
    };
    follow(&mut records, 0);
    follow(&mut records, 1);
    if state.body_same {
        follow(&mut records, 2);
        follow(&mut records, 3);
    } else {
        records.push(unequip(2));
        records.push(unequip(1));
        for slot in [1, 2] {
            if let Some(item) = state.item(slot) {
                records.push(equip(slot, item));
            }
        }
    }
    for slot in later {
        records.push(equip(slot, state.item(slot)?));
    }
    Some((n, records, [changed(1), changed(0)]))
}

/// The appearance record's fields after its header (the creature's block at 0x1184).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Appearance {
    pub id: u32,
    pub flags: u32,
    /// 0x400: stats + 0x34, + 0x3c.
    pub names: Option<(LocWire, LocWire)>,
    /// The WORD at 0x1184, the BYTEs at 0x1186, 0x1187, 0x118c, the BOOL at 0x1190, the
    /// BYTEs at 0x1194, 0x118d, 0x118e, 0x1188, 0x1189, 0x118a, 0x118b, the WORD at 0x10ec.
    pub w1184: u16,
    pub b1186: u8,
    pub b1187: u8,
    pub b118c: u8,
    pub bool_1190: u32,
    pub b1194: u8,
    pub b118d: u8,
    pub b118e: u8,
    pub b1188: u8,
    pub b1189: u8,
    pub b118a: u8,
    pub b118b: u8,
    pub w10ec: u16,
    /// The equipment block (`equipment`), when the flags are 0xffffffff or have 0x200.
    pub equipment: Option<(u8, Vec<EquipRecord>)>,
}

/// bytes.
pub fn appearance_record(a: &Appearance) -> Vec<u8> {
    let mut w = Writer::new();
    let f = a.flags;
    w.byte(RECORD_APPEARANCE);
    w.byte(5);
    w.object_id(a.id);
    w.word(f as u16);
    if f & 0x400 != 0
        && let Some((first, last)) = &a.names
    {
        w.loc(first);
        w.loc(last);
    }
    if f & 1 != 0 {
        w.word(a.w1184);
    }
    for (bit, b) in [(2, a.b1186), (4, a.b1187), (0x80, a.b118c)] {
        if f & bit != 0 {
            w.byte(b);
        }
    }
    if f & 0x4000 != 0 {
        w.boolean(a.bool_1190);
    }
    for (bit, b) in [(0x8000, a.b1194), (0x800, a.b118d), (0x1000, a.b118e), (8, a.b1188), (0x10, a.b1189), (0x20, a.b118a), (0x40, a.b118b)] {
        if f & bit != 0 {
            w.byte(b);
        }
    }
    if f & 0x2000 != 0 {
        w.word(a.w10ec);
    }
    if let Some((n, records)) = &a.equipment {
        w.byte(*n);
        records.iter().for_each(|r| equip_record(&mut w, r));
    }
    w.body().to_vec()
}

// --- the creation record ----------------------------------------------------

pub const RECORD_CREATE: u8 = b'A';

/// What writes after 'A', the type and the id, by type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CreateBody {
    /// 5: BYTE (AsSWSCreature + 0x11ac!= 0), FLOATs + 0x94.. (position) and + 0xa0..
    /// (orientation), WORD the animation.
    Creature { flag_11ac: bool, position: [u32; 3], orientation: [u32; 3], animation: u16 },
    Item { look: ItemLook, details: ItemDetails },
    /// 0xb: DWORD + 0x26c, OBJID + 0x28c.
    AreaOfEffect { dword_26c: u32, object_28c: u32 },
    /// 9: the name (GetFirstName: + 0x268), BOOL hostile, then : DWORD + 0x270
    /// WORD + 0xd8, BOOLs + 0xfc, + 0x380, + 0x2d0, + 0x388, + 0x2a0, + 0x228, + 0x384, and
    /// BOOL whether GetLocStringServer of + 0x274 gives text.
    Placeable { name: LocWire, hostile: bool, appearance: u32, word_d8: u16, bools: [u32; 7], described: bool },
    Trigger { name: LocWire, trapped: u32, bool_2f4: u32, byte_33c: u8, hostile: bool, byte_314: u8, float_324: u32, text_34c: LocWire, vertex_count: u32, vertices: Vec<[u32; 3]> },
    /// 10: (BOOL + 0x410, BYTE + 0x2e0, BYTE + 0x2e1 when that is 0), the name
    /// BOOL hostile, WORD + 0xd8, BOOLs + 0x304, + 0x308, the object's + 0xfc
    /// + 0x228, GetIsLinked, the + 0x418 string.
    Door { bool_410: u32, byte_2e0: u8, byte_2e1: u8, name: LocWire, hostile: bool, word_d8: u16, bool_304: u32, bool_308: u32, bool_fc: u32, bool_228: u32, linked: u32, text_418: LocWire },
    /// Any other type: the header only.
    Other,
}

/// The 'A' record's bytes.
pub fn create_record(object_type: u8, id: u32, body: &CreateBody) -> Vec<u8> {
    let mut w = Writer::new();
    w.byte(RECORD_CREATE);
    w.byte(object_type);
    w.object_id(id);
    match body {
        CreateBody::Creature { flag_11ac, position, orientation, animation } => {
            w.byte(*flag_11ac as u8);
            position.iter().chain(orientation).for_each(|&b| x87(&mut w, b));
            w.word(*animation);
        }
        CreateBody::Item { look, details } => {
            item_look(&mut w, look);
            item_details(&mut w, details);
        }
        CreateBody::AreaOfEffect { dword_26c, object_28c } => {
            w.dword(*dword_26c);
            w.object_id(*object_28c);
        }
        CreateBody::Placeable { name, hostile, appearance, word_d8, bools, described } => {
            w.loc(name);
            w.boolean(*hostile as u32);
            w.dword(*appearance);
            w.word(*word_d8);
            bools.iter().for_each(|&b| w.boolean(b));
            w.boolean(*described as u32);
        }
        CreateBody::Trigger { name, trapped, bool_2f4, byte_33c, hostile, byte_314, float_324, text_34c, vertex_count, vertices } => {
            w.loc(name);
            w.boolean(*trapped);
            w.boolean(*bool_2f4);
            w.byte(if *trapped == 0 { *byte_33c } else { 10 });
            if *trapped != 0 {
                w.boolean(*hostile as u32);
                w.byte(*byte_314);
            }
            x87(&mut w, *float_324);
            w.loc(text_34c);
            w.byte(*vertex_count as u8);
            vertices.iter().flatten().for_each(|&b| x87(&mut w, b));
        }
        CreateBody::Door { bool_410, byte_2e0, byte_2e1, name, hostile, word_d8, bool_304, bool_308, bool_fc, bool_228, linked, text_418 } => {
            w.boolean(*bool_410);
            w.byte(*byte_2e0);
            if *byte_2e0 == 0 {
                w.byte(*byte_2e1);
            }
            w.loc(name);
            w.boolean(*hostile as u32);
            w.word(*word_d8);
            for b in [*bool_304, *bool_308, *bool_fc, *bool_228, *linked] {
                w.boolean(b);
            }
            w.loc(text_418);
        }
        CreateBody::Other => {}
    }
    w.body().to_vec()
}

/// A 'U' record back from bytes, for the masks whose fields need no outside knowledge to
/// split (position, orientation without a creature target, 0x200, 0x400, 0x40000, 0x80000);
/// None for anything else. Tests and tools use it on recorded frames.
pub fn read_simple(r: &mut crate::write::Reader) -> Option<UpdateObject> {
    const SIMPLE: u32 = 1 | 0x200 | 0x400 | 0x40000 | 0x80000;
    if r.byte()? != RECORD_UPDATE {
        return None;
    }
    let mut u = UpdateObject { object_type: r.byte()?, id: ClientId(r.dword()?), mask: r.dword()?, ..Default::default() };
    if u.mask & !SIMPLE != 0 {
        return None;
    }
    if u.mask & 1 != 0 {
        u.position = [r.dword()?, r.dword()?, r.dword()?];
    }
    let c = &mut u.creature;
    if u.mask & 0x40000 != 0 {
        c.area = ClientId(r.dword()?);
    }
    if u.mask & 0x200 != 0 {
        c.tile = [r.dword()?, r.dword()?];
    }
    if u.mask & 0x400 != 0 {
        c.hit_points = [r.word()?, r.word()?, r.word()?, r.word()?];
    }
    if u.mask & 0x80000 != 0 {
        c.force_points = [r.word()?, r.word()?, r.word()?, r.word()?];
    }
    Some(u)
}

#[cfg(test)]
mod tests {
    use super::*;
    const INVALID: u32 = crate::write::INVALID_OBJECT;

    fn v(key: u32, id: u16, beam: bool) -> Vfx {
        Vfx { key, id, object: ClientId(7), byte8: 1, beam }
    }

    #[test]
    fn effect_delta_adds_then_deletes() {
        let cur = [v(1, 10, false), v(2, 10, false), v(3, 20, true)];
        let last = [v(9, 30, false)];
        let d = effect_delta(&cur, &last);
        // The second id-10 entry is skipped: that id was already added.
        assert_eq!(d.iter().map(|(k, e)| (*k, e.id)).collect::<Vec<_>>(), vec![(b'A', 10), (b'A', 20), (b'D', 30)]);
        assert!(effect_delta(&cur[..1], &[v(5, 10, false)]).is_empty());
    }

    #[test]
    fn path_rules() {
        let p = Path { byte_28: 3, own_creature: true, flag_113c: 1, count_8c: 9, start_9c: 3, ..Default::default() };
        assert_eq!(p.flag(), (0, true));
        assert_eq!(p.range(), (1, 4));
        let q = Path { byte_28: 3, own_creature: false, flag_113c: 1, ..Default::default() };
        assert_eq!(q.flag(), (0, false));
    }

    #[test]
    fn equipment_delta_like_the_recorded_frames() {
        let item = |id| Some(EquippedItem { id, ..Default::default() });
        // Both weapon slots changed to new items: two unequips, two equips, count 4.
        let s = EquipmentState { current: [0x10, 0x11, 1, 2], last: [9, 8, 1, 2], body_same: true, items: [None, None, item(0x10), item(0x11)], ..Default::default() };
        let (n, r, clears) = equipment(&s, false).unwrap();
        assert_eq!(n, 4);
        let slots: Vec<(u8, u32)> = r.iter().map(|r| match r { EquipRecord::Unequip { slot, .. } => (b'D', *slot), EquipRecord::Equip { slot, .. } => (b'A', *slot) }).collect();
        assert_eq!(slots, vec![(b'D', 0x20), (b'D', 0x10), (b'A', 0x20), (b'A', 0x10)]);
        assert_eq!(clears, [true, true]);
        // One slot emptied: one unequip, count 1.
        let s = EquipmentState { current: [INVALID, 0x11, 1, 2], last: [9, 0x11, 1, 2], body_same: true, items: [None, None, None, item(0x11)], ..Default::default() };
        let (n, r, clears) = equipment(&s, false).unwrap();
        assert_eq!((n, r.len(), clears), (1, 1, [false, true]));
        // A changed slot with no item: the game would dereference null.
        let s = EquipmentState { current: [0x10, 0x11, 1, 2], last: [9, 0x11, 1, 2], body_same: true, ..Default::default() };
        assert!(equipment(&s, false).is_none());
    }

    #[test]
    fn a_tile_update() {
        let u = UpdateObject {
            object_type: CREATURE,
            id: ClientId(0x8000_01d3),
            mask: 0x200,
            creature: CreatureFields { tile: [12, 0xffff_fffe], ..Default::default() },
            ..Default::default()
        };
        assert_eq!(update_object(&u), [b"U\x05".as_slice(), &[0xd3, 1, 0, 0x80, 0, 2, 0, 0, 12, 0, 0, 0, 0xfe, 0xff, 0xff, 0xff]].concat());
    }
}
