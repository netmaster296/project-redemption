//! A small fake world for the standalone functions (creatures by id, the calls recorded): the
//! crate's tests, and other crates' tests with the `fake` feature (the runtime adapter checks).

use std::collections::BTreeMap;

use crate::table::*;
use crate::*;

#[derive(Clone, Debug, Default)]
pub struct Creature {
    pub tag: Vec<u8>,
    pub hp: i16,
    pub party_member: u32,
    pub stealth: u8,
    pub puppet: i32,
    pub player_created: u32,
    pub joining_xp: u32,
    pub xp: u32,
    pub level: u8,
    pub classes: Vec<(u8, u8)>,
    pub favoured: u8,
    pub feats: Vec<u16>,
    pub position: Vec3,
    pub orientation: Vec3,
    pub client: bool,
    pub player: bool,
    pub can_level: bool,
    pub area: Option<u32>,
    pub reputation: i32,
    pub sees_party: bool,
    /// Levels waiting in the stats' level-stats list past the creature's level (SetExperience's
    /// level-up loop takes them: `level_up_from_list`).
    pub pending_levels: i32,
    pub is_pc: u32,
    pub controlled: u32,
}

#[derive(Default)]
pub struct Fake {
    pub table: Bytes,
    /// The table's layout (`Table::max_members`): 0 or 2 is the game's, 3 the three-member one.
    pub layout: i32,
    /// `Table::add_cap` while the third slot is shut (0: as `layout`).
    pub cap: i32,
    pub creatures: BTreeMap<u32, Creature>,
    pub calls: Vec<String>,
    /// Every table write, experience written and call, in the order the standalone flow made them (the
    /// order the runtime replace mode makes them in).
    pub steps: Vec<String>,
    pub pc: u32,
    pub next_id: u32,
    pub npc_files: BTreeMap<i32, Creature>,
    pub npc_2da: BTreeMap<i32, i32>,
    pub plot_2da: BTreeMap<Vec<u8>, i32>,
    /// plot.2da's XP by row.
    pub plot_rows: BTreeMap<i32, i32>,
    /// What `first_player_object` answers: the first player's game object (the player's, 1, by
    /// default; the runtime tests put its adapter's reading of a player here).
    pub player_object: u32,
    pub globals: BTreeMap<String, u8>,
    pub exp_table: Vec<u32>,
    pub auto_level: bool,
    pub load_from_save: bool,
    pub clocks: [u32; 3],
    pub now: u32,
    pub modal: i32,
    pub party: Vec<Character>,
    pub follow: Vec<Vec3>,
    pub area_objects: Vec<u32>,
    pub future_leader: u32,
    /// `guest_characters`: the co-op guests' creatures.
    pub guests: Vec<u32>,
    /// The client party for position.rs's tests.
    pub client: Option<FakeClient>,
    /// The follow points as CSWPartyFollowDataArray::Reset left them.
    pub points: Option<(Vec3, f32)>,
    /// GAMEINPROGRESS:PC (what `save_pc_file` wrote; `load_creature_template("PC")` loads it),
    /// and whether the write fails.
    pub pc_file: Option<Creature>,
    pub pc_write_fails: bool,
    /// The party's repository's items (`party_item`), and whether `item_repository` answers it.
    pub party_items: Vec<u32>,
    pub no_repository: bool,
}

impl Fake {
    pub fn new() -> Fake {
        let mut f = Fake { next_id: 100, pc: 1, player_object: 1, future_leader: INVALID, exp_table: (0..51).map(|l| l * 1000).collect(), ..Fake::default() };
        clear_npc_objects(&mut f);
        clear_puppet_objects(&mut f);
        set_dword(&mut f, at::LEADER, u32::MAX);
        set_dword(&mut f, at::CONTROLLED, u32::MAX);
        f.creatures.insert(1, Creature { tag: b"pc".to_vec(), hp: 10, party_member: 1, puppet: -1, player: true, client: true, player_created: 1, level: 1, ..Creature::default() });
        f
    }
    pub fn c(&self, id: u32) -> &Creature {
        &self.creatures[&id]
    }
    pub fn cm(&mut self, id: u32) -> &mut Creature {
        self.creatures.get_mut(&id).unwrap()
    }
    pub fn add(&mut self, id: u32, c: Creature) {
        self.creatures.insert(id, c);
    }
    pub fn call(&mut self, s: String) {
        self.steps.push(s.clone());
        self.calls.push(s);
    }
}

impl Table for Fake {
    fn max_members(&self) -> i32 {
        self.layout.max(2)
    }
    fn add_cap(&self) -> i32 {
        if self.cap > 0 { self.cap } else { self.max_members() }
    }
    fn table_read(&self, at: usize, width: Width) -> u32 {
        self.table.table_read(at, width)
    }
    fn table_write(&mut self, at: usize, width: Width, value: u32) {
        self.steps.push(format!("table = {value}"));
        self.table.table_write(at, width, value)
    }
}

impl World for Fake {
    fn creature_exists(&self, id: u32) -> bool {
        self.creatures.contains_key(&id)
    }
    fn client_creature_exists(&self, id: u32) -> bool {
        self.creatures.get(&id).is_some_and(|c| c.client)
    }
    fn player_creature(&self) -> u32 {
        self.pc
    }
    fn player_of(&self, id: u32) -> Option<u32> {
        self.creatures.get(&id).filter(|c| c.player).map(|_| id)
    }
    fn first_player_object(&self) -> Answer<u32> {
        Ok(self.player_object)
    }
    fn stealth_mode(&self, id: u32) -> u8 {
        self.c(id).stealth
    }
    fn assigned_puppet(&self, id: u32) -> i32 {
        self.c(id).puppet
    }
    fn set_assigned_puppet(&mut self, id: u32, puppet: i32) {
        self.cm(id).puppet = puppet;
    }
    fn player_created(&self, id: u32) -> u32 {
        self.c(id).player_created
    }
    fn joining_xp(&self, id: u32) -> u32 {
        self.c(id).joining_xp
    }
    fn set_joining_xp(&mut self, id: u32, xp: u32) {
        self.cm(id).joining_xp = xp;
    }
    fn party_member(&self, id: u32) -> u32 {
        self.creatures.get(&id).map_or(0, |c| c.party_member)
    }
    fn tag(&self, id: u32) -> Vec<u8> {
        self.c(id).tag.clone()
    }
    fn position(&self, id: u32) -> Vec3 {
        self.c(id).position
    }
    fn orientation(&self, id: u32) -> Vec3 {
        self.c(id).orientation
    }
    fn current_hit_points(&self, id: u32) -> Answer<i16> {
        Ok(self.c(id).hp)
    }
    fn client_set_in_party(&mut self, id: u32, flag: u32) {
        self.call(format!("client_set_in_party {id} {flag}"));
    }
    fn set_in_party(&mut self, id: u32, flag: u32) {
        self.cm(id).party_member = flag;
        self.call(format!("set_in_party {id} {flag}"));
    }
    fn client_puppet_in_party(&mut self, id: u32) {
        self.call(format!("client_puppet {id}"));
    }
    fn set_puppet_in_party(&mut self, id: u32, flag: u32) {
        self.call(format!("set_puppet_in_party {id} {flag}"));
    }
    fn transfer_inventory(&mut self, id: u32) {
        self.call(format!("transfer {id}"));
    }
    fn force_equip_clothing(&mut self, id: u32) {
        self.call(format!("clothing {id}"));
    }
    fn update_alignment(&mut self, id: u32) {
        self.call(format!("alignment {id}"));
    }
    fn remove_effects(&mut self, id: u32) {
        self.call(format!("remove_effects {id}"));
    }
    fn save_npc(&mut self, npc: i32) {
        self.call(format!("save_npc {npc}"));
    }
    fn save_puppet(&mut self, puppet: i32) {
        self.call(format!("save_puppet {puppet}"));
    }
    fn save_npc_file(&mut self, npc: i32, id: u32) -> Answer<u32> {
        let c = self.c(id).clone();
        self.npc_files.insert(npc, c);
        self.call(format!("save_npc_file {npc} {id}"));
        Ok(1)
    }
    fn save_puppet_file(&mut self, puppet: i32, id: u32) -> Answer<u32> {
        self.call(format!("save_puppet_file {puppet} {id}"));
        Ok(1)
    }
    fn load_npc_creature(&mut self, npc: i32) -> Answer<Option<u32>> {
        let Some(c) = self.npc_files.get(&npc).cloned() else { return Ok(None) };
        self.next_id += 1;
        let id = self.next_id;
        self.creatures.insert(id, c);
        Ok(Some(id))
    }
    fn load_puppet_creature(&mut self, _puppet: i32) -> Answer<Option<u32>> {
        Ok(None)
    }
    fn load_template_creature(&mut self, resref: &[u8]) -> Answer<Option<u32>> {
        self.next_id += 1;
        let id = self.next_id;
        self.creatures.insert(id, Creature { tag: resref.to_vec(), puppet: -1, level: 4, hp: 5, ..Creature::default() });
        Ok(Some(id))
    }
    fn delete_creature(&mut self, id: u32) {
        self.creatures.remove(&id);
        self.call(format!("delete {id}"));
    }
    fn game_in_progress_directory(&mut self, add: bool) {
        self.call(format!("gip {add}"));
    }
    fn fade_out(&mut self, id: u32) {
        self.call(format!("fade {id}"));
    }
    fn future_leader(&self) -> u32 {
        self.future_leader
    }
    fn clear_future_leader(&mut self) {
        self.future_leader = INVALID;
    }
    fn join_player_faction(&mut self, id: u32) {
        self.call(format!("faction {id}"));
    }
    fn join_puppet_faction(&mut self, id: u32) {
        self.call(format!("puppet_faction {id}"));
    }
    fn load_from_save_game(&self) -> bool {
        self.load_from_save
    }
    fn load_party_inventory(&mut self) -> Answer<()> {
        self.call("inventory".into());
        Ok(())
    }
    fn fill_pc_name(&mut self, pc: u32) {
        self.call(format!("pc_name {pc}"));
    }
    fn clear_all_actions(&mut self, id: u32) {
        self.call(format!("clear_actions {id}"));
    }
    fn module_area(&self) -> Option<u32> {
        Some(0x10)
    }
    fn in_room(&self, _area: u32, position: Vec3) -> Answer<bool> {
        Ok(position[0] >= 0.0)
    }
    fn area_safe_location(&mut self, _area: u32, position: Vec3, radius: f32, _id: u32, out: &mut Vec3) -> Answer<()> {
        *out = [position[0] + 0.5, position[1], position[2]];
        self.call(format!("area_safe {radius}"));
        Ok(())
    }
    fn safe_location(&mut self, position: Vec3, radius: f32, _id: u32, out: &mut Vec3) -> Answer<()> {
        *out = [position[0], position[1] + 0.25, position[2]];
        self.call(format!("safe {radius}"));
        Ok(())
    }
    fn add_to_area(&mut self, id: u32, area: u32, position: Vec3) {
        self.cm(id).position = position;
        self.cm(id).area = Some(area);
        self.call(format!("add_to_area {id} {position:?}"));
    }
    fn set_orientation(&mut self, id: u32, orientation: Vec3) {
        self.cm(id).orientation = orientation;
    }
    fn set_position(&mut self, id: u32, position: Vec3) {
        self.cm(id).position = position;
        self.call(format!("set_position {id} {position:?}"));
    }
    fn apply_resurrection(&mut self, id: u32) {
        self.cm(id).hp = 1;
        self.call(format!("resurrect {id}"));
    }
    fn set_raised(&mut self, id: u32) {
        self.call(format!("raised {id}"));
    }
    fn set_ai_level(&mut self, id: u32, level: i32) {
        self.call(format!("ai {id} {level}"));
    }
    fn set_movement_rate(&mut self, id: u32, rate: i32) {
        self.call(format!("movement {id} {rate}"));
    }
    fn stealth_off(&mut self, id: u32, _param: u32) {
        self.cm(id).stealth = 0;
        self.call(format!("stealth_off {id}"));
    }
    fn follow_state_changed(&mut self) {
        self.call("follow_state".into());
    }
    fn achievement(&mut self, n: i32) {
        self.call(format!("achievement {n}"));
    }
    fn set_is_pc(&mut self, id: u32, value: u32) {
        self.cm(id).is_pc = value;
        self.call(format!("is_pc {id} {value}"));
    }
    fn set_player_controlled(&mut self, id: u32, value: u32) {
        self.cm(id).controlled = value;
        self.call(format!("controlled {id} {value}"));
    }
    fn new_creature(&mut self) -> Answer<u32> {
        self.next_id += 1;
        let id = self.next_id;
        self.creatures.insert(id, Creature { puppet: -1, ..Creature::default() });
        self.call(format!("new_creature {id}"));
        Ok(id)
    }
    fn load_creature_template(&mut self, id: u32, resref: &[u8]) -> Answer<bool> {
        self.call(format!("load_template {id} {}", String::from_utf8_lossy(resref)));
        match (resref, self.pc_file.clone()) {
            (b"PC", Some(c)) => {
                self.creatures.insert(id, c);
                Ok(true)
            }
            _ => Ok(false),
        }
    }
    fn save_pc_file(&mut self, id: u32) -> Answer<bool> {
        self.call(format!("save_pc_file {id}"));
        if self.pc_write_fails {
            return Ok(false);
        }
        self.pc_file = Some(self.c(id).clone());
        Ok(true)
    }
    fn clear_client_party(&mut self) {
        self.call("clear_client_party".into());
    }
    fn item_repository(&self, _id: u32, _party: u32) -> Answer<u32> {
        Ok(if self.no_repository { 0 } else { 1 })
    }
    fn repository_count(&self, _repository: u32) -> u32 {
        self.party_items.len() as u32
    }
    fn party_item(&self, index: u32) -> Answer<u32> {
        Ok(self.party_items.get(index as usize).copied().unwrap_or(INVALID))
    }
    fn set_item_possessor(&mut self, item: u32, possessor: u32) {
        self.call(format!("possessor {item} {possessor}"));
    }
    fn add_to_area_plain(&mut self, id: u32, area: u32, position: Vec3) {
        self.cm(id).position = position;
        self.cm(id).area = Some(area);
        self.call(format!("add_to_area_plain {id} {area:#x} {position:?}"));
    }
    fn set_first_player_object(&mut self, id: u32) {
        self.player_object = id;
        self.call(format!("first_player {id}"));
    }
    fn set_player_game_object(&mut self, id: u32) {
        self.pc = id;
        self.call(format!("game_object {id}"));
    }
    fn twoda_present(&self, _table: TwoDa) -> bool {
        true
    }
    fn twoda_int(&self, table: TwoDa, row: Row, _column: &str, value: &mut i32) -> Answer<bool> {
        let found = match (table, row) {
            (TwoDa::Npc, Row::Index(r)) => self.npc_2da.get(&r).copied(),
            (TwoDa::Plot, Row::Label(l)) => self.plot_2da.get(l).copied(),
            (TwoDa::Plot, Row::Index(r)) => self.plot_rows.get(&r).copied(),
            _ => None,
        };
        *value = found.unwrap_or(0);
        Ok(found.is_some())
    }
    fn class_count(&self, id: u32) -> u8 {
        self.c(id).classes.len() as u8
    }
    fn class_at(&self, id: u32, slot: u8) -> u8 {
        self.c(id).classes[slot as usize].0
    }
    fn class_level(&self, id: u32, slot: u8) -> u8 {
        self.c(id).classes.get(slot as usize).map_or(0, |c| c.1)
    }
    fn favoured_class(&self, id: u32) -> Answer<u8> {
        Ok(self.c(id).favoured)
    }
    fn experience(&self, id: u32) -> u32 {
        self.c(id).xp
    }
    fn set_experience_field(&mut self, id: u32, xp: u32) {
        self.steps.push(format!("xp {id} = {xp}"));
        self.cm(id).xp = xp;
    }
    fn level(&self, id: u32) -> Answer<u8> {
        Ok(self.c(id).level)
    }
    fn can_level_up(&self, id: u32) -> Answer<bool> {
        let c = self.c(id);
        Ok(c.can_level || c.xp >= self.exp_table[c.level as usize])
    }
    fn has_feat(&self, id: u32, feat: u16) -> Answer<bool> {
        Ok(self.c(id).feats.contains(&feat))
    }
    fn experience_level(&self, id: u32) -> Answer<u8> {
        let xp = self.c(id).xp;
        Ok((1..50).find(|&l| self.exp_table[l] > xp).unwrap_or(50) as u8)
    }
    fn experience_for_level(&self, level: u8) -> Answer<u32> {
        Ok(self.exp_table[level as usize])
    }
    fn level_floor(&self) -> Answer<i32> {
        Ok(1)
    }
    fn level_stats_count(&self, id: u32) -> i32 {
        self.c(id).level as i32 + self.c(id).pending_levels
    }
    fn level_stats_present(&self, id: u32, _index: i32) -> Answer<bool> {
        Ok(self.c(id).pending_levels > 0)
    }
    fn level_up_from_list(&mut self, _id: u32, _index: i32) -> Answer<()> {
        Err(Left)
    }
    fn level_down(&mut self, _id: u32, _level: u8) -> Answer<()> {
        Err(Left)
    }
    fn auto_level_up(&mut self, id: u32) -> Answer<()> {
        self.call(format!("auto_level {id}"));
        Ok(())
    }
    fn auto_level_option(&self) -> bool {
        self.auto_level
    }
    fn feedback(&mut self, id: u32, message: u32, integer: Option<i32>) {
        self.call(format!("feedback {id} {message:#x} {integer:?}"));
    }
    fn gui_notify(&mut self, kind: u32, value: i32) {
        self.call(format!("notice {kind} {value}"));
    }
    fn gui_busy(&self) -> Answer<bool> {
        Ok(false)
    }
    fn global_number(&self, name: &str) -> u8 {
        self.globals.get(name).copied().unwrap_or(0)
    }
    fn set_global_number(&mut self, name: &str, value: u8) {
        self.globals.insert(name.to_string(), value);
        self.call(format!("global {name} {value}"));
    }
    fn run_script(&mut self, name: &str) -> Answer<()> {
        self.call(format!("script {name}"));
        Ok(())
    }
    fn game_over(&self) -> bool {
        false
    }
    fn area_not_ready(&self) -> bool {
        false
    }
    fn gui_modal_count(&self) -> i32 {
        self.modal
    }
    fn timer_ms(&mut self) -> u32 {
        self.now
    }
    fn death_clock(&self, index: usize) -> u32 {
        self.clocks[index]
    }
    fn set_death_clock(&mut self, index: usize, value: u32) {
        self.clocks[index] = value;
    }
    fn party_count(&self) -> i32 {
        self.party.len() as i32
    }
    fn party_character(&self, slot: i32) -> Character {
        self.party.get(slot as usize).copied().unwrap_or(Character::None)
    }
    fn guest_characters(&self) -> Vec<u32> {
        self.guests.clone()
    }
    fn follow_position(&self, slot: i32) -> Vec3 {
        self.follow[slot as usize]
    }
    fn area_of(&self, id: u32) -> Option<u32> {
        self.c(id).area
    }
    fn area_objects(&self, _area: u32) -> Answer<Vec<u32>> {
        Ok(self.area_objects.clone())
    }
    fn is_creature(&self, id: u32) -> bool {
        self.creatures.contains_key(&id)
    }
    fn reputation(&self, id: u32, _of: u32) -> Answer<i32> {
        Ok(self.c(id).reputation)
    }
    fn sees_party_member(&self, id: u32) -> Answer<bool> {
        Ok(self.c(id).sees_party)
    }
    fn game_over_now(&mut self) {
        self.call("game_over".into());
    }
}


pub const TEL_PLOT_ROW: i32 = 0;
pub const TEL_PLOT_PERCENT: i32 = 100;
pub fn tel_plot_xp() -> Fake {
    let mut f = Fake::new();
    f.cm(1).level = 29;
    f.cm(1).xp = 27_000;
    for (npc, id) in [(0, 10), (7, 20)] {
        set_dword(&mut f, element(at::AVAILABLE, npc), 1);
        f.add(id, Creature { tag: format!("npc{npc}").into_bytes(), hp: 8, puppet: -1, client: true, level: 3, xp: 3000, ..Creature::default() });
        crate::members::add_npc_to_party(&mut f, npc, id).unwrap();
        f.npc_2da.insert(npc, 100);
    }
    f.npc_2da.insert(crate::xp::NPC_ROW_ALL, 100);
    f.plot_rows.insert(TEL_PLOT_ROW, 1000);
    f.calls.clear();
    f
}

/// What the game did in that case, in order (the calls its sites saw: "calls: game 3"): the
/// members' AddExperience make no watched call, the player's writes G_PC_LEVEL (the level 28,000
/// XP reaches), the party's feedback carries the 1000, and the plot XP's GUI notice comes last.
pub const TEL_PLOT_XP_EFFECTS: [&str; 3] = ["global G_PC_LEVEL 29", "feedback 1 0x8f Some(1000)", "notice 2 1000"];

/// The client party and the placement calls for [`crate::position`]'s tests: CSWParty's dwords by
/// offset (unset reads 0), the follow points, the slots' creatures, the safe-location answers.
#[derive(Default)]
pub struct FakeClient {
    pub words: BTreeMap<usize, u32>,
    pub slots: [Option<u32>; 3],
    /// Creatures that fail TestSafeLocation.
    pub unsafe_ids: Vec<u32>,
}

impl Fake {
    /// The fake's client party (created on first use).
    pub fn client(&mut self) -> &mut FakeClient {
        self.client.get_or_insert_with(Default::default)
    }
}

impl crate::position::Placement for Fake {
    fn client_read(&self, at: usize) -> u32 {
        let base = crate::position::client::FOLLOW;
        let c = self.client.as_ref();
        if let Some(c) = c
            && let Some((pos, yaw)) = self.points
            && at >= base
            && at < base + 100 * 0x28
        {
            let field = (at - base) % 0x28;
            if field < 12 {
                return pos[field / 4].to_bits();
            } else if field == 12 {
                return yaw.to_bits();
            }
            return c.words.get(&at).copied().unwrap_or(0);
        }
        c.and_then(|c| c.words.get(&at).copied()).unwrap_or(0)
    }
    fn client_write(&mut self, at: usize, value: u32) {
        self.call(format!("client +{at:#x} = {value:#x}"));
        self.client().words.insert(at, value);
    }
    fn reset_follow_points(&mut self, position: Vec3, yaw: f32) {
        self.points = Some((position, yaw));
        self.call(format!("reset_points {:?} {}", position.map(f32::to_bits), yaw.to_bits()));
    }
    fn slot_creature(&self, slot: i32) -> Answer<Option<u32>> {
        Ok(self.client.as_ref().and_then(|c| c.slots[slot as usize]))
    }
    fn clear_walk_state(&mut self, id: u32) -> Answer<()> {
        self.call(format!("clear_walk {id}"));
        Ok(())
    }
    fn test_safe_location(&self, id: u32, _position: Vec3) -> Answer<bool> {
        Ok(!self.client.as_ref().is_some_and(|c| c.unsafe_ids.contains(&id)))
    }
    fn safe_location_lined(&mut self, position: Vec3, radius: f32, id: u32, out: &mut Vec3) -> Answer<()> {
        *out = [position[0], position[1] + 1.0, position[2]];
        self.call(format!("safe_lined {id} {radius}"));
        Ok(())
    }
}
