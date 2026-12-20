//! the game's steps, each with the function it follows:
//!
//! A field the simulation does not hold is written as the game's constructor leaves it and named
//! (`client update: not modelled Appearance.NAME xN`); none is invented. A 'P' the engine would
//! crash on (an equipped item with no base item: reads GetBaseItem's without a
//! test) is not written and is counted (`client update: 'P'... not written:...`).
//!
//! Log lines (ClientState::note): one per 'P' written (client update: 'P' creature 0x.. "tag"
//! flags 0x..:... with each equipment record) and per 'P' not written; the tallies with the
//! visit's (`client update: 'P' N (...)`).

use std::collections::{BTreeMap, HashMap};

use tsl_net::client::consume::BaseItemShape;
use tsl_net::schedule::compare::TYPE_CREATURE;
use tsl_net::schedule::equip_compare::{self, EquipStoreOp, Equipment, NO_ITEM};
use tsl_net::update::{self, Appearance, EquipRecord, EquipmentState, EquippedItem, ItemDetails, ItemLook};
use tsl_world::loc::Loc;
use tsl_world::rules::{Rules, Table};
use tsl_world::rules_view::RulesView;
use tsl_world::{Item, ObjectId};

use super::create;
use crate::script::Runner;

/// The creature's and (the right and left hand's last instant equip) as the
/// simulation keeps them: `State::handler_fields` at (offset, 4).
pub const LAST_INSTANT_RIGHT: (u16, u8) = (0x11d4, 4);
pub const LAST_INSTANT_LEFT: (u16, u8) = (0x11d0, 4);

/// The names of what the simulation does not hold, written as the game's constructor leaves it.
pub mod unheld {
    pub const USABLE: &str = "Appearance.item usable";
    pub const HIT_POINTS: &str = "Appearance.creature hit points";
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LuoHead {
    pub block: Equipment,
    /// The stats' and (the first and last names) as the store copied them: None until
    /// a store with mask 0x400 (the first, made with 0xffffffff).
    pub names: Option<(Loc, Loc)>,
}

/// The id of the item in slot `mask` of creature `c`, `NO_ITEM` for
/// none.
fn slot_id(c: &crate::area::Creature, mask: u32) -> u32 {
    c.data.equipment.iter().find(|(m, _)| *m == mask).map_or(NO_ITEM, |(_, i)| i.object.id.0)
}

/// The item in slot `mask` (CSWInventory::GetItemInSlot), None for an empty slot.
fn slot_item(c: &crate::area::Creature, mask: u32) -> Option<&Item> {
    c.data.equipment.iter().find(|(m, _)| *m == mask).map(|(_, i)| i)
}

pub fn block(runner: &Runner, id: u32) -> Option<Equipment> {
    let c = runner.creature_of(id)?;
    let a = &c.data.appearance;
    Some(Equipment {
        items: equip_compare::ITEM_SLOTS.map(|s| slot_id(c, s)),
        w10: a.appearance_type,
        bytes: [a.phenotype, a.gender, a.colors[0], a.colors[1], a.colors[2], a.colors[3], a.head, a.head_extra[0], a.head_extra[1]],
        d1c: a.use_backup_head,
        b20: a.duplicating_head,
        w2a: c.data.sound_set,
    })
}

/// head of a new LUO for object `id`: a creature's block, else
/// zero.
pub fn new_head(runner: &Runner, id: u32) -> LuoHead {
    LuoHead { block: block(runner, id).unwrap_or_default(), names: None }
}

/// : 0 for anything that is not a creature, else the bits of the fields
/// of the block that differ from the head's.
pub fn compare(runner: &Runner, id: u32, head: &LuoHead) -> u32 {
    match block(runner, id) {
        Some(now) => equip_compare::mask(TYPE_CREATURE, &now, &head.block),
        None => 0,
    }
}

/// : nothing for anything that is not a creature; the block into
/// the head, and with mask 0x400 the creature's first and last names into it.
pub fn store(runner: &Runner, id: u32, head: &mut LuoHead, mask: u32) {
    let Some(now) = block(runner, id) else { return };
    for op in equip_compare::store(TYPE_CREATURE, &now, &mut head.block, mask) {
        let Some(c) = runner.creature_of(id) else { continue };
        let names = head.names.get_or_insert_with(|| (c.data.stats.first_name.clone(), c.data.stats.last_name.clone()));
        match op {
            EquipStoreOp::LocString90 => names.0 = c.data.stats.first_name.clone(),
            EquipStoreOp::LocString98 => names.1 = c.data.stats.last_name.clone(),
        }
    }
}

/// The base item's two columns the client's readers branch on, for every row of baseitems.2da:
/// ModelType and ItemType, as `CSWBaseItemArray::Load` stores them in
/// the one CSWRules the game's server and client share (net's `BaseItemShape::from_columns`).
/// Empty without the table.
pub fn base_item_shapes(runner: &Runner) -> HashMap<u32, BaseItemShape> {
    let rules = &runner.server.rules;
    let rows = rules.rows(Table::BaseItems).unwrap_or(0).max(0);
    (0..rows)
        .map(|row| {
            let int = |column: &str| tsl_world::rules::int_value(rules, Table::BaseItems, row, column).unwrap_or(0);
            (row as u32, BaseItemShape::from_columns(i64::from(int("modeltype")), i64::from(int("itemtype"))))
        })
        .collect()
}

/// tsl-items' object functions' outside, for on an item's copy: the base items only
/// (no client: the uses are worked out, nothing is sent).
struct UsesEnv<'a> {
    rules: &'a tsl_world::rules::TableSet,
}

impl tsl_items::object::Env for UsesEnv<'_> {
    fn base_item(&self, base: u32) -> tsl_items::Answer<Option<tsl_items::object::Base>> {
        Ok(self.rules.base_item(base).map(|b| tsl_items::object::Base { model_type: b.model_type, container: b.container, item_type: b.item_type }))
    }
}

/// GetCurrentHitPoints(0) and GetMaxHitPoints(1) (the
/// virtual ) of creature `id`, through tsl-rules over the creature, as reads
/// them; None where the rules leave them.
pub fn hit_points(runner: &Runner, id: u32) -> Option<(i16, i16)> {
    let cr = runner.creature_of(id)?;
    let tables = runner.server.rules.rule_tables.as_ref()?;
    let view = RulesView::new(tables, vec![&cr.data], crate::creature_stats::rules_server(runner));
    let c = ObjectId(id);
    use tsl_rules::Creatures as _;
    let current = view.current_hit_points(c).ok()?;
    let max = tsl_rules::creature::max_hit_points_virtual(&view, c, true).ok()?;
    Some((current, max))
}

pub fn equipped_item(runner: &Runner, creature: u32, item: &Item, hp: Option<(i16, i16)>, not_held: &mut Vec<&'static str>) -> Result<EquippedItem, &'static str> {
    let rules = &runner.server.rules;
    let Some(base) = rules.base_item(item.base_item) else { return Err("an equipped item with no base item") };
    let look = ItemLook { base_item: item.base_item, look: Some((item.model_variation, (base.model_type == 1).then_some((item.body_variation, item.texture_variation)))) };
    let word_284 = (0x1f..=0x26).contains(&base.item_type).then_some(if base.model_type == 1 { u16::from(base.base_ac) } else { 0 });
    // GetCost with the base item's cost multiplier (the party table's
    // PT_COST_MULT_LIST, 1.0 as loaded).
    let multiplier = runner.server.party.table.as_ref().and_then(|t| t.cost_multipliers.get(item.base_item as usize)).map_or(1.0, |&m| m);
    let id = item.object.id.0;
    let usable = match hp {
        Some(hp) => match crate::equip_rules::can_use(&runner.server, creature, id, hp) {
            Some(u) => u32::from(u),
            None => {
                not_held.push(unheld::USABLE);
                0
            }
        },
        None => {
            not_held.push(unheld::HIT_POINTS);
            0
        }
    };
    let properties = item.properties[0]
        .iter()
        .map(|p| {
            let raw = p.to_raw();
            (u16::from_le_bytes([raw[0], raw[1]]), u16::from_le_bytes([raw[2], raw[3]]), u16::from_le_bytes([raw[6], raw[7]]), raw[9])
        })
        .collect();
    // and..: uses shown, worked out on the item's image as
    // LoadDataFromGff and each use leave them.
    let mut image = item.image();
    tsl_items::object::update_uses(&mut UsesEnv { rules }, &mut image);
    let details = ItemDetails {
        word_284,
        name: create::wire(&item.localized_name),
        cost: item.cost(multiplier),
        dword_2cc: item.stack_size,
        usable,
        flag_2c8: (item.flags >> 5) & 1,
        properties,
        byte_278: image.uses_shown,
        bytes_279: image.uses,
    };
    Ok(EquippedItem { id, look, details })
}

/// What wrote for one creature.
#[derive(Clone, Debug, PartialEq)]
pub struct Written {
    /// The record's bytes ('P', 5, the id, the flags WORD, ...).
    pub bytes: Vec<u8>,
    pub appearance: Appearance,
    pub clears: [bool; 2],
    pub not_held: Vec<&'static str>,
}

/// The creature's last instant equip flag of a hand.
pub fn last_instant(runner: &Runner, id: u32, field: (u16, u8)) -> u32 {
    runner.server.state(id).and_then(|s| s.handler_fields.get(&field).copied()).unwrap_or(0)
}

/// : the 'P' record. Err (nothing
/// written) for an object that is not a creature of the area and for what the engine would crash on.
pub fn record(runner: &Runner, id: u32, head: &LuoHead, flags: u32) -> Result<Written, &'static str> {
    let c = runner.creature_of(id).ok_or("not a creature of the area")?;
    let now = block(runner, id).ok_or("not a creature of the area")?;
    let b = now.bytes;
    let mut a = Appearance {
        id,
        flags,
        names: None,
        w1184: now.w10,
        b1186: b[0],
        b1187: b[1],
        b118c: b[6],
        bool_1190: now.d1c,
        b1194: now.b20,
        b118d: b[7],
        b118e: b[8],
        b1188: b[2],
        b1189: b[3],
        b118a: b[4],
        b118b: b[5],
        w10ec: now.w2a,
        equipment: None,
    };
    if flags & 0x400 != 0 {
        a.names = Some((create::wire(&c.data.stats.first_name), create::wire(&c.data.stats.last_name)));
    }
    let mut not_held = Vec::new();
    let mut clears = [false; 2];
    let full = flags == u32::MAX;
    if full || flags & 0x200 != 0 {
        let hp = hit_points(runner, id);
        let mut items: [Option<EquippedItem>; 4] = Default::default();
        for (i, &slot) in update::SLOTS.iter().enumerate() {
            if let Some(item) = slot_item(c, slot) {
                items[i] = Some(equipped_item(runner, id, item, hp, &mut not_held)?);
            }
        }
        let body_same = now.w10 == head.block.w10 && now.bytes[..6] == head.block.bytes[..6];
        let state = EquipmentState {
            current: now.items,
            last: head.block.items,
            body_same,
            items,
            instant_10: last_instant(runner, id, LAST_INSTANT_RIGHT),
            instant_20: last_instant(runner, id, LAST_INSTANT_LEFT),
        };
        let (n, records, cleared) = update::equipment(&state, full).ok_or("the equipment delta equips a changed slot with no item")?;
        clears = cleared;
        a.equipment = Some((n, records));
    }
    Ok(Written { bytes: update::appearance_record(&a), appearance: a, clears, not_held })
}

/// The log line of one 'P' written: the flags, the body when it changed, each equipment record.
pub fn describe(w: &Written, tag: &str) -> String {
    let a = &w.appearance;
    let mut parts = Vec::new();
    if a.names.is_some() {
        parts.push("the names".to_string());
    }
    if a.flags & 0x18ff != 0 || a.flags & 0xc000 != 0 {
        parts.push(format!(
            "appearance {} phenotype {} gender {} colours {:?} head {} extra {:?} backup head {} duplicating {}",
            a.w1184,
            a.b1186,
            a.b1187,
            [a.b1188, a.b1189, a.b118a, a.b118b],
            a.b118c,
            [a.b118d, a.b118e],
            a.bool_1190,
            a.b1194
        ));
    }
    if a.flags & 0x2000 != 0 {
        parts.push(format!("sound set {}", a.w10ec));
    }
    if let Some((n, records)) = &a.equipment {
        let rs: Vec<String> = records
            .iter()
            .map(|r| match r {
                EquipRecord::Unequip { slot, last_instant } => format!("D slot {slot:#x}{}", if matches!(slot, 0x10 | 0x20) { format!(" instant {last_instant}") } else { String::new() }),
                EquipRecord::Equip { slot, last_instant, item } => format!(
                    "A slot {slot:#x} item {:#x} base {} look {:?}{}",
                    item.id,
                    item.look.base_item,
                    item.look.look,
                    if matches!(slot, 0x10 | 0x20) { format!(" instant {last_instant}") } else { String::new() }
                ),
            })
            .collect();
        parts.push(format!("equipment count {n}: {}", rs.join(", ")));
    }
    let cleared: Vec<&str> = [(w.clears[0], "internal"), (w.clears[1], "internal")].iter().filter(|c| c.0).map(|c| c.1).collect();
    if !cleared.is_empty() {
        parts.push(format!("last instant equip cleared: {}", cleared.join(", ")));
    }
    format!("client update: 'P' creature {:#x} \"{tag}\" flags {:#x} ({} bytes): {}", a.id, a.flags, w.bytes.len(), parts.join("; "))
}

/// What the visit's 'P' records came to, counted.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    /// 'P' records written: with the flags 0xffffffff (a new creature's), and the others.
    pub full: u64,
    pub delta: u64,
    /// Their equipment records, by kind ('A' an item on, 'D' a slot off).
    pub equip: u64,
    pub unequip: u64,
    /// The 'P' records not written, by why.
    pub not_written: BTreeMap<&'static str, u64>,
    /// The fields written as the constructor leaves them, by name.
    pub not_held: BTreeMap<&'static str, u64>,
    /// Equipment compares that found a difference, and stores.
    pub compared_changed: u64,
}

impl Tally {
    pub fn add(&mut self, w: &Written) {
        if w.appearance.flags == u32::MAX {
            self.full += 1;
        } else {
            self.delta += 1;
        }
        if let Some((_, records)) = &w.appearance.equipment {
            for r in records {
                match r {
                    EquipRecord::Equip { .. } => self.equip += 1,
                    EquipRecord::Unequip { .. } => self.unequip += 1,
                }
            }
        }
        for &n in &w.not_held {
            *self.not_held.entry(n).or_default() += 1;
        }
    }

    /// `client update: 'P' N (full F, delta D; equipment records: A n, D n), compares with a
    /// change C, not written W`, then one `client update: not modelled Appearance.X xN` per field
    /// and one `client update: 'P' not written (why) xN` per reason.
    pub fn lines(&self) -> Vec<String> {
        let not_written: u64 = self.not_written.values().sum();
        let mut out = vec![format!(
            "client update: 'P' {} (full {}, delta {}; equipment records: A {}, D {}), equipment compares with a change {}, not written {not_written}",
            self.full + self.delta,
            self.full,
            self.delta,
            self.equip,
            self.unequip,
            self.compared_changed
        )];
        out.extend(self.not_held.iter().map(|(k, n)| format!("client update: not modelled {k} x{n}")));
        out.extend(self.not_written.iter().map(|(k, n)| format!("client update: 'P' not written ({k}) x{n}")));
        out
    }
}
