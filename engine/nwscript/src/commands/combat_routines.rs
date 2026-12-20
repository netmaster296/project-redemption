//! - **TouchAttackMelee / TouchAttackRanged** (146 / 147): pops the target, then (argc above 1) the
//! display-feedback flag (default 1). GetGameObject of the target, then of OBJECT_SELF; when either
//! is missing nothing is rolled and no feedback is sent (result 0). For a caller that is a creature:
//! - a target that is no creature: 1 for a door (type 10) or a placeable (9), else 0, nothing rolled
//! - a creature: the caller's GetMeleeAttackBonus(0, 1, 1, 0) (melee) or GetRangedAttackBonus(0, 1
//! 1), the target's GetArmorClassVersus(caller, 1) (a short), RollDice(1, 20); then
//! on the caller (tsl-combat's resolve_deflection): deflected, result 0
//! and the current attack's and bytes go into the feedback; else a natural 1
//! misses (0), a roll plus bonus below the armor class misses unless it is a 20, a 20 rolls
//! again (confirm: plus bonus at least the armor class 2, else 1), anything else hits (1).
//!
//! With the flag 1: a CSWSCCMessageData (new, 0x34) with object 0 the caller, object 1 the
//! target, integer 0 the bonus, 1 the roll, 2 the outcome (4 a miss, or the deflection's result
//! with its byte as integer 4; 1 hit, 2 critical) and for the ranged routine integer 3 = 1
//! sent (SendServerToPlayerCCMessage, major 0xd) to the caller's client, then the target's, then
//! freed. The result is pushed (a failed push is -2000). Where the caller is no creature the
//! bonus and roll in the message are the game's uninitialised stack (None here).
//! - **GetReflexAdjustedDamage** (299): with argc 4 the pops are (object target, int damage, int save
//! type, object versus) and the DC is 0; otherwise (int damage, object target, int DC, int save
//! type, object versus). For a creature target: CSWSCreature::SavingThrowRoll(2, DC's low 16
//! bits, the type's low byte, versus, 1, 0, 0); made: damage 0 with the feat 0x7d (Evasion)
//! else damage / 2 (truncated toward zero), and an instant effect (CGameEffect(1), duration bits
//! 0, SetCreator(versus), type 30, integer 0 = 4000) applied to the target
//! (CSWSObject::ApplyEffect(effect, 0, 0)). The damage is pushed (-2000 for a failed push).

use super::presentation::{Done, POP_FAILED, Stack};
use super::script_routines::Handler;
use crate::vm::Value;

/// The routines.
pub mod routine {
    pub const TOUCH_ATTACK_MELEE: u16 = 146;
    pub const TOUCH_ATTACK_RANGED: u16 = 147;
    pub const GET_REFLEX_ADJUSTED_DAMAGE: u16 = 299;
}

/// (address, size, routines, 0xfffff82f immediates, 0xfffff830 immediates, what)
pub const HANDLERS: &[Handler] = &[
    Handler { address: 0x006710d0, size: 1417, routines: &[146, 147], pop_codes: 2, push_codes: 1, name: "TouchAttackMelee / TouchAttackRanged" },
    Handler { address: 0x00687a00, size: 683, routines: &[299], pop_codes: 9, push_codes: 1, name: "GetReflexAdjustedDamage" },
];

/// The CC message's major type (0xd) and the feedback's.
pub const CC_MAJOR: u8 = 0xd;
/// The object types a touch attack on something that is no creature hits.
pub const PLACEABLE: u8 = 9;
pub const DOOR: u8 = 10;
/// GetReflexAdjustedDamage: the save (2, reflex), the feat that clears the damage (0x7d, Evasion)
/// the effect's type, its duration word and integer.
pub const SAVE_REFLEX: u8 = 2;
pub const FEAT_EVASION: u16 = 0x7d;
pub const REFLEX_EFFECT_TYPE: u16 = 30;
pub const REFLEX_EFFECT_DURATION: u16 = 0;
pub const REFLEX_EFFECT_INT: i32 = 4000;

/// A CSWCCMessageData as the handler fills it, in the order of its Set* calls: (index, value)
/// None for a value the engine takes from uninitialised stack.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CcMessage {
    pub objects: Vec<(u32, u32)>,
    pub ints: Vec<(u32, Option<i32>)>,
}

/// What the handlers do, in the game's order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CombatCall {
    /// CServerExoApp::GetSWSMessage -> SendServerToPlayerCCMessage(player, major, message, 0).
    SendCc { player: u32, major: u8, message: CcMessage },
    /// The reflex save's instant effect on `creature` (type 30, integer 0 = 4000, from `creator`).
    ReflexEffect { creature: u32, creator: u32 },
}

/// What the handlers ask the game, each one of its functions.
pub trait CombatEnv {
    /// The commands' +8: OBJECT_SELF.
    fn caller(&self) -> u32;
    /// CGameObjectArray::GetGameObject: None when it fails, else the type byte (+8) and whether
    /// AsSWSCreature is not null.
    fn game_object(&mut self, id: u32) -> Option<(u8, bool)>;
    /// CSWSCreatureStats::GetMeleeAttackBonus(0, 1, 1, 0) on the creature's stats.
    fn melee_attack_bonus(&mut self, creature: u32) -> i32;
    /// CSWSCreatureStats::GetRangedAttackBonus(0, 1, 1) on the creature's stats.
    fn ranged_attack_bonus(&mut self, creature: u32) -> i32;
    /// CSWSCreatureStats::GetArmorClassVersus(attacker, 1) on the target's stats (a short).
    fn armor_class_versus(&mut self, target: u32, attacker: u32) -> i16;
    /// CSWRules::RollDice(1, 20).
    fn roll_d20(&mut self) -> u16;
    /// on the attacker: nonzero when the target deflected.
    fn resolve_deflection(&mut self, attacker: u32, target: u32) -> u32;
    fn current_attack_bytes(&mut self, attacker: u32) -> (u8, u8);
    /// CServerExoApp::GetClientObjectByObjectId(id)'s +4 (its player id), None for no client.
    fn client_player(&mut self, id: u32) -> Option<u32>;
    /// CServerExoApp::GetCreatureByGameObjectID is not null.
    fn is_creature(&mut self, id: u32) -> bool;
    /// CSWSCreature::SavingThrowRoll(save, dc, kind, versus, 1, 0, 0): nonzero when made.
    fn saving_throw(&mut self, creature: u32, save: u8, dc: u16, kind: u8, versus: u32) -> u8;
    /// CSWSCreatureStats::HasFeat(feat) on the creature's stats.
    fn has_feat(&mut self, creature: u32, feat: u16) -> bool;
    /// Make the call.
    fn call(&mut self, call: CombatCall);
}

fn pop<T>(v: Option<T>) -> Result<T, Done> {
    v.ok_or(Done { code: POP_FAILED, push: None })
}

fn pushed(v: i32) -> Done {
    Done { code: 0, push: Some(Value::Int(v)) }
}

/// Run the handler of `routine`: None for a routine this module does not hold.
pub fn run(routine: u16, argc: i32, stack: &mut dyn Stack, env: &mut dyn CombatEnv) -> Option<Done> {
    let r = match routine {
        routine::TOUCH_ATTACK_MELEE | routine::TOUCH_ATTACK_RANGED => touch_attack(routine, argc, stack, env),
        routine::GET_REFLEX_ADJUSTED_DAMAGE => reflex_adjusted_damage(argc, stack, env),
        _ => return None,
    };
    Some(r.unwrap_or_else(|d| d))
}

fn touch_attack(routine: u16, argc: i32, stack: &mut dyn Stack, env: &mut dyn CombatEnv) -> Result<Done, Done> {
    let target = pop(stack.object())?;
    let feedback = if argc >= 2 { pop(stack.int())? } else { 1 };
    let mut result = 0;
    let mut bonus: Option<i32> = None;
    let mut roll: Option<i32> = None;
    let mut deflection: (u8, u8) = (0, 0);
    let me = env.caller();
    let found = match env.game_object(target) {
        Some(t) => env.game_object(me).map(|m| (t, m)),
        None => None,
    };
    let feedback = match found {
        None => 0,
        Some(((target_kind, target_creature), (_, me_creature))) => {
            if me_creature {
                if !target_creature {
                    if target_kind == DOOR || target_kind == PLACEABLE {
                        result = 1;
                    }
                } else {
                    let b = if routine == routine::TOUCH_ATTACK_MELEE { env.melee_attack_bonus(me) } else { env.ranged_attack_bonus(me) };
                    bonus = Some(b);
                    let ac = env.armor_class_versus(target, me) as i32;
                    let d20 = env.roll_d20() as i32;
                    roll = Some(d20);
                    if env.resolve_deflection(me, target) != 0 {
                        result = 0;
                        deflection = env.current_attack_bytes(me);
                    } else if d20 == 1 || (d20.wrapping_add(b) < ac && d20 != 20) {
                        // A natural 1, or below the armor class and not a 20.
                        result = 0;
                    } else if d20 == 20 {
                        let confirm = env.roll_d20() as i32;
                        result = if confirm.wrapping_add(b) < ac { 1 } else { 2 };
                    } else {
                        result = 1;
                    }
                }
            }
            feedback
        }
    };
    if feedback == 1 {
        let mut message = CcMessage { objects: vec![(0, me), (1, target)], ints: vec![(0, bonus), (1, roll)] };
        match result {
            0 => {
                if deflection.0 == 0 {
                    message.ints.push((2, Some(4)));
                } else {
                    message.ints.push((2, Some(deflection.0 as i32)));
                    message.ints.push((4, Some(deflection.1 as i32)));
                }
            }
            1 => message.ints.push((2, Some(1))),
            _ => message.ints.push((2, Some(2))),
        }
        if routine == routine::TOUCH_ATTACK_RANGED {
            message.ints.push((3, Some(1)));
        }
        for id in [me, target] {
            if let Some(player) = env.client_player(id) {
                env.call(CombatCall::SendCc { player, major: CC_MAJOR, message: message.clone() });
            }
        }
    }
    Ok(pushed(result))
}

fn reflex_adjusted_damage(argc: i32, stack: &mut dyn Stack, env: &mut dyn CombatEnv) -> Result<Done, Done> {
    let (mut damage, target, dc, kind, versus);
    if argc == 4 {
        target = pop(stack.object())?;
        damage = pop(stack.int())?;
        kind = pop(stack.int())?;
        versus = pop(stack.object())?;
        dc = 0;
    } else {
        damage = pop(stack.int())?;
        target = pop(stack.object())?;
        dc = pop(stack.int())?;
        kind = pop(stack.int())?;
        versus = pop(stack.object())?;
    }
    if env.is_creature(target) && env.saving_throw(target, SAVE_REFLEX, dc as u16, kind as u8, versus) != 0 {
        damage = if env.has_feat(target, FEAT_EVASION) { 0 } else { damage / 2 };
        env.call(CombatCall::ReflexEffect { creature: target, creator: versus });
    }
    Ok(pushed(damage))
}

#[cfg(test)]
mod tests;
