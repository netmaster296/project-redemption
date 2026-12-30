//! What fires when a module or a save loads, as events on the queue in the order the game
//! queues them:
//!
//! - **A module from its templates** (a first visit): LoadGIT's AddToArea adds each creature to
//! the area with an OnEnter (AddObjectToArea : CScriptEvent 0xc from the creature
//! its integer GetLoadFromSaveGame, due now); then LoadModuleFinish queues the
//! module's OnModuleLoad (CScriptEvent 0x11, due now).
//! - **A module a save holds the state of** (a later visit): as a first visit without the
//! OnModuleLoad (and no OnEnter for the GIT's creatures: a saved GIT's are added quietly).
//! - **The player joins** (`player_joins`; LoadCharacterStart : the player's character
//! CSWPartyTable::CreateParty, MovePlayerToArea, PositionParty): the party's items are
//! acquired as CreateParty makes them (the module's OnAcquireItem, 0x13, once per item: the
//! party's equipment, the player's first, then INVENTORY.res's items); the party arrives where
//! it stands (the triggers it stands in get their OnEnter, `party_jumps_in`); the module's
//! OnClientEnter (0xe, the player as its object) and AddObjectToArea's area OnEnter (0xc, from
//! the player, its integer GetLoadFromSaveGame: 1 from a saved game).
//! - **A saved game**: no OnModuleLoad; the player has joined with the load.
//! - **The client's party**: once the player is in, CSWParty::SetLeader makes it the
//! leader and runs k_hen_leadchng on it; from then on GetPartyMemberByIndex answers, and the
//! party's inventory is acquired again.
//!
//! Then the creatures spawn as the AI master first updates them (CSWSCreature::AIUpdate:
//! OnSpawn, then the first heartbeat at once), the party's first; heartbeats follow every 3 to
//! 4.2 s (`script::Runner::spawn_in`), the module's every 6 s. Not modelled: the AI master's
//! frames between a module's load and the player's join (the game updates the area's creatures
//! while the client loads; here the player joins at once), perception (its events and scripts)
//! encounters.

use tsl_nwscript::commands::INVALID;

use crate::events::{self, Data, ScriptEvent, script_event};
use crate::script::{Observer, Runner};
use crate::server::LoadKind;

/// Queues the load's events (see the module docs): the module's own, then the party's unless a
/// player moving in from another module is still to join (`player_joins` queues those).
pub fn queue_load_events(r: &mut Runner) {
    sync_telos_arrival_flag(&mut r.server);
    queue_module_events(r);
    if r.server.player_override.is_none() {
        queue_party_events(r);
    }
    restore_ambient_animations_on_save_load(r);
}

/// Persistent campaign global (`KIND_NUMBER`, <= 21 ASCII bytes for `GLOBALVARS.res`) latched to `1`
/// once the Exile reaches Telos (`201tel` or any post-Peragus planetary hub).
///
/// Used to gate `k_align_movie` / Visas Marr's `853NIH` Ravager cutscene so high Light/Dark
/// alignment reached during Peragus (`101per`–`107per`), the Harbinger (`151har`–`154har`), or
/// the initial post-Peragus `003ebo` hyperspace flight never yanks the player out prematurely or
/// interrupts Kreia's `003ebo` intro sequence.
pub const GLOBAL_TELOS_ARRIVED: &str = "PR_TELOS_ARRIVED";

/// Returns `true` when `module` (case-insensitive) is Telos (`201tel`–`262tel`) or any subsequent
/// playable planetary hub (`*nar`, `*dxn`, `*ond`, `*dan`, `*kor`, `851nih`/`852nih`, `*mal`).
///
/// Explicitly returns `false` for Prologue/Ebon Hawk (`001ebo`–`007ebo`), Peragus
/// (`101per`–`107per`), Harbinger (`151har`–`154har`), the Visas Ravager cutscene (`853nih`), and
/// the Coruscant flashback (`950cor`).
pub fn is_post_telos_module(module: &str) -> bool {
    let m = module.trim().to_ascii_lowercase();
    if m.is_empty() || m == "853nih" || m == "950cor" {
        return false;
    }
    m.ends_with("tel")
        || m.ends_with("nar")
        || m.ends_with("dxn")
        || m.ends_with("ond")
        || m.ends_with("dan")
        || m.ends_with("kor")
        || m.ends_with("mal")
        || m == "851nih"
        || m == "852nih"
}

fn active_module_name(server: &crate::server::Server) -> &str {
    if !server.module.name.is_empty() {
        &server.module.name
    } else {
        &server.module.entry_area
    }
}

/// Returns `true` once the Exile has arrived on Telos (`201tel`) or beyond.
///
/// Checks:
/// 1. Persistent latch `PR_TELOS_ARRIVED != 0` (saved in `GLOBALVARS.res`);
/// 2. Currently loaded module is Telos or a post-Telos playable planet (`is_post_telos_module`);
/// 3. Existing-save vanilla globals that prove Telos arrival without false-positiving on Peragus
///    or the initial `003ebo` hyperspace flight (`003EBO_BACKGROUND == 0` or `8`):
///    - `201_FIRST_ENTER != 0` (set on first entry to `201tel` by `k_201tel_enter.ncs`)
///    - `200TEL_Citadel > 0` / `200TEL_Telos > 0` / `262TEL_Escape_Telos > 0` / `000_Jedi_Found > 0`
///    - `003EBO_BACKGROUND` in `1..=6 | 9` (docked at Telos, Nar Shaddaa, Dxun, Dantooine,
///      Korriban, or Malachor V — explicitly excluding `0` Peragus and `8` hyperspace).
pub fn has_arrived_on_telos_server(server: &crate::server::Server) -> bool {
    use tsl_nwscript::commands::globals;
    if globals::get_value_number(&server.globals, GLOBAL_TELOS_ARRIVED.as_bytes()).1 != 0 {
        return true;
    }
    if is_post_telos_module(active_module_name(server))
        || is_post_telos_module(&server.module.entry_area)
    {
        return true;
    }
    if globals::get_value_boolean(&server.globals, b"201_FIRST_ENTER").1 != 0 {
        return true;
    }
    for name in [
        "200TEL_Citadel",
        "200TEL_Telos",
        "262TEL_Escape_Telos",
        "000_Jedi_Found",
    ] {
        if globals::get_value_number(&server.globals, name.as_bytes()).1 != 0 {
            return true;
        }
    }
    let ebo_bg = globals::get_value_number(&server.globals, b"003EBO_BACKGROUND").1;
    matches!(ebo_bg, 1..=6 | 9)
}

/// Convenience wrapper over [`has_arrived_on_telos_server`] for a [`Runner`].
pub fn has_arrived_on_telos(r: &Runner) -> bool {
    has_arrived_on_telos_server(&r.server)
}

/// Latches `PR_TELOS_ARRIVED = 1` in `Server::globals` whenever the loaded module or vanilla
/// globals confirm the player has reached Telos (`201tel`) or beyond. Safe to call repeatedly.
pub fn sync_telos_arrival_flag(server: &mut crate::server::Server) {
    use tsl_nwscript::commands::globals;
    if has_arrived_on_telos_server(server) {
        let bytes = GLOBAL_TELOS_ARRIVED.as_bytes();
        if globals::find(&server.globals, bytes).is_none() {
            let _ = globals::add(&mut server.globals, bytes, globals::KIND_NUMBER);
        }
        globals::set_value_number(&mut server.globals, bytes, 1);
    }
}

/// Restores ambient Cantina musician, Twi'lek dancer, and seated bar-patron animations when
/// loading a saved game or revisiting a saved module whose `ActionList` / `DelayCommand` chain
/// or `Animation` was cleared or lost its self-looping `ActionDoCommand` continuation (including
/// existing saves created before module-scoped `ActionDoCommand` serialization).
fn restore_ambient_animations_on_save_load(r: &mut Runner) {
    if !matches!(r.server.load, LoadKind::Save | LoadKind::SavedState) {
        return;
    }
    let party = r.server.party.creatures.clone();
    let mut wake_user_defined: Vec<u32> = Vec::new();
    let mut restore_anim: Vec<(u32, u32)> = Vec::new();
    if let Some(area) = r.server.area.as_ref() {
        for &oid in &area.list {
            let Some(c) = area.creature(oid) else { continue };
            if party.contains(&oid.0) || c.data.object.current_hp == 0 {
                continue;
            }
            let actions_empty = r.server.state(oid.0).is_none_or(|st| st.actions.nodes.is_empty());
            let has_do_command = r.server.state(oid.0).is_some_and(|st| {
                st.actions
                    .nodes
                    .iter()
                    .any(|n| n.kind == tsl_nwscript::commands::actions::kind::DO_COMMAND)
            });
            let spawn_script = String::from_utf8_lossy(&c.data.scripts[8]).to_ascii_lowercase();
            let ud_script = String::from_utf8_lossy(&c.data.scripts[11]).to_ascii_lowercase();
            if !has_do_command
                && matches!(
                    ud_script.as_str(),
                    "k_ptar_bith_ud" | "k_ptar_dancer_ud" | "k_bith_userdef" | "k_dancer_ud"
                )
            {
                wake_user_defined.push(oid.0);
            } else if actions_empty
                && matches!(spawn_script.as_str(), "k_ptar_dancer_sp" | "k_dancer_os")
            {
                wake_user_defined.push(oid.0);
            } else if c.data.object.animation == 10000 {
                if matches!(spawn_script.as_str(), "k_bar_spawn" | "k_bar_spawn2" | "k_bar_spawn3") {
                    restore_anim.push((oid.0, 0x28b9));
                } else if matches!(spawn_script.as_str(), "k_bar_spawnp" | "k_bar_spawnp2") {
                    restore_anim.push((oid.0, 0x28ba));
                } else if spawn_script == "k_dancer_spawn" {
                    if let Some(anim) = tsl_nwscript::commands::actions::creature_animation(16) {
                        restore_anim.push((oid.0, anim as u32));
                    }
                }
            }
        }
    }
    for (id, anim) in restore_anim {
        if let Some(area) = r.server.area.as_mut()
            && let Some(crate::area::Thing::Creature(c)) = area.objects.get_mut(&tsl_world::ObjectId(id))
        {
            c.data.object.set_animation(anim);
        }
    }
    for id in &wake_user_defined {
        if let Some(anim) = tsl_nwscript::commands::actions::creature_animation(16) {
            r.server.state_mut(*id).motion.animation = anim as u32;
        }
    }
    let s = &mut r.server;
    for id in wake_user_defined {
        s.events.add_delta(
            &s.clock,
            0,
            0,
            id,
            id,
            events::kind::SIGNAL_EVENT,
            Data::Script(ScriptEvent {
                integers: vec![1011],
                ..ScriptEvent::new(script_event::USER_DEFINED)
            }),
        );
    }
}

/// The player joins the module it moved to (LoadCharacterStart: the server's first player entry
/// takes the new creature, CreateParty, MovePlayerToArea, PositionParty): GetFirstPC answers it
/// from now on, and the party's events are queued. False when no player was waiting to join (a
/// saved game's load, or a join already made).
pub fn player_joins(r: &mut Runner) -> bool {
    if r.server.player_override.take().is_none() {
        return false;
    }
    queue_party_events(r);
    true
}

/// The module's own load events: LoadGIT's OnEnter for each of a template GIT's creatures, then
/// LoadModuleFinish's OnModuleLoad.
fn queue_module_events(r: &mut Runner) {
    let s = &mut r.server;
    if s.load != LoadKind::Templates {
        return;
    }
    let module = s.module.id;
    let area = s.area_id();
    for c in s.git_creatures.clone() {
        s.events.add_delta(&s.clock, 0, 0, c, area, events::kind::SIGNAL_EVENT, Data::Script(ScriptEvent { integers: vec![0], ..ScriptEvent::new(script_event::ENTERED) }));
    }
    s.events.add_delta(&s.clock, 0, 0, module, module, events::kind::SIGNAL_EVENT, Data::Script(ScriptEvent::new(script_event::MODULE_LOAD)));
}

/// The party's events as the player joins: CreateParty's acquisitions (the party's equipment,
/// the player's first, then the party's inventory), the area's creatures raised to AI level 1,
/// the party's arrival in the triggers it stands in, OnClientEnter and the area's OnEnter.
fn queue_party_events(r: &mut Runner) {
    let s = &mut r.server;
    let module = s.module.id;
    let area = s.area_id();
    let pc = s.party.creatures.first().copied().unwrap_or(INVALID);
    let items: Vec<u32> = s.party.items.iter().map(|i| i.object.id.0).collect();
    // The party's equipped items, the player's first.
    let equipped: Vec<u32> = s
        .party
        .creatures
        .iter()
        .filter_map(|&id| s.area.as_ref()?.creature(tsl_world::ObjectId(id)))
        .flat_map(|c| c.data.equipment.iter().map(|(_, i)| i.object.id.0).collect::<Vec<_>>())
        .collect();
    let from_save = (s.load == LoadKind::Save) as i32;
    // The party's items are acquired as CreateParty makes them (the module's OnAcquireItem for
    // each): its equipment, then INVENTORY.res's items (the recordings: 340 = 23 + 317 for the
    // 001EBO test save, at its load and at a warp back into 001EBO alike).
    for item in equipped.into_iter().chain(items) {
        s.events.add_delta(&s.clock, 0, 0, pc, module, events::kind::SIGNAL_EVENT, Data::Script(ScriptEvent { objects: vec![item, INVALID], ..ScriptEvent::new(script_event::ACQUIRE_ITEM) }));
    }
    if pc != INVALID {
        increase_ai_level_priority(s);
        party_jumps_in(r);
        let s = &mut r.server;
        let mut queue = |caller: u32, object: u32, e: ScriptEvent| {
            s.events.add_delta(&s.clock, 0, 0, caller, object, events::kind::SIGNAL_EVENT, Data::Script(e));
        };
        queue(pc, module, ScriptEvent { objects: vec![pc], ..ScriptEvent::new(script_event::CLIENT_ENTER) });
        queue(pc, area, ScriptEvent { integers: vec![from_save], ..ScriptEvent::new(script_event::ENTERED) });
    }
}

/// The party arriving where it stands: each member's subareas from (a jump
/// with events: a trigger the player stands in gets its OnEnter), the player first.
pub fn party_jumps_in(r: &mut Runner) {
    let trap_radius = crate::trigger::trap_radius(&r.server.rules);
    let party = r.server.party.creatures.clone();
    for (i, &id) in party.iter().enumerate() {
        let s = &mut r.server;
        let Some(area) = s.area.as_mut() else { return };
        let Some(at) = area.get(tsl_world::ObjectId(id)).map(|t| t.object().position()) else { continue };
        let had = s.states.get(&id).map(|st| st.subareas.clone()).unwrap_or_default();
        let mover = crate::subarea::Mover { id: tsl_world::ObjectId(id), subareas: &had, party: true, leader: i == 0 };
        let Ok(moved) = area.update_subareas_on_jump(&mover, at, true, trap_radius) else { continue };
        if let Some(now) = moved.subareas {
            s.state_mut(id).subareas = now;
        }
        r.post_subarea_events(&moved.events);
    }
}

/// CSWSArea::IncreaseAILevelPriority, when a player enters the area: each creature
/// still at AI level 0, in the area's list (x) order, goes to level 1. The game raises each
/// placeable at level 0 that isn't static too, and
/// a door with a heartbeat script and clear: not here. The simulation's frames have no
/// time budget, so a level ends early only when an event falls due, and the creatures of a level
/// whose list also held the area's placeables got their updates that many times less often
/// (sim/tests/combat.rs's fight: the attacked creature never struck back); the placeables stay
/// in level 0's list, updated after the creatures each frame (placeable_update.rs).
pub fn increase_ai_level_priority(s: &mut crate::server::Server) {
    let Some(area) = s.area.as_ref() else { return };
    let raised: Vec<u32> = area.list.iter().filter(|id| area.creature(**id).is_some()).map(|id| id.0).collect();
    for id in raised {
        if s.ai.levels.get(&id) == Some(&0) {
            s.ai.set_level(id, 1);
        }
    }
}

/// Loads' events run (a player moving in joins after the module's own, `player_joins`), then
/// frames until `ms` of game time have passed (frames of 1/30 s). The client's party is set up
/// once the load's events have run.
pub fn run_load(r: &mut Runner, ms: u32, observer: &mut dyn Observer) {
    // Whenever encounters are active for this runner, register every encounter in the freshly
    // loaded area into `server.ai` BEFORE OnModuleLoad / OnAreaEnter / party_jumps_in run so
    // module-entry scripts calling `SetEncounterActive` (e.g. 204tel, 209tel, 504ond, 506ond)
    // and arrival spawns work across every module and save load.
    if r.encounters {
        r.enable_encounters();
    }
    r.queue_load_events();
    r.run_due_events(observer);
    // A player moving in joins once the module's own events have run.
    if player_joins(r) {
        r.run_due_events(observer);
    }
    set_leader(r, observer);
    let frames = ms / 33;
    for _ in 0..frames.max(1) {
        r.frame(33_333, observer);
    }
}

/// CSWParty::SetLeader for the player: the client's party is put together first
/// (`leader_change_begins`), k_hen_leadchng runs on the player, then the client's party answers
/// GetPartyMemberByIndex.
///
/// From a save, the party's inventory is acquired again then (OnAcquireItem for each item, as
/// the recordings show after k_hen_leadchng).
pub fn set_leader(r: &mut Runner, observer: &mut dyn Observer) {
    // The script runs only when SetLeader changed the first slot: not for a party of one.
    if leader_change_begins(r)
        && let Some(&pc) = r.server.party.client_slots.first()
    {
        r.run_script(LEADER_CHANGE, pc, observer);
    }
    leader_set(r);
}

/// What CSWParty::SetLeader does before it runs k_hen_leadchng on the leader: the
/// client's party has been put together by then (`assemble_client_party`), and its slots
/// rotate (each moves up one, the first to the end) until the table's leader (the player
/// unless a member leads) is first. True when that changed the first slot, which is what
/// makes SetLeader run the script: a party of one, or one whose first character already
/// leads, runs nothing.
pub fn leader_change_begins(r: &mut Runner) -> bool {
    assemble_client_party(r);
    let leader = r.server.party.leader_creature();
    let party = &mut r.server.party;
    let Some(slot) = party.client_slots.iter().position(|&c| c == leader) else { return false };
    let old = party.client_slots.first().copied().unwrap_or(INVALID);
    let changed = party.set_leader_slot(slot).is_some();
    // Always bind controlled creature to the active slot-0 leader (even when a save loads with a
    // companion already in slot 0 so `changed == false`).
    party.controlled = Some(leader);
    if changed {
        r.leader_perception(leader, old);
    }
    changed
}

/// CSWParty::AddCharacter for each of the party, as the client's party is put
/// together when a module loads, in `client_party_order`'s order. A character already in a slot
/// stays where it is; one without a server creature isn't added; the first slot takes the
/// leader's ranges (ranges.2da row 12), every other slot row 11's and a follow-leader action
/// (0x3d, a new group) on the character's queue. The recordings show the player holding one at every k_hen_leadchng
/// and the members at their next heartbeats.
pub fn assemble_client_party(r: &mut Runner) {
    for id in client_party_order(&r.server) {
        if r.server.party.client_slots.contains(&id) || r.creature_of(id).is_none() {
            continue;
        }
        let slot = r.server.party.client_slots.len();
        if slot >= 3 {
            break;
        }
        r.server.party.client_slots.push(id);
        // AddCharacter's ranges: row 12's for the first slot, row 11's for the others.
        r.add_character_ranges(id, slot);
        if slot != 0 {
            use tsl_nwscript::commands::actions::{GROUP_NEW, kind};
            r.queue_mut(id).add(kind::FOLLOW_LEADER, GROUP_NEW, Vec::new());
        }
    }
}

pub fn client_party_order(s: &crate::server::Server) -> Vec<u32> {
    use tsl_net::schedule::visible::{Candidate, CategoryProbe, SortViewer, ViewerCreature, sort_for_update};
    let p = &s.party;
    let Some(&pc) = p.creatures.first() else { return Vec::new() };
    let members: Vec<u32> = p.creatures.iter().skip(1).copied().collect();
    let Some(area) = s.area.as_ref() else { return members.into_iter().chain([pc]).collect() };
    let at = |id: u32| area.creature(tsl_world::ObjectId(id)).map(|c| c.data.object.position());
    let Some(player) = area.creature(tsl_world::ObjectId(pc)) else { return members.into_iter().chain([pc]).collect() };
    // The player's perception ranges (spot = primary, listen = secondary; 250 and 20 for a player).
    let (spot, listen) = if player.data.ranges_pending { (250.0, 20.0) } else { (f32::from_bits(player.data.primary_range) as f64, f32::from_bits(player.data.secondary_range) as f64) };
    let sort = |from: [f32; 3], walk: &[(u32, [f32; 3])], everything: bool| -> Vec<u32> {
        let viewer = SortViewer { position: from, in_area: true, creature: Some(ViewerCreature { transit_position: from, spot, listen }), module: true };
        let candidates: Vec<Candidate> = walk
            .iter()
            .map(|&(id, position)| Candidate { id, found: true, kind: 5, position, always: Some(false), probe: CategoryProbe { id, creature_520: Some(0), ..Default::default() } })
            .collect();
        sort_for_update(&viewer, pc, || everything, &candidates).into_iter().map(|e| e.id.0).collect()
    };
    let player_at = at(pc).unwrap_or([0.0; 3]);
    // Where each member stood when the update could first see it, in the area's list order then.
    let mut walk: Vec<(u32, [f32; 3])> = Vec::new();
    for &id in &members {
        let spot = p.spawned_at.iter().find(|s| s.0 == id).map(|s| s.1).or_else(|| at(id)).unwrap_or([0.0; 3]);
        let i = walk.iter().position(|w| w.1[0] >= spot[0]).unwrap_or(walk.len());
        walk.insert(i, (id, spot));
    }
    let early = sort(p.arrival.unwrap_or(player_at), &walk, false);
    // The rest, once the player is in: every object listed, measured from the player.
    let rest: Vec<(u32, [f32; 3])> = area.list.iter().map(|o| o.0).filter(|id| members.contains(id) && !early.contains(id)).filter_map(|id| Some((id, at(id)?))).collect();
    let late = sort(player_at, &rest, true);
    early.into_iter().chain([pc]).chain(late).collect()
}

/// What follows the leader-change script: the client's party answers, and the party's
/// inventory is acquired again (the recordings' second wave of 317 after k_hen_leadchng, at the
/// 001EBO test save's load and at a warp back into 001EBO alike).
pub fn leader_set(r: &mut Runner) {
    if let Some(&pc) = r.server.party.creatures.first()
        && !r.server.party.client_ready
    {
        let module = r.server.module.id;
        let items: Vec<u32> = r.server.party.items.iter().map(|i| i.object.id.0).collect();
        for item in items {
            r.signal(pc, module, ScriptEvent { objects: vec![item, INVALID], ..ScriptEvent::new(script_event::ACQUIRE_ITEM) });
        }
    }
    r.server.party.client_ready = true;
}

/// The script CSWParty::SetLeader runs on the new leader.
pub const LEADER_CHANGE: &[u8] = b"k_hen_leadchng";

/// What redemption --scripts prints: a save's (or a module's, from its templates) load run for
/// `ms` of game time, a line per script run (nested ones indented, stored actions with their
/// resume point, stops), then what the simulation didn't model.
pub fn script_log(game: &std::path::Path, save: Option<&std::path::Path>, module: Option<&str>, ms: u32) -> Result<Vec<String>, String> {
    let server = match (save, module) {
        (Some(save), _) => crate::server::Server::load_save(game, save)?,
        (None, Some(module)) => crate::server::Server::load_module(game, module)?,
        (None, None) => return Err("--scripts needs a save or a module".into()),
    };
    let defs = crate::script::definitions(game)?;
    let mut r = Runner::new(server, defs);
    r.log = Some(Vec::new());
    run_load(&mut r, ms, &mut crate::script::Quiet);
    let mut out = vec![format!("scripts: module {}, {} ms of game time", r.server.module.name, ms)];
    out.extend(r.log.take().unwrap_or_default());
    out.push(format!("scripts: {} runs, {} engine calls, {} events still queued", r.stats.runs, r.stats.calls, r.server.events.len()));
    if !r.stats.not_modelled.is_empty() {
        let list: Vec<String> = r.stats.not_modelled.iter().map(|(n, c)| format!("{n} {c}")).collect();
        out.push(format!("scripts: stopped at routines not modelled: {}", list.join(", ")));
    }
    if !r.stats.missing_scripts.is_empty() {
        let list: Vec<&String> = r.stats.missing_scripts.keys().collect();
        out.push(format!("scripts: missing {list:?}"));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use tsl_nwscript::commands::globals;

    fn game_dir() -> Option<PathBuf> {
        for var in ["REDEMPTION_GAME_DIR", "TSL_GAME_DIR"] {
            if let Ok(v) = std::env::var(var) {
                let p = PathBuf::from(v);
                if p.join("chitin.key").exists() {
                    return Some(p);
                }
            }
        }
        let steam = PathBuf::from(r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II");
        steam.join("chitin.key").exists().then_some(steam)
    }

    #[test]
    fn visas_post_telos_module_classification_excludes_pre_telos_and_cutscenes() {
        for pre in [
            "", "001ebo", "002ebo", "003ebo", "005ebo", "007ebo", "101per", "106per", "107per",
            "151har", "154har", "853nih", "853NIH", "950cor",
        ] {
            assert!(!is_post_telos_module(pre), "{pre:?} must NOT count as post-Telos");
        }
        for post in [
            "201tel", "201TEL", "203tel", "262tel", "301nar", "401dxn", "501ond", "601dan",
            "701kor", "851nih", "852nih", "901mal",
        ] {
            assert!(is_post_telos_module(post), "{post:?} MUST count as Telos/post-Telos");
        }
    }

    #[test]
    fn visas_853nih_gated_pre_telos_and_fires_once_after_201tel() {
        let Some(game) = game_dir() else {
            return;
        };
        let defs = crate::script::definitions(&game).expect("nwscript definitions");

        // 1. Pre-Telos on Peragus Hangar (`106per`) AND pre-Telos Ebon Hawk hyperspace (`003ebo`
        //    with `003EBO_BACKGROUND = 8`): reaching >= 75 LS must NOT trigger `853NIH` and must
        //    leave `000_Event_Movie == 0` and `003EBO_VISAS_ARRIVES == 0`.
        for (module, ebo_bg) in [("106per", 0u8), ("003ebo", 8u8)] {
            let server = crate::server::Server::load_module(&game, module).expect("load pre-Telos module");
            let mut r = Runner::new(server, defs.clone());
            queue_load_events(&mut r);
            if ebo_bg != 0 {
                globals::set_value_number(&mut r.server.globals, b"003EBO_BACKGROUND", ebo_bg);
            }
            globals::set_value_number(&mut r.server.globals, b"000_Event_Movie", 0);
            globals::set_value_boolean(&mut r.server.globals, b"003EBO_VISAS_ARRIVES", 0);
            globals::set_value_number(&mut r.server.globals, b"G_PC_Align_Val", 85);
            globals::set_value_number(&mut r.server.globals, b"G_PC_Light_Total", 60);

            assert!(
                !has_arrived_on_telos(&r),
                "module {module} (003EBO_BACKGROUND={ebo_bg}) must still be pre-Telos"
            );

            let pc = r.server.party.creatures.first().copied().unwrap_or(INVALID);
            let res = r.run_script(b"k_align_movie", pc, &mut crate::script::Quiet);
            assert!(res.is_some());
            assert_eq!(
                r.server.presentation.move_to_module, 0,
                "k_align_movie must NOT jump to 853NIH in {module} before Telos arrival"
            );
            assert!(
                !r.server.presentation.module.eq_ignore_ascii_case("853nih"),
                "presentation module must not be 853NIH pre-Telos in {module}"
            );
            assert_eq!(
                globals::get_value_number(&r.server.globals, b"000_Event_Movie").1,
                0,
                "000_Event_Movie must stay 0 pre-Telos so Visas triggers once on Telos"
            );
            assert_eq!(
                globals::get_value_boolean(&r.server.globals, b"003EBO_VISAS_ARRIVES").1,
                0,
                "003EBO_VISAS_ARRIVES must stay 0 pre-Telos"
            );
        }

        // 2. Arriving on Telos (`201tel`) latches `PR_TELOS_ARRIVED = 1`; the very next
        //    `k_align_movie` run triggers `StartNewModule("853NIH")` cleanly and sets
        //    `000_Event_Movie = 1` so it never fires a second time.
        let server = crate::server::Server::load_module(&game, "201tel").expect("load 201tel");
        let mut r = Runner::new(server, defs);
        queue_load_events(&mut r);
        assert!(has_arrived_on_telos(&r), "201tel must unlock Telos arrival gate");
        assert_eq!(
            globals::get_value_number(&r.server.globals, GLOBAL_TELOS_ARRIVED.as_bytes()).1,
            1,
            "PR_TELOS_ARRIVED must latch to 1 on 201tel load"
        );

        globals::set_value_number(&mut r.server.globals, b"000_Event_Movie", 0);
        globals::set_value_boolean(&mut r.server.globals, b"003EBO_VISAS_ARRIVES", 0);
        globals::set_value_number(&mut r.server.globals, b"G_PC_Align_Val", 85);
        globals::set_value_number(&mut r.server.globals, b"G_PC_Light_Total", 60);

        let pc = r.server.party.creatures.first().copied().unwrap_or(INVALID);
        let res = r.run_script(b"k_align_movie", pc, &mut crate::script::Quiet);
        assert!(matches!(res, Some(Ok(()))), "k_align_movie must execute cleanly on 201tel: {res:?}");
        assert_eq!(
            r.server.presentation.move_to_module, 1,
            "k_align_movie must request module transition after Telos arrival"
        );
        assert!(
            r.server.presentation.module.eq_ignore_ascii_case("853nih"),
            "k_align_movie must target 853NIH on Telos, got {:?}",
            r.server.presentation.module
        );
        assert_eq!(
            globals::get_value_number(&r.server.globals, b"000_Event_Movie").1,
            1,
            "000_Event_Movie must be set to 1 after firing once"
        );

        // 3. Subsequent `k_align_movie` run must NOT re-trigger `853NIH`.
        r.server.presentation.move_to_module = 0;
        r.server.presentation.module.clear();
        let res2 = r.run_script(b"k_align_movie", pc, &mut crate::script::Quiet);
        assert!(matches!(res2, Some(Ok(()))));
        assert_eq!(
            r.server.presentation.move_to_module, 0,
            "k_align_movie must NOT re-trigger 853NIH after 000_Event_Movie == 1"
        );
    }

    #[test]
    fn round10_207tel_bith_band_save_serialization_and_recovery() {
        let Some(game) = game_dir() else { return };
        let Ok(defs) = crate::script::definitions(&game) else { return };

        // 1. Fresh 207tel: step until all 3 Bith musicians are actively looping `0x278a` (`dance`)
        //    with `[PLAY_ANIMATION, DO_COMMAND(k_ptar_bith_ud)]`.
        let server = crate::server::Server::load_module(&game, "207tel").expect("load 207tel");
        let mut r = Runner::new(server, defs.clone());
        queue_load_events(&mut r);
        let mut obs = crate::script::Quiet;
        for _ in 0..45 {
            r.frame(100_000, &mut obs);
        }
        let bith_ids = |runner: &Runner| -> Vec<u32> {
            runner
                .server
                .area
                .as_ref()
                .map(|a| {
                    a.list
                        .iter()
                        .filter_map(|&oid| {
                            let c = a.creature(oid)?;
                            let tag = String::from_utf8_lossy(&c.data.object.tag);
                            tag.to_ascii_lowercase().contains("bith").then_some(oid.0)
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        let ids = bith_ids(&r);
        assert_eq!(ids.len(), 3, "207tel must contain all 3 Bith musicians");
        for &id in &ids {
            let st = r.server.state(id).expect("bith state");
            assert_eq!(st.motion.animation, 0x278a, "fresh bith {id:#x} must play 0x278a (dance)");
            assert!(
                st.actions
                    .nodes
                    .iter()
                    .any(|n| n.kind == tsl_nwscript::commands::actions::kind::DO_COMMAND),
                "fresh bith {id:#x} must have ActionDoCommand continuation"
            );
        }

        // 2. Cross-module save regression (`save.rs::fill`): transition from `207tel` to `208tel`
        //    so `207tel` is stashed in `self.visited` while `self.resman` is mounted to `208tel`,
        //    then serialize `SavedGame` and verify `207tel.git` STILL preserves `ActionId=37`
        //    (`ActionDoCommand(k_ptar_bith_ud)`) for all 3 Bith musicians!
        r.server
            .enter_module_without_save("208tel", None)
            .expect("move 207tel -> 208tel");
        assert!(
            r.server.visited.contains_key("207tel"),
            "leaving 207tel must stash 207tel in server.visited"
        );
        let env = tsl_world::save::env::GameEnv::open(&game).expect("GameEnv::open");
        let mut saved = env.new_game();
        let _report = r
            .server
            .save_game(&mut saved, &env.res, &env.talk, None)
            .expect("save_game from 208tel");
        let stashed_207 = saved
            .states
            .iter()
            .find(|m| m.name.eq_ignore_ascii_case("207tel"))
            .expect("saved.states must include visited 207tel");
        let raw_creatures = match stashed_207.git_raw.get("Creature List") {
            Some(tsl_world::save::gff::F::List(l)) => l,
            other => panic!("expected Creature List in saved 207tel git_raw, got {other:?}"),
        };
        let mut checked_bith = 0usize;
        for entry in raw_creatures {
            let is_bith = matches!(
                entry.get("ObjectId"),
                Some(tsl_world::save::gff::F::Value(_, oid)) if ids.contains(oid)
            );
            if !is_bith {
                continue;
            }
            checked_bith += 1;
            let al = match entry.get("ActionList") {
                Some(tsl_world::save::gff::F::List(l)) => l,
                other => panic!("bith must have ActionList in cross-module save, got {other:?}"),
            };
            let kinds: Vec<u32> = al.iter().filter_map(|n| n.value("ActionId")).collect();
            assert!(
                kinds.contains(&tsl_nwscript::commands::actions::kind::DO_COMMAND),
                "cross-module save from 208tel MUST preserve ActionId=37 (DO_COMMAND) for 207tel Bith musician! got {kinds:?}"
            );
        }
        assert_eq!(checked_bith, 3, "must verify all 3 Bith musicians in cross-module 207tel save");

        // 3. Existing broken-save recovery (`000001 - AUTOSAVE` failure mode) on BOTH
        //    `LoadKind::Save` AND `LoadKind::SavedState`: strip `ActionId=37` leaving orphaned
        //    `[PLAY_ANIMATION(10122, first=0)]` + `animation_started = (0, 0)` + `motion = 10000`,
        //    and prove `queue_load_events` immediately heals all 3 Bith musicians to continuous
        //    `0x278a` (`dance`) across `t = 0..15s`!
        for kind in [LoadKind::Save, LoadKind::SavedState] {
            let server2 = crate::server::Server::load_module(&game, "207tel").expect("load 207tel");
            let mut r2 = Runner::new(server2, defs.clone());
            queue_load_events(&mut r2);
            for _ in 0..45 {
                r2.frame(100_000, &mut obs);
            }
            let ids2 = bith_ids(&r2);
            for &id in &ids2 {
                let st = r2.server.state_mut(id);
                st.actions
                    .nodes
                    .retain(|n| n.kind != tsl_nwscript::commands::actions::kind::DO_COMMAND);
                st.actions.animation_started = (0, 0);
                st.motion.animation = 10000;
            }
            r2.server.load = kind;
            queue_load_events(&mut r2);
            // Must immediately seed 0x278a and stay in 0x278a across 15 full seconds!
            for &id in &ids2 {
                assert_eq!(
                    r2.server.state(id).unwrap().motion.animation,
                    0x278a,
                    "{kind:?}: bith {id:#x} must immediately seed 0x278a on load"
                );
            }
            for step in 1..=150 {
                r2.frame(100_000, &mut obs);
                if step >= 35 {
                    for &id in &ids2 {
                        let st = r2.server.state(id).unwrap();
                        assert_eq!(
                            st.motion.animation, 0x278a,
                            "{kind:?}: bith {id:#x} dropped out of 0x278a at step={step}!"
                        );
                        assert!(
                            st.actions
                                .nodes
                                .iter()
                                .any(|n| n.kind == tsl_nwscript::commands::actions::kind::DO_COMMAND),
                            "{kind:?}: bith {id:#x} lost DO_COMMAND at step={step}!"
                        );
                    }
                }
            }
        }
    }
}
