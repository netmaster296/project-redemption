//! - CancelAction's first argument is never read; each node of the group is asked ClearAction
//! with whether it is the queue's head **now** (an earlier one may have gone).
//! - UseFeat follows the feat's successors (CSWRules::GetFeat's first word) while the creature
//! has them, and the attack feats are the 19 of the jump table at.

use tsl_walkmesh::Vec3;

use crate::field::Field;
use crate::interact::{Call, Checked, GROUP_CURRENT, GROUP_NEW, INVALID, InteractWorld, MoveToPoint, Param, dying, kind, normalize, sub};

/// A node of an object's queue as the adders read it: its type (+0), group and value
/// words. `handle`
/// names the node for the world (legacy-hook: its address).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueuedNode {
    pub kind: u32,
    pub group: u16,
    pub words: [u32; 13],
    pub handle: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoundAction {
    pub kind: u8,
    pub item: u32,
    pub slot: u32,
}

/// The fields the adders read and write.
pub mod field {
    use crate::field::Field;
    /// CSWSObject : takes commands.
    pub const COMMANDABLE: Field = Field::creature(0xec);
    /// CSWSCreature : the movement state (2: a move queued).
    pub const MOVEMENT_STATE: Field = Field::creature(0x11b0);
    pub const PATHING_26C: Field = Field::pathing(0x26c);
    pub const PATHING_270: Field = Field::pathing(0x270);
    pub const PATHING_274: Field = Field::pathing(0x274);
    /// CSWSCreature : in combat.
    pub const IN_COMBAT: Field = Field::creature(0x520);
    /// CSWSCreature (a byte).
    pub const BYTE_11E8: Field = Field::creature_byte(0x11e8);
    /// CSWSCreature : the object the creature's orientation is locked on.
    pub const LOCKED_ON: Field = Field::creature(0x104c);
    /// CSWSCreature (a word): bit 1 (2) - the creature can move.
    pub const MOBILITY: Field = Field { base: crate::field::Base::Creature, offset: 0x1114, width: 2 };
    /// CSWSCreature : the counterspell's target.
    pub const COUNTERSPELL_TARGET: Field = Field::creature(0x514);
    /// CSWSCreature (a word): the toggled feat (UseFeat's 2, 0x19, 0x36).
    pub const TOGGLED_FEAT: Field = Field { base: crate::field::Base::Creature, offset: 0xfe8, width: 2 };
    pub const STEALTH: Field = Field::creature_byte(0x511);
    pub const COMBAT_MODE: Field = Field::creature_byte(0x512);
}

/// What the adders read beyond `InteractWorld`, in the game's terms.
pub trait AdderWorld: InteractWorld {
    /// The object's queue, head first.
    fn queue(&mut self, id: u32) -> Checked<Vec<QueuedNode>>;
    fn round_actions(&mut self, id: u32) -> Checked<Option<Vec<RoundAction>>>;
    /// The virtual ClearAction on the queued node (`index` its place in the queue as it
    /// stands, `node` as `queue` gave it) with `head`: 1 when it may go.
    fn clear_queued(&mut self, id: u32, index: usize, node: &QueuedNode, head: bool) -> Checked<u32>;
    /// CServerExoApp::GetClientObjectByObjectId(id)'s +4 (its player), None without a client
    /// object.
    fn client_player(&mut self, id: u32) -> Checked<Option<u32>>;
    /// CServerExoApp::GetSWSMessage is there.
    fn message(&mut self) -> Checked<bool>;
    /// A field of the creature (or object) `id`, at its width.
    fn creature_field(&mut self, id: u32, field: Field) -> Checked<u32>;
    /// The creature's CSWInventory is there.
    fn has_inventory(&mut self, id: u32) -> Checked<bool>;
    /// CSWInventory::GetItemInInventory(item): the item is in one of the creature's slots.
    fn item_in_inventory(&mut self, id: u32, item: u32) -> Checked<bool>;
    /// CSWInventory::GetItemInSlot(slot)'s id (None: no item).
    fn item_in_slot(&mut self, id: u32, slot: u32) -> Checked<Option<u32>>;
    /// CServerExoApp::GetItemByGameObjectID / GetCreatureByGameObjectID answer.
    fn item_exists(&mut self, id: u32) -> Checked<bool>;
    fn creature_exists(&mut self, id: u32) -> Checked<bool>;
    /// CSWSObject::GetArea of `id`: the area's id, None without one.
    fn area_of(&mut self, id: u32) -> Checked<Option<u32>>;
    /// on the creature's stats: it may use the skill.
    fn can_use_skill(&mut self, id: u32, skill: u8) -> Checked<bool>;
    /// CSWSCreatureStats::HasFeat(feat).
    fn has_feat(&mut self, id: u32, feat: u16) -> Checked<bool>;
    /// CSWRules::GetFeat(feat)'s first word: the feat it leads to (0 or below: none).
    fn feat_successor(&mut self, feat: u16) -> Checked<i32>;
    /// The rules' skill table bit 0 for `skill`.
    fn skill_flag(&mut self, skill: u8) -> Checked<bool>;
    /// CSWSObject::GetAIStateReputation(target) on `id` (a byte).
    fn ai_state_reputation(&mut self, id: u32, target: u32) -> Checked<u8>;
    /// The float at CSWRules (the counterspell's range).
    fn counterspell_range(&mut self) -> Checked<f32>;
    /// CSWSArea::GetPlayerCanSetMines on `id`'s area.
    fn player_can_set_mines(&mut self, id: u32) -> Checked<bool>;
    fn disarm_fields(&mut self, id: u32) -> Checked<Option<(u32, u32)>>;
}

// --- the moves and the wait -------------------------------------------------------------------------

/// The move's flags word.
pub fn move_flags(mv: &MoveToPoint) -> u32 {
    tsl_nwscript::commands::actions::move_flags(mv.run, mv.client_path, mv.timeout, mv.shorten, mv.formation, mv.bits_7, mv.bit_9, mv.bit_10)
}

/// The move node's thirteen parameters (AddActionToFront's pairs).
pub fn move_params(mv: &MoveToPoint) -> Vec<Param> {
    vec![
        Param::Float(mv.point[0]),
        Param::Float(mv.point[1]),
        Param::Float(mv.point[2]),
        Param::Object(mv.area),
        Param::Object(mv.target),
        Param::Int(move_flags(mv) as i32),
        Param::Float(mv.range),
        Param::Int(mv.client_path_id as i32),
        Param::Float(mv.timeout),
        Param::Float(mv.offset[0]),
        Param::Float(mv.offset[1]),
        Param::Int(mv.timer.0 as i32),
        Param::Int(mv.timer.1 as i32),
    ]
}

pub fn add_move_to_point<W: AdderWorld + ?Sized>(world: &mut W, id: u32, mv: &MoveToPoint, front: bool) -> Checked<u32> {
    world.call(Call::Store { id, field: field::MOVEMENT_STATE, value: 2 })?;
    for f in [field::PATHING_26C, field::PATHING_270, field::PATHING_274] {
        world.call(Call::Store { id, field: f, value: 0 })?;
    }
    let params = move_params(mv);
    if front {
        world.call(Call::AddActionToFront { object: id, kind: kind::MOVE_TO_POINT, group: mv.group, params })?;
    } else {
        world.call(Call::AddAction { object: id, kind: kind::MOVE_TO_POINT, group: mv.group, params })?;
    }
    set_lock_orientation_to_object(world, id, INVALID, 0)?;
    Ok(1)
}

/// The pathfinding wait's seconds: 0.3 for 0.0, the given ones
/// otherwise (NaN too), 0.1 for a creature with a client object.
pub const PATHFINDING_WAIT: f32 = 0.3;
pub const PATHFINDING_WAIT_CLIENT: f32 = 0.1;

/// CSWSCreature::AddPathfindingWaitActionToFront: a wait at the head. Answers 1.
pub fn add_pathfinding_wait_action_to_front<W: AdderWorld + ?Sized>(world: &mut W, id: u32, group: u16, seconds: f32) -> Checked<u32> {
    let mut wait = PATHFINDING_WAIT;
    if seconds != 0.0 {
        wait = seconds;
    }
    if world.client_player(id)?.is_some() {
        wait = PATHFINDING_WAIT_CLIENT;
    }
    world.call(Call::AddActionToFront { object: id, kind: kind::WAIT, group, params: vec![Param::Float(wait)] })?;
    Ok(1)
}

// --- items, the heal and the mines ------------------------------------------------------------------

fn commandable<W: AdderWorld + ?Sized>(world: &mut W, id: u32) -> Checked<bool> {
    Ok(world.creature_field(id, field::COMMANDABLE)? != 0)
}

/// CSWSCreature::AddPickUpItemActions(item, from, flag): action 7 at the tail for an
/// item that exists, a creature in an area that takes commands.
pub fn add_pick_up_item_actions<W: AdderWorld + ?Sized>(world: &mut W, id: u32, item: u32, from: u32, flag: u32) -> Checked<u32> {
    if !world.item_exists(item)? || world.area_of(id)?.is_none() || !commandable(world, id)? {
        return Ok(0);
    }
    let params = vec![Param::Object(item), Param::Object(from), Param::Int(flag as i32)];
    world.call(Call::AddAction { object: id, kind: kind::PICK_UP_ITEM, group: GROUP_NEW, params })?;
    Ok(1)
}

/// CSWSCreature::AddDropItemActions(item, point, flag): action 9 at the tail; in
/// combat the body armour (slot 2) can't be dropped (feedback 0xc2).
pub fn add_drop_item_actions<W: AdderWorld + ?Sized>(world: &mut W, id: u32, item: u32, point: Vec3, flag: u32) -> Checked<u32> {
    if !world.item_exists(item)? || world.area_of(id)?.is_none() {
        return Ok(0);
    }
    if world.creature_field(id, field::IN_COMBAT)? == 1 && world.item_in_slot(id, 2)? == Some(item) {
        world.call(Call::Feedback { id, message: 0xc2, object: None })?;
        return Ok(0);
    }
    if !commandable(world, id)? {
        return Ok(0);
    }
    let params = vec![Param::Object(item), Param::Float(point[0]), Param::Float(point[1]), Param::Float(point[2]), Param::Int(flag as i32)];
    world.call(Call::AddAction { object: id, kind: kind::DROP_ITEM, group: GROUP_NEW, params })?;
    Ok(1)
}

/// (UseSkill 7, Treat Injury): the heal (0x38) at the tail with
/// a fourth word 1; a creature that can't use the skill gets feedback 0.
pub fn add_heal_actions<W: AdderWorld + ?Sized>(world: &mut W, id: u32, target: u32, item: u32, flag: u32) -> Checked<u32> {
    if !world.can_use_skill(id, 7)? {
        world.call(Call::Feedback { id, message: 0, object: None })?;
        return Ok(0);
    }
    if !commandable(world, id)? {
        return Ok(0);
    }
    let params = vec![Param::Object(target), Param::Object(item), Param::Int(flag as i32), Param::Int(1)];
    world.call(Call::AddAction { object: id, kind: kind::HEAL, group: GROUP_NEW, params })?;
    Ok(1)
}

/// The mine actions queues.
pub mod mine_kind {
    pub const DISARM: u8 = 0x19;
    pub const RECOVER: u8 = 0x1a;
    pub const FLAG: u8 = 0x1b;
    pub const EXAMINE: u8 = 0x1c;
    pub const SET: u8 = 0x1d;
}

/// : a mine action at the tail in a new
/// group. The set (0x1d) needs an area whose GetPlayerCanSetMines answers; ActionManager(2); the
/// target must be a game object; the second object is kept only as a placeable or a door; the
/// disarm and recover refuse a trap that can't be disarmed; the creature must be able to use
/// Demolitions. The set carries the target, the other object and the point
/// the rest the target alone.
pub fn add_mine_actions<W: AdderWorld + ?Sized>(world: &mut W, id: u32, target: u32, kind: u8, other: u32, point: Vec3) -> Checked<u32> {
    if !commandable(world, id)? {
        return Ok(0);
    }
    if kind == mine_kind::SET && world.area_of(id)?.is_some() && !world.player_can_set_mines(id)? {
        return Ok(0);
    }
    world.call(Call::ActionManager { id, n: 2 })?;
    let Some(object) = world.object(target)? else { return Ok(0) };
    // The second object: dropped unless a placeable (9) or a door (10); only the set uses it,
    // and then by the id it was given.
    let _other = world.object(other)?.filter(|o| matches!(o.kind, 9 | 10));
    if matches!(kind, mine_kind::DISARM | mine_kind::RECOVER)
        && matches!(object.kind, 7 | 9 | 10)
        && let Some((disarmable, trapped)) = world.disarm_fields(target)?
        && disarmable == 0
        && trapped == 1
    {
        return Ok(0);
    }
    if !world.can_use_skill(id, 1)? {
        return Ok(0);
    }
    let params = if kind == mine_kind::SET {
        vec![Param::Object(target), Param::Object(other), Param::Float(point[0]), Param::Float(point[1]), Param::Float(point[2])]
    } else {
        vec![Param::Object(target)]
    };
    world.call(Call::AddAction { object: id, kind: kind as u32, group: GROUP_NEW, params })?;
    Ok(1)
}

/// The combat action's tail and share: ActionManager(4) out of
/// combat, then the combat action (0x3f, an int 1) at the tail when none is queued.
fn combat_action_tail<W: AdderWorld + ?Sized>(world: &mut W, id: u32) -> Checked<u32> {
    if world.creature_field(id, field::IN_COMBAT)? == 0 {
        world.call(Call::ActionManager { id, n: 4 })?;
    }
    if node_of_kind(world, id, kind::COMBAT)?.is_none() {
        world.call(Call::AddAction { object: id, kind: kind::COMBAT, group: GROUP_NEW, params: vec![Param::Int(1)] })?;
    }
    Ok(1)
}

/// : on the round, then the combat action.
pub fn add_round_action_primary<W: AdderWorld + ?Sized>(world: &mut W, id: u32, args: [u32; 4]) -> Checked<u32> {
    world.call(Call::RoundAction590930 { id, args })?;
    combat_action_tail(world, id)
}

pub fn add_round_action_secondary<W: AdderWorld + ?Sized>(world: &mut W, id: u32, a: u32, point: Vec3, b: u32) -> Checked<u32> {
    world.call(Call::RoundAction5919b0 { id, a, point, b })?;
    combat_action_tail(world, id)
}

// --- the queue ------------------------------------------------------------------------------------------

/// CSWSCreature::HasAction(kind): a node of the type is queued.
pub fn has_action<W: AdderWorld + ?Sized>(world: &mut W, id: u32, kind: u32) -> Checked<bool> {
    Ok(node_of_kind(world, id, kind)?.is_some())
}

/// and CSWSObject::GetNodeById: the first node of the type (its
/// place in the queue).
pub fn node_of_kind<W: AdderWorld + ?Sized>(world: &mut W, id: u32, kind: u32) -> Checked<Option<usize>> {
    Ok(world.queue(id)?.iter().position(|n| n.kind == kind))
}

/// CSWSCreature::CancelAction(_, group): each node of the group whose ClearAction
/// (asked with whether it is the head now) answers 1 is taken off and deleted. Whether any
/// went.
pub fn cancel_action<W: AdderWorld + ?Sized>(world: &mut W, id: u32, group: u16) -> Checked<bool> {
    let mut nodes = world.queue(id)?;
    let mut any = false;
    let mut i = 0;
    while i < nodes.len() {
        if nodes[i].group != group {
            i += 1;
            continue;
        }
        let node = nodes[i].clone();
        if world.clear_queued(id, i, &node, i == 0)? == 1 {
            world.call(Call::RemoveQueued { object: id, index: i })?;
            nodes.remove(i);
            any = true;
        } else {
            i += 1;
        }
    }
    Ok(any)
}

/// CSWSCreature::RemoveAction(kind): the first node of the type whose ClearAction(node
/// 1) answers 1 is taken off and deleted. Whether one went.
pub fn remove_action<W: AdderWorld + ?Sized>(world: &mut W, id: u32, kind: u32) -> Checked<bool> {
    let nodes = world.queue(id)?;
    for (i, node) in nodes.iter().enumerate() {
        if node.kind == kind && world.clear_queued(id, i, node, true)? == 1 {
            world.call(Call::RemoveQueued { object: id, index: i })?;
            return Ok(true);
        }
    }
    Ok(false)
}

// --- the orientation lock ----------------------------------------------------------------------------

/// CSWSCreature::SetLockOrientationToObject(target, force): unless forced, a creature
/// that is dead or dying is left alone; letting go (OBJECT_INVALID) of a lock on another object
/// that exists and is of a type above 4 turns the creature towards it; takes `target`.
pub fn set_lock_orientation_to_object<W: AdderWorld + ?Sized>(world: &mut W, id: u32, target: u32, force: u32) -> Checked<()> {
    if force == 0 && (world.dead(id)? || dying(world, id)?) {
        return Ok(());
    }
    let locked = world.creature_field(id, field::LOCKED_ON)?;
    if target == INVALID && locked != INVALID && locked != id
        && let Some(o) = world.object(locked)?
        && o.kind > 4
    {
        let me = world.object(id)?.ok_or(crate::interact::Decline)?;
        let facing = normalize(sub(o.position, me.position));
        world.call(Call::SetOrientation { id, facing })?;
    }
    world.call(Call::Store { id, field: field::LOCKED_ON, value: target })
}

// --- feats and skills ----------------------------------------------------------------------------------

/// The feats whose use is a combat round attack.
pub const ATTACK_FEATS: [u16; 19] = [8, 0xb, 0x11, 0x12, 0x13, 0x14, 0x1a, 0x1c, 0x1d, 0x1e, 0x1f, 0x35, 0x4d, 0x51, 0x52, 0x53, 0x5b, 0x5c, 0xdc];
/// The feats UseFeat toggles in.
pub const TOGGLED_FEATS: [u16; 3] = [2, 0x19, 0x36];
/// The attack's delay AddAttackAction is given (ms).
pub const FEAT_ATTACK_MS: u32 = 1500;

/// CSWSCreature::UseFeat(feat, _, target, _): for a feat the creature has, the last of
/// its successors it also has; an attack feat adds the round's attack on the target (answer 1)
/// a toggled feat sets, or clears it when set.
pub fn use_feat<W: AdderWorld + ?Sized>(world: &mut W, id: u32, feat: u16, target: u32) -> Checked<bool> {
    if !world.has_feat(id, feat)? {
        return Ok(false);
    }
    let mut feat = feat;
    loop {
        let next = world.feat_successor(feat)?;
        if next < 1 || !world.has_feat(id, next as u16)? {
            break;
        }
        feat = next as u16;
    }
    let attack = ATTACK_FEATS.contains(&feat);
    if attack {
        world.call(Call::RoundAttack { id, target, feat })?;
    }
    if TOGGLED_FEATS.contains(&feat) {
        let value = if world.creature_field(id, field::TOGGLED_FEAT)? != 0 { 0 } else { feat as u32 };
        world.call(Call::Store { id, field: field::TOGGLED_FEAT, value })?;
    }
    Ok(attack)
}

/// The skills UseSkill switches on.
pub mod skill {
    pub const DEMOLITIONS: u8 = 1;
    pub const STEALTH: u8 = 2;
    pub const AWARENESS: u8 = 3;
    pub const SECURITY: u8 = 6;
    pub const TREAT_INJURY: u8 = 7;
}

#[allow(clippy::too_many_arguments)]
pub fn use_skill<W: AdderWorld + ?Sized>(world: &mut W, id: u32, skill: u8, sub: u8, target: u32, point: Vec3, area: u32, item: u32, property: u32) -> Checked<u32> {
    let _ = area;
    let object = world.object(target)?;
    if object.is_none() && point == [0.0; 3] {
        return Ok(1);
    }
    if !world.can_use_skill(id, skill)? {
        world.call(Call::Feedback { id, message: 0, object: None })?;
        return Ok(0);
    }
    if let Some(o) = object
        && o.creature
        && world.skill_flag(skill)?
        && world.ai_state_reputation(id, target)? == 1
    {
        world.call(Call::Feedback { id, message: 0xbb, object: None })?;
        return Ok(0);
    }
    match skill {
        skill::DEMOLITIONS => {
            let kind = match sub {
                100 => mine_kind::FLAG,
                101 => mine_kind::RECOVER,
                102 => mine_kind::EXAMINE,
                _ => mine_kind::DISARM,
            };
            add_mine_actions(world, id, target, kind, INVALID, point)?;
        }
        skill::STEALTH => {
            if world.can_use_skill(id, skill::STEALTH)? {
                toggle_mode(world, id, 1)?;
            }
        }
        skill::AWARENESS => {
            toggle_mode(world, id, 0)?;
        }
        skill::SECURITY => {
            world.call(Call::ActionManager { id, n: 2 })?;
            world.call(Call::AddUnlockObjectAction { id, target, item, property })?;
        }
        skill::TREAT_INJURY => {
            add_heal_actions(world, id, target, item, property)?;
        }
        _ => {}
    }
    Ok(1)
}

pub fn toggle_mode<W: AdderWorld + ?Sized>(world: &mut W, id: u32, mode: u8) -> Checked<u32> {
    if world.dead(id)? || dying(world, id)? {
        return Ok(0);
    }
    match mode {
        1 => {
            if world.can_use_skill(id, skill::STEALTH)? {
                if world.creature_field(id, field::STEALTH)? == 1 {
                    world.call(Call::SetActivity { id, flags: 1, on: 0, extra: 0 })?;
                } else if world.creature_field(id, field::IN_COMBAT)? != 0 {
                    world.call(Call::Feedback { id, message: 0x3c, object: None })?;
                } else {
                    world.call(Call::SetActivity { id, flags: 1, on: 1, extra: 0 })?;
                }
            }
        }
        2..=7 => {
            let wanted = mode - 1;
            if world.creature_field(id, field::COMBAT_MODE)? == wanted as u32 {
                world.call(Call::SetCombatMode { id, mode: 0, flag: 1 })?;
            } else {
                world.call(Call::SetCombatMode { id, mode: wanted, flag: 0 })?;
            }
        }
        _ => {}
    }
    Ok(1)
}

// --- the counterspell ---------------------------------------------------------------------------------

/// The counterspell's action (0x32) and the check after a move to an object (0x11).
pub const COUNTER_SPELL: u32 = 0x32;

pub fn add_counter_spell_actions<W: AdderWorld + ?Sized>(world: &mut W, id: u32, target: u32) -> Checked<u32> {
    if target == INVALID || !world.creature_exists(target)? || world.area_of(id)?.is_none() || target == id {
        return Ok(0);
    }
    let Some(area) = world.area_of(target)? else { return Ok(0) };
    let position = world.object(target)?.ok_or(crate::interact::Decline)?.position;
    let range = world.counterspell_range()?;
    if world.creature_field(id, field::MOBILITY)? & 2 != 2 {
        return Ok(0);
    }
    world.call(Call::AddActionToFront { object: id, kind: COUNTER_SPELL, group: GROUP_NEW, params: vec![Param::Object(target)] })?;
    let check = vec![Param::Object(target), Param::Int(1), Param::Float(range), Param::Float(range), Param::Int(1)];
    world.call(Call::AddActionToFront { object: id, kind: kind::CHECK_MOVE_TO_OBJECT_RADIUS, group: GROUP_CURRENT, params: check })?;
    let mv = MoveToPoint { target: INVALID, ..MoveToPoint::run_to(GROUP_CURRENT, position, area, INVALID, range) };
    world.call(Call::AddMoveToFront { object: id, mv })?;
    world.call(Call::Store { id, field: field::COUNTERSPELL_TARGET, value: target })?;
    Ok(1)
}

// --- the ACTION_* constant ---------------------------------------------------------------------------

pub fn action_constant(kind: u16, alt: u32) -> u32 {
    if alt != 0 {
        return match kind {
            0xb => 0x1b,
            0x1e => 0x18,
            _ => 0xffff,
        };
    }
    tsl_nwscript::commands::actions::script_action(kind as u32).map_or(0xffff, |v| v as u32)
}
