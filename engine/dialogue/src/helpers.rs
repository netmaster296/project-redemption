//! CSWSDialog's remaining helpers, each as the engine runs it, over plain data or a small trait of
//! its own (the steps reach them as `Call`s: flow.rs's Journal, PlotXp, RemovePlayer, Unequip
//! UnequipHead; the client's readiness check, reaches the stunt lookups):
//!
//! What the client shows (the equipped items hidden or shown, the GUI's stunt models and
//! notices) comes back as requests ([`Look`], [`Teardown`]); a host performs them (tsl-sim's
//! viewer, the runtime adapter) or drops them.

use crate::model::{INVALID_OBJECT, Stunt};

/// A player in the conversation's list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Listed {
    pub player: u32,
    pub object: u32,
    pub language: u8,
}

pub fn remove_player(list: &mut Vec<Listed>, object: u32, multiplayer: bool, pc_speaker: &mut u32, language: &mut u8) -> bool {
    let Some(at) = list.iter().position(|p| p.object == object) else { return !list.is_empty() };
    let first = at == 0;
    if list.len() == 1 || (multiplayer && first) {
        return false;
    }
    let gone = list.remove(at);
    if gone.object == *pc_speaker
        && let Some(head) = list.first()
    {
        *pc_speaker = head.object;
        *language = head.language;
    }
    true
}

/// What reads and writes. Each creature's journal is CSWSCreature::GetJournal's.
pub trait QuestWorld {
    /// and its virtual +4 (the CSWSPlayer), GetGameObject and the
    /// object's virtual (AsSWSCreature): the player's creature, None at any null.
    fn player_creature(&mut self, player: u32) -> Option<u32>;
    /// GetWorldTimer's GetWorldTime: (day, time of day).
    fn world_time(&mut self) -> (u32, u32);
    /// : the quest's state in the creature's journal.
    fn state(&mut self, creature: u32, quest: &[u8]) -> i32;
    fn set_date(&mut self, creature: u32, quest: &[u8], day: u32);
    fn set_time(&mut self, creature: u32, quest: &[u8], time: u32);
    fn set_state(&mut self, creature: u32, quest: &[u8], entry: i32);
    /// : the experience of the quest's entry.
    fn entry_xp(&mut self, creature: u32, quest: &[u8]) -> i32;
    /// CServerExoApp::GetPartyTable is not null.
    fn has_party_table(&mut self) -> bool;
    /// : the party's experience, with its feedback.
    fn give_party_xp(&mut self, xp: i32);
    /// The in-game GUI's : the experience notice.
    fn notice_xp(&mut self, xp: i32);
    /// CSWSCreature::GetFaction's member ids (+0 the array, +4 the count, read once): None for
    /// no faction or a null array.
    fn faction_members(&mut self, creature: u32) -> Option<Vec<u32>>;
    /// CServerExoApp::GetCreatureByGameObjectID is not null.
    fn is_creature(&mut self, id: u32) -> bool;
}

pub fn journal_update(w: &mut dyn QuestWorld, quest: &[u8], entry: i32, player: u32) {
    if quest.is_empty() {
        return;
    }
    let Some(creature) = w.player_creature(player) else { return };
    let (day, time) = w.world_time();
    let update = |w: &mut dyn QuestWorld, c: u32, party: bool| {
        if w.state(c, quest) >= entry {
            return;
        }
        w.set_date(c, quest, day);
        w.set_time(c, quest, time);
        w.set_state(c, quest, entry);
        let xp = w.entry_xp(c, quest);
        if xp == 0 {
            return;
        }
        if party && w.has_party_table() {
            w.give_party_xp(xp);
        }
        w.notice_xp(xp);
    };
    update(w, creature, true);
    let Some(members) = w.faction_members(creature) else { return };
    for id in members {
        if id == creature || !w.is_creature(id) {
            continue;
        }
        update(w, id, false);
    }
}

pub fn plot_xp(row: i32, percent: f32, has_party_table: bool) -> Option<(i32, i32)> {
    if row == -1 || (percent as f64).partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) || !has_party_table {
        return None;
    }
    let scaled = (percent as f64 * 100.0) as f32;
    let up = (scaled as f64).ceil() as f32;
    Some((row, ftol(up as f64)))
}

fn ftol(x: f64) -> i32 {
    if x.is_nan() || x >= 2147483648.0 || x <= -2147483649.0 { i32::MIN } else { x.trunc() as i32 }
}

/// The client's objects as the unequip helpers see them.
pub trait ClientCreatures {
    /// CClientExoAppInternal::ServerToClientObjectId.
    fn client_id(&self, server: u32) -> u32;
    /// (the client object of an id) and its virtual (AsClientCreature): the
    /// creature's own id (+4), None when there is no object or it isn't a creature.
    fn creature(&self, client: u32) -> Option<u32>;
}

/// What the client's creatures are asked to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// CSWCCreature::HideEquippedItems (with two empty CResRefs) / HideEquippedHeadItem.
    HideItems(u32),
    HideHead(u32),
    /// CSWCCreature::ShowEquippedItems / (the head item shown).
    ShowItems(u32),
    ShowHead(u32),
}

pub fn unequip(list: &mut Vec<u32>, object: u32, head: bool, c: &dyn ClientCreatures) -> Option<Look> {
    if object == INVALID_OBJECT {
        return None;
    }
    let id = c.creature(c.client_id(object))?;
    if list.contains(&id) {
        return None;
    }
    list.insert(0, id);
    Some(if head { Look::HideHead(id) } else { Look::HideItems(id) })
}

pub fn restore(list: &[u32], head: bool, c: &dyn ClientCreatures) -> Vec<Look> {
    list.iter()
        .filter_map(|&id| c.creature(id).map(|_| if head { Look::ShowHead(id) } else { Look::ShowItems(id) }))
        .collect()
}

/// What the stunt lookups read of the dialogue and the world.
pub trait StuntWorld {
    fn players_empty(&self) -> bool;
    fn pc_speaker(&self) -> u32;
    fn owner(&self) -> u32;
    /// CClientExoAppInternal::ServerToClientObjectId.
    fn client_id(&mut self, server: u32) -> u32;
    /// CSWSObject::GetNearestObjectByName(name, 0.0) on `from` (speaker.rs's `nearest_by_name`).
    fn nearest_by_name(&mut self, from: u32, name: &[u8]) -> u32;
}

/// A participant's server object: "PLAYER" (strcmp, case kept) the PC speaker (the invalid
/// object when no player is listed); "OWNER" or "" the owner; any other name the nearest object
/// with it to `from`.
fn participant_object(w: &mut dyn StuntWorld, from: u32, name: &[u8]) -> u32 {
    if name == b"PLAYER" {
        if w.players_empty() { INVALID_OBJECT } else { w.pc_speaker() }
    } else if name == b"OWNER" || name.is_empty() {
        w.owner()
    } else {
        w.nearest_by_name(from, name)
    }
}

pub fn stunt_objects(w: &mut dyn StuntWorld, from: u32, stunts: &[Stunt]) -> Vec<(u32, [u8; 16])> {
    stunts
        .iter()
        .map(|s| {
            let server = participant_object(w, from, &s.participant);
            (w.client_id(server), s.model)
        })
        .collect()
}

pub fn stunt_participant(w: &mut dyn StuntWorld, index: i32, stunts: &[Stunt], owner_is_object: bool) -> (u32, bool) {
    if index < 0 || index as usize >= stunts.len() || !owner_is_object {
        return (INVALID_OBJECT, false);
    }
    let name = &stunts[index as usize].participant;
    let owner = w.owner();
    let looked_up = !(name.as_slice() == b"PLAYER" || name.as_slice() == b"OWNER" || name.is_empty());
    let server = participant_object(w, owner, name);
    (w.client_id(server), looked_up)
}

/// One step of ~CSWSDialog, in its order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Teardown {
    /// on the sound manager: the music the constructor ducked
    /// back, when the manager has its object.
    MusicBack,
    Emotions,
    Look(Look),
    /// CSWSDialog::Cleanup (life::cleanup).
    Cleanup,
    Lists,
}

pub fn destructor(emotions: bool, items: &[u32], heads: &[u32], c: &dyn ClientCreatures) -> Vec<Teardown> {
    let mut out = vec![Teardown::MusicBack];
    if emotions {
        out.push(Teardown::Emotions);
    }
    out.extend(restore(items, false, c).into_iter().map(Teardown::Look));
    out.extend(restore(heads, true, c).into_iter().map(Teardown::Look));
    out.push(Teardown::Cleanup);
    out.push(Teardown::Lists);
    out
}

pub fn constructor() -> (&'static [(u32, u32)], Music) {
    (&crate::life::CONSTRUCTOR, Music::Duck)
}

/// The sound manager's conversation music.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Music {
    Duck,
    Back,
}
