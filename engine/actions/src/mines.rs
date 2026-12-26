//! The five mine actions a creature runs with the Demolitions skill (skills.2da row 1):
//!
//! Where the engine reads an uninitialized local the standalone flow says so: the flag's and examine's DC
//! for a target that is neither a trigger, door nor placeable (the broadcast's integers 3 and 5
//! are None); the disarm's DC on the "own mine" path, where the XP's choice between the player's
//! level times 10 and 15 is the garbage's (`Call::GiveXpOneOf`), and for any other target, where
//! the failure's "set it off" test is (a decline).

use crate::interact::{
    ArmedTrap, Call, Checked, Decline, Flag, INVALID, MoveToPoint, Node, Object, Outcome, Param, ScriptEvent, TrapOn, TriggerTrap,
    event_kind, kind, length_squared, normalize, object_kind, post_script, refuse, script_event, sub, to_front,
};
use crate::lock::{LockWorld, use_up};

/// The mine actions (CSWSObjectActionNode +0).
pub mod mine_kind {
    pub const DISARM: u32 = 0x19;
    pub const RECOVER: u32 = 0x1a;
    pub const FLAG: u32 = 0x1b;
    pub const EXAMINE: u32 = 0x1c;
    pub const SET: u32 = 0x1d;
}

/// The Demolitions skill's row in skills.2da.
pub const DEMOLITIONS: u8 = 1;

/// The working animation's speed and length, and the GUI timing bar's length (4.5 s).
const ANIMATION_SPEED: f32 = 1.0;
const ANIMATION_SECONDS: f32 = 4.5;
const BAR_MS: u32 = 4500;

/// The timing bar's kinds.
const BAR_FLAG: u8 = 1;
const BAR_RECOVER: u8 = 2;
const BAR_DISARM: u8 = 3;
const BAR_EXAMINE: u8 = 4;
const BAR_SET: u8 = 5;

/// The animations: at a door or placeable; at a mine for the flag and examine, the disarm (also
/// 0x2796 at a door, 0x2797 at a placeable) and the recover; laying a mine (2 s).
const ANIMATION_DOOR_OR_PLACEABLE: i32 = 0x274c;
const ANIMATION_FLAG: i32 = 0x274b;
const ANIMATION_DISARM: i32 = 0x2794;
const ANIMATION_DISARM_DOOR: i32 = 0x2796;
const ANIMATION_DISARM_PLACEABLE: i32 = 0x2797;
const ANIMATION_RECOVER: i32 = 0x279d;
const ANIMATION_SET: i32 = 0x279c;
const SET_SECONDS: f32 = 2.0;
const SET_BAR_MS: u32 = 2000;

/// The disarm's and recover's extra reach (GetIsInUseRange's and the run's range).
const REACH: f32 = 0.25;
/// AIActionSetMine's reach with a target (GetIsInUseRange) and its squared reach to a point.
const SET_REACH: f32 = 0.5;
const SET_REACH_SQUARED: f64 = 2.25;

/// The skill broadcast's integer 0 per handler, and integer 6.
const MESSAGE_FLAG: i32 = 0;
const MESSAGE_EXAMINE: i32 = 0x5fc;
const MESSAGE_DISARM: i32 = 0x5f9;
const MESSAGE_RECOVER: i32 = 0x5fb;
const MESSAGE_SET: i32 = 0x5fa;
const MESSAGE_END: i32 = 0x144;

/// A disarm DC above this can't be met.
const DISARM_MAX: i32 = 0x41;

/// An area refuses a mine when the party has set this many in it (GetPlayerCanSetMines).
const MINES_PER_AREA: u8 = 0xf;

/// PlaySoundSetSound's sound and flag on a failed disarm.
const SOUND_FAILED: u32 = 0x18;

/// The voice chats after laying a mine.
const CHAT_SET: u8 = 0x13;
const CHAT_NOT_SET: u8 = 0x18;

/// The delay of a trapped door's or placeable's OnTrapTriggered event (3 s).
const ARMED_EVENT_MS: u32 = 3000;

/// half size for a new mine.
const MINE_SIZE: f32 = 2.0;

/// SetFadeOutTime's value for a disarmed or recovered mine.
const FADE_OUT: u32 = 2;

/// ClearActivities' flags after laying a mine.
const ACTIVITIES: u32 = 0xe;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Trap {
    pub on: TrapOn,
    pub flag: u32,
    pub trap_type: u8,
    pub disarm_dc: i32,
    pub creator: u32,
    pub set_by_party: u32,
}

/// What the mine handlers read beyond the lock handlers' world.
pub trait MineWorld: LockWorld {
    /// CClientExoApp::GetClientOptions's +4: the difficulty (0 easy, 1 normal, 2 hard).
    fn difficulty(&mut self) -> Checked<u8>;
    /// The trap on `id` (a trigger, door or placeable), None for anything else.
    fn trap(&mut self, id: u32) -> Checked<Option<Trap>>;
    /// CSWPartyTable::GetIsMember(id).
    fn is_party_member(&mut self, id: u32) -> Checked<bool>;
    /// The actor's area's list of mines and trapped objects
    /// None when the actor's GetArea answers none.
    fn area_mines(&mut self) -> Checked<Option<Vec<u32>>>;
    /// CServerExoApp::GetItemByGameObjectID(item) is there.
    fn item_exists(&mut self, item: u32) -> Checked<bool>;
    /// CSWSItem::GetActiveProperty(0)'s subtype (+2): the traps.2da row a mine item lays.
    fn active_property_subtype(&mut self, item: u32) -> Checked<u16>;
    /// traps.2da's C2DA::GetINTEntry(row, column): what it writes (the column's default, or 0,
    /// where the row or column isn't there).
    fn trap_int(&mut self, row: u32, column: &str) -> Checked<i32>;
    /// traps.2da's C2DA::GetCExoStringEntry(row, column): whether it was found, and the text.
    fn trap_string(&mut self, row: u32, column: &str) -> Checked<(bool, Vec<u8>)>;
    /// CSWSItem::CSWSItem(OBJECT_INVALID): the new item's id (it takes the next one).
    fn construct_item(&mut self) -> Checked<u32>;
    /// on the creature `id` and CItemRepository::AddItem(&item, 1, 0, 1): its
    /// answer, and whether the item pointer is still set (an item that joined a stack is gone).
    fn add_item(&mut self, id: u32, item: u32) -> Checked<(bool, bool)>;
    /// CSWSTrigger::CSWSTrigger(OBJECT_INVALID): the new trigger's id.
    fn construct_trigger(&mut self) -> Checked<u32>;
    /// CServerExoApp::GetModule's id.
    fn module_id(&mut self) -> Checked<u32>;
}

/// The difficulty's change to a trap's DC: 0 (easy) -5, 2 (hard) +5.
pub fn difficulty_mod(difficulty: u8) -> i32 {
    match difficulty {
        0 => -5,
        2 => 5,
        _ => 0,
    }
}

/// A trap's disarm DC as (a trigger: the int plus the difficulty's, at least 1)
/// (a door) and (a placeable) give it: the byte plus the difficulty's
/// as a byte, 1 where that wraps to 0; the callers take the byte.
pub fn disarm_dc(trap: &Trap, difficulty: u8) -> i32 {
    let m = difficulty_mod(difficulty);
    match trap.on {
        TrapOn::Trigger => trap.disarm_dc.saturating_add(m).max(1),
        TrapOn::Door | TrapOn::Placeable => (trap.disarm_dc as u8 as i32 + m).clamp(1, u8::MAX as i32),
    }
}

/// The Demolitions roll: in combat a d20 (`rand % 20 + 1`), else 20 and "taken".
fn roll<W: MineWorld + ?Sized>(world: &mut W, in_combat: bool) -> Checked<(i32, i32)> {
    if in_combat { Ok((world.rand()? % 20 + 1, 0)) } else { Ok((20, 1)) }
}

/// Out of range: the action again at the head, a facing action at the target and a run to the
/// use point in the creature's own area (no target object), `extra` added to the range; done.
fn walk<W: MineWorld + ?Sized>(world: &mut W, me: u32, group: u16, again: u32, target: u32, extra: Option<f32>) -> Checked<Outcome> {
    let (point, range) = world.use_range(me, target)?;
    let range = match extra {
        Some(e) => (range as f64 + e as f64) as f32,
        None => range,
    };
    to_front(world, again, group, vec![Param::Object(target)])?;
    to_front(world, kind::CHANGE_FACING_OBJECT, group, vec![Param::Object(target)])?;
    let area = world.object(me)?.ok_or(Decline)?.area;
    world.call(Call::AddMoveToFront { object: me, mv: MoveToPoint::run_to(group, point, area, INVALID, range) })?;
    Ok(Outcome::Complete)
}

/// The working animation: set, the action again behind the animation and a facing
/// action, the timing bar started; done.
fn animate<W: MineWorld + ?Sized>(world: &mut W, me: u32, group: u16, again: u32, target: u32, animation: i32, bar: u8) -> Checked<Outcome> {
    world.call(Call::SetFlag { id: me, flag: Flag::Mine, value: 1 })?;
    to_front(world, again, group, vec![Param::Object(target)])?;
    to_front(world, kind::PLAY_ANIMATION, group, vec![Param::Int(animation), Param::Float(ANIMATION_SPEED), Param::Float(ANIMATION_SECONDS), Param::Int(1)])?;
    to_front(world, kind::CHANGE_FACING_OBJECT, group, vec![Param::Object(target)])?;
    world.call(Call::StartTimingBar { id: me, ms: BAR_MS, kind: bar })?;
    Ok(Outcome::Complete)
}

/// The end of a roll: the timing bar stopped, cleared; done.
fn finish<W: MineWorld + ?Sized>(world: &mut W, me: u32) -> Checked<Outcome> {
    world.call(Call::StopTimingBar { id: me })?;
    world.call(Call::SetFlag { id: me, flag: Flag::Mine, value: 0 })?;
    Ok(Outcome::Complete)
}

/// No target: the timing bar stopped, cleared; failed at the handler's exit `address`.
fn no_target<W: MineWorld + ?Sized>(world: &mut W, me: u32, address: u32, test: &'static str) -> Checked<Outcome> {
    world.call(Call::StopTimingBar { id: me })?;
    world.call(Call::SetFlag { id: me, flag: Flag::Mine, value: 0 })?;
    crate::interact::refuse(world, address, test)
}

/// What the trap on a trigger, door or placeable is, by the target's object type (the handlers'
/// `+8` tests); None for any other target.
fn trap_on(target: &Object) -> Option<TrapOn> {
    match target.kind {
        object_kind::TRIGGER => Some(TrapOn::Trigger),
        object_kind::DOOR => Some(TrapOn::Door),
        object_kind::PLACEABLE => Some(TrapOn::Placeable),
        _ => None,
    }
}

/// The flag's and examine's broadcast integer 5: 4 for the creature's own mine; else 1 a roll
/// that meets the DC, 3 a taken 20 that doesn't, 0 a rolled miss (None: the DC is the engine's
/// uninitialized local).
fn seen_result(own: bool, total: i32, dc: Option<i32>, taken: i32) -> Option<i32> {
    if own {
        return Some(4);
    }
    let dc = dc?;
    Some(if total >= dc {
        1
    } else if taken != 0 {
        3
    } else {
        0
    })
}

/// The disarm's and recover's broadcast integer 5: 4 own, 1 success, 3 a taken 20 short, 2 a miss
/// by more than 10, 0 a miss, none for a failure that met the DC (one over 65).
fn work_result(own: bool, success: bool, total: i32, dc: Option<i32>, taken: i32) -> Option<i32> {
    if own {
        return Some(4);
    }
    if success {
        return Some(1);
    }
    let dc = dc?;
    if taken != 0 && total < dc {
        Some(3)
    } else if total < dc.wrapping_sub(10) {
        Some(2)
    } else if total < dc {
        Some(0)
    } else {
        None
    }
}

/// AIActionFlagMine and AIActionExamineMine share their shape: the
/// handler's kind, timing bar, DC offset and broadcast message, and whether success writes the
/// flag.
struct Seeing {
    /// The failure exit for a target that is not a game object, and its test.
    no_target: (u32, &'static str),
    again: u32,
    bar: u8,
    less: i32,
    message: i32,
    flags: bool,
}

fn see<W: MineWorld + ?Sized>(world: &mut W, node: &Node, how: Seeing) -> Checked<Outcome> {
    let me = world.actor();
    world.call(Call::ResetActivity { id: me, n: 2 })?;
    let target_id = node.object(0);
    let Some(target) = world.object(target_id)? else { return no_target(world, me, how.no_target.0, how.no_target.1) };
    if !world.in_use_range(me, target_id, 0.0)? {
        return walk(world, me, node.group, how.again, target_id, None);
    }
    if world.flag(me, Flag::Mine)? == 0 {
        let animation = if matches!(target.kind, object_kind::DOOR | object_kind::PLACEABLE) { ANIMATION_DOOR_OR_PLACEABLE } else { ANIMATION_FLAG };
        return animate(world, me, node.group, how.again, target_id, animation, how.bar);
    }
    let rank = world.skill_rank(me, DEMOLITIONS)?;
    let in_combat = world.creature(me)?.ok_or(Decline)?.in_combat;
    let (d20, taken) = roll(world, in_combat)?;
    let total = d20 + rank;
    let mut own = false;
    let mut success = false;
    let mut dc = None;
    if let Some(on) = trap_on(&target) {
        let trap = world.trap(target_id)?.ok_or(Decline)?;
        if on == TrapOn::Trigger && trap.creator == me {
            own = true;
            success = true;
        } else {
            let difficulty = world.difficulty()?;
            let v = disarm_dc(&trap, difficulty) - how.less;
            let v = if v < 1 { 1 } else { v };
            dc = Some(v);
            success = v <= total;
        }
        if success && how.flags {
            world.call(Call::SetTrapFlagged { target: target_id, on })?;
        }
    }
    let integers = vec![Some(how.message), Some(d20), Some(rank), dc, Some(taken), seen_result(own, total, dc, taken), Some(MESSAGE_END)];
    world.call(Call::SkillData { id: me, objects: vec![me], integers })?;
    if !how.flags && world.has_client_object(me)? {
        world.call(Call::ExamineMineMessage { id: me, target: target_id, success: success as u32 })?;
    }
    finish(world, me)
}

/// CSWSCreature::AIActionFlagMine: the node's target (object 0).
pub fn ai_action_flag_mine<W: MineWorld + ?Sized>(world: &mut W, node: &Node) -> Checked<Outcome> {
    see(world, node, Seeing { no_target: (0x5b2cab, "AIActionFlagMine: the target is not a game object"), again: mine_kind::FLAG, bar: BAR_FLAG, less: 5, message: MESSAGE_FLAG, flags: true })
}

/// CSWSCreature::AIActionExamineMine: the node's target (object 0).
pub fn ai_action_examine_mine<W: MineWorld + ?Sized>(world: &mut W, node: &Node) -> Checked<Outcome> {
    see(world, node, Seeing { no_target: (0x5b53fb, "AIActionExamineMine: the target is not a game object"), again: mine_kind::EXAMINE, bar: BAR_EXAMINE, less: 7, message: MESSAGE_EXAMINE, flags: false })
}

/// Whether a mine set by `creator` counts as the creature's own for the disarm and recover: the
/// creature set it, or the player or a party member set it and the creature is the player or a
/// party member.
fn own_mine<W: MineWorld + ?Sized>(world: &mut W, me: u32, creator: u32) -> Checked<bool> {
    // GetCreatureByGameObjectID(creator) is read first, whatever the answer.
    let creator_pc = world.creature(creator)?.is_some_and(|c| c.pc);
    if creator == me {
        return Ok(true);
    }
    if !(world.is_party_member(creator)? || creator_pc) {
        return Ok(false);
    }
    let my_pc = world.creature(me)?.ok_or(Decline)?.pc;
    Ok(world.is_party_member(me)? || my_pc)
}

/// The mine destroyed: the destroy event (0xb) on it and SetFadeOutTime(2).
fn destroy_mine<W: MineWorld + ?Sized>(world: &mut W, me: u32, mine: u32) -> Checked<()> {
    world.call(Call::Event { caller: me, object: mine, kind: event_kind::DESTROY_OBJECT, script: None, absolute: false })?;
    world.call(Call::SetFadeOutTime { id: mine, value: FADE_OUT })
}

/// The target taken off the area's list when it is there exactly once (CExoArrayList::Count,
/// then remove).
fn unlist<W: MineWorld + ?Sized>(world: &mut W, target: u32) -> Checked<()> {
    if let Some(list) = world.area_mines()?
        && list.iter().filter(|&&id| id == target).count() == 1
    {
        world.call(Call::AreaMineRemoved { id: target })?;
    }
    Ok(())
}

/// A failure short by enough sets the trap off: a mine gets the entered event with the creature
/// as object 0; a door or placeable OnTrapTriggered.
fn set_off<W: MineWorld + ?Sized>(world: &mut W, me: u32, target: &Object) -> Checked<()> {
    if target.kind == object_kind::TRIGGER {
        post_script(world, me, target.id, ScriptEvent { kind: script_event::ENTERED, objects: vec![me], ..ScriptEvent::default() })
    } else if target.placeable || target.door {
        post_script(world, me, target.id, ScriptEvent::new(script_event::TRAP_TRIGGERED))
    } else {
        Ok(())
    }
}

/// The party's XP for a disarm or recover: the player's level times 10, or 15 for a DC of the
/// level plus 20 or more.
fn xp(level: u8, dc: i32) -> u32 {
    let level = level as i32;
    (if dc < level + 20 { level * 10 } else { level * 15 }) as u32
}

/// CSWSCreature::AIActionDisarmMine: the node's target (object 0).
pub fn ai_action_disarm_mine<W: MineWorld + ?Sized>(world: &mut W, node: &Node) -> Checked<Outcome> {
    let me = world.actor();
    world.call(Call::ResetActivity { id: me, n: 2 })?;
    let target_id = node.object(0);
    let Some(target) = world.object(target_id)? else { return no_target(world, me, 0x5b4461, "AIActionDisarmMine: the target is not a game object") };
    if !world.in_use_range(me, target_id, REACH)? {
        return walk(world, me, node.group, mine_kind::DISARM, target_id, Some(REACH));
    }
    if world.flag(me, Flag::Mine)? == 0 {
        let animation = match target.kind {
            object_kind::DOOR => ANIMATION_DISARM_DOOR,
            object_kind::PLACEABLE => ANIMATION_DISARM_PLACEABLE,
            _ => ANIMATION_DISARM,
        };
        return animate(world, me, node.group, mine_kind::DISARM, target_id, animation, BAR_DISARM);
    }
    let rank = world.skill_rank(me, DEMOLITIONS)?;
    let creature = world.creature(me)?.ok_or(Decline)?;
    let (d20, taken) = roll(world, creature.in_combat)?;
    let total = d20 + rank;
    let (mut success, mut own, mut dc) = (false, false, None);
    if let Some(on) = trap_on(&target) {
        let trap = world.trap(target_id)?.ok_or(Decline)?;
        if on == TrapOn::Trigger && own_mine(world, me, trap.creator)? {
            own = true;
            success = true;
            post_script(world, me, target_id, ScriptEvent::new(script_event::DISARMED))?;
            destroy_mine(world, me, target_id)?;
        } else {
            let difficulty = world.difficulty()?;
            let v = disarm_dc(&trap, difficulty);
            let v = if v < 1 { 1 } else { v };
            dc = Some(v);
            if v <= DISARM_MAX && v <= total {
                success = true;
                post_script(world, me, target_id, ScriptEvent::new(script_event::DISARMED))?;
                if on == TrapOn::Trigger {
                    destroy_mine(world, me, target_id)?;
                }
            }
        }
    }
    if !success {
        world.call(Call::PlaySoundSet { id: me, sound: SOUND_FAILED, flag: 1 })?;
        // `cmp total, dc - 10`: the DC is uninitialized for a target with no trap.
        let v = dc.ok_or(Decline)?;
        if total < v.wrapping_sub(10) {
            set_off(world, me, &target)?;
        }
    } else {
        unlist(world, target_id)?;
        if creature.party {
            let player = world.player_creature()?.ok_or(Decline)?;
            let level = world.level(player)?;
            match dc {
                Some(v) => world.call(Call::GiveXp { xp: xp(level, v) })?,
                // The own mine's path never sets the DC.
                None => world.call(Call::GiveXpOneOf { xp: [level as u32 * 10, level as u32 * 15] })?,
            }
        }
    }
    let integers = vec![Some(MESSAGE_DISARM), Some(d20), Some(rank), dc, Some(taken), work_result(own, success, total, dc, taken), Some(MESSAGE_END)];
    world.call(Call::SkillData { id: me, objects: vec![me, target_id], integers })?;
    finish(world, me)
}

/// CSWSCreature::AIActionRecoverMine: the node's target (object 0).
pub fn ai_action_recover_mine<W: MineWorld + ?Sized>(world: &mut W, node: &Node) -> Checked<Outcome> {
    let me = world.actor();
    world.call(Call::ResetActivity { id: me, n: 2 })?;
    let target_id = node.object(0);
    let Some(target) = world.object(target_id)? else { return no_target(world, me, 0x5b3428, "AIActionRecoverMine: the target is not a game object") };
    if !world.in_use_range(me, target_id, REACH)? {
        return walk(world, me, node.group, mine_kind::RECOVER, target_id, Some(REACH));
    }
    if world.flag(me, Flag::Mine)? == 0 {
        let animation = if matches!(target.kind, object_kind::DOOR | object_kind::PLACEABLE) { ANIMATION_DOOR_OR_PLACEABLE } else { ANIMATION_RECOVER };
        return animate(world, me, node.group, mine_kind::RECOVER, target_id, animation, BAR_RECOVER);
    }
    let rank = world.skill_rank(me, DEMOLITIONS)?;
    let creature = world.creature(me)?.ok_or(Decline)?;
    let (d20, taken) = roll(world, creature.in_combat)?;
    let total = d20 + rank;
    // The DC starts at 0 here (a target with no trap keeps it), and the XP is for a mine that
    // isn't the party's own.
    let (mut success, mut own, mut dc, mut earns) = (false, false, 0, true);
    let mut trap_type = None;
    if let Some(on) = trap_on(&target) {
        let trap = world.trap(target_id)?.ok_or(Decline)?;
        if on == TrapOn::Trigger && own_mine(world, me, trap.creator)? {
            (earns, own, success) = (false, true, true);
            trap_type = Some(trap.trap_type);
            destroy_mine(world, me, target_id)?;
        } else {
            let difficulty = world.difficulty()?;
            let v = disarm_dc(&trap, difficulty).wrapping_add(10);
            dc = if v < 1 { 1 } else { v };
            if dc <= total {
                success = true;
                trap_type = Some(trap.trap_type);
                if on == TrapOn::Trigger {
                    destroy_mine(world, me, target_id)?;
                } else {
                    post_script(world, me, target_id, ScriptEvent::new(script_event::DISARMED))?;
                }
            }
        }
    }
    if !success {
        if total < dc.wrapping_sub(5) {
            set_off(world, me, &target)?;
        }
    } else {
        let item = world.construct_item()?;
        let (found, resref) = world.trap_string(trap_type.ok_or(Decline)? as u32, "ResRef")?;
        if found {
            world.call(Call::LoadItemTemplate { item, resref })?;
            let (added, kept) = world.add_item(me, item)?;
            if added && kept {
                world.call(Call::SetPossessor { item, possessor: me })?;
            }
            unlist(world, target_id)?;
        }
        if creature.party && earns {
            let player = world.player_creature()?.ok_or(Decline)?;
            let level = world.level(player)?;
            world.call(Call::GiveXp { xp: xp(level, dc) })?;
        }
    }
    let integers = vec![Some(MESSAGE_RECOVER), Some(d20), Some(rank), Some(dc), Some(taken), work_result(own, success, total, Some(dc), taken), Some(MESSAGE_END)];
    world.call(Call::SkillData { id: me, objects: vec![me, target_id], integers })?;
    finish(world, me)
}

/// The trap's severity a set mine's OnTrapTriggered carries (integer 3), by its traps.2da row
/// : the minor, average, deadly and the two
/// strongest kinds.
pub fn severity(subtype: u32) -> i32 {
    match subtype {
        3 | 6 | 0xe => 0,
        4 | 7 | 0xf => 3,
        5 | 8 | 0x10 | 0x13 | 0x15 | 0x19 => 9,
        0x14 | 0x16 | 0x1a => 0xc,
        _ => 0,
    }
}

/// GetPlayerCanSetMines through GetNumMinesSetByPlayerParty: the list's
/// triggers that are traps set by the party, counted in a byte, below 15.
pub fn can_set_mines<W: MineWorld + ?Sized>(world: &mut W, list: &[u32]) -> Checked<bool> {
    let mut count = 0u8;
    for &id in list {
        if let Some(t) = world.trap(id)?
            && t.on == TrapOn::Trigger
            && t.flag != 0
            && t.set_by_party != 0
        {
            count = count.wrapping_add(1);
        }
    }
    Ok(count < MINES_PER_AREA)
}

/// CSWSCreature::AIActionSetMine: the node's mine item (object 0), target (object 1)
/// and point (floats 2..4).
pub fn ai_action_set_mine<W: MineWorld + ?Sized>(world: &mut W, node: &Node) -> Checked<Outcome> {
    let me = world.actor();
    world.call(Call::ResetActivity { id: me, n: 2 })?;
    let (item, target_id) = (node.object(0), node.object(1));
    let given = [node.float(2), node.float(3), node.float(4)];
    if !world.item_exists(item)? {
        return no_target(world, me, 0x5b5c5f, "AIActionSetMine: the mine item is not there: the timing bar stopped");
    }
    let target = world.object(target_id)?;
    let point = match &target {
        Some(t) => t.position,
        // operator== on the vectors: each component equal (so -0.0 is 0.0).
        None if given == [0.0; 3] => {
            world.call(Call::SetFlag { id: me, flag: Flag::Mine, value: 0 })?;
            return refuse(world, 0x5b5cea, "AIActionSetMine: no target object and a point of exactly (0, 0, 0): failed at once, the timing bar left running");
        }
        None => given,
    };
    if let Some(list) = world.area_mines()?
        && !can_set_mines(world, &list)?
    {
        return no_target(world, me, 0x5b5d81, "AIActionSetMine: the area takes no more mines: the timing bar stopped");
    }
    let mine = world.object(me)?.ok_or(Decline)?;
    // Where to stand: a metre past the point away from the creature (the point less the unit
    // vector from it to the creature), or the target's use point.
    let (stand, range, near) = match &target {
        None => {
            let n = normalize(sub(mine.position, point));
            let stand = sub(point, n);
            let near = (length_squared(sub(mine.position, stand)) as f64) < SET_REACH_SQUARED;
            (stand, None, near)
        }
        Some(_) => {
            let (stand, range) = world.use_range(me, target_id)?;
            (stand, Some(range), world.in_use_range(me, target_id, SET_REACH)?)
        }
    };
    let again = || vec![Param::Object(item), Param::Object(target_id), Param::Float(given[0]), Param::Float(given[1]), Param::Float(given[2])];
    if !near {
        to_front(world, mine_kind::SET, node.group, again())?;
        match &target {
            None => to_front(world, kind::CHANGE_FACING_POINT, node.group, given.iter().map(|&f| Param::Float(f)).collect())?,
            Some(_) => to_front(world, kind::CHANGE_FACING_OBJECT, node.group, vec![Param::Object(target_id)])?,
        }
        let mv = match range {
            None => MoveToPoint::run_to(node.group, stand, mine.area, INVALID, 1.0),
            Some(r) => MoveToPoint::run_to(node.group, stand, mine.area, target_id, r),
        };
        world.call(Call::AddMoveToFront { object: me, mv })?;
        world.call(Call::SetFlag { id: me, flag: Flag::Faced, value: 1 })?;
        return Ok(Outcome::Complete);
    }
    if world.flag(me, Flag::Faced)? == 0 {
        to_front(world, mine_kind::SET, node.group, again())?;
        match &target {
            None => to_front(world, kind::CHANGE_FACING_POINT, node.group, given.iter().map(|&f| Param::Float(f)).collect())?,
            Some(_) => to_front(world, kind::CHANGE_FACING_OBJECT, node.group, vec![Param::Object(target_id)])?,
        }
        world.call(Call::SetFlag { id: me, flag: Flag::Faced, value: 1 })?;
        return Ok(Outcome::Complete);
    }
    if world.flag(me, Flag::Mine)? == 0 {
        world.call(Call::SetFlag { id: me, flag: Flag::Mine, value: 1 })?;
        to_front(world, mine_kind::SET, node.group, again())?;
        to_front(world, kind::PLAY_ANIMATION, node.group, vec![Param::Int(ANIMATION_SET), Param::Float(ANIMATION_SPEED), Param::Float(SET_SECONDS), Param::Int(1)])?;
        world.call(Call::StartTimingBar { id: me, ms: SET_BAR_MS, kind: BAR_SET })?;
        return Ok(Outcome::Complete);
    }
    let subtype = world.active_property_subtype(item)? as u32;
    let severity = severity(subtype);
    let set_dc = world.trap_int(subtype, "SetDC")?;
    let difficulty = world.difficulty()?;
    let v = set_dc.wrapping_add(difficulty_mod(difficulty));
    let dc = if v < 1 { 1 } else { v };
    let rank = world.skill_rank(me, DEMOLITIONS)?;
    let creature = world.creature(me)?.ok_or(Decline)?;
    // The roll is a d20 only in combat without a target object.
    let (d20, taken) = roll(world, creature.in_combat && target.is_none())?;
    let total = d20 + rank;
    let success = total >= dc;
    let critical = !success && taken == 0 && total < dc.wrapping_sub(10);
    let on = target.as_ref().and_then(|t| match t.kind {
        object_kind::DOOR => Some(TrapOn::Door),
        object_kind::PLACEABLE => Some(TrapOn::Placeable),
        _ => None,
    });
    let mut laid = None;
    let mut consumed = false;
    if success || critical {
        let detect_mod = world.trap_int(subtype, "DetectDCMod")?;
        let disarm_mod = world.trap_int(subtype, "DisarmDCMod")?;
        let (_, script) = world.trap_string(subtype, "TrapScript")?;
        match (on, &target) {
            (Some(on), Some(t)) => {
                // A door or placeable takes the trap only when it has none yet; do not consume
                // the mine or leak triggers when the object is already trapped.
                if world.trap(target_id)?.ok_or(Decline)?.flag == 0 {
                    let owner = world.skill_rank(me, DEMOLITIONS)?;
                    let trap = ArmedTrap {
                        trap_type: subtype as u8,
                        script: script.clone(),
                        detect_dc: total.wrapping_add(detect_mod) as u8,
                        disarm_dc: total.wrapping_add(disarm_mod) as u8,
                        owner,
                    };
                    world.call(Call::ArmTrap { target: target_id, on, trap })?;
                    world.call(Call::AreaMineAdded { id: target_id })?;
                    let trigger = world.construct_trigger()?;
                    world.call(Call::TriggerCreator { trigger, creator: me })?;
                    let name = world.trap_int(subtype, "TrapName")?;
                    let fields = TriggerTrap {
                        trap_type: subtype as u8,
                        is_trap: 1,
                        detectable: 0,
                        disarmable: 0,
                        faction: creature.faction,
                        field_244: Some(0),
                        name,
                        ..TriggerTrap::default()
                    };
                    world.call(Call::TriggerFields { trigger, fields })?;
                    world.call(Call::PlaceTrigger { trigger, position: t.position })?;
                    world.call(Call::AreaMineAdded { id: trigger })?;
                    world.call(Call::TriggerGeometry { trigger, size: MINE_SIZE })?;
                    world.call(Call::TriggerAddToArea { trigger, position: t.position })?;
                    world.call(Call::SetTrapTrigger { target: target_id, on, trigger })?;
                    if !critical {
                        let event = ScriptEvent { kind: script_event::TRAP_TRIGGERED, integers: vec![1, 0, 1, severity], ..ScriptEvent::default() };
                        world.call(Call::EventAfter { ms: ARMED_EVENT_MS, caller: me, object: target_id, kind: event_kind::SCRIPT, script: Some(event) })?;
                    }
                    consumed = true;
                }
            }
            _ => {
                let trigger = world.construct_trigger()?;
                world.call(Call::TriggerCreator { trigger, creator: me })?;
                let owner = world.skill_rank(me, DEMOLITIONS)?;
                let name = world.trap_int(subtype, "TrapName")?;
                let fields = TriggerTrap {
                    trap_type: subtype as u8,
                    script: Some(script),
                    detect_dc: Some(total.wrapping_add(detect_mod)),
                    disarm_dc: Some(total.wrapping_add(disarm_mod)),
                    is_trap: 1,
                    detectable: 1,
                    disarmable: 1,
                    faction: creature.faction,
                    owner: Some(owner),
                    field_244: None,
                    name,
                };
                world.call(Call::TriggerFields { trigger, fields })?;
                world.call(Call::PlaceTrigger { trigger, position: mine.position })?;
                world.call(Call::TriggerGeometry { trigger, size: MINE_SIZE })?;
                world.call(Call::TriggerAddToArea { trigger, position: mine.position })?;
                world.call(Call::AreaMineAdded { id: trigger })?;
                laid = Some(trigger);
                consumed = true;
            }
        }
        if consumed {
            use_up(world, me, item)?;
            let module = world.module_id()?;
            post_script(world, me, module, ScriptEvent { kind: script_event::ACTIVATE_ITEM, objects: vec![item], ..ScriptEvent::default() })?;
        }
    }
    if critical {
        match (&target, laid) {
            // The new mine goes off on the creature (its IsTrap written 1 again).
            (None, Some(trigger)) => {
                let event = ScriptEvent { kind: script_event::ENTERED, integers: vec![1, 1, 1], objects: vec![me], ..ScriptEvent::default() };
                post_script(world, me, trigger, event)?;
            }
            (Some(t), _) if t.placeable || t.door => {
                post_script(world, me, target_id, ScriptEvent { kind: script_event::TRAP_TRIGGERED, integers: vec![1], ..ScriptEvent::default() })?;
            }
            // The engine reads the target without a check here (no target and no trigger: only
            // when the trigger's allocation failed).
            (None, None) => return Err(Decline),
            _ => {}
        }
    }
    let mut objects = vec![me];
    if on.is_some() {
        objects.push(target_id);
    }
    let result = if success {
        1
    } else if taken != 0 {
        3
    } else if critical {
        2
    } else {
        0
    };
    let integers = [MESSAGE_SET, total - rank, rank, dc, taken, result, MESSAGE_END].map(Some).to_vec();
    world.call(Call::SkillData { id: me, objects, integers })?;
    world.call(Call::VoiceChat { id: me, chat: if success { CHAT_SET } else { CHAT_NOT_SET } })?;
    world.call(Call::ClearActivities { id: me, flags: ACTIVITIES })?;
    world.call(Call::BreakConcealment { id: me })?;
    world.call(Call::StopTimingBar { id: me })?;
    world.call(Call::SetFlag { id: me, flag: Flag::Mine, value: 0 })?;
    world.call(Call::SetFlag { id: me, flag: Flag::Faced, value: 0 })?;
    Ok(Outcome::Complete)
}

pub fn spawn_mine<W: MineWorld + ?Sized>(world: &mut W, mine_type: i32, point: [f32; 3], detect_base: i32, disarm_base: i32, creator: u32) -> Checked<u32> {
    let row = mine_type as u32;
    let creature = world.creature(creator)?;
    let faction = match creature {
        Some(c) => c.faction,
        None => match world.lock(creator)? {
            Some(l) if !l.door => l.faction,
            _ => 1,
        },
    };
    let detect = world.trap_int(row, "DetectDCMod")?;
    let disarm = world.trap_int(row, "DisarmDCMod")?;
    let (_, script) = world.trap_string(row, "TrapScript")?;
    let trigger = world.construct_trigger()?;
    world.call(Call::TriggerCreator { trigger, creator })?;
    let owner = match creature {
        Some(_) => Some(world.skill_rank(creator, DEMOLITIONS)?),
        None => None,
    };
    let name = world.trap_int(row, "TrapName")?;
    let fields = TriggerTrap {
        trap_type: mine_type as u8,
        script: Some(script),
        detect_dc: Some(detect_base.wrapping_add(detect)),
        disarm_dc: Some(disarm_base.wrapping_add(disarm)),
        is_trap: 1,
        detectable: 1,
        disarmable: 1,
        faction,
        owner,
        field_244: None,
        name,
    };
    world.call(Call::TriggerFields { trigger, fields })?;
    world.call(Call::PlaceTrigger { trigger, position: point })?;
    world.call(Call::TriggerGeometry { trigger, size: MINE_SIZE })?;
    world.call(Call::TriggerAddToArea { trigger, position: point })?;
    world.call(Call::AreaMineAdded { id: trigger })?;
    Ok(trigger)
}

#[cfg(test)]
#[path = "mines_tests.rs"]
mod tests;
