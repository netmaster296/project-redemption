//! The quest journal's script routines and the dialogue's journal update over tsl-journal
//! . The party's journal is
//! `Party::journal`: loaded from the save's PARTYTABLE.res the way loads it
//! (SetState, the day and the time for each JNL_Entries entry, `load`), changed by the routines
//! below, and written back into the table's JNL_Entries (`sync`) after each change so the GUI
//! and the save see it.
//!
//! - AddJournalQuestEntry: the state's absolute value; for the player (a player with
//! a creature), unless overriding is allowed, nothing when the journal's state for the plot is
//! at least the new one; else the day and time (the world clock), SetState and the entry's
//! experience; a last experience that isn't 0 goes to the party with the
//! GUI's notice 2 (`Party::journal_xp`).
//! - GetJournalQuestExperience: global.jrl's category "XP" field, which TSL's file
//! doesn't have: 0.
//!
//! The player's pending journal updates are `Party::journal_updates`, the
//! messages the journal sends `Party::journal_sent`. While a save loads the player has no client
//! object yet (assumed: LoadTableInfo runs before the player joins), so the load tells no one.
//!
//! - The module's world journal (AddJournalWorldEntry(Strref), DeleteJournalWorldEntry(Strref)
//! DeleteJournalWorldAllEntries) is script_journal_party.rs' (tsl-nwscript's journal_routines lift
//! over tsl-module's CSWSModule journal): DeleteJournalWorldAllEntries' two "cleared" messages still
//! count in `Party::journal_world_cleared`.
//!
//! The party's experience isn't given here: `give_xp` records the amount in `Party::journal_xp`
//! (the one place the routine and the dialogue's update give it) and party_world.rs gives what
//! is recorded and not yet given (`Party::journal_xp_given`) to the party through tsl-party's
//! `give_party_xp(xp, 1)` and the GUI's notice 2: the host after each journal routine
//! (`give_pending_quest_xp`), the dialogue's update (`give_journal_xp`).

use tsl_formats::ResType;
use tsl_journal::{Answer, Exo, Host, Journal, Player, Saved, Sent, Updates};
use tsl_nwscript::vm::Value;
use tsl_world::c2da::C2da;
use tsl_world::gff::{File, Reader};

use crate::script::{Answer as HostAnswer, Runner};
use crate::server::Server;

/// The routines this module answers.
pub const ROUTINES: &[&str] = &[
    "AddJournalQuestEntry",
    "RemoveJournalQuestEntry",
    "GetJournalEntry",
    "GetJournalQuestExperience",
];

/// The world journal's "cleared" messages a DeleteJournalWorldAllEntries sends the player:
/// and then the handler's own.
pub const WORLD_CLEARED_MESSAGES: u32 = 2;

/// global.jrl's resource type (CResGFF's 0x808).
pub const JRL: ResType = ResType(0x808);

/// The journal's view of the simulation: the player's journal state (None: no player), plot.2da
/// and where the messages go.
pub struct SimHost<'a> {
    pub updates: Option<&'a mut Updates>,
    pub plot: Option<&'a C2da>,
    pub sent: &'a mut Vec<Sent>,
}

impl Host for SimHost<'_> {
    fn player(&mut self) -> Player<'_> {
        match self.updates.as_deref_mut() {
            Some(u) => Player::Present(u),
            None => Player::Absent,
        }
    }
    fn plot_xp(&mut self, row: i32) -> Answer<i32> {
        Ok(tsl_journal::plot_xp(self.plot, row))
    }
    fn send(&mut self, message: Sent) {
        self.sent.push(message);
    }
}

/// global.jrl's and plot.2da's bytes (the module's resources first, as CResGFF and the rules
/// find them).
fn data(server: &Server) -> (Option<Vec<u8>>, Option<C2da>) {
    let jrl = server.resman.read("global", JRL).ok().flatten();
    let plot = server.resman.read("plot", ResType(2017)).ok().flatten().and_then(|b| C2da::load(&b).ok());
    (jrl, plot)
}

/// A script string as the journal's CExoString (Latin-1 bytes).
fn exo(s: &str) -> Exo {
    Some(s.chars().map(|c| c as u32 as u8).collect())
}

/// Runs `f` on the party's journal with the simulation as its host; the table's JNL_Entries
/// follow. `player`: whether the player has a client object.
fn with_journal<T>(server: &mut Server, player: bool, f: impl FnOnce(&mut Journal, &mut SimHost<'_>, Option<&dyn Reader>) -> T) -> T {
    let (jrl, plot) = data(server);
    let file = jrl.as_deref().and_then(File::new);
    let out = {
        let party = &mut server.party;
        let mut host = SimHost { updates: if player { Some(&mut party.journal_updates) } else { None }, plot: plot.as_ref(), sent: &mut party.journal_sent };
        f(&mut party.journal, &mut host, file.as_ref().map(|f| f as &dyn Reader))
    };
    sync(server);
    out
}

/// The table's JNL_Entries from the journal (SaveJournal's fields: plot, state, day, time).
pub fn sync(server: &mut Server) {
    let party = &mut server.party;
    let Some(table) = party.table.as_mut() else { return };
    table.journal = tsl_journal::saved(&party.journal)
        .into_iter()
        .map(|s| tsl_formats::save::party::JournalEntry { plot_id: s.plot.iter().map(|&b| b as char).collect(), state: s.state as i32 as i64, date: s.date as i64, time: s.time as i64 })
        .collect();
}

/// Ensures plots absent from retail `global.jrl` (Project Redemption custom quests like
/// `pr_ond_dip` and `pr_ufc_circuit`, as well as script/test plots without a `global.jrl`
/// category) still commit `e.state = state` after `tsl_journal::set_date` pre-created the
/// entry at default `state == -1`. Also syncs `planet` and `flag::END` for custom quests
/// resolved by `phase_a::custom_journal_entry`.
fn sync_missing_category_state(j: &mut Journal, plot: &Exo, state: i32, loading: bool) {
    let Some(at) = j.find(plot) else { return };
    let e = &mut j.entries[at];
    if e.state != state {
        e.state = state;
        if !loading {
            e.flags |= tsl_journal::flag::CHANGED;
        }
    }
    if let Some(bytes) = plot.as_ref() {
        let plot_id = String::from_utf8_lossy(bytes);
        if let Some((_, _, done, planet)) = crate::phase_a::custom_journal_entry(&plot_id, i64::from(state)) {
            e.planet = planet;
            if done {
                e.flags |= tsl_journal::flag::END;
            } else {
                e.flags &= !tsl_journal::flag::END;
            }
        }
    }
}

/// entries: the save's journal through SetState, the day and the time, each a
/// load, with no player to tell.
pub fn load(server: &mut Server) {
    let Some(table) = server.party.table.as_ref() else { return };
    let saved: Vec<Saved> = table
        .journal
        .iter()
        .map(|e| Saved { plot: e.plot_id.chars().map(|c| c as u32 as u8).collect(), state: e.state as u32, date: e.date as u32, time: e.time as u32 })
        .collect();
    server.party.journal = Journal::default();
    // No player state: nothing dereferences it without a player, so this can't be Left.
    let _ = with_journal(server, false, |j, h, jrl| {
        tsl_journal::load_party_journal(j, h, jrl, &saved)?;
        for s in &saved {
            let plot = Some(s.plot.clone());
            sync_missing_category_state(j, &plot, s.state as i32, true);
        }
        Ok::<(), tsl_journal::Left>(())
    });
}

/// Whether there's a player with a creature (the handlers' walk of the player list). The
/// server's one player has its creature whenever scripts run (a module's enter scripts run
/// before tsl-sim has placed the party), so: always.
fn has_player(_: &Server) -> bool {
    true
}

/// Queues the vanilla Status Summary journal notice (`event::JOURNAL = 0`) and a live UI
/// toast entry `(plot_id, state)` whenever a quest entry is added or updated during play.
fn record_journal_notice(server: &mut Server, plot: &Exo, state: i32) {
    // 0 == `gui_summary::event::JOURNAL`: shows "Journal Entry Added" + flashes HUD Journal icon.
    server.summary_events.push((0, 0));
    if let Some(bytes) = plot.as_ref() {
        let plot_id: String = bytes.iter().map(|&b| b as char).collect();
        if !plot_id.is_empty() {
            server.party.journal_toasts.push((plot_id, state));
        }
    }
}

/// AddJournalQuestEntry's and the dialogue's step for the player: unless `override_higher`,
/// nothing when the journal's state for the plot is at least `state`; else the day and time,
/// SetState (not a load) and the entry's experience. The experience (0 when skipped).
pub fn advance(server: &mut Server, plot: &Exo, state: i32, override_higher: bool) -> Answer<i32> {
    let prev = server.party.journal.find(plot).map(|i| server.party.journal.entries[i].state);
    if !override_higher && prev.is_some_and(|p| p >= state) {
        return Ok(0);
    }
    let (day, time) = server.clock.world_time().unwrap_or((0, 0));
    let xp = with_journal(server, true, |j, h, jrl| {
        tsl_journal::set_date(j, h, plot, day, false)?;
        tsl_journal::set_time(j, h, plot, time, false)?;
        tsl_journal::set_state(j, h, jrl, plot, state, false)?;
        sync_missing_category_state(j, plot, state, false);
        Ok(j.xp_of(plot))
    })?;
    if prev != Some(state) {
        record_journal_notice(server, plot, state);
        Ok(xp)
    } else {
        Ok(0)
    }
}

/// One write of a quest step on the party's journal, for tsl-dialogue's `helpers::journal_update`
/// : the day, the time or the state (SetState, not
/// a load).
pub enum Step {
    Day(u32),
    Time(u32),
    State(i32),
}

pub fn step(server: &mut Server, plot: &Exo, step: Step) -> Answer<()> {
    let prev = match step {
        Step::State(_) => Some(server.party.journal.state_of(plot)),
        _ => None,
    };
    with_journal(server, true, |j, h, jrl| match step {
        Step::Day(day) => tsl_journal::set_date(j, h, plot, day, false),
        Step::Time(time) => tsl_journal::set_time(j, h, plot, time, false),
        Step::State(state) => {
            tsl_journal::set_state(j, h, jrl, plot, state, false)?;
            sync_missing_category_state(j, plot, state, false);
            Ok(())
        }
    })?;
    if let (Step::State(state), Some(prev)) = (step, prev)
        && prev != state
    {
        record_journal_notice(server, plot, state);
    }
    Ok(())
}

/// The party's experience and the GUI's notice for a quest step (
/// ), when it isn't 0. Recorded only (`Party::journal_xp`); the party's World
/// gives it (party_world.rs: `give_pending_quest_xp`, `give_journal_xp`).
pub fn give_xp(server: &mut Server, xp: i32) {
    if xp != 0 {
        server.party.journal_xp.push(xp);
    }
}

/// One of `ROUTINES`, answered; None for another routine.
pub fn answer(runner: &mut Runner, routine: &str, args: &[Value]) -> Option<HostAnswer> {
    if !ROUTINES.contains(&routine) {
        return None;
    }
    Some(arm(runner, routine, args).unwrap_or(HostAnswer::NotModelled("arguments of unexpected types")))
}

fn string(args: &[Value], i: usize) -> Option<&str> {
    match args.get(i)? {
        Value::String(s) => Some(s),
        _ => None,
    }
}

fn int(args: &[Value], i: usize) -> Option<i32> {
    match args.get(i)? {
        Value::Int(v) => Some(*v),
        _ => None,
    }
}

fn arm(runner: &mut Runner, routine: &str, args: &[Value]) -> Option<HostAnswer> {
    let server = &mut runner.server;
    let plot = exo(string(args, 0)?);
    Some(match routine {
        // : the third argument only when the script passes it; the state's abs
        "AddJournalQuestEntry" => {
            let state = int(args, 1)?.wrapping_abs();
            let override_higher = args.len() > 2 && int(args, 2)? != 0;
            let mut xp = 0;
            if has_player(server) {
                match advance(server, &plot, state, override_higher) {
                    Ok(v) => xp = v,
                    Err(_) => return Some(HostAnswer::NotModelled("the player's journal state")),
                }
            }
            give_xp(server, xp);
            HostAnswer::Push(Vec::new())
        }
        "RemoveJournalQuestEntry" => {
            if has_player(server) && with_journal(server, true, |j, h, _| tsl_journal::remove(j, h, &plot)).is_err() {
                return Some(HostAnswer::NotModelled("the player's journal state"));
            }
            HostAnswer::Push(Vec::new())
        }
        // : the first player with a creature's journal; 0 without one.
        "GetJournalEntry" => {
            let state = if has_player(server) { server.party.journal.state_of(&plot) } else { 0 };
            HostAnswer::Push(vec![Value::Int(state)])
        }
        "GetJournalQuestExperience" => {
            let (jrl, _) = data(server);
            let file = jrl.as_deref().and_then(File::new);
            let tag = plot.unwrap_or_default();
            HostAnswer::Push(vec![Value::Int(tsl_journal::quest_experience(file.as_ref().map(|f| f as &dyn Reader), &tag))])
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_world::gff::{NONE, Reader, ResList};

    /// Minimal `global.jrl` stub that is present (`Some(&reader)`) but has ZERO matching
    /// categories for custom quests — reproduces the exact live `no_category` path!
    struct EmptyGlobalJrl;
    impl Reader for EmptyGlobalJrl {
        fn top_level(&self) -> Option<u32> { Some(0) }
        fn element_type(&self, _: u32) -> u32 { NONE }
        fn field_count(&self, _: u32) -> u32 { 0 }
        fn field_by_label(&self, _: u32, _: &[u8]) -> u32 { NONE }
        fn field_type(&self, _: u32, _: Option<&[u8]>, _: u32) -> u32 { NONE }
        fn struct_from_struct(&self, _: u32, _: &[u8]) -> Option<u32> { None }
        fn list(&self, _: u32, _: &[u8]) -> Option<ResList> { None }
        fn list_count(&self, _: &ResList) -> u32 { 0 }
        fn list_element(&self, _: &ResList, _: u32) -> Option<u32> { None }
        fn scalar(&self, _: u32, _: u32, _: &[u8], default: u32) -> (u32, u32) { (0, default) }
        fn dword64(&self, _: u32, _: &[u8], default: u64) -> (u32, u64) { (0, default) }
        fn resref(&self, _: u32, _: &[u8], default: [u8; 16]) -> (u32, [u8; 16]) { (0, default) }
        fn string(&self, _: u32, _: &[u8], default: &[u8]) -> (u32, Vec<u8>) { (0, default.to_vec()) }
        fn loc_string(&self, _: u32, _: &[u8]) -> (u32, u32, Vec<(u32, Vec<u8>)>) { (0, u32::MAX, Vec::new()) }
        fn orientation(&self, _: u32, _: &[u8], default: [u8; 16]) -> (u32, [u8; 16]) { (0, default) }
        fn vector(&self, _: u32, _: &[u8], default: [u8; 12]) -> (u32, [u8; 12]) { (0, default) }
        fn void(&self, _: u32, _: &[u8], size: u32) -> (u32, Vec<u8>) { (0, vec![0; size as usize]) }
    }

    #[test]
    fn custom_quest_missing_from_global_jrl_advances_state_and_sets_end_flag() {
        let mut j = Journal::default();
        let mut updates = Updates::default();
        let mut sent = Vec::new();
        let mut h = SimHost { updates: Some(&mut updates), plot: None, sent: &mut sent };
        let jrl = EmptyGlobalJrl;
        let plot = exo("pr_ond_dip");

        // Reproduces exact `journal::advance` sequence: set_date -> set_time -> set_state -> sync.
        for (state, expect_end) in [(10, false), (20, false), (30, false), (40, true)] {
            tsl_journal::set_date(&mut j, &mut h, &plot, 1, false).unwrap();
            tsl_journal::set_time(&mut j, &mut h, &plot, 100, false).unwrap();
            tsl_journal::set_state(&mut j, &mut h, Some(&jrl), &plot, state, false).unwrap();
            sync_missing_category_state(&mut j, &plot, state, false);

            assert_eq!(j.state_of(&plot), state, "custom quest must advance to state {state}");
            let e = &j.entries[j.find(&plot).unwrap()];
            assert_eq!(e.end(), expect_end, "state {state} END flag mismatch");
            assert_eq!(e.planet, 9, "Telos planet ID synced");
        }

        // Save/load round-trip with `global.jrl` present preserves state and END flag.
        let saved = tsl_journal::saved(&j);
        let mut reloaded = Journal::default();
        let mut sent2 = Vec::new();
        let mut h2 = SimHost { updates: None, plot: None, sent: &mut sent2 };
        tsl_journal::load_party_journal(&mut reloaded, &mut h2, Some(&jrl), &saved).unwrap();
        for s in &saved {
            let p = Some(s.plot.clone());
            sync_missing_category_state(&mut reloaded, &p, s.state as i32, true);
        }
        assert_eq!(reloaded.state_of(&plot), 40);
        assert!(reloaded.entries[reloaded.find(&plot).unwrap()].end());
    }
}
