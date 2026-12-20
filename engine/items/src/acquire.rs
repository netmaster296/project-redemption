//! The standalone functions.

use crate::{Answer, BaseFacts, INVALID, Kind, Left, Need, World, event, flags, item_type, message};

pub fn item_repository<W: World + ?Sized>(w: &W, creature: u32, party_if_member: bool) -> Answer<W::Repo> {
    if (w.is_party_member(creature) && party_if_member) || w.gui_party_inventory() { w.party_repo() } else { w.creature_repo(creature) }
}

/// `CSWSItem::GetBaseItem` and its row, which the game reads without a check: Left where
/// there is none.
fn base_of<W: World + ?Sized>(w: &W, item: u32) -> Answer<BaseFacts> {
    let base = w.item_base(item)?;
    w.base_facts(base)?.need()
}

/// The creature and the placeable an item's holder id stands for in `SetPossessor`: a creature
/// is itself, a container item (a bag) is the creature that holds it, a placeable is itself.
/// OBJECT_INVALID for the one that isn't.
fn creature_and_placeable<W: World + ?Sized>(w: &W, holder: u32) -> (u32, u32) {
    let (mut creature, mut placeable) = (INVALID, INVALID);
    if holder != INVALID {
        match w.kind(holder) {
            Some(Kind::Creature) => creature = holder,
            Some(Kind::Item) => {
                let owner = w.item_possessor(holder);
                if w.kind(owner) == Some(Kind::Creature) {
                    creature = owner;
                }
            }
            Some(Kind::Placeable) => placeable = holder,
            _ => {}
        }
    }
    (creature, placeable)
}

/// `CSWSItem::SetPossessor(new, events, feedback, override)`: the
/// item moves to a new holder and the module and the creatures hear of it.
/// `events` and `feedback` act when they are 1.
pub fn set_possessor<W: World + ?Sized>(w: &mut W, item: u32, new: u32, events: u32, feedback: u32, over: u32) -> Answer<()> {
    let module = w.module_id();
    if w.item_possessor(item) == new {
        w.post_event(item, module, event::ACQUIRE, None, &[item, new]);
        return Ok(());
    }
    let mut moved = false;
    if over != INVALID {
        moved = w.item_possessor(item) != over;
        w.set_item_possessor(item, over);
    }
    let (prev_creature, prev_placeable) = creature_and_placeable(w, w.item_possessor(item));
    let (new_creature, new_placeable) = creature_and_placeable(w, new);
    if !moved && prev_creature != new_creature {
        if prev_creature != INVALID {
            if events == 1 {
                w.post_event(item, module, event::LOSE, None, &[item]);
            }
            if w.kind(prev_creature) == Some(Kind::Creature) && feedback == 1 {
                w.feedback(prev_creature, message::ITEM_LOST, item);
            }
        }
        if new_creature != INVALID {
            if w.is_player_character(new_creature) {
                let f = w.item_flags(item);
                w.set_item_flags(item, f | flags::DROPABLE | flags::PICKPOCKETABLE);
            }
            if feedback == 1 && w.kind(new_creature) == Some(Kind::Creature) {
                w.feedback(new_creature, message::ITEM_ACQUIRED, item);
            }
        }
    }
    if new_creature != INVALID && events == 1 {
        w.post_event(item, module, event::ACQUIRE, None, &[item, new_creature]);
    }
    if prev_placeable != INVALID && w.kind(prev_placeable) == Some(Kind::Placeable) && !w.die_when_empty(prev_placeable) {
        let who = if new_creature != INVALID { new_creature } else { new_placeable };
        if who != INVALID && events == 1 {
            w.post_event(who, prev_placeable, event::DISTURBED, Some(1), &[item]);
        }
    }
    if new_placeable != INVALID && w.kind(new_placeable) == Some(Kind::Placeable) && !w.die_when_empty(new_placeable) {
        let who = if prev_creature != INVALID { prev_creature } else { prev_placeable };
        if who != INVALID && events == 1 {
            w.post_event(who, new_placeable, event::DISTURBED, Some(0), &[item]);
        }
    }
    w.set_item_possessor(item, new);
    Ok(())
}

/// The creature a container item (a bag, base item Container 1) is held by.
fn bag_owner<W: World + ?Sized>(w: &W, bag: u32) -> Answer<Option<u32>> {
    if base_of(w, bag)?.container != 1 {
        return Ok(None);
    }
    let owner = w.item_possessor(bag);
    Ok((owner != INVALID && w.kind(owner) == Some(Kind::Creature)).then_some(owner))
}

/// The item is counted instead of kept: deleted, and `*item` null.
fn consume<W: World + ?Sized>(w: &mut W, item: &mut Option<u32>, id: u32) -> Answer<u32> {
    w.delete_item(id);
    *item = None;
    Ok(1)
}

/// `CItemRepository::AddItem(item&, search, feedback, new)`. Always answers 1.
/// `search` is 1 to look for a stack to merge into; `feedback` goes to the possessor changes
/// `new` marks the item new.
pub fn add_item<W: World + ?Sized>(w: &mut W, repo: W::Repo, item: &mut Option<u32>, search: u32, feedback: u32, new: bool) -> Answer<u32> {
    let id = (*item).need()?;
    let holder = w.repo_holder(repo)?;
    match w.kind(holder) {
        Some(Kind::Creature) => {
            let stack = w.item_stack(id);
            match base_of(w, id)?.item_type {
                item_type::CREDITS => w.add_gold(holder, stack)?,
                item_type::CHEMICALS => w.add_chemicals(holder, stack)?,
                item_type::COMPONENTS => w.add_components(holder, stack)?,
                item_type::PAZAAK_CARD => w.add_pazaak_card(holder, id)?,
                _ => return add_to_list(w, repo, item, id, search, feedback, new),
            }
            return consume(w, item, id);
        }
        Some(Kind::Item) => {
            // A bag: its possessor's creature takes credits and Pazaak cards.
            if let Some(owner) = bag_owner(w, holder)? {
                let stack = w.item_stack(id);
                match base_of(w, id)?.item_type {
                    item_type::CREDITS => {
                        w.add_gold(owner, stack)?;
                        return consume(w, item, id);
                    }
                    item_type::PAZAAK_CARD => {
                        w.add_pazaak_card(owner, id)?;
                        return consume(w, item, id);
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
    add_to_list(w, repo, item, id, search, feedback, new)
}

/// AddItem's second half: look for a stack to merge into (and, in a sorted list, where the item
/// goes), else insert.
fn add_to_list<W: World + ?Sized>(w: &mut W, repo: W::Repo, item: &mut Option<u32>, id: u32, search: u32, feedback: u32, new: bool) -> Answer<u32> {
    let holder = w.repo_holder(repo)?;
    let sorted = w.repo_sorted(repo)?;
    let new_name = if sorted { w.item_name(id)? } else { Vec::new() };
    let mut at: Option<usize> = None;
    if search == 1 {
        for (i, existing) in w.repo_ids(repo)?.into_iter().enumerate() {
            if !w.item_exists(existing) {
                continue;
            }
            if sorted && at.is_none() {
                let name = w.item_name(existing)?;
                let (mine, theirs) = (w.item_base(id)?, w.item_base(existing)?);
                if mine < theirs || (mine == theirs && new_name < name) {
                    at = Some(i);
                }
            }
            let (mine, theirs) = (w.item_base(id)?, w.item_base(existing)?);
            if theirs != mine || w.item_model_variation(existing) != w.item_model_variation(id) || !w.merge_item(existing, id)? {
                continue;
            }
            // All of it went into the stack: the item is deleted and the stack stands for it.
            let client_of = match w.kind(holder) {
                Some(Kind::Creature) => Some(holder),
                Some(Kind::Item) => Some(w.item_possessor(holder)),
                _ => None,
            };
            if let Some(holder) = client_of {
                w.client_destroy_item(holder, id);
            }
            w.delete_item(id);
            *item = Some(existing);
            let possessor = w.item_possessor(existing);
            set_possessor(w, existing, possessor, feedback, feedback, INVALID)?;
            if new {
                w.repo_new_count_up(repo);
            }
            return Ok(1);
        }
    } else if sorted {
        for (i, existing) in w.repo_ids(repo)?.into_iter().enumerate() {
            if w.item_exists(existing) && new_name < w.item_name(existing)? {
                at = Some(i);
                break;
            }
        }
    }
    if !sorted {
        w.repo_insert(repo, Some(0), id);
    } else {
        if let Some(player) = w.host_player_object() {
            set_possessor(w, id, player, feedback, feedback, INVALID)?;
        }
        w.repo_insert(repo, at, id);
    }
    if new {
        let f = w.item_flags(id);
        w.set_item_flags(id, f & !flags::NEW | flags::NEW);
    }
    if w.item_flags(id) & flags::NEW != 0 {
        w.repo_new_count_up(repo);
    }
    Ok(1)
}

/// `CSWSCreature::AcquireItem(item&, from, container, flag)`: the creature takes
/// the item into the party's repository or its own (or a bag's), and the possessor change is
/// announced. Answers 0 where the game refuses, else AddItem's 1. An item worn by its holder is
/// taken off first (its RemoveItem's RunUnequip).
pub fn creature_acquire_item<W: World + ?Sized>(w: &mut W, creature: u32, item: &mut Option<u32>, from: u32, container: u32, flag: u32) -> Answer<u32> {
    let id = (*item).need()?;
    let mut from = from;
    let mut held_in: Option<u32> = None;
    if w.item_possessor(id) != from {
        let possessor = w.item_possessor(id);
        if !w.item_exists(possessor) {
            return Ok(0);
        }
        held_in = Some(possessor);
        if w.item_possessor(possessor) != from {
            return Ok(0);
        }
        from = possessor;
    }
    let repo = if container == INVALID {
        item_repository(w, creature, true)?
    } else {
        // The game would add to a null repository for a container that isn't an item.
        held_in = w.item_exists(container).then_some(container);
        w.bag_repo(container)?.need()?
    };
    let previous = w.kind(from);
    match previous {
        None => {
            if let Some(bag) = held_in
                && base_of(w, id)?.container != 0
                && base_of(w, bag)?.container != 0
            {
                return Ok(0);
            }
        }
        // Taking the item out of its holder: a creature's RemoveItem (the answer isn't used), a
        // placeable's, or a bag's repository's.
        Some(Kind::Creature) => {
            creature_remove_item(w, from, id, 0, 1)?;
        }
        Some(Kind::Placeable) => {
            placeable_remove_item(w, from, id)?;
        }
        Some(Kind::Item) => {
            if let Some(bag) = w.bag_repo(from)? {
                remove_from_repository(w, bag, id)?;
            }
        }
        Some(_) => {}
    }
    let answer = add_item(w, repo, item, 1, flag, true)?;
    if answer == 1 {
        if previous.is_none()
            && let Some(i) = *item
        {
            w.remove_from_area(i);
        }
        if let Some(i) = *item {
            let target = if container == INVALID { creature } else { container };
            set_possessor(w, i, target, 1, flag, INVALID)?;
        }
    }
    Ok(answer)
}

/// `CSWSPlaceable::AcquireItem(item&, from, flag)`: the placeable's repository
/// takes the item (no feedback), and the possessor change is announced with feedback and the
/// holder it came from.
pub fn placeable_acquire_item<W: World + ?Sized>(w: &mut W, placeable: u32, item: &mut Option<u32>, from: u32, flag: u32) -> Answer<u32> {
    let id = (*item).need()?;
    if w.item_possessor(id) != from {
        let both = |w: &W, who: u32| w.kind(who) == Some(Kind::Creature) && w.is_party_member(who);
        if !(both(w, w.item_possessor(id)) && both(w, from)) {
            return Ok(0);
        }
    }
    let mut previous = INVALID;
    match w.kind(from) {
        // Taking the item out of its holder: a creature's RemoveItem (with 1 for its third
        // argument), a placeable's, or a bag's repository's when its base item is a container.
        Some(Kind::Creature) => {
            previous = from;
            creature_remove_item(w, from, id, 1, flag)?;
        }
        Some(Kind::Placeable) => {
            previous = from;
            placeable_remove_item(w, from, id)?;
        }
        Some(Kind::Item) => {
            previous = from;
            if base_of(w, from)?.container == 1
                && let Some(bag) = w.bag_repo(from)?
            {
                remove_from_repository(w, bag, id)?;
            }
        }
        Some(_) => previous = from,
        None => w.remove_from_area(id),
    }
    let repo = w.placeable_repo(placeable)?;
    add_item(w, repo, item, 1, 0, true)?;
    if let Some(i) = *item {
        set_possessor(w, i, placeable, 1, 1, previous)?;
    }
    Ok(1)
}

/// CreateItemOnObject(resref, target, stack, hide message)'s engine path (
/// ) after its arguments are popped: the item's id, or OBJECT_INVALID where none was
/// made or kept (an item counted instead of kept answers INVALID; one that stacked answers the
/// stack's id). The ids are the module's counter's, and a deleted item still used one.
pub fn create_item_on_object<W: World + ?Sized>(w: &mut W, resref: &[u8], target: u32, stack: i32, hide: i32) -> Answer<u32> {
    let Some(kind) = w.kind(target) else { return Ok(INVALID) };
    let id = w.construct_item()?;
    if !w.load_template(id, resref)? {
        w.delete_item(id);
        return Ok(INVALID);
    }
    let f = w.item_flags(id);
    w.set_item_flags(id, f & !flags::DROPABLE | flags::DROPABLE);
    let mut stack = stack;
    let base = w.item_base(id)?;
    if let Some(facts) = w.base_facts(base)?
        && stack > facts.stacking as i32
    {
        stack = facts.stacking as i32;
    }
    if stack < 1 {
        w.delete_item(id);
        return Ok(INVALID);
    }
    w.set_item_stack(id, stack as u32 & 0xffff);
    let mut item = Some(id);
    match kind {
        Kind::Creature => {
            creature_acquire_item(w, target, &mut item, INVALID, INVALID, 1)?;
            if w.is_party_member(target) && hide == 0 {
                w.notify_received(target);
            }
        }
        Kind::Placeable => {
            placeable_acquire_item(w, target, &mut item, INVALID, 1)?;
        }
        // The store's sell path takes the item by value: the answer is the new item's id
        // whether the store kept it, stacked it or deleted it.
        Kind::Store => {
            crate::store::store_acquire_item(w, target, item, 0)?;
        }
        _ => {
            w.delete_item(id);
            item = None;
        }
    }
    Ok(item.unwrap_or(INVALID))
}

/// - An item whose possessor isn't `from` is refused (0) unless its possessor is an item (a bag)
/// that `from` holds; that bag is then where it comes from.
/// - `AddItem(item&, 1, 0, 1)` on the bag's repository; on 1, an item that had no holder leaves
/// its area, and `SetPossessor(item, bag, 1, feedback, INVALID)` (a bag's holder counts as the
/// creature holding it: its acquire event and message).
///
/// Left for a bag without a repository (the game's AddItem would read through null).
pub fn bag_acquire_item<W: World + ?Sized>(w: &mut W, bag: u32, item: &mut Option<u32>, from: u32, feedback: u32) -> Answer<u32> {
    let id = (*item).need()?;
    let mut from = from;
    let mut held_in: Option<u32> = None;
    if w.item_possessor(id) != from {
        let possessor = w.item_possessor(id);
        if !w.item_exists(possessor) {
            return Ok(0);
        }
        held_in = Some(possessor);
        if w.item_possessor(possessor) != from {
            return Ok(0);
        }
        from = possessor;
    }
    let repo = w.bag_repo(bag)?.need()?;
    let previous = w.kind(from);
    match previous {
        None => {
            if let Some(h) = held_in
                && base_of(w, id)?.container != 0
                && base_of(w, h)?.container != 0
            {
                return Ok(0);
            }
        }
        Some(Kind::Creature) => {
            creature_remove_item(w, from, id, 1, feedback)?;
        }
        Some(Kind::Placeable) => {
            placeable_remove_item(w, from, id)?;
        }
        Some(Kind::Item) => {
            if let Some(r) = w.bag_repo(from)? {
                remove_from_repository(w, r, id)?;
            }
        }
        Some(_) => {}
    }
    let answer = add_item(w, repo, item, 1, 0, true)?;
    if answer == 1 {
        if previous.is_none()
            && let Some(i) = *item
        {
            w.remove_from_area(i);
        }
        if let Some(i) = *item {
            set_possessor(w, i, bag, 1, feedback, INVALID)?;
        }
    }
    Ok(answer)
}

pub fn repo_insert_at<W: World + ?Sized>(w: &mut W, repo: W::Repo, item: u32, index: i32) -> Answer<()> {
    if w.repo_sorted(repo)? {
        return Ok(());
    }
    let count = w.repo_ids(repo)?.len();
    if index < 0 || index as usize >= count {
        w.repo_insert(repo, None, item);
    } else {
        w.repo_insert(repo, Some(index as usize), item);
    }
    Ok(())
}

/// `CItemRepository::RemoveItem(item)`: the first slot holding the id leaves the list
/// an item that was new stops being new (its bit 7, and the repository's count). False where the
/// repository didn't hold it.
pub fn remove_from_repository<W: World + ?Sized>(w: &mut W, repo: W::Repo, item: u32) -> Answer<bool> {
    let Some(at) = w.repo_ids(repo)?.iter().position(|&i| i == item) else { return Ok(false) };
    w.repo_remove_at(repo, at);
    let f = w.item_flags(item);
    if f & flags::NEW != 0 {
        w.repo_new_count_down(repo);
        w.set_item_flags(item, f & !flags::NEW);
    }
    Ok(true)
}

pub fn creature_remove_item<W: World + ?Sized>(w: &mut W, creature: u32, item: u32, third: u32, feedback: u32) -> Answer<u32> {
    creature_remove_item_out(w, creature, item, third, feedback, None)
}

/// `CSWSCreature::RemoveItem(item, third, feedback, out)` with its fourth argument: `out` (None:
/// a null pointer) is what a worn item's RunUnequip(item, OBJECT_INVALID, third, out, 0, 0) left
/// there, and the function goes on with that item (the stack it merged into). Without `out` the
/// game goes on with the item it was given, which is Left where RunUnequip merged it away (the
/// game would read a deleted item).
pub fn creature_remove_item_out<W: World + ?Sized>(w: &mut W, creature: u32, item: u32, third: u32, feedback: u32, out: Option<&mut Option<u32>>) -> Answer<u32> {
    let mut item = item;
    if w.item_equipped(creature, item)? {
        let mut left = None;
        crate::equip::run_unequip(w, creature, item, INVALID, third, Some(&mut left), 0, 0)?;
        match out {
            Some(out) => {
                *out = left;
                // The game reads the possessor of what is there: null after a cancel.
                item = left.need()?;
            }
            None if left.is_some_and(|l| l != item) => return Err(Left),
            None => {}
        }
    }
    let possessor = w.item_possessor(item);
    let mut ours = possessor == creature;
    if !ours {
        let member = |w: &W, who: u32| w.kind(who) == Some(Kind::Creature) && w.is_party_member(who);
        ours = member(w, possessor) && member(w, creature);
    }
    if ours {
        let repo = item_repository(w, creature, true)?;
        if w.repo_ids(repo)?.contains(&item) {
            let repo = item_repository(w, creature, true)?;
            remove_from_repository(w, repo, item)?;
        }
    } else {
        if w.kind(possessor) != Some(Kind::Item) || w.item_possessor(possessor) != creature {
            return Ok(0);
        }
        let bag = w.bag_repo(possessor)?.need()?;
        remove_from_repository(w, bag, item)?;
    }
    set_possessor(w, item, INVALID, 1, feedback, INVALID)?;
    Ok(1)
}

/// `CSWSPlaceable::RemoveItem(item)`: out of the placeable's repository when it holds
/// it, and the possessor change announced. Whether it held it.
pub fn placeable_remove_item<W: World + ?Sized>(w: &mut W, placeable: u32, item: u32) -> Answer<bool> {
    let repo = w.placeable_repo(placeable)?;
    if !w.repo_ids(repo)?.contains(&item) {
        return Ok(false);
    }
    remove_from_repository(w, repo, item)?;
    set_possessor(w, item, INVALID, 1, 1, INVALID)?;
    Ok(true)
}

/// The item's DestroyObject event (its EventHandler, for event 0xb; `data` is the
/// event's data: 1 unless DestroyObject's hide-feedback flag was set): out of its holder - a
/// creature's RemoveItem with the feedback on (a party member's client is told when `data` is
/// 1), a bag's or placeable's repository with the possessor change announced - out of its area
/// deleted. An item that is worn is Left.
pub fn destroy_item<W: World + ?Sized>(w: &mut W, item: u32, data: u32) -> Answer<()> {
    let holder = w.item_possessor(item);
    match w.kind(holder) {
        Some(Kind::Creature) => {
            creature_remove_item(w, holder, item, 0, 1)?;
            if w.is_party_member(holder) && data == 1 {
                w.notify_removed(holder);
            }
        }
        Some(Kind::Item) => {
            if let Some(bag) = w.bag_repo(holder)?
                && w.repo_ids(bag)?.contains(&item)
            {
                remove_from_repository(w, bag, item)?;
            }
            set_possessor(w, item, INVALID, 1, 1, INVALID)?;
        }
        Some(Kind::Placeable) => {
            if w.placeable_has_inventory(holder) {
                let repo = w.placeable_repo(holder)?;
                if w.repo_ids(repo)?.contains(&item) {
                    remove_from_repository(w, repo, item)?;
                }
            }
            set_possessor(w, item, INVALID, 1, 1, INVALID)?;
        }
        Some(Kind::Store) => crate::store::store_destroy_item(w, holder, item)?,
        _ => {}
    }
    w.remove_from_area(item);
    w.delete_item(item);
    Ok(())
}
