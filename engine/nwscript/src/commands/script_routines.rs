//! - **SuppressStatusSummaryEntry**: pops the number (a failed pop is -2000); the
//! client's in-game GUI,.
//! - **ActionEquipMostDamagingRanged**: pops the target; when OBJECT_SELF is a
//! creature and on it answers 0, on it.
//! - **SetForcePowerUnsuccessful**: pops two objects; the second's creature takes
//! the first. nwscript.nss passes (int, object): the first pop finds the int and fails
//! (creature_routines' FORCE_POWER_UNSUCCESSFUL_FAILS), so a real script always ends here.
//! - **ChangeObjectAppearance**: pops the object, then the appearance
//! (no check for none: an id that is no object is left to the game), AsSWSCreature; a creature's
//! - **GetIsWeaponEffective**: pops the target, then the flag; OBJECT_SELF's
//! creature answers, 0 for no creature; pushed (a failed push is -2000).
//! - **ResetCreatureAILevel**: pops the object; one of type byte 5 whose
//! AsSWSCreature is not null: CServerAIMaster::SetAILevel.
//! - **CutsceneMove**: pops the target, a vector, a number; OBJECT_SELF's creature:
//! - **CutsceneAttack**: pops the target and three numbers; OBJECT_SELF's creature:
//! - **SetLightsaberPowered**: pops the object and three numbers; the client's
//! creature for it (ServerToClientObjectId, then the client's GetCreatureByGameObjectID):
//! (the client's alone).
//! - **ActionUnlockObject** / **ActionLockObject**: pops the target
//! OBJECT_SELF's object, when it has a CSWSObject: AddUnlockObjectAction(target, OBJECT_INVALID
//! 0) / AddLockObjectAction(target) (tsl-actions' object_adders).
//! - **DetonateMine**: pops the object; (no check for none), and when
//! it is a trigger: SetFadeOutTime(1) on it, then an AI event 11 to it
//! from OBJECT_SELF now (AddEventDeltaTime(0, 0, self, id, 11, 0)).
//! - **ForceHeartbeat**: pops the object; found (GetGameObject 0) and a creature:
//! RunScript through the RunScript wrapper
//! then on it.
//! - **SetFakeCombatState**: pops the object, then the flag; a creature (the
//! object's AsSWSCreature, fields read on the object): flag set and ( is 0 or the combat
//! state is not 1): SetCombatState(1, 2, 1); flag 0 and the state 2: SetCombatState(0, 2, 0).
//! - **GrantFeat** / **GrantSpell**: pops the number, then the creature
//! CSWSCreatureStats::AddFeat(number as a word) / (the last class slot
//! number) on its stats.
//! - **ActionUseFeat**: pops the feat, then the target; OBJECT_SELF found, a
//! creature, in an area: CSWSCreature::UseFeat(feat as a word, 0, target, the area's id).
//! - **ActionUseSkill**: pops the skill, the target, then the sub-skill when argc > 2
//! (else 0) and the item when argc > 3 (else OBJECT_INVALID); OBJECT_SELF found, a creature, in an
//! area: CSWSCreature::UseSkill(skill byte, sub-skill byte, target, &(0, 0, 0), the area's id, item, 0).

use super::presentation::{Done, POP_FAILED, PUSH_FAILED, Stack};
use crate::vm::Value;

use super::INVALID;

/// The routines.
pub mod routine {
    pub const SUPPRESS_STATUS_SUMMARY_ENTRY: u16 = 763;
    pub const ACTION_EQUIP_MOST_DAMAGING_RANGED: u16 = 400;
    pub const SET_FORCE_POWER_UNSUCCESSFUL: u16 = 731;
    pub const CHANGE_OBJECT_APPEARANCE: u16 = 850;
    pub const GET_IS_WEAPON_EFFECTIVE: u16 = 422;
    pub const RESET_CREATURE_AI_LEVEL: u16 = 835;
    pub const CUTSCENE_MOVE: u16 = 507;
    pub const CUTSCENE_ATTACK: u16 = 503;
    pub const SET_LIGHTSABER_POWERED: u16 = 421;
    pub const ACTION_UNLOCK_OBJECT: u16 = 483;
    pub const ACTION_LOCK_OBJECT: u16 = 484;
    pub const DETONATE_MINE: u16 = 857;
    pub const FORCE_HEARTBEAT: u16 = 822;
    pub const SET_FAKE_COMBAT_STATE: u16 = 791;
    pub const GRANT_FEAT: u16 = 786;
    pub const GRANT_SPELL: u16 = 787;
    pub const ACTION_USE_FEAT: u16 = 287;
    pub const ACTION_USE_SKILL: u16 = 288;
    pub const DUPLICATE_HEAD_APPEARANCE: u16 = 500;
    pub const ADD_MULTI_CLASS: u16 = 389;
}

/// One handler: where it is, its size, the routines it answers and the number of 0xfffff82f and
/// 0xfffff830 immediates in it.
pub struct Handler {
    pub address: u32,
    pub size: u32,
    pub routines: &'static [u16],
    pub pop_codes: u32,
    pub push_codes: u32,
    pub name: &'static str,
}

macro_rules! handlers {
    ($(($a:literal, $s:literal, [$($r:literal),*], $p:literal, $q:literal, $n:literal)),* $(,)?) => {
        pub const HANDLERS: &[Handler] = &[$(Handler { address: $a, size: $s, routines: &[$($r),*], pop_codes: $p, push_codes: $q, name: $n }),*];
    };
}

// (address, size, routines, 0xfffff82f immediates, 0xfffff830 immediates, what)
handlers! {
    (0x00699760, 74, [763], 0, 1, "SuppressStatusSummaryEntry"),
    (0x00669ad0, 125, [400], 1, 0, "ActionEquipMostDamagingRanged"),
    (0x00692b00, 127, [731], 1, 0, "SetForcePowerUnsuccessful"),
    (0x0066b770, 140, [850], 2, 0, "ChangeObjectAppearance"),
    (0x00680510, 157, [422], 2, 1, "GetIsWeaponEffective"),
    (0x0066b800, 160, [835], 1, 0, "ResetCreatureAILevel"),
    (0x0066dc80, 165, [507], 3, 0, "CutsceneMove"),
    (0x0066dba0, 212, [503], 4, 0, "CutsceneAttack"),
    (0x00691fd0, 186, [421], 4, 0, "SetLightsaberPowered"),
    (0x0066a4e0, 174, [483, 484], 1, 0, "ActionUnlockObject / ActionLockObject"),
    (0x0069bb60, 173, [857], 1, 0, "DetonateMine"),
    (0x00679810, 220, [822], 1, 0, "ForceHeartbeat"),
    (0x00699e80, 221, [791], 2, 0, "SetFakeCombatState"),
    (0x006884b0, 224, [786, 787], 2, 0, "GrantFeat / GrantSpell"),
    (0x0066bb50, 244, [287], 2, 0, "ActionUseFeat"),
    (0x0066bc50, 360, [288], 4, 0, "ActionUseSkill"),
    (0x00697ee0, 388, [500], 2, 0, "DuplicateHeadAppearance"),
    (0x0066c7a0, 483, [389], 2, 0, "AddMultiClass"),
}

/// The handler for a routine.
pub fn handler_of(routine: u16) -> Option<&'static Handler> {
    HANDLERS.iter().find(|h| h.routines.contains(&routine))
}

/// An object as / GetGameObject find it: its type byte (+8) and which of its casts
/// are not null.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Obj {
    pub kind: u8,
    /// AsSWSObject.
    pub sws: bool,
    /// AsSWSCreature.
    pub creature: bool,
    /// AsSWSTrigger.
    pub trigger: bool,
}

/// The heartbeat's script slot.
pub const HEARTBEAT_SCRIPT_SLOT: usize = 0;
/// The AI event DetonateMine queues.
pub const DETONATE_EVENT: u32 = 11;
/// CSWSCreature's fields SetFakeCombatState reads, the one ResetCreatureAILevel reads, and the
/// ones SetForcePowerUnsuccessful and DuplicateHeadAppearance write.
pub const CREATURE_FIELD_520: usize = 0x520;
pub const CREATURE_COMBAT_STATE: usize = 0x11e8;
pub const CREATURE_AI_LEVEL: usize = 0x7c;
pub const CREATURE_FORCE_POWER_RESULT: usize = 0x5a8;
pub const CREATURE_HEAD: usize = 0x1194;
pub const CREATURE_APPEARANCE: usize = 0x1184;
pub const CREATURE_BACKUP_HEAD: usize = 0x1190;
pub const CREATURE_PARTY_EXPERIENCE: usize = 0x1200;
pub const CREATURE_EXPERIENCE_ADDED: usize = 0x26c;
pub const STATS_EXPERIENCE: usize = 0x68;
pub const STATS_CLASS_COUNT: usize = 0x8d;

/// What a handler does, in the order the engine calls.
#[derive(Clone, Debug, PartialEq)]
pub enum Call {
    /// on the client's in-game GUI.
    SuppressStatusSummary(i32),
    /// on the creature.
    EquipMostDamagingRanged { creature: u32, target: u32 },
    /// The creature's = value.
    ForcePowerResult { creature: u32, value: u32 },
    /// on the creature.
    ChangeAppearance { creature: u32, appearance: i32 },
    /// CServerAIMaster::SetAILevel(creature, level).
    SetAiLevel { creature: u32, level: u8 },
    /// on the creature.
    CutsceneMove { creature: u32, target: u32, point: [f32; 3], n: i32 },
    /// on the creature.
    CutsceneAttack { creature: u32, target: u32, a: i32, b: i32, c: i32 },
    /// on the client's creature for `object`.
    LightsaberPowered { object: u32, a: i32, b: i32, c: i32 },
    /// CSWSObject::AddUnlockObjectAction(target, OBJECT_INVALID, 0) on the object.
    AddUnlock { object: u32, target: u32 },
    /// CSWSObject::AddLockObjectAction(target) on the object.
    AddLock { object: u32, target: u32 },
    /// CSWSObject::SetFadeOutTime(1) on the trigger.
    FadeOut { trigger: u32 },
    /// CServerAIMaster::AddEventDeltaTime(0, 0, caller, object, kind, 0).
    Event { caller: u32, object: u32, kind: u32 },
    /// RunScript(the creature's script `slot`, creature, 1) through.
    RunScript { creature: u32, slot: usize },
    /// on the creature.
    HeartbeatDone { creature: u32 },
    /// CSWSCreature::SetCombatState(a, b, c).
    SetCombatState { creature: u32, a: i32, b: i32, c: i32 },
    /// CSWSCreatureStats::AddFeat(feat) on the creature's stats.
    AddFeat { creature: u32, feat: u16 },
    /// on the creature's stats.
    AddSpell { creature: u32, slot: i32, spell: i32 },
    /// CSWSCreature::UseFeat(feat, 0, target, area).
    UseFeat { creature: u32, feat: u16, target: u32, area: u32 },
    /// CSWSCreature::UseSkill(skill, sub_skill, target, &(0, 0, 0), area, item, 0).
    UseSkill { creature: u32, skill: u8, sub_skill: u8, target: u32, area: u32, item: u32 },
    /// The creature's head byte.
    SetHead { creature: u32, head: u8 },
    /// on the creature's stats (`add_class`).
    AddClass { creature: u32, class: u8 },
    /// on the party table.
    PartyExperience { experience: i32 },
    TakeExperience { creature: u32, experience: i32 },
    /// on the creature's stats.
    LevelUpPending { creature: u32 },
}

/// What the handlers ask of the world, each one of the game's functions or a field.
pub trait Routines {
    /// The commands' +8: OBJECT_SELF.
    fn caller(&self) -> u32;
    /// / GetGameObject: the object and its casts, None when there is none.
    fn object(&mut self, id: u32) -> Option<Obj>;
    /// A creature's dword at `offset` (one of the CREATURE_* fields).
    fn creature_dword(&mut self, creature: u32, offset: usize) -> u32;
    /// A creature's byte at `offset`.
    fn creature_byte(&mut self, creature: u32, offset: usize) -> u8;
    /// A creature's stats' byte or dword (STATS_*).
    fn stats_field(&mut self, creature: u32, offset: usize) -> u32;
    /// on the creature (it holds a ranged weapon to use on it).
    fn has_ranged_weapon(&mut self, creature: u32, target: u32) -> i32;
    /// on the creature.
    fn weapon_effective(&mut self, creature: u32, target: u32, flag: i32) -> i32;
    /// The client's creature for this server object (ServerToClientObjectId, then the client's
    /// GetCreatureByGameObjectID) is there.
    fn client_creature(&mut self, id: u32) -> bool;
    /// CSWSObject::GetArea's id, None for no area.
    fn area_of(&mut self, creature: u32) -> Option<u32>;
    /// C2DA::GetINTEntry(row, column) on appearance.2da; None when it fails.
    fn appearance_int(&mut self, row: u16, column: &str) -> Option<i32>;
    /// CSWSCreatureStats::GetExpNeededForLevelUp on the creature's stats.
    fn experience_needed(&mut self, creature: u32) -> i32;
    /// GetPartyTable is not null.
    fn has_party_table(&mut self) -> bool;
    /// The client's options' +8 has bit 0 set.
    fn auto_level_option(&mut self) -> bool;
    /// CSWSCreatureStats::CanLevelUp on the creature's stats.
    fn can_level_up(&mut self, creature: u32) -> bool;
    /// Make the call.
    fn call(&mut self, call: Call);
}

/// Why a handler's lift leaves the call to the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Declined {
    /// The handler dereferences a lookup it never checks ( or
    /// GetCreatureByGameObjectID of an id that is no object or no creature).
    Unchecked,
    /// C2DA::GetINTEntry failed and the engine writes its uninitialised byte.
    NoCell,
}

fn pop<T>(v: Option<T>, code: i32) -> Result<T, Done> {
    v.ok_or(Done { code, push: None })
}

fn ok() -> Done {
    Done { code: 0, push: None }
}

/// The caller's creature (GetCreatureByGameObjectID(commands +8)).
fn self_creature(env: &mut dyn Routines) -> Option<u32> {
    let me = env.caller();
    env.object(me).filter(|o| o.creature).map(|_| me)
}

/// Run the handler of `routine` with `argc` arguments: None for a routine this module does not
/// hold; Some(Err) where the lift leaves the call to the game.
pub fn run(routine: u16, argc: i32, stack: &mut dyn Stack, env: &mut dyn Routines) -> Option<Result<Done, Declined>> {
    use routine::*;
    let r = match routine {
        SUPPRESS_STATUS_SUMMARY_ENTRY => suppress(stack, env),
        ACTION_EQUIP_MOST_DAMAGING_RANGED => equip_most_damaging_ranged(stack, env),
        SET_FORCE_POWER_UNSUCCESSFUL => force_power_unsuccessful(stack, env),
        CHANGE_OBJECT_APPEARANCE => change_appearance(stack, env),
        GET_IS_WEAPON_EFFECTIVE => weapon_effective(stack, env),
        RESET_CREATURE_AI_LEVEL => reset_ai_level(stack, env),
        CUTSCENE_MOVE => cutscene_move(stack, env),
        CUTSCENE_ATTACK => cutscene_attack(stack, env),
        SET_LIGHTSABER_POWERED => lightsaber_powered(stack, env),
        ACTION_UNLOCK_OBJECT | ACTION_LOCK_OBJECT => lock(routine, stack, env),
        DETONATE_MINE => detonate_mine(stack, env),
        FORCE_HEARTBEAT => force_heartbeat(stack, env),
        SET_FAKE_COMBAT_STATE => fake_combat_state(stack, env),
        GRANT_FEAT | GRANT_SPELL => grant(routine, stack, env),
        ACTION_USE_FEAT => use_feat(stack, env),
        ACTION_USE_SKILL => use_skill(argc, stack, env),
        DUPLICATE_HEAD_APPEARANCE => duplicate_head(stack, env),
        ADD_MULTI_CLASS => add_multi_class(stack, env),
        _ => return None,
    };
    Some(match r {
        Ok(Ok(d)) | Err(d) => Ok(d),
        Ok(Err(why)) => Err(why),
    })
}

type R = Result<Result<Done, Declined>, Done>;

fn done() -> R {
    Ok(Ok(ok()))
}

fn suppress(stack: &mut dyn Stack, env: &mut dyn Routines) -> R {
    let n = pop(stack.int(), PUSH_FAILED)?;
    env.call(Call::SuppressStatusSummary(n));
    done()
}

fn equip_most_damaging_ranged(stack: &mut dyn Stack, env: &mut dyn Routines) -> R {
    let target = pop(stack.object(), POP_FAILED)?;
    if let Some(creature) = self_creature(env)
        && env.has_ranged_weapon(creature, target) == 0
    {
        env.call(Call::EquipMostDamagingRanged { creature, target });
    }
    done()
}

fn force_power_unsuccessful(stack: &mut dyn Stack, env: &mut dyn Routines) -> R {
    let value = pop(stack.object(), POP_FAILED)?;
    let id = pop(stack.object(), POP_FAILED)?;
    if env.object(id).is_some_and(|o| o.creature) {
        env.call(Call::ForcePowerResult { creature: id, value });
    }
    done()
}

fn change_appearance(stack: &mut dyn Stack, env: &mut dyn Routines) -> R {
    let id = pop(stack.object(), POP_FAILED)?;
    let appearance = pop(stack.int(), POP_FAILED)?;
    let Some(o) = env.object(id) else { return Ok(Err(Declined::Unchecked)) };
    if o.creature {
        env.call(Call::ChangeAppearance { creature: id, appearance });
    }
    done()
}

fn weapon_effective(stack: &mut dyn Stack, env: &mut dyn Routines) -> R {
    let target = pop(stack.object(), POP_FAILED)?;
    let flag = pop(stack.int(), POP_FAILED)?;
    let answer = match self_creature(env) {
        Some(c) => env.weapon_effective(c, target, flag),
        None => 0,
    };
    Ok(Ok(Done { code: 0, push: Some(Value::Int(answer)) }))
}

fn reset_ai_level(stack: &mut dyn Stack, env: &mut dyn Routines) -> R {
    let id = pop(stack.object(), POP_FAILED)?;
    if let Some(o) = env.object(id)
        && o.kind == super::kind::CREATURE
        && o.creature
    {
        let level = env.creature_byte(id, CREATURE_AI_LEVEL);
        env.call(Call::SetAiLevel { creature: id, level });
    }
    done()
}

fn cutscene_move(stack: &mut dyn Stack, env: &mut dyn Routines) -> R {
    let target = pop(stack.object(), POP_FAILED)?;
    let point = pop(stack.vector(), POP_FAILED)?;
    let n = pop(stack.int(), POP_FAILED)?;
    if let Some(creature) = self_creature(env) {
        env.call(Call::CutsceneMove { creature, target, point, n });
    }
    done()
}

fn cutscene_attack(stack: &mut dyn Stack, env: &mut dyn Routines) -> R {
    let target = pop(stack.object(), POP_FAILED)?;
    let a = pop(stack.int(), POP_FAILED)?;
    let b = pop(stack.int(), POP_FAILED)?;
    let c = pop(stack.int(), POP_FAILED)?;
    if let Some(creature) = self_creature(env) {
        env.call(Call::CutsceneAttack { creature, target, a, b, c });
    }
    done()
}

fn lightsaber_powered(stack: &mut dyn Stack, env: &mut dyn Routines) -> R {
    let object = pop(stack.object(), POP_FAILED)?;
    let a = pop(stack.int(), POP_FAILED)?;
    let b = pop(stack.int(), POP_FAILED)?;
    let c = pop(stack.int(), POP_FAILED)?;
    if env.client_creature(object) {
        env.call(Call::LightsaberPowered { object, a, b, c });
    }
    done()
}

fn lock(routine: u16, stack: &mut dyn Stack, env: &mut dyn Routines) -> R {
    let target = pop(stack.object(), POP_FAILED)?;
    let me = env.caller();
    if env.object(me).is_some_and(|o| o.sws) {
        env.call(if routine == routine::ACTION_UNLOCK_OBJECT { Call::AddUnlock { object: me, target } } else { Call::AddLock { object: me, target } });
    }
    done()
}

fn detonate_mine(stack: &mut dyn Stack, env: &mut dyn Routines) -> R {
    let id = pop(stack.object(), POP_FAILED)?;
    let Some(o) = env.object(id) else { return Ok(Err(Declined::Unchecked)) };
    if o.trigger {
        env.call(Call::FadeOut { trigger: id });
        let caller = env.caller();
        env.call(Call::Event { caller, object: id, kind: DETONATE_EVENT });
    }
    done()
}

fn force_heartbeat(stack: &mut dyn Stack, env: &mut dyn Routines) -> R {
    let id = pop(stack.object(), POP_FAILED)?;
    if env.object(id).is_some_and(|o| o.creature) {
        env.call(Call::RunScript { creature: id, slot: HEARTBEAT_SCRIPT_SLOT });
        env.call(Call::HeartbeatDone { creature: id });
    }
    done()
}

fn fake_combat_state(stack: &mut dyn Stack, env: &mut dyn Routines) -> R {
    let id = pop(stack.object(), POP_FAILED)?;
    let flag = pop(stack.int(), POP_FAILED)?;
    if env.object(id).is_some_and(|o| o.creature) {
        let state = env.creature_byte(id, CREATURE_COMBAT_STATE);
        if flag != 0 {
            if env.creature_dword(id, CREATURE_FIELD_520) == 0 || state != 1 {
                env.call(Call::SetCombatState { creature: id, a: 1, b: 2, c: 1 });
            }
        } else if state == 2 {
            env.call(Call::SetCombatState { creature: id, a: 0, b: 2, c: 0 });
        }
    }
    done()
}

fn grant(routine: u16, stack: &mut dyn Stack, env: &mut dyn Routines) -> R {
    let n = pop(stack.int(), POP_FAILED)?;
    let id = pop(stack.object(), POP_FAILED)?;
    if env.object(id).is_some_and(|o| o.creature) {
        if routine == routine::GRANT_FEAT {
            env.call(Call::AddFeat { creature: id, feat: n as u16 });
        } else {
            let slot = env.stats_field(id, STATS_CLASS_COUNT) as u8 as i32 - 1;
            env.call(Call::AddSpell { creature: id, slot, spell: n });
        }
    }
    done()
}

fn use_feat(stack: &mut dyn Stack, env: &mut dyn Routines) -> R {
    let feat = pop(stack.int(), POP_FAILED)?;
    let target = pop(stack.object(), POP_FAILED)?;
    if let Some(creature) = self_creature(env)
        && let Some(area) = env.area_of(creature)
    {
        env.call(Call::UseFeat { creature, feat: feat as u16, target, area });
    }
    done()
}

fn use_skill(argc: i32, stack: &mut dyn Stack, env: &mut dyn Routines) -> R {
    let skill = pop(stack.int(), POP_FAILED)?;
    let target = pop(stack.object(), POP_FAILED)?;
    let sub_skill = if argc > 2 { pop(stack.int(), POP_FAILED)? } else { 0 };
    let item = if argc > 3 { pop(stack.object(), POP_FAILED)? } else { INVALID };
    if let Some(creature) = self_creature(env)
        && let Some(area) = env.area_of(creature)
    {
        env.call(Call::UseSkill { creature, skill: skill as u8, sub_skill: sub_skill as u8, target, area, item });
    }
    done()
}

fn duplicate_head(stack: &mut dyn Stack, env: &mut dyn Routines) -> R {
    let change = pop(stack.object(), POP_FAILED)?;
    let matched = pop(stack.object(), POP_FAILED)?;
    let a = env.object(change).is_some_and(|o| o.creature);
    let b = env.object(matched).is_some_and(|o| o.creature);
    if a && b {
        let column = if env.creature_dword(matched, CREATURE_BACKUP_HEAD) != 0 { "BACKUPHEAD" } else { "NORMALHEAD" };
        let row = env.creature_dword(matched, CREATURE_APPEARANCE) as u16;
        let Some(head) = env.appearance_int(row, column) else { return Ok(Err(Declined::NoCell)) };
        env.call(Call::SetHead { creature: change, head: head as u8 });
    }
    done()
}

fn add_multi_class(stack: &mut dyn Stack, env: &mut dyn Routines) -> R {
    let class = pop(stack.int(), POP_FAILED)?;
    let id = pop(stack.object(), POP_FAILED)?;
    if !env.object(id).is_some_and(|o| o.creature) {
        return Ok(Err(Declined::Unchecked));
    }
    let party = env.creature_dword(id, CREATURE_PARTY_EXPERIENCE) != 0;
    let have = env.stats_field(id, STATS_EXPERIENCE) as i32;
    let lacking = env.experience_needed(id).wrapping_sub(have);
    env.call(Call::AddClass { creature: id, class: class as u8 });
    if party {
        if env.has_party_table() {
            env.call(Call::PartyExperience { experience: lacking });
        }
    } else {
        env.call(Call::TakeExperience { creature: id, experience: lacking });
        if env.auto_level_option() && env.can_level_up(id) {
            env.call(Call::LevelUpPending { creature: id });
        }
    }
    done()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddClass {
    pub count: u8,
    pub slot: i32,
    pub class: u8,
    pub flag: u8,
    pub refresh_creature: bool,
}

pub fn add_class(count: u8, class: u8, flag: u8, has_creature: bool) -> AddClass {
    let count = if count < 2 { count + 1 } else { count };
    AddClass { count, slot: count as i32 - 1, class, flag, refresh_creature: has_creature }
}
