//! CSWPartyTable's small functions: the table's own fields (availability, membership, the NPCs'
//! creatures, selectability, influence, the leader, GetNextPC's walk, the galaxy map) and the few
//! that reach out a step (solo mode and UnstealthParty, the GAMEINPROGRESS: directory, the
//! level-up check, the puppets' owners).

use crate::{INVALID, NPCS, PUPPETS, Table, World, at, byte, dword, element, int, puppets_at, set_byte, set_dword};

pub fn npc_available<T: Table + ?Sized>(t: &T, npc: i32) -> u32 {
    if !(0..NPCS).contains(&npc) { 0 } else { dword(t, element(at::AVAILABLE, npc)) }
}

pub fn puppet_available<T: Table + ?Sized>(t: &T, puppet: i32) -> u32 {
    if !(0..PUPPETS).contains(&puppet) { 0 } else { dword(t, element(at::PUPPET_AVAILABLE, puppet)) }
}

pub fn influence<T: Table + ?Sized>(t: &T, npc: i32) -> u32 {
    if !(0..NPCS).contains(&npc) {
        0
    } else {
        let raw = dword(t, element(at::INFLUENCE, npc));
        if raw == u32::MAX { 50 } else { raw }
    }
}

/// : the influence set (0..12), clamped to `0..=100`; a value of 0 unlocks achievement 37.
pub fn set_influence<W: World + ?Sized>(w: &mut W, npc: i32, value: i32) {
    if (0..NPCS).contains(&npc) {
        let clamped = value.clamp(0, 100);
        set_dword(w, element(at::INFLUENCE, npc), clamped as u32);
        if clamped == 0 {
            w.achievement(0x25);
        }
    }
}

/// : how many NPCs are available (a byte count).
pub fn available_count<T: Table + ?Sized>(t: &T) -> u8 {
    let mut n = 0u8;
    for npc in 0..NPCS {
        if dword(t, element(at::AVAILABLE, npc)) != 0 {
            n = n.wrapping_add(1);
        }
    }
    n
}

pub fn set_npc_object<T: Table + ?Sized>(t: &mut T, npc: i32, id: u32) {
    if npc_available(t, npc) != 0 {
        set_dword(t, element(at::NPC_OBJECTS, npc), id);
    }
}

pub fn set_puppet_object<T: Table + ?Sized>(t: &mut T, puppet: i32, id: u32) {
    if (0..PUPPETS).contains(&puppet) && puppet_available(t, puppet) != 0 {
        set_dword(t, element(at::PUPPET_OBJECTS, puppet), id);
    }
}

/// The members' count (+0).
pub fn member_count<T: Table + ?Sized>(t: &T) -> i32 {
    int(t, at::MEMBER_COUNT)
}

/// The member at `index` (+8 + 4 * index, past the count too: the slot keeps what it last held;
/// in the two-member layout index 2 is the first puppet).
pub fn member<T: Table + ?Sized>(t: &T, index: i32) -> i32 {
    int(t, element(at::MEMBERS, index))
}

/// The NPC's creature as the game indexes it (no range check).
pub fn npc_object<T: Table + ?Sized>(t: &T, npc: i32) -> u32 {
    dword(t, element(at::NPC_OBJECTS, npc))
}

/// : the NPC is one of the members.
pub fn is_member<T: Table + ?Sized>(t: &T, npc: i32) -> bool {
    (0..member_count(t)).any(|i| member(t, i) == npc)
}

/// : the puppet is one of the party's puppets.
pub fn is_puppet_member<T: Table + ?Sized>(t: &T, puppet: i32) -> bool {
    (0..int(t, at::PUPPET_COUNT)).any(|i| int(t, element(puppets_at(t), i)) == puppet)
}

/// `CSWPartyTable::GetIsMember(id)`: the creature is an NPC's whose number is a member.
pub fn is_member_creature<T: Table + ?Sized>(t: &T, id: u32) -> bool {
    let Some(npc) = (0..NPCS).find(|&n| npc_object(t, n) == id) else { return false };
    (0..member_count(t)).any(|i| member(t, i) == npc)
}

pub fn is_npc_creature<T: Table + ?Sized>(t: &T, id: u32) -> bool {
    (0..NPCS).any(|n| npc_object(t, n) == id)
}

/// : the selectable byte of an available NPC, 0xff for one that isn't.
pub fn selectable<T: Table + ?Sized>(t: &T, npc: i32) -> u8 {
    if npc_available(t, npc) == 0 { 0xff } else { byte(t, at::SELECTABLE.wrapping_add(npc as isize as usize)) }
}

/// (SetNPCSelectability): for an available NPC.
pub fn set_selectable<T: Table + ?Sized>(t: &mut T, npc: i32, value: u8) {
    if npc_available(t, npc) != 0 {
        set_byte(t, at::SELECTABLE.wrapping_add(npc as isize as usize), value);
    }
}

/// : the NPC number whose creature it is, -1 for none (or OBJECT_INVALID).
pub fn npc_of<T: Table + ?Sized>(t: &T, id: u32) -> i32 {
    if id == INVALID {
        return -1;
    }
    (0..NPCS).find(|&n| npc_object(t, n) == id).unwrap_or(-1)
}

/// : the puppet number whose creature it is, -1 for none.
pub fn puppet_of<T: Table + ?Sized>(t: &T, id: u32) -> i32 {
    if id == INVALID {
        return -1;
    }
    (0..PUPPETS).find(|&p| dword(t, element(at::PUPPET_OBJECTS, p)) == id).unwrap_or(-1)
}

/// : every NPC's creature forgotten.
pub fn clear_npc_objects<T: Table + ?Sized>(t: &mut T) {
    for n in 0..NPCS {
        set_dword(t, element(at::NPC_OBJECTS, n), INVALID);
    }
}

/// : every puppet's creature forgotten.
pub fn clear_puppet_objects<T: Table + ?Sized>(t: &mut T) {
    for p in 0..PUPPETS {
        set_dword(t, element(at::PUPPET_OBJECTS, p), INVALID);
    }
}

pub fn clear_puppet_object<T: Table + ?Sized>(t: &mut T, puppet: i32) {
    if (0..PUPPETS).contains(&puppet) {
        set_dword(t, element(at::PUPPET_OBJECTS, puppet), INVALID);
    }
}

pub fn clear_npc_object<T: Table + ?Sized>(t: &mut T, npc: i32) {
    if (0..NPCS).contains(&npc) {
        set_dword(t, element(at::NPC_OBJECTS, npc), INVALID);
    }
}

/// `CSWPartyTable::GetIsLeader(id)`: the creature is the NPC the table names leader.
pub fn is_leader<T: Table + ?Sized>(t: &T, id: u32) -> bool {
    if id == INVALID {
        return false;
    }
    match (0..NPCS).find(|&n| npc_object(t, n) == id) {
        Some(n) => int(t, at::LEADER) == n,
        None => false,
    }
}

/// The leader's setter: -1, then the NPC number whose creature
/// it is.
pub fn set_leader<T: Table + ?Sized>(t: &mut T, id: u32) {
    set_dword(t, at::LEADER, u32::MAX);
    if id == INVALID {
        return;
    }
    if let Some(n) = (0..NPCS).find(|&n| npc_object(t, n) == id) {
        set_dword(t, at::LEADER, n as u32);
    }
}

/// (GetNextPC): the member at the cursor's creature, the cursor up one; INVALID
/// once the cursor reaches 2 (3 in the three-member layout; the count isn't checked: a slot past
/// it answers what it last held) or for a slot that holds no NPC number.
pub fn next_pc<T: Table + ?Sized>(t: &mut T) -> u32 {
    let cursor = int(t, at::NEXT_PC);
    if cursor >= crate::max_members(t) {
        return INVALID;
    }
    let npc = member(t, cursor);
    if !(0..NPCS).contains(&npc) {
        return INVALID;
    }
    let id = npc_object(t, npc);
    set_dword(t, at::NEXT_PC, cursor.wrapping_add(1) as u32);
    id
}

/// (RemoveAvailableNPC): an available NPC's flag cleared; whether it was.
pub fn remove_available<T: Table + ?Sized>(t: &mut T, npc: i32) -> bool {
    let available = npc_available(t, npc) != 0;
    if available {
        set_dword(t, element(at::AVAILABLE, npc), 0);
    }
    available
}

/// `CSWPartyTable::SetSoloMode(on, unstealth)`: off with `unstealth` set brings the
/// party out of stealth first.
pub fn set_solo_mode<W: World + ?Sized>(w: &mut W, on: u32, unstealth: u32) {
    if on == 0 && unstealth != 0 {
        unstealth_party(w, 0);
    }
    set_dword(w, at::SOLO_MODE, on);
}

/// `CSWPartyTable::UnstealthParty(param)`: the player's creature (the game object of
/// the player whose creature is the player creature) and each member's, out of stealth.
pub fn unstealth_party<W: World + ?Sized>(w: &mut W, param: u32) {
    let pc = w.player_creature();
    if let Some(object) = w.player_of(pc)
        && w.creature_exists(object)
    {
        w.stealth_off(object, param);
    }
    let mut i = 0u8;
    while (i as i32) < member_count(w) {
        let id = npc_object(w, member(w, i as i32));
        if w.creature_exists(id) {
            w.stealth_off(id, param);
        }
        i = i.wrapping_add(1);
    }
}

/// `CSWPartyTable::AddGameInProgress`: the first caller adds the directory.
pub fn add_game_in_progress<W: World + ?Sized>(w: &mut W) {
    if int(w, at::GAME_IN_PROGRESS) == 0 {
        w.game_in_progress_directory(true);
    }
    let n = int(w, at::GAME_IN_PROGRESS).wrapping_add(1);
    set_dword(w, at::GAME_IN_PROGRESS, n as u32);
}

/// `CSWPartyTable::RemoveGameInProgress`: the last caller removes it.
pub fn remove_game_in_progress<W: World + ?Sized>(w: &mut W) {
    let n = int(w, at::GAME_IN_PROGRESS).wrapping_sub(1);
    set_dword(w, at::GAME_IN_PROGRESS, n as u32);
    if n == 0 {
        w.game_in_progress_directory(false);
    }
}

pub fn reset_follow_state<W: World + ?Sized>(w: &mut W) {
    set_dword(w, at::FOLLOW_STATE, 0);
    w.follow_state_changed();
}

pub fn level_up_members<W: World + ?Sized>(w: &mut W) -> crate::Answer<()> {
    let mut i = 0;
    while i < member_count(w) {
        let id = npc_object(w, member(w, i));
        if w.creature_exists(id) && w.can_level_up(id)? {
            w.auto_level_up(id)?;
        }
        i += 1;
    }
    Ok(())
}

pub fn set_return_data<T: Table + ?Sized>(t: &mut T, a: u32, b: u32, c: u32) {
    set_dword(t, at::RETURN_DATA, a);
    set_dword(t, at::RETURN_DATA + 4, b);
    set_dword(t, at::RETURN_DATA + 8, c);
}

pub fn set_planet_selectable<T: Table + ?Sized>(t: &mut T, planet: u32, value: u32) {
    if planet < 0x10 {
        set_dword(t, at::GALAXY_SELECTABLE + 4 * planet as usize, value);
    }
}

pub fn planet_selectable<T: Table + ?Sized>(t: &T, planet: u32) -> u32 {
    if planet < 0x10 { dword(t, at::GALAXY_SELECTABLE + 4 * planet as usize) } else { 0 }
}

pub fn set_planet_available<T: Table + ?Sized>(t: &mut T, planet: u32, value: u32) {
    if planet < 0x10 {
        set_dword(t, at::GALAXY_PLANETS + 4 * planet as usize, value);
    }
}

pub fn planet_available<T: Table + ?Sized>(t: &T, planet: u32) -> u32 {
    if planet < 0x10 { dword(t, at::GALAXY_PLANETS + 4 * planet as usize) } else { 0 }
}

pub fn select_planet<T: Table + ?Sized>(t: &mut T, planet: i32) {
    if (0..0x10).contains(&planet) && dword(t, at::GALAXY_PLANETS + 4 * planet as usize) != 0 {
        set_dword(t, at::GALAXY_SELECTED, planet as u32);
    }
}
