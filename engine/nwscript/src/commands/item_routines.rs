//! Script routines that read an item's worth and armour (srv-cre-script-creatures).
//!
//! - **GetGoldPieceValue** (routine 311) and **GetItemComponentPieceValue** (772), one handler
//! : the object (CGameObjectArray::GetGameObject; an id that isn't there pushes 0)
//! its AsSWSItem, and `CSWSItem::GetCost` pushed as it is (an
//! unsigned dword); 0 for anything that isn't an item.
//! - **GetChemicalPieceValue**: the same cost divided by 20 as unsigned numbers

use super::holdings::{self, Holdings};

/// A passive item property as GetItemACValue reads it: the type word (+0) and the cost value
/// word (+6).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Property {
    pub kind: u16,
    pub value: u16,
}

/// ITEM_PROPERTY_AC_BONUS: the property type GetItemACValue adds.
pub const PROPERTY_AC_BONUS: u16 = 1;

/// What the routines read. `None` from a method is "unsure": the runtime leaves the call to the game.
pub trait ItemReads {
    /// `CSWSItem::GetCost` of the item with this id: Some(None) for an object that isn't an
    /// item (or no object).
    fn item_cost(&self, id: u32) -> Option<Option<u32>>;
    /// The item's base armour and its passive properties in order: Some(None) for no
    /// item.
    fn item_armour(&self, id: u32) -> Option<Option<(i32, Vec<Property>)>>;
}

/// GetGoldPieceValue / GetItemComponentPieceValue: the item's cost, 0 for no item.
pub fn gold_piece_value<R: ItemReads + ?Sized>(r: &R, id: u32) -> Option<i32> {
    Some(r.item_cost(id)?.unwrap_or(0) as i32)
}

/// GetChemicalPieceValue: the item's cost / 20 (unsigned), 0 for no item.
pub fn chemical_piece_value<R: ItemReads + ?Sized>(r: &R, id: u32) -> Option<i32> {
    Some(r.item_cost(id)?.map_or(0, |c| c / 0x14) as i32)
}

/// GetItemACValue: the base armour plus each AC bonus property's value; 0 for no
/// item.
pub fn item_ac_value<R: ItemReads + ?Sized>(r: &R, id: u32) -> Option<i32> {
    let Some((base, properties)) = r.item_armour(id)? else { return Some(0) };
    Some(properties.iter().filter(|p| p.kind == PROPERTY_AC_BONUS).fold(base, |sum, p| sum.wrapping_add(i32::from(p.value))))
}

/// GetChemicals' rule for the object its handler pops: a creature's chemicals (Some)
/// else what GetGold answers for a placeable (its first credits item's stack), else 0.
/// `creature_chemicals` is Some(None) for an object that isn't a creature.
pub fn chemicals<H: Holdings + ?Sized>(h: &H, id: u32, creature_chemicals: Option<Option<i32>>) -> Option<i32> {
    if let Some(chemicals) = creature_chemicals? {
        return Some(chemicals);
    }
    // GetGold's own placeable branch.
    holdings::get_gold(h, id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::INVALID;

    struct Fake {
        costs: Vec<(u32, u32)>,
        armour: Vec<(u32, i32, Vec<Property>)>,
    }

    impl ItemReads for Fake {
        fn item_cost(&self, id: u32) -> Option<Option<u32>> {
            Some(self.costs.iter().find(|c| c.0 == id).map(|c| c.1))
        }
        fn item_armour(&self, id: u32) -> Option<Option<(i32, Vec<Property>)>> {
            Some(self.armour.iter().find(|a| a.0 == id).map(|a| (a.1, a.2.clone())))
        }
    }

    fn p(kind: u16, value: u16) -> Property {
        Property { kind, value }
    }

    #[test]
    fn piece_values_are_the_cost_and_a_twentieth_of_it() {
        let w = Fake { costs: vec![(0x10, 250), (0x11, 19), (0x12, 0xffff_fff0)], armour: vec![] };
        assert_eq!(gold_piece_value(&w, 0x10), Some(250));
        assert_eq!(chemical_piece_value(&w, 0x10), Some(12));
        // The division is unsigned (div, not idiv).
        assert_eq!(chemical_piece_value(&w, 0x11), Some(0));
        assert_eq!(gold_piece_value(&w, 0x12), Some(-16));
        assert_eq!(chemical_piece_value(&w, 0x12), Some((0xffff_fff0u32 / 20) as i32));
        assert_eq!(gold_piece_value(&w, INVALID), Some(0));
        assert_eq!(chemical_piece_value(&w, 0x99), Some(0));
    }

    #[test]
    fn armour_adds_only_ac_bonus_properties() {
        let w = Fake {
            costs: vec![],
            armour: vec![
                (0x20, 4, vec![p(1, 2), p(5, 9), p(1, 3)]),
                (0x21, 0, vec![]),
                // A word value zero-extended, the sum wrapping as the game's add does.
                (0x22, i32::MAX, vec![p(1, 0xffff)]),
                (0x23, -3, vec![p(0, 7)]),
            ],
        };
        assert_eq!(item_ac_value(&w, 0x20), Some(9));
        assert_eq!(item_ac_value(&w, 0x21), Some(0));
        assert_eq!(item_ac_value(&w, 0x22), Some(i32::MAX.wrapping_add(0xffff)));
        assert_eq!(item_ac_value(&w, 0x23), Some(-3));
        assert_eq!(item_ac_value(&w, 0x99), Some(0));
    }

    struct Gold;
    impl Holdings for Gold {
        type List = u8;
        fn entries(&self, _: u8) -> Option<Vec<holdings::Entry<u8>>> {
            Some(vec![holdings::Entry { id: 0x40, inner: None, item_type: holdings::ITEM_TYPE_CREDITS }])
        }
        fn creature_gold(&self, id: u32) -> Option<Option<i32>> {
            Some((id == 0x10).then_some(500))
        }
        fn placeable_repository(&self, id: u32) -> Option<Option<u8>> {
            Some((id == 0x30).then_some(1))
        }
        fn item_stack(&self, id: u32) -> Option<Option<i32>> {
            Some((id == 0x40).then_some(7))
        }
    }

    #[test]
    fn chemicals_of_a_creature_and_a_placeables_credits() {
        assert_eq!(chemicals(&Gold, 0x10, Some(Some(12))), Some(12));
        // A placeable: its credits item's stack, as GetGold's branch.
        assert_eq!(chemicals(&Gold, 0x30, Some(None)), Some(7));
        assert_eq!(chemicals(&Gold, 0x99, Some(None)), Some(0));
        assert_eq!(chemicals(&Gold, 0x10, None), None);
    }
}
