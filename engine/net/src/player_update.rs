//! Its state changes, both on the player LUO: the 0x40 bit stores each Jedi class's known
//! count at + 0x1b4 + class, and the writer always ends by emptying the four
//! lists the 0x10 bit sends (SetSize(0) on + 0x184, + 0x19c, + 0x190, + 0x1a8
//! which frees their buffers).

use crate::write::{Writer, x87_round_trip};

pub const RECORD_PLAYER: u8 = b'I';
/// The ten slots of the 0x100 bit.
pub const SLOTS: usize = 10;

/// The 0x1 bit's values.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sheet {
    /// CSWSCreature::GetArmorClass (WORD).
    pub armor_class: u16,
    /// CSWSCreature::GetGold, (the creature's + 0x10e4, + 0x1104
    /// + 0x1108, or the party table's + 0x170, + 0x174, + 0x178 for a party creature).
    pub gold: u32,
    pub dword_1104: u32,
    pub dword_1108: u32,
    /// The creature's + 0x1168.
    pub dword_1168: u32,
    pub can_level_up: u32,
    /// Stats + 0x68 (the experience).
    pub experience: u32,
    /// Stats + 0x170, the skill ranks GetSkillRank(i, 0, 1) for the rules' skills (BYTE 0x123),
    /// stats + 0x8c, and the class count (stats + 0x8d; the BYTE sent is it less one).
    pub skill_points: u16,
    pub skill_ranks: Vec<u8>,
    pub byte_8c: u8,
    pub class_count: u8,
}

pub fn skill_flags(usable: [bool; 3]) -> u16 {
    let mut f = 0u16;
    if usable[0] {
        f = 2;
    }
    if usable[1] {
        f |= 0x10;
    }
    if usable[2] {
        f |= 0x20;
    }
    f
}

/// What reads of the creature.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// CSWSCreature::GetDetectMode: 2 when the DWORD at + 0xd8 is 10000 and + 0x510 isn't 1,
    /// else + 0x510 (`detect_mode`).
    pub detect_mode: u8,
    pub byte_511: u8,
    pub byte_512: u8,
    pub dword_ff0: u32,
    pub byte_1134: u8,
    pub dword_116c: u32,
    pub dword_ec: u32,
    pub dword_3c4: u32,
}

/// CSWSCreature::GetDetectMode over the DWORD at + 0xd8 and the BYTE at + 0x510.
pub fn detect_mode(dword_d8: u32, byte_510: u8) -> u8 {
    if dword_d8 == 10000 && byte_510 != 1 { 2 } else { byte_510 }
}

/// WORD.
pub fn status_flags(s: &Status) -> u16 {
    let mut f = (s.detect_mode == 1) as u16;
    if s.byte_511 == 1 {
        f |= 2;
    }
    for (value, bit) in [(1, 4), (2, 8), (3, 0x10), (5, 0x20), (6, 0x40)] {
        if s.byte_512 == value {
            f |= bit;
        }
    }
    if s.dword_ff0 == 1 {
        f |= 0x80;
    }
    if s.byte_1134 != 0 {
        f |= 0x100;
    }
    if s.byte_512 == 4 {
        f |= 0x200;
    }
    if s.dword_116c != 0 {
        f |= 0x400;
    }
    if s.dword_ec != 0 {
        f |= 0x800;
    }
    if s.dword_3c4 != 0 {
        f |= 0x1000;
    }
    f
}

/// One class of the 0x40 bit: CSWClass::IsJedi of its class (stats + 0xab + i * 0x28), its
/// known count (stats + 0xa9 + i * 0x28) and the LUO's
/// (+ 0x1b4 + i).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct JediClass {
    pub jedi: bool,
    pub known: u8,
    pub last: u8,
}

/// The 0x40 bit's changed classes: (index, mask WORD, known count).
pub type JediChanges = Vec<(u8, u16, u8)>;

/// The 0x40 bit: the changed classes and what the writer stores at the LUO's + 0x1b4 + index
/// afterwards (every Jedi class's known count). The writer's arrays hold two classes; the runtime
/// declines more.
pub fn jedi_delta(classes: &[JediClass]) -> (JediChanges, Vec<(u8, u8)>) {
    let mut changed = Vec::new();
    let mut stores = Vec::new();
    for (i, c) in classes.iter().enumerate() {
        if c.jedi && c.known != c.last {
            changed.push((i as u8, 1u16, c.known));
        }
    }
    for (i, c) in classes.iter().enumerate() {
        if c.jedi {
            stores.push((i as u8, c.known));
        }
    }
    (changed, stores)
}

/// The 0x4 bit's inputs: the creature's feats and bonus feats
/// the LUO's copies (+ 0x20 and + 0x2c, WORDs), and the feats
/// with uses (stats + 0xc: each entry's first WORD and, the uses left).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Feats {
    pub feats: Vec<u16>,
    pub last_feats: Vec<u16>,
    pub bonus: Vec<u16>,
    pub last_bonus: Vec<u16>,
    pub uses: Vec<(u16, u8)>,
}

/// The 0x4 bit's delta: 'A' each feat the LUO lacks, 'D' each LUO feat the creature lost, 'B'
/// and 'X' the same for the bonus feats; every occurrence is tested on its own (no dedup).
pub fn feat_delta(f: &Feats) -> Vec<(u8, u16)> {
    let mut out = Vec::new();
    let pass = |out: &mut Vec<(u8, u16)>, from: &[u16], against: &[u16], kind: u8| {
        for &v in from {
            if !against.contains(&v) {
                out.push((kind, v));
            }
        }
    };
    pass(&mut out, &f.feats, &f.last_feats, b'A');
    pass(&mut out, &f.last_feats, &f.feats, b'D');
    pass(&mut out, &f.bonus, &f.last_bonus, b'B');
    pass(&mut out, &f.last_bonus, &f.bonus, b'X');
    out
}

/// One 0x1c-byte slot of the 0x100 bit: WORDs + 0, + 2, + 4, DWORD + 8, FLOATs + 0xc..+ 0x14,
/// the object id at + 0x18. A slot whose + 0 is 0xffff is empty.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub w0: u16,
    pub w2: u16,
    pub w4: u16,
    pub d8: u32,
    pub floats: [u32; 3],
    pub object: u32,
}

impl Default for Slot {
    fn default() -> Self {
        Slot { w0: 0xffff, w2: 0xffff, w4: 0xffff, d8: 0, floats: [0; 3], object: 0 }
    }
}

fn same_slot(a: &Slot, b: &Slot) -> bool {
    a.w2 == b.w2 && a.w0 == b.w0 && a.w4 == b.w4
}

/// The 0x100 bit's delta (kind, slot index): 'D' each non-empty LUO slot no creature slot
/// matches (+ 2, + 0, + 4), then each non-empty creature slot no LUO slot matches: 'S' when its
/// + 2 is 0xffff and its + 4 isn't, else 'A'.
pub fn slot_delta(slots: &[Slot; SLOTS], last: &[Slot; SLOTS]) -> Vec<(u8, u8)> {
    let mut out = Vec::new();
    for (i, l) in last.iter().enumerate() {
        if l.w0 != 0xffff && !slots.iter().any(|s| same_slot(s, l)) {
            out.push((b'D', i as u8));
        }
    }
    for (i, s) in slots.iter().enumerate() {
        if s.w0 != 0xffff && !last.iter().any(|l| same_slot(s, l)) {
            out.push((if s.w2 == 0xffff && s.w4 != 0xffff { b'S' } else { b'A' }, i as u8));
        }
    }
    out
}

/// An entry of a visible list: the object id and the flags BYTE at + 4 (bits 1, 0 and 4 are
/// sent and compared).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Visible {
    pub id: u32,
    pub flags: u8,
}

fn visible_bits(f: u8) -> [u32; 3] {
    [((f >> 1) & 1) as u32, (f & 1) as u32, ((f >> 4) & 1) as u32]
}

/// The 0x2000 bit's delta: the LUO's entries whose id the creature's list lacks (removed), then
/// the creature's entries no LUO entry matches in id and the three flag bits (added).
pub fn visible_delta(visible: &[Visible], last: &[Visible]) -> (Vec<u32>, Vec<Visible>) {
    let removed = last.iter().filter(|l| !visible.iter().any(|v| v.id == l.id)).map(|l| l.id).collect();
    let added = visible.iter().filter(|v| !last.iter().any(|l| l.id == v.id && visible_bits(l.flags) == visible_bits(v.flags))).copied().collect();
    (removed, added)
}

/// An entry of the 0x4000 bit's list (stats + 0x134, 0xc bytes): DWORD + 0, BOOL + 4, BYTE + 8.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BarEntry {
    pub d0: u32,
    pub b4: u32,
    pub b8: u8,
}

/// bytes for the creature's list and the LUO's (+ 0x1b8; None when null):
/// WORD the change count
/// 'S' and WORD the count when the counts differ, then 'U', WORD index, BOOL + 4, BYTE + 8, WORD
/// + 0 for each entry past the LUO's count or different from its entry.
pub fn bar_delta(w: &mut Writer, bar: &[BarEntry], last: Option<&[BarEntry]>) {
    let last = last.unwrap_or(&[]);
    let changed: Vec<usize> = (0..bar.len()).filter(|&i| last.get(i).is_none_or(|l| l != &bar[i])).collect();
    w.word((changed.len() as u32 + (last.len() != bar.len()) as u32) as u16);
    if last.len() != bar.len() {
        w.byte(b'S');
        w.word(bar.len() as u16);
    }
    for i in changed {
        let e = &bar[i];
        w.byte(b'U');
        w.word(i as u16);
        w.boolean(e.b4);
        w.byte(e.b8);
        w.word(e.d0 as u16);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Abilities {
    pub base: [u8; 6],
    pub stats: [u8; 6],
    pub saves: [u8; 3],
}

/// CResRef::CResRef(GetResRefStr(resref)): the bytes up to the first NUL (at most 16), each
/// through the CRT's tolower in the "C" locale (A-Z only), the rest zero.
pub fn resref_lowered(raw: &[u8; 16]) -> [u8; 16] {
    let mut out = [0u8; 16];
    for (o, &b) in out.iter_mut().zip(raw.iter().take_while(|&&b| b != 0)) {
        *o = b.to_ascii_lowercase();
    }
    out
}

/// A list the 0x10 bit sends: the count as the writer reads it (WORD on the wire) and its
/// DWORDs. The writer's loop counter is a BYTE: the runtime declines more than 255.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PowerList {
    pub items: Vec<u32>,
}

/// What writes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlayerUpdate {
    /// The creature's id (+ 4).
    pub id: u32,
    pub mask: u32,
    /// 0x1.
    pub sheet: Sheet,
    /// 0x2: for skills 1, 2, 6.
    pub skill_usable: [bool; 3],
    /// 0x8.
    pub status: Status,
    /// 0x10: the LUO's lists [i][0] at + 0x184 + i * 0xc and [i][1] at + 0x19c + i * 0xc.
    pub power_lists: [[PowerList; 2]; 2],
    /// 0x40.
    pub jedi: Vec<JediClass>,
    /// 0x4.
    pub feats: Feats,
    /// 0x100.
    pub slots: [Slot; SLOTS],
    pub last_slots: [Slot; SLOTS],
    /// 0x2000.
    pub visible: Vec<Visible>,
    pub last_visible: Vec<Visible>,
    /// 0x800: None without an object LUO or stats (BOOL 0).
    pub abilities: Option<Abilities>,
    /// 0x8000: None without an object LUO or stats (nothing sent); else per skill
    /// (GetSkillRank(i, 0, 1), GetSkillRank(i, 0, 0)).
    pub skills: Option<Vec<(u8, u8)>>,
    /// 0x10000: the portrait id and GetPortrait's resref as it returns it.
    pub portrait: u16,
    pub portrait_resref: [u8; 16],
    /// 0x200: + 0xe4, dispatch table + 0x9c(0), + 0xe8, dispatch table + 0x98(1).
    pub hit_points: [u16; 4],
    /// 0x20000: stats + 0x12e, + 0x130, + 0x132, GetMaxForcePoints.
    pub force_12e: u16,
    pub force_130: i16,
    pub force_132: u16,
    pub max_force: u16,
    /// 0x4000: stats + 0x134's entries and the LUO's + 0x1b8 list (None when null).
    pub bar: Vec<BarEntry>,
    pub last_bar: Option<Vec<BarEntry>>,
}

/// The 'I' record's bytes.
pub fn player_update(p: &PlayerUpdate) -> Vec<u8> {
    let mut w = Writer::new();
    let m = p.mask;
    w.byte(RECORD_PLAYER);
    w.object_id(p.id);
    w.dword(m);
    if m & 1 != 0 {
        let s = &p.sheet;
        w.word(s.armor_class);
        w.dword(s.gold);
        w.dword(s.dword_1104);
        w.dword(s.dword_1108);
        w.dword(s.dword_1168);
        w.boolean(s.can_level_up);
        w.dword(s.experience);
        if s.can_level_up == 1 {
            w.word(s.skill_points);
            s.skill_ranks.iter().for_each(|&r| w.byte(r));
            w.byte(s.byte_8c);
            w.byte(s.class_count.wrapping_sub(1));
        }
    }
    if m & 2 != 0 {
        w.word(skill_flags(p.skill_usable));
    }
    if m & 8 != 0 {
        w.word(status_flags(&p.status));
    }
    if m & 0x80 != 0 {
        w.byte(0);
    }
    if m & 0x10 != 0 {
        for lists in &p.power_lists {
            for list in lists {
                w.word(list.items.len() as u16);
                list.items.iter().for_each(|&v| w.dword(v));
            }
        }
    }
    if m & 0x20 != 0 {
        (0..4).for_each(|_| w.word(0));
    }
    if m & 0x40 != 0 {
        let (changed, _) = jedi_delta(&p.jedi);
        w.byte(changed.len() as u8);
        for (i, mask, known) in changed {
            w.byte(i);
            w.word(mask);
            w.byte(known);
        }
    }
    if m & 4 != 0 {
        let delta = feat_delta(&p.feats);
        w.word(delta.len() as u16);
        for (kind, id) in delta {
            w.byte(kind);
            w.word(id);
        }
        w.word(p.feats.uses.len() as u16);
        for &(id, left) in &p.feats.uses {
            w.word(id);
            w.byte(left);
        }
    }
    if m & 0x100 != 0 {
        let delta = slot_delta(&p.slots, &p.last_slots);
        w.byte(delta.len() as u8);
        for (kind, i) in delta {
            w.byte(kind);
            match kind {
                b'D' => {
                    let l = &p.last_slots[i as usize];
                    w.word(if l.w2 == 0xffff { l.w4 } else { l.w2 });
                    w.word(l.w0);
                }
                b'S' => {
                    let s = &p.slots[i as usize];
                    w.word(s.w4);
                    w.word(s.w0);
                    w.object_id(s.object);
                }
                _ => {
                    let s = &p.slots[i as usize];
                    w.word(s.w2);
                    w.word(s.w0);
                    if s.w2 != 0 && s.w2 != 2 {
                        w.object_id(s.object);
                    }
                    if matches!(s.w2, 0 | 4 | 0x13 | 2 | 0xc) {
                        s.floats.iter().for_each(|&f| w.dword(x87_round_trip(f)));
                    }
                    if s.w2 == 4 || s.w2 == 0x13 {
                        w.dword(s.d8);
                    }
                }
            }
        }
    }
    if m & 0x2000 != 0 {
        let (removed, added) = visible_delta(&p.visible, &p.last_visible);
        w.dword(removed.len() as u32);
        removed.iter().for_each(|&id| w.object_id(id));
        w.dword(added.len() as u32);
        for v in added {
            w.object_id(v.id);
            visible_bits(v.flags).iter().for_each(|&b| w.boolean(b));
        }
    }
    if m & 0x800 != 0 {
        match &p.abilities {
            None => w.boolean(0),
            Some(a) => {
                w.boolean(1);
                a.base.iter().chain(&a.stats).chain(&a.saves).for_each(|&b| w.byte(b));
            }
        }
    }
    if m & 0x8000 != 0
        && let Some(skills) = &p.skills
    {
        for &(with, without) in skills {
            w.byte(with);
            w.byte(without);
        }
    }
    if m & 0x10000 != 0 {
        w.word(p.portrait);
        if p.portrait >= 0xfffe {
            w.resref(&resref_lowered(&p.portrait_resref), 16);
        }
    }
    if m & 0x200 != 0 {
        p.hit_points.iter().for_each(|&v| w.word(v));
    }
    if m & 0x20000 != 0 {
        w.word(p.force_12e);
        w.word((p.force_130 as i32 + p.force_132 as i32) as u16);
        w.word(p.force_132);
        w.word(p.max_force);
    }
    if m & 0x4000 != 0 {
        bar_delta(&mut w, &p.bar, p.last_bar.as_deref());
    }
    w.body().to_vec()
}

/// The bytes the 0x40 bit leaves at the player LUO's + 0x1b4 + class (empty without the bit).
pub fn jedi_stores(p: &PlayerUpdate) -> Vec<(u8, u8)> {
    if p.mask & 0x40 == 0 { Vec::new() } else { jedi_delta(&p.jedi).1 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(w0: u16, w2: u16, w4: u16) -> Slot {
        Slot { w0, w2, w4, d8: 0x1234, floats: [0x3f80_0000, 0x7f80_0001, 0], object: 0x44 }
    }

    #[test]
    fn the_header_and_the_constant_bits() {
        let p = PlayerUpdate { id: 0x7fff_ffff, mask: 0xa0, ..Default::default() };
        // 'I', OBJID | 0x80000000, the mask, 0x80's BYTE 0, 0x20's four WORDs 0.
        assert_eq!(player_update(&p), [&b"I\xff\xff\xff\xff\xa0\0\0\0\0"[..], &[0; 8]].concat());
    }

    #[test]
    fn skill_and_status_flags() {
        assert_eq!(skill_flags([true, false, true]), 0x22);
        assert_eq!(skill_flags([false, true, false]), 0x10);
        let s = Status { detect_mode: 1, byte_511: 1, byte_512: 4, dword_ff0: 1, byte_1134: 7, dword_116c: 2, dword_ec: 0, dword_3c4: 9 };
        assert_eq!(status_flags(&s), 1 | 2 | 0x80 | 0x100 | 0x200 | 0x400 | 0x1000);
        assert_eq!(status_flags(&Status { byte_512: 6, dword_ff0: 2, ..Default::default() }), 0x40);
        assert_eq!(detect_mode(10000, 0), 2);
        assert_eq!(detect_mode(10000, 1), 1);
        // The whole DWORD at + 0xd8 is compared: an animation 10000 with a high WORD isn't.
        assert_eq!(detect_mode(0x1_2710, 0), 0);
    }

    #[test]
    fn the_level_up_block_follows_can_level_up_exactly_1() {
        let sheet = Sheet { armor_class: 0x12, gold: 5, can_level_up: 1, skill_points: 3, skill_ranks: vec![1, 2], byte_8c: 9, class_count: 2, ..Default::default() };
        let p = PlayerUpdate { mask: 1, sheet: sheet.clone(), ..Default::default() };
        let b = player_update(&p);
        assert_eq!(&b[9..], &[0x12, 0, 5, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 3, 0, 1, 2, 9, 1]);
        // A BOOL that isn't 1 goes out as is, without the block.
        let p = PlayerUpdate { mask: 1, sheet: Sheet { can_level_up: 2, ..sheet }, ..Default::default() };
        assert_eq!(player_update(&p).len(), 9 + 2 + 4 * 6);
    }

    #[test]
    fn jedi_classes() {
        let classes = [JediClass { jedi: true, known: 3, last: 2 }, JediClass { jedi: false, known: 5, last: 1 }];
        assert_eq!(jedi_delta(&classes), (vec![(0, 1, 3)], vec![(0, 3)]));
        let same = [JediClass { jedi: false, known: 0, last: 0 }, JediClass { jedi: true, known: 4, last: 4 }];
        assert_eq!(jedi_delta(&same), (vec![], vec![(1, 4)]));
    }

    #[test]
    fn feats_each_occurrence_on_its_own() {
        let f = Feats { feats: vec![7, 7, 9], last_feats: vec![9, 11], bonus: vec![1], last_bonus: vec![2], uses: vec![] };
        assert_eq!(feat_delta(&f), vec![(b'A', 7), (b'A', 7), (b'D', 11), (b'B', 1), (b'X', 2)]);
    }

    #[test]
    fn slots_deleted_set_and_added() {
        let mut last = [Slot::default(); SLOTS];
        let mut cur = [Slot::default(); SLOTS];
        last[0] = slot(2, 0x24, 0);
        last[3] = slot(5, 0xffff, 8);
        cur[1] = slot(5, 0xffff, 8); // matches last[3]
        cur[2] = slot(6, 0xffff, 1); // 'S'
        cur[4] = slot(7, 4, 0); // 'A' with object, floats, d8
        cur[5] = slot(8, 0xffff, 0xffff); // 'A' (+ 4 is 0xffff too)
        assert_eq!(slot_delta(&cur, &last), vec![(b'D', 0), (b'S', 2), (b'A', 4), (b'A', 5)]);
        let p = PlayerUpdate { mask: 0x100, slots: cur, last_slots: last, ..Default::default() };
        let b = player_update(&p);
        let mut want = vec![4u8];
        want.extend([b'D', 0x24, 0, 2, 0]);
        want.extend([b'S', 1, 0, 6, 0, 0x44, 0, 0, 0x80]);
        want.extend([b'A', 4, 0, 7, 0, 0x44, 0, 0, 0x80, 0, 0, 0x80, 0x3f, 1, 0, 0xc0, 0x7f, 0, 0, 0, 0, 0x34, 0x12, 0, 0]);
        want.extend([b'A', 0xff, 0xff, 8, 0, 0x44, 0, 0, 0x80]);
        assert_eq!(&b[9..], want.as_slice());
        // A deleted slot whose + 2 is 0xffff sends its + 4 instead.
        let mut last = [Slot::default(); SLOTS];
        last[9] = slot(1, 0xffff, 0x33);
        let p = PlayerUpdate { mask: 0x100, last_slots: last, ..Default::default() };
        assert_eq!(&player_update(&p)[9..], &[1, b'D', 0x33, 0, 1, 0]);
    }

    #[test]
    fn visible_flags_compare_three_bits() {
        let last = [Visible { id: 1, flags: 0b10 }, Visible { id: 2, flags: 0 }];
        // id 1 with bit 3 changed only: not added; id 3 new; id 2 gone.
        let cur = [Visible { id: 1, flags: 0b1010 }, Visible { id: 3, flags: 0x13 }];
        let (removed, added) = visible_delta(&cur, &last);
        assert_eq!(removed, vec![2]);
        assert_eq!(added, vec![Visible { id: 3, flags: 0x13 }]);
        let p = PlayerUpdate { mask: 0x2000, visible: cur.to_vec(), last_visible: last.to_vec(), ..Default::default() };
        let b = player_update(&p);
        assert_eq!(&b[9..], &[1, 0, 0, 0, 2, 0, 0, 0x80, 1, 0, 0, 0, 3, 0, 0, 0x80, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0]);
    }

    #[test]
    fn the_bar_counts_and_entries() {
        let e = |d0, b4, b8| BarEntry { d0, b4, b8 };
        let mut w = Writer::new();
        bar_delta(&mut w, &[e(0x10005, 1, 2), e(3, 0, 0)], Some(&[e(0x10005, 1, 2)]));
        assert_eq!(w.body(), &[2, 0, b'S', 2, 0, b'U', 1, 0, 0, 0, 0, 0, 0, 3, 0]);
        let mut w = Writer::new();
        bar_delta(&mut w, &[e(1, 0, 0)], None);
        assert_eq!(w.body(), &[2, 0, b'S', 1, 0, b'U', 0, 0, 0, 0, 0, 0, 0, 1, 0]);
        let mut w = Writer::new();
        bar_delta(&mut w, &[e(1, 0, 0)], Some(&[e(1, 0, 0)]));
        assert_eq!(w.body(), &[0, 0]);
    }

    #[test]
    fn force_and_portrait() {
        let p = PlayerUpdate { mask: 0x30000, force_12e: 1, force_130: -3, force_132: 2, max_force: 9, portrait: 0xfffe, portrait_resref: *b"Po_MyFace\0junk!!", ..Default::default() };
        let b = player_update(&p);
        let mut want = vec![0xfe, 0xff];
        want.extend(b"po_myface\0\0\0\0\0\0\0");
        want.extend([1, 0, 0xff, 0xff, 2, 0, 9, 0]);
        assert_eq!(&b[9..], want.as_slice());
    }
}
