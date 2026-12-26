use crate::acquire::{add_item, creature_remove_item, item_repository, remove_from_repository, set_possessor};
use crate::{Answer, INVALID, Need, World, event, item_type, slot};

/// `CSWInventory::GetItemInSlot(mask)`: the item in the slot (`GetItemByGameObjectID`
/// of its id), None for an empty slot, a slot bit GetSlot has no place for, or an id that names no
/// item.
pub fn item_in_slot<W: World + ?Sized>(w: &W, creature: u32, mask: u32) -> Answer<Option<u32>> {
    let Some(i) = slot::index(mask) else { return Ok(None) };
    let id = w.slot_id(creature, i)?;
    Ok(w.item_exists(id).then_some(id))
}

/// `CSWInventory::GetItemInInventory(item)`: one of the 20 ids is the item's.
pub fn is_worn<W: World + ?Sized>(w: &W, creature: u32, item: u32) -> Answer<bool> {
    for i in 0..slot::COUNT {
        if w.slot_id(creature, i)? == item {
            return Ok(true);
        }
    }
    Ok(false)
}

/// `CSWInventory::GetSlotFromItem(item)`: the slot bit of the first id that is the
/// item's (indices 0-10 are bits 0-10, the rest bits 14 and up), 0 where none is.
pub fn slot_of<W: World + ?Sized>(w: &W, creature: u32, item: u32) -> Answer<u32> {
    for i in 0..slot::COUNT {
        if w.slot_id(creature, i)? == item {
            return Ok(slot::mask(i));
        }
    }
    Ok(0)
}

/// (`this` the inventory): the slot GetSlot finds takes the item's id
/// nothing for a bit it has no place for.
fn inventory_put<W: World + ?Sized>(w: &mut W, creature: u32, mask: u32, item: u32) {
    if let Some(i) = slot::index(mask) {
        w.set_slot_id(creature, i, item);
    }
}

/// (`this` the inventory): the first of the 20 ids that is the item's
/// becomes OBJECT_INVALID. Whether one was.
fn inventory_take<W: World + ?Sized>(w: &mut W, creature: u32, item: u32) -> Answer<bool> {
    for i in 0..slot::COUNT {
        if w.slot_id(creature, i)? == item {
            w.set_slot_id(creature, i, INVALID);
            return Ok(true);
        }
    }
    Ok(false)
}

/// : the lowest of the base item's EquipableSlots bits from bit 0 to bit 10
/// and 14 to 19, 0 for none (bits 11-13 aren't tested).
pub fn first_slot(slots: u32) -> u32 {
    (0..11).chain(14..20).map(|b| 1u32 << b).find(|&bit| slots & bit != 0).unwrap_or(0)
}

/// The base item row of an item, read where the game reads it without a null check.
fn facts<W: World + ?Sized>(w: &W, item: u32) -> Answer<crate::BaseFacts> {
    let base = w.item_base(item)?;
    w.base_facts(base)?.need()
}

/// `CSWSCreature::SetLastInstantEquip(mask, value)`: the right hand's or
/// the left's; nothing for another slot.
pub fn set_last_instant_equip<W: World + ?Sized>(w: &mut W, creature: u32, mask: u32, value: u32) {
    match mask {
        slot::RIGHT_HAND => w.set_last_instant_equip(creature, false, value),
        slot::LEFT_HAND => w.set_last_instant_equip(creature, true, value),
        _ => {}
    }
}

/// (`this` the creature; its three arguments aren't read): the stats' is
/// the BaseAC of what the body slot holds, 0 for nothing or a base item the table lacks.
pub fn update_armor_ac<W: World + ?Sized>(w: &mut W, creature: u32) -> Answer<()> {
    let ac = match item_in_slot(w, creature, slot::BODY)? {
        Some(armour) => w.base_facts(w.item_base(armour)?)?.map_or(0, |f| f.base_ac),
        None => 0,
    };
    w.set_armor_base_ac(creature, ac);
    Ok(())
}

/// `CExoString::AsINT`: leading white space, a sign, the digits.
fn atol(text: &[u8]) -> i32 {
    let mut i = 0;
    while i < text.len() && matches!(text[i], b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c) {
        i += 1;
    }
    let negative = text.get(i) == Some(&b'-');
    if matches!(text.get(i), Some(b'-' | b'+')) {
        i += 1;
    }
    let mut value: i32 = 0;
    while let Some(d) = text.get(i).filter(|c| c.is_ascii_digit()) {
        value = value.wrapping_mul(10).wrapping_add((d - b'0') as i32);
        i += 1;
    }
    if negative { value.wrapping_neg() } else { value }
}

/// The appearance switch EquipItem and UnequipItem make from appearance.2da: the creature's
/// appearance row's `column` (an empty string where the cell isn't found); a cell "&N" with N
/// not 0 and not the appearance it has (compared as 32 bits: the stats' word zero-extended)
/// changes it to N (the word).
fn appearance_from_column<W: World + ?Sized>(w: &mut W, creature: u32, column: &str) -> Answer<()> {
    let row = w.appearance(creature);
    let cell = w.appearance_cell(row, column)?.unwrap_or_default();
    if cell.first() != Some(&b'&') {
        return Ok(());
    }
    let n = atol(&cell[1..]) as u32;
    if n != 0 && w.appearance(creature) as u32 != n {
        w.change_appearance(creature, n as u16);
    }
    Ok(())
}

/// Handmaiden's own robes (EquipItem on the body slot, her tag "handmaiden"): body variation 2
/// wears appearance 0x29d at an alignment of 40 or less, 0x1c6 above; any other armour 0x27e.
const HANDMAIDEN: &[u8] = b"handmaiden";
const HANDMAIDEN_DARK: u16 = 0x29d;
const HANDMAIDEN_LIGHT: u16 = 0x1c6;
const HANDMAIDEN_OTHER: u16 = 0x27e;
/// The item tag the tutorial's "melee weapon" hint (flag 8) is not shown for.
const PRACTICE_SWORD: &[u8] = b"pl_sword";
/// Base items 8, 9 and 10: the lightsabers, the tutorial's flag 0x40.
const LIGHTSABERS: [u32; 3] = [8, 9, 10];

/// `CExoString::CompareNoCase(text)`: equal, ignoring ASCII case (an empty tag is
/// never one of these names).
fn same_name(tag: &[u8], name: &[u8]) -> bool {
    tag.eq_ignore_ascii_case(name)
}

pub fn equip_item<W: World + ?Sized>(w: &mut W, creature: u32, mask: u32, item: u32, apply: u32, loading: u32, instant: u32) -> Answer<u32> {
    if is_worn(w, creature, item)? {
        unequip_item(w, creature, item)?;
    }
    let second_set = mask == slot::RIGHT_HAND_2 || mask == slot::LEFT_HAND_2;
    if apply != 0 && !second_set {
        w.apply_item_properties(item, creature, mask, loading);
    }
    inventory_put(w, creature, mask, item);
    update_armor_ac(w, creature)?;
    w.update_combat_information(creature);
    let hand = mask == slot::RIGHT_HAND || mask == slot::LEFT_HAND;
    if !w.gui_keeps_combat_state() && instant == 0 && loading == 0 && hand {
        w.set_combat_state(creature, 1, 2, 0);
    }
    if !second_set {
        let weight = w.item_weight(item)?;
        let worn = w.worn_weight(creature);
        w.set_worn_weight(creature, weight.wrapping_add(worn));
        let module = w.module_id();
        w.post_event(creature, module, event::EQUIPPED, None, &[item]);
    }
    if w.is_party_member(creature)
        && (hand || mask == slot::BODY)
        && let Some(flags) = w.tutorial_flags()
    {
        let mut hint = None;
        if hand {
            if flags & 4 != 0 {
                hint = Some(4);
            } else if flags & 8 != 0 && !same_name(&w.tag(item), PRACTICE_SWORD) {
                hint = Some(8);
            }
            if hint.is_none() && flags & 0x20 != 0 && facts(w, item)?.ranged != 0 {
                hint = Some(0x20);
            }
            if hint.is_none() && flags & 0x40 != 0 && LIGHTSABERS.contains(&w.item_base(item)?) {
                hint = Some(0x40);
            }
        } else if flags & 0x10 != 0 {
            hint = Some(0x10);
        }
        if let Some(hint) = hint {
            w.set_tutorial_hint(hint);
            if let Some(area) = w.area_of(creature) {
                w.post_event(area, area, event::USER_DEFINED, Some(event::TUTORIAL_HINT), &[]);
            }
        }
    }
    if mask == slot::BODY {
        let variation = w.item_body_variation(item);
        if same_name(&w.tag(creature), HANDMAIDEN) {
            if variation == 2 {
                let robe = if w.alignment(creature) <= 0x28 { HANDMAIDEN_DARK } else { HANDMAIDEN_LIGHT };
                if w.appearance(creature) != robe {
                    w.change_appearance(creature, robe);
                }
                return Ok(1);
            }
            if w.appearance(creature) != HANDMAIDEN_OTHER {
                w.change_appearance(creature, HANDMAIDEN_OTHER);
            }
        }
        let letter = b'@' + variation.clamp(1, 12);
        let column = format!("Model{}", letter as char);
        appearance_from_column(w, creature, &column)?;
    }
    Ok(1)
}

pub fn unequip_item<W: World + ?Sized>(w: &mut W, creature: u32, item: u32) -> Answer<()> {
    let base = facts(w, item)?;
    let first = first_slot(base.equipable_slots);
    let mask = slot_of(w, creature, item)?;
    let second_set = mask == slot::RIGHT_HAND_2 || mask == slot::LEFT_HAND_2;
    if !second_set {
        w.remove_item_properties(item, creature, mask);
    }
    inventory_take(w, creature, item)?;
    update_armor_ac(w, creature)?;
    w.mark_unequipped(creature);
    if !second_set {
        let weight = w.item_weight(item)?;
        let worn = w.worn_weight(creature);
        w.set_worn_weight(creature, worn.saturating_sub(weight));
    }
    if base.item_type == item_type::STEALTH_UNIT && w.stealth_mode(creature) == 1 {
        w.toggle_stealth(creature);
    }
    if first == slot::BODY {
        appearance_from_column(w, creature, "ModelA")?;
    }
    Ok(())
}

/// `CSWSCreature::CanUnEquipWeapon(item)` and (`second`: the
/// second set's hands): 2 (3) when the item is in the right hand and the left holds a weapon
/// (its base item's WeaponType), which then moves across (the client's two hand entries are
/// cleared); else 1.
pub fn can_unequip_weapon<W: World + ?Sized>(w: &mut W, creature: u32, item: u32, second: bool) -> Answer<u8> {
    let (right, left) = if second { (slot::RIGHT_HAND_2, slot::LEFT_HAND_2) } else { (slot::RIGHT_HAND, slot::LEFT_HAND) };
    if item_in_slot(w, creature, right)? == Some(item)
        && let Some(other) = item_in_slot(w, creature, left)?
        && facts(w, other)?.weapon_type != 0
    {
        w.clear_client_hands(creature, second);
        return Ok(if second { 3 } else { 2 });
    }
    Ok(1)
}

#[allow(clippy::too_many_arguments)]
pub fn run_unequip<W: World + ?Sized>(w: &mut W, creature: u32, item: u32, container: u32, search: u32, mut out: Option<&mut Option<u32>>, instant: u32, last: u32) -> Answer<u32> {
    let client = if w.gui_party_inventory() {
        let player = w.player_creature().need()?;
        w.client_of(player)
    } else {
        w.client_of(creature)
    };
    if let Some(o) = out.as_deref_mut() {
        *o = None;
    }
    let cancel = |w: &mut W| -> Answer<u32> {
        if let Some(player) = client {
            w.send_unequip_cancel(player, item);
        }
        Ok(0)
    };
    if !w.item_exists(item) || w.item_possessor(item) != creature || !is_worn(w, creature, item)? {
        return cancel(w);
    }
    let repo = if container == INVALID {
        Some(item_repository(w, creature, true)?)
    } else if w.item_exists(container) && w.item_possessor(container) == creature {
        w.bag_repo(container)?
    } else {
        None
    };
    let Some(repo) = repo else {
        return cancel(w);
    };
    let in_hand = item_in_slot(w, creature, slot::RIGHT_HAND)? == Some(item) || item_in_slot(w, creature, slot::LEFT_HAND)? == Some(item);
    let main_set = in_hand || !(item_in_slot(w, creature, slot::RIGHT_HAND_2)? == Some(item) || item_in_slot(w, creature, slot::LEFT_HAND_2)? == Some(item));
    let code = can_unequip_weapon(w, creature, item, !main_set)?;
    if !matches!(code, 1..=3) {
        return cancel(w);
    }
    let mask = slot_of(w, creature, item)?;
    set_last_instant_equip(w, creature, mask, instant);
    unequip_item(w, creature, item)?;
    let mut held = Some(item);
    if add_item(w, repo, &mut held, search, 0, false)? == 0 {
        w.drop_at_feet(creature, held.need()?);
    }
    // The hand's other weapon moves across.
    let moved = if code == 1 {
        None
    } else {
        let (from, to) = if code == 3 { (slot::LEFT_HAND_2, slot::RIGHT_HAND_2) } else { (slot::LEFT_HAND, slot::RIGHT_HAND) };
        let other = item_in_slot(w, creature, from)?;
        if let Some(other) = other {
            unequip_item(w, creature, other)?;
            equip_item(w, creature, to, other, 1, 0, 0)?;
        }
        Some(other)
    };
    if let Some(o) = out {
        *o = held;
    }
    // When `add_item` merged the unequipped item into an existing stack (`held == None`),
    // it was consumed into that stack; only set possessor when a standalone item remains.
    if let Some(h) = held {
        let owner = if container == INVALID { creature } else { container };
        set_possessor(w, h, owner, 0, 0, INVALID)?;
    }
    let Some(player) = client else { return Ok(0) };
    match moved {
        None => w.send_unequipped(player, item, instant, last),
        Some(other) => {
            let other = other.need()?;
            w.send_unequipped(player, other, instant, last);
            w.send_unequipped(player, held.unwrap_or(item), instant, last);
        }
    }
    Ok(1)
}

/// The repository RunEquip takes the item out of: the creature's (the party's for a party
/// member) when the creature holds the item, a bag's the creature holds (None for a bag without
/// one: the game would read through null), and for a creature the client's party lists or the
/// party table counts as available, the creature's when the item's holder is in the party too,
/// or a bag held by an available creature. `Err(None)`: none of these (the equip is refused).
fn equip_source<W: World + ?Sized>(w: &W, creature: u32, item: u32) -> Answer<Result<Option<W::Repo>, ()>> {
    let holder = w.item_possessor(item);
    if holder == creature {
        return Ok(Ok(Some(item_repository(w, creature, true)?)));
    }
    if w.item_exists(holder) && w.item_possessor(holder) == creature {
        return Ok(Ok(w.bag_repo(holder)?));
    }
    if w.client_party_member(creature) || w.party_available(creature) {
        if w.client_party_member(holder) || w.party_available(holder) {
            return Ok(Ok(Some(item_repository(w, creature, true)?)));
        }
        if w.item_exists(holder) && w.party_available(w.item_possessor(holder)) {
            return Ok(Ok(w.bag_repo(holder)?));
        }
    }
    Ok(Err(()))
}

/// An occupant RunEquip takes out of the way: UnequipItem, then AddItem into the creature's
/// repository (GetItemRepository(1), not new); where that refuses it, the creature's RemoveItem
/// and the item at its feet.
fn displace<W: World + ?Sized>(w: &mut W, creature: u32, occupant: u32) -> Answer<()> {
    unequip_item(w, creature, occupant)?;
    let repo = item_repository(w, creature, true)?;
    let mut held = Some(occupant);
    if add_item(w, repo, &mut held, 1, 0, false)? == 0 {
        let held = held.need()?;
        creature_remove_item(w, creature, held, 0, 1)?;
        w.drop_at_feet(creature, held);
    }
    Ok(())
}

pub fn run_equip<W: World + ?Sized>(w: &mut W, creature: u32, item: u32, mask: u32, instant: u32) -> Answer<u32> {
    let client = w.client_of(creature);
    let cancel = |w: &mut W, slot: u32| -> Answer<u32> {
        if let Some(player) = client {
            w.send_equip_cancel(player, item, slot);
        }
        Ok(0)
    };
    if !w.item_exists(item) {
        return cancel(w, mask);
    }
    let Ok(source) = equip_source(w, creature, item)? else {
        return cancel(w, mask);
    };
    let mut mask = mask;
    let code = w.can_equip_item(creature, item, &mut mask)?;
    let mut equipped = item;
    let into = |w: &mut W, equipped: &mut u32, instant_for_equip: u32| -> Answer<()> {
        if w.item_stack(*equipped) > 1 {
            *equipped = crate::store::split_item(w, *equipped, 1)?.need()?;
        }
        // GetItemInRepository on a null repository would read through it.
        let repo = source.need()?;
        if w.repo_ids(repo)?.contains(equipped) {
            remove_from_repository(w, repo, *equipped)?;
        }
        if w.item_possessor(*equipped) != creature {
            set_possessor(w, *equipped, creature, 0, 0, INVALID)?;
        }
        equip_item(w, creature, mask, *equipped, 1, 0, instant_for_equip)?;
        let at = slot_of(w, creature, *equipped)?;
        set_last_instant_equip(w, creature, at, instant);
        Ok(())
    };
    match code {
        1 => into(w, &mut equipped, instant)?,
        2..=4 => {
            let mut moved = false;
            match code {
                2 => {
                    if let Some(occupant) = item_in_slot(w, creature, mask)?
                        && (facts(w, item)?.stacking < 2 || !w.compare_item(occupant, item)?)
                    {
                        displace(w, creature, occupant)?;
                        moved = true;
                    }
                }
                _ => {
                    let (right, left) = if code == 3 { (slot::RIGHT_HAND, slot::LEFT_HAND) } else { (slot::RIGHT_HAND_2, slot::LEFT_HAND_2) };
                    for hand in [right, left] {
                        if let Some(occupant) = item_in_slot(w, creature, hand)? {
                            displace(w, creature, occupant)?;
                            moved = true;
                        }
                    }
                }
            }
            if !moved {
                return cancel(w, mask);
            }
            into(w, &mut equipped, 0)?;
        }
        _ => return cancel(w, mask),
    }
    let right = item_in_slot(w, creature, slot::RIGHT_HAND)?;
    let left = item_in_slot(w, creature, slot::LEFT_HAND)?;
    let ranged = |w: &W, i: Option<u32>| -> Answer<bool> {
        match i {
            Some(i) => Ok(facts(w, i)?.ranged != 0),
            None => Ok(false),
        }
    };
    let end = match w.combat_mode(creature) {
        5 => right.is_some() || left.is_some(),
        6 => right.is_none() || !ranged(w, right)?,
        1..=3 => right.is_some() && ranged(w, right)?,
        _ => false,
    };
    if end {
        w.set_combat_mode(creature, 0, 1);
    }
    Ok(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_slot_skips_bits_eleven_to_thirteen() {
        assert_eq!(first_slot(0x2), 0x2);
        assert_eq!(first_slot(0x30), 0x10);
        assert_eq!(first_slot(0x3800), 0);
        assert_eq!(first_slot(0x3800 | 0x4000), 0x4000);
        assert_eq!(first_slot(0x20400), 0x400);
        assert_eq!(first_slot(0x100000), 0);
    }

    #[test]
    fn atol_reads_as_the_crt_does() {
        assert_eq!(atol(b"123"), 123);
        assert_eq!(atol(b"  -7x"), -7);
        assert_eq!(atol(b"+42"), 42);
        assert_eq!(atol(b""), 0);
        assert_eq!(atol(b"abc"), 0);
    }
}
