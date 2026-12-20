//! CGameEffect (0x8c bytes) as a value, and what its own functions do to one: the
//! constructors, CopyEffect, UpdateLinked and SetCreator, the strings' assignment, the script
//! constants.
//!
//! The DLL reads a live effect (and its links) into a `GameEffect` to work out what the game's
//! function will leave and compares; tsl-world keeps its creatures' effects as these.

use crate::Answer;

/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;
/// SubType bits 0-2: the duration type (0 instant, 1 temporary, 2 permanent, 3 equipped, 4
/// innate).
pub const DURATION_BITS: u16 = 7;
pub const DURATION_INSTANT: u16 = 0;
pub const DURATION_TEMPORARY: u16 = 1;
pub const DURATION_PERMANENT: u16 = 2;
pub const DURATION_EQUIPPED: u16 = 3;
pub const DURATION_INNATE: u16 = 4;
/// SubType bits 3-4: the kind (8 magical, 0x10 supernatural, 0x18 extraordinary).
pub const KIND_BITS: u16 = 0x18;
pub const KIND_MAGICAL: u16 = 8;
/// More integers than this (or a negative count) on an effect: past what's modelled (the runtime
/// leaves such an effect to the game).
pub const MAX_INTEGERS: i32 = 0x1000;
/// Linked effects deeper than this: past what's modelled.
pub const MAX_DEPTH: u32 = 16;

/// Effect types the machinery itself looks at.
pub const TYPE_LINK: u16 = 0x28;
pub const TYPE_VISUAL: u16 = 0x1e;
pub const TYPE_ICON: u16 = 0x43;

/// A CExoString as an effect holds it: its text (None for a null buffer) and its buffer size
/// field.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Exo {
    pub text: Option<Vec<u8>>,
    pub size: u32,
}

impl Exo {
    /// A string as CExoString's copy constructor makes it: the text in a buffer of strlen + 1,
    /// nothing for an empty one.
    pub fn of(text: &[u8]) -> Exo {
        exo_copied(&Exo { text: Some(text.to_vec()), size: text.len() as u32 + 1 })
    }
}

/// Everything a CGameEffect holds, its linked effects included.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameEffect {
    pub id: u64,
    /// : the handlers' index (1-0x75).
    pub kind: u16,
    /// : the duration type (bits 0-2) and kind (bits 3-4).
    pub subtype: u16,
    /// : seconds, as the f32's bits.
    pub duration: u32,
    pub expiry: [u32; 2],
    pub creator: u32,
    /// (-1 none).
    pub spell: i32,
    /// : the constructor's argument (1: made with an id; scripts only see those).
    pub with_id: u32,
    /// : -1 from `CGameEffect(int)`, 0 from the copy constructor.
    pub word_24: u32,
    pub links: [Option<Box<GameEffect>>; 2],
    /// : the number of integers (GetInteger doesn't check it).
    pub count: i32,
    /// : the integers (None for a null pointer).
    pub ints: Option<Vec<i32>>,
    /// : four floats (bits).
    pub floats: [u32; 4],
    /// : six CExoStrings.
    pub strings: [Exo; 6],
    /// : four object ids.
    pub objects: [u32; 4],
    /// : set by ApplyEffect (0 when the object's is 0 and the effect has the
    /// flag, else 1); SkipOnLoad in a save.
    pub flag_88: u32,
}

impl GameEffect {
    /// CGameEffect::CGameEffect(int with_id) with the id it took (`with_id` 1: the
    /// counter's; else 0): no type, subtype, duration or expiry, no creator, spell -1, -1 at
    /// no links, 8 zero integers, zero floats, null strings, no objects, 0.
    pub fn new(id: u64, with_id: u32) -> GameEffect {
        GameEffect {
            id,
            kind: 0,
            subtype: 0,
            duration: 0,
            expiry: [0; 2],
            creator: INVALID,
            spell: -1,
            with_id,
            word_24: u32::MAX,
            links: [None, None],
            count: 8,
            ints: Some(vec![0; 8]),
            floats: [0; 4],
            strings: Default::default(),
            objects: [INVALID; 4],
            flag_88: 0,
        }
    }

    /// CGameEffect(with_id) taking its id from `counter` (counted up) when `with_id` is 1.
    pub fn constructed(with_id: u32, counter: &mut u64) -> GameEffect {
        let id = if with_id == 1 {
            let id = *counter;
            *counter = counter.wrapping_add(1);
            id
        } else {
            0
        };
        GameEffect::new(id, with_id)
    }

    /// The duration type (SubType bits 0-2).
    pub fn duration_type(&self) -> u16 {
        self.subtype & DURATION_BITS
    }

    /// GetInteger(i) where the effect has integer i (None past the count or without integers:
    /// the game reads what's there unchecked).
    pub fn int(&self, i: usize) -> Option<i32> {
        let ints = self.ints.as_ref()?;
        (self.count > 0 && i < self.count as usize).then(|| ints.get(i).copied().unwrap_or(0))
    }

    /// GetInteger(i), 0 where the effect doesn't have it (what tsl-world's models read).
    pub fn int_or_zero(&self, i: usize) -> i32 {
        self.int(i).unwrap_or(0)
    }

    /// SetInteger(i, v) for an integer the effect has (the game writes past the count too: not
    /// modelled, false).
    pub fn set_int(&mut self, i: usize, value: i32) -> bool {
        let count = self.count;
        let Some(ints) = self.ints.as_mut() else { return false };
        if count <= 0 || i >= count as usize {
            return false;
        }
        if ints.len() <= i {
            ints.resize(i + 1, 0);
        }
        ints[i] = value;
        true
    }

    /// SetNumIntegers(n): n zero integers.
    pub fn set_num_integers(&mut self, n: i32) {
        self.count = n;
        self.ints = Some(vec![0; n.max(0) as usize]);
    }
}

/// The copy constructor `CGameEffect(const CGameEffect *from)`: the other's id
/// subtype, duration, expiry, creator and spell; no type, 0 and, as many
/// integers zeroed; zero floats, null strings, no objects, no links. None past MAX_INTEGERS.
pub fn copy_constructed(from: &GameEffect) -> Option<GameEffect> {
    if !(0..=MAX_INTEGERS).contains(&from.count) {
        return None;
    }
    Some(GameEffect {
        id: from.id,
        kind: 0,
        subtype: from.subtype,
        duration: from.duration,
        expiry: from.expiry,
        creator: from.creator,
        spell: from.spell,
        with_id: 0,
        word_24: 0,
        links: [None, None],
        count: from.count,
        ints: Some(vec![0; from.count as usize]),
        floats: [0; 4],
        strings: Default::default(),
        objects: [INVALID; 4],
        flag_88: 0,
    })
}

/// CGameEffect::CopyEffect(from, skip parameters): the id if it has none, type
/// subtype, the flag, timing, creator, spell and; each link of `from` as a new
/// effect (CGameEffect(0)) copied in full (a link of its own that `from` lacks stays); as many
/// integers as `from`, zeroed, then (unless skipped) the integers, floats, objects and strings
/// (CExoString::operator=).
pub fn copied(to: &GameEffect, from: &GameEffect, skip: bool) -> GameEffect {
    let mut s = to.clone();
    if s.id == 0 {
        s.id = from.id;
    }
    s.kind = from.kind;
    s.subtype = from.subtype;
    s.duration = from.duration;
    s.expiry = from.expiry;
    s.creator = from.creator;
    s.spell = from.spell;
    s.with_id = from.with_id;
    s.word_24 = from.word_24;
    for slot in 0..2 {
        if let Some(l) = &from.links[slot] {
            s.links[slot] = Some(Box::new(copied(&GameEffect::new(0, 0), l, false)));
        }
    }
    s.count = from.count;
    s.ints = Some(vec![0; from.count.max(0) as usize]);
    if !skip {
        s.ints = Some(from.ints.clone().unwrap_or_else(|| vec![0; from.count.max(0) as usize]));
        s.floats = from.floats;
        s.objects = from.objects;
        for i in 0..6 {
            s.strings[i] = exo_assigned(&s.strings[i], &from.strings[i]);
        }
    }
    s
}

/// SetCreator(id) on an effect: what `creator_and_spell` (the world's: the creator
/// it stores - an area of effect's own creator in its place - and the spell, the object's
/// GetEffectSpellId when it's a CSWSObject) says.
pub fn set_creator(e: &mut GameEffect, id: u32, creator_and_spell: &impl Fn(u32, i32) -> Answer<(u32, i32)>) -> Answer<()> {
    let (creator, spell) = creator_and_spell(id, e.spell)?;
    e.creator = creator;
    e.spell = spell;
    Ok(())
}

/// CGameEffect::UpdateLinked: each link takes the effect's kind bits (if any)
/// updates its own links, then takes the effect's creator (SetCreator), duration, duration
/// type, expiry, spell and id.
pub fn update_links(s: &mut GameEffect, creator_and_spell: &impl Fn(u32, i32) -> Answer<(u32, i32)>) -> Answer<()> {
    let (bits, creator, duration, low, expiry, spell, id) = (s.subtype & KIND_BITS, s.creator, s.duration, s.duration_type(), s.expiry, s.spell, s.id);
    for slot in 0..2 {
        let Some(child) = s.links[slot].as_deref_mut() else { continue };
        if bits != 0 {
            child.subtype = child.subtype & !KIND_BITS | bits;
        }
        update_links(child, creator_and_spell)?;
        let (c, _) = creator_and_spell(creator, child.spell)?;
        child.creator = c;
        child.duration = duration;
        child.subtype = child.subtype & !DURATION_BITS | low;
        child.expiry = expiry;
        child.spell = spell;
        child.id = id;
    }
    Ok(())
}

/// SetLinked(left, right): the two links, then UpdateLinked.
pub fn set_linked(
    s: &mut GameEffect,
    links: [Option<GameEffect>; 2],
    creator_and_spell: &impl Fn(u32, i32) -> Answer<(u32, i32)>,
) -> Answer<()> {
    let [a, b] = links;
    s.links = [a.map(Box::new), b.map(Box::new)];
    update_links(s, creator_and_spell)
}

/// What CExoString::operator=(CExoString const &) leaves in `to` (not the same string): the
/// buffer is dropped if it's too small for the text (or there's none), reused if not (its size
/// field kept), allocated at strlen + 1 if there is none; an empty text leaves no buffer.
pub fn exo_assigned(to: &Exo, from: &Exo) -> Exo {
    let mut to = to.clone();
    let len = from.text.as_ref().map(|t| t.len());
    if to.text.is_some() && len.is_none_or(|n| (to.size as usize) < n + 1) {
        to = Exo { text: None, size: 0 };
    }
    match len {
        Some(n) if n >= 1 => {
            if to.text.is_none() {
                to.size = n as u32 + 1;
            }
            to.text = from.text.clone();
        }
        _ => {
            if to.text.is_some() {
                to = Exo { text: None, size: 0 };
            }
        }
    }
    to
}

/// CExoString(CExoString const &): the text in a buffer of strlen + 1, or nothing
/// for an empty one.
pub fn exo_copied(from: &Exo) -> Exo {
    match &from.text {
        Some(t) if !t.is_empty() => Exo { text: Some(t.clone()), size: t.len() as u32 + 1 },
        _ => Exo { text: None, size: 0 },
    }
}

/// CGameEffect::GetEffectTypeScriptConstant: the EFFECT_TYPE_* a script sees for a
/// type (0 for none); type 8 goes by its first integer (None where it hasn't one: the game
/// reads it unchecked).
pub fn script_type(kind: u16, first_integer: impl FnOnce() -> Option<i32>) -> Option<i32> {
    if kind == TYPE_BY_INTEGER {
        let first = first_integer()?;
        return Some(SCRIPT_TYPES_8.iter().find(|e| e.0 == first).map_or(0, |e| e.1));
    }
    Some(SCRIPT_TYPES.iter().find(|e| e.0 == kind).map_or(0, |e| e.1))
}

/// (type, EFFECT_TYPE_*): the game compares with constants in .rdata; these are their values.
pub const SCRIPT_TYPES: [(u16, i32); 58] = [
    (0, 0), (2, 1), (7, 3), (12, 7), (15, 9), (18, 11), (21, 13), (22, 15), (24, 17), (25, 18),
    (31, 20), (32, 21), (35, 31), (5, 32), (45, 33), (46, 34), (1, 36), (3, 37), (36, 38),
    (37, 39), (10, 40), (11, 41), (13, 42), (14, 43), (16, 44), (17, 45), (48, 46), (49, 47),
    (28, 48), (29, 49), (26, 50), (27, 51), (33, 52), (34, 53), (55, 54), (56, 55), (47, 56),
    (74, 58), (51, 59), (61, 60), (82, 61), (62, 62), (63, 63), (72, 64), (70, 65), (64, 66),
    (73, 67), (65, 68), (52, 69), (71, 70), (75, 71), (76, 72), (50, 73), (101, 74), (30, 75),
    (100, 76), (102, 77), (104, 78),
];
/// Type 8 goes by its first integer; others give 0.
pub const SCRIPT_TYPES_8: [(i32, i32); 9] = [(1, 0x18), (2, 0x19), (3, 0x23), (4, 0x1d), (5, 0x1b), (6, 0x1e), (0x10, 0x4f), (0x12, 0x50), (0x13, 0x51)];
const TYPE_BY_INTEGER: u16 = 8;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_are_assigned_like_cexostring() {
        let s = |t: &str, size: u32| Exo { text: Some(t.as_bytes().to_vec()), size };
        let none = Exo { text: None, size: 0 };
        // A buffer big enough is reused, its size kept.
        assert_eq!(exo_assigned(&s("abcdef", 7), &s("xy", 3)), s("xy", 7));
        // Too small: dropped, a new one at strlen + 1.
        assert_eq!(exo_assigned(&s("a", 2), &s("xyz", 4)), s("xyz", 4));
        // Empty or null sources leave nothing.
        assert_eq!(exo_assigned(&s("abc", 4), &s("", 1)), none);
        assert_eq!(exo_assigned(&s("abc", 4), &none), none);
        assert_eq!(exo_assigned(&none, &s("q", 2)), s("q", 2));
        // A null string keeps whatever size it had.
        assert_eq!(exo_assigned(&Exo { text: None, size: 5 }, &none), Exo { text: None, size: 5 });
        assert_eq!(exo_copied(&s("hello", 30)), s("hello", 6));
        assert_eq!(exo_copied(&s("", 30)), none);
    }

    #[test]
    fn copies_keep_the_id_and_copy_links_in_full() {
        let mut from = GameEffect::new(7, 1);
        from.kind = 0x26;
        from.subtype = 9;
        from.duration = 2.5f32.to_bits();
        from.count = 3;
        from.ints = Some(vec![1, 2, 3]);
        from.floats[1] = 9;
        from.strings[2] = Exo { text: Some(b"x".to_vec()), size: 2 };
        let mut child = GameEffect::new(7, 1);
        child.kind = 0x1e;
        from.links[1] = Some(Box::new(child));
        let c = copied(&GameEffect::new(0, 0), &from, false);
        assert_eq!((c.id, c.kind, c.subtype, c.duration), (7, 0x26, 9, from.duration));
        assert_eq!((c.count, c.ints.clone()), (3, Some(vec![1, 2, 3])));
        assert_eq!(c.strings[2], from.strings[2]);
        assert_eq!(c.flag_88, 0);
        // The link: a CGameEffect(0) copied in full.
        let l = c.links[1].as_deref().unwrap();
        assert_eq!((l.id, l.kind, l.with_id), (7, 0x1e, 1));
        assert!(c.links[0].is_none());
        // An id already there stays; skipping the parameters leaves zeroed integers.
        let mut has_id = GameEffect::new(99, 1);
        has_id.objects[0] = 5;
        let c = copied(&has_id, &from, true);
        assert_eq!((c.id, c.ints.clone(), c.objects[0]), (99, Some(vec![0, 0, 0]), 5));
        // UpdateLinked: the link takes the kind bits, the creator, timing, spell and id.
        let mut linked = from.clone();
        linked.subtype = 0x11;
        linked.creator = 42;
        linked.spell = 164;
        update_links(&mut linked, &|id, spell| Ok((id, spell))).unwrap();
        let l = linked.links[1].as_deref().unwrap();
        assert_eq!((l.subtype, l.creator, l.spell, l.id, l.duration), (0x11, 42, 164, 7, from.duration));
        let mut counter = 10u64;
        assert_eq!((GameEffect::constructed(1, &mut counter).id, counter), (10, 11));
        assert_eq!((GameEffect::constructed(0, &mut counter).id, counter), (0, 11));
        assert_eq!(script_type(36, || None), Some(38));
        assert_eq!(script_type(8, || Some(4)), Some(0x1d));
        assert_eq!(script_type(8, || None), None);
    }
}
