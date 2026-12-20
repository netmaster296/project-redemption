//! What loaders read besides their GFF struct: the rules' 2DA tables (CSWRules' CTwoDimArrays)
//! and the game options. `Rules` asks as the game's code asks (C2DA's readers, with their found
//! flags); `TableSet` answers from loaded `C2da`s, legacy-hook from the game's own tables.

use std::collections::HashMap;

use crate::c2da::C2da;
use crate::item::BaseItem;
use crate::tables::RuleTables;

/// The tables loaders read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Table {
    Appearance,
    DoorTypes,
    GenericDoors,
    Placeables,
    Portraits,
    Traps,
    Ranges,
    EncDifficulty,
    /// fractionalcr.2da: the column "Min" of its first five
    /// rows is what an encounter's constructor reads.
    FractionalCr,
    BaseItems,
    RacialTypes,
    /// creaturespeed.2da: SetMovementRate's rows.
    CreatureSpeed,
    /// bodybag.2da: SpawnBodyBag's rows.
    BodyBag,
}

impl Table {
    /// The resource name.
    pub fn name(self) -> &'static str {
        match self {
            Table::Appearance => "appearance",
            Table::DoorTypes => "doortypes",
            Table::GenericDoors => "genericdoors",
            Table::Placeables => "placeables",
            Table::Portraits => "portraits",
            Table::Traps => "traps",
            Table::Ranges => "ranges",
            Table::EncDifficulty => "encdifficulty",
            Table::FractionalCr => "fractionalcr",
            Table::BaseItems => "baseitems",
            Table::RacialTypes => "racialtypes",
            Table::CreatureSpeed => "creaturespeed",
            Table::BodyBag => "bodybag",
        }
    }
}

pub trait Rules {
    /// C2DA::GetCExoStringEntry(row, column): the text the out-string then holds and whether
    /// the cell was found; None without the table.
    fn string(&self, table: Table, row: i32, column: &str) -> Option<(Vec<u8>, bool)>;
    /// C2DA::GetINTEntry(row, column): the value stored (None: left as it was) and whether the
    /// cell was found; None without the table.
    fn int(&self, table: Table, row: i32, column: &str) -> Option<(Option<i32>, bool)>;
    /// C2DA::GetFLOATEntry(row, column): the value stored and whether found; None without the
    /// table.
    fn float(&self, table: Table, row: i32, column: &str) -> Option<(f32, bool)>;
    /// The game options' difficulty (CClientOptions +4: 0 easy, 1 normal, 2 hard).
    fn difficulty(&self) -> u8;
    /// CSWBaseItemArray::GetBaseItem: the base item, None past the table.
    fn base_item(&self, id: u32) -> Option<BaseItem>;
    /// Whether the table is loaded.
    fn has(&self, table: Table) -> bool;
    /// CSWRules' number of races: ReadStatsFromGff refuses a race past it.
    fn race_count(&self) -> u8;
    /// CSWRules' tables, for what the loaders work out with the rules (the cached ability
    /// modifiers, the current hit and Force points, ...): None leaves those pending.
    fn rule_tables(&self) -> Option<&RuleTables> {
        None
    }
    /// Whether the item saver works an item's Cost out (GetCost) when no struct carries it: the
    /// world's own rules do (a simulation's items have new ids, so nothing carries theirs); the
    /// DLL's leave it to the game.
    fn worked_out_costs(&self) -> bool {
        false
    }
    /// The global number G_PC_LEVEL, which a scaled creature's level uses.
    fn pc_level(&self) -> Option<i32> {
        None
    }
    /// Whether the loaders equip what they read as the game's do: ReadItemsFromGff's
    /// CanEquipItem and EquipItem with the items' properties applied (tsl-items' handlers
    /// creature_load.rs). The world's own rules do; the runtime prediction of the game's loaders
    /// leaves the equipping to the game (its checks compare what the loaders read, the equipped
    /// items' effects aside). LoadObjectState's and PostProcess's ApplyEffect run the effect
    /// handlers either way (whenever there are rule tables): the effect list is theirs.
    fn runs_load_handlers(&self) -> bool {
        false
    }
    /// The effect id counter the loaders' CGameEffect(1)s take ids from (the game's at
    /// a save's module.ifo holds it as Mod_Effect_NxtId). None: the loads count from
    /// 1 on their own.
    fn effect_counter(&self) -> Option<&std::sync::atomic::AtomicU64> {
        None
    }
    /// CSWPartyTable (PT_CONTROLLED_NPC): the NPC played in the player's place, -1 for
    /// none. A player character's maximum hit and Force points follow its level-up records only
    /// while it is -1 (GetMaxHitPoints, GetMaxForcePoints), and the loaders' current points
    /// follow those maximums.
    fn played_npc(&self) -> i32 {
        -1
    }
    /// The table's row count, None without the table.
    fn rows(&self, _table: Table) -> Option<i32> {
        None
    }
}

/// GetCExoStringEntry into an out-string that held `start`: what it holds after, and whether
/// the cell was found.
pub fn string_or(rules: &dyn Rules, table: Table, row: i32, column: &str, start: &[u8]) -> (Vec<u8>, bool) {
    rules.string(table, row, column).unwrap_or_else(|| (start.to_vec(), false))
}

/// GetINTEntry's value when it finds the cell (its return value).
pub fn int_value(rules: &dyn Rules, table: Table, row: i32, column: &str) -> Option<i32> {
    match rules.int(table, row, column)? {
        (value, true) => value,
        _ => None,
    }
}

/// Whether GetINTEntry finds the cell (its return value).
pub fn int_found(rules: &dyn Rules, table: Table, row: i32, column: &str) -> bool {
    rules.int(table, row, column).is_some_and(|(_, found)| found)
}

/// GetINTEntry into an int that held `start`.
pub fn int_or(rules: &dyn Rules, table: Table, row: i32, column: &str, start: i32) -> i32 {
    rules.int(table, row, column).and_then(|(value, _)| value).unwrap_or(start)
}

/// The trap DCs' difficulty adjustment: -5
/// for difficulty 0, +5 for 2, else 0.
pub fn difficulty_adjust(rules: &dyn Rules) -> i32 {
    match rules.difficulty() {
        0 => -5,
        2 => 5,
        _ => 0,
    }
}

/// No tables, normal difficulty.
pub struct NoRules;

impl Rules for NoRules {
    fn string(&self, _: Table, _: i32, _: &str) -> Option<(Vec<u8>, bool)> {
        None
    }
    fn int(&self, _: Table, _: i32, _: &str) -> Option<(Option<i32>, bool)> {
        None
    }
    fn float(&self, _: Table, _: i32, _: &str) -> Option<(f32, bool)> {
        None
    }
    fn difficulty(&self) -> u8 {
        1
    }
    fn base_item(&self, _: u32) -> Option<BaseItem> {
        None
    }
    fn has(&self, _: Table) -> bool {
        false
    }
    fn race_count(&self) -> u8 {
        u8::MAX
    }
}

/// Tables loaded from their files, and a difficulty.
pub struct TableSet {
    tables: HashMap<Table, C2da>,
    pub difficulty: u8,
    /// CSWRules' tables (`load` loads them).
    pub rule_tables: Option<RuleTables>,
    /// G_PC_LEVEL.
    pub pc_level: Option<i32>,
    /// The effect id counter the loads take ids from (`Rules::effect_counter`): a simulation
    /// keeps it in step with its own (1 as made).
    pub effect_counter: std::sync::atomic::AtomicU64,
    /// The party table's NPC played in the player's place (`Rules::played_npc`; -1 as made).
    pub played_npc: i32,
    /// `Rules::runs_load_handlers` (true as made; off, the loads leave the equipping out as the
    /// DLL's prediction does).
    pub load_handlers: bool,
}

impl TableSet {
    pub fn new(difficulty: u8) -> TableSet {
        TableSet { tables: HashMap::new(), difficulty, rule_tables: None, pc_level: None, effect_counter: std::sync::atomic::AtomicU64::new(1), played_npc: -1, load_handlers: true }
    }

    pub fn insert(&mut self, table: Table, c2da: C2da) {
        self.tables.insert(table, c2da);
    }

    /// Every table, read with `read` (a 2DA file's bytes by resource name), and CSWRules'.
    pub fn load(difficulty: u8, mut read: impl FnMut(&str) -> Option<Vec<u8>>) -> TableSet {
        let mut set = TableSet::new(difficulty);
        for table in [Table::Appearance, Table::DoorTypes, Table::GenericDoors, Table::Placeables, Table::Portraits, Table::Traps, Table::Ranges, Table::EncDifficulty, Table::FractionalCr, Table::BaseItems, Table::RacialTypes, Table::CreatureSpeed, Table::BodyBag] {
            if let Some(c2da) = read(table.name()).and_then(|bytes| C2da::load(&bytes).ok()) {
                set.insert(table, c2da);
            }
        }
        set.rule_tables = Some(RuleTables::load(read));
        set
    }
}

impl Rules for TableSet {
    fn runs_load_handlers(&self) -> bool {
        self.load_handlers
    }
    fn effect_counter(&self) -> Option<&std::sync::atomic::AtomicU64> {
        Some(&self.effect_counter)
    }
    fn played_npc(&self) -> i32 {
        self.played_npc
    }
    fn worked_out_costs(&self) -> bool {
        true
    }
    fn string(&self, table: Table, row: i32, column: &str) -> Option<(Vec<u8>, bool)> {
        Some(self.tables.get(&table)?.string_entry(row, column.as_bytes()))
    }
    fn int(&self, table: Table, row: i32, column: &str) -> Option<(Option<i32>, bool)> {
        Some(self.tables.get(&table)?.int_entry(row, column.as_bytes()))
    }
    fn float(&self, table: Table, row: i32, column: &str) -> Option<(f32, bool)> {
        Some(self.tables.get(&table)?.float_entry(row, column.as_bytes()))
    }
    fn difficulty(&self) -> u8 {
        self.difficulty
    }

    /// From baseitems.2da as CSWBaseItemArray::Load reads it: ModelType and
    /// Container as ints, BodyVar a letter (A..Z as 1..26, else 1).
    fn base_item(&self, id: u32) -> Option<BaseItem> {
        let t = self.tables.get(&Table::BaseItems)?;
        if (id as i32) < 0 || id as i32 >= t.rows() {
            return None;
        }
        let row = id as i32;
        let letter = t.string_entry(row, b"BodyVar").0.to_ascii_uppercase();
        Some(BaseItem {
            model_type: t.int_entry(row, b"ModelType").0.unwrap_or(0) as u8,
            body_variation: match letter[..] {
                [c @ b'A'..=b'Z'] => c - 0x40,
                _ => 1,
            },
            container: t.int_entry(row, b"Container").0.unwrap_or(0) as u32,
            item_type: t.int_entry(row, b"ItemType").0.unwrap_or(0) as u8,
            stacking: t.int_entry(row, b"Stacking").0.unwrap_or(0) as u16,
            base_ac: t.int_entry(row, b"BaseAC").0.unwrap_or(0) as u8,
            weight: t.int_entry(row, b"TenthLBS").0.unwrap_or(0) as u8,
        })
    }

    fn has(&self, table: Table) -> bool {
        self.tables.contains_key(&table)
    }

    /// racialtypes.2da's rows, or no limit
    /// without the table.
    fn race_count(&self) -> u8 {
        self.tables.get(&Table::RacialTypes).map_or(u8::MAX, |t| t.rows().clamp(0, 255) as u8)
    }

    fn rule_tables(&self) -> Option<&RuleTables> {
        self.rule_tables.as_ref()
    }

    fn pc_level(&self) -> Option<i32> {
        self.pc_level
    }

    fn rows(&self, table: Table) -> Option<i32> {
        Some(self.tables.get(&table)?.rows())
    }
}

/// Another rules table's answers but for the party table's (`Rules::played_npc`): the rules as they answer
/// while that NPC is played in the player's place, or with -1 while the player plays its own character. A save
/// asks it for a file the game wrote at another time than the one it is saved in (GAMEINPROGRESS:PC, which
/// SwitchPlayerCharacter wrote while was -1).
pub struct WithPlayedNpc<'a> {
    pub inner: &'a dyn Rules,
    pub played_npc: i32,
}

impl Rules for WithPlayedNpc<'_> {
    fn string(&self, table: Table, row: i32, column: &str) -> Option<(Vec<u8>, bool)> {
        self.inner.string(table, row, column)
    }
    fn int(&self, table: Table, row: i32, column: &str) -> Option<(Option<i32>, bool)> {
        self.inner.int(table, row, column)
    }
    fn float(&self, table: Table, row: i32, column: &str) -> Option<(f32, bool)> {
        self.inner.float(table, row, column)
    }
    fn difficulty(&self) -> u8 {
        self.inner.difficulty()
    }
    fn base_item(&self, id: u32) -> Option<BaseItem> {
        self.inner.base_item(id)
    }
    fn has(&self, table: Table) -> bool {
        self.inner.has(table)
    }
    fn race_count(&self) -> u8 {
        self.inner.race_count()
    }
    fn rule_tables(&self) -> Option<&RuleTables> {
        self.inner.rule_tables()
    }
    fn worked_out_costs(&self) -> bool {
        self.inner.worked_out_costs()
    }
    fn pc_level(&self) -> Option<i32> {
        self.inner.pc_level()
    }
    fn runs_load_handlers(&self) -> bool {
        self.inner.runs_load_handlers()
    }
    fn effect_counter(&self) -> Option<&std::sync::atomic::AtomicU64> {
        self.inner.effect_counter()
    }
    fn played_npc(&self) -> i32 {
        self.played_npc
    }
    fn rows(&self, table: Table) -> Option<i32> {
        self.inner.rows(table)
    }
}
