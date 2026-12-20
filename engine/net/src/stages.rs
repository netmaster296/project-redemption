//! The GameObjUpdate's first stage and its end ("The 'D' stage and the 'W'
//! trailer"): sends 'D' for every last-update object (LUO) whose object the player
//! no longer sees and drops the LUO; ends the frame with 'W', the stages the frame
//! got through and their count.

use crate::write::Writer;

pub const RECORD_DELETE: u8 = b'D';
pub const RECORD_TRAILER: u8 = b'W';
pub const STAGES: u32 = 0xe;

/// What reads of a LUO: its type BYTE, id and + 0x154, + 0x158
/// + 0x15c.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Luo {
    pub object_type: u8,
    pub id: u32,
    pub dword_154: u32,
    pub dword_158: u32,
    pub dword_15c: u32,
}

/// Where a LUO's object is against the player, as asks it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Whereabouts {
    /// CGameObjectArray::GetGameObject found it and its dispatch table + 0x10 (AsSWSObject) isn't 0.
    pub found: bool,
    /// CSWSObject::GetArea of the object and of the player's object (0: none); the area
    /// pointers compare.
    pub object_area: u32,
    pub player_area: u32,
    /// The object's area's + 0x124 (read only with an area).
    pub object_area_124: u32,
    /// The player's AsSWSCreature + 0x350, None when it isn't a creature.
    pub player_creature_350: Option<u32>,
}

/// What does with one LUO.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fate {
    /// The player's own object: + 0x24 cleared, kept.
    Own,
    Keep,
    /// 'D' written, the LUO removed from the list, destroyed and freed.
    Delete,
}

/// The decision for a LUO that isn't the player's own object. `player_object` says whether the
/// player has a game object at all.
pub fn fate(player_object: bool, w: &Whereabouts) -> Fate {
    if !w.found || !player_object {
        return Fate::Delete;
    }
    if w.object_area == w.player_area {
        return Fate::Keep;
    }
    if w.object_area != 0 && w.player_area == 0 && w.player_creature_350 == Some(w.object_area_124) {
        return Fate::Keep;
    }
    Fate::Delete
}

/// The 'D' record for a LUO: BYTE type, OBJID; a creature (5) or a
/// placeable (9) BOOL 1, BOOL + 0x154, DWORD + 0x15c (a creature also BOOL + 0x158); an item
/// (6) BOOL 1; a trigger (7) BYTE + 0x15c; anything else nothing more.
pub fn delete_record(l: &Luo) -> Vec<u8> {
    let mut w = Writer::new();
    w.byte(RECORD_DELETE);
    w.byte(l.object_type);
    w.object_id(l.id);
    match l.object_type {
        5 | 9 => {
            w.boolean(1);
            w.boolean(l.dword_154);
            w.dword(l.dword_15c);
            if l.object_type == 5 {
                w.boolean(l.dword_158);
            }
        }
        6 => w.boolean(1),
        7 => w.byte(l.dword_15c as u8),
        _ => {}
    }
    w.body().to_vec()
}

/// over the player's LUO list (head to tail): each LUO's fate (the player's own
/// object by id when the player has one) and the stage's bytes.
pub fn delete_stage(player_object_id: Option<u32>, luos: &[(Luo, Whereabouts)]) -> (Vec<u8>, Vec<Fate>) {
    let mut bytes = Vec::new();
    let fates = luos
        .iter()
        .map(|(l, w)| {
            let f = if player_object_id == Some(l.id) { Fate::Own } else { fate(player_object_id.is_some(), w) };
            if f == Fate::Delete {
                bytes.extend(delete_record(l));
            }
            f
        })
        .collect();
    (bytes, fates)
}

/// : with a creature, 'W', the stage and the
/// count, unless the creature's + 0x360 is set and (the player is in an area or the frame got
/// through every stage); + 0x360 is set when it did. Returns the bytes and whether + 0x360 is
/// set; None without a creature (nothing written or set).
pub fn trailer(has_area: bool, flag_360: u32, stage: u32, stages: u32) -> Option<(Vec<u8>, bool)> {
    if has_area && flag_360 != 0 {
        return Some((Vec::new(), false));
    }
    if stage == stages && flag_360 != 0 {
        return Some((Vec::new(), false));
    }
    let mut w = Writer::new();
    w.byte(RECORD_TRAILER);
    w.byte(stage as u8);
    w.byte(stages as u8);
    Some((w.body().to_vec(), stage == stages))
}

/// What does with the LUO of one object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SingleDelete {
    /// The 'D' record, empty when no LUO matched.
    pub bytes: Vec<u8>,
    /// The index of the LUO removed, destroyed and freed (the first with the object's id).
    pub removed: Option<usize>,
    /// The LUOs walked past before it (all of them when none matched): their + 0x24 is set to 0.
    pub cleared: usize,
}

pub fn delete_one(player_object_id: u32, object: u32, luos: &[Luo], in_player_area: impl Fn(usize) -> bool) -> SingleDelete {
    let Some(i) = luos.iter().position(|l| l.id == object && l.id != player_object_id) else {
        return SingleDelete { bytes: Vec::new(), removed: None, cleared: luos.len() };
    };
    SingleDelete { bytes: single_record(&luos[i], in_player_area(i)), removed: Some(i), cleared: i }
}

/// The record writes: 'D', BYTE type, OBJID; a creature (5)
/// item (6) or placeable (9): BOOL 0 when the object is in the player's area, else 1; a creature
/// or placeable then BOOL + 0x154, DWORD + 0x15c (a creature also BOOL + 0x158); a trigger (7):
/// BYTE 3 (not + 0x15c, which the stage's own record sends).
pub fn single_record(l: &Luo, in_player_area: bool) -> Vec<u8> {
    let mut w = Writer::new();
    w.byte(RECORD_DELETE);
    w.byte(l.object_type);
    w.object_id(l.id);
    match l.object_type {
        5 | 6 | 9 => {
            w.boolean(if in_player_area { 0 } else { 1 });
            if l.object_type != 6 {
                w.boolean(l.dword_154);
                w.dword(l.dword_15c);
                if l.object_type == 5 {
                    w.boolean(l.dword_158);
                }
            }
        }
        7 => w.byte(3),
        _ => {}
    }
    w.body().to_vec()
}

pub fn forward_stage_update(a: u32, b: u32, c: u32, d: u32, e: u32) -> ([u32; 4], [u32; 3]) {
    ([a, c, b, d], [c, b, e])
}

#[cfg(test)]
mod single_tests {
    use super::*;

    #[test]
    fn the_single_record_by_type() {
        let l = Luo { object_type: 5, id: 0x1d3, dword_154: 1, dword_158: 0, dword_15c: 0x1f40 };
        assert_eq!(single_record(&l, false), [b"D\x05".as_slice(), &[0xd3, 1, 0, 0x80, 1, 0, 0, 0, 1, 0, 0, 0, 0x40, 0x1f, 0, 0, 0, 0, 0, 0]].concat());
        assert_eq!(single_record(&Luo { object_type: 6, ..l }, true), [b"D\x06".as_slice(), &[0xd3, 1, 0, 0x80, 0, 0, 0, 0]].concat());
        assert_eq!(single_record(&Luo { object_type: 7, ..l }, true), [b'D', 7, 0xd3, 1, 0, 0x80, 3]);
        assert_eq!(single_record(&Luo { object_type: 0xa, ..l }, true), [b'D', 0xa, 0xd3, 1, 0, 0x80]);
    }

    #[test]
    fn the_walk_clears_what_it_passes() {
        let l = |id| Luo { object_type: 5, id, ..Default::default() };
        let luos = [l(1), l(2), l(3), l(3)];
        let r = delete_one(2, 3, &luos, |_| true);
        assert_eq!((r.removed, r.cleared), (Some(2), 2));
        // The player's own object is never the one.
        let r = delete_one(3, 3, &luos, |_| true);
        assert_eq!((r.removed, r.cleared, r.bytes.len()), (None, 4, 0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_trailer_rules() {
        // First complete frame: written and the flag set; then nothing in an area.
        assert_eq!(trailer(true, 0, 0xe, 0xe), Some((vec![b'W', 0xe, 0xe], true)));
        assert_eq!(trailer(true, 1, 0xe, 0xe), Some((vec![], false)));
        // Outside an area, a cut frame still says how far it got.
        assert_eq!(trailer(false, 1, 3, 0xe), Some((vec![b'W', 3, 0xe], false)));
        assert_eq!(trailer(false, 1, 0xe, 0xe), Some((vec![], false)));
    }

    #[test]
    fn the_delete_records_by_type() {
        let l = Luo { object_type: 5, id: 0x1d3, dword_154: 1, dword_158: 0, dword_15c: 0x1f40 };
        let l2 = Luo { dword_154: 0, dword_158: 1, ..l };
        assert_eq!(delete_record(&l2), [b"D\x05".as_slice(), &[0xd3, 1, 0, 0x80, 1, 0, 0, 0, 0, 0, 0, 0, 0x40, 0x1f, 0, 0, 1, 0, 0, 0]].concat());
        assert_eq!(delete_record(&Luo { object_type: 7, id: 2, dword_15c: 0x1234_5678, ..l }), [b'D', 7, 2, 0, 0, 0x80, 0x78]);
        assert_eq!(delete_record(&Luo { object_type: 0xa, id: 2, ..l }), [b'D', 0xa, 2, 0, 0, 0x80]);
    }

    #[test]
    fn the_area_rule() {
        let w = Whereabouts { found: true, object_area: 7, player_area: 7, ..Default::default() };
        assert_eq!(fate(true, &w), Fate::Keep);
        assert_eq!(fate(false, &w), Fate::Delete);
        // The player between areas, going to the object's.
        let t = Whereabouts { found: true, object_area: 7, player_area: 0, object_area_124: 0x55, player_creature_350: Some(0x55) };
        assert_eq!(fate(true, &t), Fate::Keep);
        assert_eq!(fate(true, &Whereabouts { player_creature_350: None, ..t }), Fate::Delete);
        assert_eq!(fate(true, &Whereabouts { found: false, ..w }), Fate::Delete);
    }
}
