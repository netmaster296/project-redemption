//! Every other kind does nothing (a SIGNAL_EVENT's CScriptEvent isn't freed: the game leaks it).

use super::{Call, Event, Field, Host, Query, object};
use crate::kind;

/// The item's fields, as offsets from the handler's `this`.
pub mod field {
    use super::Field;
    /// The possessor's id.
    pub const POSSESSOR: Field = Field::word(0x298);
    /// The stack size.
    pub const STACK_SIZE: Field = Field::word(0x2bc);
}

/// The repositories the destroy takes the item out of, by the possessor's class.
pub mod repository {
    /// A container item's.
    pub const BAG: u16 = 0x2ac;
    /// A placeable's.
    pub const PLACEABLE: u16 = 0x3c4;
}

pub const CREATURE_TYPE: u32 = 5;
pub const ITEM_TYPE: u32 = 6;
pub const PLACEABLE_TYPE: u32 = 9;
pub const STORE_TYPE: u32 = 0xe;

/// The message gets (the in-game GUI told an item was taken away).
pub const TAKEN_NOTICE: u32 = 8;

/// A question only the item's handler asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ItemQuery {
    /// CSWInventory::GetItemInInventory(the item) on the creature's (the slots it wears):
    /// nonzero when it wears the item.
    Worn(u32),
    BaseWeight,
    /// The creature's (the weight of what it wears).
    WornWeight(u32),
    /// CItemRepository::GetItemInRepository(the item, 0) on the object's repository at this
    /// offset (`repository`): 1 when it holds the item.
    InRepository(u32, u16),
    /// A placeable's (HasInventory).
    PlaceableInventory(u32),
    /// on the store: 1 when its list holds the item.
    StoreHolds(u32),
}

/// A game function only the item's handler calls (or a field of another object it writes).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ItemCall {
    /// The creature's written (not a call): its worn weight after the item's went.
    SetWornWeight { creature: u32, weight: u32 },
    /// on the item: a container item whose inventory a
    /// player has open is closed for them
    /// (CSWSItem::CloseInventory(player, 1)).
    CloseContainer,
    /// CSWSCreature::RemoveItem(item, 0, 1, 0) on the creature.
    CreatureRemoveItem(u32),
    /// on the client's in-game GUI (CClientExoApp::GetInGameGui).
    TakenNotice,
    /// CItemRepository::RemoveItem(item) on the object's repository at this offset.
    RemoveFromRepository(u32, u16),
    /// on the store: the item off its list.
    StoreRemoveItem(u32),
    /// on the item: CSWSItem::SetPossessor, nobody's now.
    ReleasePossessor,
}

/// CSWSItem's EventHandler.
pub fn event_handler<H: Host + ?Sized>(h: &mut H, e: &Event) {
    let me = h.id();
    match e.kind {
        kind::TIMED_EVENT => {
            if e.data.word != 0 {
                h.call(Call::RunSituation { object: me });
            }
        }
        kind::DECREMENT_STACK_SIZE => {
            let possessor = h.get(field::POSSESSOR);
            let creature = h.ask(Query::IsCreature(possessor)) != 0;
            let stack = h.get(field::STACK_SIZE) as i32;
            if stack > 1 {
                h.set(field::STACK_SIZE, stack.wrapping_sub(1) as u32);
            } else {
                h.call(Call::AddEvent { days: 0, ms: 0, caller: me, object: me, kind: kind::DESTROY_OBJECT, event: None });
            }
            if creature && h.ask(Query::Item(ItemQuery::Worn(possessor))) != 0 {
                let weight = h.ask(Query::Item(ItemQuery::BaseWeight)) as u8 as u32;
                let worn = h.ask(Query::Item(ItemQuery::WornWeight(possessor)));
                h.call(Call::Item(ItemCall::SetWornWeight { creature: possessor, weight: worn.wrapping_sub(weight) }));
            }
        }
        kind::DESTROY_OBJECT => {
            if h.get(object::DESTROYABLE) == 0 {
                return;
            }
            h.call(Call::Item(ItemCall::CloseContainer));
            let possessor = h.get(field::POSSESSOR);
            match h.ask(Query::LookupType(possessor)) {
                CREATURE_TYPE => {
                    h.call(Call::Item(ItemCall::CreatureRemoveItem(possessor)));
                    if h.ask(Query::PartyMember(possessor)) != 0 && e.data.word == 1 {
                        h.call(Call::Item(ItemCall::TakenNotice));
                    }
                }
                ITEM_TYPE => {
                    if h.ask(Query::Item(ItemQuery::InRepository(possessor, repository::BAG))) == 1 {
                        h.call(Call::Item(ItemCall::RemoveFromRepository(possessor, repository::BAG)));
                    }
                    h.call(Call::Item(ItemCall::ReleasePossessor));
                }
                PLACEABLE_TYPE => {
                    if h.ask(Query::Item(ItemQuery::PlaceableInventory(possessor))) == 1
                        && h.ask(Query::Item(ItemQuery::InRepository(possessor, repository::PLACEABLE))) == 1
                    {
                        h.call(Call::Item(ItemCall::RemoveFromRepository(possessor, repository::PLACEABLE)));
                    }
                    h.call(Call::Item(ItemCall::ReleasePossessor));
                }
                STORE_TYPE => {
                    if h.ask(Query::Item(ItemQuery::StoreHolds(possessor))) == 1 {
                        h.call(Call::Item(ItemCall::StoreRemoveItem(possessor)));
                    }
                    h.call(Call::Item(ItemCall::ReleasePossessor));
                }
                _ => {}
            }
            h.call(Call::RemoveFromArea);
            h.call(Call::Delete);
        }
        _ => {}
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::handlers::tests::Mock;
    use crate::handlers::{Data, NO_OBJECT};

    const ME: u32 = 0x60;
    const HOLDER: u32 = 0x20;

    fn event(kind: u32, data: Data) -> Event {
        Event { kind, caller: 0x99, data, day: 1, time: 2 }
    }

    fn item(destroyable: u32) -> Mock {
        let mut m = Mock::new(ME);
        m.fields.insert(object::DESTROYABLE, destroyable);
        m.fields.insert(field::POSSESSOR, HOLDER);
        m
    }


    #[test]
    fn a_stack_loses_one_and_its_last_item_destroys_itself() {
        let mut m = item(1);
        m.fields.insert(field::STACK_SIZE, 3);
        event_handler(&mut m, &event(kind::DECREMENT_STACK_SIZE, Data::none()));
        assert_eq!(m.fields[&field::STACK_SIZE], 2);
        assert!(m.calls.is_empty());
        // A stack of 1 (and anything not above it, signed) posts the destroy and keeps its size.
        for size in [1u32, 0, 0xffff_fffe] {
            let mut m = item(1);
            m.fields.insert(field::STACK_SIZE, size);
            event_handler(&mut m, &event(kind::DECREMENT_STACK_SIZE, Data::none()));
            assert_eq!(m.fields[&field::STACK_SIZE], size);
            assert_eq!(m.calls, [Call::AddEvent { days: 0, ms: 0, caller: ME, object: ME, kind: kind::DESTROY_OBJECT, event: None }]);
        }
    }

    #[test]
    fn a_worn_item_takes_its_weight_off_the_wearer() {
        let mut m = item(1);
        m.fields.insert(field::STACK_SIZE, 2);
        m.answers.insert(Query::IsCreature(HOLDER), 1);
        m.answers.insert(Query::Item(ItemQuery::Worn(HOLDER)), 1);
        // The weight is the base item's byte; the subtraction wraps.
        m.answers.insert(Query::Item(ItemQuery::BaseWeight), 0x1c8);
        m.answers.insert(Query::Item(ItemQuery::WornWeight(HOLDER)), 0x10);
        event_handler(&mut m, &event(kind::DECREMENT_STACK_SIZE, Data::none()));
        assert_eq!(m.calls, [Call::Item(ItemCall::SetWornWeight { creature: HOLDER, weight: 0x10u32.wrapping_sub(0xc8) })]);
        // Carried, not worn: nothing.
        let mut m = item(1);
        m.fields.insert(field::STACK_SIZE, 2);
        m.answers.insert(Query::IsCreature(HOLDER), 1);
        event_handler(&mut m, &event(kind::DECREMENT_STACK_SIZE, Data::none()));
        assert!(m.calls.is_empty());
        // Worn by something the creature lookup doesn't find: nothing either.
        let mut m = item(1);
        m.fields.insert(field::STACK_SIZE, 2);
        m.answers.insert(Query::Item(ItemQuery::Worn(HOLDER)), 1);
        event_handler(&mut m, &event(kind::DECREMENT_STACK_SIZE, Data::none()));
        assert!(m.calls.is_empty());
    }


    #[test]
    fn a_bag_s_and_a_placeable_s_item_leaves_their_repository_when_it_is_there() {
        let mut m = item(1);
        m.answers.insert(Query::LookupType(HOLDER), ITEM_TYPE);
        m.answers.insert(Query::Item(ItemQuery::InRepository(HOLDER, repository::BAG)), 1);
        event_handler(&mut m, &event(kind::DESTROY_OBJECT, Data::none()));
        assert_eq!(
            m.calls,
            [
                Call::Item(ItemCall::CloseContainer),
                Call::Item(ItemCall::RemoveFromRepository(HOLDER, repository::BAG)),
                Call::Item(ItemCall::ReleasePossessor),
                Call::RemoveFromArea,
                Call::Delete
            ]
        );
        // GetItemInRepository answering other than 1 leaves the repository alone.
        let mut m = item(1);
        m.answers.insert(Query::LookupType(HOLDER), ITEM_TYPE);
        m.answers.insert(Query::Item(ItemQuery::InRepository(HOLDER, repository::BAG)), 2);
        event_handler(&mut m, &event(kind::DESTROY_OBJECT, Data::none()));
        assert_eq!(m.calls, [Call::Item(ItemCall::CloseContainer), Call::Item(ItemCall::ReleasePossessor), Call::RemoveFromArea, Call::Delete]);
        // A placeable's only with HasInventory 1.
        for (inventory, there, removed) in [(1, 1, true), (2, 1, false), (0, 1, false), (1, 0, false)] {
            let mut m = item(1);
            m.answers.insert(Query::LookupType(HOLDER), PLACEABLE_TYPE);
            m.answers.insert(Query::Item(ItemQuery::PlaceableInventory(HOLDER)), inventory);
            m.answers.insert(Query::Item(ItemQuery::InRepository(HOLDER, repository::PLACEABLE)), there);
            event_handler(&mut m, &event(kind::DESTROY_OBJECT, Data::none()));
            let mut want = vec![Call::Item(ItemCall::CloseContainer)];
            if removed {
                want.push(Call::Item(ItemCall::RemoveFromRepository(HOLDER, repository::PLACEABLE)));
            }
            want.extend([Call::Item(ItemCall::ReleasePossessor), Call::RemoveFromArea, Call::Delete]);
            assert_eq!(m.calls, want, "inventory {inventory} there {there}");
        }
    }

    #[test]
    fn a_store_s_item_leaves_its_list_and_anyone_else_s_is_just_deleted() {
        let mut m = item(1);
        m.answers.insert(Query::LookupType(HOLDER), STORE_TYPE);
        m.answers.insert(Query::Item(ItemQuery::StoreHolds(HOLDER)), 1);
        event_handler(&mut m, &event(kind::DESTROY_OBJECT, Data::none()));
        assert_eq!(
            m.calls,
            [
                Call::Item(ItemCall::CloseContainer),
                Call::Item(ItemCall::StoreRemoveItem(HOLDER)),
                Call::Item(ItemCall::ReleasePossessor),
                Call::RemoveFromArea,
                Call::Delete
            ]
        );
        // No possessor, a door, a trigger: no release.
        for t in [NO_OBJECT, 10, 7, 4] {
            let mut m = item(1);
            m.answers.insert(Query::LookupType(HOLDER), t);
            event_handler(&mut m, &event(kind::DESTROY_OBJECT, Data::none()));
            assert_eq!(m.calls, [Call::Item(ItemCall::CloseContainer), Call::RemoveFromArea, Call::Delete], "type {t:#x}");
        }
    }


}
