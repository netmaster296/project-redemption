//! Each case reads its fields, gives up (returns 0) when the read overflowed or left bytes
//! (`bad`), and calls the creature's action functions. Where the game would dereference null
//! (a creature without an area for UseSkill, a feedback message to no creature) the standalone flow refuses
//! the message instead.

use super::waypoint;
use super::{AskExt, Call, Decline, INVALID, Oid, Param, Res, ScriptEvent, Server, Writer, input_creature, normalize, vec3};
use super::{Ask, MessageReader};

/// The overflow and underflow tests most cases make after their reads.
pub(crate) fn bad(m: &MessageReader) -> bool {
    m.overflowed() || m.left()
}

/// The examine message for an object type it has no writer for.
pub const EXAMINE_UNHANDLED: &[u8] = b"Feature not implemented: Examine unhandled for this object type.";

/// The tag whose object (the module's, by FindTagPositionInTable) can't be attacked while its
/// local boolean 52 is set.
pub const UNATTACKABLE_TAG: &str = "darthnihilus";
pub const UNATTACKABLE_BOOLEAN: u32 = 0x34;

/// The effect type 6/0x1e removes.
pub const REMOVED_EFFECT_TYPE: u16 = 62;

/// 6/3's open-door kind.
pub const OPEN_DOOR: u16 = 0x2725;

/// AddAttackActions' arguments after the target for the attacker (with the attack kind first)
/// and for a party member joining it.
pub fn attack_args(kind: u16) -> [u32; 14] {
    [kind as u32, 1, 0, 0, 0, 0, 1, 0x2719, 0x5dc, 1, 0, 0, 4, 0]
}
pub const ASSIST_ARGS: [u32; 14] = [0, 0, 0, 1, 1, 1, 1, 0x2719, 0x5dc, 1, 0, 0, 4, 0];

fn area_of(s: &mut impl Server, creature: Oid) -> Res<Option<u32>> {
    s.object(Ask::Area(creature))
}

/// An area the game reads of without testing it.
fn area_unchecked(s: &mut impl Server, creature: Oid) -> Res<u32> {
    area_of(s, creature)?.ok_or(Decline::Refused("an input that reads the creature's area while it has none (the game dereferences null)"))
}

/// The handler: its return value.
pub fn handle(s: &mut impl Server, player: u32, minor: u8, m: &mut MessageReader) -> Res<u32> {
    let (object, creature, stats) = input_creature(s, player)?;
    if m.overflowed() {
        return Ok(0);
    }
    match minor {
        0x01 => waypoint::walk_to_waypoint(s, player, m),
        0x02 => attack(s, player, creature, m),
        0x03 => {
            let door = m.object();
            let kind = m.word();
            let Some(c) = creature.filter(|_| !bad(m)) else { return Ok(0) };
            s.act(Call::ActionManager { creature: c, n: 2 })?;
            if kind == OPEN_DOOR {
                s.act(Call::AddOpenDoorAction { object: c, door, flag: 0 })?;
            } else {
                s.act(Call::AddCloseDoorAction { object: c, door, flag: 0 })?;
            }
            Ok(1)
        }
        0x04 => {
            let w = m.word();
            let target = m.object();
            let point = [m.float(), m.float(), m.float()];
            if bad(m) {
                return Ok(0);
            }
            let Some(c) = creature else { return Ok(0) };
            if !s.yes(Ask::Commandable(c))? {
                return Ok(0);
            }
            if s.ask(Ask::Activity(c))? & 8 != 0 {
                s.act(Call::ClearAllActions { object: c, flag: 1 })?;
            }
            let face = vec![Param::Int(w as u32), Param::float(1.0), Param::float(0.0), Param::Int(1)];
            if c == target {
                s.act(Call::AddActionToFront { object: c, kind: 6, group: 0xffff, params: face })?;
            } else {
                if target == INVALID {
                    let params = point.iter().map(|&f| Param::float(f)).collect();
                    s.act(Call::AddAction { object: c, kind: 0x31, group: 0xffff, params })?;
                } else {
                    s.act(Call::AddAction { object: c, kind: 0x13, group: 0xffff, params: vec![Param::Object(target)] })?;
                }
                s.act(Call::AddAction { object: c, kind: 6, group: 0xfffe, params: face })?;
            }
            Ok(1)
        }
        0x05 => examine(s, player, creature, m),
        0x06 => {
            let feat = m.word();
            let sub = m.word();
            let target = m.object();
            let Some(c) = creature.filter(|_| !bad(m)) else { return Ok(0) };
            let Some(area) = area_of(s, c)? else { return Ok(0) };
            s.act(Call::UseFeat { creature: c, feat: feat as u32, sub: sub as u32, target, area })?;
            Ok(1)
        }
        0x07 => {
            let skill = m.byte();
            let sub = m.byte();
            let target = m.object();
            let location = [m.float(), m.float(), m.float()];
            let Some(c) = creature.filter(|_| !bad(m)) else { return Ok(0) };
            let area = area_unchecked(s, c)?;
            s.act(Call::UseSkill {
                creature: c,
                skill: skill as u32,
                sub: sub as u32,
                target,
                location: vec3(location),
                area,
                item: INVALID,
                flag: 0,
            })?;
            Ok(0)
        }
        0x08 => {
            // No overflow test: the target is read and the conversation queued whatever it was.
            let Some(c) = creature else { return Ok(0) };
            let target = m.object();
            s.act(Call::ActionManager { creature: c, n: 8 })?;
            let o = object.unwrap_or(c);
            if s.ask(Ask::Creature78(c))? == 0 {
                s.act(Call::SetAiLevel { object: o, level: 1 })?;
            }
            let params =
                vec![Param::Object(target), Param::Str(Vec::new()), Param::Int(0), Param::Int(1), Param::Int(0), Param::Object(INVALID)];
            s.act(Call::AddAction { object: o, kind: 0x18, group: 0xffff, params })?;
            Ok(1)
        }
        0x09 => {
            let item = m.object();
            let property = m.byte();
            let sub = if m.boolean() != 0 { m.byte() } else { 0 };
            let target = if m.boolean() == 1 { m.object() } else { INVALID };
            let location = if m.boolean() == 1 { [m.float(), m.float(), m.float()] } else { [0.0; 3] };
            let Some(c) = creature.filter(|_| !bad(m)) else { return Ok(0) };
            let area = area_unchecked(s, c)?;
            if s.ask(Ask::InCombat(c))? == 0 {
                s.act(Call::ActionManager { creature: c, n: 1 })?;
            }
            let used = s.act(Call::UseItem {
                creature: c,
                item,
                property: property as u32,
                sub: sub as u32,
                target,
                location: vec3(location),
                area,
                flag: 1,
            })?;
            if used == 0 {
                s.act(Call::Feedback { creature: c, kind: 0x17, ids: None })?;
            }
            Ok(0)
        }
        0x0a => {
            let mode = m.byte();
            if m.overflowed() {
                return Ok(0);
            }
            let target = if mode == 5 { m.object() } else { 0 };
            if bad(m) {
                return Ok(0);
            }
            let Some(c) = commandable(s, creature)? else { return Ok(0) };
            if mode == 5 {
                s.act(Call::AddCounterSpellActions { creature: c, target })?;
            }
            s.act(Call::SetCombatModeByte { creature: c, mode: mode as u32 })?;
            Ok(0)
        }
        0x0b => {
            let target = m.object();
            let Some(c) = creature.filter(|_| !bad(m)) else { return Ok(0) };
            s.act(Call::ActionManager { creature: c, n: 2 })?;
            s.act(Call::AddUseObjectAction { object: c, target })?;
            Ok(1)
        }
        0x0c => {
            let target = m.object();
            let item = m.object();
            if bad(m) {
                return Ok(0);
            }
            let Some(c) = commandable(s, creature)? else { return Ok(0) };
            s.act(Call::ActionManager { creature: c, n: 2 })?;
            if s.yes(Ask::Exists(target))? {
                if s.yes(Ask::IsDoor(target))? && s.ask(Ask::DoorLocked(target))? != 0 {
                    s.act(Call::AddUnlockObjectAction { object: c, target, item, flag: 0 })?;
                }
                if s.yes(Ask::IsPlaceable(target))? && s.ask(Ask::PlaceableLocked(target))? != 0 {
                    s.act(Call::AddUnlockObjectAction { object: c, target, item, flag: 0 })?;
                }
            }
            Ok(1)
        }
        0x0d => {
            match creature {
                None => return Err(Decline::Refused("6/0xd without a creature (the game sends feedback to null)")),
                Some(c) if !s.yes(Ask::Commandable(c))? => {
                    s.act(Call::Feedback { creature: c, kind: 0xd5, ids: None })?;
                }
                Some(c) => {
                    // : the activity dword's bit 8.
                    if s.ask(Ask::Activity(c))? & 8 == 0 {
                        s.act(Call::Creature57de70 { creature: c, n: 0 })?;
                    }
                }
            }
            Ok(0)
        }
        0x0e => {
            let target = m.object();
            let Some(c) = creature.filter(|_| !bad(m)) else { return Ok(0) };
            s.act(Call::ActionManager { creature: c, n: 2 })?;
            if s.yes(Ask::Exists(target))? {
                if s.yes(Ask::IsDoor(target))? && s.ask(Ask::DoorLocked(target))? == 0 {
                    s.act(Call::AddLockObjectAction { object: c, target })?;
                }
                if s.yes(Ask::IsPlaceable(target))? && s.ask(Ask::PlaceableLocked(target))? == 0 {
                    s.act(Call::AddLockObjectAction { object: c, target })?;
                }
            }
            Ok(1)
        }
        0x10 => {
            m.byte();
            m.dword();
            m.byte();
            m.byte();
            m.byte();
            Ok(0)
        }
        0x11 => {
            m.byte();
            m.byte();
            m.byte();
            Ok(0)
        }
        0x12 => cast(s, creature, stats, m),
        0x14 => {
            let a = m.word();
            let b = m.word();
            if m.overflowed() {
                return Ok(0);
            }
            if let Some(c) = creature {
                s.act(Call::CancelAction { creature: c, a: a as u32, b: b as u32 })?;
            }
            Ok(0)
        }
        0x15 => {
            let target = m.object();
            if m.overflowed() || !s.yes(Ask::Exists(target))? {
                return Ok(0);
            }
            let what = match s.ask(Ask::Kind(target))? {
                4 => Some(Writer::DebugArea),
                5 => Some(Writer::DebugCreature),
                6 => Some(Writer::DebugItem),
                9 => Some(Writer::DebugPlaceable),
                _ => None,
            };
            if let Some(what) = what {
                s.act(Call::Examine { what, player, object: target })?;
            }
            Ok(0)
        }
        0x16 => move_item(s, player, creature, m),
        0x17 => {
            let item = m.object();
            let count = m.word();
            if m.overflowed() {
                return Ok(0);
            }
            let Some(c) = commandable(s, creature)? else { return Ok(0) };
            if !s.yes(Ask::ItemById(item))? {
                return Ok(0);
            }
            s.act(Call::SplitItem { creature: c, item, count: count as u32 })?;
            Ok(0)
        }
        0x18 => {
            let Some(c) = creature else { return Ok(0) };
            if area_of(s, c)?.is_none() {
                return Ok(0);
            }
            if s.ask(Ask::PlayersMayPause)? != 0 {
                s.act(Call::TogglePause { kind: 2 })?;
            }
            Ok(0)
        }
        0x19 => {
            let on = m.boolean();
            if bad(m) {
                return Ok(0);
            }
            s.act(Call::SetPause { kind: 2, on })?;
            Ok(0)
        }
        0x1a => {
            m.boolean();
            if m.overflowed() {
                return Ok(0);
            }
            s.act(Call::WritePlayer60 { player, value: 1 })?;
            Ok(0)
        }
        0x1c => {
            let facing = normalize([m.float(), m.float(), 0.0]);
            if m.overflowed() {
                return Ok(0);
            }
            let Some(o) = s.object(Ask::PlayerObject(player))? else { return Ok(0) };
            let mut dead = false;
            if s.yes(Ask::IsCreature(o))? && s.ask(Ask::PartyMember(o))? != 0 {
                dead = (s.ask(Ask::HitPoints(o))? as i32) <= 0;
            }
            if !s.yes(Ask::Commandable(o))? || s.ask(Ask::Virtual94(o))? == 1 || dead {
                return Ok(0);
            }
            s.act(Call::SetOrientation { object: o, v: vec3(facing) })?;
            Ok(0)
        }
        0x1d => waypoint::drive_control(s, player, m),
        0x1e => {
            let target = m.object();
            if m.overflowed() {
                return Ok(0);
            }
            if !s.yes(Ask::CreatureById(target))? || s.ask(Ask::Creature10f0(target))? != 0 {
                return Ok(0);
            }
            let low = s.ask(Ask::EffectOfType { creature: target, kind: REMOVED_EFFECT_TYPE, high: false })?;
            let high = s.ask(Ask::EffectOfType { creature: target, kind: REMOVED_EFFECT_TYPE, high: true })?;
            if (low, high) != (super::NONE, super::NONE) {
                s.act(Call::RemoveEffectById { object: target, low, high })?;
            }
            Ok(0)
        }
        0x1f => {
            s.act(Call::ExportReply { player })?;
            Ok(0)
        }
        0x21 => waypoint::abort_drive_control(s, player, m),
        0x22 => waypoint::cancel_gui_timing_event(s, player),
        0x23 => talent(s, creature, stats, m),
        0x24 => {
            let from = m.object();
            let item = m.object();
            let to = m.object();
            let count = m.dword();
            if bad(m) {
                return Ok(0);
            }
            if !s.yes(Ask::CreatureById(from))? || !s.yes(Ask::ItemById(item))? || !s.yes(Ask::PlaceableById(to))? {
                return Ok(0);
            }
            s.act(Call::AddGiveItemActions { object: from, item, to, count, flag: 0 })?;
            Ok(0)
        }
        0x25 => {
            let target = m.object();
            if bad(m) {
                return Ok(0);
            }
            let Some(c) = commandable(s, creature)? else { return Ok(0) };
            s.act(Call::ActionManager { creature: c, n: 2 })?;
            if s.yes(Ask::Exists(target))? {
                if !s.yes(Ask::IsDoor(target))? {
                    return Ok(0);
                }
                if s.ask(Ask::DoorLocked(target))? != 0 {
                    s.act(Call::Creature547b40 { creature: c, target })?;
                }
            }
            Ok(1)
        }
        0x26 => {
            m.object();
            let flag = m.boolean();
            if bad(m) {
                return Ok(0);
            }
            // GetGameObject's result is dereferenced untested, and the creature taken again
            // without the test.
            let o = s.object(Ask::PlayerObject(player))?.ok_or(Decline::Refused("6/0x26 from a player without an object"))?;
            if !s.yes(Ask::IsCreature(o))? {
                return Ok(0);
            }
            s.act(Call::Creature547bb0 { creature: o, flag })
        }
        0x27 => {
            let mode = m.byte() as i8 as i32 as u32;
            let target = m.object();
            if bad(m) {
                return Ok(0);
            }
            let c = creature.ok_or(Decline::Refused("6/0x27 without a creature"))?;
            s.act(Call::Creature566410 { creature: c, args: [mode, target, 1, 0, 0, 0] })?;
            Ok(1)
        }
        _ => Ok(0),
    }
}

/// The creature, if it is there and commandable.
fn commandable(s: &mut impl Server, creature: Option<Oid>) -> Res<Option<Oid>> {
    match creature {
        Some(c) if s.yes(Ask::Commandable(c))? => Ok(Some(c)),
        _ => Ok(None),
    }
}

/// 6/2: attack. The player's creature attacks; unless solo mode is on, the client party's other
/// members without an attempted target join in.
fn attack(s: &mut impl Server, _player: u32, creature: Option<Oid>, m: &mut MessageReader) -> Res<u32> {
    let target = m.object();
    let kind = m.word();
    let Some(c) = creature.filter(|_| !bad(m)) else { return Ok(0) };
    let guarded = s.ask(Ask::ModuleTagObject(UNATTACKABLE_TAG))?;
    if guarded != INVALID
        && target == guarded
        && s.yes(Ask::Exists(target))?
        && s.yes(Ask::LocalBoolean(target, UNATTACKABLE_BOOLEAN))?
    {
        return Ok(0);
    }
    s.act(Call::AddAttackActions { creature: c, target, args: attack_args(kind) })?;
    if s.ask(Ask::PartyMember(c))? != 0 {
        let at_creature = s.yes(Ask::Exists(target))? && s.yes(Ask::IsCreature(target))?;
        let count = s.ask(Ask::ClientPartyCount)? as i32;
        if s.ask(Ask::SoloMode)? == 0 && at_creature {
            for i in 1..count.max(1) {
                let member = s
                    .object(Ask::ClientPartyMember(i as u32))?
                    .ok_or(Decline::Refused("a client party member without a server creature (the game reads null + 0x550)"))?;
                if s.ask(Ask::AttemptedTarget(member))? == INVALID {
                    s.act(Call::AddAttackActions { creature: member, target, args: ASSIST_ARGS })?;
                    s.act(Call::WriteAttackTarget554 { creature: member, target })?;
                }
            }
        }
    }
    if s.ask(Ask::AttemptedTarget(c))? != target {
        s.act(Call::WriteAttackTarget554 { creature: c, target })?;
    }
    Ok(1)
}

/// 6/5: examine. The object's type picks the writer.
fn examine(s: &mut impl Server, player: u32, creature: Option<Oid>, m: &mut MessageReader) -> Res<u32> {
    let target = m.object();
    let Some(c) = creature.filter(|_| !bad(m)) else { return Ok(0) };
    if !s.yes(Ask::Exists(target))? {
        return Ok(1);
    }
    let writer = |what| Call::Examine { what, player, object: target };
    match s.ask(Ask::Kind(target))? {
        5 => s.act(writer(Writer::CreatureData)),
        // return_false_4(target) on the creature first: nothing.
        6 => s.act(writer(Writer::ItemData)),
        7 => {
            let area = area_unchecked(s, c)?;
            s.act(Call::UseSkill { creature: c, skill: 1, sub: 0x66, target, location: [0; 3], area, item: INVALID, flag: 0 })?;
            Ok(1)
        }
        9 => s.act(writer(Writer::PlaceableData)),
        10 => s.act(writer(Writer::DoorData)),
        _ => {
            s.act(Call::ServerChat { player, text: EXAMINE_UNHANDLED.to_vec() })?;
            Ok(1)
        }
    }
}

/// 6/0x12: cast a Force power (the message the client sends most). Flags: 1 a target follows,
/// 2 a location, 4 (not sent by the client) skips the cast.
fn cast(s: &mut impl Server, creature: Option<Oid>, stats: bool, m: &mut MessageReader) -> Res<u32> {
    let spell = m.dword();
    let a = m.byte();
    let b = m.byte();
    let c = m.byte();
    let flags = m.byte();
    let target = if flags & 1 != 0 { m.object() } else { INVALID };
    let (location, at_location) = if flags & 2 != 0 { ([m.float(), m.float(), m.float()], 1) } else { ([0.0; 3], 0) };
    let flag4 = u32::from(flags & 4 != 0);
    if bad(m) {
        return Ok(0);
    }
    let Some(cr) = creature.filter(|_| stats) else { return Ok(0) };
    if flag4 != 0 || !s.yes(Ask::CanCast { creature: cr, spell, a, b, c })? {
        return Ok(0);
    }
    if s.ask(Ask::InCombat(cr))? != 1 {
        s.act(Call::ActionManager { creature: cr, n: 1 })?;
    }
    let [x, y, z] = vec3(location);
    let args = [spell, a as u32, b as u32, c as u32, flag4, x, y, z, target, 1, at_location, 1, 0, 0, 0, u32::MAX, 0xff, 0];
    s.act(Call::AddCastSpellActions { creature: cr, args })?;
    if s.ask(Ask::PartyMember(cr))? != 0 && s.ask(Ask::PartyTable250)? & 1 != 0 {
        s.act(Call::WritePartyTable24c { value: 1 })?;
        if let Some(area) = area_of(s, cr)? {
            let event = ScriptEvent { kind: 0xb, integers: vec![(0, 0xfa1)] };
            s.act(Call::AddEvent { caller: area, object: area, kind: 10, event })?;
        }
    }
    Ok(0)
}

/// 6/0x23: use a talent on an object or at a location.
fn talent(s: &mut impl Server, creature: Option<Oid>, stats: bool, m: &mut MessageReader) -> Res<u32> {
    let talent = m.dword();
    let byte = m.byte();
    let flags = m.byte();
    let target = if flags & 1 != 0 { m.object() } else { INVALID };
    let location = if flags & 2 != 0 { [m.float(), m.float(), m.float()] } else { [0.0; 3] };
    if bad(m) {
        return Ok(0);
    }
    let Some(c) = creature.filter(|_| stats) else { return Ok(0) };
    s.act(Call::ActionManager { creature: c, n: 1 })?;
    if target != INVALID {
        s.act(Call::AddUseTalentOnObjectActions { creature: c, args: [0, talent, target, 0xfe, INVALID, u32::MAX, byte as u32, 0] })?;
    } else {
        s.act(Call::AddUseTalentAtLocationActions {
            creature: c,
            args: [0, talent, 0, 0xfe, INVALID, u32::MAX, byte as u32, 0],
            location: vec3(location),
        })?;
    }
    Ok(0)
}

/// 6/0x16: an item moved onto another (a stack): from the player's inventory, or out of the
/// container the player has open (the placeable's item taken into the creature's repository).
fn move_item(s: &mut impl Server, player: u32, creature: Option<Oid>, m: &mut MessageReader) -> Res<u32> {
    let first = m.object();
    let second = m.object();
    if m.overflowed() {
        return Ok(0);
    }
    let Some(c) = commandable(s, creature)? else { return Ok(0) };
    if !s.yes(Ask::ItemById(first))? || !s.yes(Ask::ItemById(second))? {
        return Ok(0);
    }
    let mut merge = false;
    let first_owner = s.ask(Ask::ItemPossessor(first))?;
    let second_owner = s.ask(Ask::ItemPossessor(second))?;
    if first_owner == second_owner && c == second_owner {
        merge = true;
    }
    let mut container_item = None;
    if second_owner == c {
        merge = true;
    } else if s.yes(Ask::ItemById(second_owner))? {
        container_item = Some(second_owner);
        if s.ask(Ask::ItemPossessor(second_owner))? == c {
            merge = true;
        }
    }
    let mut second = second;
    if s.ask(Ask::PlayerOpenContainer(player))? == second_owner && first_owner == c {
        match container_item {
            // The game compares the container's (a CSWSItem's own id) with its id: never
            // different.
            Some(_) => {}
            None => {
                if s.yes(Ask::PlaceableById(second_owner))? {
                    s.act(Call::PlaceableRemoveItem { placeable: second_owner, item: second })?;
                    let added = s.act(Call::CreatureRepositoryAddItem { creature: c, item: second })?;
                    let kept = s.last_item_out()?;
                    if added == 0 {
                        // Back into the placeable's own repository, with what AddItem left.
                        let kept = kept_item(kept)?;
                        s.act(Call::PlaceableRepositoryAddItem { placeable: second_owner, item: kept })?;
                        second = kept;
                        // Its own out-item isn't read again unless the merge below runs, and
                        // this path doesn't set `merge`.
                        let _ = s.last_item_out()?;
                    } else {
                        second = kept_item(kept)?;
                        s.act(Call::ItemSetPossessor { item: second, owner: c, a: 1, b: 0, c: INVALID })?;
                        merge = true;
                    }
                }
            }
        }
    }
    if merge {
        s.act(Call::MergeItems { creature: c, item: first, other: second })?;
        s.act(Call::ItemSetPossessor { item: first, owner: c, a: 1, b: 0, c: INVALID })?;
    }
    Ok(0)
}

fn kept_item(id: u32) -> Res<Oid> {
    if id == super::NONE { Err(Decline::Refused("AddItem left no item (the game goes on with null)")) } else { Ok(id) }
}
