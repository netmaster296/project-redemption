//! A handler is `(list handler, object, effect[, loading])`: the object and effect are
//! Options here, and a handler that would read through a null one is Left (the game would
//! crash) except where it checks.

use crate::game_effect::{DURATION_BITS, DURATION_INSTANT, INVALID, TYPE_VISUAL};
use crate::{Answer, Links, Need};

/// What a visual effect hands the client.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientVisual {
    /// The visual effect's row (integer 0, low 16 bits).
    pub visual: u16,
    /// The object it is applied to (OBJECT_INVALID for a scattered "miss").
    pub from: u32,
    /// Its target: object 0 of the effect, the effect's creator when that is invalid.
    pub target: u32,
    /// Object 1 of the effect.
    pub second: u32,
    /// Integer 1 (a byte).
    pub flag: u8,
    /// 1, or 2 for a scatter point above the object's height + 1.
    pub kind: u8,
    /// The scatter point's coordinates (0 unless integer 2 is 1).
    pub point: [f32; 3],
    /// The effect's duration, as the f32's bits.
    pub duration: u32,
}

impl Eq for ClientVisual {}

/// What the visual effects ask of the server beyond the effect list.
pub trait VisualWorld: Links {
    /// GetObjectID(i): the effect's object id `i` (0-3).
    fn effect_object(&self, e: Self::Effect, i: usize) -> u32;
    /// The object's type byte (+8): 5 a creature, 7, 9 a placeable, 10 a door.
    fn object_type_byte(&self, o: Self::Object) -> u8;
    /// CSWSObject::GetArea != 0.
    fn object_in_area(&self, o: Self::Object) -> Answer<bool>;
    /// visualeffects.2da's `Type_FD` for the visual, the row labelled by the number's decimal text
    /// (the game builds a CExoString from the integer with sprintf("%d")): None when the cell
    /// isn't found. Left without the table.
    fn visual_type(&self, visual: i32) -> Answer<Option<Vec<u8>>>;
    /// : the point a "miss" scatters to (it draws rand
    /// values), and the kind byte (1, or 2 when its height isn't the object's + 1). Left until
    /// modelled.
    fn miss_point(&mut self, creator: u32, o: Self::Object) -> Answer<([f32; 3], u8)>;
    /// The client sent the visual when the player's creature is within 252 m of the object
    /// a world without clients records or ignores it.
    fn send_client_visual(&mut self, o: Self::Object, visual: &ClientVisual) -> Answer<()>;
    /// : {visual id, target id, flag} added to the object's looping visual list.
    fn add_looping_visual(&mut self, o: Self::Object, visual: u16, target: u32, flag: u8) -> Answer<()>;
    /// : the last list entry with the visual id removed.
    fn remove_looping_visual(&mut self, o: Self::Object, visual: u16) -> Answer<()>;
    /// The object's virtual SetAnimation (slot 0x7c).
    fn play_animation(&mut self, o: Self::Object, animation: u16) -> Answer<()>;
}

/// The looping visual effects that are beams.
pub fn is_beam(visual: u16) -> bool {
    matches!(visual, 0x7f5 | 0x7f6 | 6000 | 0x7ea | 0x7eb | 0x7ec | 0x801 | 0x802 | 0x803 | 0x804 | 0x805 | 0xfc5 | 0x7ed | 0x80d | 0x811 | 0x812 | 0x814 | 0x815)
}

/// Type 40, : UpdateLinked, each link applied on its own (ApplyEffect(link
/// loading, 0)), SetLinked(0, 0); never kept.
pub fn apply_link<W: Links + ?Sized>(w: &mut W, o: Option<W::Object>, e: Option<W::Effect>, loading: u32) -> Answer<u32> {
    let e = e.need()?;
    w.update_linked(e)?;
    for i in 0..2 {
        if let Some(link) = w.take_link(e, i) {
            w.apply_effect_nested(o.need()?, link, loading, 0)?;
        }
    }
    w.clear_links(e);
    Ok(1)
}

/// Type 30, : a fire-and-forget visual (the 2DA says "F", or it is instant, or it
/// is a miss) is sent to the clients and not kept; a lasting one joins the object's looping
/// visual list and is kept (0).
pub fn apply_visual<W: VisualWorld + ?Sized>(w: &mut W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<u32> {
    let (Some(o), Some(e)) = (o, e) else { return Ok(1) };
    let creator = w.effect_creator(e);
    let object0 = w.effect_object(e, 0);
    let target = if object0 == INVALID { creator } else { object0 };
    let second = w.effect_object(e, 1);
    let visual = w.effect_integer(e, 0)?;
    let flag = w.effect_integer(e, 1)? as u8;
    let mode = w.effect_integer(e, 2)?;
    let duration = w.effect_duration(e);
    let mut from = w.object_id(o);
    let (mut point, mut kind) = ([0.0f32; 3], 1u8);
    if mode == 1 {
        from = INVALID;
        (point, kind) = w.miss_point(creator, o)?;
    }
    let fire_and_forget = w.visual_type(visual)?.as_deref() == Some(b"F");
    if fire_and_forget || w.effect_subtype(e) & DURATION_BITS == DURATION_INSTANT || mode == 1 {
        if !w.object_in_area(o)? {
            return Ok(1);
        }
        if is_beam(visual as u16) && w.object_by_id(target)?.is_none() {
            return Ok(1);
        }
        w.send_client_visual(o, &ClientVisual { visual: visual as u16, from, target, second, flag, kind, point, duration })?;
        return Ok(1);
    }
    w.add_looping_visual(o, visual as u16, target, flag)?;
    Ok(0)
}

/// Type 30's remove handler, : the looping visual leaves the list; taken off (1).
pub fn remove_visual<W: VisualWorld + ?Sized>(w: &mut W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<u32> {
    let (o, e) = (o.need()?, e.need()?);
    let visual = w.effect_integer(e, 0)?;
    w.remove_looping_visual(o, visual as u16)?;
    Ok(1)
}

/// Type 32, : on a creature, placeable, door or object of type 7, a visual made from a
/// copy of the beam (its id, subtype, creator and spell; object 0 and integers 0-2 copied) is
/// applied; the beam stays (0).
pub fn apply_beam<W: VisualWorld + ?Sized>(w: &mut W, o: Option<W::Object>, e: Option<W::Effect>, loading: u32) -> Answer<u32> {
    let (o, e) = (o.need()?, e.need()?);
    if !matches!(w.object_type_byte(o), 5 | 7 | 9 | 10) {
        return Ok(0);
    }
    let copy = w.copy_effect(e)?;
    w.set_effect_type(copy, TYPE_VISUAL);
    let object0 = w.effect_object(e, 0);
    w.set_effect_object(copy, 0, object0);
    for i in 0..3 {
        let value = w.effect_integer(e, i)?;
        w.set_effect_integer(copy, i, value);
    }
    w.apply_effect_nested(o, copy, loading, 0)?;
    Ok(0)
}

/// A visual effect of this row, made as the Force power handlers make theirs
/// (`CGameEffect(1)`, type 30, the duration type bits cleared) and applied to the object.
fn apply_new_visual<W: VisualWorld + ?Sized>(w: &mut W, o: W::Object, creator: u32, visual: i32, object0: Option<u32>, loading: u32, creator_first: bool) -> Answer<()> {
    let effect = w.new_effect_with_id()?;
    w.set_effect_type(effect, TYPE_VISUAL);
    let subtype = w.effect_subtype(effect) & !DURATION_BITS | DURATION_INSTANT;
    w.set_effect_subtype(effect, subtype);
    // 105 sets the creator first and the integer after, 106 the other way round: the writes
    // touch different fields, so the order only shows in a recording of the calls.
    if creator_first {
        w.set_effect_creator(effect, creator)?;
        w.set_effect_integer(effect, 0, visual);
    } else {
        w.set_effect_integer(effect, 0, visual);
        w.set_effect_creator(effect, creator)?;
    }
    if let Some(object0) = object0 {
        w.set_effect_object(effect, 0, object0);
    }
    w.apply_effect_nested(o, effect, loading, 0)
}

/// Type 105, : the resisted beam (0xfc5) from the object toward the effect's object 0
/// then the object's animation 0x27a1; never kept.
pub fn apply_force_resisted<W: VisualWorld + ?Sized>(w: &mut W, o: Option<W::Object>, e: Option<W::Effect>, loading: u32) -> Answer<u32> {
    let (o, e) = (o.need()?, e.need()?);
    let creator = w.object_id(o);
    let object0 = w.effect_object(e, 0);
    apply_new_visual(w, o, creator, 0xfc5, Some(object0), loading, true)?;
    w.play_animation(o, 0x27a1)?;
    Ok(1)
}

/// Type 106, : the fizzle visual (0xfc4) by the object; never kept.
pub fn apply_force_fizzle<W: VisualWorld + ?Sized>(w: &mut W, o: Option<W::Object>, loading: u32) -> Answer<u32> {
    let o = o.need()?;
    let creator = w.object_id(o);
    apply_new_visual(w, o, creator, 0xfc4, None, loading, false)?;
    Ok(1)
}

/// The handlers here by effect type: (type, apply). Their removals: 30's only.
pub const EXTRA_TYPES: [u16; 5] = [30, 32, 40, 105, 106];

/// OnEffectApplied's dispatch for a type handled here: None for any other (and for no effect).
pub fn on_apply<W: VisualWorld + ?Sized>(w: &mut W, o: Option<W::Object>, e: Option<W::Effect>, loading: u32) -> Option<Answer<u32>> {
    let kind = w.effect_type(e?);
    Some(match kind {
        30 => apply_visual(w, o, e),
        32 => apply_beam(w, o, e, loading),
        40 => apply_link(w, o, e, loading),
        105 => apply_force_resisted(w, o, e, loading),
        106 => apply_force_fizzle(w, o, loading),
        _ => return None,
    })
}

/// OnEffectRemoved's, for type 30.
pub fn on_remove<W: VisualWorld + ?Sized>(w: &mut W, o: Option<W::Object>, e: Option<W::Effect>) -> Option<Answer<u32>> {
    (w.effect_type(e?) == 30).then(|| remove_visual(w, o, e))
}

/// What (a "miss" visual's scatter) reads of the server.
pub trait MissScatter {
    /// CServerExoApp::GetGameObject and the object's AsSWSObject (dispatch table
    /// asked twice): its position; None when no object has the id or it is no CSWSObject.
    fn scatter_position(&mut self, id: u32) -> Answer<Option<[f32; 3]>>;
    /// The target's AsSWSCreature is not null; the engine then reads its appearance
    /// row's `creperspace` (C2DA::GetFLOATEntry on the rules' appearance.2da) into a spread it
    /// never uses.
    fn scatter_is_creature(&mut self, id: u32) -> Answer<bool>;
    /// MSVC's rand.
    fn scatter_rand(&mut self) -> i32;
}

/// The near branch's limit: within 10 m.
const SCATTER_NEAR: f64 = 100.0;
/// The near branch's second draw only beyond 5 m.
const SCATTER_FAR_PUSH: f64 = 25.0;

/// - either object missing (GetGameObject or AsSWSObject null): none
/// - else one (`rand % 2000 + 1`, the spread), then by the squared distance between them
/// (creator − target, `(x² + y²) + z²` stored as a float): at 100 or below (or NaN) the near
/// branch draws the side (`rand % 2`, compiled as `and 0x80000001`), a push only when the
/// squared distance again (target − creator, `z² + (y² + x²)`) is above 25, and the length
/// (`rand % 10`): 3 or 4 in all; farther, the side and the angle's offset: 3 in all.
pub fn miss_scatter<W: MissScatter + ?Sized>(w: &mut W, creator: u32, target: u32) -> Answer<[f32; 3]> {
    let Some(from) = w.scatter_position(creator)? else { return Ok([0.0; 3]) };
    let Some(to) = w.scatter_position(target)? else { return Ok([0.0; 3]) };
    // The creature's creperspace feeds only the unused scatter.
    let _ = w.scatter_is_creature(target)?;
    w.scatter_rand();
    let r = |x: f64| x as f32;
    let d: [f64; 3] = std::array::from_fn(|i| r(from[i] as f64 - to[i] as f64) as f64);
    let squared = r(d[0] * d[0] + d[1] * d[1] + d[2] * d[2]) as f64;
    // `fld 100; fcompp; test ah, 5; jp`: near unless 100 is below (a NaN is near).
    if SCATTER_NEAR.partial_cmp(&squared) != Some(std::cmp::Ordering::Less) {
        w.scatter_rand();
        let e: [f64; 3] = std::array::from_fn(|i| r(to[i] as f64 - from[i] as f64) as f64);
        let again = r(e[2] * e[2] + (e[1] * e[1] + e[0] * e[0])) as f64;
        if again > SCATTER_FAR_PUSH {
            w.scatter_rand();
        }
        w.scatter_rand();
    } else {
        w.scatter_rand();
        w.scatter_rand();
    }
    Ok([0.0; 3])
}

/// kind byte for a miss: 1 when the point's height equals the object's + 1
/// (stored as a float; `fucompp; test ah, 0x44; jnp`), else 2. The point returns
/// is (0, 0, 0), so it is 1 only for an object standing at -1.0.
pub fn miss_kind(point_z: f32, object_z: f32) -> u8 {
    let raised = (object_z as f64 + 1.0) as f32;
    if point_z == raised { 1 } else { 2 }
}

#[cfg(test)]
mod miss_tests {
    use super::*;

    /// Two positions, the target a creature or not, and a counting MSVC rand.
    struct Pair {
        at: Vec<(u32, [f32; 3])>,
        creature: bool,
        seed: u32,
        draws: u32,
    }

    impl MissScatter for Pair {
        fn scatter_position(&mut self, id: u32) -> Answer<Option<[f32; 3]>> {
            Ok(self.at.iter().find(|a| a.0 == id).map(|a| a.1))
        }
        fn scatter_is_creature(&mut self, _: u32) -> Answer<bool> {
            Ok(self.creature)
        }
        fn scatter_rand(&mut self) -> i32 {
            let (next, value) = crate::dice::rand_step(self.seed);
            self.seed = next;
            self.draws += 1;
            value
        }
    }

    fn draws(creator: [f32; 3], target: [f32; 3]) -> u32 {
        let mut p = Pair { at: vec![(1, creator), (2, target)], creature: true, seed: 1, draws: 0 };
        assert_eq!(miss_scatter(&mut p, 1, 2), Ok([0.0; 3]));
        p.draws
    }

    #[test]
    fn the_draws_follow_the_branch() {
        // Far (beyond 10 m): the spread, the side, the angle's offset.
        assert_eq!(draws([0.0; 3], [10.5, 0.0, 0.0]), 3);
        // Exactly 10 m is near; beyond 5 m it pushes: four.
        assert_eq!(draws([0.0; 3], [10.0, 0.0, 0.0]), 4);
        assert_eq!(draws([0.0; 3], [6.0, 0.0, 0.0]), 4);
        // Within 5 m (25 is not above 25): three.
        assert_eq!(draws([0.0; 3], [5.0, 0.0, 0.0]), 3);
        assert_eq!(draws([1.0, 1.0, 1.0], [1.0, 1.0, 1.0]), 3);
        // Missing objects: none.
        let mut p = Pair { at: vec![(1, [0.0; 3])], creature: false, seed: 1, draws: 0 };
        assert_eq!(miss_scatter(&mut p, 1, 2), Ok([0.0; 3]));
        assert_eq!(miss_scatter(&mut p, 2, 1), Ok([0.0; 3]));
        assert_eq!(p.draws, 0);
    }

    #[test]
    fn the_kind_is_one_only_at_minus_one() {
        assert_eq!(miss_kind(0.0, -1.0), 1);
        assert_eq!(miss_kind(0.0, 0.0), 2);
        assert_eq!(miss_kind(0.0, -1.000_000_1), 2);
    }
}
