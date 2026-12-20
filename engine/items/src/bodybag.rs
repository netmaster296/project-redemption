//! A corpse's things going into its body bag: CSWSPlaceable::
//! AcquireItemsFromObject, which CSWSObject::SpawnBodyBag calls on the
//! bag it just made, and the count SpawnBodyBag decides with,. The bag itself (a
//! new CSWSPlaceable, LoadBodyBag, its name, orientation and the area's event) is the caller's.

use crate::acquire::{item_repository, placeable_acquire_item};
use crate::equip::item_in_slot;
use crate::{Answer, INVALID, Kind, World, flags};

/// The credits template a corpse's gold becomes.
pub const CREDITS_TEMPLATE: &[u8] = b"g_i_credits001";

/// How many of the inventory's slots the body bag and the count look at: bits 0-15.
const SLOTS: u32 = 16;

/// The items of a creature that would go to a body bag, in the game's order: its worn items
/// (slot bits 0-15, in bit order), then GetItemRepository(1)'s list in order; `droppable` keeps
/// only those with the Dropable bit, `no_plot` (the count's) leaves plot items out.
fn creature_items<W: World + ?Sized>(w: &W, creature: u32, droppable: bool, worn: bool, no_plot: bool) -> Answer<Vec<u32>> {
    let keep = |w: &W, item: u32| (!droppable || w.item_flags(item) & flags::DROPABLE != 0) && (!no_plot || !w.item_plot(item));
    let mut out = Vec::new();
    if worn {
        for bit in 0..SLOTS {
            if let Some(item) = item_in_slot(w, creature, 1 << bit)?
                && keep(w, item)
            {
                out.push(item);
            }
        }
    }
    let repo = item_repository(w, creature, true)?;
    for id in w.repo_ids(repo)? {
        if w.item_exists(id) && keep(w, id) {
            out.push(id);
        }
    }
    Ok(out)
}

pub fn droppable_count<W: World + ?Sized>(w: &W, creature: u32, droppable: u32, skip_worn: u32, skip_plot: u32) -> Answer<u32> {
    let worn = skip_worn == 0 && w.has_inventory(creature)?;
    Ok(creature_items(w, creature, droppable != 0, worn, skip_plot != 0)?.len() as u32)
}

pub fn acquire_items_from_object<W: World + ?Sized>(w: &mut W, bag: u32, source: u32, droppable: u32) -> Answer<u32> {
    let (items, creature) = match w.kind(source) {
        Some(Kind::Creature) => {
            if !w.has_inventory(source)? {
                return Ok(0);
            }
            (creature_items(w, source, droppable != 0, true, false)?, true)
        }
        Some(Kind::Placeable) => {
            if !w.placeable_has_repo(source) {
                return Ok(0);
            }
            let repo = w.placeable_repo(source)?;
            let ids = w.repo_ids(repo)?;
            (ids.into_iter().filter(|&id| w.item_exists(id)).collect(), false)
        }
        _ => return Ok(0),
    };
    let mut taken = 0;
    for id in items {
        let mut held = Some(id);
        if placeable_acquire_item(w, bag, &mut held, source, 1)? != 0 {
            taken += 1;
        }
    }
    if creature {
        let gold = w.gold(source)?;
        if gold != 0 {
            let credits = w.construct_item()?;
            // LoadFromTemplate's answer isn't looked at.
            w.load_template(credits, CREDITS_TEMPLATE)?;
            w.set_item_stack(credits, gold as u32);
            w.set_gold(source, 0)?;
            let mut held = Some(credits);
            placeable_acquire_item(w, bag, &mut held, INVALID, 1)?;
        }
    }
    Ok(taken)
}
