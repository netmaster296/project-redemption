//! A kill's experience in the simulation: the death
//! handler's call of (tsl-combat `award_kill_experience`, which tsl-world's combat view
//! records), carried out by tsl-party's standalone `kill_xp::kill_experience` over [`PartyWorld`].
//!
//! The simulation answers the standalone code's reads from what it holds: the creature's stats (faction
//! ChallengeRating, MultiplierSet and PCLevelAtSpawn), the 2DAs (xptable, autobalance
//! npc: read from the resource manager as the game's CSWRules tables), the faction manager's
//! reputation matrix (`Server::factions`), the party table's members, and the first player's
//! creature (the controlled one). The experience goes to the party through the path scripted XP
//! takes (`give_party_xp(xp, 0)`: the members' AddExperience and the automatic level up the client
//! option asks for), so a level up becomes available as the game's does.
//!
//! What the engine reads when it is called has to be read at that moment: the death handler joins the
//! creature to the player's faction right after the call, so the view records the faction (and the
//! object, the killer the handler has just stored) when the call is made ([`Reading`]).
//!
//! The two sends: (the message, CC kind 4, to the players of the recipient's faction
//! within 30 m in the same area; the one player here is the controlled creature) is a
//! [`Call::KillMessage`] when it would be delivered, and a note
//! in `Server::client_notes`, which redemption floating texts take. One [`Call::Kill`] line per call
//! of the game's function, with its inputs and what it decided, for the log.

use std::cell::RefCell;

use tsl_nwscript::commands::factions;
use tsl_party::kill_xp::{self, KillXp, NOTE_XP};
use tsl_party::{Answer, Left, World};
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::party_world::{Call, PartyWorld, with_world};
use crate::script::{Quiet, Runner};

/// The faction manager's reach of a message to a player (the squared distance
/// `dotProd(diff, diff) <= 900.0`).
const MESSAGE_RANGE_SQUARED: f32 = 900.0;

/// What the kill's experience reads of the dead creature at the moment the death handler calls it,
/// and what the reads and sends were (for the log).
#[derive(Debug)]
pub struct Reading {
    pub creature: u32,
    pub faction: u32,
    pub damager: u32,
    trace: RefCell<Trace>,
}

#[derive(Debug, Default)]
struct Trace {
    pc_flag: Option<u32>,
    reputation: Option<i32>,
    rating: Option<f32>,
    set: Option<u8>,
    spawn: Option<u8>,
    crmod: Option<Option<i32>>,
    table: Option<(i32, i32, f32)>,
    percent_all: Option<f32>,
    message: Option<(u32, i32, bool)>,
    amount: Option<i32>,
}

impl Reading {
    pub fn new(creature: u32, faction: u32, damager: u32) -> Reading {
        Reading { creature, faction, damager, trace: RefCell::new(Trace::default()) }
    }
}

/// The 2DA as the game's tables hold it.
fn table(w: &PartyWorld<'_>, name: &str) -> Option<tsl_world::c2da::C2da> {
    let bytes = w.runner.server.resman.read(name, tsl_formats::ResType(2017)).ok().flatten()?;
    tsl_world::c2da::C2da::load(&bytes).ok()
}

impl PartyWorld<'_> {
    fn kill_trace(&self, f: impl FnOnce(&mut Trace)) {
        if let Some(k) = self.kill.as_ref() {
            f(&mut k.trace.borrow_mut());
        }
    }
}

impl KillXp for PartyWorld<'_> {
    /// CSWSCreature : the sim reads it as the stats' IsPC (party_world.rs's `set_is_pc`).
    fn pc_flag(&self, id: u32) -> Answer<u32> {
        let v = self.runner.creature_of(id).ok_or(Left)?.data.stats.is_pc;
        self.kill_trace(|t| t.pc_flag = Some(v));
        Ok(v)
    }

    fn stats_faction(&self, id: u32) -> Answer<u32> {
        match self.kill.as_ref() {
            Some(k) if k.creature == id => Ok(k.faction),
            _ => Ok(self.runner.creature_of(id).ok_or(Left)?.data.stats.faction),
        }
    }

    fn npc_faction_reputation(&self, faction: u32) -> Answer<i32> {
        let v = factions::npc_reputation(&self.runner.server.factions, faction as i32, 0).ok_or(Left)?;
        self.kill_trace(|t| t.reputation = Some(v));
        Ok(v)
    }

    fn challenge_rating(&self, id: u32) -> Answer<u32> {
        let bits = self.runner.creature_of(id).ok_or(Left)?.data.stats.challenge_rating;
        self.kill_trace(|t| t.rating = Some(f32::from_bits(bits)));
        Ok(bits)
    }

    fn multiplier_set(&self, id: u32) -> Answer<u8> {
        let v = self.runner.creature_of(id).ok_or(Left)?.data.multiplier_set;
        self.kill_trace(|t| t.set = Some(v));
        Ok(v)
    }

    fn pc_level_at_spawn(&self, id: u32) -> Answer<u8> {
        let v = self.runner.creature_of(id).ok_or(Left)?.data.pc_level_at_spawn;
        self.kill_trace(|t| t.spawn = Some(v));
        Ok(v)
    }

    fn crmod(&self, row: i32) -> Answer<Option<i32>> {
        let t = table(self, "autobalance").ok_or(Left)?;
        let v = t.int_entry(row, b"CRMod").0;
        self.kill_trace(|t| t.crmod = Some(v));
        Ok(v)
    }

    fn xp_table(&self, row: i32, column: i32) -> Answer<f32> {
        let t = table(self, "xptable").ok_or(Left)?;
        let v = t.float_entry_at(row, column).0;
        self.kill_trace(|t| t.table = Some((row, column, v)));
        Ok(v)
    }

    fn npc_percent_xp(&self, row: i32) -> Answer<f32> {
        let t = table(self, "npc").ok_or(Left)?;
        let v = t.float_entry(row, b"PercentXP").0;
        if row == kill_xp::NPC_ROW_ALL {
            self.kill_trace(|t| t.percent_all = Some(v));
        }
        Ok(v)
    }

    fn last_damager(&self, id: u32) -> Answer<u32> {
        match self.kill.as_ref() {
            Some(k) if k.creature == id => Ok(k.damager),
            _ => Err(Left),
        }
    }

    fn game_object_exists(&self, id: u32) -> bool {
        self.runner.object_kind(id).is_some()
    }

    fn trigger_creator(&self, id: u32) -> Answer<Option<u32>> {
        Ok(match self.runner.server.area.as_ref().and_then(|a| a.objects.get(&ObjectId(id))) {
            Some(Thing::Trigger(t)) => Some(t.creator),
            _ => None,
        })
    }

    /// on the recipient: the CC message (kind 4) to the faction's players within 30 m
    /// in the recipient's area. The only player is the controlled creature, which is in the
    /// recipient's faction when their stats' factions are the same one (the faction's member list).
    fn kill_xp_message(&mut self, recipient: u32, creature: u32, xp: i32) {
        let player = self.player_creature();
        let places = |id: u32| self.runner.creature_of(id).map(|c| (c.data.object.area, c.data.object.position(), c.data.stats.faction));
        let in_minigame = self.runner.server.area_header.has_mini_game != 0;
        let delivered = match (places(recipient), places(player)) {
            (Some((area, at, faction)), Some((player_area, player_at, player_faction))) => {
                let d = [player_at[0] - at[0], player_at[1] - at[1], player_at[2] - at[2]];
                let squared = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
                faction == player_faction && area == player_area && (in_minigame || squared <= MESSAGE_RANGE_SQUARED)
            }
            _ => false,
        };
        self.kill_trace(|t| t.message = Some((recipient, xp, delivered)));
        if delivered {
            self.call(Call::KillMessage { recipient, creature, xp });
        }
    }

    /// (ServerToClientObjectId(creature), 3, xp): the client's note.
    fn client_xp_note(&mut self, creature: u32, xp: i32) {
        self.kill_trace(|t| t.amount = Some(xp));
        let notes = &mut self.runner.server.client_notes;
        notes.push((tsl_combat::client_id(creature), NOTE_XP, xp));
        let excess = notes.len().saturating_sub(256);
        notes.drain(..excess);
    }
}

/// Whether the player's party is still actively engaged in combat (a party member has `IN_COMBAT`,
/// or a living hostile enemy within 30 m is still in combat). Used to hold the level-up tutorial
/// cutscene (`k_level_dlg`) until all enemies in the fight are down (R2-23).
pub fn party_in_active_combat(runner: &Runner) -> bool {
    let pc = runner.server.party.controlled_creature();
    if crate::combat::in_combat(runner, pc) {
        return true;
    }
    for &m in &runner.server.party.creatures {
        if crate::combat::in_combat(runner, m) {
            return true;
        }
    }
    let Some(origin) = runner.creature_of(pc).map(|c| c.data.object.position()) else {
        return false;
    };
    let Some(area) = runner.server.area.as_ref() else {
        return false;
    };
    let nearby: Vec<u32> = area
        .objects
        .values()
        .filter_map(|t| {
            let Thing::Creature(c) = t else { return None };
            let cid = c.data.object.id.0;
            if cid == pc || runner.server.party.creatures.contains(&cid) {
                return None;
            }
            let p = c.data.object.position();
            let dx = p[0] - origin[0];
            let dy = p[1] - origin[1];
            let dz = p[2] - origin[2];
            (dx * dx + dy * dy + dz * dz <= MESSAGE_RANGE_SQUARED).then_some(cid)
        })
        .collect();
    for cid in nearby {
        if runner.get_dead(cid) {
            continue;
        }
        let hostile = runner.reputation(pc, cid).is_some_and(|r| r <= kill_xp::HOSTILE_AT_MOST)
            || runner.reputation(cid, pc).is_some_and(|r| r <= kill_xp::HOSTILE_AT_MOST);
        if hostile && crate::combat::in_combat(runner, cid) {
            return true;
        }
    }
    false
}

/// on `creature`, as the death handler's call made it: the party's experience, the
/// message and the note, and the log line. `faction` and `damager` are what the view read at the call.
pub fn award(runner: &mut Runner, creature: u32, faction: u32, damager: u32) {
    let members: Vec<u32> = runner.server.party.creatures.clone();
    // In turret minigames (`107per`), `k_sith_damage` / `a_barrelexplode` apply damage as
    // `OBJECT_SELF` (the dying trooper or exploding barrel), not the PC. Attribute those kills
    // to the party leader so kill XP feedback messages always reach the player regardless of range.
    let damager = if runner.server.area_header.has_mini_game != 0 && !members.contains(&damager) {
        runner.server.party.controlled_creature()
    } else {
        damager
    };
    // Entry #77 ("Cutting the Threads of the Force"): strictly suppress XP (0 XP) on murdered
    // unarmed civilians/innocents while applying Dark Side, rep slashes, plot-datapad drops, and
    // spawning escalating hub security squads (which DO grant real combat XP).
    if crate::cut_the_threads::on_creature_killed_by_party(runner, creature, faction, damager)
        == crate::cut_the_threads::KillXpPolicy::SuppressInnocentZeroXp
    {
        let tag = runner
            .creature_of(creature)
            .map_or_else(|| format!("{creature:#x}"), |c| String::from_utf8_lossy(&c.data.object.tag).into_owned());
        let line = format!("kill experience: {tag} ({creature:#x}) suppressed (unarmed civilian: 0 xp)");
        runner.server.party.calls.push(Call::Kill { creature, line });
        return;
    }
    let before: Vec<(u32, u32)> = members.iter().map(|&m| (m, runner.creature_of(m).map_or(0, |c| c.data.stats.experience))).collect();
    let ((result, reading, player_xp), scripts) = with_world(runner, |w| {
        // The experience the table's row is read by is the first player's, before the kill's is given.
        let player = w.player_creature();
        let level = w.experience(player);
        w.kill = Some(Reading::new(creature, faction, damager));
        let r = kill_xp::kill_experience(w, creature);
        (r, w.kill.take(), level)
    });
    for script in scripts {
        if script.eq_ignore_ascii_case("k_level_dlg") && party_in_active_combat(runner) {
            runner.server.pending_level_dlg = true;
            continue;
        }
        runner.run_script(script.as_bytes(), 0, &mut Quiet);
    }
    let tag = |r: &Runner, id: u32| r.creature_of(id).map_or_else(|| format!("{id:#x}"), |c| String::from_utf8_lossy(&c.data.object.tag).into_owned());
    let line = describe(runner, creature, &tag(runner, creature), result, reading.as_ref(), player_xp, &before, &tag);
    if std::env::var_os("TSL_COMBAT_TRACE").is_some() {
        eprintln!("combat: {line}");
    }
    let p = &mut runner.server.party;
    p.calls.push(Call::Kill { creature, line });
}

#[allow(clippy::too_many_arguments)]
fn describe(runner: &Runner, creature: u32, name: &str, result: Answer<()>, reading: Option<&Reading>, player_xp: u32, before: &[(u32, u32)], tag: &dyn Fn(&Runner, u32) -> String) -> String {
    let mut line = format!("kill experience: {name} ({creature:#x})");
    let Some(r) = reading else { return format!("{line}: no reading") };
    let t = r.trace.borrow();
    line += &format!(" faction {:#x}", r.faction);
    if let Some(v) = t.pc_flag {
        line += &format!(", PC flag {v}");
    }
    if let Some(v) = t.reputation {
        line += &format!(", reputation {v} ({})", if v > kill_xp::HOSTILE_AT_MOST { "not an enemy" } else { "an enemy" });
    }
    if let Some(a) = t.amount {
        line += &format!(", rating {:?}", t.rating);
        if let Some(set) = t.set.filter(|&s| s != 0) {
            line += &format!(" (scaled: set {set}, level at spawn {:?}, CRMod {:?})", t.spawn, t.crmod);
        }
        line += &format!(", the player's {player_xp} xp");
        match t.table {
            Some((row, column, value)) => line += &format!(", xptable row {row} column {column} = {value}"),
            None => line += ", no xptable cell",
        }
        line += &format!(", npc PercentXP {:?}", t.percent_all);
        line += &format!(", amount {a}");
        let members: Vec<String> = before.iter().map(|&(m, was)| format!("{} {was} -> {}", tag(runner, m), runner.creature_of(m).map_or(0, |c| c.data.stats.experience))).collect();
        line += &format!(", members: {}", members.join("; "));
        match t.message {
            Some((to, xp, true)) => line += &format!(", message to {} ({xp})", tag(runner, to)),
            Some((to, xp, false)) => line += &format!(", message to {} ({xp}) not delivered (not the player's faction or out of its 30 m)", tag(runner, to)),
            None => line += ", no recipient",
        }
    } else if result.is_ok() {
        line += ", no experience";
        if t.pc_flag.is_some_and(|v| v != 0) {
            line += " (a creature with the PC flag)";
        } else if t.reputation.is_none() {
            line += " (a party member)";
        } else {
            line += " (not an enemy of the player's faction)";
        }
    } else {
        line += "not modelled";
    }
    line
}

/// The requests the death handler recorded, in the order it made them (each with what the view read
/// at the call). The record's two lists run in parallel.
pub fn drain(runner: &mut Runner, creatures: &[ObjectId], at: &[(u32, u32)]) {
    for (i, c) in creatures.iter().enumerate() {
        let (faction, damager) = at.get(i).copied().unwrap_or((u32::MAX, u32::MAX));
        award(runner, c.0, faction, damager);
    }
}
