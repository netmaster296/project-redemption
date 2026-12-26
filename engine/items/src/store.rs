use crate::acquire::{add_item, creature_acquire_item, creature_remove_item, remove_from_repository, repo_insert_at, set_possessor};
use crate::{Answer, INVALID, Kind, Left, Need, World, event, flags};

pub fn open_store<W: World + ?Sized>(w: &mut W, store: u32, pc: u32, mark_up: i32, mark_down: i32) {
    let (up, down) = (mark_up.clamp(-100, 100), mark_down.clamp(-100, 100));
    if w.kind(store) != Some(Kind::Store) {
        return;
    }
    w.set_store_bonuses(store, up, down);
    w.client_open_store(store, pc);
    // takes CServerExoApp::GetPlayerCreatureId here: the creature the player
    // controls, not AddItem's player character.
    let caller = if w.is_player_object(pc) { pc } else { w.player_creature().unwrap_or(INVALID) };
    w.post_event(caller, store, event::OPEN_STORE, None, &[]);
}

/// `CSWSItem::GetCost` read through the world.
pub fn cost<W: World + ?Sized>(w: &W, item: u32) -> Answer<u32> {
    if w.item_plot(item) {
        return Ok(0);
    }
    w.item_cost(item)
}

pub fn store_insert_by_cost<W: World + ?Sized>(w: &mut W, store: u32, item: &mut Option<u32>, plain: u32) -> Answer<u32> {
    let repo = w.store_repo(store)?;
    if plain != 0 {
        add_item(w, repo, item, 1, 0, true)?;
        return Ok(1);
    }
    let id = (*item).need()?;
    let new_cost = cost(w, id)?;
    let ids = w.repo_ids(repo)?;
    let first = ids.first().copied().filter(|&f| w.item_exists(f));
    let in_front = match first {
        None => true,
        Some(first) => cost(w, first)? <= new_cost,
    };
    if in_front {
        add_item(w, repo, item, 1, 0, true)?;
        return Ok(1);
    }
    for (i, &other) in ids.iter().enumerate().rev() {
        if !w.item_exists(other) {
            continue;
        }
        if other == id {
            return Ok(0);
        }
        if cost(w, other)? > new_cost {
            repo_insert_at(w, repo, id, i as i32)?;
            return Ok(1);
        }
    }
    // The game's scan has no end here (the first item is dearer, so index 0 always stops it).
    Err(Left)
}

/// The caller's own item variable is never changed (the game passes the pointer by value), so
/// CreateItemOnObject answers the item's id whether it was kept, stacked or deleted.
pub fn store_acquire_item<W: World + ?Sized>(w: &mut W, store: u32, item: Option<u32>, plain: u32) -> Answer<u32> {
    let Some(id) = item else { return Ok(0) };
    if w.item_plot(id) {
        return Ok(0);
    }
    let f = w.item_flags(id);
    w.set_item_flags(id, f & !flags::IDENTIFIED | flags::IDENTIFIED);
    let holder = w.item_possessor(id);
    match w.kind(holder) {
        Some(Kind::Creature) => {
            creature_remove_item(w, holder, id, 1, 1)?;
        }
        Some(Kind::Item) => {
            let owner = w.item_possessor(holder);
            if w.kind(owner) == Some(Kind::Creature) {
                creature_remove_item(w, owner, id, 1, 1)?;
            }
        }
        _ => {}
    }
    let repo = w.store_repo(store)?;
    let found = w.repo_find_tag(repo, id)?;
    if let Some(existing) = found.filter(|&e| w.item_exists(e))
        && w.compare_item(existing, id)?
    {
        if w.item_flags(existing) & flags::INFINITE == 0 {
            let stack = w.item_stack(existing);
            w.set_item_stack(existing, stack.wrapping_add(1) as u32);
        }
        w.delete_item(id);
        return Ok(1);
    }
    set_possessor(w, id, store, 1, 1, INVALID)?;
    let mut held = Some(id);
    store_insert_by_cost(w, store, &mut held, plain)
}

pub fn store_remove_item<W: World + ?Sized>(w: &mut W, store: u32, item: u32) -> Answer<bool> {
    let repo = w.store_repo(store)?;
    remove_from_repository(w, repo, item)
}

/// `CSWSCreature::SplitItem(item, count)`: a new item (the next object id) made by
/// `CopyItem`, `count` taken off the stack onto it, not in any repository (it keeps the copied
/// possessor). None (the game's null) for a count under 1 or a stack of `count` or fewer. Left
/// for a container that holds items (CopyItem copies nothing then).
pub fn split_item<W: World + ?Sized>(w: &mut W, item: u32, count: i32) -> Answer<Option<u32>> {
    let stack = w.item_stack(item);
    if count < 1 || stack <= count {
        return Ok(None);
    }
    let new = w.construct_item()?;
    if !w.copy_item(new, item)? {
        return Err(Left);
    }
    w.set_item_stack(item, (stack - count) as u32);
    w.set_item_stack(new, count as u32);
    Ok(Some(new))
}

/// - **infinite** (bit 2): a new item (the next object id) with `CopyItem`, the infinite bit
/// cleared and a stack of 1; the store's item stays
/// - **a stack of 2 or more**: `SplitItem(item, 1)`; the store's item loses one
/// - **a single item**: taken out of the store's list (answer 0 when the list
/// didn't hold it), and the item itself is acquired.
///
/// The answer is AcquireItem's (1, or 0 where it refuses).
pub fn store_buy_item<W: World + ?Sized>(w: &mut W, store: u32, item: u32, buyer: u32) -> Answer<u32> {
    let mut bought;
    if w.item_flags(item) & flags::INFINITE != 0 {
        let copy = w.construct_item()?;
        if !w.copy_item(copy, item)? {
            return Err(Left);
        }
        let f = w.item_flags(copy);
        w.set_item_flags(copy, f & !flags::INFINITE);
        w.set_item_stack(copy, 1);
        bought = Some(copy);
    } else if w.item_stack(item) > 1 {
        bought = split_item(w, item, 1)?;
    } else {
        if !store_remove_item(w, store, item)? {
            return Ok(0);
        }
        bought = Some(item);
    }
    creature_acquire_item(w, buyer, &mut bought, store, INVALID, 1)
}

pub fn store_holds_item<W: World + ?Sized>(w: &W, store: u32, item: u32) -> Answer<bool> {
    if !w.item_exists(item) {
        return Ok(false);
    }
    let repo = w.store_repo(store)?;
    Ok(w.repo_ids(repo)?.contains(&item))
}

/// The store's part of an item's DestroyObject event: when the store's
/// list holds the item it is taken out, then
/// `SetPossessor(item, INVALID, 1, 1, INVALID)`.
pub fn store_destroy_item<W: World + ?Sized>(w: &mut W, store: u32, item: u32) -> Answer<()> {
    if store_holds_item(w, store, item)? {
        store_remove_item(w, store, item)?;
    }
    set_possessor(w, item, INVALID, 1, 1, INVALID)
}

/// What the store screen charges and pays: `cost * percent` (imul, the low 32 bits) `/ 100` (div
/// unsigned), as and compute it (a negative percent is a huge
/// unsigned one).
pub fn price(cost: u32, percent: u32) -> u32 {
    ((cost as u64).saturating_mul(percent as u64) / 100).min(u32::MAX as u64) as u32
}

/// (the store screen's buy price, `this` the screen and its store): GetCost
/// times the store's MarkUp plus OpenStore's bonus mark-up (clamped >= 0), over 100.
pub fn buy_price<W: World + ?Sized>(w: &W, store: u32, item: u32) -> Answer<u32> {
    let marks = w.store_marks(store)?;
    let percent = marks.mark_up.saturating_add(marks.bonus_mark_up).max(0) as u32;
    Ok(price(cost(w, item)?, percent))
}

/// (the sell price): GetCost times MarkDown plus the bonus
/// mark-down (clamped >= 0), over 100.
pub fn sell_price<W: World + ?Sized>(w: &W, store: u32, item: u32) -> Answer<u32> {
    let marks = w.store_marks(store)?;
    let percent = marks.mark_down.saturating_add(marks.bonus_mark_down).max(0) as u32;
    Ok(price(cost(w, item)?, percent))
}

/// The store screen's buy button on the server's side: the screen's gold
/// less the buy price, `SetGold` of the player's
/// creature to that, then the buy path. The screen's gold
/// afterwards and the buy path's answer. (The screen doesn't check here that the gold suffices: its
/// button does.)
pub fn screen_buy<W: World + ?Sized>(w: &mut W, store: u32, item: u32, gold: i32) -> Answer<(i32, u32)> {
    let buyer = w.player_creature().need()?;
    let gold = gold.wrapping_sub(buy_price(w, store, item)? as i32);
    w.set_gold(buyer, gold)?;
    let answer = store_buy_item(w, store, item, buyer)?;
    Ok((gold, answer))
}

/// The store screen's sell button on the server's side: the screen's gold plus
/// the sell price, `SetGold` of the player's creature, then a single item out of the player's
/// GetItemRepository(1) (`CItemRepository::RemoveItem`), or one split off a stack, into the store's
/// sell path. The screen's gold afterwards, the sell path's answer and the
/// item sold (the split's, for a stack).
pub fn screen_sell<W: World + ?Sized>(w: &mut W, store: u32, item: u32, gold: i32) -> Answer<(i32, u32, u32)> {
    let seller = w.player_creature().need()?;
    if w.item_plot(item) {
        return Ok((gold, 0, item));
    }
    let gold = gold.wrapping_add(sell_price(w, store, item)? as i32);
    w.set_gold(seller, gold)?;
    let sold = if w.item_stack(item) < 2 {
        let repo = crate::acquire::item_repository(w, seller, true)?;
        remove_from_repository(w, repo, item)?;
        item
    } else {
        split_item(w, item, 1)?.need()?
    };
    let answer = store_acquire_item(w, store, Some(sold), 0)?;
    Ok((gold, answer, sold))
}

pub fn stack_count<W: World + ?Sized>(w: &mut W, repo: W::Repo, probe: u32) -> Answer<i32> {
    let base = w.item_base(probe)?;
    let level = w.item_upgrade_level(probe);
    for id in w.repo_ids(repo)? {
        if !w.item_exists(id) || w.item_base(id)? != base || w.item_upgrade_level(id) != level {
            continue;
        }
        if w.compare_item(id, probe)? {
            return Ok(if w.item_flags(id) & flags::INFINITE == 0 { w.item_stack(id) } else { -1 });
        }
    }
    Ok(0)
}

/// : how many of the creature's equipped
/// items are the probe's kind (the same base item, upgrade level and `CompareItem`). It walks the
/// slot bits 0-19 (`1 << i`), leaving out 0x4000, 0x8000, 0x10000 and 0x20000 (the creature's own
/// weapons and hide), so the bits of slots 18 and 19 are the last it asks.
pub fn equipped_count<W: World + ?Sized>(w: &mut W, creature: u32, probe: u32) -> Answer<i32> {
    let base = w.item_base(probe)?;
    let level = w.item_upgrade_level(probe);
    let mut n = 0;
    for bit in 0..20u32 {
        let mask = 1u32 << bit;
        if matches!(mask, 0x4000 | 0x8000 | 0x1_0000 | 0x2_0000) {
            continue;
        }
        let Some(index) = (0..20).find(|&i| crate::slot::mask(i) == mask) else { continue };
        let id = w.slot_id(creature, index)?;
        if id == INVALID || !w.item_exists(id) {
            continue;
        }
        if w.item_base(id)? == base && w.item_upgrade_level(id) == level && w.compare_item(id, probe)? {
            n += 1;
        }
    }
    Ok(n)
}
