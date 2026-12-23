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
    queue_module_events(r);
    if r.server.player_override.is_none() {
        queue_party_events(r);
    }
    restore_ambient_animations_on_save_load(r);
}

/// Restores ambient Cantina musician, Twi'lek dancer, and seated bar-patron animations when
/// loading a saved game whose `ActionList` / `DelayCommand` chain or `Animation` was cleared
/// (including existing saves created before `ActionList`/`Animation` persistence).
fn restore_ambient_animations_on_save_load(r: &mut Runner) {
    if r.server.load != LoadKind::Save {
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
            let spawn_script = String::from_utf8_lossy(&c.data.scripts[8]).to_ascii_lowercase();
            let ud_script = String::from_utf8_lossy(&c.data.scripts[11]).to_ascii_lowercase();
            if actions_empty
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
