//! The effect list and what changes it: ApplyEffect
//! RemoveEffect, RemoveEffectById, CSWSCreature::UpdateEffectPtrs ("The
//! effect list", "Applying", "Removing").

use crate::game_effect::{DURATION_BITS, DURATION_TEMPORARY, KIND_BITS, KIND_MAGICAL, TYPE_ICON, TYPE_LINK, TYPE_VISUAL};
use crate::{Answer, EFFECT_STARTS, EffectLists, Effects, Need};

/// UpdateEffectPtrs's "no type yet".
pub const NO_TYPE: u16 = 0x76;
/// Visual effects ApplyEffect counts as more than visual.
pub const VISUALS_COUNTED: [i32; 2] = [5000, 5001];

/// Where ApplyEffect inserts an effect of `kind` into a list of these types: after every effect
/// of its type or lower.
pub fn insert_position(kinds: &[u16], kind: u16) -> usize {
    kinds.iter().position(|&k| k > kind).unwrap_or(kinds.len())
}

/// Whether an applied effect clears the object's "only visuals" flag: anything but a
/// visual or an icon, and the visuals 5000 and 5001 (`first_integer`: None where it hasn't
/// one).
pub fn clears_only_visuals(kind: u16, first_integer: Option<i32>) -> bool {
    kind != TYPE_VISUAL && kind != TYPE_ICON || kind == TYPE_VISUAL && first_integer.is_some_and(|v| VISUALS_COUNTED.contains(&v))
}

/// The ApplyEffect gives an effect: 0 when the object's is 0 and the effect has
/// the flag, else 1.
pub fn flag_88(object_214: u32, with_id: u32) -> u32 {
    (object_214 != 0 || with_id == 0) as u32
}

/// CSWSCreature::UpdateEffectPtrs over a sorted list's types: returns `(kind, start)` for
/// every tracked entry in `EFFECT_STARTS`, pointing to the first element with `type >= kind`
/// (or `kinds.len()` when none exists). Clearing absent types prevents stale pointers after
/// removal and lets Decrease / Sanctuary / True Seeing scans start directly on their runs
/// when the preceding Increase / Invisibility / Ultravision type is absent.
pub fn effect_start_writes(kinds: &[u16]) -> Vec<(u16, u16)> {
    EFFECT_STARTS
        .iter()
        .map(|&(kind, _)| {
            let at = kinds.iter().position(|&k| k >= kind).unwrap_or(kinds.len()) as u16;
            (kind, at)
        })
        .collect()
}

/// UpdateEffectPtrs on a creature: Left without stats or a readable list.
pub fn update_effect_ptrs<W: Effects + ?Sized>(w: &mut W, c: W::Creature) -> Answer<()> {
    let s = w.creature_stats(c).need()?;
    let list = w.object_effects(w.object_of(c))?;
    let kinds: Vec<u16> = list.iter().map(|&e| w.effect_type(e)).collect();
    for (kind, index) in effect_start_writes(&kinds) {
        w.set_effect_start(s, kind, index);
    }
    Ok(())
}

/// CSWSObject::ApplyEffect(effect, loading game, remove link siblings): the
/// effect's; the handler (OnEffectApplied); not kept - deleted (a link that failed with
/// `siblings` 1 on an object whose "only visuals" flag is set: its id removed instead, taking
/// the siblings already applied); kept - "only visuals" cleared unless it's a visual or icon
/// a temporary effect's expiry (now plus its duration, unless a game is loading), inserted
/// after every effect of its type or lower, on a creature UpdateEffectPtrs and
/// UpdateAttributesOnEffect, and a magical effect's creator (a CSWSObject) noting the target.
pub fn apply_effect<W: EffectLists + ?Sized>(w: &mut W, o: W::Object, e: W::Effect, loading: u32, siblings: u32) -> Answer<()> {
    let now = w.world_time()?;
    let flag = flag_88(w.object_flag_214(o), w.effect_with_id(e));
    w.set_effect_flag_88(e, flag);
    if w.on_effect_applied(o, e, loading)? == 1 {
        if w.effect_type(e) == TYPE_LINK && siblings == 1 && w.only_visuals(o) == 1 {
            let id = w.effect_id(e);
            w.remove_effect_by_id_nested(o, id)?;
        } else {
            w.destroy_effect(e)?;
        }
        return Ok(());
    }
    let kind = w.effect_type(e);
    if clears_only_visuals(kind, w.effect_integer(e, 0).ok()) {
        w.set_only_visuals(o, 0);
    }
    if w.effect_subtype(e) & DURATION_BITS == DURATION_TEMPORARY && loading == 0 {
        let expiry = w.expiry_after(now, w.effect_duration(e))?;
        w.set_effect_expiry(e, expiry);
    }
    let kinds: Vec<u16> = w.object_effects(o)?.iter().map(|&x| w.effect_type(x)).collect();
    w.list_insert(o, e, insert_position(&kinds, kind) as i32)?;
    if w.object_is_creature(o) {
        w.update_effect_ptrs(o)?;
        w.update_attributes(o, e)?;
    }
    if w.effect_subtype(e) & KIND_BITS == KIND_MAGICAL
        && let Some(creator) = w.object_by_id(w.effect_creator(e))?
        && let Some(sws) = w.as_sws_object(creator)?
    {
        let target = w.object_id(o);
        w.add_effect_target(sws, target)?;
    }
    Ok(())
}

/// through the creator's AsSWSObject: the target forgotten when none of the
/// creator's effects is left on it.
fn release<W: EffectLists + ?Sized>(w: &mut W, creator: Option<W::Object>, o: W::Object) -> Answer<()> {
    let Some(creator) = creator else { return Ok(()) };
    if let Some(sws) = w.as_sws_object(creator)? {
        let target = w.object_id(o);
        w.release_effect_target(sws, target)?;
    }
    Ok(())
}

/// The effect's index in the object's list (the game's search; None: not there).
fn index_of<W: EffectLists + ?Sized>(w: &W, o: W::Object, e: W::Effect) -> Answer<Option<usize>> {
    Ok(w.object_effects(o)?.iter().position(|&x| x == e))
}

/// CSWSObject::RemoveEffect(effect): OnEffectRemoved; on 1 the effect leaves the
/// list (RemoveAt its index, -1 when it isn't there), the creator's list is updated
/// UpdateAttributesOnEffect, the effect is deleted, then UpdateEffectPtrs.
pub fn remove_effect<W: EffectLists + ?Sized>(w: &mut W, o: W::Object, e: W::Effect) -> Answer<()> {
    if w.on_effect_removed(o, e)? != 1 {
        return Ok(());
    }
    let at = index_of(w, o, e)?.map_or(-1, |i| i as i32);
    w.list_remove_at(o, at)?;
    let creator = w.object_by_id(w.effect_creator(e))?;
    release(w, creator, o)?;
    if w.object_is_creature(o) {
        w.update_attributes(o, e)?;
    }
    w.destroy_effect(e)?;
    if w.object_is_creature(o) {
        w.update_effect_ptrs(o)?;
    }
    Ok(())
}

/// CSWSObject::RemoveEffectById(id): every effect with the id whose handler agrees
/// (the creator looked up before the handler runs), rescanning the same index after each
/// removal: RemoveAt, UpdateEffectPtrs, UpdateAttributesOnEffect, deleted, the creator's list.
/// Answers whether any went.
pub fn remove_effect_by_id<W: EffectLists + ?Sized>(w: &mut W, o: W::Object, id: u64) -> Answer<u32> {
    let mut any = 0;
    let mut i = 0usize;
    loop {
        let list = w.object_effects(o)?;
        let Some(&e) = list.get(i) else { break };
        if w.effect_id(e) != id {
            i += 1;
            continue;
        }
        let creator = w.object_by_id(w.effect_creator(e))?;
        if w.on_effect_removed(o, e)? != 1 {
            i += 1;
            continue;
        }
        let list = w.object_effects(o)?;
        let at = list.iter().position(|&x| x == e).unwrap_or(list.len());
        w.list_remove_at(o, at as i32)?;
        if w.object_is_creature(o) {
            w.update_effect_ptrs(o)?;
            w.update_attributes(o, e)?;
        }
        w.destroy_effect(e)?;
        any = 1;
        release(w, creator, o)?;
    }
    Ok(any)
}

/// CSWSObject::RemoveSomeEffectsOfDurationType's choice: from `start`, the first
/// effect of the duration type (SubType & 7), by its index.
pub fn duration_type_step(subtypes: &[u16], start: usize, duration: u16) -> Option<usize> {
    (start..subtypes.len()).find(|&i| subtypes[i] & 7 == duration)
}

/// The most removals RemoveSomeEffectsOfDurationType makes (its counter stops past 0x14).
pub const DURATION_TYPE_REMOVALS: u32 = 21;

pub fn duration_type_plan(entries: &[(u64, u16)], duration: u16) -> Vec<u64> {
    let mut list = entries.to_vec();
    let mut out = Vec::new();
    let mut start = 0usize;
    loop {
        let subtypes: Vec<u16> = list.iter().map(|e| e.1).collect();
        let Some(i) = duration_type_step(&subtypes, start, duration) else { return out };
        let id = list[i].0;
        list.retain(|e| e.0 != id);
        out.push(id);
        if out.len() as u32 >= DURATION_TYPE_REMOVALS {
            return out;
        }
        start = 1;
    }
}

/// CSWSObject::RemoveSomeEffectsOfDurationType(type): RemoveEffectById of each
/// effect of the duration type, at most 21; after each, the walk goes on from index 1 (the
/// game resets it to 0 and then counts it up).
pub fn remove_some_effects_of_duration_type<W: EffectLists + ?Sized>(w: &mut W, o: W::Object, duration: u16) -> Answer<()> {
    let mut start = 0usize;
    let mut removed = 0u32;
    loop {
        let list = w.object_effects(o)?;
        let subtypes: Vec<u16> = list.iter().map(|&e| w.effect_subtype(e)).collect();
        let Some(i) = duration_type_step(&subtypes, start, duration) else { return Ok(()) };
        let id = w.effect_id(list[i]);
        w.remove_effect_by_id_nested(o, id)?;
        removed += 1;
        if removed >= DURATION_TYPE_REMOVALS {
            return Ok(());
        }
        start = 1;
    }
}

/// An effect as RemoveEffectByType compares it: spell, type, integer 0 (GetInteger, None where
/// it hasn't one: the game reads it unchecked).
pub type TypedEntry = (i32, u16, Option<i32>);

/// RemoveEffectByType's choice: from `start`, the first effect with the spell, the
/// type and integer 0; Err where an integer it would read isn't there.
pub fn by_type_step(entries: &[TypedEntry], start: usize, spell: i32, kind: u32, first: i32) -> Result<Option<usize>, crate::Left> {
    for (i, &(s, k, int0)) in entries.iter().enumerate().skip(start) {
        if s == spell && k as u32 == kind && int0.ok_or(crate::Left)? == first {
            return Ok(Some(i));
        }
    }
    Ok(None)
}

pub fn by_type_plan(entries: &[TypedEntry], spell: i32, kind: u32, first: i32) -> Result<Vec<usize>, crate::Left> {
    let mut list: Vec<(usize, TypedEntry)> = entries.iter().copied().enumerate().collect();
    let mut out = Vec::new();
    let mut start = 0usize;
    loop {
        let current: Vec<TypedEntry> = list.iter().map(|e| e.1).collect();
        let Some(i) = by_type_step(&current, start, spell, kind, first)? else { return Ok(out) };
        out.push(list.remove(i).0);
        start = i + 1;
    }
}

/// CSWSObject::RemoveEffectByType(spell, type, integer 0): RemoveEffect of each
/// effect with them, the walk going on from the index after it (skipping the effect that slid
/// into its place).
pub fn remove_effect_by_type<W: EffectLists + ?Sized>(w: &mut W, o: W::Object, spell: i32, kind: u32, first: i32) -> Answer<()> {
    let mut start = 0usize;
    loop {
        let list = w.object_effects(o)?;
        let entries: Vec<TypedEntry> = list.iter().map(|&e| (w.effect_spell(e), w.effect_type(e), w.effect_integer(e, 0).ok())).collect();
        let Some(i) = by_type_step(&entries, start, spell, kind, first)? else { return Ok(()) };
        w.remove_effect_nested(o, list[i])?;
        start = i + 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effects_go_after_their_type_and_runs_mark_their_start() {
        assert_eq!(insert_position(&[1, 10, 10, 22], 10), 3);
        assert_eq!(insert_position(&[1, 10, 10, 22], 0), 0);
        assert_eq!(insert_position(&[1, 10, 10, 22], 30), 4);
        let writes = effect_start_writes(&[1, 0x0a, 0x0a, 0x0b, 0x16, 0x30]);
        let at = |kind: u16| writes.iter().find(|p| p.0 == kind).unwrap().1;
        assert_eq!((at(1), at(0x0a), at(0x16), at(0x30)), (0, 1, 4, 5));
        // Absent types point to the first effect >= kind (or len), never leaving stale indices.
        assert_eq!(at(0x0d), 4);
        assert_eq!(at(0x49), 6);
        // Only Decrease (0x0b) present: 0x0a start lands directly on 0x0b at index 0.
        let dec_only = effect_start_writes(&[0x0b]);
        assert_eq!(dec_only.iter().find(|p| p.0 == 0x0a).unwrap().1, 0);
        // Empty list clears all tracked starts to 0.
        assert!(effect_start_writes(&[]).iter().all(|&(_, i)| i == 0));
        assert!(clears_only_visuals(10, None));
        assert!(!clears_only_visuals(TYPE_VISUAL, Some(3)));
        assert!(clears_only_visuals(TYPE_VISUAL, Some(5001)));
        assert!(!clears_only_visuals(TYPE_ICON, Some(5000)));
        assert_eq!((flag_88(0, 1), flag_88(1, 1), flag_88(0, 0)), (0, 1, 1));
    }

    #[test]
    fn removals_by_duration_type_restart_past_the_first_and_stop_at_21() {
        // Temporary effects 1, 2 (linked: both go with 2's id), 3; after each removal the walk
        // goes on from index 1, so a temporary effect that has slid to index 0 stays.
        let list = [(1, 1u16), (2, 1), (2, 1), (5, 2), (3, 1)];
        assert_eq!(duration_type_plan(&list, 1), [1, 2, 3]);
        let list = [(9, 2u16), (1, 1), (2, 1), (3, 1)];
        assert_eq!(duration_type_plan(&list, 1), [1, 2, 3]);
        // The first entry is skipped on the second pass: 1 goes, then 2 is at index 0 and stays.
        let list = [(1, 1u16), (2, 1)];
        assert_eq!(duration_type_plan(&list, 1), [1]);
        let many: Vec<(u64, u16)> = (0..40).map(|i| (100 + i, 1u16)).collect();
        let plan = duration_type_plan(&many, 1);
        assert_eq!(plan.len(), 21);
        assert_eq!(plan[0], 100);
        // The restart at 1 skips the new first entry each time: 100, 102, 103, 104...
        assert_eq!(&plan[1..4], [102, 103, 104]);
        assert_eq!(duration_type_plan(&[(1, 2u16)], 1), []);
    }

    #[test]
    fn removals_by_type_go_on_past_the_removed_index() {
        let e = |spell, kind, int0| (spell, kind, Some(int0));
        // Two matches next to each other: the second slides into the first's place and is
        // skipped.
        let list = [e(5, 36, 1), e(5, 36, 1), e(5, 36, 1), e(5, 37, 1), e(6, 36, 1)];
        assert_eq!(by_type_plan(&list, 5, 36, 1), Ok(vec![0, 2]));
        assert_eq!(by_type_plan(&list, 5, 37, 1), Ok(vec![3]));
        assert_eq!(by_type_plan(&list, 7, 36, 1), Ok(vec![]));
        // An integer the game would read unchecked.
        assert_eq!(by_type_plan(&[(5, 36, None)], 5, 36, 1), Err(crate::Left));
        assert_eq!(by_type_plan(&[(5, 36, None)], 5, 37, 1), Ok(vec![]));
    }
}
