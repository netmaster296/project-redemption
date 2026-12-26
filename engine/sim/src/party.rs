//! The party across modules: where the party stands when a module has loaded
//! (CServerExoAppInternal::MovePlayerToArea and CSWPartyTable::PositionParty), the client's
//! party (CSWParty: AddCharacter, RemoveCharacter, SetLeader's rotation) and what the script
//! functions that change the party do (AddPartyMember, RemovePartyMember
//! RemoveNPCFromPartyToBase, SetPartyLeader).
//!
//! The members are made in the party table's order after the player (`Server::load_party`)
//! the player placed at the start waypoint's (or the entry point's) safe location and the
//! members around it in the formation's offsets (`Server::place_party`); the client's party
//! is put together at the load's leader change (`load::assemble_client_party`).

use tsl_nwscript::commands::INVALID;
use tsl_nwscript::commands::actions::{GROUP_NEW, kind as action};
use tsl_world::ObjectId;

use crate::Thing;
use crate::script::Runner;
use crate::server::{Party, Server};
use crate::transition;

/// CSWParty's slots (the client's party holds three characters); `Party::max_slots` = 4 is the
/// DLL's `party_slots = 4` layout.
pub const SLOTS: usize = 3;
/// The slots with `party_slots = 4`.
pub const SLOTS_FOUR: usize = 4;
/// CSWPartyTable's members in the game's layout (the NPCs in the party besides the player);
/// `Party::max_members` = 3 is the `party_max = 3` layout (`Party::member_cap`).
pub const MAX_MEMBERS: usize = 2;

impl crate::server::Party {
    /// The client party's slots: 3, or 4 with `max_slots` set.
    pub fn slot_cap(&self) -> usize {
        self.max_slots.clamp(SLOTS, SLOTS_FOUR)
    }

    /// The members the table holds: 2, or 3 with `max_members` set.
    pub fn member_cap(&self) -> usize {
        self.max_members.clamp(MAX_MEMBERS, 3)
    }
}
/// The NPC numbers (NPC_ATTON .. NPC_DISCIPLE).
pub const NPCS: i32 = 12;
/// The puppet numbers (PUP_SENSORBALL, PUP_OTHER1, PUP_OTHER2).
pub const PUPPETS: i32 = 3;

/// The client's formation (CSWParty and : the first and second follower's offset from
/// the leader, facing +y; : the "inverted" flag). Built by the constructor of the client
/// app, so it is not rebuilt when a module loads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Formation {
    pub offsets: [[f32; 3]; 2],
    /// The third follower's offset (slot 3 of `party_slots = 4`: the formation's third offset,
    /// which the game's tables leave at zero: straight behind on the trail).
    pub third: [f32; 3],
    pub inverted: bool,
}

impl Default for Formation {
    fn default() -> Self {
        Formation { offsets: transition::FORMATION, third: transition::FORMATION_THIRD, inverted: false }
    }
}

impl Formation {
    /// `CSWParty::InvertFormation`: the x of each offset negated in place (nothing
    /// swaps them) and the flag flipped. Called by `TestAndResetPath` when a follower's path is
    /// blocked.
    pub fn invert(&mut self) {
        for offset in self.offsets.iter_mut() {
            offset[0] = -offset[0];
        }
        self.third[0] = -self.third[0];
        self.inverted = !self.inverted;
    }

    /// : formation 0's offsets, the two swapped when the flag is set.
    pub fn set_formation_zero(&mut self) {
        self.offsets = transition::FORMATION;
        if self.inverted {
            self.offsets.swap(0, 1);
        }
    }
}

impl Party {
    /// The NPC number of one of the party's creatures (-1 for the player).
    pub fn npc_of(&self, id: u32) -> Option<i32> {
        self.creatures.iter().position(|&c| c == id).and_then(|i| self.npcs.get(i).copied())
    }

    /// The non-negative NPC slot (0..11) for a party companion creature (None for PC or outsiders).
    pub fn npc_of_creature(&self, id: u32) -> Option<i32> {
        self.npc_of(id)
            .filter(|&n| n >= 0)
            .or_else(|| self.npc_objects.iter().find_map(|(&n, &cid)| (cid == id && n >= 0).then_some(n)))
    }

    /// The creature of a member NPC, `GetNPCObject` for one that has joined.
    pub fn creature_of_npc(&self, npc: i32) -> Option<u32> {
        if npc < 0 {
            return None;
        }
        self.npcs.iter().position(|&n| n == npc).and_then(|i| self.creatures.get(i).copied())
    }

    /// CSWPartyTable : the leader's NPC number, -1 when it is the player. The save's
    /// PT_IS_LEADER member (what perception reads before the leader change) or PT_CONTROLLED_NP.
    pub fn leader_npc(&self) -> i32 {
        let Some(table) = self.table.as_ref() else { return -1 };
        match table.members.iter().find(|m| m.is_leader) {
            Some(m) => m.npc as i32,
            None => i32::try_from(table.controlled_npc).ok().filter(|n| table.members.iter().any(|m| m.npc == *n as i64)).unwrap_or(-1),
        }
    }

    /// The creature of the table's leader: the player unless a member leads.
    pub fn leader_creature(&self) -> u32 {
        self.creature_of_npc(self.leader_npc()).or_else(|| self.creatures.first().copied()).unwrap_or(INVALID)
    }

    pub fn set_leader_npc(&mut self, npc: i32) {
        if let Some(table) = self.table.as_mut() {
            for m in table.members.iter_mut() {
                m.is_leader = m.npc == npc as i64;
            }
        }
    }

    /// The character a player controls (GetFirstPC): the first slot's creature once SetLeader
    /// has made one the leader, else the player's.
    pub fn controlled_creature(&self) -> u32 {
        self.controlled.or_else(|| self.creatures.first().copied()).unwrap_or(INVALID)
    }

    /// CSWParty::AddCharacter's slot: the first free slot takes the character; one
    /// already in a slot stays. Some(true) when it was added, Some(false) when it was there
    /// None when the slots are full.
    pub fn add_character(&mut self, id: u32) -> Option<bool> {
        if self.client_slots.contains(&id) {
            return Some(false);
        }
        if self.client_slots.len() >= self.slot_cap() {
            return None;
        }
        self.client_slots.push(id);
        Some(true)
    }

    pub fn remove_character(&mut self, id: u32) -> bool {
        match self.client_slots.iter().position(|&c| c == id) {
            Some(at) => {
                self.client_slots.remove(at);
                true
            }
            None => false,
        }
    }

    /// CSWParty::SetLeader's rotation: with two or more characters and a slot
    /// other than 0, the slots rotate (each step the first goes to the end) until that
    /// character is first. The new first character when slot 0's changed.
    pub fn set_leader_slot(&mut self, slot: usize) -> Option<u32> {
        if self.client_slots.len() < 2 || slot == 0 || slot >= self.client_slots.len() {
            return None;
        }
        let target = self.client_slots[slot];
        while self.client_slots[0] != target {
            self.client_slots.rotate_left(1);
        }
        Some(target)
    }
}

impl Server {
    /// `CSWPartyTable::GetNPCObject(npc, 1, 1)` for an NPC with no creature: a new creature from
    /// the availnpcN file the game last wrote (an NPC who was switched away from, else the save's),
    /// AI level 3, its id (then its items') the next. INVALID when the NPC isn't available or has
    /// no file.
    pub(crate) fn make_npc_creature(&mut self, npc: i32) -> u32 {
        let Some((c, vars)) = self.load_npc_creature(npc) else { return INVALID };
        let id = c.object.id.0;
        self.register_creature(c, vars);
        self.ai.set_level(id, 3);
        self.party.npc_objects.insert(npc, id);
        id
    }

    /// The creature `make_npc_creature` registers, made but not placed anywhere (CSWSCreature
    /// loaded from GAMEINPROGRESS:AVAILNPC<npc>: its id, then its items'): the file the game last
    /// wrote (an NPC who was switched away from, or made available by a script) else the save's
    /// availnpcN. None when the NPC isn't available or has no file.
    pub(crate) fn load_npc_creature(&mut self, npc: i32) -> Option<(tsl_world::Creature, Option<tsl_nwscript::commands::locals::Image>)> {
        let available = (0..NPCS).contains(&npc) && self.party.table.as_ref().and_then(|t| t.npcs.get(npc as usize)).is_some_and(|a| a.available);
        if !available {
            return None;
        }
        if let Some((mut c, vars)) = self.party.npc_saved.get(&npc).cloned() {
            self.renew_ids(&mut c);
            c.party_member = 0;
            return Some((c, vars));
        }
        self.saved_utc(&format!("availnpc{npc}"))
    }

    /// The puppet's creature as `load_npc_creature` makes an NPC's (GAMEINPROGRESS:AVAILPUP<n>:
    /// the file a script's AddAvailablePUP wrote, else the save's availpupN). None when the
    /// puppet isn't available or has no file.
    pub(crate) fn load_puppet_creature(&mut self, puppet: i32) -> Option<(tsl_world::Creature, Option<tsl_nwscript::commands::locals::Image>)> {
        let available = (0..PUPPETS).contains(&puppet) && self.party.table.as_ref().and_then(|t| t.puppets_available.get(puppet as usize)).is_some_and(|a| a.available);
        if !available {
            return None;
        }
        if let Some((mut c, vars)) = self.party.puppet_saved.get(&puppet).cloned() {
            self.renew_ids(&mut c);
            return Some((c, vars));
        }
        self.saved_utc(&format!("availpup{puppet}"))
    }

    /// The bytes of the save's archive entry of that name (a .utc as the game wrote it): the files
    /// GAMEINPROGRESS holds after a load, which empties the folder and extracts SAVEGAME.sav into it.
    fn saved_utc_bytes(&self, name: &str) -> Option<Vec<u8>> {
        use tsl_formats::ResType;
        let dir = self.save_dir.clone()?;
        let save = tsl_formats::save::Save::open(&dir).ok()?;
        let game = save.game.as_ref()?;
        let entry = game.archive.find(name, ResType(2027))?;
        game.archive.read(entry).ok()
    }

    /// A creature loaded from the save's archive entry of that name (a .utc as the game wrote
    /// it).
    pub(crate) fn saved_utc(&mut self, name: &str) -> Option<(tsl_world::Creature, Option<tsl_nwscript::commands::locals::Image>)> {
        use tsl_world::gff::File;
        let bytes = self.saved_utc_bytes(name)?;
        let file = File::new(&bytes)?;
        Some(self.npc_creature(&file))
    }

    /// GAMEINPROGRESS:PC of the save the game stands on, for `LoadFromTemplate("PC")` into the creature
    /// SwitchPlayerCharacter has just made (`new_creature` took its id: the file's own is not taken, and
    /// only its items take the next ids, equipment first). None when the save holds no pc.utc.
    pub(crate) fn saved_pc(&mut self) -> Option<(tsl_world::Creature, Option<tsl_nwscript::commands::locals::Image>)> {
        let bytes = self.saved_utc_bytes("pc")?;
        self.pc_from_file(&bytes)
    }

    pub(crate) fn pc_from_file(&mut self, bytes: &[u8]) -> Option<(tsl_world::Creature, Option<tsl_nwscript::commands::locals::Image>)> {
        use tsl_world::gff::File;
        let file = File::new(bytes)?;
        let talk = self.talk_table();
        let talk_ref: &dyn tsl_world::loc::Talk = match &talk {
            Some(t) => &**t,
            None => &tsl_world::NoTalk,
        };
        let mut scratch = self.ids;
        let (mut c, _made) = tsl_world::git::load_saved_creature(&file, 0, &mut scratch, &self.resman, talk_ref, &self.rules);
        self.renew_item_ids(&mut c);
        Some((c, crate::server::read_var_table(&file, 0)))
    }

    /// Where the party stands in a module it has just entered: MovePlayerToArea's start (the
    /// waypoint tagged `start`, else the module's entry point; with a waypoint the player takes
    /// its facing) moved by ComputeSafeLocation within 20 m of the player's own walker, then
    /// CSWPartyTable::PositionParty: each member (the first two, in table order) at its
    /// formation spot round the leader turned by the leader's yaw, moved by ComputeSafeLocation
    /// within 10 m, with the leader's orientation, the area's list put back in x order as each
    /// is set (SetPosition's update). A saved game puts no one: PositionParty's skip flag.
    pub fn place_party(&mut self, start: Option<&[u8]>) {
        let Some(&pc) = self.party.creatures.first() else { return };
        let entry = (self.module.entry_position, transition::facing(self.module.entry_direction));
        let Some(area) = self.area.as_mut() else { return };
        let (at, facing) = {
            let waypoints: Vec<&tsl_world::object::Object> = area
                .things()
                .filter_map(|t| match t {
                    Thing::Waypoint(w) => Some(&w.object),
                    _ => None,
                })
                .collect();
            match start {
                Some(tag) => {
                    let found = transition::start_waypoint(waypoints.iter().map(|w| &w.tag), tag).is_some();
                    let (position, facing) = transition::arrival(waypoints.iter().copied(), tag, entry);
                    (position, found.then_some(facing))
                }
                None => (entry.0, None),
            }
        };
        let rules = &self.rules;
        let walker_of = |area: &crate::server::SimArea, id: u32| area.creature(ObjectId(id)).map(|c| crate::place::walker(&c.data, rules));
        let Some(walker) = walker_of(area, pc) else { return };
        // The place the player is going to: what the update measures from until it is in.
        self.party.arrival = Some(at);
        let player = area.arrive(&walker, at);
        if let Some(facing) = facing
            && let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(pc))
        {
            c.data.object.set_orientation(facing.map(f32::to_bits));
        }
        area.set_position(ObjectId(pc), player.map(f32::to_bits), true);
        let Some(orientation) = area.creature(ObjectId(pc)).map(|c| c.data.object.orientation()) else { return };
        let members: Vec<u32> = self.party.creatures.iter().skip(1).take(self.party.member_cap()).copied().collect();
        let offsets = self.party.formation.offsets;
        for (slot, id) in members.into_iter().enumerate() {
            let Some(walker) = walker_of(area, id) else { continue };
            let offset = if slot >= 2 { self.party.formation.third } else { offsets[slot] };
            let spot = area.follower_at(&walker, player, orientation, offset);
            area.set_position(ObjectId(id), spot.map(f32::to_bits), true);
            if let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(id)) {
                c.data.object.set_orientation(orientation.map(f32::to_bits));
            }
        }
    }
}

/// ranges.2da's row for the party's leader (PercepRngPlayer: 250 and 20 in the install) and for
/// every other character of the client's party (PercepRngDefault: 20 and 20), as
/// CSWParty::AddCharacter and CSWParty::SetLeader read them
/// (`C2DA::GetFLOATEntry(0xc, "PrimaryRange")`... `(0xb, "SecondaryRange")`).
pub const LEADER_RANGES_ROW: i32 = 0xc;
pub const FOLLOWER_RANGES_ROW: i32 = 0xb;

impl Runner {
    /// CSWParty::AddCharacter for a character the client has now (its slot; the first
    /// slot's creature takes ranges.2da row 12's PrimaryRange and SecondaryRange as its spot and
    /// listen distances after the client sends its inventory status, any
    /// other slot's row 11's and the follow-leader action (type 0x3d, a new group). True when
    /// it was added.
    pub fn client_add(&mut self, id: u32) -> bool {
        if self.creature_of(id).is_none() {
            return false;
        }
        let slot = self.server.party.client_slots.len();
        if self.server.party.add_character(id) != Some(true) {
            return false;
        }
        self.add_character_ranges(id, slot);
        if slot != 0 {
            self.queue_mut(id).add(action::FOLLOW_LEADER, GROUP_NEW, Vec::new());
        }
        true
    }

    /// CSWParty::AddCharacter's ranges: the creature
    /// put in slot `slot` takes ranges.2da row 12's (the first slot) or row 11's ranges.
    pub fn add_character_ranges(&mut self, id: u32, slot: usize) {
        let row = if slot == 0 { LEADER_RANGES_ROW } else { FOLLOWER_RANGES_ROW };
        let ranges = self.ranges_row(row);
        self.set_perception_ranges(id, ranges, if slot == 0 { "AddCharacter, the first slot" } else { "AddCharacter" });
    }

    /// `C2DA::GetFLOATEntry(row, "PrimaryRange" / "SecondaryRange")` on ranges.2da as CSWParty
    /// reads it: a value the table lacks leaves the caller's local, 0.0 (the lift's start).
    pub fn ranges_row(&self, row: i32) -> (f32, f32) {
        let rules = &self.server.rules;
        let cell = |column: &str| tsl_world::rules::Rules::float(rules, tsl_world::rules::Table::Ranges, row, column).filter(|f| f.1).map_or(0.0, |f| f.0);
        (cell("PrimaryRange"), cell("SecondaryRange"))
    }

    pub fn set_perception_ranges(&mut self, id: u32, (primary, secondary): (f32, f32), why: &str) {
        let Some(Thing::Creature(c)) = self.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(id))) else { return };
        if c.data.ranges_pending {
            return;
        }
        let before = (f32::from_bits(c.data.primary_range), f32::from_bits(c.data.secondary_range));
        c.data.primary_range = primary.to_bits();
        c.data.secondary_range = secondary.to_bits();
        let line = format!("party: perception ranges of {id:#x}: spot {} listen {} -> spot {primary} listen {secondary} ({why})", before.0, before.1);
        self.party_note(line);
    }

    pub fn leader_perception(&mut self, leader: u32, old: u32) {
        let ranges = self.ranges_row(LEADER_RANGES_ROW);
        self.set_perception_ranges(leader, ranges, "SetLeader, the new leader");
        if old == leader || self.creature_of(old).is_none() {
            return;
        }
        self.clear_perception(leader);
        self.set_visibility_list(leader, Some(old));
        let ranges = self.ranges_row(FOLLOWER_RANGES_ROW);
        self.set_perception_ranges(old, ranges, "SetLeader, the old leader");
        self.set_visibility_list(old, None);
        crate::perception::update(self, old, 0);
        let held = self.server.state(leader).map_or(0, |s| s.perception.visible.len());
        let rebuilt = self.server.state(old).map_or(0, |s| s.perception.visible.len());
        self.party_note(format!("party: SetLeader: {leader:#x} took the visible list of {old:#x} ({held} entries); {old:#x}'s built again ({rebuilt} entries)"));
    }

    /// SetLeader's loop over the new leader's visible list: each entry removed last
    /// first and deleted.
    pub fn clear_perception(&mut self, id: u32) {
        if self.creature_of(id).is_some() {
            self.server.state_mut(id).perception.visible.clear();
        }
    }

    /// CSWSCreature::SetVisibilityList(list): the creature's list emptied
    /// then `from`'s entries appended in order; None for a
    /// null list.
    pub fn set_visibility_list(&mut self, id: u32, from: Option<u32>) {
        if self.creature_of(id).is_none() {
            return;
        }
        let entries = from.and_then(|f| self.server.state(f)).map(|s| s.perception.visible.clone()).unwrap_or_default();
        self.server.state_mut(id).perception.visible = entries;
    }

    /// A CreateObject decision's log line (create.rs): the client update's log when client
    /// updates are on (the viewer prints it), else stderr with TSL_SCRIPT_TRACE.
    pub(crate) fn create_note(&mut self, line: String) {
        match self.server.client.as_mut() {
            Some(c) => c.note(line),
            None if std::env::var_os("TSL_SCRIPT_TRACE").is_some() => eprintln!("{line}"),
            None => {}
        }
    }

    /// A party decision's log line: the client update's log when client updates are on (the
    /// viewer prints it), else stderr with TSL_PERCEPTION_TRACE.
    pub(crate) fn party_note(&mut self, line: String) {
        match self.server.client.as_mut() {
            Some(c) => c.note(line),
            None if std::env::var_os("TSL_PERCEPTION_TRACE").is_some() => eprintln!("{line}"),
            None => {}
        }
    }

    /// AddPartyMember(npc, creature) (`tsl_party::members::add_npc_to_party`):
    /// the NPC joins when available, the table isn't full, the NPC isn't already a member, and
    /// the creature exists and isn't already in the party or another NPC's; sets `party_member = 1`
    /// (AI level 4), adds to client slots, transfers the creature's own inventory & counters to the
    /// party, enters solo mode if the PC is stealthed, and spawns/adds any assigned puppet.
    pub fn add_party_member(&mut self, npc: i32, id: u32) -> bool {
        if !(0..NPCS).contains(&npc) || self.server.party.creatures.contains(&id) {
            return false;
        }
        crate::party_world::run(self, |w| tsl_party::members::add_npc_to_party(w, npc, id)).unwrap_or(0) != 0
    }

    /// RemovePartyMember (`to_base = false`) and RemoveNPCFromPartyToBase (`to_base = true`):
    /// saves the NPC (and removes/saves/deletes any assigned
    /// puppet) to `party.npc_saved` (`GAMEINPROGRESS:AVAILNPC<npc>`) via `remove_npc_from_party`
    /// before removing it from `table.members`, clearing `party_member` / AI level 2 / client slot,
    /// and (when `to_base`) fading out and deleting the creature via `remove_npc_object`.
    pub fn remove_party_member(&mut self, npc: i32, to_base: bool) -> bool {
        use tsl_party::World as _;
        if !(0..NPCS).contains(&npc) {
            return false;
        }
        crate::party_world::run(self, |w| {
            let id = tsl_party::members::get_npc_object(w, npc, 0, 1).unwrap_or(INVALID);
            let removed = tsl_party::members::remove_npc_from_party(w, npc).unwrap_or(0);
            if removed != 0 {
                if w.client_creature_exists(id) {
                    w.client_set_in_party(id, 0);
                }
                if w.creature_exists(id) {
                    w.set_in_party(id, 0);
                }
            }
            if to_base { tsl_party::members::remove_npc_object(w, npc, 1) != 0 } else { removed != 0 }
        })
    }

    /// SpawnAvailableNPC(npc, location): tsl-party's
    /// `spawn_npc` over the simulation (party_world.rs): the NPC's creature (GetNPCObject: the one
    /// already made, else a new one from the file the game last wrote for an NPC that is
    /// available, AI level 3) in the player's faction, its actions cleared, put into the area at
    /// the location's safe place (ComputeSafeLocation within 20 m when the point is in a room, the
    /// origin when it isn't) facing the location's way, and caught up with the party's experience
    /// pool. Its id, invalid when there is none. A call the standalone flow can't answer (no rule tables)
    /// falls back to `spawn_available_npc_plain`.
    pub fn spawn_available_npc(&mut self, npc: i32, position: [f32; 3], orientation: [f32; 3]) -> u32 {
        match crate::party_world::run(self, |w| tsl_party::members::spawn_npc(w, npc, 1, position, orientation, 1)) {
            Ok(id) => id,
            Err(_) => self.spawn_available_npc_plain(npc, position, orientation),
        }
    }

    /// SpawnAvailableNPC's placement as the sim made it before the party's World (no faction, no
    /// experience catch-up, no cleared actions): the NPC's
    /// creature (GetNPCObject: the one already made, else a new one from the save's
    /// availnpcN.utc for an NPC that is available, AI level 3) put into the area at the
    /// location's safe place (ComputeSafeLocation within 20 m when the point is in a room,
    /// the origin when it isn't) facing the location's way. Its id, invalid when there is none.
    pub fn spawn_available_npc_plain(&mut self, npc: i32, position: [f32; 3], orientation: [f32; 3]) -> u32 {
        let existing = self.server.party.creature_of_npc(npc).or_else(|| self.server.party.npc_objects.get(&npc).copied()).filter(|&c| self.creature_of(c).is_some());
        let id = match existing {
            Some(id) => id,
            None => self.server.make_npc_creature(npc),
        };
        let s = &mut self.server;
        let rules = &s.rules;
        let Some(area) = s.area.as_mut() else { return id };
        let Some(walker) = area.creature(ObjectId(id)).map(|c| crate::place::walker(&c.data, rules)) else { return id };
        let in_room = tsl_walkmesh::compute_height(&area.walkmesh, position, true, None).is_ok_and(|(_, found)| found.room.is_some());
        let at = if in_room { area.compute_safe_location(position, transition::PLAYER_SEARCH, &walker, true).ok().flatten().unwrap_or([0.0; 3]) } else { [0.0; 3] };
        area.set_position(ObjectId(id), at.map(f32::to_bits), true);
        if let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(id)) {
            c.data.object.set_orientation(orientation.map(f32::to_bits));
        }
        id
    }

    /// `CSWPartyTable::` deleting a creature: gone from the area, the AI lists and the
    /// tag table with its items, and from the party's creature lists.
    pub(crate) fn delete_party_creature(&mut self, id: u32) {
        let ids: Vec<u32> = match self.creature_of(id) {
            Some(c) => {
                let mut ids = Vec::new();
                fn walk(items: &[tsl_world::Item], ids: &mut Vec<u32>) {
                    for item in items {
                        ids.push(item.object.id.0);
                        walk(&item.contents, ids);
                    }
                }
                for (_, item) in &c.data.equipment {
                    walk(std::slice::from_ref(item), &mut ids);
                }
                walk(&c.data.inventory, &mut ids);
                ids
            }
            None => Vec::new(),
        };
        for item in ids {
            self.server.module.tags.remove(item);
        }
        self.destroy(id);
        let p = &mut self.server.party;
        if let Some(i) = p.creatures.iter().position(|&c| c == id) {
            p.creatures.remove(i);
            p.npcs.remove(i);
        }
        p.remove_character(id);
        if p.controlled == Some(id) {
            p.controlled = None;
        }
        p.npc_objects.retain(|_, &mut o| o != id);
        p.puppet_objects.retain(|_, &mut o| o != id);
    }

    /// SwitchPlayerCharacter(npc): tsl-party's lift
    /// (`switch::switch_player_character`) over the simulation's party (party_world.rs): the
    /// player plays NPC `npc`'s creature, or its own character again for -1. The creature played
    /// so far is written to its file (GAMEINPROGRESS:PC is `Party::pc_saved`, an NPC's
    /// `npc_saved`) and deleted, the new one is GetNPCObject's (made from its file when it has
    /// none, then at the old one's place) or a new creature loaded from "PC", the client's party
    /// is cleared and takes the new creature, and every member of the table is removed and its
    /// creature deleted - a target still in the party too, as the game does. The game's answer
    /// (1 or 0); Left where the game dereferences a creature that isn't there.
    ///
    /// Not modelled: the items' SetPossessor (the sim's party items have no possessor of their
    /// own) and the client's own creature (the client party takes the new creature at once, as
    /// message makes the game's client do).
    pub fn switch_player_character(&mut self, npc: i32) -> tsl_party::Answer<u32> {
        let old = crate::dialogue::player_creature(self);
        let facts = self.switch_facts(npc);
        let answer = crate::party_world::run(self, |w| tsl_party::switch::switch_player_character(w, npc));
        if matches!(answer, Ok(1)) {
            let new = crate::dialogue::player_creature(self);
            if old != new && new != tsl_dialogue::model::INVALID_OBJECT {
                crate::dialogue::rebind_player_creature(self, old, new);
            }
        }
        // A switch that does not happen says why.
        match answer {
            Err(_) => note(self, format!("SwitchPlayerCharacter({npc}) not done, the engine would dereference a creature that is not there: {facts}")),
            Ok(0) => note(self, format!("SwitchPlayerCharacter({npc}) answered 0 (no creature to switch to, or GAMEINPROGRESS:PC / the NPC's file could not be written or read): {facts}")),
            Ok(_) => {}
        }
        answer
    }

    fn switch_facts(&self, npc: i32) -> String {
        let party = &self.server.party;
        let exists = |id: u32| self.server.area.as_ref().is_some_and(|a| a.creature(ObjectId(id)).is_some());
        let first = party.controlled_creature();
        let cur = party.table.as_ref().map_or(-1, |t| t.controlled_npc as i32);
        let held = party.creature_of_npc(cur).or_else(|| party.npc_objects.get(&cur).copied());
        let available = (0..NPCS).contains(&npc) && party.table.as_ref().and_then(|t| t.npcs.get(npc as usize)).is_some_and(|a| a.available);
        format!(
            "the first player {first:#x} {}, the controlled NPC {cur} with [{cur}] {}, GAMEINPROGRESS:PC {}, NPC {npc} {}, the party's creatures {:?} as NPCs {:?}",
            if exists(first) { "is in the area" } else { "is not in the area" },
            held.map_or("empty".to_string(), |id| format!("{id:#x} ({})", if exists(id) { "in the area" } else { "gone" })),
            if party.pc_saved.is_some() { "was written" } else { "was never written" },
            if available { "available" } else { "not available" },
            party.creatures,
            party.npcs
        )
    }

    /// SetPartyLeader(npc) for a member's NPC number: CSWParty::SetLeader with the
    /// slot holding its creature. The new leader when the first slot changed (the caller runs
    /// k_hen_leadchng on it, as SetLeader does); None when it didn't, or the NPC isn't in a
    /// slot. -1 makes the player lead (SetLeader(-3)).
    pub fn set_party_leader(&mut self, npc: i32) -> Option<u32> {
        let target = if npc < 0 { self.server.party.creatures.first().copied()? } else { self.server.party.creature_of_npc(npc)? };
        let slot = self.server.party.client_slots.iter().position(|&c| c == target)?;
        let old = self.server.party.client_slots.first().copied().unwrap_or(INVALID);
        let changed = self.server.party.set_leader_slot(slot)?;
        self.server.party.set_leader_npc(npc);
        self.server.party.controlled = Some(changed);
        // : SetGameObject, then the leader's ranges and the old leader's perception.
        self.leader_perception(changed, old);
        Some(changed)
    }
}

/// A line in the presentation log (the viewer prints it as `scripts: party: ...`).
pub fn note(runner: &mut Runner, line: String) {
    let log = &mut runner.server.presentation.log;
    if log.len() >= crate::module_change::KEEP {
        log.remove(0);
    }
    log.push(format!("party: {line}"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_formats::save::party::Member;

    fn party() -> Party {
        Party { creatures: vec![0x7fff_ffff, 10, 20], npcs: vec![-1, 0, 7], ..Party::default() }
    }

    #[test]
    fn the_slots_fill_in_order_and_hold_three() {
        let mut p = Party::default();
        assert_eq!(p.add_character(10), Some(true));
        assert_eq!(p.add_character(20), Some(true));
        assert_eq!(p.add_character(10), Some(false), "a character in a slot stays where it is");
        assert_eq!(p.add_character(0x7fff_ffff), Some(true));
        assert_eq!(p.add_character(30), None, "three slots");
        assert_eq!(p.client_slots, [10, 20, 0x7fff_ffff]);
        // RemoveCharacter closes the gap.
        assert!(p.remove_character(10));
        assert!(!p.remove_character(10));
        assert_eq!(p.client_slots, [20, 0x7fff_ffff]);
    }

    #[test]
    fn set_leader_rotates_until_the_slot_is_first() {
        let mut p = Party { client_slots: vec![10, 20, 0x7fff_ffff], ..party() };
        assert_eq!(p.set_leader_slot(0), None, "slot 0 is already first: nothing runs");
        assert_eq!(p.set_leader_slot(3), None);
        assert_eq!(p.set_leader_slot(2), Some(0x7fff_ffff));
        assert_eq!(p.client_slots, [0x7fff_ffff, 10, 20], "each step moves the first to the end");
        assert_eq!(p.set_leader_slot(2), Some(20));
        assert_eq!(p.client_slots, [20, 0x7fff_ffff, 10]);
        // A party of one has no one to hand the lead to.
        let mut solo = Party { client_slots: vec![5], ..Party::default() };
        assert_eq!(solo.set_leader_slot(0), None);
    }

    #[test]
    fn the_leader_is_the_player_unless_the_table_names_a_member() {
        let mut p = party();
        assert_eq!((p.leader_npc(), p.leader_creature()), (-1, 0x7fff_ffff), "no table: the player");
        let table = tsl_formats::save::PartyTable { members: vec![Member { npc: 0, is_leader: false }, Member { npc: 7, is_leader: false }], controlled_npc: -1, ..empty_table() };
        p.table = Some(table);
        assert_eq!(p.leader_creature(), 0x7fff_ffff);
        p.set_leader_npc(7);
        assert_eq!((p.leader_npc(), p.leader_creature()), (7, 20), "Mira leads");
        assert_eq!(p.table.as_ref().unwrap().controlled_npc, -1, "is SwitchPlayerCharacter's: the leader's setter leaves it");
        p.set_leader_npc(-1);
        assert_eq!((p.leader_npc(), p.leader_creature()), (-1, 0x7fff_ffff));
        assert_eq!((p.npc_of(10), p.npc_of(99), p.creature_of_npc(7), p.creature_of_npc(3), p.creature_of_npc(-1)), (Some(0), None, Some(20), None, None));
    }

    #[test]
    fn remove_party_member_saves_updated_equipment_and_add_transfers_inventory() {
        use tsl_formats::save::party::Availability;

        let mut r = Runner::new(
            Server::blank_for_test(),
            tsl_nwscript::nss::Definitions { functions: Vec::new(), constants: Vec::new(), engine_types: Vec::new() },
        );
        let masks = tsl_walkmesh::MaterialMasks { walkable: 0, walk_check: 0, line_of_sight: 0, all: 0 };
        let walkmesh = tsl_walkmesh::Area::new(&tsl_formats::lyt::Layout::default(), tsl_walkmesh::SurfaceMaterials::from_masks(masks), |_| Ok(None)).unwrap();
        let mut area = crate::area::Area::new(tsl_world::Area::new(ObjectId(1)), walkmesh);

        let pc_id = 0x7fff_ffffu32;
        let mut pc = tsl_world::Creature::new(ObjectId(pc_id));
        pc.stats.is_pc = 1;
        area.objects.insert(ObjectId(pc_id), Thing::Creature(Box::new(crate::area::Creature { data: pc, pathfind: tsl_walkmesh::Walker::new(pc_id, 0.4, 0.4, 1.8) })));
        area.list.push(ObjectId(pc_id));

        let make_item = |id: u32, tag: &[u8]| {
            let mut it = tsl_world::Item::new(ObjectId(id));
            it.object.tag = tag.to_vec();
            it.base_item = 0;
            it.stack_size = 1;
            it
        };

        // Synthetic baseitems.2da so `TransferInventory` -> `AddItem` runs purely offline.
        let baseitems = b"2DA V2.0\n\n   ModelType BodyVar Container ItemType Stacking BaseAC\n0  0         A       0         0        1        0\n";
        r.server.rules = tsl_world::rules::TableSet::load(1, |name| (name == "baseitems").then(|| baseitems.to_vec()));

        // Pre-confiscation stale snapshot in `npc_saved[0]` (Atton wearing 201tel gear).
        let mut stale = tsl_world::Creature::new(ObjectId(0x50));
        stale.object.tag = b"Atton".to_vec();
        stale.equipment.push((0x01, make_item(0x51, b"a_helmet_04")));
        stale.equipment.push((0x02, make_item(0x52, b"a_light_x02")));
        stale.equipment.push((0x10, make_item(0x53, b"w_brifle_04")));

        // Live Atton in `202tel` after `my_clear_inv` stripped him to `g_a_clothes01`, plus a
        // private inventory item (`w_melee_06`) and credits to verify `TransferInventory`.
        let atton_id = 0x100u32;
        let mut atton = tsl_world::Creature::new(ObjectId(atton_id));
        atton.object.tag = b"Atton".to_vec();
        atton.assigned_pup = u32::MAX;
        atton.gold = 50;
        atton.equipment.push((0x02, make_item(0x101, b"g_a_clothes01")));
        atton.inventory.push(make_item(0x102, b"w_melee_06"));
        area.objects.insert(ObjectId(atton_id), Thing::Creature(Box::new(crate::area::Creature { data: atton, pathfind: tsl_walkmesh::Walker::new(atton_id, 0.4, 0.4, 1.8) })));
        area.list.push(ObjectId(atton_id));

        r.server.area = Some(area);
        let mut table = empty_table();
        table.npcs = vec![Availability { available: false, selectable: true }; NPCS as usize];
        table.npcs[0].available = true;
        r.server.party.table = Some(table);
        r.server.party.creatures = vec![pc_id];
        r.server.party.npcs = vec![-1];
        r.server.party.client_slots = vec![pc_id];
        r.server.party.npc_objects.insert(0, atton_id);
        r.server.party.npc_saved.insert(0, (stale, None));
        r.server.ai.set_level(atton_id, 3);

        // AddPartyMember(0, atton): joins party and transfers private inventory + gold to party.
        assert!(r.add_party_member(0, atton_id));
        assert_eq!(r.server.party.creature_of_npc(0), Some(atton_id));
        assert!(r.server.party.npc_objects.get(&0).is_none());
        assert_eq!(r.creature_of(atton_id).unwrap().data.party_member, 1);
        assert!(r.creature_of(atton_id).unwrap().data.inventory.is_empty(), "TransferInventory must empty private inventory");
        assert!(r.server.party.items.iter().any(|i| i.object.tag == b"w_melee_06"), "TransferInventory must move item to party inventory");
        assert_eq!(r.server.party.table.as_ref().unwrap().credits, 50);

        // RemoveNPCFromPartyToBase(0): must save stripped Atton to `npc_saved[0]` before deletion,
        // clear solo mode and controlled pointer, and NOT re-insert the deleted id into `npc_objects`.
        r.server.party.table.as_mut().unwrap().solo_mode = true;
        r.server.party.controlled = Some(atton_id);
        assert!(r.remove_party_member(0, true));
        assert!(r.creature_of(atton_id).is_none(), "to_base must destroy the creature");
        assert!(r.server.party.creature_of_npc(0).is_none());
        assert!(r.server.party.npc_objects.get(&0).is_none(), "deleted creature must not stay in npc_objects");
        assert_eq!(r.server.party.controlled, None);
        assert!(!r.server.party.table.as_ref().unwrap().solo_mode, "solo mode clears when last member leaves");

        let (saved, _) = r.server.party.npc_saved.get(&0).expect("npc_saved[0] must be updated");
        let tags: Vec<&[u8]> = saved.equipment.iter().map(|(_, i)| i.object.tag.as_slice()).collect();
        assert_eq!(tags, vec![b"g_a_clothes01".as_slice()], "saved NPC must keep stripped clothing, not stale pre-confiscation gear");

        // Reloading Atton in the next module (SpawnAvailableNPC) gets the stripped snapshot.
        let (reloaded, _) = r.server.load_npc_creature(0).expect("load_npc_creature");
        let reloaded_tags: Vec<&[u8]> = reloaded.equipment.iter().map(|(_, i)| i.object.tag.as_slice()).collect();
        assert_eq!(reloaded_tags, vec![b"g_a_clothes01".as_slice()]);
        assert_eq!(reloaded.party_member, 0);

        // RemovePartyMember(0) without `to_base`: saves snapshot and keeps creature alive in `npc_objects`.
        let atton2_id = 0x200u32;
        let mut atton2 = reloaded;
        atton2.object.id = ObjectId(atton2_id);
        atton2.assigned_pup = u32::MAX;
        atton2.equipment.clear();
        r.server.area.as_mut().unwrap().objects.insert(ObjectId(atton2_id), Thing::Creature(Box::new(crate::area::Creature { data: atton2, pathfind: tsl_walkmesh::Walker::new(atton2_id, 0.4, 0.4, 1.8) })));
        r.server.area.as_mut().unwrap().list.push(ObjectId(atton2_id));
        r.server.party.npc_objects.insert(0, atton2_id);
        assert!(r.add_party_member(0, atton2_id));
        assert!(r.remove_party_member(0, false));
        assert!(r.creature_of(atton2_id).is_some(), "RemovePartyMember must leave creature in area");
        assert_eq!(r.creature_of(atton2_id).unwrap().data.party_member, 0);
        assert_eq!(r.server.ai.levels.get(&atton2_id), Some(&2));
        assert_eq!(r.server.party.npc_objects.get(&0), Some(&atton2_id));
        assert!(r.server.party.npc_saved.get(&0).unwrap().0.equipment.is_empty(), "RemovePartyMember must also refresh npc_saved");
    }

    fn empty_table() -> tsl_formats::save::PartyTable {
        tsl_formats::save::PartyTable {
            pc_name: String::new(),
            credits: 0,
            components: 0,
            chemicals: 0,
            swoop_times: [0; 3],
            xp_pool: 0,
            seconds_played: 0,
            controlled_npc: -1,
            solo_mode: false,
            cheat_used: 0,
            members: Vec::new(),
            puppets: Vec::new(),
            npcs: Vec::new(),
            puppets_available: Vec::new(),
            influence: Vec::new(),
            ai_state: 0,
            follow_state: 0,
            galaxy_map: None,
            pazaak_cards: Vec::new(),
            pazaak_side_deck: Vec::new(),
            tutorials_shown: Vec::new(),
            last_gui_panel: 0,
            cost_multipliers: Vec::new(),
            journal_sort_order: 0,
            journal: Vec::new(),
            feedback_log: Vec::new(),
            dialogue_log: Vec::new(),
            combat_log: Vec::new(),
        }
    }
}
