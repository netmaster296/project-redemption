//! The screens work on the server's items directly (single player: the client holds the server
//! objects), so the rules are over plain data: an item's base `ItemType`, the rows of upgrade.2da
//! and the property lists as `Vec<P>` with the marker word read and written
//! through closures, because tsl-items does not know tsl-world's `ItemProperty`. `add_upgrade` and
//! `remove_upgrade` are the same two functions over [`World`], on the game's 0x1c-byte records.

use crate::{Answer, Left, World, property_mark, set_property_mark};

/// A slot of the upgrade screen: the UpgradeType (upgrade.2da) it takes, -1 for the lightsaber's
/// crystal slot (upcrystals.2da instead), the icon shown while it is empty and the GUI string of
/// its name. Read from (12 bytes a slot, 6 slots, 0x48 a category).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub upgrade_type: i32,
    pub icon: &'static str,
    pub name: u32,
}

const fn s(upgrade_type: i32, icon: &'static str, name: u32) -> Slot {
    Slot { upgrade_type, icon, name }
}

const NONE: Slot = s(-1, "", 0);

/// Categories 1 to 4: the lightsaber (power cell, crystal, power cell, lens, emitter, energy cell),
/// the ranged weapon (scope, energy cell, targeting), melee (grip, edge, vibration cell) and armour
/// (two reinforcements).
pub const SLOTS: [[Slot; 6]; 4] = [
    [s(0, "i_powerc", 48473), s(-1, "i_powerc", 48472), s(0, "i_powerc", 48473), s(1, "i_lens", 48464), s(2, "i_emitter", 48465), s(3, "i_lsenergy", 48466)],
    [s(4, "i_scope", 48471), s(5, "i_energy", 48470), s(6, "i_imp_eng", 48469), NONE, NONE, NONE],
    [s(7, "i_grip", 48467), s(8, "i_edge", 48468), s(9, "i_vcell", 48466), NONE, NONE, NONE],
    [s(10, "i_armorrein", 48475), s(11, "i_armorrein", 48474), NONE, NONE, NONE, NONE],
];

/// : the category an item's base `ItemType` belongs to. 1 lightsaber (39-41)
/// 2 ranged (3-5), 3 melee (0-2), 4 armour (31-38), else 0: the workbench ignores it.
pub fn category(item_type: u8) -> u8 {
    match item_type {
        0..=2 => 3,
        0x27..=0x29 => 1,
        3..=5 => 2,
        0x1f..=0x26 => 4,
        _ => 0,
    }
}

/// : how many slots a category's screen has (6, 3, 3, 2).
pub fn slot_count(category: u8) -> usize {
    match category {
        1 => 6,
        2 | 3 => 3,
        4 => 2,
        _ => 0,
    }
}

/// The upcrystals.2da column that holds a lightsaber's model by its ItemType (39 double, 40 short,
/// 41 long); None for any other, which makes the screen decline.
pub fn crystal_column(item_type: u8) -> Option<&'static str> {
    match item_type {
        0x27 => Some("DoubleMdlVar"),
        0x28 => Some("ShortMdlVar"),
        0x29 => Some("LongMdlVar"),
        _ => None,
    }
}

/// The UpgradeType the candidate list of a slot is made of: for a lightsaber the
/// power cells of slots 0 and 2 are type 0 and slots 3-5 types 1-3 (slot 1 lists crystals
/// `None`); the other categories use the slot table.
pub fn list_type(category: u8, slot: usize) -> Option<i32> {
    if category == 1 {
        return match slot {
            1 => None,
            0 | 2 => Some(0),
            n => Some(n as i32 - 2),
        };
    }
    let t = SLOTS.get((category as usize).wrapping_sub(1))?.get(slot)?.upgrade_type;
    (t >= 0).then_some(t)
}

/// The slot whose chosen row a candidate may not repeat (`(slot!= 0)? 0 : 2`).
pub fn paired_slot(slot: usize) -> usize {
    if slot != 0 { 0 } else { 2 }
}

/// (`this` = the item, the upgrade item's properties, the slot): the upgrade item's
/// inactive-list properties are appended to the item's, each marked PropUpgrade = slot + 1.
pub fn merge_properties<P: Clone>(item: &mut Vec<P>, upgrade: &[P], slot: u16, mark: impl Fn(&mut P, u16)) {
    let first = item.len();
    item.extend(upgrade.iter().cloned());
    for p in &mut item[first..] {
        mark(p, slot.wrapping_add(1));
    }
}

/// (`this` = the item, the upgrade item whose properties came off, the slot): every
/// property of the item marked slot + 1 goes. The function counts the upgrade item's
/// properties as it checks each one, so an upgrade item with none removes nothing, and the new
/// length is the old less that count (the game allocates exactly that).
pub fn remove_properties<P: Clone>(item: &mut Vec<P>, upgrade_len: usize, slot: u16, marked: impl Fn(&P) -> u16) {
    if upgrade_len == 0 {
        return;
    }
    item.retain(|p| marked(p) != slot + 1);
}

pub fn add_upgrade<W: World + ?Sized>(w: &mut W, item: u32, upgrade: Option<u32>, slot: i16) -> Answer<()> {
    let Some(upgrade) = upgrade else { return Ok(()) };
    let mut list = w.item_properties(item)?;
    let from = w.item_properties(upgrade)?;
    // `(count + count) * 0x1c` is the allocation: the game wraps a size that overflows to -1.
    if list.len().checked_add(from.len()).is_none_or(|n| n > i32::MAX as usize) {
        return Err(Left);
    }
    merge_properties(&mut list, &from, slot as u16, set_property_mark);
    w.set_item_properties(item, list);
    Ok(())
}

pub fn remove_upgrade<W: World + ?Sized>(w: &mut W, item: u32, upgrade: u32, slot: i32) -> Answer<()> {
    let list = w.item_properties(item)?;
    let up_len = w.item_properties(upgrade)?.len();
    let want = list.len().wrapping_sub(up_len);
    if up_len > list.len() {
        return Err(Left);
    }
    let mut kept = list.clone();
    if up_len > 0 {
        let marker = (slot as u32).wrapping_add(1);
        kept.retain(|p| property_mark(p) as u32 != marker);
        if kept.len() != want {
            return Err(Left);
        }
    }
    w.set_item_properties(item, kept);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories_follow_the_item_type() {
        for t in 0..=2 {
            assert_eq!(category(t), 3, "melee {t}");
        }
        for t in 3..=5 {
            assert_eq!(category(t), 2, "ranged {t}");
        }
        for t in 39..=41 {
            assert_eq!(category(t), 1, "lightsaber {t}");
        }
        for t in 31..=38 {
            assert_eq!(category(t), 4, "armour {t}");
        }
        for t in [6, 18, 30, 42, 46, 51, 255] {
            assert_eq!(category(t), 0, "{t}");
        }
    }

    #[test]
    fn slot_counts_and_the_table() {
        assert_eq!([1, 2, 3, 4].map(slot_count), [6, 3, 3, 2]);
        assert_eq!(slot_count(0), 0);
        assert_eq!(SLOTS[0][1].upgrade_type, -1);
        assert_eq!(SLOTS[3][1], Slot { upgrade_type: 11, icon: "i_armorrein", name: 48474 });
        assert_eq!(SLOTS[1].iter().take(3).map(|s| s.upgrade_type).collect::<Vec<_>>(), [4, 5, 6]);
    }

    #[test]
    fn candidate_types_by_slot() {
        assert_eq!((0..6).map(|s| list_type(1, s)).collect::<Vec<_>>(), [Some(0), None, Some(0), Some(1), Some(2), Some(3)]);
        assert_eq!((0..3).map(|s| list_type(2, s)).collect::<Vec<_>>(), [Some(4), Some(5), Some(6)]);
        assert_eq!((0..3).map(|s| list_type(3, s)).collect::<Vec<_>>(), [Some(7), Some(8), Some(9)]);
        assert_eq!((0..3).map(|s| list_type(4, s)).collect::<Vec<_>>(), [Some(10), Some(11), None]);
        assert_eq!([paired_slot(0), paired_slot(1), paired_slot(2)], [2, 0, 0]);
    }

    #[test]
    fn the_model_column_by_item_type() {
        assert_eq!(crystal_column(39), Some("DoubleMdlVar"));
        assert_eq!(crystal_column(40), Some("ShortMdlVar"));
        assert_eq!(crystal_column(41), Some("LongMdlVar"));
        assert_eq!(crystal_column(3), None);
    }

    #[test]
    fn merging_marks_the_new_properties_with_the_slot_plus_one() {
        let mut item = vec![(1u8, 0u16), (2, 0)];
        merge_properties(&mut item, &[(7, 0), (8, 0)], 2, |p, v| p.1 = v);
        assert_eq!(item, vec![(1, 0), (2, 0), (7, 3), (8, 3)]);
        remove_properties(&mut item, 2, 2, |p| p.1);
        assert_eq!(item, vec![(1, 0), (2, 0)]);
        // An upgrade item without properties removes nothing (the game's count loop never runs).
        let mut again = vec![(9u8, 1u16)];
        remove_properties(&mut again, 0, 0, |p| p.1);
        assert_eq!(again.len(), 1);
    }
}
