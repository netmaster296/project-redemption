//! The loaders apply effects the way a game load does (PostProcess's racial type effect, then
//! LoadObjectState's list: tsl-rules' ApplyEffect with "loading" set and the effect handlers
//! creature_load.rs), so a loaded list holds what the handlers keep and make at load. Applying
//! and removing effects afterwards goes through the same ApplyEffect and the removals on
//! `RulesView` (rules_view.rs).

use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicU32, Ordering};

pub use tsl_rules::EFFECT_STARTS as EFFECT_PTRS;
pub use tsl_rules::game_effect::{Exo, GameEffect};

use crate::gff::{Reader, Reads};
use crate::save::gff::Out;

/// The effect type LoadGameEffect gives 21 integers.
const TYPE_38: u16 = 0x26;

static NEXT_KEY: AtomicU32 = AtomicU32::new(1);

/// A key for an effect tsl-world holds (its own, not the game's id: linked effects share
/// those): unique while the process runs.
pub fn new_key() -> u32 {
    NEXT_KEY.fetch_add(1, Ordering::Relaxed)
}

/// An effect tsl-world holds: the effect and its key.
#[derive(Clone, Debug)]
pub struct Effect {
    pub key: u32,
    pub data: GameEffect,
}

/// Effects are the same when what they hold is (their keys aside).
impl PartialEq for Effect {
    fn eq(&self, other: &Effect) -> bool {
        self.data == other.data
    }
}

impl Eq for Effect {}

impl Deref for Effect {
    type Target = GameEffect;
    fn deref(&self) -> &GameEffect {
        &self.data
    }
}

impl DerefMut for Effect {
    fn deref_mut(&mut self) -> &mut GameEffect {
        &mut self.data
    }
}

impl Effect {
    /// An effect held under a new key.
    pub fn of(data: GameEffect) -> Effect {
        Effect { key: new_key(), data }
    }

    /// GetInteger(n) as the game reads it, unchecked: what is stored there (the game writes
    /// past SetNumIntegers' count too), 0 past it (the game's heap).
    pub fn int(&self, n: usize) -> i32 {
        self.ints.as_ref().and_then(|v| v.get(n)).copied().unwrap_or(0)
    }

    /// CGameEffect::LoadGameEffect(gff, struct) into a CGameEffect(0) (`load_game_effect`
    /// the world's loaders have no objects to ask, so SetCreator keeps the saved creator). Where the
    /// game's load has no answer (`LoadDeclined`) this keeps the closest one `load_game_effect` leaves.
    pub fn load<R: Reader + ?Sized>(r: &R, s: u32) -> Effect {
        let mut e = GameEffect::new(0, 0);
        let _ = load_game_effect(&mut e, r, s, &mut |id| Some(id));
        Effect::of(e)
    }
}

/// Why LoadGameEffect's lift has no answer of the game's to give (it still finishes the load as
/// noted, so a world loader can keep what it made).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadDeclined {
    /// SetNumIntegers of a negative count, or one past `tsl_rules::game_effect::MAX_INTEGERS`
    /// : the count is
    /// kept, no integers.
    Integers,
    /// A type 0x26 effect of fewer than 21 integers whose IntList is too short for the loop that
    /// spreads it: the game's loop never ends. The 21 zeroed integers are kept.
    Hang,
    /// An IntList longer than the count: the game's SetInteger writes past its block. The integers
    /// past the count are kept.
    PastIntegers,
    /// A list element GetListElement refused before any was read: the engine reads its uninitialised
    /// CResStruct. The field's default is kept.
    Uninitialized,
    /// The world could not say what SetCreator stores.
    Creator,
}

/// LoadGameEffect's list element (one CResStruct for every list): GetListElement leaves
/// it as it was when it refuses an index.
struct Held {
    element: Option<u32>,
    declined: Option<LoadDeclined>,
}

impl Held {
    fn next<R: Reader + ?Sized>(&mut self, r: &R, list: &crate::gff::ResList, index: u32) -> Option<u32> {
        if let Some(e) = r.list_element(list, index) {
            self.element = Some(e);
        }
        if self.element.is_none() {
            self.declined.get_or_insert(LoadDeclined::Uninitialized);
        }
        self.element
    }
}

pub fn load_game_effect<R: Reader + ?Sized>(e: &mut GameEffect, r: &R, s: u32, creator: &mut dyn FnMut(u32) -> Option<u32>) -> Result<(), LoadDeclined> {
    let mut held = Held { element: None, declined: None };
    e.id = r.dword64(s, b"Id", 0).1;
    e.kind = r.word(s, "Type", 0).1;
    e.subtype = r.word(s, "SubType", 0).1;
    e.duration = r.float(s, "Duration", 0).1;
    e.flag_88 = r.byte(s, "SkipOnLoad", 0).1 as u32;
    e.expiry = [r.dword(s, "ExpireDay", 0).1, r.dword(s, "ExpireTime", 0).1];
    let id = r.dword(s, "CreatorId", 0).1;
    match creator(id) {
        Some(c) => e.creator = c,
        None => {
            e.creator = id;
            held.declined.get_or_insert(LoadDeclined::Creator);
        }
    }
    e.spell = r.dword(s, "SpellId", 0).1 as i32;
    e.with_id = r.int(s, "IsExposed", 0).1;
    let count = r.int(s, "NumIntegers", 0).1 as i32;
    if !(0..=tsl_rules::game_effect::MAX_INTEGERS).contains(&count) {
        e.count = count;
        e.ints = None;
        held.declined.get_or_insert(LoadDeclined::Integers);
    } else {
        e.set_num_integers(count);
    }
    let value = |r: &R, element: Option<u32>| element.map_or(0, |v| r.int(v, "Value", 0).1 as i32);
    if e.kind == TYPE_38 && count < 0x15 {
        if let Some(list) = r.list(s, b"IntList") {
            // local_5c = count - 6 and the counters are compared unsigned.
            let first = (count as u32).wrapping_sub(6);
            let (mut slot, mut index) = (0u32, 0u32);
            while slot < 0x15 {
                if slot < first || slot >= 0xf {
                    if index >= r.list_count(&list) {
                        held.declined.get_or_insert(LoadDeclined::Hang);
                        break;
                    }
                    let element = held.next(r, &list, index);
                    let _ = value(r, element);
                    // SetInteger(index, v) into the block of `count`: past it for a count below 6.
                    if index as i32 >= count {
                        held.declined.get_or_insert(LoadDeclined::PastIntegers);
                    }
                    index += 1;
                }
                slot += 1;
            }
        }
        e.set_num_integers(0x15);
    } else if count > 0
        && let Some(list) = r.list(s, b"IntList")
    {
        let mut index = 0u32;
        while index < r.list_count(&list) {
            let element = held.next(r, &list, index);
            let v = value(r, element);
            if index as i32 >= count {
                held.declined.get_or_insert(LoadDeclined::PastIntegers);
            }
            let ints = e.ints.get_or_insert_with(Vec::new);
            if ints.len() <= index as usize {
                ints.resize(index as usize + 1, 0);
            }
            ints[index as usize] = v;
            index += 1;
        }
    }
    if let Some(list) = r.list(s, b"FloatList") {
        for i in 0..4 {
            let element = held.next(r, &list, i);
            e.floats[i as usize] = element.map_or(0, |v| r.float(v, "Value", 0).1);
        }
    }
    if let Some(list) = r.list(s, b"StringList") {
        // The handler's own CExoString takes each read with operator=, then SetString assigns
        // it to the effect's string (operator=, from the null strings CGameEffect(0) leaves).
        for i in 0..6 {
            let element = held.next(r, &list, i);
            let text = element.map_or(Vec::new(), |v| r.text(v, "Value", b"").1);
            let n = text.iter().position(|&b| b == 0).unwrap_or(text.len());
            let from = Exo { text: Some(text[..n].to_vec()), size: n as u32 + 1 };
            e.strings[i as usize] = tsl_rules::game_effect::exo_assigned(&e.strings[i as usize], &from);
        }
    }
    if let Some(list) = r.list(s, b"ObjectList") {
        for i in 0..4 {
            let element = held.next(r, &list, i);
            e.objects[i as usize] = element.map_or(0, |v| r.dword(v, "Value", 0).1);
        }
    }
    held.declined.map_or(Ok(()), Err)
}

/// Why SaveGameEffect's lift has no answer of the game's to give.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveDeclined {
    /// The integers GetInteger reads are not all there (a null array, or fewer than the count): the
    /// exe reads its heap.
    Integers,
}

pub fn save_game_effect(e: &GameEffect, out: &mut Out) -> Result<(), SaveDeclined> {
    let ints: Vec<i32> = if e.count > 0 {
        let have = e.ints.as_ref().ok_or(SaveDeclined::Integers)?;
        (0..e.count as usize).map(|i| have.get(i).copied().ok_or(SaveDeclined::Integers)).collect::<Result<_, _>>()?
    } else {
        Vec::new()
    };
    out.dword64("Id", e.id);
    out.word("Type", e.kind as u32);
    out.word("SubType", e.subtype as u32);
    out.float("Duration", crate::gff::quiet(e.duration));
    out.byte("SkipOnLoad", e.flag_88 & 0xff);
    out.dword("ExpireDay", e.expiry[0]);
    out.dword("ExpireTime", e.expiry[1]);
    out.dword("CreatorId", e.creator);
    out.dword("SpellId", e.spell as u32);
    out.int("IsExposed", e.with_id);
    out.int("NumIntegers", e.count as u32);
    let element = |id: u32, f: &dyn Fn(&mut Out)| {
        let mut o = Out::new(id);
        f(&mut o);
        o
    };
    if e.count > 0 {
        out.list("IntList", ints.iter().map(|&v| element(3, &|o| o.int("Value", v as u32))).collect());
    }
    out.list("FloatList", e.floats.iter().map(|&v| element(4, &|o| o.float("Value", crate::gff::quiet(v)))).collect());
    out.list(
        "StringList",
        e.strings
            .iter()
            .map(|s| {
                let text = s.text.as_deref().unwrap_or(&[]);
                let n = text.iter().position(|&b| b == 0).unwrap_or(text.len());
                element(5, &|o| o.string("Value", &text[..n]))
            })
            .collect(),
    );
    out.list("ObjectList", e.objects.iter().map(|&v| element(6, &|o| o.dword("Value", v))).collect());
    Ok(())
}

/// What the effects change on a creature besides its stats (CSWSCreature and its CSWSObject
/// part), as the constructors leave it: the AI state 0xffff, the movement rate 1.0, no
/// poisoning effect (-1), no spell being cast (-1), the rest 0.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffectFields {
    pub combat_dirty: u32,
    pub silenced: u32,
    pub hasted: u32,
    pub slowed: u32,
    pub assured_hit: u32,
    pub deflection_has_amount: u32,
    pub assured_deflection: u32,
    pub flag_53: u32,
    pub flag_59: u32,
    /// : bit 0 sees invisible (the rules read it as the sight and armor flags).
    pub vision: u8,
    /// : GetEffectSpellId (the spell being cast).
    pub effect_spell_id: i32,
    pub poisoned: u32,
    pub diseased: u32,
    /// : the poisoning effect's id.
    pub poison_effect: u64,
    pub ai_state: u16,
    /// : the debilitating state the set-state effect (8) leaves (rules.rs's held state).
    pub held: u8,
    pub state_flags: [u32; 2],
    pub lightsaber_throw: u32,
    /// : the movement rate factor (an f32's bits).
    pub movement_rate: u32,
    pub byte_58: u8,
    pub flag_98: u32,
    /// CSWSObject : only visual and icon effects applied since it was cleared.
    pub only_visuals: u32,
    /// CSWSObject.
    pub flag_214: u32,
    /// CSWSObject : the objects this one's magical effects are on.
    pub effects_on: Vec<u32>,
    /// CSWSObject : a damage immunity per damage type bit.
    pub damage_immunities: [i8; 15],
    /// CSWSObject : the looping visual effects (visual id, target id, flag) the visual
    /// handler (30) keeps while the effect lasts.
    pub looping_visuals: Vec<(u16, u32, u8)>,
    /// What points at: the damage per slot of the last damage effect.
    pub last_damage: [i32; 15],
    /// : the effect icon list (the icon effect, 67, keeps an entry per icon, in priority
    /// order).
    pub icons: Vec<tsl_rules::effect_small::IconEntry>,
    /// : the DampenSound item property's counter (up when an item with it is
    /// equipped, down when it comes off; a byte).
    pub dampen_sound: u8,
    /// CSWSObject : the faction is an effect's (115 sets it, its removal clears it).
    pub faction_override: u32,
}

impl Default for EffectFields {
    fn default() -> EffectFields {
        EffectFields {
            combat_dirty: 0,
            silenced: 0,
            hasted: 0,
            slowed: 0,
            assured_hit: 0,
            deflection_has_amount: 0,
            assured_deflection: 0,
            flag_53: 0,
            flag_59: 0,
            vision: 0,
            effect_spell_id: -1,
            poisoned: 0,
            diseased: 0,
            poison_effect: u64::MAX,
            ai_state: 0xffff,
            held: 0,
            state_flags: [0; 2],
            lightsaber_throw: 0,
            movement_rate: 1.0f32.to_bits(),
            byte_58: 0,
            flag_98: 0,
            only_visuals: 0,
            flag_214: 0,
            effects_on: Vec::new(),
            damage_immunities: [0; 15],
            looping_visuals: Vec::new(),
            last_damage: [0; 15],
            icons: Vec::new(),
            dampen_sound: 0,
            faction_override: 0,
        }
    }
}

/// The racial type effect's type (CSWSCreature::PostProcess's, :
/// `Creature::apply_race_effect_handled`).
pub const RACE_EFFECT: u16 = 0x44;

/// What CSWSObject::ApplyEffect does with an effect whose handler kept it, on the
/// list and the stats' indexes alone: inserted after every effect of its type or lower, then
/// UpdateEffectPtrs.
pub fn apply(list: &mut Vec<Effect>, ptrs: &mut [u16; 26], effect: Effect) {
    insert_sorted(list, effect);
    update_effect_ptrs(list, ptrs);
}

/// A list with `effect` inserted after every effect of its type or lower (ApplyEffect).
pub fn insert_sorted(list: &mut Vec<Effect>, effect: Effect) {
    let kinds: Vec<u16> = list.iter().map(|e| e.kind).collect();
    let at = tsl_rules::effect_list::insert_position(&kinds, effect.kind);
    list.insert(at, effect);
}

/// CSWSCreature::UpdateEffectPtrs on the stats' fields (in EFFECT_PTRS' order).
pub fn update_effect_ptrs(list: &[Effect], ptrs: &mut [u16; 26]) {
    let kinds: Vec<u16> = list.iter().map(|e| e.kind).collect();
    for (kind, index) in tsl_rules::effect_list::effect_start_writes(&kinds) {
        if let Some(k) = EFFECT_PTRS.iter().position(|p| p.0 == kind) {
            ptrs[k] = index;
        }
    }
}

/// LoadObjectState's effects: each EffectList entry loaded, dropped when it's to
/// be skipped on load (which ApplyEffect set to 1 for an effect made without an id or
/// applied while the object's was set: a handler's copy, the racial type effect) or
/// equipped (SubType & 7 == 3), else to be applied (ApplyEffect(effect, loading 1, 0):
/// `Creature::load_effects_handled`), in the list's order.
pub fn loaded_effects<R: Reader + ?Sized>(r: &R, s: u32) -> Vec<Effect> {
    let Some(effects) = r.list(s, b"EffectList") else { return Vec::new() };
    (0..r.list_count(&effects))
        .filter_map(|i| r.list_element(&effects, i))
        .map(|e| Effect::load(r, e))
        .filter(|effect| effect.flag_88 != 1 && effect.subtype & 7 != 3)
        .collect()
}

/// The effects of `loaded_effects` applied to a list and its indexes alone (no creature: the
/// attributes aren't updated).
pub fn load_effect_list<R: Reader + ?Sized>(r: &R, s: u32, list: &mut Vec<Effect>, ptrs: &mut [u16; 26]) {
    for effect in loaded_effects(r, s) {
        apply(list, ptrs, effect);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gff::File;
    use crate::save::gff::{F, write_gff};

    /// An effect with every field set (a signalling NaN among the floats).
    fn full() -> GameEffect {
        let mut e = GameEffect::new(0x0000_0001_0000_0042, 1);
        e.kind = 0x1a;
        e.subtype = 0x0b;
        e.duration = 2.5f32.to_bits();
        e.expiry = [12, 34_567];
        e.creator = 0x7f00_0123;
        e.spell = 77;
        e.flag_88 = 0x101;
        e.set_num_integers(3);
        e.ints = Some(vec![5, -6, 0x7fff_ffff]);
        e.floats = [1.5f32.to_bits(), 0x7f80_0001, (-0.0f32).to_bits(), 3.25f32.to_bits()];
        e.strings[0] = Exo::of(b"k_ai_master");
        e.strings[3] = Exo::of(b"x");
        e.objects = [1, 2, INVALID_OBJECT, 4];
        e
    }

    const INVALID_OBJECT: u32 = 0x7f00_0000;

    fn saved(e: &GameEffect) -> Vec<u8> {
        let mut out = Out::new(u32::MAX);
        save_game_effect(e, &mut out).unwrap();
        write_gff(b"GFF ", &out)
    }

    fn loaded(bytes: &[u8], creator: &mut dyn FnMut(u32) -> Option<u32>) -> (GameEffect, Result<(), LoadDeclined>) {
        let f = File::new(bytes).unwrap();
        let mut e = GameEffect::new(0, 0);
        let r = load_game_effect(&mut e, &f, 0, creator);
        (e, r)
    }

    #[test]
    fn save_writes_expected_fields_in_its_order() {
        let mut out = Out::new(u32::MAX);
        save_game_effect(&full(), &mut out).unwrap();
        let labels: Vec<&str> = out.fields.iter().map(|(l, _)| l.as_str()).collect();
        assert_eq!(
            labels,
            [
                "Id", "Type", "SubType", "Duration", "SkipOnLoad", "ExpireDay", "ExpireTime", "CreatorId", "SpellId", "IsExposed", "NumIntegers", "IntList", "FloatList",
                "StringList", "ObjectList"
            ]
        );
        // low byte; the signalling NaN written quiet (the x87 load and store).
        assert_eq!(out.value("SkipOnLoad"), Some(1));
        let Some(F::List(floats)) = out.get("FloatList") else { panic!() };
        assert_eq!(floats.len(), 4);
        assert_eq!(floats[1].value("Value"), Some(0x7fc0_0001));
        assert!(floats.iter().all(|f| f.id == 4));
        // No IntList for a count of 0; the other three lists always.
        let mut e = full();
        e.set_num_integers(0);
        let mut out = Out::new(u32::MAX);
        save_game_effect(&e, &mut out).unwrap();
        assert!(out.get("IntList").is_none() && out.get("StringList").is_some());
        // GetInteger reads the block unchecked: fewer integers than the count are left to the game.
        e.count = 4;
        e.ints = Some(vec![1, 2]);
        assert_eq!(save_game_effect(&e, &mut Out::new(0)), Err(SaveDeclined::Integers));
    }

    #[test]
    fn load_reads_back_what_save_wrote() {
        let e = full();
        let (back, r) = loaded(&saved(&e), &mut |id| Some(id));
        assert_eq!(r, Ok(()));
        let mut want = e.clone();
        // What a load does not set keeps CGameEffect(0)'s:, the links; is SkipOnLoad's byte.
        want.word_24 = u32::MAX;
        want.flag_88 = 1;
        want.floats[1] = 0x7fc0_0001;
        assert_eq!(back, want);
        // SetCreator: an area of effect's creator in its place.
        let (back, _) = loaded(&saved(&e), &mut |id| Some(if id == 0x7f00_0123 { 0x55 } else { id }));
        assert_eq!(back.creator, 0x55);
        let (back, r) = loaded(&saved(&e), &mut |_| None);
        assert_eq!((back.creator, r), (0x7f00_0123, Err(LoadDeclined::Creator)));
    }

    fn file(fields: Vec<tsl_formats::gff::Field>) -> Vec<u8> {
        tsl_formats::gff::Gff { file_type: "GFF ".into(), root: tsl_formats::gff::Struct { id: u32::MAX, fields } }.write()
    }

    fn field(label: &str, value: tsl_formats::gff::Value) -> tsl_formats::gff::Field {
        tsl_formats::gff::Field { label: label.into(), value }
    }

    fn values(id: u32, v: Vec<tsl_formats::gff::Value>) -> tsl_formats::gff::Value {
        tsl_formats::gff::Value::List(v.into_iter().map(|x| tsl_formats::gff::Struct { id, fields: vec![field("Value", x)] }).collect())
    }

    #[test]
    fn a_type_38_effect_of_fewer_than_21_integers_is_zeroed_or_hangs() {
        use tsl_formats::gff::Value as G;
        let ints = |n: usize| values(3, (0..n).map(|i| G::Int(i as i32 + 1)).collect());
        // Count 10: the loop reads 4, writes six zeroes at index 4, reads 6 more; then 21 zeroes.
        let bytes = file(vec![field("Type", G::Word(0x26)), field("NumIntegers", G::Int(10)), field("IntList", ints(10))]);
        let (e, r) = loaded(&bytes, &mut |id| Some(id));
        assert_eq!((r, e.count, e.ints.clone()), (Ok(()), 0x15, Some(vec![0; 0x15])));
        // One element short: the game's loop never ends.
        let bytes = file(vec![field("Type", G::Word(0x26)), field("NumIntegers", G::Int(10)), field("IntList", ints(9))]);
        assert_eq!(loaded(&bytes, &mut |id| Some(id)).1, Err(LoadDeclined::Hang));
        // A count below 6 reads 21 elements into a smaller block.
        let bytes = file(vec![field("Type", G::Word(0x26)), field("NumIntegers", G::Int(2)), field("IntList", ints(21))]);
        assert_eq!(loaded(&bytes, &mut |id| Some(id)).1, Err(LoadDeclined::PastIntegers));
        // Without an IntList: 21 zeroes, nothing read.
        let bytes = file(vec![field("Type", G::Word(0x26)), field("NumIntegers", G::Int(3))]);
        let (e, r) = loaded(&bytes, &mut |id| Some(id));
        assert_eq!((r, e.count), (Ok(()), 0x15));
        // 21 or more: the IntList as any other type's.
        let bytes = file(vec![field("Type", G::Word(0x26)), field("NumIntegers", G::Int(21)), field("IntList", ints(21))]);
        let (e, _) = loaded(&bytes, &mut |id| Some(id));
        assert_eq!(e.ints.as_ref().unwrap()[20], 21);
    }

    #[test]
    fn a_refused_list_index_reads_the_last_element_again() {
        use tsl_formats::gff::Value as G;
        // One float for four reads: the one read four times. Strings after it: the float element's
        // Value is no string, so the default "".
        let bytes = file(vec![
            field("FloatList", values(4, vec![G::Float(0.75)])),
            field("StringList", values(5, vec![G::String("a".into())])),
            field("ObjectList", values(6, vec![G::Dword(9), G::Dword(8)])),
        ]);
        let (e, r) = loaded(&bytes, &mut |id| Some(id));
        assert_eq!(r, Ok(()));
        assert_eq!(e.floats, [0.75f32.to_bits(); 4]);
        assert_eq!(e.strings.iter().map(|s| s.text.clone().unwrap_or_default()).collect::<Vec<_>>(), [b"a".to_vec(), b"a".to_vec(), b"a".to_vec(), b"a".to_vec(), b"a".to_vec(), b"a".to_vec()]);
        assert_eq!(e.objects, [9, 8, 8, 8]);
        // An empty list read first: the game's CResStruct was never set.
        let bytes = file(vec![field("FloatList", values(4, vec![]))]);
        assert_eq!(loaded(&bytes, &mut |id| Some(id)).1, Err(LoadDeclined::Uninitialized));
        // Missing lists leave the slots alone; NumIntegers missing: 0 integers.
        let (e, r) = loaded(&file(vec![]), &mut |id| Some(id));
        assert_eq!((r, e.count, e.objects, e.strings[0].text.clone()), (Ok(()), 0, [INVALID_OBJECT; 4], None));
        // More IntList elements than the count: written past the block.
        let bytes = file(vec![field("NumIntegers", G::Int(1)), field("IntList", values(3, vec![G::Int(4), G::Int(5)]))]);
        assert_eq!(loaded(&bytes, &mut |id| Some(id)).1, Err(LoadDeclined::PastIntegers));
        // A negative count: the game's SetNumIntegers fails.
        let bytes = file(vec![field("NumIntegers", G::Int(-1))]);
        assert_eq!(loaded(&bytes, &mut |id| Some(id)).1, Err(LoadDeclined::Integers));
    }

    fn of(kind: u16, spell: i32) -> Effect {
        let mut e = GameEffect::new(0, 0);
        e.kind = kind;
        e.spell = spell;
        Effect::of(e)
    }

    #[test]
    fn effects_go_after_their_type_and_the_stats_note_where_types_start() {
        let mut list = Vec::new();
        let mut ptrs = [0u16; 26];
        for (kind, spell) in [(0x24, 1), (0x0a, 2), (0x24, 3), (0x1a, 4), (0x0a, 5)] {
            insert_sorted(&mut list, of(kind, spell));
            update_effect_ptrs(&list, &mut ptrs);
        }
        let order: Vec<(u16, i32)> = list.iter().map(|e| (e.kind, e.spell)).collect();
        assert_eq!(order, [(0x0a, 2), (0x0a, 5), (0x1a, 4), (0x24, 1), (0x24, 3)]);
        let at = |ptrs: &[u16; 26], kind: u16| ptrs[EFFECT_PTRS.iter().position(|p| p.0 == kind).unwrap()];
        assert_eq!((at(&ptrs, 0x0a), at(&ptrs, 0x1a), at(&ptrs, 0x24)), (0, 2, 3));
        // A type that left keeps its index.
        list.retain(|e| e.kind != 0x1a);
        update_effect_ptrs(&list, &mut ptrs);
        assert_eq!((at(&ptrs, 0x1a), at(&ptrs, 0x24)), (2, 2));
    }
}
