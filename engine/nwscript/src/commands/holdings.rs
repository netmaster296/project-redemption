//! What creatures, placeables and items hold, as scripts ask: gold and stack sizes.
//!
//! - **GetNumStackedItems** and **GetItemStackSize**: the item's; for
//! an id that is no item -1 and 0.
//! - **GiveGoldToCreature**: an amount of at least 1 and an object whose AsSWSCreature
//! is not null get `CSWSCreature::AddGold(amount, 1)`.
//!
//! The reads are behind `Holdings`: legacy-hook over the game's memory, tsl-sim over its world.
//! The writes' rules are plain functions here (`stack_change`, `take_amount`); the sim does
//! the writing through tsl-items' `World`.

use super::INVALID;

/// baseitems.2da's ItemType of the credits item (`FindItemWithBaseItemType(0x17, 0)`).
pub const ITEM_TYPE_CREDITS: u8 = 0x17;

/// How deep the search follows containers (the game's has no limit; one a list holds is not one
/// of its own ancestors, so a deeper chain is a damaged list).
pub const MAX_DEPTH: u32 = 8;

/// One item of a repository as the search sees it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Entry<L> {
    pub id: u32,
    /// The item's own repository, if it has one.
    pub inner: Option<L>,
    /// Its base item's ItemType byte.
    pub item_type: u8,
}

/// What the routines read. `None` from a method is "unsure": the runtime leaves the call to the game.
pub trait Holdings {
    /// A repository's handle.
    type List: Copy;
    /// The items of a repository in list order. An id the object array doesn't hold is left out
    /// (`GetItemByGameObjectID` answers null and the search goes on).
    fn entries(&self, list: Self::List) -> Option<Vec<Entry<Self::List>>>;
    /// `GetCreatureByGameObjectID(id)`: Some(Some(gold)) for a creature, Some(None) for none.
    fn creature_gold(&self, id: u32) -> Option<Option<i32>>;
    /// `GetPlaceableByGameObjectID(id)`'s repository: Some(None) for no placeable or no
    /// repository.
    fn placeable_repository(&self, id: u32) -> Option<Option<Self::List>>;
    /// `GetItemByGameObjectID(id)`'s stack size: Some(None) for no such item.
    fn item_stack(&self, id: u32) -> Option<Option<i32>>;
}

/// CItemRepository::FindItemWithBaseItemType(kind, nth): the `nth` item (from 0) whose
/// base item's ItemType is `kind`. A container's own items are searched first (counting from 0
/// again: the count is per list); OBJECT_INVALID for none. None where the list can't be read.
pub fn find_with_item_type<H: Holdings + ?Sized>(h: &H, list: H::List, kind: u8, nth: i32) -> Option<u32> {
    find_at(h, list, kind, nth, 0)
}

fn find_at<H: Holdings + ?Sized>(h: &H, list: H::List, kind: u8, nth: i32, depth: u32) -> Option<u32> {
    if depth > MAX_DEPTH {
        return None;
    }
    let mut seen = 0;
    for e in h.entries(list)? {
        if let Some(inner) = e.inner {
            let found = find_at(h, inner, kind, nth, depth + 1)?;
            if found != INVALID {
                return Some(found);
            }
        }
        if e.item_type == kind {
            if seen == nth {
                return Some(e.id);
            }
            seen += 1;
        }
    }
    Some(INVALID)
}

/// GetGold(object).
pub fn get_gold<H: Holdings + ?Sized>(h: &H, id: u32) -> Option<i32> {
    if let Some(gold) = h.creature_gold(id)? {
        return Some(gold);
    }
    let Some(list) = h.placeable_repository(id)? else { return Some(0) };
    let found = find_with_item_type(h, list, ITEM_TYPE_CREDITS, 0)?;
    Some(h.item_stack(found)?.unwrap_or(0))
}

/// GetNumStackedItems(item): -1 for an id that is no item.
pub fn get_num_stacked_items<H: Holdings + ?Sized>(h: &H, item: u32) -> Option<i32> {
    Some(h.item_stack(item)?.unwrap_or(-1))
}

/// GetItemStackSize(item): 0 for an id that is no item.
pub fn get_item_stack_size<H: Holdings + ?Sized>(h: &H, item: u32) -> Option<i32> {
    Some(h.item_stack(item)?.unwrap_or(0))
}

/// What SetItemStackSize leaves of an item.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StackChange {
    /// The new size is the item's own: nothing is stored or sent.
    Unchanged,
    /// The size is stored; nobody is told.
    Write(i32),
    /// The size is stored and the possessor, a party member, is told (`increased`: message 0x32,
    /// else 0x33) and its GUI updated.
    WriteAndTell { size: i32, increased: bool },
}

/// SetItemStackSize's rule: the size cut to `limit` (the base item's stack limit as an
/// int) and to at least 1, against the item's `old` size; `party_holder` is whether its
/// possessor is a creature that is a party member.
pub fn stack_change(old: i32, requested: i32, limit: u16, party_holder: bool) -> StackChange {
    let size = requested.min(i32::from(limit)).max(1);
    if size == old {
        StackChange::Unchanged
    } else if party_holder {
        StackChange::WriteAndTell { size, increased: old < size }
    } else {
        StackChange::Write(size)
    }
}

/// TakeGoldFromCreature's amount: none unless `requested` is above 0 and the creature
/// has gold; else the request cut to what the creature has.
pub fn take_amount(requested: i32, gold: i32) -> Option<i32> {
    if requested < 1 {
        return None;
    }
    let amount = requested.min(gold);
    (amount > 0).then_some(amount)
}

/// new gold for the creature taken from (SetGold of the gold less the amount, not
/// below 0), and what the feedback message (0x95) carries: the gold it lost.
pub fn gold_after_take(gold: i32, amount: i32) -> (i32, i32) {
    let left = gold.wrapping_sub(amount).max(0);
    (left, gold.wrapping_sub(left))
}

// --- The handlers (srv-cre-script-routines-party-journal-items) -------------------------------------
//
// - **GetGold** (418) / **GetItemComponent** (771), **GetChemicals**: pops the
// object; pushes `get_gold` / `chemicals` of it (-2000 when the push fails). GetItemComponent and
// GetChemicals have no parameter in nwscript.nss: the pop takes the caller's slot.
// - **GetGoldPieceValue** (311) / **GetItemComponentPieceValue** (772), **GetChemicalPieceValue**
// : pops the object; the item's cost / a twentieth of it.
// - **GiveGoldToCreature**: pops the creature, then the amount; below 1 nothing; the
// object's AsSWSCreature: AddGold(amount, 1), and for a party member the notice 1 with the amount.
// - **GiveItem**: pops the item, then the object; the item (GetItemByGameObjectID) and the
// object both there: by its type byte a creature's CSWSCreature::AcquireItem(&item
// the item's possessor, INVALID, 0), a placeable's AcquireItem(&item, possessor, 0), an item
// whose base item is a container CSWSItem::AcquireItem(&item, possessor, 0); else nothing.
// - **ChangeItemCost**: pops the template, then the cost (a float); a new CSWSItem(INVALID)
// (it takes an object id and is never freed), LoadFromTemplate(&resref): loaded, its base item's
// = the cost.

use super::presentation::{Done, POP_FAILED, Stack};
use super::script_routines::{Handler, Obj};
use crate::vm::Value;

/// The routines.
pub mod routine {
    pub const GIVE_ITEM: u16 = 271;
    pub const GET_GOLD_PIECE_VALUE: u16 = 311;
    pub const GIVE_GOLD_TO_CREATURE: u16 = 322;
    pub const GET_GOLD: u16 = 418;
    pub const TAKE_GOLD_FROM_CREATURE: u16 = 444;
    pub const CHANGE_ITEM_COST: u16 = 747;
    pub const GET_ITEM_COMPONENT: u16 = 771;
    pub const GET_ITEM_COMPONENT_PIECE_VALUE: u16 = 772;
    pub const GET_CHEMICALS: u16 = 774;
    pub const GET_CHEMICAL_PIECE_VALUE: u16 = 775;
}

/// (address, size, routines, 0xfffff82f immediates, 0xfffff830 immediates, what).
pub const HANDLERS: &[Handler] = &[
    Handler { address: 0x0067_de50, size: 248, routines: &[418, 771], pop_codes: 1, push_codes: 1, name: "GetGold / GetItemComponent" },
    Handler { address: 0x0067_e000, size: 248, routines: &[774], pop_codes: 1, push_codes: 1, name: "GetChemicals" },
    Handler { address: 0x0067_df50, size: 165, routines: &[311, 772], pop_codes: 1, push_codes: 1, name: "GetGoldPieceValue / GetItemComponentPieceValue" },
    Handler { address: 0x0067_e100, size: 174, routines: &[775], pop_codes: 1, push_codes: 1, name: "GetChemicalPieceValue" },
    Handler { address: 0x0069_49f0, size: 1041, routines: &[444], pop_codes: 3, push_codes: 0, name: "TakeGoldFromCreature" },
    Handler { address: 0x0068_ad70, size: 229, routines: &[322], pop_codes: 2, push_codes: 0, name: "GiveGoldToCreature" },
    Handler { address: 0x0068_af80, size: 388, routines: &[271], pop_codes: 2, push_codes: 0, name: "GiveItem" },
    Handler { address: 0x0069_90e0, size: 348, routines: &[747], pop_codes: 2, push_codes: 0, name: "ChangeItemCost" },
];

/// The handler for a routine.
pub fn handler_of(routine: u16) -> Option<&'static Handler> {
    HANDLERS.iter().find(|h| h.routines.contains(&routine))
}

/// The credits item TakeGoldFromCreature makes for a placeable or a container.
pub const CREDITS_TEMPLATE: &str = "g_i_credits001";
/// CSWSCreature's party member flag, which the gold notices test.
pub const CREATURE_PARTY_MEMBER: usize = 0x11ac;

/// What a handler does, in the order the engine calls.
#[derive(Clone, Debug, PartialEq)]
pub enum HoldingsCall {
    /// on the creature taken from (`gold_after_take`, feedback 0x95).
    TakeGold { creature: u32, amount: i32 },
    /// CSWSCreature::AddGold(amount, 1).
    AddGold { creature: u32, amount: i32 },
    /// A new CSWSItem(INVALID) from CREDITS_TEMPLATE, its stack the amount
    /// CSWSPlaceable::AcquireItem(&item, INVALID, 1).
    CreditsToPlaceable { placeable: u32, amount: i32 },
    /// The same item through CItemRepository::AddItem(&item, 1, 0, 1) on the container's repository.
    CreditsToContainer { container: u32, amount: i32 },
    /// on the client's in-game GUI.
    GoldNotice { amount: i32 },
    /// CSWSCreature::AcquireItem(&item, possessor, INVALID, 0).
    CreatureAcquire { creature: u32, item: u32, possessor: u32 },
    /// CSWSPlaceable::AcquireItem(&item, possessor, 0).
    PlaceableAcquire { placeable: u32, item: u32, possessor: u32 },
    /// CSWSItem::AcquireItem(&item, possessor, 0) on the container item.
    ItemAcquire { container: u32, item: u32, possessor: u32 },
    /// A new CSWSItem(INVALID) loaded from the template; loaded, its base item's = cost.
    ItemCost { template: String, cost: f32 },
}

/// What the gold and item handlers ask of the world. `None` from a read: unsure.
pub trait HoldingsEnv {
    /// The commands' +8: OBJECT_SELF.
    fn caller(&self) -> u32;
    /// `get_gold` of the object.
    fn get_gold(&mut self, id: u32) -> Option<i32>;
    /// item_routines' `chemicals` of the object.
    fn get_chemicals(&mut self, id: u32) -> Option<i32>;
    /// The object's AsSWSItem's CSWSItem::GetCost: Some(None) for no item.
    fn item_cost(&mut self, id: u32) -> Option<Option<u32>>;
    /// GetCreatureByGameObjectID(id) is not null.
    fn creature(&mut self, id: u32) -> bool;
    /// CSWSCreature::GetGold.
    fn creature_gold(&mut self, creature: u32) -> i32;
    /// A creature's dword (CREATURE_PARTY_MEMBER).
    fn creature_dword(&mut self, creature: u32, offset: usize) -> u32;
    /// / GetGameObject: the object and its casts, None for none.
    fn object(&mut self, id: u32) -> Option<Obj>;
    fn placeable_holds_items(&mut self, placeable: u32) -> bool;
    /// An item's base item is a container.
    fn container_base(&mut self, item: u32) -> bool;
    /// An item has a repository.
    fn item_repository(&mut self, item: u32) -> bool;
    /// GetItemByGameObjectID(id): Some for an item.
    fn item_possessor(&mut self, id: u32) -> Option<u32>;
    /// Make the call.
    fn call(&mut self, call: HoldingsCall);
}

/// Why a handler's lift leaves the call to the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Declined {
    /// A read the host can't answer.
    Unknown,
    /// TakeGoldFromCreature's OBJECT_SELF is no object (the game calls through null).
    Unchecked,
}

type R = Result<Result<Done, Declined>, Done>;

fn pop<T>(v: Option<T>) -> Result<T, Done> {
    v.ok_or(Done { code: POP_FAILED, push: None })
}

fn pushed(v: Option<i32>) -> R {
    match v {
        Some(v) => Ok(Ok(Done { code: 0, push: Some(Value::Int(v)) })),
        None => Ok(Err(Declined::Unknown)),
    }
}

/// Run the handler of `routine`: None for a routine these handlers don't hold; Some(Err) where the
/// lift leaves the call to the game.
pub fn run(routine: u16, _argc: i32, stack: &mut dyn Stack, env: &mut dyn HoldingsEnv) -> Option<Result<Done, Declined>> {
    use routine::*;
    let r = match routine {
        GET_GOLD | GET_ITEM_COMPONENT => (|| {
            let id = pop(stack.object())?;
            pushed(env.get_gold(id))
        })(),
        GET_CHEMICALS => (|| {
            let id = pop(stack.object())?;
            pushed(env.get_chemicals(id))
        })(),
        GET_GOLD_PIECE_VALUE | GET_ITEM_COMPONENT_PIECE_VALUE => (|| {
            let id = pop(stack.object())?;
            pushed(env.item_cost(id).map(|c| c.unwrap_or(0) as i32))
        })(),
        GET_CHEMICAL_PIECE_VALUE => (|| {
            let id = pop(stack.object())?;
            pushed(env.item_cost(id).map(|c| c.map_or(0, |c| c / 0x14) as i32))
        })(),
        TAKE_GOLD_FROM_CREATURE => take_gold(stack, env),
        GIVE_GOLD_TO_CREATURE => give_gold(stack, env),
        GIVE_ITEM => give_item(stack, env),
        CHANGE_ITEM_COST => (|| {
            let template = pop(stack.string())?;
            let cost = pop(stack.float())?;
            env.call(HoldingsCall::ItemCost { template, cost });
            Ok(Ok(Done { code: 0, push: None }))
        })(),
        _ => return None,
    };
    Some(match r {
        Ok(Ok(d)) | Err(d) => Ok(d),
        Ok(Err(why)) => Err(why),
    })
}

fn take_gold(stack: &mut dyn Stack, env: &mut dyn HoldingsEnv) -> R {
    let mut amount = pop(stack.int())?;
    let from = pop(stack.object())?;
    let destroy = pop(stack.int())?;
    let done = Ok(Ok(Done { code: 0, push: None }));
    if amount < 1 || !env.creature(from) {
        return done;
    }
    if env.creature_gold(from) < amount {
        amount = env.creature_gold(from);
    }
    if amount < 1 {
        return done;
    }
    let me = env.caller();
    let Some(o) = env.object(me) else { return Ok(Err(Declined::Unchecked)) };
    if !o.sws {
        return done;
    }
    env.call(HoldingsCall::TakeGold { creature: from, amount });
    if destroy == 0 {
        match o.kind {
            super::kind::CREATURE if o.creature => env.call(HoldingsCall::AddGold { creature: me, amount }),
            super::kind::PLACEABLE if env.placeable_holds_items(me) => env.call(HoldingsCall::CreditsToPlaceable { placeable: me, amount }),
            super::kind::ITEM if env.container_base(me) && env.item_repository(me) => env.call(HoldingsCall::CreditsToContainer { container: me, amount }),
            _ => {}
        }
    }
    if env.creature_dword(from, CREATURE_PARTY_MEMBER) != 0 {
        env.call(HoldingsCall::GoldNotice { amount: amount.wrapping_neg() });
    }
    done
}

fn give_gold(stack: &mut dyn Stack, env: &mut dyn HoldingsEnv) -> R {
    let id = pop(stack.object())?;
    let amount = pop(stack.int())?;
    if amount >= 1 && env.object(id).is_some_and(|o| o.creature) {
        env.call(HoldingsCall::AddGold { creature: id, amount });
        if env.creature_dword(id, CREATURE_PARTY_MEMBER) != 0 {
            env.call(HoldingsCall::GoldNotice { amount });
        }
    }
    Ok(Ok(Done { code: 0, push: None }))
}

fn give_item(stack: &mut dyn Stack, env: &mut dyn HoldingsEnv) -> R {
    let item = pop(stack.object())?;
    let to = pop(stack.object())?;
    let possessor = env.item_possessor(item);
    let target = env.object(to);
    if let (Some(possessor), Some(o)) = (possessor, target) {
        match o.kind {
            super::kind::CREATURE => env.call(HoldingsCall::CreatureAcquire { creature: to, item, possessor }),
            super::kind::PLACEABLE => env.call(HoldingsCall::PlaceableAcquire { placeable: to, item, possessor }),
            super::kind::ITEM if env.container_base(to) => env.call(HoldingsCall::ItemAcquire { container: to, item, possessor }),
            _ => {}
        }
    }
    Ok(Ok(Done { code: 0, push: None }))
}

#[cfg(test)]
#[path = "holdings_handlers_tests.rs"]
mod handler_tests;

#[cfg(test)]
mod tests {
    use super::*;

    /// Lists by handle: (handle, entries).
    struct Fake {
        lists: Vec<(usize, Vec<Entry<usize>>)>,
        creatures: Vec<(u32, i32)>,
        placeables: Vec<(u32, Option<usize>)>,
        stacks: Vec<(u32, i32)>,
    }

    impl Holdings for Fake {
        type List = usize;
        fn entries(&self, list: usize) -> Option<Vec<Entry<usize>>> {
            self.lists.iter().find(|l| l.0 == list).map(|l| l.1.clone())
        }
        fn creature_gold(&self, id: u32) -> Option<Option<i32>> {
            Some(self.creatures.iter().find(|c| c.0 == id).map(|c| c.1))
        }
        fn placeable_repository(&self, id: u32) -> Option<Option<usize>> {
            Some(self.placeables.iter().find(|p| p.0 == id).and_then(|p| p.1))
        }
        fn item_stack(&self, id: u32) -> Option<Option<i32>> {
            Some(self.stacks.iter().find(|s| s.0 == id).map(|s| s.1))
        }
    }

    fn entry(id: u32, inner: Option<usize>, item_type: u8) -> Entry<usize> {
        Entry { id, inner, item_type }
    }

    fn world() -> Fake {
        Fake {
            // A chest of 0x30 (a medpac), a bag holding two credits items (the bag first: its own
            // items are searched before the bag counts itself) and a credits item of its own.
            lists: vec![
                (1, vec![entry(0x30, None, 0x05), entry(0x31, Some(2), 0x20), entry(0x32, None, 0x17)]),
                (2, vec![entry(0x40, None, 0x17), entry(0x41, None, 0x17)]),
                (3, vec![]),
                (4, vec![entry(0x34, None, 0x05), entry(0x33, None, 0x17)]),
            ],
            creatures: vec![(0x10, 750)],
            placeables: vec![(0x20, Some(1)), (0x21, Some(3)), (0x22, None)],
            stacks: vec![(0x30, 1), (0x32, 200), (0x40, 35), (0x41, 7)],
        }
    }

    #[test]
    fn a_creature_has_its_gold_and_a_placeable_its_first_credits_item() {
        let w = world();
        assert_eq!(get_gold(&w, 0x10), Some(750));
        // The bag's credits (0x40, stack 35) come before the chest's own (0x32, 200).
        assert_eq!(get_gold(&w, 0x20), Some(35));
        // No credits item, no repository, no object: 0.
        assert_eq!(get_gold(&w, 0x21), Some(0));
        assert_eq!(get_gold(&w, 0x22), Some(0));
        assert_eq!(get_gold(&w, INVALID), Some(0));
        assert_eq!(get_gold(&w, 0x30), Some(0), "an item has no gold");
    }

    #[test]
    fn the_nth_item_counts_per_list() {
        let w = world();
        assert_eq!(find_with_item_type(&w, 1, 0x17, 0), Some(0x40));
        assert_eq!(find_with_item_type(&w, 1, 0x17, 1), Some(0x41));
        assert_eq!(find_with_item_type(&w, 2, 0x17, 1), Some(0x41));
        // The count is per list: the chest's own credits item is ITS nth 0, and the bag, searched
        // first, answered for that; asking for more finds none.
        assert_eq!(find_with_item_type(&w, 1, 0x17, 2), Some(INVALID));
        assert_eq!(find_with_item_type(&w, 3, 0x17, 0), Some(INVALID));
        assert_eq!(find_with_item_type(&w, 4, 0x17, 0), Some(0x33));
        assert_eq!(find_with_item_type(&w, 4, 0x17, 1), Some(INVALID));
        assert_eq!(find_with_item_type(&w, 4, 0x05, 0), Some(0x34));
        // A list nobody holds: unsure.
        assert_eq!(find_with_item_type(&w, 9, 0x17, 0), None);
    }

    #[test]
    fn a_chain_of_containers_that_loops_is_declined() {
        let w = Fake { lists: vec![(1, vec![entry(1, Some(2), 0)]), (2, vec![entry(2, Some(1), 0)])], creatures: vec![], placeables: vec![(0x20, Some(1))], stacks: vec![] };
        assert_eq!(find_with_item_type(&w, 1, 0x17, 0), None);
        assert_eq!(get_gold(&w, 0x20), None);
    }

    #[test]
    fn stack_sizes_of_no_item_are_minus_one_and_zero() {
        let w = world();
        assert_eq!((get_num_stacked_items(&w, 0x32), get_item_stack_size(&w, 0x32)), (Some(200), Some(200)));
        assert_eq!((get_num_stacked_items(&w, 0x99), get_item_stack_size(&w, 0x99)), (Some(-1), Some(0)));
        assert_eq!((get_num_stacked_items(&w, INVALID), get_item_stack_size(&w, INVALID)), (Some(-1), Some(0)));
    }

    #[test]
    fn the_new_size_is_cut_to_the_limit_and_to_one() {
        // A stack of 5 of a limit of 10.
        assert_eq!(stack_change(5, 7, 10, false), StackChange::Write(7));
        assert_eq!(stack_change(5, 100, 10, false), StackChange::Write(10));
        assert_eq!(stack_change(10, 100, 10, false), StackChange::Unchanged);
        assert_eq!(stack_change(5, 0, 10, false), StackChange::Write(1));
        assert_eq!(stack_change(5, -50, 10, false), StackChange::Write(1));
        assert_eq!(stack_change(1, -50, 10, false), StackChange::Unchanged);
        // A limit of 0 (a base item that doesn't stack in the table): the limit cut comes first,
        // then the floor of 1.
        assert_eq!(stack_change(3, 8, 0, false), StackChange::Write(1));
        // The limit is a word compared as an int.
        assert_eq!(stack_change(3, 70_000, 0xffff, false), StackChange::Write(65_535));
        assert_eq!(stack_change(3, i32::MAX, 0xffff, false), StackChange::Write(65_535));
    }

    #[test]
    fn a_party_members_stack_tells_the_client_which_way_it_went() {
        assert_eq!(stack_change(5, 7, 10, true), StackChange::WriteAndTell { size: 7, increased: true });
        assert_eq!(stack_change(5, 2, 10, true), StackChange::WriteAndTell { size: 2, increased: false });
        assert_eq!(stack_change(5, 5, 10, true), StackChange::Unchanged);
        // Cut to the limit, it is still a change from 20 down to 10.
        assert_eq!(stack_change(20, 99, 10, true), StackChange::WriteAndTell { size: 10, increased: false });
    }

    #[test]
    fn gold_taken_is_what_the_creature_has() {
        assert_eq!(take_amount(100, 750), Some(100));
        assert_eq!(take_amount(1000, 750), Some(750));
        assert_eq!(take_amount(5, 0), None);
        assert_eq!(take_amount(0, 750), None);
        assert_eq!(take_amount(-3, 750), None);
        assert_eq!(gold_after_take(750, 100), (650, 100));
        assert_eq!(gold_after_take(750, 750), (0, 750));
        // Gold left over the cut (a creature whose gold fell below the amount in between).
        assert_eq!(gold_after_take(10, 50), (0, 10));
    }
}
