//! There is no "take one": the window's accept is the whole take (`CSWGuiContainer::virtual method`
//! sends 25/2 with the BOOL the open message carried, 1 when the container held items), so the
//! BOOL is `take_all` here.

use crate::acquire::{add_item, remove_from_repository};
use crate::{Answer, INVALID, Need, World};

/// The CScriptEvent types OpenInventory and CloseInventory queue (CScriptEvent's first word).
pub mod script_event {
    /// A container's OnClosed (the user-visible OnClosed script).
    pub const CLOSED: u16 = 0x17;
    /// The AI event kind of CloseInventory's DestroyObject (AddEventDeltaTime(.., 11
    /// NULL), not a CScriptEvent).
    pub const DESTROY: u16 = 0x0b;
    /// OnOpened.
    pub const OPENED: u16 = 0x16;
}

/// The placeable's animations: opened (0x275b) and closed (0x275c).
pub const OPENED_ANIMATION: u32 = 0x275b;
pub const CLOSED_ANIMATION: u32 = 0x275c;
/// baseitems.2da's ItemType of a datapad (CloseInventory's `cmp 0x18`) and its "read" bit.
pub const DATAPAD: u8 = 0x18;
pub const READ_BIT: u32 = 0x5e;

/// What `OpenInventory` did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opened {
    /// The window was sent (the client shows it with `has_items`).
    Window { has_items: bool },
    /// Refused: already open, no inventory, or the GUI is busy (the open animation and the
    /// "container busy" feedback 0x275c are the game's).
    Refused,
}

/// Why `OpenInventory` sends no window, in the order its tests run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Open,
    NoInventory,
    GuiBusy,
    /// GetClientObjectByObjectId(opener) is NULL: the opener is no player's; the
    /// closed animation plays.
    NotAPlayer,
}

/// OpenInventory's tests, in its order: the reason it would refuse `opener`, None when it opens.
pub fn refusal<W: World + ?Sized>(w: &W, placeable: u32, opener: u32) -> Option<Refusal> {
    if w.placeable_inventory_open(placeable) {
        Some(Refusal::Open)
    } else if !w.placeable_has_inventory(placeable) {
        Some(Refusal::NoInventory)
    } else if w.gui_busy() {
        Some(Refusal::GuiBusy)
    } else if !w.opener_is_player(opener) {
        Some(Refusal::NotAPlayer)
    } else {
        None
    }
}

pub fn open_inventory<W: World + ?Sized>(w: &mut W, placeable: u32, opener: u32, animate: bool) -> Answer<Opened> {
    match refusal(w, placeable, opener) {
        Some(Refusal::Open | Refusal::NoInventory) => return Ok(Opened::Refused),
        Some(Refusal::GuiBusy | Refusal::NotAPlayer) => {
            w.set_placeable_animation(placeable, CLOSED_ANIMATION);
            return Ok(Opened::Refused);
        }
        None => {}
    }
    let repo = w.placeable_repo(placeable)?;
    let has_items = !w.repo_ids(repo)?.is_empty();
    w.client_open_container(placeable, opener, has_items);
    w.post_event(opener, placeable, script_event::OPENED, None, &[]);
    if animate {
        w.set_placeable_animation(placeable, OPENED_ANIMATION);
    }
    w.set_placeable_inventory_open(placeable, true);
    Ok(Opened::Window { has_items })
}

/// `OpenInventory(opener, 0)`: [`open_inventory`] without the opened animation.
pub fn open_placeable<W: World + ?Sized>(w: &mut W, placeable: u32, opener: u32) -> Answer<Opened> {
    open_inventory(w, placeable, opener, false)
}

pub fn close_inventory<W: World + ?Sized>(w: &mut W, placeable: u32, opener: u32, take: bool) -> Answer<()> {
    if !w.placeable_inventory_open(placeable) {
        return Ok(());
    }
    if take && w.opener_is_player(opener) {
        let repo = w.placeable_repo(placeable)?;
        loop {
            let ids = w.repo_ids(repo)?;
            let Some(&last) = ids.last() else { break };
            remove_from_repository(w, repo, last)?;
            let base = w.item_base(last)?;
            let class = w.base_facts(base)?.need()?.item_type;
            if class == DATAPAD {
                let read = if w.is_transfer_locker(placeable) {
                    w.set_item_bit(last, READ_BIT);
                    true
                } else {
                    w.item_bit(last, READ_BIT)
                };
                if !read {
                    w.set_item_bit(last, READ_BIT);
                    w.datapad_message(last);
                }
            }
            let party = w.party_repo()?;
            let mut item = Some(last);
            add_item(w, party, &mut item, 1, 1, true)?;
            if let Some(kept) = item {
                crate::acquire::set_possessor(w, kept, opener, 1, 1, INVALID)?;
            }
        }
    }
    w.post_event(opener, placeable, script_event::CLOSED, None, &[]);
    w.set_placeable_animation(placeable, CLOSED_ANIMATION);
    w.set_placeable_inventory_open(placeable, false);
    // The repository's count is read only for a container that dies when empty.
    if w.placeable_has_inventory(placeable) && w.die_when_empty(placeable) {
        let repo = w.placeable_repo(placeable)?;
        if w.repo_ids(repo)?.is_empty() {
            w.set_placeable_useable(placeable, false);
            w.post_destroy(placeable, placeable);
        }
    }
    Ok(())
}

/// `CloseInventory(opener, take_all)`: [`close_inventory`].
pub fn close_placeable<W: World + ?Sized>(w: &mut W, placeable: u32, opener: u32, take_all: bool) -> Answer<()> {
    close_inventory(w, placeable, opener, take_all)
}

/// The loot window's give is tsl-actions'
/// this is its list: the items the window offers to put in, the party's repository's ids that
/// are not being deleted, in the repository's order.
pub fn give_list<W: World + ?Sized>(w: &W) -> Answer<Vec<u32>> {
    let party = w.party_repo()?;
    Ok(w.repo_ids(party)?.into_iter().filter(|&i| w.item_exists(i)).collect())
}

/// The container window's title strref by its state: the container's items
/// shown with `has_items` 1: 0x189; empty: 0x18a ("Container is Empty") or, for a placeable
/// whose `UseSearch` column (placeables.2da) is set, 0x1d462 ("Target's Inventory is empty").
/// The give view's title is 0x188.
pub fn title_strref(has_items: bool, use_search: bool) -> u32 {
    match (has_items, use_search) {
        (true, _) => 0x189,
        (false, false) => 0x18a,
        (false, true) => 0x1d462,
    }
}
