use crate::gff::{Reader, Reads, ResList};
use crate::loc::{Loc, Talk};
use crate::object::{INVALID, Object, ObjectId, POSITION_LABELS, resref_of_text, resref_text};
use crate::rules::{Rules, Table};

pub const SCRIPTS: [&str; 5] = ["OnEntered", "OnExit", "OnHeartbeat", "OnExhausted", "OnUserDefined"];

/// A creature list entry as the loader builds it (0x28 bytes; the three words after the CR
/// stay as constructs them, 0).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncounterCreature {
    /// Lowercased.
    pub resref: [u8; 16],
    /// Float bits.
    pub cr: u32,
    pub single_spawn: u32,
    pub guaranteed: u32,
}

/// A SpawnList entry as the loader builds it: a new 0x28-byte block (every
/// word after the name 0) with SpawnResRef (lowercased) and SpawnCR, its pointer
/// appended to the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpawnEntry {
    pub resref: [u8; 16],
    /// Float bits.
    pub cr: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Encounter {
    pub object: Object,
    pub faction: u32,
    pub loc_name: Loc,
    pub active: u32,
    pub reset: u32,
    pub reset_time: u32,
    pub spawn_option: u32,
    pub difficulty: u32,
    pub difficulty_index: u32,
    pub rec_creatures: u32,
    pub max_creatures: u32,
    /// The SpawnList's count (its entries, held by pointer, aren't modelled).
    pub spawn_list_count: u32,
    pub number_spawned: u32,
    pub heartbeat_day: u32,
    pub heartbeat_time: u32,
    pub last_spawn_day: u32,
    pub last_spawn_time: u32,
    pub started: u32,
    pub exhausted: u32,
    pub area_list_max: u32,
    /// Each entry the AreaObject of the list's element 3 (as the game reads it); None where
    /// that element isn't there.
    pub area_list: Vec<Option<u32>>,
    /// Area coordinates (float bits) and their indices (None: memory left as allocated).
    pub points: Vec<[u32; 3]>,
    pub indices: Vec<Option<u32>>,
    /// x min, x max, y min, y max (float bits).
    pub bounds: [u32; 4],
    /// Sorted by CR, highest first.
    pub creatures: Vec<EncounterCreature>,
    /// x, y, z, orientation (float bits).
    pub spawn_points: Vec<[u32; 4]>,
    pub respawns: u32,
    pub current_spawns: u32,
    /// Float bits: of the last creature entry's slot (set to 0 with any creatures).
    pub last_cr: u32,
    pub area_points: u32,
    pub spawn_pool_active: u32,
    pub last_entered: u32,
    pub last_left: u32,
    pub scripts: [Vec<u8>; 5],
    pub custom_script_id: u32,
    pub player_only: u32,
    /// The SpawnList's entries, when the loader read the list (the list itself, of pointers,
    /// is memory the adapter lays out).
    pub spawn_entries: Vec<SpawnEntry>,
    /// Not the game's: the SpawnList was read (it was emptied and `spawn_entries` appended).
    pub spawn_list_pending: bool,
    /// Not the game's: a 16-character script name, which the game turns back into text by
    /// reading on past its CResRef.
    pub script_overrun: [bool; 5],
    /// : the five floats (bits) the constructor read from fractionalcr.2da's
    /// "Min" column, rows 0 to 4; None without the table.
    /// Nothing seen reads them.
    pub fractional_cr: Option<[u32; 5]>,
}

impl Encounter {
    /// CSWSEncounter::CSWSEncounter, as far as its own writes go: faction 1, reset
    /// time 60, 8 creatures at most and 2 recommended, an area list of 16 (DifficultyIndex
    /// Exhausted and CustomScriptId it never sets: 0 here), and
    /// - `SpawnIfAppropriate(1)` after : Active is 1 before any loader
    /// reads its default (the constructor's AddObject and the scan it starts, which finds no
    /// area yet, change nothing else; tsl-encounter's `spawn_if_appropriate` is the whole call)
    /// - (`fractional_cr`): five floats read from fractionalcr.2da when the rules hold it
    /// - the 51 powers of 1.5 it appends to the global list at (`tsl_encounter::powers`
    /// nothing reads that list).
    pub fn new(id: ObjectId, rules: &dyn Rules) -> Encounter {
        Encounter {
            object: Object::new(id),
            faction: 1,
            loc_name: Loc::default(),
            active: 1,
            reset: 0,
            reset_time: 0x3c,
            spawn_option: 0,
            difficulty: 0,
            difficulty_index: 0,
            rec_creatures: 2,
            max_creatures: 8,
            spawn_list_count: 0,
            number_spawned: 0,
            heartbeat_day: 0,
            heartbeat_time: 0,
            last_spawn_day: 0,
            last_spawn_time: 0,
            started: 0,
            exhausted: 0,
            area_list_max: 0x10,
            area_list: Vec::new(),
            points: Vec::new(),
            indices: Vec::new(),
            bounds: [0; 4],
            creatures: Vec::new(),
            spawn_points: Vec::new(),
            respawns: 0,
            current_spawns: 0,
            last_cr: 0,
            area_points: 0,
            spawn_pool_active: 0,
            last_entered: INVALID.0,
            last_left: INVALID.0,
            scripts: Default::default(),
            custom_script_id: 0,
            player_only: 0,
            spawn_entries: Vec::new(),
            spawn_list_pending: false,
            script_overrun: [false; 5],
            fractional_cr: Self::read_fractional_cr(rules),
        }
    }

    /// : with the table, five GetFLOATEntry(row, "Min") reads, rows 0 to 4 (a missing
    /// cell stores what GetFLOATEntry leaves: the table's default).
    fn read_fractional_cr(rules: &dyn Rules) -> Option<[u32; 5]> {
        rules.float(Table::FractionalCr, 0, "Min")?;
        Some(std::array::from_fn(|row| rules.float(Table::FractionalCr, row as i32, "Min").map_or(0, |(v, _)| v.to_bits())))
    }

    pub fn load<R: Reader + ?Sized>(&mut self, r: &R, s: u32, default_shape: bool, position: Option<[u32; 3]>, talk: &dyn Talk, rules: &dyn Rules) -> u32 {
        self.active = r.byte(s, "Active", self.active as u8).1 as u32;
        self.reset = r.byte(s, "Reset", self.reset as u8).1 as u32;
        self.reset_time = r.int(s, "ResetTime", self.reset_time).1;
        self.respawns = r.int(s, "Respawns", self.respawns).1;
        self.spawn_option = r.int(s, "SpawnOption", self.spawn_option).1;
        self.max_creatures = r.int(s, "MaxCreatures", self.max_creatures).1;
        self.rec_creatures = r.int(s, "RecCreatures", self.rec_creatures).1;
        self.player_only = r.byte(s, "PlayerOnly", self.player_only as u8).1 as u32;
        self.faction = r.dword(s, "Faction", self.faction).1;
        self.difficulty_index = r.int(s, "DifficultyIndex", u32::MAX).1;
        match rules.int(Table::EncDifficulty, self.difficulty_index as i32, "VALUE") {
            Some((stored, _)) => {
                if let Some(v) = stored {
                    self.difficulty = v as u32;
                }
            }
            None => self.difficulty = r.int(s, "Difficulty", self.difficulty).1,
        }
        let p = std::array::from_fn(|i| r.float(s, POSITION_LABELS[i], self.object.position[i]).1);
        self.object.set_position(p, false);
        if let Some(p) = position {
            self.object.set_position(p, false);
        }
        let current = self.loc_name.clone();
        self.loc_name = Loc::read(r, s, "LocalizedName", &current, talk).1;
        self.object.tag = r.text(s, "Tag", &self.object.tag.clone()).1.to_ascii_lowercase();
        if let Some(list) = r.list(s, b"Geometry") {
            if self.load_geometry(r, &list) == 0 {
                return 0;
            }
        } else if default_shape {
            self.default_geometry();
        }
        if let Some(list) = r.list(s, b"CreatureList") {
            let count = r.list_count(&list) as usize;
            let mut entries = vec![EncounterCreature { resref: [0; 16], cr: 0, single_spawn: 0, guaranteed: 0 }; count];
            for (i, entry) in entries.iter_mut().enumerate() {
                let Some(e) = r.list_element(&list, i as u32) else { continue };
                entry.resref = r.resref(e, b"ResRef", [0; 16]).1.map(|b| b.to_ascii_lowercase());
                entry.cr = r.float(e, "CR", 0).1;
                entry.single_spawn = r.byte(e, "SingleSpawn", 0).1 as u32;
                entry.guaranteed = r.int(e, "GuaranteedCount", 0).1;
            }
            sort(&mut entries);
            self.creatures = entries;
        }
        if !self.creatures.is_empty() {
            self.last_cr = 0;
        }
        if let Some(list) = r.list(s, b"SpawnPointList") {
            self.load_spawn_points(r, &list);
        }
        self.number_spawned = r.int(s, "NumberSpawned", self.number_spawned).1;
        self.heartbeat_day = r.dword(s, "HeartbeatDay", self.heartbeat_day).1;
        self.heartbeat_time = r.dword(s, "HeartbeatTime", self.heartbeat_time).1;
        self.last_spawn_day = r.dword(s, "LastSpawnDay", self.last_spawn_day).1;
        self.last_spawn_time = r.dword(s, "LastSpawnTime", self.last_spawn_time).1;
        self.last_entered = r.dword(s, "LastEntered", self.last_entered).1;
        self.last_left = r.dword(s, "LastLeft", self.last_left).1;
        self.started = r.byte(s, "Started", self.started as u8).1 as u32;
        self.exhausted = r.byte(s, "Exhausted", self.exhausted as u8).1 as u32;
        self.current_spawns = r.int(s, "CurrentSpawns", self.current_spawns).1;
        self.custom_script_id = r.int(s, "CustomScriptId", self.custom_script_id).1;
        self.area_list_max = r.int(s, "AreaListMaxSize", self.area_list_max).1;
        self.spawn_pool_active = r.float(s, "SpawnPoolActive", self.spawn_pool_active).1;
        self.area_points = r.float(s, "AreaPoints", self.area_points).1;
        if let Some(list) = r.list(s, b"AreaList") {
            let count = r.list_count(&list) as usize;
            // Every entry is read from element 3 (as the game has it).
            let value = r.list_element(&list, 3).map(|e| r.dword(e, "AreaObject", 0).1);
            self.area_list = vec![value; count];
        }
        if let Some(list) = r.list(s, b"SpawnList") {
            let count = r.list_count(&list);
            self.spawn_entries = (0..count)
                .filter_map(|i| r.list_element(&list, i))
                .map(|e| SpawnEntry { resref: r.resref(e, b"SpawnResRef", [0; 16]).1.map(|b| b.to_ascii_lowercase()), cr: r.float(e, "SpawnCR", 0).1 })
                .collect();
            self.spawn_list_count = self.spawn_entries.len() as u32;
            self.spawn_list_pending = true;
        }
        1
    }

    /// With no "Geometry" and the default-shape flag: a 15 x 15 square around the position.
    fn default_geometry(&mut self) {
        let [x, y, z] = self.object.position();
        let lo = |v: f32| ((v as f64 - 7.5) as f32).to_bits();
        let hi = |v: f32| ((v as f64 + 7.5) as f32).to_bits();
        self.bounds = [lo(x), hi(x), lo(y), hi(y)];
        self.points = [[lo(x), lo(y)], [hi(x), lo(y)], [hi(x), hi(y)], [lo(x), hi(y)]].map(|[a, b]| [a, b, z.to_bits()]).to_vec();
        self.indices = (0..4).map(Some).collect();
    }

    pub fn load_geometry<R: Reader + ?Sized>(&mut self, r: &R, list: &ResList) -> u32 {
        let count = r.list_count(list) as usize;
        self.points = vec![[0; 3]; count];
        self.indices = vec![None; count];
        if count == 0 {
            return 0;
        }
        let position = self.object.position();
        let mut bounds: Option<[f32; 4]> = None;
        for i in 0..count {
            let Some(e) = r.list_element(list, i as u32) else { continue };
            let p: [f32; 3] = std::array::from_fn(|k| (f32::from_bits(r.float(e, ["X", "Y", "Z"][k], 0).1) as f64 + position[k] as f64) as f32);
            self.points[i] = p.map(f32::to_bits);
            self.indices[i] = Some(i as u32);
            bounds = Some(match bounds {
                None => [p[0], p[0], p[1], p[1]],
                // Each bound moves when the new value is strictly past it (a NaN never moves it).
                Some([x0, x1, y0, y1]) => [
                    if x0 > p[0] { p[0] } else { x0 },
                    if x1 < p[0] { p[0] } else { x1 },
                    if y0 > p[1] { p[1] } else { y0 },
                    if y1 < p[1] { p[1] } else { y1 },
                ],
            });
        }
        if let Some(b) = bounds {
            self.bounds = b.map(f32::to_bits);
        }
        1
    }

    pub fn load_spawn_points<R: Reader + ?Sized>(&mut self, r: &R, list: &ResList) {
        let count = r.list_count(list);
        if count as i32 <= 0 {
            self.spawn_points.clear();
            return;
        }
        self.spawn_points = vec![[0; 4]; count as usize];
        for i in 0..count {
            let Some(e) = r.list_element(list, i) else { continue };
            self.spawn_points[i as usize] = ["X", "Y", "Z", "Orientation"].map(|l| r.float(e, l, 0).1);
        }
    }

    pub fn load_scripts<R: Reader + ?Sized>(&mut self, r: &R, s: u32) {
        for (i, label) in SCRIPTS.into_iter().enumerate() {
            let default = resref_of_text(&self.scripts[i]);
            let name = r.resref(s, label.as_bytes(), default).1;
            if name[15] != 0 {
                self.script_overrun[i] = true;
                continue;
            }
            self.scripts[i] = resref_text(&name);
        }
    }
}

/// The bubble sort runs on the creature list: an entry
/// whose CR is greater than the one before it (as floats) swaps with it.
fn sort(entries: &mut [EncounterCreature]) {
    let n = entries.len();
    for _ in 0..n {
        for j in 0..n.saturating_sub(1) {
            if f32::from_bits(entries[j + 1].cr) > f32::from_bits(entries[j].cr) {
                entries.swap(j, j + 1);
            }
        }
    }
}
