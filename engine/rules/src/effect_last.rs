//! - type 4, resurrection: hit points from the effect's percentage of the maximum
//! the actions cleared, the AI state mask and commandable set, the ambient animation, the
//! client's 0x24/2 message and the temporary 57s removed
//! - type 73, blindness: immunity 7 for 0x10, plot; a miss chance (0x4b), a 69 (0x45)
//! and a visual (0x1e), each a copy of the effect (the copy constructor), and the vision byte
//! |= integer 0
//! - the removals of 15, 57 and 84:
//! the hit points they take, the blood visual of the creature's appearance (BLOODCOLR) and the death
//! effect (19) when that kills, or 84's next 84
//! - type 82, negative level: immunity 0x1d, an attack, a save and a skill decrease
//! copied from it, the most levelled class slot drained, a death when no level is left, and the
//! creator's temporary hit points (5 a level)

use crate::effect_state::{Copied, Plan, StateWorld, Step};
use crate::game_effect::{DURATION_BITS, DURATION_INSTANT, DURATION_TEMPORARY};
use crate::{Answer, CreatureEffectField, Need};

// --- the types and constants -------------------------------------------------------------------

pub const TYPE_RESURRECTION: u16 = 4;
pub const TYPE_DAMAGE_RESISTANCE: u16 = 2;
pub const TYPE_DAMAGE: u16 = 0x26;
pub const TYPE_57: u16 = 0x39;
pub const TYPE_69: u16 = 0x45;
pub const TYPE_BLINDNESS: u16 = 0x49;
pub const TYPE_MISS_CHANCE: u16 = 0x4b;
pub const TYPE_VISUAL: u16 = 0x1e;
pub const TYPE_TEMPORARY_HIT_POINTS: u16 = 0xf;
pub const TYPE_DEATH: u16 = 0x13;
pub const TYPE_84: u16 = 0x54;
pub const TYPE_ULTRAVISION: u16 = 0x47;
pub const TYPE_TRUE_SEEING: u16 = 0x48;
pub const TYPE_ATTACK_DECREASE: u16 = 0xb;
pub const TYPE_SAVE_DECREASE: u16 = 0x1b;
pub const TYPE_SKILL_DECREASE: u16 = 0x38;
pub const TYPE_NEGATIVE_LEVEL: u16 = 0x52;
pub const TYPE_115: u16 = 0x73;
pub const TYPE_116: u16 = 0x74;
pub const TYPE_117: u16 = 0x75;

pub const OBJECT_CREATURE: u8 = 5;
pub const OBJECT_TRIGGER: u8 = 7;
pub const OBJECT_PLACEABLE: u8 = 9;

pub const RESURRECT_PERCENT: i32 = 100;
pub const RESURRECT_AI_STATE: u32 = 0xffff;
/// The walk over the list from 0 stops past type 0x39 and removes the temporary 57s by id.
pub const RESURRECT_LAST_TYPE: u16 = 0x39;

/// Blindness: integer 0 is 0x10 (blind) or 8 (darkness's); 0x10 asks immunity 7 against the
/// creator (feedback 0x8b); 8 is refused while the vision byte has ultravision (2) or true seeing
/// (4). The three effects it makes: a miss chance of 50 (integer 1: 1 for darkness's), a 69 with
/// integer 0 = 4 and the visual 0x138a.
pub const BLIND: i32 = 0x10;
pub const BLIND_DARKNESS: i32 = 8;
pub const IMMUNITY_BLINDNESS: u8 = 7;
pub const FEEDBACK_IMMUNE_BLINDNESS: u16 = 0x8b;
pub const VISION_ULTRAVISION: u8 = 2;
pub const VISION_TRUE_SEEING: u8 = 4;
pub const BLIND_MISS_CHANCE: i32 = 0x32;
pub const BLIND_69: i32 = 4;
pub const BLIND_VISUAL: i32 = 0x138a;

/// 116: the damage resistance effects with integer 4 = 1 go; the walk starts from the stats'
/// damage resistance index and stops past type 2.
pub const T116_INTEGER: usize = 4;
/// 117: integer 0 picks the share of the current hit points (1: a quarter, 2: a third, 3: a
/// half); the damage effect has 0x16 integers, 0-14 at -1, the amount in 4 (damage type 4's
/// slot... the game's own layout) and 0xe, 0x10 = 0, 0x11 = (2: log10(4) x
/// 3.321928 + 0.5 rounded to even; the function leaves it in the global at too), 0x13 =
/// 1, 0x14 = 1, 0x15 = 0; applied with (loading 0, siblings 1).
pub const T117_INTEGERS: i32 = 0x16;
pub const T117_SLOT_OF_4: i32 = 2;
pub const T117_DAMAGE_TYPE: i32 = 4;

pub const BLOOD_COLUMN: &[u8] = b"BLOODCOLR";
pub const BLOOD_VISUALS: [(&[u8], i32); 3] = [(b"R", 0x9e), (b"G", 0x9f), (b"Y", 0xa0)];
/// 84's removal makes the next 84: temporary, 6.0 s.
pub const T84_NEXT_DURATION: u32 = 0x40c0_0000;
/// The creator 15's removal gives its death effect.
pub const NO_CREATOR: u32 = 0x7f00_0000;

/// Negative level: integer 0 above 100 isn't kept; immunity 0x1d against the creator (feedback 0x83);
/// the skill decrease's integer 0 (every skill); the creator's hit points per level drained.
pub const NEGATIVE_LEVEL_MOST: i32 = 100;
pub const IMMUNITY_NEGATIVE_LEVEL: u8 = 0x1d;
pub const FEEDBACK_IMMUNE_NEGATIVE_LEVEL: u16 = 0x83;
pub const ALL_SKILLS: i32 = 0xff;
pub const DRAIN_HIT_POINTS: i32 = 5;
/// The duration type the word at holds (permanent).
pub const DURATION_PERMANENT: u16 = 2;

/// Ultravision's 69 copy (integer 0 = 3); the inner walks stop at type 0x4c; darkness's blindness
/// is integer 0 = 8.
pub const ULTRAVISION_69: i32 = 3;
pub const WALK_LAST_TYPE: u16 = 0x4c;
/// The most steps a walk takes before it is declared stuck (Left). The game's walks can loop for
/// ever: a removal that keeps its effect; and the removals' (71's, 72's) re-applied blindness, whose
/// own apply (73) keeps a visual copy that lands before the blindness run, so the walk's next index
/// finds the blindness it just put back, again and again.
pub const WALK_STEPS: usize = 64;

/// The four walks of ultravision and true seeing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WalkKind {
    /// : from the stats' blindness index while the type is at most 0x49, each darkness
    /// blindness (integer 0 = 8) has every other effect of its id below type 0x4c removed
    /// (RemoveEffect), the inner index back to 0 and the outer to the (new) blindness index after
    /// each.
    Ultravision,
    /// : each blindness from the index: a CGameEffect(1) given CopyEffect(it, 0)
    /// RemoveEffect(it), ApplyEffect(the copy, 0, 0).
    UltravisionRemove,
    /// : as ultravision's, but the inner walk's RemoveEffect takes the effect at the
    /// *outer* index (`list[local_18]`) and goes on comparing the darkness blindness it read first
    /// (freed when that was it), the inner index never back to 0.
    TrueSeeing,
    /// : each blindness from the index: RemoveEffect(it) then ApplyEffect(it, 0, 0) on
    /// the same pointer (RemoveEffect freed it: the game applies freed memory).
    TrueSeeingRemove,
}

/// 115's removal: the spells whose global number is cleared.
pub const CONF_ACTIVE: [(i32, &str); 3] = [(0xb8, "000_Beast_Conf_Active"), (0xc8, "000_Human_Conf_Active"), (0x10d, "000_Droid_Conf_Active")];

/// The fields round 12 writes that no earlier round names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LastField {
    /// CSWSObject (DWORD): its faction is an effect's (115 sets 1, its removal 0).
    FactionOverride,
    /// CSWSPlaceable (through the virtual AsSWSPlaceable, slot 0x48): its faction.
    PlaceableFaction,
    /// CSWSTrigger (through the virtual at slot 0x40): its faction.
    TriggerFaction,
    /// CSWSCreature (DWORD): set by the resurrection.
    Raised,
}

impl LastField {
    /// The offset in the object (or in what the object's cast gives).
    pub fn offset(self) -> usize {
        match self {
            LastField::FactionOverride => 0x258,
            LastField::PlaceableFaction => 0x27c,
            LastField::TriggerFaction => 0x2f8,
            LastField::Raised => 0x1c0,
        }
    }
}

/// The game functions round 12 calls that leave no read the plan makes: carried out by the world
/// (the runtime calls them at their addresses; tsl-world records them for the simulation).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LastCall<C> {
    /// CFactionManager::GetFaction(faction)->AddMember(the object's id, 0).
    AddFactionMember { faction: i32, id: u32 },
    /// CSWSObject::ClearAllActions(1) on the handler's object (whatever it is).
    ClearObjectActions,
    /// on the global variable table: a global number set to 0.
    GlobalNumberZero(&'static str),
    /// on the server message: the bare 0x24/2 message, when the object has a
    /// client (GetClientObjectByObjectId).
    ResurrectMessage(u32),
    SlotGlobal(i32),
    /// Kept for the creature type parameter.
    #[doc(hidden)]
    Creature(C),
}

/// A new CGameEffect(1) set up and applied to the handler's object (ApplyEffect(it, loading,
/// siblings)): its duration type (subtype bits 0-2) when given, the type, SetCreator, the
/// integers' count (SetNumIntegers), the integers in order, the duration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewEffect {
    pub kind: u16,
    pub duration_type: Option<u16>,
    pub creator: Option<u32>,
    pub num_integers: Option<i32>,
    pub ints: Vec<(usize, i32)>,
    pub duration: Option<u32>,
    pub loading: u32,
    pub siblings: u32,
}

impl NewEffect {
    pub fn of(kind: u16, ints: &[(usize, i32)], loading: u32) -> NewEffect {
        NewEffect { kind, duration_type: None, creator: None, num_integers: None, ints: ints.to_vec(), duration: None, loading, siblings: 0 }
    }
}

/// One thing a round-12 handler does (`Step::Last`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LastStep<C> {
    New(NewEffect),
    Call(LastCall<C>),
    /// A field of the object (or its cast) written.
    Field(LastField, u32),
    HitPoints(i32),
    /// The creature's vision byte |= bits, read when the step runs.
    VisionOr(u8),
    /// 15's removal: the death effect made first (its id taken first), then the visual made and
    /// applied, then the death applied.
    DeathAfterVisual { visual: NewEffect, death: NewEffect },
    /// A new effect applied to another creature's object (negative level's creator).
    NewOn(C, NewEffect),
    /// One of ultravision's and true seeing's walks, run on the live list.
    Walk(WalkKind),
    /// A new effect queued via `EVENT_APPLY_EFFECT` (5) so removing a temporary/permanent effect
    /// fatally never frees itself recursively under `RemoveEffectById`.
    QueueNew(NewEffect),
}

fn plan<O, C>(ret: u32, o: Option<O>, c: Option<C>, steps: Vec<Step<C>>) -> Plan<O, C> {
    Plan { ret, object: o, creature: c, steps }
}

fn done<O, C>(ret: u32) -> Plan<O, C> {
    plan(ret, None, None, Vec::new())
}

fn last<C>(s: LastStep<C>) -> Step<C> {
    Step::Last(s)
}

/// The object's list as a plan sees it while its removals go: (effect, id).
pub struct Listed<E> {
    pub entries: Vec<(E, u64)>,
}

impl<E: Copy> Listed<E> {
    pub fn of<W: StateWorld<Effect = E> + ?Sized>(w: &W, o: W::Object) -> Answer<Listed<E>> {
        let entries = w.object_effects(o)?.into_iter().map(|x| (x, w.effect_id(x))).collect();
        Ok(Listed { entries })
    }
    /// RemoveEffectById(id): every listed effect with the id goes.
    pub fn remove_id(&mut self, id: u64) {
        self.entries.retain(|e| e.1 != id);
    }
}

/// Whether a creature is "down": a party member at 0 hit points or below.
fn down<W: StateWorld + ?Sized>(w: &W, c: W::Creature) -> Answer<bool> {
    Ok(w.party_member(c) != 0 && w.current_hit_points(c)? < 1)
}

/// CSWSCreature::GetDead for a creature whose GetCurrentHitPoints(0) would be `hp`: never
/// for a party member; else CSWSObject::GetDead: below -9 while (dying) is set
/// below 1 otherwise.
fn dead_at<W: StateWorld + ?Sized>(w: &W, c: W::Creature, hp: i16) -> bool {
    w.party_member(c) == 0 && if w.dying(c) != 0 { hp < -9 } else { hp < 1 }
}

/// "Down" with GetCurrentHitPoints(0) at `hp`.
fn down_at<W: StateWorld + ?Sized>(w: &W, c: W::Creature, hp: i16) -> bool {
    w.party_member(c) != 0 && hp < 1
}

fn set_hit_points_value<W: StateWorld + ?Sized>(w: &W, c: W::Creature, hp: i32) -> i32 {
    if w.min_one_hp(w.object_of(c)) != 0 && hp < 1 { 1 } else { hp }
}

fn total_hit_points(alone: i32, bonus: i32) -> i16 {
    alone.wrapping_add(bonus) as i16
}

/// The blood visual: a new instant visual (type 30) with BLOODCOLR's number, applied with (0, 0).
fn blood_visual<W: StateWorld + ?Sized>(w: &W, c: W::Creature) -> Answer<NewEffect> {
    let colour = w.blood_colour(c)?;
    let ints = BLOOD_VISUALS.iter().find(|b| colour.as_deref() == Some(b.0)).map(|b| vec![(0, b.1)]).unwrap_or_default();
    Ok(NewEffect { kind: TYPE_VISUAL, duration_type: Some(DURATION_INSTANT), creator: None, num_integers: None, ints, duration: None, loading: 0, siblings: 0 })
}

/// A death the removal applies takes the removed effect off again when its duration type is
/// neither equipped (3) nor innate (4) (the death handler's walk removes the rest by id): the outer
/// RemoveEffectById then goes on with a freed effect (UpdateAttributesOnEffect reads it, operator
/// delete frees it again). That run is the game's own (Left), never a model's.
fn death_frees_twice<W: StateWorld + ?Sized>(w: &W, e: Option<W::Effect>) -> bool {
    e.is_some_and(|e| !matches!(w.effect_subtype(e) & DURATION_BITS, 3 | 4))
}

/// A new instant death effect (19) from `creator`, applied with (0, 0).
fn death_effect(creator: u32, ints: &[(usize, i32)]) -> NewEffect {
    NewEffect { kind: TYPE_DEATH, duration_type: Some(DURATION_INSTANT), creator: Some(creator), num_integers: None, ints: ints.to_vec(), duration: None, loading: 0, siblings: 0 }
}

// --- the plans ---------------------------------------------------------------------------------

pub fn plan_temporary_hit_points_removal<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(done(1)) };
    let was_dead = w.dead(c)?;
    let was_down = down(w, c)?;
    let mut bonus = w.creature_effect_field(c, CreatureEffectField::BonusHitPoints) as i32;
    let mut steps = Vec::new();
    if let Some(e) = e {
        let left = (bonus as i16 as i32).wrapping_sub(w.effect_integer(e, 0)?);
        bonus = if left > 0 { left } else { 0 };
        steps.push(Step::Field(CreatureEffectField::BonusHitPoints, bonus as u32));
    }
    let hp = total_hit_points(w.current_hit_points_alone(c)? as i32, bonus);
    let kill = if !was_dead && dead_at(w, c, hp) { true } else { !was_down && down_at(w, c, hp) };
    if kill {
        let visual = blood_visual(w, c)?;
        let death = death_effect(NO_CREATOR, &[(1, 1)]);
        if death_frees_twice(w, e) {
            steps.push(last(LastStep::New(visual)));
            steps.push(last(LastStep::QueueNew(death)));
        } else {
            steps.push(last(LastStep::DeathAfterVisual { visual, death }));
        }
    }
    Ok(plan(1, Some(o), Some(c), steps))
}

pub fn plan_type57_removal<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let c = w.object_creature(o)?.need()?;
    let e = e.need()?;
    let mut steps = Vec::new();
    let mut alone = w.current_hit_points_alone(c)? as i32;
    if w.is_pc(w.creature_stats(c).need()?) != 0 {
        let up = f32::from_bits(w.effect_float(e, 0)) > 0.0;
        alone = set_hit_points_value(w, c, (alone as i16 as i32) + if up { 1 } else { -1 });
        steps.push(last(LastStep::HitPoints(alone)));
        if !up {
            steps.push(last(LastStep::New(blood_visual(w, c)?)));
        }
    }
    let hp = total_hit_points(alone, w.creature_effect_field(c, CreatureEffectField::BonusHitPoints) as i32);
    if dead_at(w, c, hp) || down_at(w, c, hp) {
        let death = death_effect(w.effect_creator(e), &[(0, 0), (1, 1)]);
        if death_frees_twice(w, Some(e)) {
            steps.push(last(LastStep::QueueNew(death)));
        } else {
            steps.push(last(LastStep::New(death)));
        }
    }
    Ok(plan(1, Some(o), Some(c), steps))
}

pub fn plan_type84_removal<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(done(1)) };
    let e = e.need()?;
    let was_dead = w.dead(c)?;
    let was_down = down(w, c)?;
    let alone = set_hit_points_value(w, c, w.current_hit_points_alone(c)? as i32 - 1);
    let mut steps = vec![last(LastStep::HitPoints(alone)), last(LastStep::New(blood_visual(w, c)?))];
    let hp = total_hit_points(alone, w.creature_effect_field(c, CreatureEffectField::BonusHitPoints) as i32);
    let creator = w.effect_creator(e);
    if !was_dead && dead_at(w, c, hp) || !was_down && down_at(w, c, hp) {
        let death = death_effect(creator, &[(0, 0), (1, 1)]);
        if death_frees_twice(w, Some(e)) {
            steps.push(last(LastStep::QueueNew(death)));
        } else {
            steps.push(last(LastStep::New(death)));
        }
    } else {
        let next = NewEffect { kind: TYPE_84, duration_type: Some(DURATION_TEMPORARY), creator: Some(creator), num_integers: None, ints: Vec::new(), duration: Some(T84_NEXT_DURATION), loading: 0, siblings: 0 };
        steps.push(last(LastStep::New(next)));
    }
    Ok(plan(1, Some(o), Some(c), steps))
}

pub fn plan_resurrection<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    if w.object_raiseable(o)? == 0 {
        return Ok(done(1));
    }
    let Some(c) = w.object_creature(o)? else { return Ok(done(1)) };
    let e = e.need()?;
    let mut steps = Vec::new();
    if w.current_hit_points(c)? < 1 {
        let percent = w.effect_integer(e, 0)?;
        let hp = if percent < 1 {
            1
        } else {
            let max = w.max_hit_points(c)? as i32;
            match max.wrapping_mul(percent) / RESURRECT_PERCENT {
                0 => 1,
                v => v,
            }
        };
        steps.push(last(LastStep::HitPoints(hp)));
    }
    steps.extend([
        Step::ClearAllActions,
        last(LastStep::Field(LastField::Raised, 1)),
        Step::Field(CreatureEffectField::AiState, RESURRECT_AI_STATE),
        Step::Commandable(1),
        Step::ResetAmbient,
        last(LastStep::Call(LastCall::ResurrectMessage(w.object_id(o)))),
    ]);
    let mut listed = Listed::of(w, o)?;
    let mut i = 0usize;
    while i < listed.entries.len() {
        let (x, id) = listed.entries[i];
        let kind = w.effect_type(x);
        if kind > RESURRECT_LAST_TYPE {
            break;
        }
        if kind == TYPE_57 && w.effect_subtype(x) & DURATION_BITS == DURATION_TEMPORARY {
            steps.push(Step::RemoveById(id));
            listed.remove_id(id);
        }
        i += 1;
    }
    Ok(plan(1, Some(o), Some(c), steps))
}

/// The refusal an immunity sends: feedback with the target's id to the effect's creator (a
/// creature; a copy of the message) and to the target.
fn refusal<C: Copy>(steps: &mut Vec<Step<C>>, target: C, target_id: u32, creator: Option<C>, message: u16) {
    if let Some(maker) = creator {
        steps.push(Step::Feedback { to: maker, message, about: target_id });
    }
    steps.push(Step::Feedback { to: target, message, about: target_id });
}

pub fn plan_blindness<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>, loading: u32) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(done(0)) };
    let e = e.need()?;
    let kind = w.effect_integer(e, 0)?;
    if kind != BLIND && kind != BLIND_DARKNESS {
        return Ok(plan(1, Some(o), Some(c), Vec::new()));
    }
    let creator = w.creature_by_id(w.effect_creator(e))?;
    if kind == BLIND {
        let s = w.creature_stats(c).need()?;
        if crate::stats::effect_immunity(w, s, IMMUNITY_BLINDNESS, creator)? {
            let mut steps = Vec::new();
            refusal(&mut steps, c, w.object_id(o), creator, FEEDBACK_IMMUNE_BLINDNESS);
            return Ok(plan(1, Some(o), Some(c), steps));
        }
    }
    if w.object_plot(o) != 0 {
        return Ok(plan(1, Some(o), Some(c), Vec::new()));
    }
    let vision = w.creature_effect_field(c, CreatureEffectField::Vision) as u8;
    let mut steps = Vec::new();
    if kind == BLIND || vision & VISION_ULTRAVISION == 0 && vision & VISION_TRUE_SEEING == 0 {
        // SetInteger(1) on the copies must find one.
        w.effect_integer(e, 1)?;
        steps.push(Step::Copy { copy: Copied::of(TYPE_MISS_CHANCE, &[(0, BLIND_MISS_CHANCE), (1, (kind == BLIND_DARKNESS) as i32)]), loading });
        steps.push(Step::Copy { copy: Copied::of(TYPE_69, &[(0, BLIND_69)]), loading });
        steps.push(Step::Copy { copy: Copied::of(TYPE_VISUAL, &[(0, BLIND_VISUAL)]), loading });
        // The byte as it stands after the three applies (their handlers don't write it), with
        // integer 0's low byte or'd in.
        steps.push(last(LastStep::VisionOr(kind as u8)));
    }
    Ok(plan(0, Some(o), Some(c), steps))
}

pub fn plan_ultravision<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>, loading: u32) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(done(0)) };
    let e = e.need()?;
    w.effect_integer(e, 0)?;
    w.creature_stats(c).need()?;
    let steps = vec![
        Step::Copy { copy: Copied::of(TYPE_69, &[(0, ULTRAVISION_69)]), loading },
        last(LastStep::VisionOr(VISION_ULTRAVISION)),
        last(LastStep::Walk(WalkKind::Ultravision)),
    ];
    Ok(plan(0, Some(o), Some(c), steps))
}

/// The vision byte a removal of 71 or 72 leaves before its walk: bit `clear` off, then bit 2 back
/// when another effect of `kind` (by pointer) is in the run from the stats' ultravision index
/// while the type is below `kind` + 1 (72's sets bit 2 too, not its own 4: the game's).
fn vision_kept<W: StateWorld + ?Sized>(w: &W, o: W::Object, c: W::Creature, e: Option<W::Effect>, clear: u8, kind: u16) -> Answer<u8> {
    let s = w.creature_stats(c).need()?;
    let mut vision = w.creature_effect_field(c, CreatureEffectField::Vision) as u8 & !clear;
    let effects = w.object_effects(o)?;
    let mut i = w.effect_start(s, TYPE_ULTRAVISION) as usize;
    while i < effects.len() && w.effect_type(effects[i]) <= kind {
        if w.effect_type(effects[i]) == kind && Some(effects[i]) != e {
            vision |= clear;
        }
        i += 1;
    }
    Ok(vision)
}

pub fn plan_ultravision_removal<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(done(1)) };
    let vision = vision_kept(w, o, c, e, VISION_ULTRAVISION, TYPE_ULTRAVISION)?;
    Ok(plan(1, Some(o), Some(c), vec![Step::Field(CreatureEffectField::Vision, vision as u32), last(LastStep::Walk(WalkKind::UltravisionRemove))]))
}

pub fn plan_true_seeing<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(done(0)) };
    w.creature_stats(c).need()?;
    Ok(plan(0, Some(o), Some(c), vec![last(LastStep::VisionOr(VISION_TRUE_SEEING)), last(LastStep::Walk(WalkKind::TrueSeeing))]))
}

pub fn plan_true_seeing_removal<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(done(1)) };
    let vision = vision_kept(w, o, c, e, VISION_TRUE_SEEING, TYPE_TRUE_SEEING)?;
    Ok(plan(1, Some(o), Some(c), vec![Step::Field(CreatureEffectField::Vision, vision as u32), last(LastStep::Walk(WalkKind::TrueSeeingRemove))]))
}

/// The blindness index as the walks read it, after each change (UpdateEffectPtrs
/// keeps it; a run gone leaves it stale).
fn blind_start<W: StateWorld + ?Sized>(w: &W, c: W::Creature) -> Answer<usize> {
    Ok(w.effect_start(w.creature_stats(c).need()?, TYPE_BLINDNESS) as usize)
}

/// A single-pass walk over darkness blindness effects: when gaining Ultravision or True Seeing,
/// removes only the companion miss-chance/visual effects sharing each darkness blindness effect's
/// id; when losing them (and neither vision flag remains), re-applies each darkness blindness
/// effect once from a pre-mutation snapshot without re-entering itself.
pub fn perform_walk<W: StateWorld + ?Sized>(w: &mut W, o: W::Object, c: W::Creature, kind: WalkKind) -> Answer<()> {
    let start = blind_start(w, c)?;
    let snapshot = w.object_effects(o)?;
    let mut darkness_blinds = Vec::new();
    for &x in snapshot.iter().skip(start) {
        let k = w.effect_type(x);
        if k > TYPE_BLINDNESS {
            break;
        }
        if k == TYPE_BLINDNESS && w.effect_integer(x, 0)? == BLIND_DARKNESS {
            darkness_blinds.push((x, w.effect_id(x)));
        }
    }
    match kind {
        WalkKind::Ultravision | WalkKind::TrueSeeing => {
            for (blind, id) in darkness_blinds {
                let companions: Vec<W::Effect> = w
                    .object_effects(o)?
                    .into_iter()
                    .take_while(|&y| w.effect_type(y) < WALK_LAST_TYPE)
                    .filter(|&y| w.effect_id(y) == id && y != blind)
                    .collect();
                for y in companions {
                    w.remove_effect_nested(o, y)?;
                }
            }
        }
        WalkKind::UltravisionRemove | WalkKind::TrueSeeingRemove => {
            let vision = w.creature_effect_field(c, CreatureEffectField::Vision) as u8;
            if vision & (VISION_ULTRAVISION | VISION_TRUE_SEEING) != 0 {
                return Ok(());
            }
            for (x, _) in darkness_blinds {
                let copy = w.new_effect_with_id()?;
                w.copy_effect_into(copy, x)?;
                w.remove_effect_nested(o, x)?;
                w.apply_effect_nested(o, copy, 0, 0)?;
            }
        }
    }
    Ok(())
}

pub fn plan_negative_level<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>, loading: u32) -> Answer<Plan<W::Object, W::Creature>> {
    let e = e.need()?;
    let amount = w.effect_integer(e, 0)?;
    if amount > NEGATIVE_LEVEL_MOST {
        return Ok(done(1));
    }
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(done(0)) };
    let creator = w.creature_by_id(w.effect_creator(e))?;
    let s = w.creature_stats(c).need()?;
    if crate::stats::effect_immunity(w, s, IMMUNITY_NEGATIVE_LEVEL, creator)? {
        let mut steps = Vec::new();
        refusal(&mut steps, c, w.object_id(o), creator, FEEDBACK_IMMUNE_NEGATIVE_LEVEL);
        return Ok(plan(1, Some(o), Some(c), steps));
    }
    let any = w.race_count()? as i32;
    // The copies' SetInteger(3) and the effect's own SetInteger(1) must find theirs.
    w.effect_integer(e, 3)?;
    let mut steps = vec![
        Step::Copy { copy: Copied::of(TYPE_ATTACK_DECREASE, &[(0, amount), (1, 0), (2, any)]), loading },
        Step::Copy { copy: Copied::of(TYPE_SAVE_DECREASE, &[(0, amount), (1, 0), (3, any)]), loading },
        Step::Copy { copy: Copied::of(TYPE_SKILL_DECREASE, &[(0, ALL_SKILLS), (1, amount), (2, any)]), loading },
    ];
    let (mut slot, mut most) = (0u8, 0u8);
    for i in 0..w.class_count(s) {
        let level = crate::stats::class_level(w, s, i, false);
        if level > most {
            slot = i;
            most = level;
        }
    }
    if most != 0 {
        let drained = (crate::stats::class_drained_levels(w, s, slot) as i32).wrapping_add(amount) as u8;
        steps.push(Step::Drained { slot, value: drained });
        steps.push(Step::OwnInt(1, slot as i32));
        if crate::stats::level_with(w, s, true, Some((slot, drained)))? == 0 {
            let death = NewEffect { kind: TYPE_DEATH, duration_type: Some(DURATION_INSTANT), creator: Some(w.effect_creator(e)), num_integers: None, ints: vec![(0, 1), (1, 1)], duration: None, loading, siblings: 0 };
            steps.push(last(LastStep::New(death)));
        }
    }
    if let Some(maker) = creator {
        let hp = NewEffect { kind: TYPE_TEMPORARY_HIT_POINTS, duration_type: Some(DURATION_PERMANENT), creator: None, num_integers: None, ints: vec![(0, amount.wrapping_mul(DRAIN_HIT_POINTS))], duration: None, loading, siblings: 0 };
        steps.push(last(LastStep::NewOn(maker, hp)));
    }
    Ok(plan(0, Some(o), Some(c), steps))
}

pub fn plan_type116<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let mut listed = Listed::of(w, o)?;
    if listed.entries.is_empty() {
        return Ok(done(1));
    }
    let c = w.object_creature(o)?;
    let start = match c {
        Some(c) => w.effect_start(w.creature_stats(c).need()?, TYPE_DAMAGE_RESISTANCE) as usize,
        None => 0,
    };
    let mut steps = Vec::new();
    let mut i = start;
    while i < listed.entries.len() {
        let (x, id) = listed.entries[i];
        let kind = w.effect_type(x);
        if kind > TYPE_DAMAGE_RESISTANCE {
            break;
        }
        if kind == TYPE_DAMAGE_RESISTANCE && w.effect_integer(x, T116_INTEGER)? == 1 {
            steps.push(Step::RemoveById(id));
            listed.remove_id(id);
        }
        i += 1;
    }
    Ok(plan(1, Some(o), c, steps))
}

pub fn plan_type117<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    let Some(o) = o else { return Ok(done(1)) };
    let Some(c) = w.object_creature(o)? else { return Ok(done(1)) };
    let e = e.need()?;
    let share = match w.effect_integer(e, 0)? {
        1 => w.current_hit_points(c)? as i32 / 4,
        2 => w.current_hit_points(c)? as i32 / 3,
        3 => w.current_hit_points(c)? as i32 / 2,
        _ => 0,
    };
    if share <= 0 {
        return Ok(plan(1, Some(o), Some(c), Vec::new()));
    }
    let mut ints: Vec<(usize, i32)> = (0..15).map(|i| (i, -1)).collect();
    ints.extend([(4, share), (0xe, share), (0x10, 0), (0x11, T117_SLOT_OF_4), (0x13, 1), (0x14, 1), (0x15, 0)]);
    let made = NewEffect {
        kind: TYPE_DAMAGE,
        duration_type: Some(DURATION_INSTANT),
        creator: Some(w.effect_creator(e)),
        num_integers: Some(T117_INTEGERS),
        ints,
        duration: None,
        loading: 0,
        siblings: 1,
    };
    Ok(plan(1, Some(o), Some(c), vec![last(LastStep::Call(LastCall::SlotGlobal(T117_SLOT_OF_4))), last(LastStep::New(made))]))
}

/// The faction move 115 and its removal end with: a placeable's or a trigger's
/// faction field, or anything else's CSWSFaction::AddMember, ClearAllActions(1) and, for a
/// creature neither dead nor down, its visible list rebuilt.
fn faction_move<W: StateWorld + ?Sized>(w: &W, o: W::Object, faction: i32, steps: &mut Vec<Step<W::Creature>>) -> Answer<()> {
    match w.object_type_byte(o) {
        OBJECT_PLACEABLE => steps.push(last(LastStep::Field(LastField::PlaceableFaction, faction as u32))),
        OBJECT_TRIGGER => steps.push(last(LastStep::Field(LastField::TriggerFaction, faction as u32))),
        _ => {
            steps.push(last(LastStep::Call(LastCall::AddFactionMember { faction, id: w.object_id(o) })));
            steps.push(last(LastStep::Call(LastCall::ClearObjectActions)));
            if let Some(c) = w.object_creature(o)? {
                let down = down(w, c)?;
                if !w.dead(c)? && !down {
                    steps.push(Step::RefreshVisibleList);
                }
            }
        }
    }
    Ok(())
}

pub fn plan_type115<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>, loading: u32) -> Answer<Plan<W::Object, W::Creature>> {
    let Some(o) = o else { return Ok(done(1)) };
    let c = w.object_creature(o)?;
    if loading != 0 {
        return Ok(plan(0, Some(o), c, Vec::new()));
    }
    let e = e.need()?;
    // GetFactionOfObject writes nothing for an object without one: the game then stores its
    // stack's leftovers (Left).
    let faction = w.faction_of_object(w.object_id(o))?.need()?;
    w.effect_integer(e, 1)?;
    let mut steps = vec![Step::OwnInt(1, faction)];
    let wanted = w.effect_integer(e, 0)?;
    if !w.faction_manager_present()? || !w.is_npc_faction(wanted)? {
        return Ok(plan(1, Some(o), c, steps));
    }
    if let Some(c) = c
        && w.is_pc(w.creature_stats(c).need()?) != 0
    {
        return Ok(plan(1, Some(o), Some(c), steps));
    }
    steps.push(last(LastStep::Field(LastField::FactionOverride, 1)));
    faction_move(w, o, wanted, &mut steps)?;
    Ok(plan(0, Some(o), c, steps))
}

pub fn plan_type115_removal<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let e = e.need()?;
    let c = w.object_creature(o)?;
    let mut steps = Vec::new();
    if let Some(&(_, name)) = CONF_ACTIVE.iter().find(|s| s.0 == w.effect_spell(e)) {
        steps.push(last(LastStep::Call(LastCall::GlobalNumberZero(name))));
    }
    if !w.faction_manager_present()? {
        return Ok(plan(1, Some(o), c, steps));
    }
    steps.push(last(LastStep::Field(LastField::FactionOverride, 0)));
    let faction = w.effect_integer(e, 1)?;
    faction_move(w, o, faction, &mut steps)?;
    Ok(plan(1, Some(o), c, steps))
}

// --- performing what round 12 adds -------------------------------------------------------------

/// A new effect as `NewEffect` says, applied to the object.
fn apply_new<W: StateWorld + ?Sized>(w: &mut W, o: W::Object, made: &NewEffect) -> Answer<()> {
    let x = w.new_effect_with_id()?;
    setup_new(w, x, made)?;
    w.apply_effect_nested(o, x, made.loading, made.siblings)
}

/// A new effect's fields as `NewEffect` says.
fn setup_new<W: StateWorld + ?Sized>(w: &mut W, x: W::Effect, made: &NewEffect) -> Answer<()> {
    if let Some(d) = made.duration_type {
        let subtype = w.effect_subtype(x) & !DURATION_BITS | d;
        w.set_effect_subtype(x, subtype);
    }
    w.set_effect_type(x, made.kind);
    if let Some(id) = made.creator {
        w.set_effect_creator(x, id)?;
    }
    if let Some(n) = made.num_integers {
        w.set_effect_num_integers(x, n)?;
    }
    for &(i, v) in &made.ints {
        w.set_effect_integer(x, i, v);
    }
    if let Some(bits) = made.duration {
        w.set_effect_duration(x, bits);
    }
    Ok(())
}

/// One round-12 step on the handler's object (and its creature, where it is one).
pub fn perform_last<W: StateWorld + ?Sized>(w: &mut W, o: W::Object, c: Option<W::Creature>, _e: Option<W::Effect>, step: &LastStep<W::Creature>) -> Answer<()> {
    match step {
        LastStep::New(made) => apply_new(w, o, made),
        LastStep::Call(call) => w.last_call(o, call.clone()),
        LastStep::Field(field, value) => w.set_last_field(o, *field, *value),
        LastStep::HitPoints(hp) => {
            let c = c.need()?;
            let o = w.object_of(c);
            let value = if w.min_one_hp(o) != 0 && *hp < 1 { 1 } else { *hp };
            w.set_current_hit_points_field(o, value);
            Ok(())
        }
        LastStep::DeathAfterVisual { visual, death } => {
            let d = w.new_effect_with_id()?;
            let v = w.new_effect_with_id()?;
            setup_new(w, v, visual)?;
            w.apply_effect_nested(o, v, visual.loading, visual.siblings)?;
            setup_new(w, d, death)?;
            w.apply_effect_nested(o, d, death.loading, death.siblings)
        }
        LastStep::Walk(kind) => perform_walk(w, o, c.need()?, *kind),
        LastStep::NewOn(maker, made) => {
            let target = w.object_of(*maker);
            apply_new(w, target, made)
        }
        LastStep::VisionOr(bits) => {
            let c = c.need()?;
            let now = w.creature_effect_field(c, CreatureEffectField::Vision) as u8;
            w.set_creature_effect_field(c, CreatureEffectField::Vision, (now | bits) as u32);
            Ok(())
        }
        LastStep::QueueNew(made) => {
            let x = w.new_effect_with_id()?;
            setup_new(w, x, made)?;
            let creator = made.creator.unwrap_or(NO_CREATOR);
            w.queue_effect_event(creator, w.object_id(o), crate::payloads::EVENT_APPLY_EFFECT, x)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effect_state::Handler;

    #[test]
    fn round_12_is_the_tables_entries() {
        let (apply, remove) = crate::effect_small::handler_tables();
        for h in Handler::ALL.into_iter().filter(|h| h.round12()) {
            let (types, is_apply) = h.types();
            for &k in types {
                let table = if is_apply { apply } else { remove };
                assert_eq!(table[k as usize], h.address(), "{h:?} type {k}");
            }
        }
        // 116 and 117 have no removal; 115's is its own.
        assert_eq!(remove[TYPE_116 as usize], 0);
        assert_eq!(remove[TYPE_117 as usize], 0);
        assert_eq!(remove[TYPE_RESURRECTION as usize], 0);
    }

    #[test]
    fn the_shares_truncate_towards_zero() {
        for hp in [-7i32, -1, 0, 1, 5, 7, 100] {
            assert_eq!(hp / 4, if hp < 0 { -((-hp) >> 2) } else { hp >> 2 });
            assert_eq!(hp / 2, (hp - (hp >> 31)) >> 1);
        }
    }
}
