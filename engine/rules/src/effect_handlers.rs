//! The game passes null pointers now and then: the object and effect are Options here, and a
//! handler that would read through a null one is Left (the game would crash).

use crate::{AcPart, Answer, CreatureEffectField as Field, Effects, Need, StatsEffectField};

/// The apply handlers here (by the game function they are).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Apply {
    /// return_zero_0xc: types 2, 12, 50, 61, 65, 78, 110, 112-114.
    Nothing,
    /// : 22, 43, 66, 92-94, 97, 99.
    Cast,
    AttackIncrease,
    AttackDecrease,
    DamageIncrease,
    DamageDecrease,
    TemporaryHitPoints,
    AiState,
    EnemyAttackBonus,
    ArcaneSpellFailure,
    SavingThrowIncrease,
    SavingThrowDecrease,
    MovementSpeedIncrease,
    MovementSpeedDecrease,
    AbilityIncrease,
    AbilityDecrease,
    AcIncrease,
    AcDecrease,
    Apply58,
    Apply59,
    Race,
    SeeInvisible,
    /// 75, 76.
    Chance,
    /// 77, 88.
    NotPc,
    ForceBonus,
    Apply98,
    AssuredHit,
    AssuredDeflection,
    DamageImmunityIncrease,
    DamageImmunityDecrease,
    SkillIncrease,
    SkillDecrease,
    /// 90.
    ForcePointLoss,
    DamageForcePoints,
    Apply111,
}

/// The remove handlers here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Remove {
    /// (return 1).
    Nothing,
    /// : 43, 66, 92-94, 97, 99.
    Cast,
    /// : 10, 11, 13, 14, 26, 27.
    CombatModifier,
    Disease,
    AiState,
    EnemyAttackBonus,
    ArcaneSpellFailure,
    /// 28, 29.
    MovementSpeed,
    AbilityIncrease,
    AbilityDecrease,
    HasteInternal,
    SlowInternal,
    Silence,
    AcIncrease,
    AcDecrease,
    Remove53,
    Remove58,
    Remove59,
    SeeInvisible,
    ForceBonus,
    Remove98,
    LightsaberThrow,
    AssuredHit,
    AssuredDeflection,
    DamageImmunityIncrease,
    DamageImmunityDecrease,
    Poison,
    Remove111,
}

/// The handlers here by effect type (apply, remove), as CSWSEffectListHandler's constructor
/// fills its tables; the other types' handlers are the game's.
pub const HANDLERS: &[(u16, Option<Apply>, Option<Remove>)] = &[
    (2, Some(Apply::Nothing), None),
    (5, None, Some(Remove::Disease)),
    (10, Some(Apply::AttackIncrease), Some(Remove::CombatModifier)),
    (11, Some(Apply::AttackDecrease), Some(Remove::CombatModifier)),
    (12, Some(Apply::Nothing), None),
    (13, Some(Apply::DamageIncrease), Some(Remove::CombatModifier)),
    (14, Some(Apply::DamageDecrease), Some(Remove::CombatModifier)),
    (15, Some(Apply::TemporaryHitPoints), None),
    (16, Some(Apply::DamageImmunityIncrease), Some(Remove::DamageImmunityIncrease)),
    (17, Some(Apply::DamageImmunityDecrease), Some(Remove::DamageImmunityDecrease)),
    (22, Some(Apply::Cast), Some(Remove::Nothing)),
    (23, Some(Apply::AiState), Some(Remove::AiState)),
    (24, Some(Apply::EnemyAttackBonus), Some(Remove::EnemyAttackBonus)),
    (25, Some(Apply::ArcaneSpellFailure), Some(Remove::ArcaneSpellFailure)),
    (26, Some(Apply::SavingThrowIncrease), Some(Remove::CombatModifier)),
    (27, Some(Apply::SavingThrowDecrease), Some(Remove::CombatModifier)),
    (28, Some(Apply::MovementSpeedIncrease), Some(Remove::MovementSpeed)),
    (29, Some(Apply::MovementSpeedDecrease), Some(Remove::MovementSpeed)),
    (32, None, Some(Remove::Nothing)),
    (35, None, Some(Remove::Poison)),
    (36, Some(Apply::AbilityIncrease), Some(Remove::AbilityIncrease)),
    (37, Some(Apply::AbilityDecrease), Some(Remove::AbilityDecrease)),
    (41, None, Some(Remove::HasteInternal)),
    (42, None, Some(Remove::SlowInternal)),
    (43, Some(Apply::Cast), Some(Remove::Cast)),
    (45, None, Some(Remove::Nothing)),
    (46, None, Some(Remove::Silence)),
    (48, Some(Apply::AcIncrease), Some(Remove::AcIncrease)),
    (49, Some(Apply::AcDecrease), Some(Remove::AcDecrease)),
    (50, Some(Apply::Nothing), Some(Remove::Nothing)),
    (53, None, Some(Remove::Remove53)),
    (54, None, Some(Remove::Nothing)),
    (55, Some(Apply::SkillIncrease), Some(Remove::Nothing)),
    (56, Some(Apply::SkillDecrease), Some(Remove::Nothing)),
    (58, Some(Apply::Apply58), Some(Remove::Remove58)),
    (59, Some(Apply::Apply59), Some(Remove::Remove59)),
    (61, Some(Apply::Nothing), Some(Remove::Nothing)),
    (65, Some(Apply::Nothing), Some(Remove::Nothing)),
    (66, Some(Apply::Cast), Some(Remove::Cast)),
    (68, Some(Apply::Race), Some(Remove::Nothing)),
    (69, None, Some(Remove::Nothing)),
    (70, Some(Apply::SeeInvisible), Some(Remove::SeeInvisible)),
    (74, None, Some(Remove::Nothing)),
    (75, Some(Apply::Chance), Some(Remove::Nothing)),
    (76, Some(Apply::Chance), Some(Remove::Nothing)),
    (77, Some(Apply::NotPc), Some(Remove::Nothing)),
    (78, Some(Apply::Nothing), Some(Remove::Nothing)),
    (87, None, Some(Remove::Nothing)),
    (88, Some(Apply::NotPc), Some(Remove::Nothing)),
    (90, Some(Apply::ForcePointLoss), None),
    (91, Some(Apply::ForceBonus), Some(Remove::ForceBonus)),
    (92, Some(Apply::Cast), Some(Remove::Cast)),
    (93, Some(Apply::Cast), Some(Remove::Cast)),
    (94, Some(Apply::Cast), Some(Remove::Cast)),
    (95, Some(Apply::DamageForcePoints), None),
    (97, Some(Apply::Cast), Some(Remove::Cast)),
    (98, Some(Apply::Apply98), Some(Remove::Remove98)),
    (99, Some(Apply::Cast), Some(Remove::Cast)),
    (100, None, Some(Remove::LightsaberThrow)),
    (101, Some(Apply::AssuredHit), Some(Remove::AssuredHit)),
    (102, None, Some(Remove::Nothing)),
    (103, None, Some(Remove::Nothing)),
    (104, Some(Apply::AssuredDeflection), Some(Remove::AssuredDeflection)),
    (107, None, Some(Remove::Nothing)),
    (108, None, Some(Remove::Nothing)),
    (109, None, Some(Remove::Nothing)),
    (110, Some(Apply::Nothing), Some(Remove::Nothing)),
    (111, Some(Apply::Apply111), Some(Remove::Remove111)),
    (112, Some(Apply::Nothing), Some(Remove::Nothing)),
    (113, Some(Apply::Nothing), Some(Remove::Nothing)),
    (114, Some(Apply::Nothing), Some(Remove::Nothing)),
];

/// The handlers here for an effect type (apply, remove).
pub fn handlers_for(kind: u16) -> (Option<Apply>, Option<Remove>) {
    HANDLERS.iter().find(|t| t.0 == kind).map_or((None, None), |t| (t.1, t.2))
}

/// The dispatchers' table size: types 1-0x75 apply, 0-0x75 remove.
pub const HANDLER_TYPES: u16 = 0x76;

/// The types CSWSEffectListHandler's constructor gives no apply handler, and no
/// remove handler: the dispatcher answers 1 for them (not kept; taken off).
pub const NO_APPLY_HANDLER: [u16; 1] = [85];
pub const NO_REMOVE_HANDLER: [u16; 23] = [0, 2, 4, 7, 12, 19, 21, 38, 39, 40, 51, 52, 80, 81, 85, 86, 90, 95, 96, 105, 106, 116, 117];

/// The dispatch's answer for a type whose handler isn't here: 1 where the game's table has none
/// (or the type is out of its range); None where the game's own handler would run.
pub fn answer_without_handler(kind: u16, apply: bool) -> Option<u32> {
    let none = if apply { kind == 0 || NO_APPLY_HANDLER.contains(&kind) } else { NO_REMOVE_HANDLER.contains(&kind) };
    (kind >= HANDLER_TYPES || none).then_some(1)
}

impl Apply {
    /// The handler on (object, effect, loading game).
    pub fn run<W: Effects + ?Sized>(self, w: &mut W, o: Option<W::Object>, e: Option<W::Effect>, loading: u32) -> Answer<u32> {
        let h = Ctx { o, e, loading };
        match self {
            Apply::Nothing => Ok(0),
            Apply::Cast => {
                h.creature(w)?;
                Ok(0)
            }
            Apply::AttackIncrease | Apply::SavingThrowIncrease => attack_increase(w, &h),
            Apply::AttackDecrease => attack_decrease(w, &h),
            Apply::DamageIncrease => creature_field(w, &h, Field::CombatDirty, 1, 0),
            Apply::DamageDecrease => damage_decrease(w, &h),
            Apply::TemporaryHitPoints => temporary_hit_points(w, &h),
            Apply::AiState => ai_state(w, &h),
            Apply::EnemyAttackBonus => enemy_attack(w, &h),
            Apply::ArcaneSpellFailure => spell_failure(w, &h),
            Apply::SavingThrowDecrease => save_decrease(w, &h),
            Apply::MovementSpeedIncrease => movement_increase(w, &h),
            Apply::MovementSpeedDecrease => movement_decrease(w, &h),
            Apply::AbilityIncrease => ability_increase(w, &h),
            Apply::AbilityDecrease => ability_decrease(w, &h),
            Apply::AcIncrease => ac_increase(w, &h),
            Apply::AcDecrease => ac_decrease(w, &h),
            Apply::Apply58 => apply_58(w, &h),
            Apply::Apply59 => apply_59(w, &h),
            Apply::Race => race(w, &h),
            Apply::SeeInvisible => see_invisible(w, &h),
            Apply::Chance => {
                let v = h.int(w, 0)?;
                Ok(!(1..=100).contains(&v) as u32)
            }
            Apply::NotPc => not_pc(w, &h),
            Apply::ForceBonus => force_bonus(w, &h, 1, 0),
            Apply::Apply98 => creature_field(w, &h, Field::Flag98, 1, 0),
            Apply::AssuredHit => assured_hit(w, &h),
            Apply::AssuredDeflection => assured_deflection(w, &h),
            Apply::DamageImmunityIncrease => damage_immunity_increase(w, &h),
            Apply::DamageImmunityDecrease => damage_immunity_decrease(w, &h),
            Apply::SkillIncrease => skill_increase(w, &h),
            Apply::SkillDecrease => skill_decrease(w, &h),
            Apply::ForcePointLoss => force_point_loss(w, &h),
            Apply::DamageForcePoints => damage_force_points(w, &h),
            Apply::Apply111 => apply_111(w, &h),
        }
    }
}

impl Remove {
    /// The handler on (object, effect).
    pub fn run<W: Effects + ?Sized>(self, w: &mut W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<u32> {
        let h = Ctx { o, e, loading: 0 };
        match self {
            Remove::Nothing => Ok(1),
            Remove::Cast => {
                h.creature(w)?;
                Ok(1)
            }
            Remove::CombatModifier | Remove::ArcaneSpellFailure => creature_field(w, &h, Field::CombatDirty, 1, 1),
            Remove::Disease => checked_creature_field(w, &h, &[Field::Diseased], 0, 1),
            Remove::AiState => remove_ai_state(w, &h),
            Remove::EnemyAttackBonus => remove_enemy_attack(w, &h),
            Remove::MovementSpeed => remove_movement(w, &h),
            Remove::AbilityIncrease | Remove::AbilityDecrease => {
                if h.creature(w)?.is_some() && h.e.is_none() {
                    return Err(crate::Left);
                }
                Ok(1)
            }
            Remove::HasteInternal => creature_field(w, &h, Field::Hasted, 0, 1),
            Remove::SlowInternal => creature_field(w, &h, Field::Slowed, 0, 1),
            Remove::Silence => creature_field(w, &h, Field::Silenced, 0, 1),
            Remove::AcIncrease => remove_ac_increase(w, &h),
            Remove::AcDecrease => remove_ac_decrease(w, &h),
            Remove::Remove53 => creature_field(w, &h, Field::Flag53, 0, 1),
            Remove::Remove58 => remove_58(w, &h),
            Remove::Remove59 => remove_59(w, &h),
            Remove::SeeInvisible => remove_see_invisible(w, &h),
            Remove::ForceBonus => force_bonus(w, &h, -1, 1),
            Remove::Remove98 => creature_field(w, &h, Field::Flag98, 0, 1),
            Remove::LightsaberThrow => creature_field(w, &h, Field::LightsaberThrow, 0, 1),
            Remove::AssuredHit => checked_creature_field(w, &h, &[Field::AssuredHit], 0, 1),
            Remove::AssuredDeflection => checked_creature_field(w, &h, &[Field::AssuredDeflection, Field::DeflectionHasAmount], 0, 1),
            Remove::DamageImmunityIncrease => remove_damage_immunity(w, &h, true),
            Remove::DamageImmunityDecrease => remove_damage_immunity(w, &h, false),
            Remove::Poison => remove_poison(w, &h),
            Remove::Remove111 => remove_111(w, &h),
        }
    }
}

/// OnEffectApplied's dispatch for an effect whose handler is here: None for a type
/// whose handler is the game's (or none), and for no effect (the game reads its type).
pub fn on_apply<W: Effects + ?Sized>(w: &mut W, o: Option<W::Object>, e: Option<W::Effect>, loading: u32) -> Option<Answer<u32>> {
    let kind = w.effect_type(e?);
    let (apply, _) = handlers_for(kind);
    Some(apply?.run(w, o, e, loading))
}

/// OnEffectRemoved's, likewise.
pub fn on_remove<W: Effects + ?Sized>(w: &mut W, o: Option<W::Object>, e: Option<W::Effect>) -> Option<Answer<u32>> {
    let kind = w.effect_type(e?);
    let (_, remove) = handlers_for(kind);
    Some(remove?.run(w, o, e))
}

// --- what they share ----------------------------------------------------------------------------

/// A handler's arguments.
struct Ctx<O, E> {
    o: Option<O>,
    e: Option<E>,
    loading: u32,
}

impl<O: Copy, E: Copy> Ctx<O, E> {
    /// The object's AsSWSCreature (None: not a creature); Left for no object or a class the
    /// adapter doesn't know.
    fn creature<W: Effects<Object = O, Effect = E> + ?Sized>(&self, w: &W) -> Answer<Option<W::Creature>> {
        w.object_creature(self.o.need()?)
    }

    /// The effect's integer `i` (Left: no effect, or past its integers).
    fn int<W: Effects<Object = O, Effect = E> + ?Sized>(&self, w: &W, i: usize) -> Answer<i32> {
        w.effect_integer(self.e.need()?, i)
    }
}

fn stats_of<W: Effects + ?Sized>(w: &W, c: W::Creature) -> Answer<W::Stats> {
    w.creature_stats(c).need()
}

fn plot<W: Effects + ?Sized>(w: &W, c: W::Creature) -> i32 {
    w.object_plot(w.object_of(c))
}

fn list<W: Effects + ?Sized>(w: &W, c: W::Creature) -> Answer<Vec<W::Effect>> {
    w.object_effects(w.object_of(c))
}

/// The creator's creature (GetCreatureByGameObjectID: none for another kind of object), and
/// whether the target is immune to `immunity` from it (GetEffectImmunity).
fn immune_from_creator<W: Effects + ?Sized>(w: &W, h: &Ctx<W::Object, W::Effect>, c: W::Creature, immunity: u8) -> Answer<bool> {
    let e = h.e.need()?;
    let versus = w.creature_by_id(w.effect_creator(e))?;
    crate::stats::effect_immunity(w, stats_of(w, c)?, immunity, versus)
}

/// Whether a creature can't take ability changes now: dead (GetDead), or a party member at 0
/// hit points or below (GetCurrentHitPoints(0)).
fn down<W: Effects + ?Sized>(w: &W, c: W::Creature) -> Answer<bool> {
    if w.dead(c)? {
        return Ok(true);
    }
    Ok(w.party_member(c) != 0 && w.current_hit_points(c)? <= 0)
}

/// A creature field set, the answer whatever the object.
fn creature_field<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>, f: Field, value: u32, ret: u32) -> Answer<u32> {
    if let Some(c) = h.creature(w)? {
        w.set_creature_effect_field(c, f, value);
    }
    Ok(ret)
}

/// The same with the game's null check on the object first.
fn checked_creature_field<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>, fields: &[Field], value: u32, ret: u32) -> Answer<u32> {
    if h.o.is_none() {
        return Ok(ret);
    }
    if let Some(c) = h.creature(w)? {
        for &f in fields {
            w.set_creature_effect_field(c, f, value);
        }
    }
    Ok(ret)
}

// --- the handlers -------------------------------------------------------------------------------

/// OnApplyAttackIncrease (10) / OnApplySavingThrowIncrease (26): on a creature, an amount
/// (integer 0) below 1 isn't kept; otherwise the combat information is out of date.
fn attack_increase<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>) -> Answer<u32> {
    if let (Some(c), Some(_)) = (h.creature(w)?, h.e) {
        if h.int(w, 0)? < 1 {
            return Ok(1);
        }
        w.set_creature_effect_field(c, Field::CombatDirty, 1);
    }
    Ok(0)
}

/// OnApplyAttackDecrease (11): an amount below 1, a plot target, or immunity 0x14 from the
/// creator isn't kept.
fn attack_decrease<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>) -> Answer<u32> {
    let Some(c) = h.creature(w)? else { return Ok(0) };
    if h.e.is_none() {
        return Ok(0);
    }
    if h.int(w, 0)? < 1 || w.object_plot(h.o.need()?) != 0 {
        return Ok(1);
    }
    if immune_from_creator(w, h, c, 0x14)? {
        return Ok(1);
    }
    w.set_creature_effect_field(c, Field::CombatDirty, 1);
    Ok(0)
}

/// OnApplyDamageDecrease (14): immunity 0x15 from the creator isn't kept.
fn damage_decrease<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>) -> Answer<u32> {
    let Some(c) = h.creature(w)? else { return Ok(0) };
    if immune_from_creator(w, h, c, 0x15)? {
        return Ok(1);
    }
    w.set_creature_effect_field(c, Field::CombatDirty, 1);
    Ok(0)
}

/// OnApplySavingThrowDecrease (27): immunity 0x19 from the creator, an amount below 1 or a
/// plot target isn't kept.
fn save_decrease<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>) -> Answer<u32> {
    let Some(c) = h.creature(w)? else { return Ok(0) };
    if immune_from_creator(w, h, c, 0x19)? {
        return Ok(1);
    }
    if h.int(w, 0)? < 1 || plot(w, c) != 0 {
        return Ok(1);
    }
    w.set_creature_effect_field(c, Field::CombatDirty, 1);
    Ok(0)
}

/// OnApplyTemporaryHitpoints (15): the bonus hit points (read as a short) plus the amount,
/// stored as a dword.
fn temporary_hit_points<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>) -> Answer<u32> {
    if let (Some(c), Some(_)) = (h.creature(w)?, h.e) {
        let hp = w.creature_effect_field(c, Field::BonusHitPoints) as i16 as i32;
        let v = hp.wrapping_add(h.int(w, 0)?);
        w.set_creature_effect_field(c, Field::BonusHitPoints, v as u32);
    }
    Ok(0)
}

/// OnApplySetAIState (23): the creature's AI state mask ANDed with integer 0.
fn ai_state<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>) -> Answer<u32> {
    if let (Some(c), Some(_)) = (h.creature(w)?, h.e) {
        let mask = w.creature_effect_field(c, Field::AiState) as u16;
        let v = mask & h.int(w, 0)? as u16;
        w.set_creature_effect_field(c, Field::AiState, v as u32);
    }
    Ok(0)
}

/// OnRemoveSetAIState (23): while the mask isn't 0, it becomes the AND of integer 0 of the
/// other type-23 effects (from the stats' index for the type, while the type lasts), 0xffff
/// for none.
fn remove_ai_state<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>) -> Answer<u32> {
    let Some(c) = h.creature(w)? else { return Ok(1) };
    if w.creature_effect_field(c, Field::AiState) as u16 == 0 {
        return Ok(1);
    }
    let mut mask = 0xffffu16;
    let effects = list(w, c)?;
    if !effects.is_empty() {
        let first = w.effect_start(stats_of(w, c)?, 0x17) as usize;
        for &e in effects.iter().skip(first) {
            if w.effect_type(e) != 0x17 {
                break;
            }
            if Some(e) != h.e {
                mask &= w.effect_integer(e, 0)? as u16;
            }
        }
    }
    w.set_creature_effect_field(c, Field::AiState, mask as u32);
    Ok(1)
}

/// OnApplyEnemyAttackBonus (24): not on plot creatures; the stats byte plus integer 0.
fn enemy_attack<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>) -> Answer<u32> {
    if let Some(c) = h.creature(w)? {
        if plot(w, c) != 0 {
            return Ok(1);
        }
        if h.e.is_some() {
            let s = stats_of(w, c)?;
            let b = w.stats_effect_field(s, StatsEffectField::EnemyAttackBonus) as u8 as i8 as i32;
            let v = b.wrapping_add(h.int(w, 0)?) as u8;
            w.set_stats_effect_field(s, StatsEffectField::EnemyAttackBonus, v as u32);
        }
    }
    Ok(0)
}

/// OnRemoveEnemyAttackBonus (24): the byte becomes the sum of integer 0 of the other type-24
/// effects (walking the list from the start until past the type), 0 without an effect.
fn remove_enemy_attack<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>) -> Answer<u32> {
    let Some(c) = h.creature(w)? else { return Ok(1) };
    let mut total = 0i32;
    if h.e.is_some() {
        for e in list(w, c)? {
            let kind = w.effect_type(e);
            if kind > 0x18 {
                break;
            }
            if kind == 0x18 && Some(e) != h.e {
                total = total.wrapping_add(w.effect_integer(e, 0)?);
            }
        }
    }
    let s = stats_of(w, c)?;
    w.set_stats_effect_field(s, StatsEffectField::EnemyAttackBonus, total as u8 as u32);
    Ok(1)
}

/// OnApplyArcaneSpellFailure (25): the combat information is out of date (the rest of the
/// handler computes a value it passes to an empty function).
fn spell_failure<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>) -> Answer<u32> {
    if let (Some(c), Some(_)) = (h.creature(w)?, h.e) {
        stats_of(w, c)?;
        h.int(w, 0)?;
        w.set_creature_effect_field(c, Field::CombatDirty, 1);
    }
    Ok(0)
}

/// : the movement rate factor, kept within 0.125..=1.5.
pub fn clamp_rate(x: f32) -> f32 {
    x.clamp(0.125, 1.5)
}

/// x87 NaN loads and stores (fld/fstp of a float) come out quiet.
pub fn quiet(bits: u32) -> u32 {
    if f32::from_bits(bits).is_nan() { bits | 0x0040_0000 } else { bits }
}

/// The creature's movement rate, clamped (a NaN passes the x87 compares: Left).
fn movement_rate<W: Effects + ?Sized>(w: &W, c: W::Creature) -> Answer<f32> {
    let x = f32::from_bits(quiet(w.creature_effect_field(c, Field::MovementRate)));
    if x.is_nan() { Err(crate::Left) } else { Ok(clamp_rate(x)) }
}

/// OnApplyMovementSpeedIncrease (28): a percentage below 100 has 100 added (in the effect)
/// the rate is multiplied by it / 100 (x87 at 53 bits, each step stored as a float) and
/// clamped.
fn movement_increase<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>) -> Answer<u32> {
    let Some(c) = h.creature(w)? else { return Ok(0) };
    let e = h.e.need()?;
    if !w.float_math_exact() {
        return Err(crate::Left);
    }
    let mut v = h.int(w, 0)?;
    if v < 100 {
        v = v.wrapping_add(100);
        w.set_effect_integer(e, 0, v);
    }
    let factor = (v as f64 / 100.0) as f32;
    let rate = (movement_rate(w, c)? as f64 * factor as f64) as f32;
    w.set_creature_effect_field(c, Field::MovementRate, clamp_rate(rate).to_bits());
    Ok(0)
}

/// OnApplyMovementSpeedDecrease (29): immunity 0x18 from the creator, 100% or more, or a plot
/// target isn't kept; else the rate times 1 - percent / 100.
fn movement_decrease<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>) -> Answer<u32> {
    let Some(c) = h.creature(w)? else { return Ok(0) };
    if immune_from_creator(w, h, c, 0x18)? {
        return Ok(1);
    }
    let v = h.int(w, 0)?;
    if v >= 100 || plot(w, c) != 0 {
        return Ok(1);
    }
    if !w.float_math_exact() {
        return Err(crate::Left);
    }
    let factor = (1.0 - v as f64 / 100.0) as f32;
    let rate = (movement_rate(w, c)? as f64 * factor as f64) as f32;
    w.set_creature_effect_field(c, Field::MovementRate, clamp_rate(rate).to_bits());
    Ok(0)
}

/// OnRemoveMovementSpeed (28, 29): the rate recomputed from 1.0: plus each other increase's
/// percent / 100, minus each decrease's (effects with the removed one's id don't count; the
/// list is walked from the start until past type 29), clamped.
fn remove_movement<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>) -> Answer<u32> {
    let (Some(c), Some(e)) = (h.creature(w)?, h.e) else { return Ok(1) };
    if !w.float_math_exact() {
        return Err(crate::Left);
    }
    let id = w.effect_id(e);
    let mut factor = 1.0f32;
    for x in list(w, c)? {
        let kind = w.effect_type(x);
        if kind > 0x1d {
            break;
        }
        if w.effect_id(x) == id {
            continue;
        }
        if kind == 0x1c {
            let raw = w.effect_integer(x, 0)?;
            let v = if raw < 100 { raw.wrapping_add(100) } else { raw };
            let mult = (v as f64 / 100.0) as f32;
            factor = (factor as f64 * mult as f64) as f32;
        } else if kind == 0x1d {
            let mult = (1.0 - w.effect_integer(x, 0)? as f64 / 100.0) as f32;
            factor = (factor as f64 * mult as f64) as f32;
        }
    }
    w.set_creature_effect_field(c, Field::MovementRate, clamp_rate(factor).to_bits());
    Ok(1)
}

/// OnApplyAbilityIncrease (36): kept on a creature that isn't down (unless a game is loading)
/// with an amount (integer 1) of at least 1. The scores themselves are worked out by
/// UpdateAttributesOnEffect, which ApplyEffect calls next.
fn ability_increase<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>) -> Answer<u32> {
    if h.e.is_none() {
        return Ok(1);
    }
    let Some(c) = h.creature(w)? else { return Ok(1) };
    let amount = h.int(w, 1)?;
    if h.loading == 0 && down(w, c)? {
        return Ok(1);
    }
    Ok((amount < 1) as u32)
}

/// OnApplyAbilityDecrease (37): likewise, and not with immunity 0x13 from the creator or on a
/// plot creature.
fn ability_decrease<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>) -> Answer<u32> {
    if h.e.is_none() {
        return Ok(1);
    }
    let Some(c) = h.creature(w)? else { return Ok(1) };
    if immune_from_creator(w, h, c, 0x13)? {
        return Ok(1);
    }
    let amount = h.int(w, 1)?;
    if h.loading == 0 && down(w, c)? {
        return Ok(1);
    }
    Ok((amount < 1 || plot(w, c) != 0) as u32)
}

/// AC types 1-4 of EffectACIncrease/Decrease and the stats bytes they keep the best of
/// (increase, decrease), with the feedback message an increase sends when one is already there.
pub const AC_SLOTS: [(AcPart, AcPart, u32); 4] = [
    (AcPart::NaturalBonus, AcPart::NaturalPenalty, 0xbd),
    (AcPart::ArmorBonus, AcPart::ArmorPenalty, 0xbe),
    (AcPart::ShieldBonus, AcPart::ShieldPenalty, 0xbf),
    (AcPart::Deflection, AcPart::DeflectionPenalty, 0xc0),
];
/// The damage types an AC type 0 (dodge) increase counts for.
pub const AC_DODGE_DAMAGE: [i32; 2] = [0x4007, 0x2007];

/// The first `n` of an AC effect's six integers: type (0 dodge, 1-4 AC_SLOTS), amount, race,
/// two more that must be 0, and the damage types (type 0).
fn ac_integers<W: Effects + ?Sized>(w: &W, h: &Ctx<W::Object, W::Effect>, n: usize) -> Answer<[i32; 6]> {
    let mut v = [0i32; 6];
    for (i, x) in v.iter_mut().enumerate().take(n) {
        *x = h.int(w, i)?;
    }
    Ok(v)
}

fn ac_byte<W: Effects + ?Sized>(w: &W, s: W::Stats, part: AcPart) -> i32 {
    w.ac_part(s, part) as i32
}

/// OnApplyACIncrease (48): an amount below 1 isn't kept. For any race and no other condition:
/// dodge AC (type 0, against damage types 0x4007 or 0x2007) adds to the stats byte; types 1-4
/// keep the best (with a feedback message when there already was one).
fn ac_increase<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>) -> Answer<u32> {
    let Some(c) = h.creature(w)? else { return Ok(0) };
    if h.e.is_none() {
        return Ok(0);
    }
    let [kind, amount, race, a, b, damage] = ac_integers(w, h, 6)?;
    if amount < 1 {
        return Ok(1);
    }
    if race != w.race_count()? as i32 || a != 0 || b != 0 {
        return Ok(0);
    }
    match kind {
        0 => {
            if AC_DODGE_DAMAGE.contains(&damage) {
                let s = stats_of(w, c)?;
                let v = ac_byte(w, s, AcPart::DodgeBonus).wrapping_add(amount);
                w.set_ac_part(s, AcPart::DodgeBonus, v as u8 as i8);
            }
        }
        1..=4 => {
            let (increase, _, message) = AC_SLOTS[kind as usize - 1];
            let s = stats_of(w, c)?;
            let current = ac_byte(w, s, increase);
            if current > 0 {
                w.send_feedback(c, message);
            }
            if amount > current {
                w.set_ac_part(s, increase, amount as u8 as i8);
            }
        }
        _ => {}
    }
    Ok(0)
}

/// The best amount among the other AC effects of `kind_type` (48 or 49) from the AC increase
/// index (UpdateEffectPtrs's for type 48, for both), while the type lasts, with the same AC
/// type and any race (and for increases, integers 3 and 4 at 0).
fn best_ac<W: Effects + ?Sized>(w: &W, h: &Ctx<W::Object, W::Effect>, c: W::Creature, kind_type: u16, kind: i32, any: i32) -> Answer<i32> {
    let effects = list(w, c)?;
    let first = w.effect_start(stats_of(w, c)?, 0x30) as usize;
    let mut best = 0;
    for &e in effects.iter().skip(first) {
        let et = w.effect_type(e);
        if et > kind_type {
            break;
        }
        if et != kind_type {
            continue;
        }
        if Some(e) == h.e || w.effect_integer(e, 0)? != kind || w.effect_integer(e, 2)? != any {
            continue;
        }
        if kind_type == 0x30 && (w.effect_integer(e, 3)? != 0 || w.effect_integer(e, 4)? != 0) {
            continue;
        }
        let amount = w.effect_integer(e, 1)?;
        if amount > best {
            best = amount;
        }
    }
    Ok(best)
}

/// OnRemoveACIncrease (48): dodge AC subtracts again; types 1-4 become the best of the others.
fn remove_ac_increase<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>) -> Answer<u32> {
    let Some(c) = h.creature(w)? else { return Ok(1) };
    if h.e.is_none() {
        return Ok(1);
    }
    let [kind, amount, race, a, b, damage] = ac_integers(w, h, 6)?;
    let s = stats_of(w, c)?;
    let any = w.race_count()? as i32;
    if race != any || a != 0 || b != 0 {
        return Ok(1);
    }
    if kind == 0 {
        if AC_DODGE_DAMAGE.contains(&damage) {
            let v = ac_byte(w, s, AcPart::DodgeBonus).wrapping_sub(amount);
            w.set_ac_part(s, AcPart::DodgeBonus, v as u8 as i8);
        }
        return Ok(1);
    }
    let best = best_ac(w, h, c, 0x30, kind, any)?;
    if let 1..=4 = kind {
        w.set_ac_part(s, AC_SLOTS[kind as usize - 1].0, best as u8 as i8);
    }
    Ok(1)
}

/// OnApplyACDecrease (49): immunity 0x17 from the creator, an amount below 1 or a plot target
/// isn't kept; dodge AC adds to its own byte; types 1-4 keep the worst.
fn ac_decrease<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>) -> Answer<u32> {
    let Some(c) = h.creature(w)? else { return Ok(0) };
    if immune_from_creator(w, h, c, 0x17)? {
        return Ok(1);
    }
    let [kind, amount, race, a, b, _] = ac_integers(w, h, 6)?;
    if amount < 1 || plot(w, c) != 0 {
        return Ok(1);
    }
    if race != w.race_count()? as i32 || a != 0 || b != 0 {
        return Ok(0);
    }
    let s = stats_of(w, c)?;
    match kind {
        0 => {
            let v = ac_byte(w, s, AcPart::DodgePenalty).wrapping_add(amount);
            w.set_ac_part(s, AcPart::DodgePenalty, v as u8 as i8);
        }
        1..=4 => {
            let part = AC_SLOTS[kind as usize - 1].1;
            if amount > ac_byte(w, s, part) {
                w.set_ac_part(s, part, amount as u8 as i8);
            }
        }
        _ => {}
    }
    Ok(0)
}

/// OnRemoveACDecrease (49): dodge AC subtracts; types 1-4 become the worst of the others
/// (found from the AC increase index while the type is 49 - which ends at once if there is any
/// AC increase - so usually 0).
fn remove_ac_decrease<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>) -> Answer<u32> {
    let Some(c) = h.creature(w)? else { return Ok(1) };
    if h.e.is_none() {
        return Ok(1);
    }
    let [kind, amount, race, a, b, _] = ac_integers(w, h, 5)?;
    let s = stats_of(w, c)?;
    let any = w.race_count()? as i32;
    if race != any || a != 0 || b != 0 {
        return Ok(1);
    }
    if kind == 0 {
        let v = ac_byte(w, s, AcPart::DodgePenalty).wrapping_sub(amount);
        w.set_ac_part(s, AcPart::DodgePenalty, v as u8 as i8);
        return Ok(1);
    }
    let best = best_ac(w, h, c, 0x31, kind, any)?;
    if let 1..=4 = kind {
        w.set_ac_part(s, AC_SLOTS[kind as usize - 1].1, best as u8 as i8);
    }
    Ok(1)
}

/// OnApply 58: integer 0's low byte into the creature's byte (the integer read
/// first, whatever the object).
fn apply_58<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>) -> Answer<u32> {
    let v = h.int(w, 0)? as u8;
    if h.o.is_none() {
        return Ok(1);
    }
    let Some(c) = h.creature(w)? else { return Ok(1) };
    w.set_creature_effect_field(c, Field::Byte58, v as u32);
    Ok(0)
}

/// OnRemove 58: the byte from the first other type-58 effect in the list (walked from the
/// start until past the type), else 0.
fn remove_58<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>) -> Answer<u32> {
    if h.o.is_none() {
        return Ok(1);
    }
    let Some(c) = h.creature(w)? else { return Ok(1) };
    let mut v = 0u8;
    for e in list(w, c)? {
        if Some(e) == h.e {
            continue;
        }
        let kind = w.effect_type(e);
        if kind == 0x3a {
            v = w.effect_integer(e, 0)? as u8;
            break;
        }
        if kind > 0x3a {
            break;
        }
    }
    w.set_creature_effect_field(c, Field::Byte58, v as u32);
    Ok(1)
}

/// OnApply 59: not on plot creatures; sets the flag.
fn apply_59<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>) -> Answer<u32> {
    if let Some(c) = h.creature(w)? {
        if plot(w, c) != 0 {
            return Ok(1);
        }
        w.set_creature_effect_field(c, Field::Flag59, 1);
    }
    Ok(0)
}

/// OnRemove 59: the flag stays while another type-59 effect is in the list.
fn remove_59<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>) -> Answer<u32> {
    let Some(c) = h.creature(w)? else { return Ok(1) };
    let mut found = 0u32;
    for e in list(w, c)? {
        let kind = w.effect_type(e);
        if kind > 0x3b {
            break;
        }
        if kind == 0x3b && Some(e) != h.e {
            found = 1;
            break;
        }
    }
    w.set_creature_effect_field(c, Field::Flag59, found);
    Ok(1)
}

/// OnApply 68: kept on a creature whose race (integer 0, as a u16) has a rules entry - its
/// address isn't 0.
fn race<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>) -> Answer<u32> {
    if h.creature(w)?.is_none() {
        return Ok(1);
    }
    let race = h.int(w, 0)? as u16;
    Ok(w.race_entry_missing(race)? as u32)
}

/// OnApplySeeInvisible (70): bit 0 of the vision flags.
fn see_invisible<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>) -> Answer<u32> {
    if let Some(c) = h.creature(w)? {
        let v = w.creature_effect_field(c, Field::Vision) as u8 | 1;
        w.set_creature_effect_field(c, Field::Vision, v as u32);
    }
    Ok(0)
}

/// OnRemoveSeeInvisible (70): bit 0 stays while another type-70 effect is in the list (from
/// the stats' index for the type, until past it).
fn remove_see_invisible<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>) -> Answer<u32> {
    let Some(c) = h.creature(w)? else { return Ok(1) };
    let mut flags = w.creature_effect_field(c, Field::Vision) as u8 & !1;
    let first = w.effect_start(stats_of(w, c)?, 0x46) as usize;
    for &e in list(w, c)?.iter().skip(first) {
        let kind = w.effect_type(e);
        if kind > 0x46 {
            break;
        }
        if kind == 0x46 && Some(e) != h.e {
            flags |= 1;
        }
    }
    w.set_creature_effect_field(c, Field::Vision, flags as u32);
    Ok(1)
}

/// OnApply 77, 88: kept only on creatures that aren't the PC.
fn not_pc<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>) -> Answer<u32> {
    if h.o.is_none() {
        return Ok(1);
    }
    let Some(c) = h.creature(w)? else { return Ok(1) };
    Ok((w.is_pc(stats_of(w, c)?) != 0) as u32)
}

/// OnApply/OnRemove 91: integer 0 added to (or taken from) the stats' short.
fn force_bonus<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>, sign: i32, ret: u32) -> Answer<u32> {
    if let Some(c) = h.creature(w)?
        && let Some(s) = w.creature_stats(c)
    {
        let v = h.int(w, 0)?;
        let b = w.force_points_bonus(s) as i16 as i32;
        w.set_force_points_bonus(s, b.wrapping_add(v.wrapping_mul(sign)) as u16);
    }
    Ok(ret)
}

/// OnApplyAssuredHit (101): kept once (the flag set) on a creature that hasn't one.
fn assured_hit<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>) -> Answer<u32> {
    if h.o.is_none() {
        return Ok(1);
    }
    if let (Some(c), Some(_)) = (h.creature(w)?, h.e)
        && w.creature_effect_field(c, Field::AssuredHit) == 0
    {
        w.set_creature_effect_field(c, Field::AssuredHit, 1);
        return Ok(0);
    }
    Ok(1)
}

/// OnApplyAssuredDeflection (104): kept once; integer 0 not 0 also sets the second flag.
fn assured_deflection<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>) -> Answer<u32> {
    if h.o.is_none() {
        return Ok(1);
    }
    if let Some(c) = h.creature(w)?
        && w.creature_effect_field(c, Field::DeflectionHasAmount) == 0
        && w.creature_effect_field(c, Field::AssuredDeflection) == 0
        && h.e.is_some()
    {
        w.set_creature_effect_field(c, Field::AssuredDeflection, 1);
        if h.int(w, 0)? != 0 {
            w.set_creature_effect_field(c, Field::DeflectionHasAmount, 1);
        }
        return Ok(0);
    }
    Ok(1)
}

/// The damage types (bits of a damage flags word) the immunities are kept for.
pub const DAMAGE_TYPE_BITS: u8 = 15;

/// CSWSObject::GetDamageImmunity(bit): the byte, at most 100, at least -100.
pub fn damage_immunity<W: Effects + ?Sized>(w: &W, o: W::Object, bit: u8) -> i8 {
    let capped = (w.damage_immunity_raw(o, bit) as i32).min(100);
    if capped < -100 { -100 } else { capped as i8 }
}

/// CSWSObject::GetDamageImmunityByFlags(flags): the lowest immunity among the
/// flags' types (the first one's when the running value is 0), at most 100 and at least -100.
/// Left unless the object's GetDamageImmunity is CSWSObject's and it has immunities.
pub fn damage_immunity_by_flags<W: Effects + ?Sized>(w: &W, o: W::Object, flags: u16) -> Answer<i8> {
    if !w.damage_immunities_native(o) {
        return Err(crate::Left);
    }
    let mut low: i16 = 0;
    for bit in 0..DAMAGE_TYPE_BITS {
        if flags as u32 >> bit & 1 != 0 {
            let v = damage_immunity(w, o, bit) as i16;
            if low == 0 || v < low {
                low = v;
            }
        }
    }
    let capped = low.min(100);
    Ok(if capped < -100 { -100 } else { capped as i8 })
}

/// The object's immunity by flags through its virtual (slot 0xb4: CSWSObject's only).
pub fn immunity_by_flags_slot<W: Effects + ?Sized>(w: &W, o: Option<W::Object>, flags: u16) -> Answer<i8> {
    let o = o.need()?;
    if !w.damage_immunity_by_flags_native(o) {
        return Err(crate::Left);
    }
    damage_immunity_by_flags(w, o, flags)
}

/// : the value (a signed byte, kept within -100..=100) as the
/// immunity of the flags' first damage type (none: nothing).
fn set_damage_immunity<W: Effects + ?Sized>(w: &mut W, o: W::Object, flags: u16, value: i32) -> Answer<()> {
    let v = value.clamp(-100, 100) as i8;
    let Some(bit) = (0..DAMAGE_TYPE_BITS).find(|&b| flags as u32 >> b & 1 != 0) else { return Ok(()) };
    if !w.damage_immunities_native(o) {
        return Err(crate::Left);
    }
    w.set_damage_immunity_raw(o, bit, v as u8);
    Ok(())
}

/// OnApplyDamageImmunityIncrease (16), on any object: a negative amount (integer 1) isn't kept;
/// else the flags' immunity (integer 0) plus the amount, clamped to -100..=100 in i32.
fn damage_immunity_increase<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>) -> Answer<u32> {
    if h.e.is_none() {
        return Ok(0);
    }
    let (flags, amount) = (h.int(w, 0)? as u16, h.int(w, 1)?);
    if amount < 0 {
        return Ok(1);
    }
    let now = immunity_by_flags_slot(w, h.o, flags)? as i32;
    set_damage_immunity(w, h.o.need()?, flags, now.saturating_add(amount))?;
    Ok(0)
}

/// OnApplyDamageImmunityDecrease (17): a negative amount, a plot object or (on a creature)
/// immunity 0x16 from the creator isn't kept; else the immunity less the amount.
fn damage_immunity_decrease<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>) -> Answer<u32> {
    if h.e.is_none() {
        return Ok(0);
    }
    let (flags, amount) = (h.int(w, 0)? as u16, h.int(w, 1)?);
    let o = h.o.need()?;
    if amount < 0 || w.object_plot(o) != 0 {
        return Ok(1);
    }
    if let Some(c) = h.creature(w)?
        && immune_from_creator(w, h, c, 0x16)?
    {
        return Ok(1);
    }
    let now = immunity_by_flags_slot(w, h.o, flags)? as i32;
    set_damage_immunity(w, o, flags, now.saturating_sub(amount))?;
    Ok(0)
}

/// OnRemoveDamageImmunityIncrease/Decrease (16, 17): recomputes the flags' net immunity from
/// all remaining type-16 (+amount) and type-17 (-amount) effects, excluding the removed effect.
fn remove_damage_immunity<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>, increase: bool) -> Answer<u32> {
    if h.e.is_none() {
        return Ok(1);
    }
    let key = h.int(w, 0)?;
    let o = h.o.need()?;
    if increase {
        immunity_by_flags_slot(w, h.o, key as u16)?;
    } else if !w.damage_immunities_native(o) {
        return Err(crate::Left);
    }
    let mut total = 0i32;
    for e in w.object_effects(o)? {
        if Some(e) == h.e {
            continue;
        }
        let kind = w.effect_type(e);
        if (kind == 0x10 || kind == 0x11) && w.effect_integer(e, 0)? == key {
            let v = w.effect_integer(e, 1)?;
            total = if kind == 0x10 { total.saturating_add(v) } else { total.saturating_sub(v) };
        }
    }
    set_damage_immunity(w, o, key as u16, total)?;
    Ok(1)
}

/// OnApplySkillIncrease (55): kept on a creature with an amount (integer 1) of 0 or more.
fn skill_increase<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>) -> Answer<u32> {
    let amount = ac_integers(w, h, 4)?[1];
    if amount < 0 {
        return Ok(1);
    }
    Ok(h.creature(w)?.is_none() as u32)
}

/// OnApplySkillDecrease (56): not kept for a negative amount, a plot object, a non-creature or
/// immunity 0x1b from the creator.
fn skill_decrease<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>) -> Answer<u32> {
    let amount = ac_integers(w, h, 4)?[1];
    if amount < 0 {
        return Ok(1);
    }
    let o = h.o.need()?;
    if w.object_plot(o) != 0 {
        return Ok(1);
    }
    let Some(c) = h.creature(w)? else { return Ok(1) };
    Ok(immune_from_creator(w, h, c, 0x1b)? as u32)
}

/// Deducts `amount` Force points from `force_points_bonus` first, then `force_points`
/// (clamped at 0), never folding `force_points_bonus` back into `force_points`.
fn spend_force_points<W: Effects + ?Sized>(w: &mut W, s: W::Stats, amount: i32) {
    if amount <= 0 {
        return;
    }
    let bonus = (w.force_points_bonus(s) as i16 as i32).max(0);
    let mut rem = amount;
    if bonus > 0 {
        let used = rem.min(bonus);
        w.set_force_points_bonus(s, (bonus - used) as u16);
        rem -= used;
    }
    if rem > 0 {
        let left = (w.force_points(s) as i32).saturating_sub(rem).max(0);
        w.set_force_points(s, left.min(i16::MAX as i32) as i16);
    }
}

/// OnApply 90: deducts integer 0 Force points (bonus pool first, then base pool). Never kept.
fn force_point_loss<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>) -> Answer<u32> {
    let amount = h.int(w, 0)?;
    if let Some(c) = h.creature(w)? {
        let s = stats_of(w, c)?;
        spend_force_points(w, s, amount);
    }
    Ok(1)
}

/// OnApplyDamageForcePoints (95): deducts integer 0 Force points (bonus pool first, then base).
/// Never kept.
fn damage_force_points<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>) -> Answer<u32> {
    let Some(c) = h.creature(w)? else { return Ok(1) };
    let Some(s) = w.creature_stats(c) else { return Ok(1) };
    let amount = h.int(w, 0)?;
    spend_force_points(w, s, amount);
    Ok(1)
}

/// OnApply 111 (Force Fury): the stats byte cleared, and for spells 164-166 and
/// 271-273 the dword set to 7-9.
fn apply_111<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>) -> Answer<u32> {
    if h.o.is_none() {
        return Ok(0);
    }
    let Some(c) = h.creature(w)? else { return Ok(0) };
    let e = h.e.need()?;
    let s = stats_of(w, c)?;
    w.set_stats_effect_field(s, StatsEffectField::FuryDamageBonus, 0);
    let value = match w.effect_spell(e) {
        164 | 271 => 7,
        165 | 272 => 8,
        166 | 273 => 9,
        _ => return Ok(0),
    };
    w.set_stats_effect_field(s, StatsEffectField::FuryRank, value);
    Ok(0)
}

/// OnRemove 111: with no other type-111 effect in the list, the byte back to 0xff and the dword
/// to 0.
fn remove_111<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>) -> Answer<u32> {
    if h.o.is_none() {
        return Ok(1);
    }
    let Some(c) = h.creature(w)? else { return Ok(1) };
    let others = list(w, c)?.into_iter().any(|e| w.effect_type(e) == 0x6f && Some(e) != h.e);
    if !others {
        let s = stats_of(w, c)?;
        w.set_stats_effect_field(s, StatsEffectField::FuryDamageBonus, 0xff);
        w.set_stats_effect_field(s, StatsEffectField::FuryRank, 0);
    }
    Ok(1)
}

/// OnRemovePoison (35): if the creature is poisoned by this effect (its id recorded), it isn't
/// any more.
fn remove_poison<W: Effects + ?Sized>(w: &mut W, h: &Ctx<W::Object, W::Effect>) -> Answer<u32> {
    if h.o.is_none() {
        return Ok(1);
    }
    let Some(c) = h.creature(w)? else { return Ok(1) };
    if w.creature_effect_field(c, Field::Poisoned) as i32 != 1 {
        return Ok(1);
    }
    let e = h.e.need()?;
    if w.poison_effect(c) == w.effect_id(e) {
        w.set_creature_effect_field(c, Field::Poisoned, 0);
        w.set_poison_effect(c, u64::MAX);
    }
    Ok(1)
}

/// check, for tests: the chance handler keeps 1-100.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_type_has_at_most_one_row_and_rates_clamp() {
        for (i, a) in HANDLERS.iter().enumerate() {
            assert!(a.0 < HANDLER_TYPES);
            assert!(HANDLERS[i + 1..].iter().all(|b| b.0 != a.0), "{}", a.0);
        }
        assert_eq!(clamp_rate(0.1), 0.125);
        assert_eq!(clamp_rate(2.0), 1.5);
        assert!(clamp_rate(f32::NAN).is_nan());
        assert_eq!(quiet(0x7f80_0001), 0x7fc0_0001);
    }
}
