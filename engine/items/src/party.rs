use crate::acquire::{add_item, item_repository, set_possessor};
use crate::{Answer, INVALID, World};

/// The id the party's items are given as their possessor by TransferInventory: the first
/// player character's.
pub const PLAYER_CHARACTER: u32 = 0x7fff_ffff;

/// (`this` the repository, 0): the count of new items is 0 and the list's
/// count 0 (the ids are dropped, the items stay what they are).
pub fn repo_clear<W: World + ?Sized>(w: &mut W, repo: W::Repo) {
    w.repo_clear(repo);
}

pub fn set_parent_id<W: World + ?Sized>(w: &mut W, repo: W::Repo, holder: u32) -> Answer<()> {
    w.set_repo_holder(repo, holder);
    for id in w.repo_ids(repo)? {
        if w.item_exists(id) {
            set_possessor(w, id, holder, 0, 0, INVALID)?;
        }
    }
    Ok(())
}

/// `CItemRepository::ClearItems`: the party's repository is
/// emptied when there is one, and the table's "party made" flag cleared
/// (UnloadModule, CreateParty).
pub fn clear_party_items<W: World + ?Sized>(w: &mut W) -> Answer<()> {
    if w.has_party_repo() {
        let repo = w.party_repo()?;
        repo_clear(w, repo);
    }
    w.clear_party_made();
    Ok(())
}

pub fn transfer_inventory<W: World + ?Sized>(w: &mut W, creature: u32) -> Answer<()> {
    let flag = w.party_flag(creature);
    w.set_in_party(creature, 0);
    let counters = w.own_counters(creature)?;
    w.add_party_counters(counters);
    let own = item_repository(w, creature, true)?;
    w.set_in_party(creature, flag);
    if !w.has_party_repo() {
        w.make_party_repo()?;
    }
    let party = w.party_repo()?;
    // The equip screen showing a party member makes the two lists one: the game would walk the
    // list it adds to.
    if party == own {
        return Err(crate::Left);
    }
    for id in w.repo_ids(own)? {
        if !w.item_exists(id) {
            continue;
        }
        set_possessor(w, id, PLAYER_CHARACTER, 0, 0, INVALID)?;
        let mut held = Some(id);
        add_item(w, party, &mut held, 1, 0, true)?;
    }
    repo_clear(w, own);
    Ok(())
}
