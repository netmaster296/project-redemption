//! The effect constructors scripts call (EffectDamage, EffectLinkEffects, SetEffectIcon
//! EffectVisualEffect,...), as engine-agnostic logic over tsl-rules' `GameEffect`: each
//! handler makes a new CGameEffect(1) (taking the next id of the effect counter), sets its type
//! its integers and its "magical" bits, and gives it a creator the way the handler does (the
//! caller, whether it exists or not, only if it exists, only if it is a creature, or nobody).
//!
//! The rules are the ones legacy-hook's `world/constructors.rs` checked against the game live
//! (batches 14 and 16), written once more over `GameEffect` for tsl-sim; where the handler reads
//! through something the adapter can't tell, the answer is `Err(Left)` (the runtime `None`).
//! `construct` returns None for a routine that isn't one of these.

use tsl_rules::game_effect::{self, GameEffect, KIND_BITS, KIND_MAGICAL};
use tsl_rules::{Answer, Left};

use crate::vm::Value;

/// What the constructors ask of the world.
pub trait Env {
    /// The effect id counter: CGameEffect(1) takes the next.
    fn effect_counter(&mut self) -> &mut u64;
    /// What SetCreator(id) stores in an effect with this spell: (the creator - an area of
    /// effect's own in its place - and the spell: the object's GetEffectSpellId when it is a
    /// CSWSObject, else the effect's own).
    fn creator_and_spell(&self, id: u32, spell: i32) -> Answer<(u32, i32)>;
    /// An object with this id exists.
    fn object_exists(&self, id: u32) -> bool;
    /// It exists and AsSWSCreature gives a creature.
    fn is_creature(&self, id: u32) -> bool;
    /// The rules' "any race" byte, the skill count and the spell
    /// count (the spell array's).
    fn any_race(&self) -> Answer<i32>;
    fn skill_count(&self) -> Answer<i32>;
    fn spell_count(&self) -> Answer<i32>;
    /// The effect an argument holds (the VM's copy of it).
    fn effect(&self, value: &Value) -> Option<GameEffect>;
    /// The position of the location an argument holds.
    fn location(&self, value: &Value) -> Option<[f32; 3]>;
}

/// Who a constructor makes the creator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Creator {
    /// Nobody (left OBJECT_INVALID).
    None,
    /// SetCreator(caller), whether it exists or not.
    Always,
    /// SetCreator(caller) when it exists.
    IfExists,
    /// SetCreator(caller) when it exists and is a creature.
    IfCreature,
}

fn int(args: &[Value], i: usize) -> Answer<i32> {
    match args.get(i) {
        Some(Value::Int(v)) => Ok(*v),
        _ => Err(Left),
    }
}

fn float_bits(args: &[Value], i: usize) -> Answer<u32> {
    match args.get(i) {
        Some(Value::Float(v)) => Ok(v.to_bits()),
        _ => Err(Left),
    }
}

fn object(args: &[Value], i: usize) -> Answer<u32> {
    match args.get(i) {
        Some(Value::Object(v)) => Ok(*v),
        _ => Err(Left),
    }
}

/// CGameEffect::SetInteger(i, v) writes data + i * 4 unchecked (the address wraps):
/// an index the array doesn't have is left.
fn set_integer(e: &mut GameEffect, i: i32, value: i32) -> Answer<()> {
    let index = ((i as u32).wrapping_mul(4) / 4) as usize;
    *e.ints.as_mut().and_then(|ints| ints.get_mut(index)).ok_or(Left)? = value;
    Ok(())
}

/// The subtype's "magical" bits (`subtype & 0xffe7 | 8`).
fn magical(e: &mut GameEffect) {
    e.subtype = e.subtype & !KIND_BITS | KIND_MAGICAL;
}

/// CGameEffect::SetFloat stores through the x87: a signalling NaN comes out quiet.
pub fn x87_float(bits: u32) -> u32 {
    if f32::from_bits(bits).is_nan() { bits | 0x0040_0000 } else { bits }
}

/// _ftol2: truncation; NaN and values outside int give INT_MIN.
fn ftol(x: f64) -> i32 {
    if x.is_nan() || x >= 2_147_483_648.0 || x < -2_147_483_648.0 { i32::MIN } else { x.trunc() as i32 }
}

fn set_creator(env: &dyn Env, e: &mut GameEffect, id: u32) -> Answer<()> {
    game_effect::set_creator(e, id, &|id, spell| env.creator_and_spell(id, spell))
}

fn update_links(env: &dyn Env, e: &mut GameEffect) -> Answer<()> {
    game_effect::update_links(e, &|id, spell| env.creator_and_spell(id, spell))
}

fn give_creator(env: &dyn Env, e: &mut GameEffect, caller: u32, creator: Creator) -> Answer<()> {
    match creator {
        Creator::None => Ok(()),
        Creator::Always => set_creator(env, e, caller),
        Creator::IfExists if env.object_exists(caller) => set_creator(env, e, caller),
        Creator::IfCreature if env.is_creature(caller) => set_creator(env, e, caller),
        Creator::IfExists | Creator::IfCreature => Ok(()),
    }
}

/// A constructor's new effect: CGameEffect(1), the next id taken.
fn new(env: &mut dyn Env) -> GameEffect {
    GameEffect::constructed(1, env.effect_counter())
}

/// A constructor's effect: a new one of `kind` with these integers (index, value), "magical" or
/// not, and its creator.
fn made(env: &mut dyn Env, caller: u32, kind: u16, ints: &[(i32, i32)], magic: bool, creator: Creator) -> Answer<GameEffect> {
    let mut e = new(env);
    e.kind = kind;
    for &(i, v) in ints {
        set_integer(&mut e, i, v)?;
    }
    if magic {
        magical(&mut e);
    }
    give_creator(env, &mut e, caller, creator)?;
    Ok(e)
}

/// The effect types the constructors give (CGameEffect's type numbers).
mod kind {
    pub const BY_INTEGER: u16 = 8;
    pub const DEATH: u16 = 0x13;
    pub const VISUAL: u16 = 0x1e;
    pub const BEAM: u16 = 0x20;
    pub const POISON: u16 = 0x23;
    pub const ABILITY_INCREASE: u16 = 0x24;
    pub const ABILITY_DECREASE: u16 = 0x25;
    pub const DAMAGE: u16 = 0x26;
    pub const HEAL: u16 = 0x27;
    pub const LINK: u16 = 0x28;
    pub const MOVEMENT_INCREASE: u16 = 0x1c;
    pub const MOVEMENT_DECREASE: u16 = 0x1d;
    pub const FORCE_PUSH: u16 = 0x3c;
    pub const ICON: u16 = 0x43;
    pub const BLIND: u16 = 0x49;
    pub const FORCE_DAMAGE: u16 = 0x5f;
    pub const FORCE_HEAL: u16 = 0x60;
}

/// : a damage type's integer slot, round(log2(type) + 0.5) as the game computes it -
/// log10 to a float, times 3.321928 and plus 0.5 in double, stored as a float, rounded to even
/// (frndint) - so 1 is slot 0, but 2 and 4 are both slot 2, 8 and 16 both 4,... Type 0 gives the
/// integer indefinite (INT_MIN), whose slot wraps to 0. The game also leaves the result in a
/// global (`RulesServer::damage_slot`).
pub fn damage_slot(kind: i32) -> i32 {
    let l = (kind as f64).log10() as f32;
    let p = (l as f64 * 3.321_928_024_291_992 + 0.5) as f32;
    let r = p.round_ties_even();
    if r.is_nan() || r >= 2_147_483_648.0 || r < -2_147_483_648.0 { i32::MIN } else { r as i32 }
}

/// EffectDamage's integers.
const DAMAGE_INTEGERS: usize = 0x15;

/// A damage type argument as these constructors take it: 0..=0x2000, else 8.
fn damage_type(t: i32) -> i32 {
    if (0..=0x2000).contains(&t) { t } else { 8 }
}

/// CLoopingVisualEffect::GetIsBeam: the visual effects that are beams.
const BEAMS: [u16; 18] =
    [0x7f5, 0x7f6, 6000, 0x7ea, 0x7eb, 0x7ec, 0x801, 0x802, 0x803, 0x804, 0x805, 0xfc5, 0x7ed, 0x80d, 0x811, 0x812, 0x814, 0x815];

/// The visual effect EffectVisualEffect swaps for another when the client lacks frame buffer
/// effects (its options and AurCheckFrameBufferModificationsAvailable: left).
const VISUAL_NEEDS_FRAME_BUFFER: i32 = 8000;

/// Every routine `construct` answers.
pub const ROUTINES: &[&str] = &[
    "EffectAssuredHit", "EffectEntangle", "EffectDeath", "EffectKnockdown", "EffectParalyze", "EffectSleep", "EffectConfused", "EffectFrightened", "EffectStunned", "EffectRegenerate",
    "EffectAssuredDeflection", "EffectHaste", "EffectForceResisted", "EffectForceFizzle", "EffectDispelMagicAll", "EffectDisguise", "EffectTimeStop", "EffectDispelMagicBest",
    "EffectCutSceneHorrified", "EffectCutSceneParalyze", "EffectCutSceneStunned", "EffectDroidConfused", "EffectMindTrick", "EffectDroidScramble", "EffectDamage", "EffectHeal",
    "EffectVisualEffect", "EffectBeam", "EffectDamageForcePoints", "EffectHealForcePoints", "EffectPoison", "EffectAbilityIncrease", "EffectAbilityDecrease", "EffectMovementSpeedIncrease",
    "EffectMovementSpeedDecrease", "EffectForcePushTargeted", "EffectWhirlWind", "EffectBlind", "EffectLinkEffects", "SetEffectIcon", "EffectChoke", "EffectDroidStun", "EffectHorrified",
    "EffectCrush", "EffectBodyFuel", "EffectPsychicStatic", "EffectForceBody", "EffectFPRegenModifier", "EffectVPRegenModifier", "EffectFactionModifier", "EffectBlasterDeflectionIncrease",
    "EffectBlasterDeflectionDecrease", "EffectForceShield", "EffectForceResistanceIncrease", "EffectForceResistanceDecrease", "EffectFury", "EffectForceSight", "EffectTrueSeeing",
    "EffectSeeInvisible", "EffectForcePushed", "EffectACIncrease", "EffectACDecrease", "EffectSavingThrowIncrease", "EffectSavingThrowDecrease", "EffectDamageReduction",
    "EffectDamageIncrease", "EffectDamageDecrease", "EffectDamageResistance", "EffectAttackIncrease", "EffectAttackDecrease", "EffectDamageShield", "EffectSpellLevelAbsorption",
    "EffectDamageImmunityIncrease", "EffectDamageImmunityDecrease", "EffectSkillIncrease", "EffectSkillDecrease", "EffectLightsaberThrow", "EffectImmunity", "EffectTemporaryForcePoints",
    "EffectTemporaryHitpoints", "EffectForceDrain", "EffectInvisibility", "EffectConcealment", "EffectMissChance", "EffectResurrection", "EffectSpellImmunity",
    "EffectHitPointChangeWhenDying", "EffectForceJump", "EffectModifyAttacks", "MagicalEffect", "SupernaturalEffect", "ExtraordinaryEffect",
];

/// The effect the constructor `routine` makes of `args`, called by `caller`; None for a routine
/// that is not a constructor here.
pub fn construct(env: &mut dyn Env, caller: u32, routine: &str, args: &[Value]) -> Option<Answer<GameEffect>> {
    if !ROUTINES.contains(&routine) {
        return None;
    }
    Some(build(env, caller, routine, args))
}

fn build(env: &mut dyn Env, caller: u32, routine: &str, args: &[Value]) -> Answer<GameEffect> {
    use Creator::{Always, IfCreature, IfExists};
    // The shared handler of 24 simple constructors: a type and sometimes integers
    // "magical", and the caller as creator if it exists.
    let shared: Option<(u16, Vec<i32>, Option<u32>)> = match routine {
        "EffectAssuredHit" => Some((0x65, vec![], None)),
        "EffectEntangle" => Some((0x12, vec![], None)),
        "EffectDeath" => Some((kind::DEATH, vec![int(args, 0)?, int(args, 1)?, int(args, 2)?], None)),
        "EffectKnockdown" => Some((0x14, vec![], None)),
        "EffectParalyze" => Some((kind::BY_INTEGER, vec![5], None)),
        "EffectSleep" => Some((kind::BY_INTEGER, vec![6], None)),
        "EffectConfused" => Some((kind::BY_INTEGER, vec![1], None)),
        "EffectFrightened" => Some((kind::BY_INTEGER, vec![2], None)),
        "EffectStunned" => Some((kind::BY_INTEGER, vec![4], None)),
        "EffectRegenerate" => {
            let seconds = match args.get(1) {
                Some(Value::Float(v)) => *v,
                _ => return Err(Left),
            };
            Some((7, vec![int(args, 0)?, ftol(seconds as f64 * 1000.0)], None))
        }
        "EffectAssuredDeflection" => Some((0x68, vec![int(args, 0)?], None)),
        "EffectHaste" => Some((1, vec![], None)),
        // The source as its first object.
        "EffectForceResisted" => Some((0x69, vec![], Some(object(args, 0)?))),
        "EffectForceFizzle" => Some((0x6a, vec![], None)),
        "EffectDispelMagicAll" => Some((0x33, vec![], None)),
        "EffectDisguise" => Some((0x3e, vec![int(args, 0)?, 0], None)),
        "EffectTimeStop" => Some((0x40, vec![], None)),
        "EffectDispelMagicBest" => Some((0x34, vec![], None)),
        "EffectCutSceneHorrified" => Some((kind::BY_INTEGER, vec![8, 1], None)),
        "EffectCutSceneParalyze" => Some((kind::BY_INTEGER, vec![5, 1], None)),
        "EffectCutSceneStunned" => Some((kind::BY_INTEGER, vec![4, 1], None)),
        "EffectDroidConfused" => Some((kind::BY_INTEGER, vec![0x10], None)),
        "EffectMindTrick" => Some((kind::BY_INTEGER, vec![0x12], None)),
        "EffectDroidScramble" => Some((kind::BY_INTEGER, vec![0x13], None)),
        _ => None,
    };
    if let Some((effect_type, integers, source)) = shared {
        let mut e = new(env);
        if let Some(source) = source {
            e.objects[0] = source;
        }
        e.kind = effect_type;
        for (i, v) in integers.into_iter().enumerate() {
            set_integer(&mut e, i as i32, v)?;
        }
        magical(&mut e);
        give_creator(env, &mut e, caller, IfExists)?;
        return Ok(e);
    }
    match routine {
        // EffectDamage(amount, type, power): amount 0..=10000 (else 1), type 0..=0x2000
        // (else 8), power 0..=6 (else 0); 21 integers, the first 15 -1; the amount in the type's
        // slot and in slot 14, 1000 in 16, the type in 17, the power in 18; "magical", the caller
        // as creator if it exists.
        "EffectDamage" => {
            let (mut amount, mut dtype, mut power) = (int(args, 0)?, int(args, 1)?, int(args, 2)?);
            if !(0..=10_000).contains(&amount) {
                amount = 1;
            }
            if !(0..=0x2000).contains(&dtype) {
                dtype = 8;
            }
            if !(0..=6).contains(&power) {
                power = 0;
            }
            let slot = damage_slot(dtype);
            let mut e = new(env);
            magical(&mut e);
            e.kind = kind::DAMAGE;
            e.count = DAMAGE_INTEGERS as i32;
            let mut ints = vec![0; DAMAGE_INTEGERS];
            ints[..15].fill(-1);
            e.ints = Some(ints);
            set_integer(&mut e, slot, amount)?;
            set_integer(&mut e, 0xe, amount)?;
            set_integer(&mut e, 0x10, 1000)?;
            set_integer(&mut e, 0x11, dtype)?;
            set_integer(&mut e, 0x12, power)?;
            give_creator(env, &mut e, caller, IfExists)?;
            Ok(e)
        }
        // EffectHeal(amount): "magical"; below 1 an effect of no type, else the
        // amount; the caller as creator if it exists and is a creature.
        "EffectHeal" => {
            let amount = int(args, 0)?;
            let mut e = new(env);
            magical(&mut e);
            if amount >= 1 {
                e.kind = kind::HEAL;
                set_integer(&mut e, 0, amount)?;
            }
            give_creator(env, &mut e, caller, IfCreature)?;
            Ok(e)
        }
        // EffectVisualEffect(id, miss): the id and the miss flag (integers 0 and 2).
        // Allow id == 8000 (stealth shimmer; frame-buffer effects are supported natively).
        "EffectVisualEffect" => {
            let (id, miss) = (int(args, 0)?, int(args, 1)?);
            let _ = VISUAL_NEEDS_FRAME_BUFFER;
            let mut e = new(env);
            e.kind = kind::VISUAL;
            magical(&mut e);
            set_integer(&mut e, 0, id)?;
            set_integer(&mut e, 2, miss)?;
            give_creator(env, &mut e, caller, IfExists)?;
            Ok(e)
        }
        // EffectBeam(beam, effector, body part, miss): not a beam (by the id's low 16
        // bits): an effect of no type. Else the beam, body part and miss flag, the effector as
        // its object, the caller as creator whether it exists or not, "magical".
        "EffectBeam" => {
            let (beam, effector, part, miss) = (int(args, 0)?, object(args, 1)?, int(args, 2)?, int(args, 3)?);
            let mut e = new(env);
            if BEAMS.contains(&(beam as u16)) {
                e.kind = kind::BEAM;
                set_creator(env, &mut e, caller)?;
                set_integer(&mut e, 0, beam)?;
                set_integer(&mut e, 1, part)?;
                set_integer(&mut e, 2, miss)?;
                e.objects[0] = effector;
                magical(&mut e);
            }
            Ok(e)
        }
        "EffectDamageForcePoints" | "EffectHealForcePoints" => {
            let amount = int(args, 0)?;
            let mut e = new(env);
            e.kind = if routine == "EffectDamageForcePoints" { kind::FORCE_DAMAGE } else { kind::FORCE_HEAL };
            set_integer(&mut e, 0, amount)?;
            Ok(e)
        }
        // EffectPoison(type): "magical", the caller as creator whether it exists or
        // not, the poison type.
        "EffectPoison" => {
            let poison = int(args, 0)?;
            let mut e = new(env);
            magical(&mut e);
            set_creator(env, &mut e, caller)?;
            e.kind = kind::POISON;
            set_integer(&mut e, 0, poison)?;
            Ok(e)
        }
        // EffectAbilityIncrease / Decrease(ability, amount): the ability
        // (0..=5, else 0) and the amount, "magical", the caller as creator if it exists.
        "EffectAbilityIncrease" | "EffectAbilityDecrease" => {
            let (mut ability, amount) = (int(args, 0)?, int(args, 1)?);
            if !(0..=5).contains(&ability) {
                ability = 0;
            }
            let k = if routine == "EffectAbilityIncrease" { kind::ABILITY_INCREASE } else { kind::ABILITY_DECREASE };
            made(env, caller, k, &[(0, ability), (1, amount)], true, IfExists)
        }
        "EffectMovementSpeedIncrease" | "EffectMovementSpeedDecrease" => {
            let percent = int(args, 0)?;
            let k = if routine == "EffectMovementSpeedIncrease" { kind::MOVEMENT_INCREASE } else { kind::MOVEMENT_DECREASE };
            made(env, caller, k, &[(0, percent)], true, IfExists)
        }
        // EffectForcePushTargeted(location, ignore direct line): the caller as
        // creator whether it exists or not, 1 and the flag as integers, the location's position
        // as its floats (through the x87).
        "EffectForcePushTargeted" => {
            let at = args.first().and_then(|v| env.location(v)).ok_or(Left)?;
            let ignore = int(args, 1)?;
            let mut e = new(env);
            e.kind = kind::FORCE_PUSH;
            set_creator(env, &mut e, caller)?;
            set_integer(&mut e, 0, 1)?;
            set_integer(&mut e, 1, ignore)?;
            for (i, c) in at.iter().enumerate() {
                e.floats[i] = x87_float(c.to_bits());
            }
            Ok(e)
        }
        // EffectWhirlWind: type 8 with 10, nothing else.
        "EffectWhirlWind" => made(env, caller, kind::BY_INTEGER, &[(0, 10)], false, NOBODY),
        // EffectBlind: the caller as creator (twice when it exists), 16.
        "EffectBlind" => {
            let mut e = new(env);
            set_creator(env, &mut e, caller)?;
            e.kind = kind::BLIND;
            set_integer(&mut e, 0, 0x10)?;
            give_creator(env, &mut e, caller, IfExists)?;
            Ok(e)
        }
        // EffectLinkEffects(child, parent): a new link effect (type 0x28) holding the
        // two (SetLinked, which updates them while the link has no creator, duration or spell
        // yet), then "magical", the caller as creator, and the links updated again.
        "EffectLinkEffects" => {
            let child = args.first().and_then(|v| env.effect(v)).ok_or(Left)?;
            let parent = args.get(1).and_then(|v| env.effect(v)).ok_or(Left)?;
            let mut e = new(env);
            e.kind = kind::LINK;
            e.links = [Some(Box::new(child)), Some(Box::new(parent))];
            update_links(env, &mut e)?;
            magical(&mut e);
            set_creator(env, &mut e, caller)?;
            update_links(env, &mut e)?;
            Ok(e)
        }
        // SetEffectIcon(effect, icon): an icon effect (type 67) and a link, both copy
        // constructed from the effect (its id, subtype, timing, creator and spell, its number of
        // integers), each given the flag and the caller as creator; the icon number as the icon
        // effect's first integer. The link holds the icon effect and the effect (so both take
        // the link's values) and is what is pushed. No effect id is taken.
        "SetEffectIcon" => {
            let effect = args.first().and_then(|v| env.effect(v)).ok_or(Left)?;
            let icon_number = int(args, 1)?;
            let mut icon = game_effect::copy_constructed(&effect).ok_or(Left)?;
            icon.kind = kind::ICON;
            icon.with_id = 1;
            set_creator(env, &mut icon, caller)?;
            set_integer(&mut icon, 0, icon_number)?;
            let mut link = game_effect::copy_constructed(&effect).ok_or(Left)?;
            link.kind = kind::LINK;
            link.with_id = 1;
            set_creator(env, &mut link, caller)?;
            link.links = [Some(Box::new(icon)), Some(Box::new(effect))];
            update_links(env, &mut link)?;
            Ok(link)
        }
        // Type 8 with one integer and nothing else (EffectChoke 7, EffectDroidStun 3,
        // EffectHorrified 8, EffectCrush 0xf), and the bare ones (EffectBodyFuel 0x62,
        // EffectPsychicStatic 0x63).
        "EffectChoke" => made(env, caller, 8, &[(0, 7)], false, NOBODY),
        "EffectDroidStun" => made(env, caller, 8, &[(0, 3)], false, NOBODY),
        "EffectHorrified" => made(env, caller, 8, &[(0, 8)], false, NOBODY),
        "EffectCrush" => made(env, caller, 8, &[(0, 0xf)], false, NOBODY),
        "EffectBodyFuel" => made(env, caller, 0x62, &[], false, NOBODY),
        "EffectPsychicStatic" => made(env, caller, 0x63, &[], false, NOBODY),
        // One effect type with the int argument as its integer and nothing checked.
        "EffectForceBody" => made(env, caller, 0x6e, &[(0, int(args, 0)?)], false, IfExists),
        "EffectFPRegenModifier" => made(env, caller, 0x70, &[(0, int(args, 0)?)], false, IfExists),
        "EffectVPRegenModifier" => made(env, caller, 0x71, &[(0, int(args, 0)?)], false, IfExists),
        "EffectFactionModifier" => made(env, caller, 0x73, &[(0, int(args, 0)?)], false, IfExists),
        "EffectBlasterDeflectionIncrease" => made(env, caller, 0x5c, &[(0, int(args, 0)?)], false, NOBODY),
        "EffectBlasterDeflectionDecrease" => made(env, caller, 0x5d, &[(0, int(args, 0)?)], false, NOBODY),
        "EffectForceShield" => made(env, caller, 0x6b, &[(0, int(args, 0)?)], false, Always),
        "EffectForceResistanceIncrease" => made(env, caller, 0x21, &[(0, int(args, 0)?)], true, Always),
        "EffectForceResistanceDecrease" => made(env, caller, 0x22, &[(0, int(args, 0)?)], true, Always),
        // No arguments.
        "EffectFury" => made(env, caller, 0x6f, &[], false, IfExists),
        "EffectForceSight" => made(env, caller, 0x72, &[], false, IfExists),
        "EffectTrueSeeing" => made(env, caller, 0x48, &[], true, Always),
        "EffectSeeInvisible" => made(env, caller, 0x46, &[], true, Always),
        "EffectForcePushed" => made(env, caller, 0x3c, &[], false, Always),
        // EffectACIncrease / Decrease(value, modify type, damage type):
        // the modify type (0-4, else 0), the value, any race, the damage type at integer 5.
        "EffectACIncrease" | "EffectACDecrease" => {
            let (value, mut modify, damage) = (int(args, 0)?, int(args, 1)?, int(args, 2)?);
            if !(0..=4).contains(&modify) {
                modify = 0;
            }
            let race = env.any_race()?;
            let k = if routine == "EffectACIncrease" { 0x30 } else { 0x31 };
            made(env, caller, k, &[(0, modify), (1, value), (2, race), (5, damage)], true, IfExists)
        }
        // EffectSavingThrowIncrease / Decrease(save, value, save type): the
        // value, the save (0-3, else 0), the save type, any race.
        "EffectSavingThrowIncrease" | "EffectSavingThrowDecrease" => {
            let (mut save, value, save_type) = (int(args, 0)?, int(args, 1)?, int(args, 2)?);
            if !(0..=3).contains(&save) {
                save = 0;
            }
            let race = env.any_race()?;
            let k = if routine == "EffectSavingThrowIncrease" { 0x1a } else { 0x1b };
            made(env, caller, k, &[(0, value), (1, save), (2, save_type), (3, race)], true, IfExists)
        }
        // EffectDamageReduction(amount, power, limit): the amount (at least 0), the
        // power (0-6, else 0), the limit (at least 0).
        "EffectDamageReduction" => {
            let (amount, mut power, limit) = (int(args, 0)?, int(args, 1)?, int(args, 2)?);
            if !(0..=6).contains(&power) {
                power = 0;
            }
            made(env, caller, 0xc, &[(0, amount.max(0)), (1, power), (2, limit.max(0))], true, IfExists)
        }
        // EffectDamageIncrease / Decrease(bonus, damage type): the bonus
        // (1-10, else 0), the damage type, any race.
        "EffectDamageIncrease" | "EffectDamageDecrease" => {
            let (mut bonus, dtype) = (int(args, 0)?, int(args, 1)?);
            if !(1..=10).contains(&bonus) {
                bonus = 0;
            }
            let race = env.any_race()?;
            let k = if routine == "EffectDamageIncrease" { 0xd } else { 0xe };
            made(env, caller, k, &[(0, bonus), (1, damage_type(dtype)), (2, race)], true, IfExists)
        }
        // EffectDamageResistance(damage type, amount, limit).
        "EffectDamageResistance" => {
            let (dtype, amount, limit) = (int(args, 0)?, int(args, 1)?, int(args, 2)?);
            made(env, caller, 2, &[(0, damage_type(dtype)), (1, amount), (2, limit)], true, IfExists)
        }
        // EffectAttackIncrease / Decrease(bonus, modifier type): the bonus
        // the modifier type (0-7, else 0), any race.
        "EffectAttackIncrease" | "EffectAttackDecrease" => {
            let (bonus, mut modifier) = (int(args, 0)?, int(args, 1)?);
            if !(0..=7).contains(&modifier) {
                modifier = 0;
            }
            let race = env.any_race()?;
            let k = if routine == "EffectAttackIncrease" { 0xa } else { 0xb };
            made(env, caller, k, &[(0, bonus), (1, modifier), (2, race)], true, IfExists)
        }
        // EffectDamageShield(amount, random bonus, damage type): the amount
        // (0-10000, else 1), the bonus (1-10, else 0), the damage type.
        "EffectDamageShield" => {
            let (mut amount, mut bonus, dtype) = (int(args, 0)?, int(args, 1)?, int(args, 2)?);
            if !(0..=10000).contains(&amount) {
                amount = 1;
            }
            if !(1..=10).contains(&bonus) {
                bonus = 0;
            }
            made(env, caller, 0x3d, &[(0, amount), (1, bonus), (2, damage_type(dtype))], true, Always)
        }
        // EffectSpellLevelAbsorption(max level, total, school): for a level -1..=9
        // type 0x41, "magical", the caller as creator, the three; else type 0. Either way
        // integer 3 is 1 when the total is 0.
        "EffectSpellLevelAbsorption" => {
            let (level, total, school) = (int(args, 0)?, int(args, 1)?, int(args, 2)?);
            let unlimited = (3, (total == 0) as i32);
            if (-1..=9).contains(&level) {
                made(env, caller, 0x41, &[(0, level), (1, total), (2, school), unlimited], true, Always)
            } else {
                made(env, caller, 0, &[unlimited], false, NOBODY)
            }
        }
        "EffectDamageImmunityIncrease" | "EffectDamageImmunityDecrease" => {
            let (dtype, percent) = (int(args, 0)?, int(args, 1)?);
            let increase = routine == "EffectDamageImmunityIncrease";
            let percent = if increase { percent.clamp(0, 100) } else { percent.clamp(-100, 100) };
            made(env, caller, if increase { 0x10 } else { 0x11 }, &[(0, damage_type(dtype)), (1, percent)], true, Always)
        }
        // EffectSkillIncrease / Decrease(skill, value): for a skill 1..count
        // (0 counts as invalid in this build) or 0xff, the skill, the value and any race, else
        // type 0.
        "EffectSkillIncrease" | "EffectSkillDecrease" => {
            let (skill, value) = (int(args, 0)?, int(args, 1)?);
            let count = env.skill_count()?;
            if (skill < 1 || count <= skill) && skill != 0xff {
                return made(env, caller, 0, &[], true, IfExists);
            }
            let race = env.any_race()?;
            let k = if routine == "EffectSkillIncrease" { 0x37 } else { 0x38 };
            made(env, caller, k, &[(0, skill), (1, value), (2, race)], true, IfExists)
        }
        // EffectLightsaberThrow(target 1, 2, 3, advanced): type 100, the three
        // targets as its objects (the advanced flag unused).
        "EffectLightsaberThrow" => {
            let targets = [object(args, 0)?, object(args, 1)?, object(args, 2)?];
            int(args, 3)?;
            let mut e = new(env);
            e.kind = 100;
            e.objects[..3].copy_from_slice(&targets);
            Ok(e)
        }
        // EffectImmunity(immunity): the immunity (0..=0x22) and any race.
        "EffectImmunity" => {
            let immunity = int(args, 0)?.clamp(0, 0x22);
            let race = env.any_race()?;
            made(env, caller, 0x16, &[(0, immunity), (1, race)], true, Always)
        }
        // EffectTemporaryForcePoints, EffectTemporaryHitpoints
        // EffectForceDrain: "magical"; for an amount of 1 or
        // more the type and the amount, else type 0; creator if the caller exists (and for the
        // first two is a creature).
        "EffectTemporaryForcePoints" | "EffectTemporaryHitpoints" | "EffectForceDrain" => {
            let amount = int(args, 0)?;
            let (k, creator) = match routine {
                "EffectTemporaryForcePoints" => (0x5b, IfCreature),
                "EffectTemporaryHitpoints" => (0xf, IfCreature),
                _ => (0x5a, IfExists),
            };
            let mut e = new(env);
            magical(&mut e);
            if amount >= 1 {
                e.kind = k;
                if k == 0x5a {
                    e.count = 1;
                    e.ints = Some(vec![0]);
                }
                set_integer(&mut e, 0, amount)?;
            }
            give_creator(env, &mut e, caller, creator)?;
            Ok(e)
        }
        // EffectInvisibility(type): for 1, 2 or 4, the caller as creator, type 0x2f
        // "magical", the type and any race; else type 0.
        "EffectInvisibility" => {
            let t = int(args, 0)?;
            if !matches!(t, 1 | 2 | 4) {
                return made(env, caller, 0, &[], false, NOBODY);
            }
            let race = env.any_race()?;
            made(env, caller, 0x2f, &[(0, t), (1, race)], true, Always)
        }
        // EffectConcealment(percent) and EffectMissChance(percent): for
        // 1..=100, the caller as creator, "magical", type 0x4c, the percent and any race
        // (concealment) or 0 (miss chance); else type 0.
        "EffectConcealment" | "EffectMissChance" => {
            let percent = int(args, 0)?;
            if !(1..=100).contains(&percent) {
                return made(env, caller, 0, &[], false, NOBODY);
            }
            let second = if routine == "EffectConcealment" { env.any_race()? } else { 0 };
            made(env, caller, 0x4c, &[(0, percent), (1, second)], true, Always)
        }
        // EffectResurrection(hit points): type 4, "magical", the amount.
        "EffectResurrection" => made(env, caller, 4, &[(0, int(args, 0)?)], true, IfExists),
        // EffectSpellImmunity(spell): for -1..=the spell count (the game's off-by-one)
        // type 0x32, "magical", the caller as creator, the spell; else type 0.
        "EffectSpellImmunity" => {
            let spell = int(args, 0)?;
            if spell < -1 || spell > env.spell_count()? {
                return made(env, caller, 0, &[], false, NOBODY);
            }
            made(env, caller, 0x32, &[(0, spell)], true, Always)
        }
        // EffectHitPointChangeWhenDying(change): for a change other than 0.0 (NaN
        // too), the caller as creator, type 0x39, the duration bits cleared, the change as its
        // first float (through the x87); else type 0.
        "EffectHitPointChangeWhenDying" => {
            let change = float_bits(args, 0)?;
            if f32::from_bits(change) == 0.0 {
                return made(env, caller, 0, &[], false, NOBODY);
            }
            let mut e = new(env);
            set_creator(env, &mut e, caller)?;
            e.kind = 0x39;
            e.subtype &= !game_effect::DURATION_BITS;
            e.floats[0] = x87_float(change);
            Ok(e)
        }
        // EffectForceJump(target, advanced): type 0x66, the target as its first
        // object, the flag as its first integer, the caller as creator.
        "EffectForceJump" => {
            let (target, advanced) = (object(args, 0)?, int(args, 1)?);
            let mut e = new(env);
            e.kind = 0x66;
            e.objects[0] = target;
            set_integer(&mut e, 0, advanced)?;
            set_creator(env, &mut e, caller)?;
            Ok(e)
        }
        // EffectModifyAttacks(attacks): below 6, type 0x2c, the caller as creator
        // "magical", the number; else type 0.
        "EffectModifyAttacks" => {
            let attacks = int(args, 0)?;
            if attacks >= 6 {
                return made(env, caller, 0, &[], false, NOBODY);
            }
            made(env, caller, 0x2c, &[(0, attacks)], true, Always)
        }
        // MagicalEffect / SupernaturalEffect / ExtraordinaryEffect(effect): the effect
        // (the VM's copy: no new id) with its kind bits 8 / 0x10 / 0x18, its links updated if it
        // is a link.
        "MagicalEffect" | "SupernaturalEffect" | "ExtraordinaryEffect" => {
            let bits = match routine {
                "MagicalEffect" => 8,
                "SupernaturalEffect" => 0x10,
                _ => 0x18,
            };
            let mut e = args.first().and_then(|v| env.effect(v)).ok_or(Left)?;
            e.subtype = e.subtype & !KIND_BITS | bits;
            if e.kind == kind::LINK {
                update_links(env, &mut e)?;
            }
            Ok(e)
        }
        _ => Err(Left),
    }
}

/// Nobody (the runtime `Creator::None`).
const NOBODY: Creator = Creator::None;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::INVALID;

    /// A world with one creature (id 5, casting spell 7) and one effect held at handle 1.
    struct World {
        counter: u64,
        held: Option<GameEffect>,
    }

    impl Env for World {
        fn effect_counter(&mut self) -> &mut u64 {
            &mut self.counter
        }
        fn creator_and_spell(&self, id: u32, spell: i32) -> Answer<(u32, i32)> {
            Ok((id, if id == 5 { 7 } else { spell }))
        }
        fn object_exists(&self, id: u32) -> bool {
            id == 5 || id == 6
        }
        fn is_creature(&self, id: u32) -> bool {
            id == 5
        }
        fn any_race(&self) -> Answer<i32> {
            Ok(30)
        }
        fn skill_count(&self) -> Answer<i32> {
            Ok(8)
        }
        fn spell_count(&self) -> Answer<i32> {
            Ok(200)
        }
        fn effect(&self, value: &Value) -> Option<GameEffect> {
            matches!(value, Value::Engine(0, 1)).then(|| self.held.clone()).flatten()
        }
        fn location(&self, _: &Value) -> Option<[f32; 3]> {
            Some([1.0, 2.0, 3.0])
        }
    }

    fn world() -> World {
        World { counter: 40, held: None }
    }

    fn make(w: &mut World, caller: u32, routine: &str, args: &[Value]) -> GameEffect {
        construct(w, caller, routine, args).expect("a constructor").expect("an answer")
    }

    #[test]
    fn damage_types_land_in_the_games_slots() {
        // Powers of two: round half to even after adding 0.5.
        let slots: Vec<i32> = (0..14).map(|k| damage_slot(1 << k)).collect();
        assert_eq!(slots, [0, 2, 2, 4, 4, 6, 6, 7, 8, 10, 10, 11, 12, 14]);
        assert_eq!([damage_slot(3), damage_slot(5), damage_slot(9), damage_slot(1000)], [2, 3, 4, 10]);
        // Type 0: log10(0) is -inf, the integer indefinite, whose slot wraps to 0.
        assert_eq!(damage_slot(0), i32::MIN);
        let mut e = GameEffect::new(0, 1);
        e.ints = Some(vec![0; DAMAGE_INTEGERS]);
        set_integer(&mut e, i32::MIN, 7).unwrap();
        assert_eq!(e.int(0), Some(7));
        assert!(set_integer(&mut e, 21, 1).is_err());
        assert!(set_integer(&mut e, -1, 1).is_err());
    }

    #[test]
    fn damage_has_21_integers_and_the_caller_as_creator() {
        let mut w = world();
        let e = make(&mut w, 5, "EffectDamage", &[Value::Int(12), Value::Int(8), Value::Int(2)]);
        assert_eq!((e.kind, e.id, e.creator, e.spell, e.subtype & KIND_BITS), (0x26, 40, 5, 7, 8));
        let ints = e.ints.clone().unwrap();
        assert_eq!(ints.len(), 21);
        // Type 8's slot is 4; the amount also in slot 14; 1000, the type and the power after.
        assert_eq!(&ints[..15], &[-1, -1, -1, -1, 12, -1, -1, -1, -1, -1, -1, -1, -1, -1, 12]);
        assert_eq!(&ints[16..19], &[1000, 8, 2]);
        assert_eq!(w.counter, 41, "the id was taken");
        // Out of range arguments become 1, 8 and 0.
        let e = make(&mut w, 99, "EffectDamage", &[Value::Int(-4), Value::Int(0x4000), Value::Int(9)]);
        let ints = e.ints.unwrap();
        assert_eq!((ints[4], ints[14], ints[17], ints[18]), (1, 1, 8, 0));
        assert_eq!(e.creator, INVALID, "no caller, no creator");
    }

    #[test]
    fn creators_follow_each_handler() {
        let mut w = world();
        // EffectHeal: only a creature; below 1 no type.
        assert_eq!(make(&mut w, 5, "EffectHeal", &[Value::Int(5)]).creator, 5);
        assert_eq!(make(&mut w, 6, "EffectHeal", &[Value::Int(5)]).creator, INVALID);
        let none = make(&mut w, 5, "EffectHeal", &[Value::Int(0)]);
        assert_eq!((none.kind, none.subtype & KIND_BITS), (0, 8));
        // EffectPoison: whether it exists or not.
        assert_eq!(make(&mut w, 99, "EffectPoison", &[Value::Int(3)]).creator, 99);
        // EffectVisualEffect: if it exists.
        let v = make(&mut w, 6, "EffectVisualEffect", &[Value::Int(1000), Value::Int(1)]);
        assert_eq!((v.kind, v.creator, v.int(0), v.int(2)), (0x1e, 6, Some(1000), Some(1)));
        let v8000 = make(&mut w, 6, "EffectVisualEffect", &[Value::Int(8000), Value::Int(0)]);
        assert_eq!((v8000.kind, v8000.int(0)), (0x1e, Some(8000)));
        // EffectBeam: not a beam is an effect of no type.
        assert_eq!(make(&mut w, 5, "EffectBeam", &[Value::Int(1), Value::Object(6), Value::Int(0), Value::Int(0)]).kind, 0);
        let b = make(&mut w, 5, "EffectBeam", &[Value::Int(0x7f5), Value::Object(6), Value::Int(1), Value::Int(0)]);
        assert_eq!((b.kind, b.objects[0], b.int(1)), (0x20, 6, Some(1)));
    }

    #[test]
    fn the_shared_constructors_set_the_type_and_integers() {
        let mut w = world();
        let e = make(&mut w, 5, "EffectParalyze", &[]);
        assert_eq!((e.kind, e.int(0), e.creator, e.subtype & KIND_BITS), (8, Some(5), 5, 8));
        let e = make(&mut w, 5, "EffectCutSceneStunned", &[]);
        assert_eq!((e.int(0), e.int(1)), (Some(4), Some(1)));
        let e = make(&mut w, 5, "EffectRegenerate", &[Value::Int(2), Value::Float(6.5)]);
        assert_eq!((e.kind, e.int(0), e.int(1)), (7, Some(2), Some(6500)));
        let e = make(&mut w, 5, "EffectForceResisted", &[Value::Object(6)]);
        assert_eq!((e.kind, e.objects[0]), (0x69, 6));
        assert!(construct(&mut w, 5, "GetNPCAIStyle", &[]).is_none());
    }

    #[test]
    fn a_link_takes_the_caller_and_passes_it_down() {
        let mut w = world();
        let a = make(&mut w, 99, "EffectParalyze", &[]);
        let b = make(&mut w, 99, "EffectBlasterDeflectionIncrease", &[Value::Int(3)]);
        let (a_id, b_id) = (a.id, b.id);
        w.held = Some(a);
        let child = Value::Engine(0, 1);
        let link = make(&mut w, 5, "EffectLinkEffects", &[child.clone(), child.clone()]);
        assert_eq!((link.kind, link.creator, link.spell, link.subtype & KIND_BITS), (0x28, 5, 7, 8));
        for l in link.links.iter().flatten() {
            assert_eq!((l.creator, l.spell, l.id, l.subtype & KIND_BITS), (5, 7, link.id, 8));
        }
        assert_ne!(link.id, a_id);
        let _ = b_id;
        // SetEffectIcon takes no id: the link keeps the effect's, with the icon beside it.
        w.held = Some(b.clone());
        let before = w.counter;
        let icon = make(&mut w, 5, "SetEffectIcon", &[child, Value::Int(42)]);
        assert_eq!((icon.kind, icon.id, icon.with_id), (0x28, b.id, 1));
        assert_eq!(w.counter, before);
        let first = icon.links[0].as_ref().unwrap();
        assert_eq!((first.kind, first.int(0), first.creator), (0x43, Some(42), 5));
        assert_eq!(icon.links[1].as_ref().unwrap().kind, b.kind);
    }

    #[test]
    fn range_checked_arguments_fall_back() {
        let mut w = world();
        let e = make(&mut w, 5, "EffectAbilityDecrease", &[Value::Int(9), Value::Int(4)]);
        assert_eq!((e.kind, e.int(0), e.int(1)), (0x25, Some(0), Some(4)));
        let e = make(&mut w, 5, "EffectSkillIncrease", &[Value::Int(0), Value::Int(2)]);
        assert_eq!(e.kind, 0, "skill 0 is invalid in this build");
        let e = make(&mut w, 5, "EffectSkillIncrease", &[Value::Int(0xff), Value::Int(2)]);
        assert_eq!((e.kind, e.int(2)), (0x37, Some(30)));
        let e = make(&mut w, 5, "EffectSpellImmunity", &[Value::Int(201)]);
        assert_eq!(e.kind, 0);
        let e = make(&mut w, 5, "EffectSpellImmunity", &[Value::Int(200)]);
        assert_eq!(e.kind, 0x32);
        let e = make(&mut w, 5, "EffectSpellLevelAbsorption", &[Value::Int(12), Value::Int(0), Value::Int(1)]);
        assert_eq!((e.kind, e.int(3)), (0, Some(1)));
        let e = make(&mut w, 5, "EffectForcePushTargeted", &[Value::Engine(2, 1), Value::Int(1)]);
        assert_eq!((e.kind, e.floats), (0x3c, [1f32.to_bits(), 2f32.to_bits(), 3f32.to_bits(), 0]));
    }
}
