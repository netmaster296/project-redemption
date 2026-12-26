use crate::table::{
    add_game_in_progress, is_member, is_puppet_member, member, member_count, npc_available, npc_object, puppet_available, remove_game_in_progress, set_solo_mode,
};
use crate::xp::{add_experience, ftol};
use crate::{Answer, INVALID, NPCS, Need, PUPPETS, Row, TwoDa, Vec3, World, at, dword, element, int, max_members, puppets_at, set_dword};

/// The safe location's search radius when a member is put into the area.
pub const SPAWN_SAFE_RADIUS: f32 = 20.0;
/// The AI level an NPC's new creature gets.
pub const NPC_AI_LEVEL: i32 = 3;

fn puppet_count<W: World + ?Sized>(w: &W) -> i32 {
    int(w, at::PUPPET_COUNT)
}

fn puppet<W: World + ?Sized>(w: &W, index: i32) -> i32 {
    int(w, element(puppets_at(w), index))
}

fn puppet_object<W: World + ?Sized>(w: &W, p: i32) -> u32 {
    dword(w, element(at::PUPPET_OBJECTS, p))
}

/// AddNPCToParty's refusal of a member past the cap: the game's `count == 2`; with the
/// three-member layout the runtime patches the test to `count >= cap` (a closed third slot, cap 2
/// then also refuses a table that holds three), so a stray fourth can't write over the puppets.
fn members_full<W: World + ?Sized>(w: &W) -> bool {
    let (count, cap) = (member_count(w), w.add_cap().min(max_members(w)));
    if max_members(w) > 2 { count >= cap } else { count == cap }
}

/// `CSWPartyTable::GetNPCObject(npc, create, raise)`: an available NPC's creature
/// or with `create` a new one from GAMEINPROGRESS:AVAILNPC<npc> (none: INVALID, and the
/// GAMEINPROGRESS: count stays up, as the game leaves it); a new creature at 0 hit points or less
/// is raised when `raise` is set; it gets AI level 3. INVALID for an NPC that isn't available.
pub fn get_npc_object<W: World + ?Sized>(w: &mut W, npc: i32, create: u32, raise: u32) -> Answer<u32> {
    if npc_available(w, npc) == 0 {
        return Ok(INVALID);
    }
    let id = npc_object(w, npc);
    if id != INVALID {
        return Ok(id);
    }
    if create == 0 {
        return Ok(INVALID);
    }
    add_game_in_progress(w);
    let Some(id) = w.load_npc_creature(npc)? else { return Ok(INVALID) };
    remove_game_in_progress(w);
    if raise != 0 && w.current_hit_points(id)? < 1 {
        w.set_raised(id);
        w.apply_resurrection(id);
    }
    set_dword(w, element(at::NPC_OBJECTS, npc), id);
    w.set_ai_level(id, NPC_AI_LEVEL);
    Ok(id)
}

pub fn get_puppet_object<W: World + ?Sized>(w: &mut W, p: i32, create: u32, raise: u32) -> Answer<u32> {
    if puppet_available(w, p) == 0 {
        return Ok(INVALID);
    }
    let id = puppet_object(w, p);
    if id != INVALID {
        return Ok(id);
    }
    if create == 0 {
        return Ok(INVALID);
    }
    add_game_in_progress(w);
    let Some(id) = w.load_puppet_creature(p)? else { return Ok(INVALID) };
    remove_game_in_progress(w);
    if raise != 0 && w.current_hit_points(id)? < 1 {
        w.set_raised(id);
        w.apply_resurrection(id);
    }
    set_dword(w, element(at::PUPPET_OBJECTS, p), id);
    Ok(id)
}

/// (AddPartyMember's): the NPC joins (not into a table of two, not an NPC
/// that isn't available, a creature that isn't there, an NPC that is a member or a creature that
/// is another NPC's): its number appended, its creature, the client's and the server's
/// SetInParty(1), TransferInventory and ForceEquipClothing; the first member of a party whose
/// player is in stealth puts it in solo mode; then the alignment and the creature's puppet (made
/// where it stands and added). 1 when it joined.
pub fn add_npc_to_party<W: World + ?Sized>(w: &mut W, npc: i32, id: u32) -> Answer<u32> {
    if members_full(w) || npc_available(w, npc) == 0 || !w.creature_exists(id) {
        return Ok(0);
    }
    if (0..member_count(w)).any(|i| member(w, i) == npc) {
        return Ok(0);
    }
    if (0..NPCS).any(|n| n != npc && npc_object(w, n) == id) {
        return Ok(0);
    }
    let count = member_count(w);
    set_dword(w, element(at::MEMBERS, count), npc as u32);
    set_dword(w, element(at::NPC_OBJECTS, npc), id);
    let client = w.client_creature_exists(id);
    let server = w.creature_exists(id);
    if client {
        w.client_set_in_party(id, 1);
    }
    if server {
        w.set_in_party(id, 1);
        w.transfer_inventory(id);
        w.force_equip_clothing(id);
    }
    if member_count(w) == 0 {
        let pc = w.player_creature();
        if w.creature_exists(pc) && w.stealth_mode(pc) == 1 {
            set_solo_mode(w, 1, 1);
        }
    }
    let count = member_count(w).wrapping_add(1);
    set_dword(w, at::MEMBER_COUNT, count as u32);
    w.update_alignment(id);
    let p = w.assigned_puppet(id);
    if p != -1 {
        let (position, orientation) = (w.position(id), w.orientation(id));
        let made = spawn_puppet(w, p, 1, position, orientation, 1)?;
        add_puppet(w, p, made)?;
    }
    Ok(1)
}

/// : the puppet joins (as AddNPCToParty: two at most, available, there
/// not a member, not another's), the client creature's and.
pub fn add_puppet<W: World + ?Sized>(w: &mut W, p: i32, id: u32) -> Answer<u32> {
    if puppet_count(w) == 2 || puppet_available(w, p) == 0 || !w.creature_exists(id) {
        return Ok(0);
    }
    if (0..puppet_count(w)).any(|i| puppet(w, i) == p) {
        return Ok(0);
    }
    if (0..PUPPETS).any(|q| q != p && puppet_object(w, q) == id) {
        return Ok(0);
    }
    let count = puppet_count(w);
    set_dword(w, element(puppets_at(w), count), p as u32);
    set_dword(w, element(at::PUPPET_OBJECTS, p), id);
    let client = w.client_creature_exists(id);
    let server = w.creature_exists(id);
    if client {
        w.client_puppet_in_party(id);
    }
    if server {
        w.set_puppet_in_party(id, 1);
    }
    set_dword(w, at::PUPPET_COUNT, count.wrapping_add(1) as u32);
    Ok(1)
}

/// (RemovePartyMember's): an available NPC leaves a party that has members. Its
/// creature (when there is one) loses its effects, its puppet leaves and goes, and it is written
/// to GAMEINPROGRESS; its number leaves the members (the slots after it move up; the last keeps
/// its old value) and a party left empty leaves solo mode. 1 when it was a member.
pub fn remove_npc_from_party<W: World + ?Sized>(w: &mut W, npc: i32) -> Answer<u32> {
    if member_count(w) <= 0 || npc_available(w, npc) == 0 {
        return Ok(0);
    }
    let id = get_npc_object(w, npc, 0, 1)?;
    if w.creature_exists(id) {
        w.remove_effects(id);
        let p = w.assigned_puppet(id);
        if p != -1 && is_puppet_member(w, p) {
            remove_puppet(w, p)?;
            remove_puppet_object(w, p, 1);
        }
        w.save_npc(npc);
    }
    let mut i = 0;
    while i < member_count(w) {
        if npc == member(w, i) {
            let mut j = i + 1;
            while j < member_count(w) {
                let next = member(w, j);
                set_dword(w, element(at::MEMBERS, j - 1), next as u32);
                j += 1;
            }
            let count = member_count(w).wrapping_sub(1);
            set_dword(w, at::MEMBER_COUNT, count as u32);
            if count == 0 && int(w, at::SOLO_MODE) != 0 {
                set_solo_mode(w, 0, 0);
            }
            return Ok(1);
        }
        i += 1;
    }
    Ok(0)
}

/// : an available puppet leaves (its creature's effects, - a
/// second time when it has a client creature - and its file), its number out of the list.
pub fn remove_puppet<W: World + ?Sized>(w: &mut W, p: i32) -> Answer<u32> {
    if puppet_available(w, p) == 0 {
        return Ok(0);
    }
    let id = get_puppet_object(w, p, 0, 1)?;
    if w.creature_exists(id) {
        w.remove_effects(id);
        w.set_puppet_in_party(id, 0);
        if w.client_creature_exists(id) {
            w.set_puppet_in_party(id, 0);
        }
        w.save_puppet(p);
    }
    let mut i = 0;
    while i < puppet_count(w) {
        if p == puppet(w, i) {
            let mut j = i + 1;
            while j < puppet_count(w) {
                let next = puppet(w, j);
                set_dword(w, element(puppets_at(w), j - 1), next as u32);
                j += 1;
            }
            let count = puppet_count(w).wrapping_sub(1);
            set_dword(w, at::PUPPET_COUNT, count as u32);
            return Ok(1);
        }
        i += 1;
    }
    Ok(0)
}

/// (RemoveNPCFromPartyToBase's): an NPC that isn't a member loses its
/// creature: [npc] = INVALID, the client creature faded out (with `fade`), the client's
/// future leader forgotten when it was that creature, the creature deleted. 1 when there was one.
pub fn remove_npc_object<W: World + ?Sized>(w: &mut W, npc: i32, fade: u32) -> u32 {
    if !(0..NPCS).contains(&npc) || is_member(w, npc) {
        return 0;
    }
    let id = npc_object(w, npc);
    let exists = w.creature_exists(id);
    set_dword(w, element(at::NPC_OBJECTS, npc), INVALID);
    if !exists {
        return 0;
    }
    if fade != 0 {
        w.fade_out(id);
    }
    if w.future_leader() == id {
        w.clear_future_leader();
    }
    w.delete_creature(id);
    1
}

pub fn remove_puppet_object<W: World + ?Sized>(w: &mut W, p: i32, fade: u32) -> u32 {
    if !(0..PUPPETS).contains(&p) || is_puppet_member(w, p) {
        return 0;
    }
    let id = puppet_object(w, p);
    let exists = w.creature_exists(id);
    set_dword(w, element(at::PUPPET_OBJECTS, p), INVALID);
    if !exists {
        return 0;
    }
    if fade != 0 {
        w.fade_out(id);
    }
    w.delete_creature(id);
    1
}

/// Where a member is put into the area: its actions cleared, using the given position and
/// orientation or its own, moved by ComputeSafeLocation within 20 m. If the target point is
/// outside any named room, falls back to the player's position (and ComputeSafeLocation there)
/// rather than stranding the companion at world origin `(0, 0, 0)`.
fn place<W: World + ?Sized>(w: &mut W, id: u32, given: u32, position: Vec3, orientation: Vec3) -> Answer<()> {
    w.clear_all_actions(id);
    let area = w.module_area().need()?;
    let (from, facing) = if given == 0 { (w.position(id), w.orientation(id)) } else { (position, orientation) };
    let mut out = from;
    if w.in_room(area, from)? {
        w.area_safe_location(area, from, SPAWN_SAFE_RADIUS, id, &mut out)?;
    } else {
        let pc = w.player_creature();
        if pc != INVALID && pc != id && w.creature_exists(pc) {
            let pc_pos = w.position(pc);
            out = pc_pos;
            if w.in_room(area, pc_pos)? {
                w.area_safe_location(area, pc_pos, SPAWN_SAFE_RADIUS, id, &mut out)?;
            } else {
                w.safe_location(pc_pos, SPAWN_SAFE_RADIUS, id, &mut out)?;
            }
        } else {
            w.safe_location(from, SPAWN_SAFE_RADIUS, id, &mut out)?;
        }
    }
    w.add_to_area(id, area, out);
    w.set_orientation(id, facing);
    Ok(())
}

/// npc.2da's PercentXP for the NPC: whether the row has a positive value, the value the read
/// left, and the scale (1.0 without one).
fn percent_xp<W: World + ?Sized>(w: &W, npc: i32) -> Answer<(i32, f32)> {
    let mut value = 0i32;
    let found = w.twoda_int(TwoDa::Npc, Row::Index(npc), "PercentXP", &mut value)?;
    let scale = if found && value > 0 { (value as f64 / 100.0) as f32 } else { 1.0 };
    Ok((value, scale))
}

/// (CreateParty's and SpawnAvailableNPC's):
/// the NPC's creature (GetNPCObject, made when there is none) in the player's faction, put into
/// the area (`given`: at `position` facing `orientation`, else where it stands), and caught up
/// with the party: when its experience less JoiningXP is below the pool times its PercentXP, it
/// gets the pool less its experience's share back (and the automatic level up the client option
/// asks for). Its id (INVALID when there is none).
pub fn spawn_npc<W: World + ?Sized>(w: &mut W, npc: i32, given: u32, position: Vec3, orientation: Vec3, raise: u32) -> Answer<u32> {
    let id = get_npc_object(w, npc, 1, raise)?;
    if !w.creature_exists(id) {
        return Ok(id);
    }
    let pc = w.player_creature();
    if w.creature_exists(pc) {
        w.join_player_faction(id);
    }
    place(w, id, given, position, orientation)?;
    let (value, scale) = percent_xp(w, npc)?;
    let have = w.experience(id).wrapping_sub(w.joining_xp(id)) as i32;
    let pool = int(w, at::XP_POOL);
    let target = ftol(pool as f64 * scale as f64);
    if have < target {
        let divisor = if value > 0 { value as f64 } else { 100.0 };
        let ratio = have as f64 / divisor * 100.0;
        let share = if ratio.is_finite() { ftol(ratio) } else { 0 };
        let grant = pool.saturating_sub(share).max(0);
        if grant > 0 {
            add_experience(w, id, grant)?;
        }
        if w.auto_level_option() && w.can_level_up(id)? {
            w.auto_level_up(id)?;
        }
    }
    w.update_alignment(id);
    Ok(id)
}

/// : the puppet's creature put into the
/// area as puts an NPC's (no faction, no experience).
pub fn spawn_puppet<W: World + ?Sized>(w: &mut W, p: i32, given: u32, position: Vec3, orientation: Vec3, raise: u32) -> Answer<u32> {
    let id = get_puppet_object(w, p, 1, raise)?;
    if !w.creature_exists(id) {
        return Ok(id);
    }
    place(w, id, given, position, orientation)?;
    Ok(id)
}

/// (AddAvailableNPCByObject's): an NPC that isn't available yet becomes
/// so with this creature's data: its inventory to the party, its experience set against the pool
/// (JoiningXP 0; AddExperience of the pool times PercentXP, or of the levels' total less that when
/// the levels are worth more), the player's faction, movement rate 0, its alignment, and the
/// creature written as GAMEINPROGRESS:AVAILNPC<npc> (the write's answer).
pub fn add_available_npc<W: World + ?Sized>(w: &mut W, npc: i32, id: u32) -> Answer<u32> {
    if !(0..NPCS).contains(&npc) || !w.creature_exists(id) || npc_available(w, npc) != 0 {
        return Ok(0);
    }
    set_dword(w, element(at::AVAILABLE, npc), 1);
    w.transfer_inventory(id);
    let mut levels = 0i32;
    let (_, scale) = percent_xp(w, npc)?;
    let pool = int(w, at::XP_POOL);
    let target = ftol(pool as f64 * scale as f64);
    let mut l = 1i32;
    while l <= w.level(id)? as i32 {
        levels = (l - 1).wrapping_mul(1000).wrapping_add(levels);
        l += 1;
    }
    w.set_joining_xp(id, 0);
    if levels <= target {
        add_experience(w, id, target)?;
    } else {
        add_experience(w, id, levels.wrapping_sub(target))?;
    }
    let pc = w.player_creature();
    if w.creature_exists(pc) {
        w.join_player_faction(id);
    }
    w.set_movement_rate(id, 0);
    w.update_alignment(id);
    w.save_npc_file(npc, id)
}

/// : a puppet made available (its faction 0x17, movement rate 6, the
/// file AVAILPUP<n>).
pub fn add_available_puppet<W: World + ?Sized>(w: &mut W, p: i32, id: u32) -> Answer<u32> {
    if !(0..PUPPETS).contains(&p) || !w.creature_exists(id) || puppet_available(w, p) != 0 {
        return Ok(0);
    }
    set_dword(w, element(at::PUPPET_AVAILABLE, p), 1);
    w.join_puppet_faction(id);
    w.set_movement_rate(id, 6);
    w.save_puppet_file(p, id)
}

/// (AddAvailableNPCByTemplate's): a creature loaded from the template
/// for, deleted after. 0 for an NPC out of range or available already, or a template
/// that doesn't load.
pub fn add_available_npc_by_template<W: World + ?Sized>(w: &mut W, npc: i32, template: &[u8]) -> Answer<u32> {
    if !(0..NPCS).contains(&npc) || npc_available(w, npc) != 0 {
        return Ok(0);
    }
    let Some(id) = w.load_template_creature(template)? else { return Ok(0) };
    let answer = add_available_npc(w, npc, id)?;
    w.delete_creature(id);
    Ok(answer)
}

/// : the same for a puppet.
pub fn add_available_puppet_by_template<W: World + ?Sized>(w: &mut W, p: i32, template: &[u8]) -> Answer<u32> {
    if !(0..PUPPETS).contains(&p) || puppet_available(w, p) != 0 {
        return Ok(0);
    }
    let Some(id) = w.load_template_creature(template)? else { return Ok(0) };
    let answer = add_available_puppet(w, p, id)?;
    w.delete_creature(id);
    Ok(answer)
}

/// (AssignPUP): the NPC's creature takes the puppet
/// both must be available. 1 when it did.
pub fn assign_puppet<W: World + ?Sized>(w: &mut W, p: i32, npc: i32) -> Answer<u32> {
    if !(0..PUPPETS).contains(&p) || !(0..NPCS).contains(&npc) || npc_available(w, npc) == 0 || puppet_available(w, p) == 0 {
        return Ok(0);
    }
    let id = get_npc_object(w, npc, 0, 1)?;
    if !w.creature_exists(id) {
        return Ok(0);
    }
    w.set_assigned_puppet(id, p);
    Ok(1)
}

/// : the creature the puppet is assigned to - a member's (the first two slots
/// that hold an NPC number; three in the three-member layout) or the player's. None for none (or a puppet out of range).
pub fn puppet_owner<W: World + ?Sized>(w: &mut W, p: i32) -> Answer<Option<u32>> {
    if !(0..PUPPETS).contains(&p) {
        return Ok(None);
    }
    for i in 0..max_members(w) {
        let npc = member(w, i);
        if npc != -1 {
            let id = get_npc_object(w, npc, 0, 1)?;
            if w.creature_exists(id) && w.assigned_puppet(id) == p {
                return Ok(Some(id));
            }
        }
    }
    let pc = w.player_creature();
    Ok((w.creature_exists(pc) && w.assigned_puppet(pc) == p).then_some(pc))
}

/// `CSWPartyTable::CreateParty`, once per module: the controlled NPC's slot
/// takes the player's creature; each member's creature made and put where it stands
/// and SetInParty(1) on the client's and the
/// server's; each puppet likewise; the party's inventory from INVENTORY; the player's and each
/// NPC's creature TransferInventory (the player's name kept for the party when it has none), then
/// ForceEquipClothing.
pub fn create_party<W: World + ?Sized>(w: &mut W) -> Answer<()> {
    if dword(w, at::CREATED) != 0 {
        return Ok(());
    }
    add_game_in_progress(w);
    let raise = (!w.load_from_save_game()) as u32;
    let controlled = int(w, at::CONTROLLED);
    if controlled != -1 {
        let pc = w.player_creature();
        set_dword(w, element(at::NPC_OBJECTS, controlled), pc);
    }
    let mut i = 0u32;
    while i < dword(w, at::MEMBER_COUNT) {
        let id = w.spawn_member(member(w, i as i32), raise)?;
        let client = w.client_creature_exists(id);
        let server = w.creature_exists(id);
        if client {
            w.client_set_in_party(id, 1);
        }
        if server {
            w.set_in_party(id, 1);
        }
        i += 1;
    }
    let mut i = 0u32;
    while i < dword(w, at::PUPPET_COUNT) {
        let id = w.spawn_member_puppet(puppet(w, i as i32), raise)?;
        let client = w.client_creature_exists(id);
        let server = w.creature_exists(id);
        if client {
            w.client_puppet_in_party(id);
        }
        if server {
            w.set_puppet_in_party(id, 1);
        }
        i += 1;
    }
    w.load_party_inventory()?;
    remove_game_in_progress(w);
    let pc = w.player_creature();
    if w.creature_exists(pc) {
        w.transfer_inventory(pc);
        w.fill_pc_name(pc);
    }
    for n in 0..NPCS {
        let id = npc_object(w, n);
        if w.creature_exists(id) {
            w.transfer_inventory(id);
        }
    }
    let pc = w.player_creature();
    if w.creature_exists(pc) {
        w.force_equip_clothing(pc);
    }
    for n in 0..NPCS {
        let id = npc_object(w, n);
        if w.creature_exists(id) {
            w.force_equip_clothing(id);
        }
    }
    set_dword(w, at::CREATED, 1);
    Ok(())
}
