//! The faction is tsl-world's `factions::Faction` and the manager `factions::Manager` (whose
//! CFactionManager functions factions.rs holds); what the functions ask of the server's
//! creatures is the `Members` trait (reads) and `Host` (the writes and the messages, in the game's
//! order). legacy-hook's world/batch20.rs implements `Members` over game memory for the faction
//! script routines; tsl-sim's script_state.rs over its own objects.
//!
//! An answer of None means the adapter can't say, or the game's own code would fault there
//! (GetArmorClassVersus(0, 0) reads its attacker's combat round through a null pointer; the
//! average reputation divides by the member count; the least damaged member reads through a
//! member that isn't a creature): the caller leaves that call to the game.

use crate::factions::{Faction, Manager};

/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;

/// SendServerToPlayerParty_List's kinds as CSWSFaction sends them: the whole list to a member
/// (1), a member who joined (3), one who left (4, with OBJECT_INVALID).
pub const LIST_WHOLE: i32 = 1;
pub const LIST_JOINED: i32 = 3;
pub const LIST_LEFT: i32 = 4;

/// What the faction's functions read of the server's creatures. Each None: unsure (or the game
/// faults there); the caller declines.
pub trait Members {
    /// CServerExoApp::GetCreatureByGameObjectID(id) found a creature.
    fn creature(&self, id: u32) -> Option<bool>;
    /// CSWSCreatureStats::GetLevel(0), a byte.
    fn level(&self, id: u32) -> Option<u8>;
    /// CSWSCreatureStats : the experience.
    fn experience(&self, id: u32) -> Option<i32>;
    /// CSWSCreatureStats : the good/evil alignment (a short).
    fn good_evil(&self, id: u32) -> Option<i16>;
    /// CSWSCreatureStats: the class of each class slot ( the count, the class byte at
    /// + slot * 0x28).
    fn classes(&self, id: u32) -> Option<Vec<u8>>;
    /// CSWSCreatureStats : the player character flag.
    fn player_character(&self, id: u32) -> Option<i32>;
    /// CSWSCreature, which GetLeader and GetSingletonParty take as a player's creature
    /// (world.rs reads the same field as "dies only at -10").
    fn controlled(&self, id: u32) -> Option<i32>;
    /// CSWSCreatureStats (a float): the challenge rating, what makes an NPC faction's leader.
    fn challenge_rating(&self, id: u32) -> Option<f32>;
    /// The creature's virtual GetDead.
    fn dead(&self, id: u32) -> Option<bool>;
    /// CSWSCreature : the party member flag.
    fn party_member(&self, id: u32) -> Option<bool>;
    /// The virtual GetMaxHitPoints(1) (0x98) and GetCurrentHitPoints(0) (0x9c), shorts.
    fn max_hit_points(&self, id: u32) -> Option<i16>;
    fn current_hit_points(&self, id: u32) -> Option<i16>;
    /// CSWSObject::GetReputation(source, 0) on `target`'s creature.
    fn reputation(&self, target: u32, source: u32) -> Option<i32>;
    /// CSWSObject::GetArea on the creature is not null.
    fn has_area(&self, id: u32) -> Option<bool>;
    /// The creature's area's ClearLineOfSight(its position, `to`'s position, &point
    /// &object, OBJECT_INVALID, OBJECT_INVALID, 0, 0) == 1.
    fn line_of_sight(&self, from: u32, to: u32) -> Option<bool>;
}

/// The writes and messages of joining and leaving, in the game's order.
pub trait Host: Members {
    /// CSWSCreatureStats : the creature's faction index.
    fn faction_index(&self, id: u32) -> Option<i32>;
    fn set_faction_index(&mut self, id: u32, index: i32);
    /// CServerExoApp::GetClientObjectByObjectId(id): the client's player id (+4), None for none.
    fn client_player(&self, id: u32) -> Option<Option<u32>>;
    /// CSWSMessage::SendServerToPlayerParty_List(player, count, list, kind, id).
    fn send_party_list(&mut self, player: u32, list: &[u32], kind: i32, id: u32);
    /// CSWSMessage::SendServerToPlayerChat_Party(player, speaker, text).
    fn send_party_chat(&mut self, player: u32, speaker: u32, text: u32);
}

// --- the list --------------------------------------------------------------------------------------

/// CSWSFaction::GetMemberList: the member array and its count.
pub fn member_list(f: &Faction) -> (&[u32], i32) {
    (&f.members, f.members.len() as i32)
}

/// : whether `id` is a member.
pub fn is_member(f: &Faction, id: u32) -> bool {
    f.members.contains(&id)
}

/// CExoArrayList::Count(id): how many times the id is in the list.
fn count_of(f: &Faction, id: u32) -> usize {
    f.members.iter().filter(|&&m| m == id).count()
}

/// CExoArrayList<int>::remove: the first `id` taken out.
fn remove_first(list: &mut Vec<u32>, id: u32) {
    if let Some(i) = list.iter().position(|&m| m == id) {
        list.remove(i);
    }
}

/// the constructors' tail: the name emptied, the walk at 0 and "global" 1.
pub fn init(f: &mut Faction) {
    f.name.clear();
    f.next = 0;
    f.global = 1;
}

/// (GetFirstFactionMember / GetNextFactionMember's walk): from `from`, the first
/// member that is a creature whose player character flag is `pc`; the walk set past it. Only
/// with members and `from` below their count; OBJECT_INVALID otherwise (the walk untouched).
pub fn next_member<W: Members + ?Sized>(f: &mut Faction, w: &W, from: i32, pc: i32) -> Option<u32> {
    let count = f.members.len() as i32;
    if count > 0 && from < count {
        // A negative start reads before the list.
        if from < 0 {
            return None;
        }
        for i in from..count {
            let id = f.members[i as usize];
            if w.creature(id)? && w.player_character(id)? == pc {
                f.next = i + 1;
                return Some(id);
            }
        }
    }
    Some(INVALID)
}

/// CSWSFaction::GetLeader: none without a faction manager; a player faction's first
/// member whose creature is a player's; an NPC faction's member
/// with the largest challenge rating above 0.0, the first of equals.
pub fn leader<W: Members + ?Sized>(f: &Faction, manager: Option<&Manager>, w: &W) -> Option<u32> {
    let Some(manager) = manager else { return Some(INVALID) };
    if !manager.is_npc_faction(f.index) {
        for &id in &f.members {
            if w.creature(id)? && w.controlled(id)? != 0 {
                return Some(id);
            }
        }
        return Some(INVALID);
    }
    let mut best = 0.0f32;
    let mut leader = INVALID;
    for &id in &f.members {
        if w.creature(id)? {
            let weight = w.challenge_rating(id)?;
            if best < weight {
                best = weight;
                leader = id;
            }
        }
    }
    Some(leader)
}

/// CSWSFaction::GetSingletonParty: 1 unless a second member is a player's creature.
pub fn singleton_party<W: Members + ?Sized>(f: &Faction, w: &W) -> Option<bool> {
    let mut players = 0;
    for &id in &f.members {
        if w.creature(id)? && w.controlled(id)? != 0 {
            players += 1;
        }
        if players > 1 {
            return Some(false);
        }
    }
    Some(true)
}

/// CSWSFaction::TransferLeadership(to, by): when `by` is the leader, `to` is taken
/// out of the list and put first. Whether it was.
pub fn transfer_leadership<W: Members + ?Sized>(f: &mut Faction, manager: Option<&Manager>, w: &W, to: u32, by: u32) -> Option<bool> {
    let ok = leader(f, manager, w)? == by;
    if ok {
        remove_first(&mut f.members, to);
        f.members.insert(0, to);
    }
    Some(ok)
}

// --- the messages ----------------------------------------------------------------------------------

/// The players of the members' clients, in member order.
fn member_players<H: Host + ?Sized>(f: &Faction, h: &H) -> Option<Vec<(u32, u32)>> {
    let mut out = Vec::new();
    for &id in &f.members {
        if let Some(player) = h.client_player(id)? {
            out.push((id, player));
        }
    }
    Some(out)
}

/// CSWSFaction::SendChatMessage(speaker, text): to every member's client.
pub fn send_chat<H: Host + ?Sized>(f: &Faction, h: &mut H, speaker: u32, text: u32) -> Option<()> {
    for (_, player) in member_players(f, h)? {
        h.send_party_chat(player, speaker, text);
    }
    Some(())
}

/// : every member's client gets the whole list (kind 1) with its own id.
pub fn send_list<H: Host + ?Sized>(f: &Faction, h: &mut H) -> Option<()> {
    for (id, player) in member_players(f, h)? {
        h.send_party_list(player, &f.members, LIST_WHOLE, id);
    }
    Some(())
}

/// : every member's client is told of the new member (kind 3, with the
/// member's own id).
pub fn send_joined<H: Host + ?Sized>(f: &Faction, h: &mut H, joined: u32) -> Option<()> {
    for (id, player) in member_players(f, h)? {
        h.send_party_list(player, &[joined], LIST_JOINED, id);
    }
    Some(())
}

/// : every member's client is told who left (kind 4, OBJECT_INVALID).
pub fn send_left<H: Host + ?Sized>(f: &Faction, h: &mut H, left: u32) -> Option<()> {
    for (_, player) in member_players(f, h)? {
        h.send_party_list(player, &[left], LIST_LEFT, INVALID);
    }
    Some(())
}

// --- joining and leaving, over the manager -----------------------------------------------------------

impl Manager {
    fn faction_mut(&mut self, i: usize) -> Option<&mut Faction> {
        self.factions.as_mut()?.get_mut(i)?.as_mut()
    }

    fn faction_ref(&self, i: usize) -> Option<&Faction> {
        self.factions.as_ref()?.get(i)?.as_ref()
    }

    fn creature_faction<H: Host + ?Sized>(&self, h: &H, id: u32) -> Option<Option<usize>> {
        let index = h.faction_index(id)?;
        Some(self.faction(index)?.map(|_| index as usize))
    }

    /// CSWSFaction::CSWSFaction: an empty faction appended to the manager's list
    /// its index the list's last (an NPC faction more when above 0), then. Its
    /// index.
    pub fn new_faction(&mut self) -> Option<usize> {
        let mut f = Faction::default();
        init(&mut f);
        self.register(f)
    }

    pub fn new_player_faction<H: Host + ?Sized>(&mut self, h: &mut H, id: u32) -> Option<usize> {
        if let Some(old) = self.creature_faction(h, id)? {
            self.remove_member(h, old, id)?;
        }
        let mut f = Faction { members: vec![id], ..Faction::default() };
        let list = self.factions.as_mut()?;
        list.push(None);
        let index = list.len() - 1;
        f.index = index as i32;
        h.set_faction_index(id, f.index);
        init(&mut f);
        list[index] = Some(f);
        Some(index)
    }

    pub fn add_member<H: Host + ?Sized>(&mut self, h: &mut H, faction: usize, id: u32, quiet: bool) -> Option<()> {
        if !h.creature(id)? {
            return Some(());
        }
        let old = self.creature_faction(h, id)?;
        if is_member(self.faction_ref(faction)?, id) {
            return Some(());
        }
        if let Some(old) = old {
            self.remove_member(h, old, id)?;
        }
        if !quiet {
            let f = self.faction_ref(faction)?.clone();
            send_joined(&f, h, id)?;
        }
        let f = self.faction_mut(faction)?;
        if !f.members.contains(&id) {
            f.members.push(id);
        }
        let (index, members) = (f.index, f.members.clone());
        h.set_faction_index(id, index);
        if let Some(player) = h.client_player(id)? {
            h.send_party_list(player, &members, LIST_WHOLE, id);
        }
        Some(())
    }

    pub fn remove_member<H: Host + ?Sized>(&mut self, h: &mut H, faction: usize, id: u32) -> Option<()> {
        if !h.creature(id)? || count_of(self.faction_ref(faction)?, id) == 0 {
            return Some(());
        }
        remove_first(&mut self.faction_mut(faction)?.members, id);
        if h.controlled(id)? == 1 {
            let own = self.new_player_faction(h, id)?;
            let f = self.faction_ref(own)?.clone();
            send_list(&f, h)?;
        }
        let f = self.faction_ref(faction)?.clone();
        if f.members.is_empty() {
            if !self.is_npc_faction(f.index) && h.player_character(id)? == 1 {
                self.delete_faction(f.index)?;
            }
        } else {
            send_left(&f, h, id)?;
        }
        Some(())
    }

    /// CSWSFaction::AttemptRemove(id, by): only with two members or more, and only
    /// by the member itself or the leader. Whether it was removed.
    pub fn attempt_remove<H: Host + ?Sized>(&mut self, h: &mut H, faction: usize, id: u32, by: u32) -> Option<bool> {
        let f = self.faction_ref(faction)?;
        if f.members.len() < 2 {
            return Some(false);
        }
        if id != by && leader(f, Some(self), &*h)? != by {
            return Some(false);
        }
        self.remove_member(h, faction, id)?;
        Some(true)
    }
}

// --- the scans the faction routines push ---------------------------------------------------------------

/// The scans' visibility test: the creature `target` exists, `member`'s area does, and the line
/// between them is clear.
fn visible<W: Members + ?Sized>(w: &W, member: u32, target: u32) -> Option<bool> {
    if !w.creature(target)? || !w.has_area(member)? {
        return Some(false);
    }
    w.line_of_sight(member, target)
}

/// The extreme scans' step: a better value is taken when there is no target to see
/// (OBJECT_INVALID or `must_see` 0), else only when the target is visible from the member.
fn take<W: Members + ?Sized>(w: &W, member: u32, target: u32, must_see: i32) -> Option<bool> {
    if target == INVALID || must_see == 0 { Some(true) } else { visible(w, member, target) }
}

/// (GetFactionWeakestMember) and (GetFactionStrongestMember): the
/// member of the lowest (from 999) or highest (from 0) GetLevel(0), strictly, the first of
/// equals; OBJECT_INVALID for none.
pub fn level_extreme<W: Members + ?Sized>(f: &Faction, w: &W, target: u32, must_see: i32, highest: bool) -> Option<u32> {
    let mut best: i32 = if highest { 0 } else { 999 };
    let mut found = INVALID;
    for &id in &f.members {
        if !w.creature(id)? {
            continue;
        }
        let level = w.level(id)? as i32;
        let better = if highest { best < level } else { level < best };
        if better && take(w, id, target, must_see)? {
            best = level;
            found = id;
        }
    }
    Some(found)
}

/// (GetFactionMostDamagedMember, from -1, a member that isn't a creature
/// skipped) and (GetFactionLeastDamagedMember, from 999; it reads through a member
/// that isn't a creature: None): among the members not dead (GetDead) and not a party member at
/// 0 hit points or below, the largest or smallest GetMaxHitPoints(1) - GetCurrentHitPoints(0)
/// strictly.
pub fn damage_extreme<W: Members + ?Sized>(f: &Faction, w: &W, target: u32, must_see: i32, most: bool) -> Option<u32> {
    let mut best: i32 = if most { -1 } else { 999 };
    let mut found = INVALID;
    for &id in &f.members {
        if !w.creature(id)? {
            if most {
                continue;
            }
            return None;
        }
        if w.dead(id)? {
            continue;
        }
        let down = w.party_member(id)? && w.current_hit_points(id)? < 1;
        if down {
            continue;
        }
        let damage = w.max_hit_points(id)? as i32 - w.current_hit_points(id)? as i32;
        let better = if most { best < damage } else { damage < best };
        if better && take(w, id, target, must_see)? {
            best = damage;
            found = id;
        }
    }
    Some(found)
}

/// (GetFactionWorstAC) and (GetFactionBestAC): each creature member's
/// GetArmorClassVersus(0, 0), which reads the null attacker's combat round and
/// faults. OBJECT_INVALID without a creature member; None (the game's fault) with one.
pub fn armor_class_extreme<W: Members + ?Sized>(f: &Faction, w: &W) -> Option<u32> {
    for &id in &f.members {
        if w.creature(id)? {
            return None;
        }
    }
    Some(INVALID)
}

/// (GetFactionGold): each member looked up, nothing summed: 0.
pub fn gold<W: Members + ?Sized>(f: &Faction, w: &W) -> Option<i32> {
    for &id in &f.members {
        w.creature(id)?;
    }
    Some(0)
}

/// (GetFactionAverageReputation): how the creature `target` regards each member
/// (GetReputation on the target's creature, 0 summed when the target isn't one), divided by the
/// member count (None for no members: the game divides by zero), clamped to 0..=100.
pub fn average_reputation<W: Members + ?Sized>(f: &Faction, w: &W, target: u32) -> Option<i32> {
    let mut sum = 0i32;
    if w.creature(target)? {
        for &id in &f.members {
            sum = sum.wrapping_add(w.reputation(target, id)?);
        }
    }
    let count = f.members.len() as i32;
    if count == 0 {
        return None;
    }
    Some(sum.wrapping_div(count).clamp(0, 100))
}

/// (GetFactionAverageGoodEvilAlignment): each creature member's alignment as a
/// category (good/evil below 41: 3, dark side; below 60: 1, neutral; else 2, light side) summed
/// no members: 1; one: the sum; more: the integer average as a float, 1 when it is 2.5 (never)
/// else 3 when |avg - 3.0| <= |avg - 2.0| (both rounded to floats), else 2.
pub fn average_good_evil<W: Members + ?Sized>(f: &Faction, w: &W) -> Option<i32> {
    let mut sum = 0i32;
    for &id in &f.members {
        if !w.creature(id)? {
            continue;
        }
        let ge = w.good_evil(id)? as i32;
        let category: u8 = if ge <= 0x28 {
            3
        } else if ge < 0x3c {
            1
        } else {
            2
        };
        sum = sum.wrapping_add(category as i32);
    }
    let count = f.members.len() as i32;
    if count < 1 {
        return Some(1);
    }
    if count == 1 {
        return Some(sum);
    }
    // fild of the quotient, stored as a float; fsub of the doubles 2.0 and 3.0, each stored as a
    // float before _fabs, whose result is stored as a float too.
    let avg = sum.wrapping_div(count) as f32;
    if avg as f64 == 2.5 {
        return Some(1);
    }
    let to_two = ((avg as f64 - 2.0) as f32 as f64).abs() as f32;
    let to_three = ((avg as f64 - 3.0) as f32 as f64).abs() as f32;
    Some(if to_three as f64 <= to_two as f64 { 3 } else { 2 })
}

/// (GetFactionAverageLevel): the creature members' GetLevel(0) summed, divided by
/// the member count; 0 without members.
pub fn average_level<W: Members + ?Sized>(f: &Faction, w: &W) -> Option<i32> {
    let mut sum = 0i32;
    for &id in &f.members {
        if w.creature(id)? {
            sum = sum.wrapping_add(w.level(id)? as i32);
        }
    }
    let count = f.members.len() as i32;
    Some(if count < 1 { 0 } else { sum.wrapping_div(count) })
}

/// (GetFactionAverageXP): the creature members' experience summed
/// divided by the member count; 0 without members.
pub fn average_experience<W: Members + ?Sized>(f: &Faction, w: &W) -> Option<i32> {
    let mut sum = 0i32;
    for &id in &f.members {
        if w.creature(id)? {
            sum = sum.wrapping_add(w.experience(id)?);
        }
    }
    let count = f.members.len() as i32;
    Some(if count < 1 { 0 } else { sum.wrapping_div(count) })
}

/// (GetFactionMostFrequentClass): for each class slot of each creature member, the
/// slots of every creature member holding that class are counted onto one running total (never
/// reset between candidates), and the candidate is taken whenever that total passes the best
/// one: so the last candidate with any match. 0 without one.
pub fn most_frequent_class<W: Members + ?Sized>(f: &Faction, w: &W) -> Option<i32> {
    let mut best = 0i32;
    let mut total = 0i32;
    let mut class = 0i32;
    for &id in &f.members {
        if !w.creature(id)? {
            continue;
        }
        for candidate in w.classes(id)? {
            for &other in &f.members {
                if !w.creature(other)? {
                    continue;
                }
                total += w.classes(other)?.iter().filter(|&&c| c == candidate).count() as i32;
            }
            if best < total {
                best = total;
                class = candidate as i32;
            }
        }
    }
    Some(class)
}

/// What CSWSFaction::InviteMember asks and does (srv-cre-script-routines-party-journal-items).
pub trait Invite {
    /// CServerExoApp::GetCreatureByGameObjectID(id) is not null.
    fn creature(&self, id: u32) -> bool;
    fn set_pending(&mut self, creature: u32, value: u32);
    /// The creature's (who invited it).
    fn set_inviter(&mut self, creature: u32, inviter: u32);
    /// CSWSCreature::AddToInvitationsOffered(invited) on the inviter (tsl-party formation.rs
    /// `add_offered`).
    fn add_offered(&mut self, inviter: u32, invited: u32);
}

pub fn invite_member<H: Invite + ?Sized>(h: &mut H, invited: u32, inviter: u32) -> bool {
    if h.creature(invited) {
        h.set_pending(invited, 1);
        h.set_inviter(invited, inviter);
    }
    if !h.creature(inviter) {
        return false;
    }
    h.add_offered(inviter, invited);
    true
}

#[cfg(test)]
#[path = "faction_tests.rs"]
mod tests;
