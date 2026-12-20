//! - 1 equip `(item, slot)` and 7 unequip `(item, to)`: on the party member the host's equip
//! screen shows, or, with none
//! (-1), the player's creature. The actions are cleared, the item equipped or unequipped, and
//! an attack the creature's round was on queued again. Otherwise the client is told it was
//! cancelled. coop_inventory.rs patches the screen's member for a guest's message.
//! - 3 drop `(item, x, y, z)` (the point 0.1 higher), 5 pick up `(item, from, byte)`.
//! - 0xb swap `(item, BOOL, [item])`: the quick-slot swap between two equipped weapons.
//! - 0xc "itemuse": the item's script. 0xd: learn a scroll (the reply only).

use super::input::bad;
use super::{Ask, AskExt, Call, Cancel, Decline, INVALID, MessageReader, NONE, Oid, Res, Server, vec3};

/// AddAttackActions' arguments after the target, for the attack an equip or unequip resumes.
pub const RESUME_ARGS: [u32; 14] = [0, 0, 0, 0, 0, 1, 1, 0x2719, 0x5dc, 1, 0, 0, 4, 0];
/// The drop point's lift (the float 0.1 as a double).
pub const DROP_LIFT: f64 = 0.100_000_001_490_116_12;
/// 12/0xc's script.
pub const ITEM_USE_SCRIPT: &[u8] = b"itemuse";

/// The player's creature, as these cases take it: `GetGameObject` dereferenced untested.
fn player_creature(s: &mut impl Server, player: u32) -> Res<Option<Oid>> {
    let o = s.object(Ask::PlayerObject(player))?.ok_or(Decline::Refused("an inventory message from a player without an object"))?;
    Ok(s.yes(Ask::IsCreature(o))?.then_some(o))
}

/// The creature the equip screen acts on: the member it shows, or the player's creature.
/// `Err(None)` when the member's slot has no object (the handler returns 0).
fn equip_target(s: &mut impl Server, player: u32) -> Res<Result<Option<Oid>, ()>> {
    let member = s.ask(Ask::EquipScreenMember)?;
    if member == u32::MAX {
        return Ok(Ok(player_creature(s, player)?));
    }
    match s.object(Ask::PartyNpc(member))? {
        Some(npc) => {
            if !s.yes(Ask::IsCreature(npc))? {
                return Err(Decline::Refused("the equip screen's party member isn't a creature (the game uses it as one)"));
            }
            Ok(Ok(Some(npc)))
        }
        None => Ok(Err(())),
    }
}

/// The item's base item's slots, refused where the game dereferences a null base item.
fn slots(s: &mut impl Server, item: Oid) -> Res<u32> {
    if !s.yes(Ask::BaseItemExists(item))? {
        return Err(Decline::Refused("an item without a base item (the game dereferences null)"));
    }
    s.ask(Ask::BaseItemSlots(item))
}

/// A resumed attack after an equip change: the round's target, if any.
fn resume_attack(s: &mut impl Server, c: Oid) -> Res<()> {
    let target = s.ask(Ask::RoundTarget(c))?;
    if target != INVALID {
        s.act(Call::AddAttackActions { creature: c, target, args: RESUME_ARGS })?;
    }
    Ok(())
}

/// `CItemRepository::GetItemInRepository(item, 1)` on the creature's repository, or the
/// inventory's `GetItemInInventory(item)`.
fn carried(s: &mut impl Server, c: Oid, item: Oid) -> Res<bool> {
    Ok(s.yes(Ask::InRepository { creature: c, item })? || s.yes(Ask::InInventory { creature: c, item })?)
}

pub fn handle(s: &mut impl Server, player: u32, minor: u8, m: &mut MessageReader) -> Res<u32> {
    if m.overflowed() {
        return Ok(0);
    }
    match minor {
        0x01 => {
            let item = m.object();
            let slot = m.dword();
            if bad(m) {
                return Ok(0);
            }
            let Ok(target) = equip_target(s, player)? else { return Ok(0) };
            let mut wanted = slot;
            if wanted == 0x80000 {
                wanted |= 0x20;
            }
            if wanted == 0x40000 {
                wanted |= 0x10;
            }
            if let Some(c) = target
                && s.yes(Ask::Exists(item))?
                && s.yes(Ask::IsItem(item))?
                && slots(s, item)? & wanted != 0
            {
                s.act(Call::ClearAllActions { object: c, flag: 1 })?;
                s.act(Call::RoundRemoveAllActions { creature: c })?;
                s.act(Call::AddEquipItemActions { creature: c, item, args: [slot, 1, 1, 0, 1, 0, 0] })?;
                resume_attack(s, c)?;
                return Ok(1);
            }
            s.act(Call::InventoryCancel { what: Cancel::Equip, player, item, slot })?;
            Ok(0)
        }
        0x03 => {
            let item = m.object();
            let x = m.float();
            let y = m.float();
            let z = m.float();
            if bad(m) {
                return Ok(0);
            }
            let location = [x, y, (z as f64 + DROP_LIFT) as f32];
            match player_creature(s, player)? {
                Some(c) => {
                    s.act(Call::ActionManager { creature: c, n: 2 })?;
                    s.act(Call::AddDropItemActions { creature: c, item, location: vec3(location), flag: 0 })?;
                    Ok(1)
                }
                None => {
                    s.act(Call::InventoryCancel { what: Cancel::Drop, player, item, slot: 0 })?;
                    Ok(0)
                }
            }
        }
        0x05 => {
            let item = m.object();
            let from = m.object();
            let byte = m.byte();
            if bad(m) {
                return Ok(0);
            }
            match player_creature(s, player)? {
                Some(c) => {
                    s.act(Call::ActionManager { creature: c, n: 2 })?;
                    s.act(Call::AddPickUpItemActions { creature: c, item, from, byte: byte as u32 })?;
                    Ok(1)
                }
                None => {
                    s.act(Call::InventoryCancel { what: Cancel::Pickup, player, item, slot: 0 })?;
                    Ok(0)
                }
            }
        }
        0x07 => {
            let item = m.object();
            let to = m.object();
            if bad(m) {
                return Ok(0);
            }
            let Ok(target) = equip_target(s, player)? else { return Ok(0) };
            if let Some(c) = target
                && s.yes(Ask::Exists(item))?
                && s.yes(Ask::IsItem(item))?
            {
                s.act(Call::ClearAllActions { object: c, flag: 1 })?;
                s.act(Call::RoundRemoveAllActions { creature: c })?;
                s.act(Call::AddUnequipActions { creature: c, item, args: [to, 1, 1, 0, 0, 0] })?;
                resume_attack(s, c)?;
                return Ok(1);
            }
            s.act(Call::InventoryCancel { what: Cancel::Unequip, player, item, slot: 0 })?;
            Ok(0)
        }
        0x0b => swap(s, player, m),
        0x0c => {
            let item = m.object();
            if bad(m) {
                return Ok(0);
            }
            s.act(Call::RunScript { script: ITEM_USE_SCRIPT.to_vec(), object: item, flag: 1 })?;
            Ok(0)
        }
        0x0d => {
            let item = m.object();
            if bad(m) {
                return Ok(0);
            }
            if player_creature(s, player)?.is_none() {
                return Ok(0);
            }
            // return_false_4(item) on the creature first: nothing.
            s.act(Call::LearnScroll { player, item, n: 0xe })?;
            Ok(1)
        }
        _ => Ok(0),
    }
}

/// 12/0xb: swap the weapons in the two hands (or unequip both).
fn swap(s: &mut impl Server, player: u32, m: &mut MessageReader) -> Res<u32> {
    let first_id = m.object();
    let has_second = m.boolean();
    if m.overflowed() {
        return Ok(0);
    }
    let second_id = if has_second != 0 { m.object() } else { INVALID };
    if bad(m) {
        return Ok(0);
    }
    let Some(c) = player_creature(s, player)? else { return Ok(0) };
    if !s.yes(Ask::HasInventory(c))? {
        return Ok(0);
    }
    // The items as GetItemByGameObjectID finds them (None: null, which the inventory tests take
    // as OBJECT_INVALID's slot).
    let first = s.yes(Ask::ItemById(first_id))?.then_some(first_id);
    let second = s.yes(Ask::ItemById(second_id))?.then_some(second_id);
    let as_arg = |i: Option<Oid>| i.unwrap_or(NONE);
    let mut first_ok = false;
    let mut second_ok = false;
    if let Some(a) = first
        && s.yes(Ask::InInventory { creature: c, item: a })?
        && s.yes(Ask::BaseItemExists(a))?
    {
        let bits = s.ask(Ask::BaseItemSlots(a))?;
        for i in 0..16 {
            if bits & (1 << i) != 0
                && s.ask(Ask::SlotOf { creature: c, item: a })? == 1 << i
                && (second_id == INVALID || s.ask(Ask::SlotOf { creature: c, item: a })? == 0x10)
            {
                first_ok = true;
            }
        }
    }
    if second_id == INVALID {
        second_ok = true;
    } else if s.yes(Ask::InInventory { creature: c, item: as_arg(second) })? {
        let b = second.ok_or(Decline::Refused("a swap with a second id that isn't an item (the game reads null's base item)"))?;
        if s.yes(Ask::BaseItemExists(b))? {
            let bits = s.ask(Ask::BaseItemSlots(b))?;
            for i in 0..16 {
                if bits & (1 << i) != 0 && s.ask(Ask::SlotOf { creature: c, item: b })? == 1 << i {
                    second_ok = true;
                }
            }
        }
    }
    let Some(a) = first else { return Ok(0) };
    if !carried(s, c, a)? {
        return Ok(0);
    }
    if first_ok && second_ok {
        s.act(Call::AddUnequipActions { creature: c, item: a, args: [INVALID, 1, 0, 0, 0, 0] })?;
        if let Some(b) = second {
            s.act(Call::AddUnequipActions { creature: c, item: b, args: [INVALID, 1, 0, 0, 0, 0] })?;
        }
        return Ok(1);
    }
    if let Some(b) = second
        && carried(s, c, b)?
    {
        if !s.yes(Ask::BaseItemExists(b))? {
            return Err(Decline::Refused("a swap's second item without a base item (the game reads null's byte 9)"));
        }
        if s.ask(Ask::BaseItemByte9(b))? != 0 {
            s.act(Call::AddEquipItemActions { creature: c, item: b, args: [0x20, 1, 0, 0, 1, 0, 0] })?;
        } else {
            let bits = s.ask(Ask::BaseItemSlots(b))?;
            if let Some(i) = (0..20).find(|i| bits & (1 << i) != 0) {
                s.act(Call::AddEquipItemActions { creature: c, item: b, args: [1 << i, 1, 0, 0, 1, 0, 0] })?;
            }
        }
    }
    if carried(s, c, a)? {
        if !s.yes(Ask::BaseItemExists(a))? {
            return Ok(0);
        }
        let bits = s.ask(Ask::BaseItemSlots(a))?;
        if s.ask(Ask::BaseItemByte9(a))? != 0 && bits & 0x10 != 0 {
            s.act(Call::AddEquipItemActions { creature: c, item: a, args: [0x10, 1, 0, 0, 1, 0, 0] })?;
        } else if let Some(i) = (0..20).find(|i| bits & (1 << i) != 0) {
            s.act(Call::AddEquipItemActions { creature: c, item: a, args: [1 << i, 1, 0, 0, 1, 0, 0] })?;
        }
    }
    if let Some(b) = second {
        let right = s.object(Ask::ItemInSlot { creature: c, slot: 0x10 })?;
        let left = s.object(Ask::ItemInSlot { creature: c, slot: 0x20 })?;
        if let Some(r) = right
            && r != a
        {
            s.act(Call::AddUnequipActions { creature: c, item: r, args: [INVALID, 1, 0, 0, 0, 0] })?;
        }
        if let Some(l) = left
            && l != b
        {
            s.act(Call::AddUnequipActions { creature: c, item: l, args: [INVALID, 1, 0, 0, 0, 0] })?;
        }
    }
    Ok(1)
}
