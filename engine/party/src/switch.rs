//! - `old` is the creature the server's first player's game object names ( of
//! `GetPlayerList`'s head), `area` the area it stands in; the controlled NPC is
//! `cur` (-1: the player's own character).
//! - **-1** (back to the player's own character): nothing when `cur` is -1 (answer 1). Else the
//! creature of NPC `cur` loses IsPC and and is written, a new creature
//! is made and loaded from "PC" with GAMEINPROGRESS: added (a failed load deletes it and
//! answers 0 with the directory still counted), `old`'s position and orientation are kept
//! NPC `cur`'s creature is removed and the new `cur` is -1.
//! - **an NPC**: not available, no creature (answer 0); already `cur`, answer 1. With `cur` -1
//! the player's creature is written as GAMEINPROGRESS:PC (a failed write answers 0); else the
//! player's creature (GetPlayerCreatureId) loses IsPC and and NPC `cur` is written.
//! The NPC's creature is GetNPCObject's without creation (it stays where it stands), else
//! with creation (then it takes `old`'s place); `old` fades out and is deleted (`cur` -1) or
//! NPC `cur`'s creature is removed.
//!
//! What the game dereferences without a test (`old`, the played NPC's creature, the player's
//! creature) is Left here: the game would crash.

use crate::members::{get_npc_object, remove_npc_from_party, remove_npc_object};
use crate::table::{add_game_in_progress, member, member_count, npc_available, npc_object, remove_game_in_progress, set_leader, set_solo_mode};
use crate::{Answer, INVALID, Left, Vec3, World, at, element, int, set_dword};

/// The template the player's own character is loaded from: GAMEINPROGRESS:PC once
/// the directory is added.
pub const PC_TEMPLATE: &[u8] = b"PC";

/// on the party table: the player plays NPC `npc`'s creature, or its own
/// character again for -1. 1 when it did (or already does), 0 when it can't.
pub fn switch_player_character<W: World + ?Sized>(w: &mut W, npc: i32) -> Answer<u32> {
    // : the first player's creature and its area (GetArea on a null creature
    // dereferences it).
    let old = w.first_player_object()?;
    if !w.creature_exists(old) {
        return Err(Left);
    }
    let area = w.area_of(old).unwrap_or(0);
    let mut new: Option<u32> = None;
    let mut placed = true;
    let mut position: Vec3 = [0.0; 3];
    let mut orientation: Vec3 = [0.0; 3];
    let cur = int(w, at::CONTROLLED);
    let mut new_cur = cur;
    if npc == -1 {
        if cur == -1 {
            return Ok(1);
        }
        let played = npc_object(w, cur);
        if !w.creature_exists(played) {
            return Err(Left);
        }
        w.set_is_pc(played, 0);
        w.set_player_controlled(played, 0);
        w.save_npc(cur);
        // Load the PC template BEFORE tearing down `played`; on failure restore `played` and
        // balance `GAME_IN_PROGRESS`.
        let made = w.new_creature()?;
        add_game_in_progress(w);
        if !w.load_creature_template(made, PC_TEMPLATE)? {
            remove_game_in_progress(w);
            w.delete_creature(made);
            w.set_is_pc(played, 1);
            w.set_player_controlled(played, 1);
            return Ok(0);
        }
        remove_game_in_progress(w);
        position = w.position(old);
        orientation = w.orientation(old);
        remove_npc_object(w, cur, 1);
        new = Some(made);
        new_cur = -1;
    } else if npc_available(w, npc) != 0 {
        if cur == npc {
            return Ok(1);
        }
        let old_pc_id = if cur == -1 {
            if !w.save_pc_file(old)? {
                return Ok(0);
            }
            None
        } else {
            let pc = w.player_creature();
            if !w.creature_exists(pc) {
                return Err(Left);
            }
            w.set_is_pc(pc, 0);
            w.set_player_controlled(pc, 0);
            w.save_npc(cur);
            Some(pc)
        };
        let found = get_npc_object(w, npc, 0, 1)?;
        if w.creature_exists(found) {
            new = Some(found);
            placed = false;
        } else {
            let made = get_npc_object(w, npc, 1, 1)?;
            new = w.creature_exists(made).then_some(made);
            position = w.position(old);
            orientation = w.orientation(old);
        }
        // Only tear down the old PC after verifying the new PC creature actually exists.
        if new.is_none() {
            if let Some(pc) = old_pc_id {
                w.set_is_pc(pc, 1);
                w.set_player_controlled(pc, 1);
            }
            return Ok(0);
        }
        if cur == -1 {
            w.fade_out(old);
            w.delete_creature(old);
        } else {
            remove_npc_object(w, cur, 1);
        }
        new_cur = npc;
    }
    // : no creature to switch to.
    let Some(new) = new else { return Ok(0) };
    w.clear_client_party();
    w.set_in_party(new, 1);
    w.set_is_pc(new, 1);
    w.set_player_controlled(new, 1);
    set_leader(w, INVALID);
    // : the party's items possessed by the new creature (the count re-read
    // each pass, the items from the table's repository).
    let repository = w.item_repository(new, 1)?;
    if repository != 0 {
        let mut i = 0u32;
        while i < w.repository_count(repository) {
            let item = w.party_item(i)?;
            if item != INVALID {
                w.set_item_possessor(item, new);
            }
            i += 1;
        }
    }
    if placed {
        w.add_to_area_plain(new, area, position);
        w.set_orientation(new, orientation);
    }
    w.set_first_player_object(new);
    w.set_player_game_object(new);
    // Remove every companion from MEMBERS (last first). If the newly controlled NPC was still
    // listed in MEMBERS, unlink it from the companion array WITHOUT stripping its effects or
    // deleting the active player creature!
    let mut i = member_count(w).wrapping_sub(1);
    while i >= 0 {
        let member = member(w, i);
        if member == new_cur {
            let mut j = i + 1;
            while j < member_count(w) {
                let next = crate::table::member(w, j);
                set_dword(w, element(at::MEMBERS, j - 1), next as u32);
                j += 1;
            }
            let count = member_count(w).wrapping_sub(1);
            set_dword(w, at::MEMBER_COUNT, count as u32);
            if count == 0 && int(w, at::SOLO_MODE) != 0 {
                set_solo_mode(w, 0, 0);
            }
        } else {
            remove_npc_from_party(w, member)?;
            remove_npc_object(w, member, 1);
        }
        i -= 1;
    }
    set_dword(w, at::CONTROLLED, new_cur as u32);
    Ok(1)
}
