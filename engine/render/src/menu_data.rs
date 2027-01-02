//! What the in-game screens show (gui_menu.rs and the screens), read from tsl-sim's server the
//! way the game's client reads its server: the party's creatures (CSWParty, the leader first)
//! their equipped items and the party's repository (CSWPartyTable::GetPartyItems), the numbers
//! through tsl-rules over tsl-world's creatures (`RulesView`, the functions the game's screens
//! call: GetSTRStat, GetMaxHitPoints, GetArmorClass, the saves, GetExpNeededForLevelUp
//! CanLevelUp, GetSkillRank, GetMeleeAttackBonus), and the item texts through tsl-items
//! . Names, icons and descriptions come from the 2DAs and
//! the talk table as the client's lookups make them (CSWSItem::GetIcon
//! CSWBaseItem::GetIconResRef, classes.2da, skills.2da, feat.2da, spells.2da).
//!
//! Nothing here changes the simulation: equipping goes through tsl-sim's action queue
//! (gui_equip.rs), the rest only reads.

use std::collections::HashMap;

use tsl_items::examine::{self as ex, Ans, Base, Decline, Examine, Property, Table as ExTable};
use tsl_rules::Ability;
use tsl_sim::script::Runner;
use tsl_world::c2da::C2da;
use tsl_world::loc::{Loc, Talk};
use tsl_world::rules::{Table, int_value, string_or};
use tsl_world::{Item, ObjectId};

use crate::gui::ResHost;
use crate::gui_dialog::{self, Player, StandaloneTokens};

/// The talk table as tsl-world's `Loc` asks it (the GUI host's, Windows-1252 bytes).
pub struct HostTalk<'a>(pub &'a ResHost);

impl Talk for HostTalk<'_> {
    fn fetch(&self, strref: u32, _alternate: u8) -> Vec<u8> {
        if strref == u32::MAX { Vec::new() } else { self.0.talk(strref) }
    }
}

/// 2DAs the screens read, parsed once (C2DA, as the game's readers answer).
#[derive(Default)]
pub struct Tables {
    tables: HashMap<String, Option<C2da>>,
    /// The screens' 3D views left out (the tests that run without a GPU); the views themselves are the GUI
    /// world's (gui.rs `ResHost::live`, gui_scene.rs).
    pub views_off: bool,
}

impl Tables {
    pub fn get(&mut self, host: &ResHost, name: &str) -> Option<&C2da> {
        let key = name.to_ascii_lowercase();
        if !self.tables.contains_key(&key) {
            let t = host.res.read(&key, "2da").ok().flatten().and_then(|b| C2da::load(&b).ok());
            self.tables.insert(key.clone(), t);
        }
        self.tables.get(&key)?.as_ref()
    }

    /// A cell as an int (None: not there).
    pub fn int(&mut self, host: &ResHost, table: &str, row: i32, column: &str) -> Option<i32> {
        match self.get(host, table)?.int_entry(row, column.as_bytes()) {
            (Some(v), true) => Some(v),
            _ => None,
        }
    }

    /// A cell's text (empty: not there).
    pub fn string(&mut self, host: &ResHost, table: &str, row: i32, column: &str) -> Vec<u8> {
        self.get(host, table).map(|t| t.string_entry(row, column.as_bytes()).0).unwrap_or_default()
    }

    pub fn rows(&mut self, host: &ResHost, table: &str) -> i32 {
        self.get(host, table).map_or(0, |t| t.rows())
    }
}

/// CServerExoApp::GetItemByGameObjectID is not null: the item is in the party's repository, a creature's
/// inventory or equipment, or lies in the area.
pub fn item_exists(r: &Runner, id: u32) -> bool {
    if r.server.party.items.iter().any(|i| i.object.id.0 == id) || r.server.area.as_ref().is_some_and(|a| a.objects.contains_key(&tsl_world::ObjectId(id))) {
        return true;
    }
    for &c in &r.server.party.creatures {
        if let Some(c) = r.creature_of(c)
            && (c.data.equipment.iter().any(|(_, i)| i.object.id.0 == id) || c.data.inventory.iter().any(|i| i.object.id.0 == id))
        {
            return true;
        }
    }
    false
}

/// The party's creatures, the leader first (CSWParty's characters).
pub fn party(r: &Runner) -> Vec<u32> {
    // The client's party (CSWParty: CSWParty::GetCharacter(n), the leader first once SetLeader has
    // turned the slots; the HUD's portraits and the menus' "the leader" read it), else, before the
    // client's party is put together, the server's party table.
    let p = &r.server.party;
    if p.client_slots.is_empty() { p.creatures.clone() } else { p.client_slots.clone() }
}

pub fn creature(r: &Runner, id: u32) -> Option<&tsl_world::Creature> {
    r.server.area.as_ref()?.creature(ObjectId(id)).map(|c| &c.data)
}

pub fn alignment_zone(r: &Runner, id: u32) -> i32 {
    use tsl_world::gff::{Reader, Reads};
    let Some(area) = r.server.area.as_ref() else { return 0 };
    let Some(c) = area.creature(ObjectId(id)) else { return 0 };
    let are = r.server.resman.read(&r.server.module.entry_area, tsl_formats::ResType(2012)).ok().flatten();
    let ratings: Option<Vec<u32>> = are.as_deref().and_then(|bytes| {
        let f = tsl_world::gff::File::new(bytes)?;
        let top = f.top_level()?;
        let rooms = f.list(top, b"Rooms")?;
        let n = f.list_count(&rooms);
        (n > 0).then(|| (0..n).map(|i| f.list_element(&rooms, i).map_or(0, |s| f.int(s, "ForceRating", 0).1)).collect())
    });
    let index = vec![0u8; tsl_walkmesh::Rooms::count(&area.walkmesh)];
    tsl_walkmesh::area_queries::room_force_rating(&area.walkmesh, c.data.object.position(), ratings.as_deref(), &index).map_or(0, |v| v as i32)
}

/// The item in a slot (its bit), as CSWCCreature::GetEquippedItemID finds it.
pub fn equipped(r: &Runner, id: u32, slot: u32) -> Option<&Item> {
    creature(r, id)?.equipment.iter().find(|(bit, _)| *bit == slot).map(|(_, i)| i)
}

/// clear for one id: the party's
/// repository, else what a creature in the area wears. Whether the flag was set.
pub fn clear_new_flag(r: &mut Runner, item: u32) -> bool {
    const NEW: u32 = tsl_world::item::flags::NEW;
    let clear = |i: &mut Item| {
        let was = i.flags & NEW != 0;
        i.flags &= !NEW;
        was
    };
    if let Some(i) = r.server.party.items.iter_mut().find(|i| i.object.id.0 == item) {
        return clear(i);
    }
    let Some(area) = r.server.area.as_mut() else { return false };
    for thing in area.objects.values_mut() {
        if let tsl_sim::area::Thing::Creature(c) = thing {
            if let Some((_, i)) = c.data.equipment.iter_mut().find(|(_, i)| i.object.id.0 == item) {
                return clear(i);
            }
            if let Some(i) = c.data.inventory.iter_mut().find(|i| i.object.id.0 == item) {
                return clear(i);
            }
        }
    }
    false
}

/// The loose items a creature's screens list: the party's repository for a party member
/// (CSWPartyTable's items), else the creature's own inventory.
pub fn loose_items(r: &Runner, id: u32) -> Vec<&Item> {
    if r.party_member(id) {
        return r.server.party.items.iter().collect();
    }
    creature(r, id).map(|c| c.inventory.iter().collect()).unwrap_or_default()
}

/// An item by id among a creature's equipment and the loose items it sees.
pub fn find_item(r: &Runner, owner: u32, item: u32) -> Option<&Item> {
    if let Some(c) = creature(r, owner)
        && let Some((_, i)) = c.equipment.iter().find(|(_, i)| i.object.id.0 == item)
    {
        return Some(i);
    }
    loose_items(r, owner).into_iter().find(|i| i.object.id.0 == item)
}

/// baseitems.2da's EquipableSlots for a base item (CSWBaseItem +4).
pub fn equipable_slots(r: &Runner, base: u32) -> u32 {
    int_value(&r.server.rules, Table::BaseItems, base as i32, "equipableslots").unwrap_or(0) as u32
}

/// CanEquipItem(item, &slot, 0, 0, 0): the
/// answer for `mask` as the equipment screen's list asks it; None where the standalone flow declines.
pub fn can_equip(r: &Runner, creature: u32, item: u32, mask: u32) -> Option<u32> {
    let mut slot = mask;
    tsl_sim::equip_rules::can_equip(&r.server, creature, item, &mut slot)
}

/// : whether the creature is proficient with the item.
pub fn proficient(r: &Runner, creature: u32, item: u32) -> Option<bool> {
    tsl_sim::equip_rules::proficient(&r.server, creature, item)
}

/// The client option "Hide Unequippable" (CClientOptions bit 0, swkotor2.ini's Game
/// Options): off without the ini.
pub fn hide_unequippable() -> bool {
    static HIDE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *HIDE.get_or_init(|| {
        let Some(ini) = tsl_render::steam_install().and_then(|g| std::fs::read_to_string(g.join("swkotor2.ini")).ok()) else { return false };
        let mut section = String::new();
        for line in ini.lines().map(str::trim) {
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                section = name.to_string();
            } else if section.eq_ignore_ascii_case("Game Options")
                && let Some((k, v)) = line.split_once('=')
                && k.trim().eq_ignore_ascii_case("Hide Unequippable")
            {
                return v.trim().parse::<i32>().is_ok_and(|v| v & 1 != 0);
            }
        }
        false
    })
}

/// A baseitems.2da cell as an int (0: not there).
pub fn base_int(r: &Runner, base: u32, column: &str) -> i32 {
    int_value(&r.server.rules, Table::BaseItems, base as i32, column).unwrap_or(0)
}

/// Pure icon ResRef formatter matching `CSWSItem::GetIcon` / `CSWBaseItem::GetIconResRef`.
/// Normalizes TSLRCM's `override/brokenitem.uti` (`ModelVariation = 92`, which collides with
/// Nar Shaddaa's Maneuvering Flaps `airspeeder42.uti` -> `ip_pltuseitm_092`) back to vanilla
/// KOTOR II's authentic Broken Item debris icon (`ModelVariation = 10` -> `ip_pltuseitm_010`)
/// while leaving `Airspeeder42` and every other plot item untouched.
pub fn icon_resref(
    class: &str,
    model_type: i32,
    gender_specific: bool,
    model_variation: u8,
    texture_variation: u8,
    tag: &[u8],
    base_item: u32,
) -> String {
    if class.is_empty() {
        return String::new();
    }
    let class = class.to_ascii_lowercase();
    let mut variation = if model_type == 0 { model_variation } else { texture_variation } as i16;
    if base_item == 64 && model_type == 0 && variation == 92 && tag.eq_ignore_ascii_case(b"brokenitem") {
        variation = 10;
    }
    if gender_specific {
        format!("i{class}_m_{variation:03}")
    } else {
        format!("i{class}_{variation:03}")
    }
}

/// CSWSItem::GetIcon and CSWBaseItem::GetIconResRef: "i" + ItemClass +
/// "_" + the model variation (the texture variation for a ModelType other than 0) as %03d
/// "_m_" in between for a GenderSpecific base item ('m'); none without a base item.
pub fn item_icon(r: &Runner, item: &Item) -> String {
    let rules = &r.server.rules;
    let row = item.base_item as i32;
    let (class, found) = string_or(rules, Table::BaseItems, row, "itemclass", b"");
    if !found || class.is_empty() {
        return String::new();
    }
    let class = String::from_utf8_lossy(&class);
    let model_type = int_value(rules, Table::BaseItems, row, "modeltype").unwrap_or(0);
    let gender_specific = int_value(rules, Table::BaseItems, row, "genderspecific").unwrap_or(0) != 0;
    icon_resref(
        &class,
        model_type,
        gender_specific,
        item.model_variation,
        item.texture_variation,
        &item.object.tag,
        item.base_item,
    )
}

/// A localized string's text in the game's bytes (CExoLocString::GetString, English).
pub fn loc_text(host: &ResHost, loc: &Loc) -> Vec<u8> {
    loc.clone().get_string(0, 0, &HostTalk(host))
}

/// The talk table's tokens substituted as ParseStr does, for `player`.
pub fn parsed(host: &mut ResHost, text: &[u8], player: &Player) -> Vec<u8> {
    if !text.contains(&b'<') && !text.contains(&b'{') {
        return text.to_vec();
    }
    let table = gui_dialog::token_table(host);
    let talk = |s: u32| host.talk(s);
    let mut tokens = StandaloneTokens { player, table: &table, tlk: &talk };
    gui_dialog::substitute(text, &mut tokens)
}

/// An item's name as the screens show it (its LocalizedName, tokens substituted).
pub fn item_name(host: &mut ResHost, item: &Item, player: &Player) -> Vec<u8> {
    let name = loc_text(host, &item.localized_name);
    parsed(host, &name, player)
}

/// The talk table's text for a strref (CClientExoApp::GetGUIString).
pub fn gui_string(host: &ResHost, strref: u32) -> Vec<u8> {
    host.talk(strref)
}

// --- the examine text (tsl-items) ----------------------------------------------------------------

/// tsl-items' `Examine` over the GUI host's 2DAs and talk table: what the game's CSWRules
/// tables and client strings answer.
struct HostExamine<'a> {
    host: &'a ResHost,
    tables: &'a mut Tables,
    description: Vec<u8>,
    player_name: Vec<u8>,
    npcs: Vec<i32>,
}

impl HostExamine<'_> {
    fn table_name(&mut self, table: ExTable<'_>) -> Ans<String> {
        let indexed = |t: &mut Tables, host: &ResHost, index: &str, column: &str, i: u8| -> Option<String> {
            let rows = t.rows(host, index);
            if i as i32 >= rows & 0xff {
                return None;
            }
            Some(String::from_utf8_lossy(&t.string(host, index, i as i32, column)).into_owned())
        };
        Ok(match table {
            ExTable::Rules(r) => r.resref().to_string(),
            ExTable::Cost(i) => indexed(self.tables, self.host, "iprp_costtable", "Name", i).ok_or(Decline("no such cost table"))?,
            ExTable::Param(i) => indexed(self.tables, self.host, "iprp_paramtable", "TableResRef", i).ok_or(Decline("no such param table"))?,
            ExTable::Loaded(r) => String::from_utf8_lossy(r).into_owned(),
        })
    }
}

impl Examine for HostExamine<'_> {
    fn base_item(&mut self, id: i32) -> Ans<Option<Base>> {
        let Some(t) = self.tables.get(self.host, "baseitems") else { return Err(Decline("no baseitems.2da")) };
        if id < 0 || id >= t.rows() {
            return Ok(None);
        }
        let int = |c: &str| t.int_entry(id, c.as_bytes());
        let stored = |c: &str| int(c).0.unwrap_or(0);
        let found_or = |c: &str, d: i32| match int(c) {
            (Some(v), true) => v,
            _ => d,
        };
        Ok(Some(Base {
            weapon_type: stored("WeaponType") as u8,
            damage_flags: stored("DamageFlags") as u32,
            ranged: found_or("RangedWeapon", 0) as u8,
            weapon_size: stored("WeaponSize") as u8,
            num_dice: stored("NumDice") as u8,
            die: stored("DieToRoll") as u8,
            crit_threat: stored("CritThreat") as u8,
            crit_mult: stored("CritHitMult") as u8,
            max_attack_range: t.float_entry(id, b"MaxAttackRange").0,
            base_ac: stored("BaseAC") as u8,
            ac_enchant: found_or("AC_Enchant", 0xff) as u8,
            item_type: stored("ItemType") as u8,
            dex_bonus: found_or("DEXBONUS", 0xff) as u8,
            req_feats: (0..5)
                .filter_map(|i| match int(&format!("ReqFeat{i}")) {
                    (Some(v), true) => Some(v as u16),
                    _ => None,
                })
                .collect(),
        }))
    }

    fn int(&mut self, table: ExTable<'_>, row: i32, column: &str) -> Ans<(Option<i32>, bool)> {
        let name = self.table_name(table)?;
        let t = self.tables.get(self.host, &name).ok_or(Decline("a table that isn't there"))?;
        Ok(t.int_entry(row, column.as_bytes()))
    }

    fn string(&mut self, table: ExTable<'_>, row: i32, column: &str) -> Ans<(Vec<u8>, bool)> {
        let name = self.table_name(table)?;
        let t = self.tables.get(self.host, &name).ok_or(Decline("a table that isn't there"))?;
        Ok(t.string_entry(row, column.as_bytes()))
    }

    fn load(&mut self, resref: &[u8]) -> Ans<bool> {
        Ok(self.tables.get(self.host, &String::from_utf8_lossy(resref)).is_some())
    }

    fn gui_string(&mut self, strref: u32) -> Ans<Vec<u8>> {
        Ok(self.host.talk(strref))
    }

    fn simple_string(&mut self, strref: u32) -> Ans<Vec<u8>> {
        Ok(self.host.talk(strref))
    }

    fn player_name(&mut self) -> Ans<Option<Vec<u8>>> {
        Ok(Some(self.player_name.clone()))
    }

    fn party_npc(&mut self, index: i32) -> Ans<Option<i32>> {
        Ok(Some(self.npcs.get(index as usize).copied().unwrap_or(-1)))
    }

    fn description(&mut self) -> Ans<Vec<u8>> {
        Ok(self.description.clone())
    }
}

/// What tsl-items' examine functions read of an item.
fn examine_item(item: &Item) -> ex::Item {
    let props = |list: &[tsl_world::properties::ItemProperty]| -> Vec<Property> {
        list.iter()
            .map(|p| Property {
                kind: p.kind,
                subtype: p.subtype,
                cost_table: p.cost_table,
                cost_value: p.cost_value,
                param: p.param1,
                param_value: p.param1_value,
                useable: p.useable as u8,
                uses_per_day: p.uses_per_day,
                upgrade: p.upgrade_type,
            })
            .collect()
    };
    ex::Item {
        base: item.base_item as i32,
        active: props(&item.properties[0]),
        passive: props(&item.properties[1]),
        upgrades: item.upgrades,
        stack: item.stack_size,
        charges: item.charges as i32,
        max_charges: item.max_charges as i32,
    }
}

/// An item's examine text: its identified description
/// and the property lines, tokens substituted as the inventory's description does (ParseStr).
/// A part tsl-items declines leaves the description alone.
pub fn examine(host: &mut ResHost, tables: &mut Tables, r: &Runner, item: &Item, player: &Player) -> Vec<u8> {
    let text = examine_unparsed(host, tables, r, item);
    parsed(host, &text, player)
}

/// text as the item gives it, its tokens left (the lab station's shows it so: only the
/// workbench's runs ParseStr on it; tsl-render workbench_lifted::lab_describe).
pub fn examine_unparsed(host: &mut ResHost, tables: &mut Tables, r: &Runner, item: &Item) -> Vec<u8> {
    let description = loc_text(host, &item.desc_identified);
    let player_name = r.server.party.table.as_ref().map(|t| gui_dialog::bytes_of(&t.pc_name)).unwrap_or_default();
    let npcs = (0..12).map(|i| r.server.party.npcs.get(i).copied().unwrap_or(-1)).collect();
    let mut e = HostExamine { host, tables, description: description.clone(), player_name, npcs };
    ex::examine(&mut e, &examine_item(item)).unwrap_or(description)
}

/// on the upgrade fitted in a slot (tsl-items' `prop_text::slot_text`): the first five passive
/// properties that give a text, one line each. The upgrade screen's LBL_PROPERTY shows it.
pub fn slot_text(host: &mut ResHost, tables: &mut Tables, item: &Item) -> Vec<u8> {
    let mut e = HostExamine { host, tables, description: Vec::new(), player_name: Vec::new(), npcs: Vec::new() };
    tsl_items::prop_text::slot_text(&mut e, &examine_item(item)).map(|t| t.bytes().to_vec()).unwrap_or_default()
}

/// on the working item (tsl-items' `prop_text::upgrade_text`): the lines of the properties whose
/// UpgradeType byte is `upgrade`, sorted under the heading (GUI string 1545).
pub fn upgrade_text(host: &mut ResHost, tables: &mut Tables, item: &Item, upgrade: u8) -> Vec<u8> {
    let mut e = HostExamine { host, tables, description: Vec::new(), player_name: Vec::new(), npcs: Vec::new() };
    tsl_items::prop_text::upgrade_text(&mut e, &examine_item(item), upgrade).map(|t| t.bytes().to_vec()).unwrap_or_default()
}

/// The stack size of the party item CItemRepository::FindItemWithTag finds for `tag` (the first whose tag
/// matches without case), 0 when the party holds none.
pub fn find_party_stack(r: &Runner, tag: &[u8]) -> u32 {
    r.server.party.items.iter().find(|i| i.object.tag.eq_ignore_ascii_case(tag)).map_or(0, |i| i.stack_size)
}

/// baseitems.2da's BodyVar as the loader stores it: A..Z as 1..26, anything else 1.
pub fn body_variation(r: &Runner, base: u32) -> u8 {
    let (cell, _) = string_or(&r.server.rules, Table::BaseItems, base as i32, "bodyvar", b"");
    match cell.to_ascii_uppercase()[..] {
        [c @ b'A'..=b'Z'] => c - 0x40,
        _ => 1,
    }
}

// --- the numbers (tsl-rules) ------------------------------------------------------------------------

/// The character sheet's numbers, as CSWGuiInGameCharacter's update asks them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sheet {
    /// GetSTRStat.. GetCHAStat in Ability order, each with its cached modifier
    /// and the base score: the label is coloured by score - base.
    pub abilities: [(i32, i32, i32); 6],
    /// GetDEXMod(1) and GetDEXMod(0) (the DEX modifier label's colour when the score is the base).
    pub dex_mod: (i32, i32),
    /// Fortitude, reflex, will (the totals) and their effects' parts.
    pub saves: [i32; 3],
    pub save_bases: [i32; 3],
    /// GetArmorClass.
    pub defense: i32,
    /// Current hit points and GetMaxHitPoints.
    pub vitality: (i32, i32),
    /// The Force: current and maximum for a Jedi class, else None.
    pub force: Option<(i32, i32)>,
    pub experience: u32,
    /// GetExpNeededForLevelUp (None: -1, the cap).
    pub needed: Option<u32>,
    pub can_level_up: bool,
    /// GoodEvil (0 dark .. 100 light).
    pub good_evil: i32,
    /// (classes.2da row, level) per class slot.
    pub classes: Vec<(u8, u8)>,
    pub race: u16,
}

/// Maps `tsl_rules::Ability` (STR, DEX, CON, INT, WIS, CHA) to its slot in
/// `tsl_world::CreatureStats::abilities` (GFF order: STR, DEX, INT, WIS, CON, CHA).
pub fn gff_ability_index(ability: Ability) -> usize {
    match ability {
        Ability::Str => 0,
        Ability::Dex => 1,
        Ability::Int => 2,
        Ability::Wis => 3,
        Ability::Con => 4,
        Ability::Cha => 5,
    }
}

/// The sheet of creature `id` (None: not in the area or the rules can't answer).
pub fn sheet(r: &mut Runner, id: u32) -> Option<Sheet> {
    let c = creature(r, id)?.clone();
    let stats = &c.stats;
    let rules = &stats.rules;
    let classes: Vec<(u8, u8)> = (0..rules.class_count.min(2)).map(|i| (rules.classes[i as usize].class, rules.classes[i as usize].level)).collect();
    let o = ObjectId(id);
    let computed = tsl_sim::combat::with_creature_view(r, id, |v| {
        let mut out = Sheet::default();
        for (i, a) in Ability::ALL.iter().enumerate() {
            // CreatureStats::abilities is in GFF order (Str, Dex, Int, Wis, Con, Cha),
            // whereas Ability::ALL and RulesStats::ability_modifiers are (Str, Dex, Con, Int, Wis, Cha).
            // Both Base Undivided CHA and Section 7.4 Prestige Mastery (+3 INT/+3 WIS/+3 CHA) flow
            // natively through `tsl_rules::stats::ability_score` & `CreatureStats::ability_modifier`.
            let base = stats.abilities[gff_ability_index(*a)] as i32;
            let score = tsl_rules::stats::ability_score(v, o, *a).map(i32::from).unwrap_or(base);
            let has_dynamic = (*a == Ability::Cha && tsl_rules::CreatureStats::balance_charisma_bonus(v, o) != 0)
                || tsl_rules::CreatureStats::undivided_prestige_ability_bonus(v, o, *a) != 0;
            let modifier = if has_dynamic {
                i32::from(tsl_rules::CreatureStats::ability_modifier(v, o, *a))
            } else {
                i32::from(rules.ability_modifiers[i])
            };
            out.abilities[i] = (score, modifier, base);
        }
        out.dex_mod = (tsl_rules::stats::dex_mod(v, o, true).map_or(0, |m| m as i8 as i32), tsl_rules::stats::dex_mod(v, o, false).map_or(0, |m| m as i8 as i32));
        out.saves = [
            tsl_rules::stats::fort_save(v, o, false).unwrap_or(0),
            tsl_rules::stats::reflex_save(v, o, false).unwrap_or(0),
            tsl_rules::stats::will_save(v, o, false).unwrap_or(0),
        ];
        out.save_bases = [
            tsl_rules::stats::fort_save(v, o, true).unwrap_or(0),
            tsl_rules::stats::reflex_save(v, o, true).unwrap_or(0),
            tsl_rules::stats::will_save(v, o, true).unwrap_or(0),
        ];
        out.defense = tsl_rules::creature::armor_class(v, o).map_or(0, i32::from);
        let max_hp = tsl_rules::creature::max_hit_points(v, o, true).map_or(c.object.max_hp as i32, i32::from);
        out.vitality = (c.object.current_hit_points() as i32, max_hp);
        if tsl_rules::creature::has_jedi_class(v, o) {
            let max = tsl_rules::creature::max_force_points(v, o).map_or(stats.force_points as i32, i32::from);
            let current = (rules.current_force_points as i32 + rules.force_points_bonus as i16 as i32).max(0);
            out.force = Some((if max < 1 { 0 } else { current }, max));
        }
        out.needed = tsl_rules::stats::experience_needed(v, o).ok().filter(|&n| n != u32::MAX);
        out.can_level_up = tsl_rules::creature::can_level_up(v, o).unwrap_or(false);
        out
    })?;
    Some(Sheet { experience: stats.experience, good_evil: stats.good_evil as i32, classes, race: stats.race, ..computed })
}

/// The levels in the automatic level up box: the player's level (GetLevel(0)) and the
/// first level above it whose experience entry the character's experience
/// has not reached, the count a byte as the engine keeps it. None when the rules cannot answer.
pub fn auto_level_box(r: &mut Runner, id: u32) -> Option<(u8, u8)> {
    let experience = creature(r, id)?.stats.experience;
    let o = ObjectId(id);
    tsl_sim::combat::with_creature_view(r, id, |v| {
        let level = tsl_rules::stats::level(v, o, false).ok()?;
        use tsl_rules::Tables as _;
        let table = |l: u8| v.experience_for_level(l).ok();
        auto_levels(level, experience, &table)
    })?
}

/// loop: from `level + 1` while the table's entry is at or below the experience, one level on (the
/// index a byte, which wraps; a table that has no entry ends it).
pub fn auto_levels(level: u8, experience: u32, table: &dyn Fn(u8) -> Option<u32>) -> Option<(u8, u8)> {
    let mut next = level.wrapping_add(1);
    for _ in 0..=u8::MAX {
        if table(next)? > experience {
            return Some((level, next));
        }
        next = next.wrapping_add(1);
    }
    None
}

/// A skill as the abilities screen shows it: the rank, what the rest adds and the total
/// (GetSkillRank base only, and not).
pub fn skill_ranks(r: &mut Runner, id: u32, skills: u8) -> Vec<(i32, i32)> {
    let o = ObjectId(id);
    tsl_sim::combat::with_creature_view(r, id, |v| {
        (0..skills)
            .map(|s| {
                let base = tsl_rules::stats::skill_rank(v, o, s, None, true).map_or(0, |x| x as i8 as i32);
                let total = tsl_rules::stats::skill_rank(v, o, s, None, false).map_or(base, |x| x as i8 as i32);
                (base, total)
            })
            .collect()
    })
    .unwrap_or_default()
}

/// The attack bonus with the weapon in a hand (GetMeleeAttackBonus or GetRangedAttackBonus,
/// as UpdateInventory asks them: `GetMeleeAttackBonus(off hand, 1, 0, swapped)`, `swapped` set for a
/// two-handed weapon: the right hand's weapon is read for the off hand's numbers).
pub fn attack_bonus_swapped(r: &mut Runner, id: u32, offhand: bool, ranged: bool, swapped: bool) -> Option<i32> {
    let o = ObjectId(id);
    tsl_sim::combat::with_creature_view(r, id, |v| {
        if ranged { tsl_rules::combat::ranged_attack_bonus(v, o, offhand, true).ok() } else { tsl_rules::combat::melee_attack_bonus(v, o, offhand, true, false, swapped).ok() }
    })
    .flatten()
}

/// GetArmorClass.
pub fn defense(r: &mut Runner, id: u32) -> Option<i32> {
    tsl_sim::combat::with_creature_view(r, id, |v| tsl_rules::creature::armor_class(v, ObjectId(id)).ok().map(i32::from)).flatten()
}

/// the equipment screen's LBL_DEF (tsl-world's `Stats::armor_class_with(true,..)`, the standalone flow): the
/// armour class the server sends plus, for a creature that knows power 0xb3 in a class slot and
/// wears no body item (inventory slot 2), or one whose base item's BaseAC is 0, the WIS modifier when positive.
pub fn defense_shown(r: &mut Runner, id: u32) -> Option<i32> {
    let (ac, wis) = tsl_sim::combat::with_creature_view(r, id, |v| {
        let o = ObjectId(id);
        let ac = tsl_rules::creature::armor_class(v, o).ok().map(i32::from)?;
        let wis = tsl_rules::stats::ability_score(v, o, Ability::Wis).map(i32::from).unwrap_or(10);
        Some((ac, wis))
    })
    .flatten()?;
    let c = creature(r, id)?;
    let rules = &c.stats.rules;
    let knows = (0..rules.class_count.min(rules.classes.len() as u8)).any(|i| rules.classes[i as usize].known[0].contains(&WIS_AC_POWER));
    let counts = match c.equipment.iter().find(|(bit, _)| *bit == 0x2) {
        None => true,
        Some((_, body)) => base_int(r, body.base_item, "baseac") as u8 == 0,
    };
    let bonus = tsl_world::chargen::modifier(wis.clamp(0, 255) as u8) as i32;
    Some(if knows && counts && bonus > 0 { ac + bonus } else { ac })
}

/// The Force power whose WIS bonus adds without armour.
const WIS_AC_POWER: i32 = 0xb3;

/// A creature's portrait texture: its Portrait, else "po_" + portraits.2da's BaseResRef for its
/// PortraitId (SetPortraitId's name).
pub fn portrait(r: &Runner, id: u32) -> String {
    let Some(c) = creature(r, id) else { return String::new() };
    portrait_of(r, c)
}

/// `portrait` of a creature in hand.
pub fn portrait_of(r: &Runner, c: &tsl_world::Creature) -> String {
    let o = &c.object;
    let mut portrait = String::from_utf8_lossy(&o.portrait[..o.portrait.iter().position(|&b| b == 0).unwrap_or(16)]).into_owned();
    if portrait.is_empty() && o.portrait_id < 0xfffe {
        let (base, _) = string_or(&r.server.rules, Table::Portraits, o.portrait_id as i32, "BaseResRef", b"");
        let base = String::from_utf8_lossy(&base).to_ascii_lowercase();
        portrait = if base.starts_with("po_") { base } else { format!("po_{base}") };
    }
    portrait
}

/// the party selection's portrait: by the creature's GoodEvil
/// portraits.2da's BaseResRefVVVE below 11, BaseResRefVVE below 21, BaseResRefVE below 31
/// BaseResRefE up to 40 for its PortraitId; GetPortrait when the cell isn't there
/// for 41 and up, or without the table.
pub fn alignment_portrait(r: &Runner, c: &tsl_world::Creature) -> String {
    // Undivided (Balanced Purple) characters remain physically uncorrupted across Character/Level-Up/Party portraits.
    if tsl_sim::undivided::undivided_tier(&r.server, c.object.id.0) >= 1 {
        return portrait_of(r, c);
    }
    let good_evil = c.stats.good_evil as i16 as i32;
    let column = match good_evil {
        ..11 => "BaseResRefVVVE",
        11..21 => "BaseResRefVVE",
        21..31 => "BaseResRefVE",
        31..=40 => "BaseResRefE",
        _ => return portrait_of(r, c),
    };
    let (cell, found) = string_or(&r.server.rules, Table::Portraits, c.object.portrait_id as i16 as i32, column, b"");
    if !found || cell.is_empty() {
        return portrait_of(r, c);
    }
    String::from_utf8_lossy(&cell).to_ascii_lowercase()
}

/// CSWSCreatureStats::GetLevel(0): the levels of the creature's classes added up.
pub fn level(c: &tsl_world::Creature) -> i32 {
    let rules = &c.stats.rules;
    (0..rules.class_count.min(rules.classes.len() as u8)).map(|i| rules.classes[i as usize].level as i32).sum()
}

/// CSWSCreatureStats::GetClassString(n): classes.2da's Name for the creature's n-th class
/// (empty past its classes).
pub fn class_name(host: &ResHost, tables: &mut Tables, c: &tsl_world::Creature, n: usize) -> Vec<u8> {
    let rules = &c.stats.rules;
    if n >= rules.class_count as usize || n >= rules.classes.len() {
        return Vec::new();
    }
    match tables.int(host, "classes", rules.classes[n].class as i32, "name") {
        Some(s) if s >= 0 => host.talk(s as u32),
        _ => Vec::new(),
    }
}

/// Returns the Exile-only Section 7.4 Undivided Echo Prestige display label (`Echo Duelist`,
/// `Echo Historian`, `Echo Manipulator`) when `c` is the PC Exile and `archetype` (`PR_UND_PRESTIGE`
/// `2..=4`) matches class slot `n`'s underlying class ID (`0x0b`/`0x0d`/`0x0c`).
/// Returns `None` for companions, base class slots, Classic prestige (`1`), or mismatched slots.
pub fn undivided_prestige_class_label(
    c: &tsl_world::Creature,
    n: usize,
    archetype: Option<tsl_rules::levelup::UndividedPrestigeArchetype>,
) -> Option<&'static str> {
    if c.player_created == 0 && c.stats.is_pc == 0 {
        return None;
    }
    let rules = &c.stats.rules;
    if n >= rules.class_count as usize || n >= rules.classes.len() {
        return None;
    }
    let class = rules.classes[n].class;
    archetype
        .filter(|a| a.underlying_class_id() == Some(class))
        .map(|a| a.label())
}

/// Like [`class_name`], resolving the Exile's active Section 7.4 Undivided Echo Prestige label
/// (`Echo Duelist`, `Echo Historian`, `Echo Manipulator`) for Character Screen / In-Game Menu
/// class labels while preserving 100% vanilla names for companions and Classic prestige classes.
pub fn class_name_for_runner(
    host: &ResHost,
    tables: &mut Tables,
    runner: &Runner,
    c: &tsl_world::Creature,
    n: usize,
) -> Vec<u8> {
    let is_exile = tsl_sim::undivided::exile_id(&runner.server) == Some(c.object.id.0);
    if is_exile
        && let Some(label) = undivided_prestige_class_label(
            c,
            n,
            tsl_sim::undivided_prestige::active_undivided_prestige(&runner.server),
        )
    {
        return label.as_bytes().to_vec();
    }
    class_name(host, tables, c, n)
}

/// CSWSCreatureStats::GetFullName: the first name, then the last after a space when it has one.
pub fn full_name(host: &ResHost, c: &tsl_world::Creature) -> Vec<u8> {
    let mut name = loc_text(host, &c.stats.first_name);
    let last = loc_text(host, &c.stats.last_name);
    if !last.is_empty() {
        name.push(b' ');
        name.extend_from_slice(&last);
    }
    name
}

/// The party table's NPC entries, from the
/// simulation's table (the save's PARTYTABLE as the scripts left it).
pub fn npc_flags(r: &Runner, npc: i32) -> (bool, bool) {
    r.server.party.table.as_ref().and_then(|t| t.npcs.get(npc as usize)).map_or((false, false), |a| (a.available, a.selectable))
}

/// Whether the NPC is in the party.
pub fn npc_member(r: &Runner, npc: i32) -> bool {
    r.server.party.table.as_ref().is_some_and(|t| t.members.iter().any(|m| m.npc == npc as i64))
}

/// The creature the party selection shows for an NPC: the one the party table has made
/// (CSWPartyTable::GetNPCObject(npc, 0, 1): a member's, or one spawned and left), else the one
/// GetNPCObject(npc, 1, 1) would make: the creature the game wrote when the player switched
/// away from it, else the save's availnpcN.utc, read here without adding it to the area (the
/// game makes it and deletes it again when the screen closes, virtual method).
pub fn npc_creature(r: &Runner, npc: i32) -> Option<tsl_world::Creature> {
    let p = &r.server.party;
    if let Some(id) = p.creature_of_npc(npc).or_else(|| p.npc_objects.get(&npc).copied())
        && let Some(c) = creature(r, id)
    {
        return Some(c.clone());
    }
    if let Some((c, _)) = p.npc_saved.get(&npc) {
        return Some(c.clone());
    }
    let dir = r.server.save_dir.as_ref()?;
    let save = tsl_formats::save::Save::open(dir).ok()?;
    let game = save.game.as_ref()?;
    let entry = game.archive.find(&format!("availnpc{npc}"), tsl_formats::ResType(2027))?;
    let bytes = game.archive.read(entry).ok()?;
    let file = tsl_world::gff::File::new(&bytes)?;
    let mut ids = r.server.ids;
    let (c, _) = tsl_world::git::load_saved_creature(&file, 0, &mut ids, &r.server.resman, &tsl_world::loc::NoTalk, &r.server.rules);
    Some(c)
}

/// tsl-sim's server for a saved game with its load run, as `--play --scripts` starts it
/// (playsim.rs), for the screens alone (`--gui equip --save DIR`).
pub fn runner_for_save(game: &std::path::Path, save: &std::path::Path) -> Result<Runner, String> {
    let server = tsl_sim::server::Server::load_save(game, save)?;
    let defs = tsl_sim::script::definitions(game)?;
    let mut runner = Runner::new(server, defs);
    let mut lenient = tsl_sim::script::Lenient::new(&runner.scripts.defs);
    tsl_sim::load::run_load(&mut runner, 0, &mut lenient);
    Ok(runner)
}

/// The player's names for the talk table's tokens, from the party's first creature.
pub fn player_of(r: &mut Runner) -> Player {
    let pc = r.server.party.creatures.first().copied().unwrap_or(tsl_nwscript::commands::INVALID);
    match tsl_sim::dialogue::creature_names(r, pc) {
        Some((first_name, last_name, female)) => Player { first_name, last_name, female, ..Player::default() },
        None => Player::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// loop: from level + 1, one level on while the table's entry is at or below the
    /// experience; the level count is a byte and a missing entry ends it.
    #[test]
    fn the_auto_level_box_names_the_first_level_not_reached() {
        // The classic table: level n needs n (n - 1) / 2 x 1000.
        let table = |l: u8| Some(u32::from(l) * (u32::from(l) - 1) / 2 * 1000);
        assert_eq!(auto_levels(5, 12_000, &table), Some((5, 6)));
        // 15000 is level 6's entry itself: not above it, so on to 7 (21000).
        assert_eq!(auto_levels(5, 15_000, &table), Some((5, 7)));
        // 45000 is level 10's own entry: on to 11 (55000).
        assert_eq!(auto_levels(5, 45_000, &table), Some((5, 11)));
        assert_eq!(auto_levels(5, 44_999, &table), Some((5, 10)));
        // A table with no entry past 8 ends the walk.
        let short = |l: u8| (l <= 8).then(|| u32::from(l) * 1000);
        assert_eq!(auto_levels(5, 100_000, &short), None);
        // The byte wraps: 255 + 1 is 0, whose entry the table gives as 0.
        let wrap = |l: u8| Some(if l == 0 { 0 } else { u32::MAX });
        assert_eq!(auto_levels(255, 10, &wrap), Some((255, 1)));
    }

    #[test]
    fn gff_ability_indices_match_creature_stats_order() {
        let gff_names = tsl_world::creature::ABILITIES;
        assert_eq!(gff_names[gff_ability_index(Ability::Str)], "Str");
        assert_eq!(gff_names[gff_ability_index(Ability::Dex)], "Dex");
        assert_eq!(gff_names[gff_ability_index(Ability::Con)], "Con");
        assert_eq!(gff_names[gff_ability_index(Ability::Int)], "Int");
        assert_eq!(gff_names[gff_ability_index(Ability::Wis)], "Wis");
        assert_eq!(gff_names[gff_ability_index(Ability::Cha)], "Cha");
    }

    #[test]
    fn broken_item_uses_broken_debris_icon_not_nar_shaddaa_flaps() {
        // TSLRCM override/brokenitem.uti sets ModelVariation = 92 (Nar Shaddaa Maneuvering Flaps);
        // normalize Broken Item back to vanilla ip_pltuseitm_010 without breaking Airspeeder42.
        assert_eq!(icon_resref("p_PltUseItm", 0, false, 92, 0, b"brokenitem", 64), "ip_pltuseitm_010");
        assert_eq!(icon_resref("p_PltUseItm", 0, false, 10, 0, b"brokenitem", 64), "ip_pltuseitm_010");
        assert_eq!(icon_resref("p_PltUseItm", 0, false, 92, 0, b"Airspeeder42", 64), "ip_pltuseitm_092");
    }

    #[test]
    fn sheet_reflects_undivided_balance_charisma_buff_only() {
        let mut server = tsl_sim::server::Server::blank_for_test();
        server.rules.rule_tables = Some(tsl_world::tables::RuleTables::load(|_| None));
        let exile_id = 0x8000_0020u32;
        let atton_id = 0x8000_0021u32;

        let mut pc = tsl_world::Creature::new(ObjectId(exile_id));
        pc.object.tag = b"exile".to_vec();
        pc.player_created = 1;
        pc.party_member = 1;
        pc.stats.is_pc = 1;
        pc.stats.race = 6;
        // GFF order: [STR, DEX, INT, WIS, CON, CHA]
        pc.stats.abilities = [12, 14, 12, 14, 12, 11];
        // Rules order: [STR, DEX, CON, INT, WIS, CHA]
        pc.stats.rules.class_count = 0;
        pc.stats.rules.ability_modifiers = [1, 2, 1, 1, 2, 0];
        pc.stats.good_evil = 50;

        let mut atton = tsl_world::Creature::new(ObjectId(atton_id));
        atton.object.tag = b"atton".to_vec();
        atton.party_member = 1;
        atton.stats.race = 6;
        atton.stats.abilities = [12, 14, 12, 10, 12, 11];
        atton.stats.rules.class_count = 0;
        atton.stats.rules.ability_modifiers = [1, 2, 1, 1, 0, 0];
        atton.stats.good_evil = 50;

        let masks = tsl_walkmesh::MaterialMasks { walkable: 0, walk_check: 0, line_of_sight: 0, all: 0 };
        let wm = tsl_walkmesh::Area::new(
            &tsl_formats::lyt::Layout::default(),
            tsl_walkmesh::SurfaceMaterials::from_masks(masks),
            |_| Ok(None),
        )
        .unwrap();
        let mut area = tsl_sim::area::Area::new(tsl_world::Area::new(ObjectId(1)), wm);
        for (id, cr) in [(exile_id, pc), (atton_id, atton)] {
            area.list.push(ObjectId(id));
            area.objects.insert(
                ObjectId(id),
                tsl_sim::area::Thing::Creature(Box::new(tsl_sim::area::Creature {
                    data: cr,
                    pathfind: tsl_walkmesh::Walker::new(id, 0.4, 0.4, 1.8),
                })),
            );
        }
        server.area = Some(area);
        server.party.creatures = vec![exile_id, atton_id];
        server.party.npcs = vec![-1, 0];

        let mut runner = Runner::new(
            server,
            tsl_nwscript::nss::Definitions {
                functions: Vec::new(),
                constants: Vec::new(),
                engine_types: Vec::new(),
            },
        );

        let base_sheet = sheet(&mut runner, exile_id).expect("base sheet");
        assert_eq!(base_sheet.abilities[5], (11, 0, 11));

        // Early-game low alignment total (< 50): strictly ZERO free early balance buffs!
        tsl_sim::undivided::set_global(&mut runner.server, "G_PC_Light_Total", 3);
        tsl_sim::undivided::set_global(&mut runner.server, "G_PC_Dark_Total", 3);
        let s_early = sheet(&mut runner, exile_id).expect("early sheet");
        assert_eq!(s_early.abilities[5], (11, 0, 11), "early < 50 alignment total grants 0 CHA");

        // Earned >= 50 cumulative shifts: proximity scales cleanly (+1 outer 41 -> +2 mid 44 -> +3 center 50)!
        tsl_sim::undivided::set_global(&mut runner.server, "G_PC_Light_Total", 25);
        tsl_sim::undivided::set_global(&mut runner.server, "G_PC_Dark_Total", 25);
        if let Some(tsl_sim::area::Thing::Creature(c)) =
            runner.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(exile_id))
        {
            c.data.stats.good_evil = 41;
        }
        let s1 = sheet(&mut runner, exile_id).expect("outer tight equilibrium sheet");
        assert_eq!(s1.abilities[5], (12, 1, 11));
        assert_eq!(s1.abilities[..5], base_sheet.abilities[..5], "only CHA changes");
        assert_eq!(s1.saves, base_sheet.saves, "zero save bonuses");
        assert_eq!(s1.defense, base_sheet.defense, "zero defense bonuses");
        assert_eq!(s1.vitality, base_sheet.vitality);
        assert_eq!(s1.force, base_sheet.force);

        if let Some(tsl_sim::area::Thing::Creature(c)) =
            runner.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(exile_id))
        {
            c.data.stats.good_evil = 44;
        }
        let s_mid = sheet(&mut runner, exile_id).expect("mid tight equilibrium sheet");
        assert_eq!(s_mid.abilities[5], (13, 1, 11), "mid tight band grants +2 CHA");

        // Tight center (50) with earned >= 50 shifts: Undivided Mastery (+3 CHA cap): CHA 11 -> 14 (+2 mod).
        if let Some(tsl_sim::area::Thing::Creature(c)) =
            runner.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(exile_id))
        {
            c.data.stats.good_evil = 50;
        }
        tsl_sim::undivided::set_global(&mut runner.server, tsl_sim::phase_a::GLOBAL_UNDIVIDED_PTS, 3);
        let s2 = sheet(&mut runner, exile_id).expect("mastery sheet");
        assert_eq!(s2.abilities[5], (14, 2, 11));
        assert_eq!(s2.abilities[..5], base_sheet.abilities[..5]);
        assert_eq!(s2.saves, base_sheet.saves);
        assert_eq!(s2.defense, base_sheet.defense);

        // Atton's sheet stays unbuffed.
        let sa = sheet(&mut runner, atton_id).expect("atton sheet");
        assert_eq!(sa.abilities[5], (11, 0, 11));
    }

    #[test]
    fn sheet_and_class_labels_reflect_undivided_prestige_mastery_and_echo_names_for_exile_only() {
        use tsl_rules::levelup::UndividedPrestigeArchetype;

        let mut server = tsl_sim::server::Server::blank_for_test();
        let exile_id = 0x8000_0021u32;
        let visas_id = 0x8000_0022u32;

        let mut pc = tsl_world::Creature::new(ObjectId(exile_id));
        pc.stats.is_pc = 1;
        pc.player_created = 1;
        pc.party_member = 1;
        pc.stats.race = 6;
        // GFF order: [STR, DEX, INT, WIS, CON, CHA]
        pc.stats.abilities = [12, 12, 14, 14, 12, 12];
        // Rules order: [STR, DEX, CON, INT, WIS, CHA]
        pc.stats.rules.ability_modifiers = [1, 1, 1, 2, 2, 1];
        pc.stats.rules.class_count = 2;
        pc.stats.rules.classes[0].class = 4; // Jedi Consular
        pc.stats.rules.classes[0].level = 15;
        pc.stats.rules.classes[1].class = 0x0b; // Echo Duelist chassis
        pc.stats.rules.classes[1].level = 1;
        pc.stats.good_evil = 50;

        let mut visas = tsl_world::Creature::new(ObjectId(visas_id));
        visas.object.tag = b"visasmarr".to_vec();
        visas.player_created = 0;
        visas.stats.is_pc = 0;
        visas.party_member = 1;
        visas.stats.race = 6;
        visas.stats.abilities = [12, 12, 14, 14, 12, 12];
        visas.stats.rules.ability_modifiers = [1, 1, 1, 2, 2, 1];
        visas.stats.rules.class_count = 2;
        visas.stats.rules.classes[0].class = 5;
        visas.stats.rules.classes[0].level = 15;
        visas.stats.rules.classes[1].class = 0x0b;
        visas.stats.rules.classes[1].level = 1;
        visas.stats.good_evil = 50;

        let masks = tsl_walkmesh::MaterialMasks { walkable: 0, walk_check: 0, line_of_sight: 0, all: 0 };
        let wm = tsl_walkmesh::Area::new(
            &tsl_formats::lyt::Layout::default(),
            tsl_walkmesh::SurfaceMaterials::from_masks(masks),
            |_| Ok(None),
        )
        .unwrap();
        let mut area = tsl_sim::area::Area::new(tsl_world::Area::new(ObjectId(1)), wm);
        for (id, cr) in [(exile_id, pc.clone()), (visas_id, visas.clone())] {
            area.list.push(ObjectId(id));
            area.objects.insert(
                ObjectId(id),
                tsl_sim::area::Thing::Creature(Box::new(tsl_sim::area::Creature {
                    data: cr,
                    pathfind: tsl_walkmesh::Walker::new(id, 0.4, 0.4, 1.8),
                })),
            );
        }
        server.area = Some(area);
        server.party.creatures = vec![exile_id, visas_id];
        server.party.npcs = vec![-1, 7];

        // 1. Class label resolution: Echo names only for Exile's matching prestige slot; never base slot, Classic, or Visas.
        assert_eq!(undivided_prestige_class_label(&pc, 0, Some(UndividedPrestigeArchetype::EchoDuelist)), None);
        assert_eq!(
            undivided_prestige_class_label(&pc, 1, Some(UndividedPrestigeArchetype::EchoDuelist)),
            Some("Echo Duelist")
        );
        assert_eq!(
            undivided_prestige_class_label(&pc, 1, Some(UndividedPrestigeArchetype::ClassicViaUndivided)),
            None
        );
        assert_eq!(
            undivided_prestige_class_label(&visas, 1, Some(UndividedPrestigeArchetype::EchoDuelist)),
            None,
            "companions must NEVER receive Exile Undivided Echo class labels"
        );
        let mut pc_eh = pc.clone();
        pc_eh.stats.rules.classes[1].class = 0x0d;
        assert_eq!(
            undivided_prestige_class_label(&pc_eh, 1, Some(UndividedPrestigeArchetype::EchoHistorian)),
            Some("Echo Historian")
        );
        let mut pc_em = pc.clone();
        pc_em.stats.rules.classes[1].class = 0x0c;
        assert_eq!(
            undivided_prestige_class_label(&pc_em, 1, Some(UndividedPrestigeArchetype::EchoManipulator)),
            Some("Echo Manipulator")
        );

        // 2. Character Sheet +6 Mastery parity (Earned >= 50 cumulative shifts -> Base +3 CHA + Prestige +3 INT/+3 WIS/+3 CHA, zero Base double-count).
        tsl_sim::undivided::set_global(&mut server, "G_PC_Light_Total", 15);
        tsl_sim::undivided::set_global(&mut server, "G_PC_Dark_Total", 15);
        tsl_sim::undivided::set_global(&mut server, tsl_sim::phase_a::GLOBAL_UNDIVIDED_PTS, 3); // Earned Tier 2 Mastery (15+15+24 = 54 >= 50)
        tsl_sim::undivided::set_global(
            &mut server,
            tsl_sim::undivided_prestige::GLOBAL_UND_PRESTIGE,
            UndividedPrestigeArchetype::EchoDuelist.as_global(),
        );
        let mut runner = Runner::new(
            server,
            tsl_nwscript::nss::Definitions { functions: Vec::new(), constants: Vec::new(), engine_types: Vec::new() },
        );

        let s_ed = sheet(&mut runner, exile_id).expect("echo duelist sheet");
        assert_eq!(s_ed.abilities[3], (17, 3, 14), "Echo Duelist Prestige +3 INT (14 -> 17, +3 mod)");
        assert_eq!(s_ed.abilities[4], (14, 2, 14), "Echo Duelist WIS untouched");
        assert_eq!(s_ed.abilities[5], (15, 2, 12), "Echo Duelist Base +3 CHA only (zero double-count)");

        // Switch Exile to Echo Historian (0x0d): +3 CHA Base + +3 WIS Prestige = +6 total.
        if let Some(tsl_sim::area::Thing::Creature(cr)) = runner.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(exile_id)) {
            cr.data.stats.rules.classes[1].class = 0x0d;
        }
        tsl_sim::undivided::set_global(
            &mut runner.server,
            tsl_sim::undivided_prestige::GLOBAL_UND_PRESTIGE,
            UndividedPrestigeArchetype::EchoHistorian.as_global(),
        );
        let s_eh = sheet(&mut runner, exile_id).expect("echo historian sheet");
        assert_eq!(s_eh.abilities[3], (14, 2, 14), "Echo Historian INT untouched");
        assert_eq!(s_eh.abilities[4], (17, 3, 14), "Echo Historian Prestige +3 WIS (14 -> 17, +3 mod)");
        assert_eq!(s_eh.abilities[5], (15, 2, 12), "Echo Historian Base +3 CHA only");

        // Switch Exile to Echo Manipulator (0x0c): +3 CHA Base + +3 CHA Prestige = +6 CHA total.
        if let Some(tsl_sim::area::Thing::Creature(cr)) = runner.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(exile_id)) {
            cr.data.stats.rules.classes[1].class = 0x0c;
        }
        tsl_sim::undivided::set_global(
            &mut runner.server,
            tsl_sim::undivided_prestige::GLOBAL_UND_PRESTIGE,
            UndividedPrestigeArchetype::EchoManipulator.as_global(),
        );
        let s_em = sheet(&mut runner, exile_id).expect("echo manipulator sheet");
        assert_eq!(s_em.abilities[3], (14, 2, 14));
        assert_eq!(s_em.abilities[4], (14, 2, 14));
        assert_eq!(s_em.abilities[5], (18, 4, 12), "Echo Manipulator Base +3 CHA + Prestige +3 CHA = +6 CHA (12 -> 18, +4 mod)");

        // Companion Visas Marr NEVER gets Exile's Base or Prestige Mastery stat bonuses.
        let s_vis = sheet(&mut runner, visas_id).expect("visas sheet");
        assert_eq!(s_vis.abilities[3], (14, 2, 14));
        assert_eq!(s_vis.abilities[4], (14, 2, 14));
        assert_eq!(s_vis.abilities[5], (12, 1, 12));

        // Mid tight equilibrium (44): Base scales to +2 CHA (0 Prestige) and LBL_FORCEMASTERY matches 1:1!
        if let Some(tsl_sim::area::Thing::Creature(cr)) = runner.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(exile_id)) {
            cr.data.stats.good_evil = 44;
        }
        let s_mid = sheet(&mut runner, exile_id).expect("mid equilibrium sheet");
        assert_eq!(s_mid.abilities[5], (14, 2, 12), "inner band 44 grants honest Base +2 CHA only (0 Prestige)");
        assert_eq!(
            tsl_sim::undivided_prestige::balance_and_prestige_mastery_label(&runner.server, exile_id, 44),
            Some("UNDIVIDED EQUILIBRIUM (+2 CHA)")
        );

        // Instant deactivation when Exile alignment drifts outside the tight 40..=60 balance window (e.g. 38, 70 -> 0 CHA, None label!).
        for out_ge in [38u16, 70] {
            if let Some(tsl_sim::area::Thing::Creature(cr)) = runner.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(exile_id)) {
                cr.data.stats.good_evil = out_ge;
            }
            let s_drift = sheet(&mut runner, exile_id).expect("drifted sheet");
            assert_eq!(s_drift.abilities[5], (12, 1, 12), "leaving tight 40..=60 drops Prestige +3 and Base +3 to +0 CHA instantly");
            assert_eq!(
                tsl_sim::undivided_prestige::balance_and_prestige_mastery_label(&runner.server, exile_id, out_ge),
                None
            );
        }
    }
}
