//! Levelling up on the simulation's creatures through tsl-rules' lift (rules/src/levelup.rs
//! "Level up: the writes"): the player's level-up message (29/0, read by
//! tsl-net's `toserver::levelup`) as HandlePlayerToServerLevelUpMessage handles it, and the
//! automatic level up. The writes are made on the area's creatures through
//! tsl-world's RulesView (levelup_view.rs); the game functions the level up calls come back as
//! `LevelCall`s, carried out here where the simulation has them:
//! - the module's level-up event (CScriptEvent 0x25 at time 0: the module's OnPlrLvlUp, the
//! creature as GetPCLevellingUp's record)
//! - the feedback message is kept with the report (`feedback`)
//! - UpdateCombatInformation, (each party NPC's update), the Steam achievements
//! UnequipItem and the client's notice are reported, not modelled.
//!
//! The experience a level needs comes from `grant_experience`: SetExperience(xp, 0)'s write
//! the levels SetExperience itself takes from the stats' list
//! (tsl-party's `set_experience`) aren't run here.

use tsl_net::toserver::MessageReader;
use tsl_net::toserver::levelup as wire;
use tsl_rules::levelup::{self, AutoLevel, LevelUpMessage};
use tsl_rules::{Answer, Left};
use tsl_world::ObjectId;
use tsl_world::levelup_view::LevelCall;
use tsl_world::rules_view::RulesView;

use crate::area::Thing;
use crate::events::{Data, Event, ScriptEvent};
use crate::script::{Quiet, Runner};

/// The module's level-up event's script event type.
pub const SCRIPT_EVENT_LEVEL_UP: u16 = levelup::SCRIPT_EVENT_LEVEL_UP;

/// What a level up did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub levelled: bool,
    /// The automatic level up's passes.
    pub autos: Vec<AutoLevel>,
    /// What the level up asked of the rest of the game, in order.
    pub calls: Vec<LevelCall>,
    /// The feedback messages the creature was sent.
    pub feedback: Vec<u32>,
}

/// `CSWSCreatureStats::SetExperience(xp, 0)`'s write: the creature's experience, unless that
/// would lower it (the setter refuses). False for a creature the area doesn't hold.
pub fn grant_experience(runner: &mut Runner, id: u32, xp: u32) -> bool {
    let Some(area) = runner.server.area.as_mut() else { return false };
    let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(id)) else { return false };
    if xp >= c.data.stats.experience {
        c.data.stats.experience = xp;
    }
    true
}

/// What a level up's run gives back: whether it levelled, the automatic passes, the creature.
type Done = (bool, Vec<AutoLevel>, ObjectId);

/// Runs `f` over a view of the area's creatures held to change, then carries out what it
/// recorded (the module's event). None without an area, rule tables or the level tables.
fn with_view(runner: &mut Runner, f: impl FnOnce(&mut RulesView) -> Answer<Done>) -> Option<Answer<Report>> {
    if runner.server.rules.rule_tables.as_ref().is_none_or(|t| t.level_rules.is_none()) {
        return None;
    }
    let out = crate::combat::with_view(runner, &mut Quiet, |v| {
        let r = f(v);
        let calls = std::mem::take(&mut v.writes.level_calls);
        let feedback = std::mem::take(&mut v.writes.feedback);
        (r, calls, feedback)
    })?;
    let (r, calls, feedback) = out;
    let (levelled, autos, id) = match r {
        Ok(x) => x,
        Err(e) => return Some(Err(e)),
    };
    for call in &calls {
        if let LevelCall::SignalLevelUp { creature, module } = *call {
            // AddEventAbsoluteTime(0, 0, creature, module, 10, event): at time 0, ahead of
            // everything queued.
            let s = &mut runner.server;
            let event = ScriptEvent::new(SCRIPT_EVENT_LEVEL_UP);
            s.events.add_absolute(&s.clock, Event { day: 0, time: 0, caller: creature, object: module, kind: crate::events::kind::SIGNAL_EVENT, data: Data::Script(event) });
        }
    }
    let feedback = feedback.into_iter().filter(|f| f.0 == id).map(|f| f.1).collect();
    Some(Ok(Report { levelled, autos, calls, feedback }))
}

/// HandlePlayerToServerLevelUpMessage for the creature `id` on a parsed message:
/// the record built (`levelup::record_from_message`), "you can level up" when it
/// still can, the party NPCs' update for a player-made character.
pub fn message(runner: &mut Runner, id: u32, m: &LevelUpMessage) -> Option<Answer<Report>> {
    let m = m.clone();
    let undivided_prestige = crate::undivided_prestige::is_undivided_prestige_eligible(&runner.server, id);
    with_view(runner, move |v| {
        let s = ObjectId(id);
        v.creature(s).ok_or(Left)?;
        let record = levelup::record_from_message(v, &m)?;
        let out = levelup::handle_message_with_undivided(v, s, &record, undivided_prestige, &mut |_, _| {})?;
        Ok((out.levelled, Vec::new(), s))
    })
}

/// The message's frame read the way the handler reads
/// it, then handled. None when the frame isn't a level-up message or the reads overflowed or
/// left bytes (the handler answers 0 and changes nothing).
pub fn frame(runner: &mut Runner, id: u32, frame: &[u8]) -> Option<Answer<Report>> {
    if frame.len() < 3 || frame[0] != tsl_net::toserver::PLAYER_TO_SERVER || frame[1] != wire::MAJOR || frame[2] != 0 {
        return None;
    }
    let level = creature_level(runner, id)?;
    let skill_count = runner.server.rules.rule_tables.as_ref()?.skills.len() as u8;
    let mut r = MessageReader::new(&frame[3..]);
    let read = wire::read(&mut r, level, skill_count)?;
    message(runner, id, &of_wire(&read))
}

/// tsl-net's message content as tsl-rules'.
pub fn of_wire(m: &wire::LevelUp) -> LevelUpMessage {
    LevelUpMessage { class: m.class, ability: m.ability, skills: m.skills.clone(), skill_points: m.skill_points, feats: m.feats.clone(), known: m.known.clone(), removed: m.removed.clone() }
}

/// tsl-rules' message content as tsl-net's (for the writer).
pub fn to_wire(m: &LevelUpMessage) -> wire::LevelUp {
    wire::LevelUp { class: m.class, ability: m.ability, skills: m.skills.clone(), skill_points: m.skill_points, feats: m.feats.clone(), known: m.known.clone(), removed: m.removed.clone() }
}

/// : the automatic level up of the creature `id`.
pub fn auto(runner: &mut Runner, id: u32, notify: bool) -> Option<Answer<Report>> {
    with_view(runner, move |v| {
        let s = ObjectId(id);
        v.creature(s).ok_or(Left)?;
        let autos = levelup::auto_level_up(v, s, notify)?;
        let levelled = autos.iter().any(|a| a.taken);
        Ok((levelled, autos, s))
    })
}

/// CSWSCreatureStats::GetLevel(0) of an area creature (None for one the area doesn't hold, or
/// a level tsl-rules leaves).
pub fn creature_level(runner: &Runner, id: u32) -> Option<u8> {
    let tables = runner.server.rules.rule_tables.as_ref()?;
    let area = runner.server.area.as_ref()?;
    let creatures = area.objects.values().filter_map(|t| if let Thing::Creature(c) = t { Some(&c.data) } else { None }).collect();
    let view = RulesView::new(tables, creatures, crate::creature_stats::rules_server(runner));
    view.creature(ObjectId(id))?;
    tsl_rules::stats::level(&view, ObjectId(id), false).ok()
}

/// CSWSCreatureStats::CanLevelUp of an area creature.
pub fn can_level_up(runner: &Runner, id: u32) -> Option<bool> {
    let tables = runner.server.rules.rule_tables.as_ref()?;
    let area = runner.server.area.as_ref()?;
    let creatures = area.objects.values().filter_map(|t| if let Thing::Creature(c) = t { Some(&c.data) } else { None }).collect();
    let view = RulesView::new(tables, creatures, crate::creature_stats::rules_server(runner));
    view.creature(ObjectId(id))?;
    tsl_rules::creature::can_level_up(&view, ObjectId(id)).ok()
}

/// The client's 29/0 frame for a level up's content: `level` the new level
/// `feat_delta` the new feat count less the old (the BYTE the writer sends).
pub fn client_frame(m: &LevelUpMessage, level: u8, skill_count: u8, feat_delta: u8) -> Vec<u8> {
    wire::write(&to_wire(m), level, skill_count, feat_delta)
}
