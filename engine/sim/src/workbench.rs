//! The workbench's server side: what ShowUpgradeScreen and ShowChemicalUpgradeScreen ask the client
//! for, the items the upgrade screens list and take aside, and the upgrade session that installs
//! and removes upgrades on an item (CSWGuiUpgradeSelection, CSWGuiUpgradeItemSelect and
//! CSWGuiUpgrade as the single-player client drives the server's items; "Workbench
//! and upgrade screens"). The screens (render/src/gui_upgrade.rs) hold no item data of their own.
//!
//! The rules are tsl-items' `upgrade.rs`; this file is the part that touches the simulation's
//! items: the repository (`CItemRepository`, through [`SimItems`]), the equipment
//! (UnequipItem/EquipItem, tsl-items `equip.rs`), a stack's split and the templates upgrade items
//! are made from.

use tsl_items::upgrade::{self, SLOTS};
use tsl_items::{INVALID, World};
use tsl_nwscript::vm::Value;
use tsl_world::Item;
use tsl_world::properties::ItemProperty;
use tsl_world::rules::Table;

use crate::host::find_item;
use crate::items::SimItems;
use crate::script::Runner;

/// ShowUpgradeScreen(oItem, oCharacter, nDisableItemCreation, nDisableUpgrade, sOverride2DA) as the
/// client is told, until a viewer takes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpgradeOpen {
    pub item: u32,
    pub character: u32,
    /// : the item creation button is hidden.
    pub no_creation: bool,
    /// : the upgrade list is skipped, the creation bench opens at once.
    pub no_upgrade: bool,
    pub background: String,
}

/// The screens the scripts have asked for since the last call.
pub fn take_upgrade_opens(r: &mut Runner) -> Vec<UpgradeOpen> {
    std::mem::take(&mut r.server.client_upgrades)
}

/// ShowChemicalUpgradeScreen(oCharacter): the lab station's characters, until taken.
pub fn take_chemical_opens(r: &mut Runner) -> Vec<u32> {
    std::mem::take(&mut r.server.client_chemicals)
}

/// ShowUpgradeScreen's server half ( pops the item, the character, the two flags and the
/// string, in that order): the arguments, as the client gets them.
pub fn show_upgrade_screen(r: &mut Runner, a: &[Value]) {
    let object = |i: usize| match a.get(i) {
        Some(Value::Object(o)) => *o,
        _ => INVALID,
    };
    let int = |i: usize| match a.get(i) {
        Some(Value::Int(v)) => *v,
        _ => 0,
    };
    let background = match a.get(4) {
        Some(Value::String(s)) => s.clone(),
        _ => String::new(),
    };
    r.server.client_upgrades.push(UpgradeOpen { item: object(0), character: object(1), no_creation: int(2) != 0, no_upgrade: int(3) != 0, background });
}

/// ShowChemicalUpgradeScreen(oCharacter).
pub fn show_chemical_screen(r: &mut Runner, a: &[Value]) {
    let who = match a.first() {
        Some(Value::Object(o)) => *o,
        _ => INVALID,
    };
    r.server.client_chemicals.push(who);
}

/// The ItemType of an item.
pub fn item_type(r: &Runner, item: &Item) -> u8 {
    tsl_world::rules::int_value(&r.server.rules, Table::BaseItems, item.base_item as i32, "itemtype").unwrap_or(0) as u8
}

/// on an item: its upgrade category (0 for none). the engine answers 0 at once for an item
/// whose UpgradeLevel is not above zero (`cmp, 0; jle`), whatever its type.
pub fn category_of(r: &Runner, item: &Item) -> u8 {
    if item.upgrade_level == 0 || item.upgrade_level > i32::MAX as u32 {
        return 0;
    }
    upgrade::category(item_type(r, item))
}

/// The slots the upgrade lists skip when they walk a creature's equipment (
/// ): bits 0-19 but the creature's own weapons and hide.
pub fn listed_slots() -> impl Iterator<Item = u32> {
    (0..20u32).map(|b| 1u32 << b).filter(|m| !matches!(m, 0x4000 | 0x8000 | 0x1_0000 | 0x2_0000))
}

/// An item as an upgrade list shows it: the worn one's creature and slot ( third and
/// fifth arguments; `holder` INVALID and slot 0 for a loose one).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Listed {
    pub item: u32,
    pub holder: u32,
    pub slot: u32,
}

impl Listed {
    pub fn worn(&self) -> bool {
        self.holder != INVALID
    }
}

/// The items of the upgrade lists, in the game's order: each creature's equipment by slot bit, then
/// the party's repository. `tab` 0 lists every category, else the one ( with the tab
/// button's category; with the category an item select list wants).
pub fn listed(r: &Runner, creatures: &[u32], tab: u8) -> Vec<Listed> {
    let mut out = Vec::new();
    let keep = |r: &Runner, i: &Item| {
        let c = category_of(r, i);
        c != 0 && (tab == 0 || tab == c)
    };
    for &id in creatures {
        let Some(c) = r.creature_of(id) else { continue };
        for slot in listed_slots() {
            if let Some((_, it)) = c.data.equipment.iter().find(|(m, _)| *m == slot)
                && keep(r, it)
            {
                out.push(Listed { item: it.object.id.0, holder: id, slot });
            }
        }
    }
    for it in &r.server.party.items {
        if keep(r, it) {
            out.push(Listed { item: it.object.id.0, holder: INVALID, slot: 0 });
        }
    }
    out
}

/// What an item taken aside was wearing: `dual` another
/// weapon shares the hands, `left` the item was the left hand's, `second` the second weapon set.
#[derive(Clone, Debug, Default)]
pub struct Wear {
    pub holder: u32,
    pub slot: u32,
    pub dual: bool,
    pub left: bool,
    pub second: bool,
    pub partner: Option<Item>,
}

/// An item taken aside for the upgrade screen: out of the
/// party's repository (a stack gives one: SplitItem), or off its wearer (UnequipItem; a pair of
/// weapons both come off).
#[derive(Clone, Debug)]
pub struct Aside {
    pub item: Item,
    pub wear: Option<Wear>,
}

/// ItemSelect::virtual method's item handling for a listed item. None where the item is not there.
pub fn take_aside(r: &mut Runner, l: Listed) -> Option<Aside> {
    let mut w = SimItems::new(r);
    w.pin_possessor(l.item);
    if !l.worn() {
        return Some(Aside { item: w.release_party_item(l.item)?, wear: None });
    }
    w.pin_creature(l.holder);
    let held = |w: &SimItems, mask: u32| tsl_items::equip::item_in_slot(w, l.holder, mask).ok().flatten();
    let mut wear = Wear { holder: l.holder, slot: l.slot, ..Wear::default() };
    let mut partner = None;
    let mut unequip = vec![l.item];
    if matches!(l.slot, 0x10 | 0x20 | 0x4_0000 | 0x8_0000) {
        let (main, off, second) = if matches!(l.slot, 0x10 | 0x20) { (0x10, 0x20, false) } else { (0x4_0000, 0x8_0000, true) };
        let (right, left) = (held(&w, main), held(&w, off));
        wear.second = second;
        if let Some(left_item) = left {
            if right == Some(l.item) {
                wear.dual = true;
                partner = Some(left_item);
                unequip = vec![left_item, l.item];
            } else if left == Some(l.item) {
                wear.dual = true;
                wear.left = true;
                partner = right;
                unequip = vec![l.item, right?];
            }
        }
    }
    for id in &unequip {
        tsl_items::equip::unequip_item(&mut w, l.holder, *id).ok()?;
    }
    wear.partner = match partner {
        Some(p) => Some(w.release(p)?),
        None => None,
    };
    Some(Aside { item: w.release(l.item)?, wear: Some(wear) })
}

/// item handling: the item goes back where it came from. A loose one is added to the
/// party's repository; a worn one is worn again when CanEquipItem agrees, else it is added; a
/// weapon pair is worn again in the hands the flags say.
pub fn put_back(r: &mut Runner, aside: Aside) {
    let mut w = SimItems::new(r);
    let id = aside.item.object.id.0;
    w.adopt(aside.item);
    let Some(wear) = aside.wear else {
        add_to_party(&mut w, id);
        return;
    };
    w.pin_creature(wear.holder);
    // CanEquipItem reads the server's items, so the item sits in the repository while it is asked
    // (the game's detached item is visible to it) and comes out again to be worn.
    add_to_party(&mut w, id);
    let mut slot = wear.slot;
    let can = matches!(w.can_equip_item(wear.holder, id, &mut slot), Ok(1));
    if can {
        match w.release_party_item(id) {
            Some(item) => w.adopt(item),
            None => return,
        }
    }
    let partner = wear.partner.map(|p| {
        let pid = p.object.id.0;
        w.adopt(p);
        pid
    });
    let equip = |w: &mut SimItems, mask: u32, item: u32| {
        let _ = tsl_items::equip::equip_item(w, wear.holder, mask, item, 1, 0, 0);
    };
    match partner {
        None => {
            if can {
                equip(&mut w, wear.slot, id);
            }
        }
        Some(p) => {
            let (main, off) = if wear.second { (0x4_0000, 0x8_0000) } else { (0x10, 0x20) };
            if wear.left {
                equip(&mut w, main, p);
                if can {
                    equip(&mut w, off, id);
                }
            } else if can {
                equip(&mut w, main, id);
                equip(&mut w, off, p);
            } else {
                equip(&mut w, main, p);
            }
        }
    }
}

pub(crate) fn add_to_party(w: &mut SimItems, id: u32) {
    if let Ok(repo) = w.party_repo() {
        let mut item = Some(id);
        let _ = tsl_items::acquire::add_item(w, repo, &mut item, 0, 0, false);
    }
}

/// One row of upgrade.2da.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpgradeRow {
    pub template: Vec<u8>,
    pub upgrade_type: i32,
}

/// One row of upcrystals.2da: the crystal's item template and the lightsaber template each
/// ItemType (39 double, 40 short, 41 long) is made from with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrystalRow {
    pub template: Vec<u8>,
    pub double: Vec<u8>,
    pub short: Vec<u8>,
    pub long: Vec<u8>,
}

impl CrystalRow {
    /// The model template for an ItemType.
    pub fn model(&self, item_type: u8) -> &[u8] {
        match upgrade::crystal_column(item_type) {
            Some("DoubleMdlVar") => &self.double,
            Some("ShortMdlVar") => &self.short,
            Some(_) => &self.long,
            None => &[],
        }
    }
}

/// The two tables an upgrade session reads.
#[derive(Clone, Debug, Default)]
pub struct UpgradeTables {
    pub upgrades: Vec<UpgradeRow>,
    pub crystals: Vec<CrystalRow>,
}

/// An upgrade a slot of the list offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    /// The item that goes in: INVALID for the "none" entry.
    pub item: u32,
    /// The 2da row, -1 for the none entry and for the item already in the slot.
    pub row: i32,
    /// The upgrade's level is above the item's: shown in red and refused with a message.
    pub disabled: bool,
}

/// CSWGuiUpgrade's state: the working item, what sits in each slot, and
/// the bookkeeping that undoes the session.
pub struct Session {
    pub category: u8,
    pub item_type: u8,
    pub item: Item,
    /// : a copy made at the start; the Back button restores it.
    pub pristine: Item,
    /// : the item in each slot. An item already installed is made from its template.
    pub slots: [Option<Item>; 6],
    /// : the 2da row of what a slot was last filled with.
    pub rows: [i32; 6],
    /// : items the session added to the repository (an upgrade taken out): Back removes them.
    pub returned: Vec<u32>,
    /// : items the session took out of the repository (an upgrade put in): Back adds them again.
    pub taken: Vec<Item>,
    /// A slot's button is bright (alpha 1.0) rather than dim (0.25): virtual method's loop.
    pub available: [bool; 6],
}

fn tag_matches(item: &Item, template: &[u8]) -> bool {
    item.object.tag.eq_ignore_ascii_case(template)
}

/// CItemRepository::FindItemWithTag over the party's repository: the first item whose tag is the
/// template's.
pub fn find_in_party(r: &Runner, template: &[u8]) -> Option<u32> {
    r.server.party.items.iter().find(|i| tag_matches(i, template)).map(|i| i.object.id.0)
}

/// An item made from a template, held by nobody (the benches' recipe entries).
pub fn item_from_template(r: &mut Runner, resref: &[u8]) -> Option<Item> {
    template_item(&mut SimItems::new(r), resref)
}

pub(crate) fn template_item(w: &mut SimItems, resref: &[u8]) -> Option<Item> {
    let id = w.construct_item().ok()?;
    if !w.load_template(id, resref).ok()? {
        w.delete_item(id);
        return None;
    }
    w.release(id)
}

impl Session {
    /// CSWGuiUpgrade::virtual method: the session on an item taken aside. The slots that
    /// hold an upgrade (the item's `upgrade_slots` name a row) get an item made from its template
    /// the lightsaber's crystal is the row whose model template is the saber's tag. None where the
    /// item is of no category, or a lightsaber of no model column.
    pub fn open(r: &mut Runner, item: Item, tables: &UpgradeTables) -> Option<Session> {
        let ty = item_type(r, &item);
        let category = category_of(r, &item);
        if category == 0 || (category == 1 && upgrade::crystal_column(ty).is_none()) {
            return None;
        }
        let mut w = SimItems::new(r);
        let id = item.object.id.0;
        w.adopt(item);
        // CopyItem into a new item: the pristine copy (an object of its own).
        let copy = w.construct_item().ok()?;
        if !w.copy_item(copy, id).ok()? {
            return None;
        }
        let pristine = w.release(copy)?;
        let working = w.release(id)?;
        let mut s = Session { category, item_type: ty, item: working, pristine, slots: Default::default(), rows: [-1; 6], returned: Vec::new(), taken: Vec::new(), available: [false; 6] };
        let n = upgrade::slot_count(category);
        if category == 1 {
            let tag = s.item.object.tag.clone();
            if let Some(c) = tables.crystals.iter().find(|c| !c.model(ty).is_empty() && tag.eq_ignore_ascii_case(c.model(ty))) {
                s.slots[1] = template_item(&mut w, &c.template);
            }
        }
        let mut offered = [false; 6];
        for (row, up) in tables.upgrades.iter().enumerate() {
            let row = row as i32;
            // The first free slot of this row's type.
            let kinds = &SLOTS[category as usize - 1];
            let mut slot = 0;
            while slot < n && (s.slots[slot].is_some() || up.upgrade_type != kinds[slot].upgrade_type) {
                slot += 1;
            }
            if slot >= n {
                continue;
            }
            if s.item.upgrade_slots[slot] == row as u32 {
                s.slots[slot] = template_item(&mut w, &up.template);
                s.rows[slot] = row;
            } else if category == 1 && slot == 0 && s.item.upgrade_slots[2] == row as u32 {
                // The second power cell is filed under slot 2.
                s.slots[2] = template_item(&mut w, &up.template);
                s.rows[2] = row;
            } else if let Some(have) = find_in_party(w.runner, &up.template.to_ascii_lowercase()) {
                let level = find_item(&w.runner.server, have).map_or(0, |i| i.upgrade_level);
                if level <= s.item.upgrade_level {
                    offered[slot] = true;
                    if category == 1 && slot == 0 {
                        offered[2] = true;
                    }
                }
            }
        }
        for (i, bright) in offered.iter().enumerate().take(n) {
            s.available[i] = *bright || s.slots[i].is_some() || (category == 1 && i == 1);
        }
        Some(s)
    }

    /// list for a slot: the "none" entry, the item in the slot, then the party's
    /// upgrades of the slot's type (or, for a lightsaber's crystal slot, the party's crystals other
    /// than the one fitted) that are not the paired slot's or this slot's own.
    pub fn candidates(&self, r: &Runner, slot: usize, tables: &UpgradeTables) -> Vec<Candidate> {
        let mut out = vec![Candidate { item: INVALID, row: -1, disabled: false }];
        if let Some(have) = &self.slots[slot] {
            out.push(Candidate { item: have.object.id.0, row: -1, disabled: false });
        }
        if self.category == 1 && slot == 1 {
            let current = self.slots[1].as_ref().map(|i| i.object.tag.clone());
            out.clear();
            if let Some(have) = &self.slots[1] {
                out.push(Candidate { item: have.object.id.0, row: -1, disabled: false });
            } else {
                // The list begins with the item in the slot (or nothing); the crystals follow.
            }
            for (row, c) in tables.crystals.iter().enumerate() {
                let template = c.template.to_ascii_lowercase();
                if current.as_ref().is_some_and(|t| t.eq_ignore_ascii_case(&template)) {
                    continue;
                }
                if let Some(id) = find_in_party(r, &template) {
                    out.push(Candidate { item: id, row: row as i32, disabled: false });
                }
            }
            return out;
        }
        let Some(want) = upgrade::list_type(self.category, slot) else { return out };
        let pair = upgrade::paired_slot(slot);
        let excluded = |row: i32| (self.slots[pair].is_some() && row == self.rows[pair]) || (self.slots[slot].is_some() && row == self.rows[slot]);
        for (row, up) in tables.upgrades.iter().enumerate() {
            if up.upgrade_type != want || excluded(row as i32) {
                continue;
            }
            let Some(id) = find_in_party(r, &up.template.to_ascii_lowercase()) else { continue };
            let level = find_item(&r.server, id).map_or(0, |i| i.upgrade_level);
            out.push(Candidate { item: id, row: row as i32, disabled: self.category != 1 && self.item.upgrade_level < level });
        }
        out
    }

    /// The row an upgrade item is at in upgrade.2da (the first whose Template is the item's tag).
    fn row_of(tables: &UpgradeTables, tag: &[u8]) -> u32 {
        tables.upgrades.iter().position(|u| u.template.eq_ignore_ascii_case(tag)).unwrap_or(0) as u32
    }

    /// for an entry `cand` chosen for `slot`: the slot's occupant goes back to the
    /// repository (its properties off the item), the chosen item comes out of it (one of a
    /// stack) and goes in (its properties merged, the row stored). A lightsaber's crystal makes a
    /// new item from the saber template that crystal names, with the other slots' properties
    /// merged into it, and the old one is dropped. False for a refused entry (the item already
    /// in the slot, a disabled one, a crystal slot's "none").
    pub fn choose(&mut self, r: &mut Runner, slot: usize, cand: &Candidate, tables: &UpgradeTables) -> bool {
        // The entry of the item already in the slot (row -1, an item) changes nothing.
        if cand.disabled || (cand.row == -1 && cand.item != INVALID) {
            return false;
        }
        let crystal = slot == 1 && self.category == 1;
        if crystal && cand.row == -1 {
            return false;
        }
        let mut w = SimItems::new(r);
        let mut fresh_working = None;
        if crystal {
            let Some(c) = tables.crystals.get(cand.row as usize) else { return false };
            let Some(mut fresh) = template_item(&mut w, c.model(self.item_type)) else { return false };
            fresh.flags |= tsl_items::flags::IDENTIFIED;
            fresh.upgrades = self.item.upgrades;
            for i in 0..6 {
                if i != 1 {
                    if let Some(up) = &self.slots[i] {
                        merge(&mut fresh, up, i as u16);
                    }
                    fresh.upgrade_slots[i] = self.item.upgrade_slots[i];
                }
            }
            fresh.flags = (fresh.flags & !tsl_world::item::flags::STOLEN) | (self.item.flags & tsl_world::item::flags::STOLEN);
            fresh_working = Some(fresh);
        }
        // The occupant goes back into the repository.
        if let Some(old) = self.slots[slot].take() {
            let id = old.object.id.0;
            let known = self.taken.iter().position(|t| t.object.id.0 == id);
            w.adopt(old.clone());
            add_to_party(&mut w, id);
            match known {
                None => self.returned.push(id),
                Some(at) => {
                    self.taken.remove(at);
                }
            }
            if !crystal {
                unmerge(&mut self.item, &old, slot as u16);
                self.item.upgrade_slots[slot] = u32::MAX;
            }
        }
        // The chosen one comes out of it.
        if cand.item != INVALID {
            let Some(picked) = w.release_party_item(cand.item) else { return false };
            let id = picked.object.id.0;
            match self.returned.iter().position(|t| *t == id) {
                None => self.taken.push(picked.clone()),
                Some(at) => {
                    self.returned.remove(at);
                }
            }
            if !crystal {
                self.rows[slot] = cand.row;
                merge(&mut self.item, &picked, slot as u16);
                self.item.upgrade_slots[slot] = Self::row_of(tables, &picked.object.tag);
            }
            self.slots[slot] = Some(picked);
        }
        if let Some(fresh) = fresh_working {
            self.item = fresh;
        }
        true
    }

    /// (the assemble button): the working item is the result; the screen puts it back
    /// with [`put_back`]. The items the session consumed stay consumed.
    pub fn commit(self) -> Item {
        self.item
    }

    /// (Back with changes): what was taken out of the repository is added again, what
    /// was added is taken out (a stack's count less one, else removed); the item is the pristine
    /// copy.
    pub fn cancel(mut self, r: &mut Runner) -> Item {
        let mut w = SimItems::new(r);
        for item in std::mem::take(&mut self.taken) {
            let id = item.object.id.0;
            w.adopt(item);
            add_to_party(&mut w, id);
        }
        for id in std::mem::take(&mut self.returned) {
            let Ok(repo) = w.party_repo() else { continue };
            if w.item_stack(id) < 2 {
                if tsl_items::acquire::remove_from_repository(&mut w, repo, id).unwrap_or(false) {
                    w.delete_item(id);
                }
            } else {
                let stack = w.item_stack(id);
                w.set_item_stack(id, (stack - 1) as u32);
            }
        }
        self.pristine
    }
}

fn mark(p: &mut ItemProperty, v: u16) {
    p.prop_upgrade = v;
}

fn merge(item: &mut Item, up: &Item, slot: u16) {
    upgrade::merge_properties(&mut item.properties[1], &up.properties[1], slot, mark);
    item.property_entries.extend(up.property_entries.iter().copied());
}

fn unmerge(item: &mut Item, up: &Item, slot: u16) {
    upgrade::remove_properties(&mut item.properties[1], up.properties[1].len(), slot, |p| p.prop_upgrade);
    for e in &up.property_entries {
        if let Some(at) = item.property_entries.iter().rposition(|x| x == e) {
            item.property_entries.remove(at);
        }
    }
}

impl SimItems<'_> {
    /// An item out of the party's repository: the whole item for a stack of one (RemoveItem), else
    /// one split off (SplitItem).
    pub fn release_party_item(&mut self, id: u32) -> Option<Item> {
        self.pin_possessor(id);
        let repo = self.party_repo().ok()?;
        let got = if self.item_stack(id) < 2 {
            tsl_items::acquire::remove_from_repository(self, repo, id).ok()?.then_some(id)?
        } else {
            tsl_items::store::split_item(self, id, 1).ok()??
        };
        self.release(got)
    }
}

impl UpgradeTables {
    /// upgrade.2da and upcrystals.2da from the server's resources (the screen reads them each time
    /// it needs them; the cells are the Template, UpgradeType and the three MdlVar columns).
    pub fn load(server: &crate::server::Server) -> UpgradeTables {
        use tsl_world::c2da::C2da;
        use tsl_formats::ResType;
        let read = |name: &str| server.resman.read(name, ResType(2017)).ok().flatten().and_then(|b| C2da::load(&b).ok());
        let mut t = UpgradeTables::default();
        if let Some(u) = read("upgrade") {
            for row in 0..u.rows() {
                t.upgrades.push(UpgradeRow { template: u.string_entry(row, b"Template").0, upgrade_type: u.int_entry(row, b"UpgradeType").0.unwrap_or(0) });
            }
        }
        if let Some(c) = read("upcrystals") {
            for row in 0..c.rows() {
                let s = |col: &[u8]| c.string_entry(row, col).0;
                t.crystals.push(CrystalRow { template: s(b"Template"), double: s(b"DoubleMdlVar"), short: s(b"ShortMdlVar"), long: s(b"LongMdlVar") });
            }
        }
        t
    }
}

/// An item by id among the party's equipment and repository: a copy, for the lists' names and texts.
pub fn find_listed(r: &Runner, id: u32) -> Option<Item> {
    for &c in &r.server.party.creatures {
        if let Some(cr) = r.creature_of(c)
            && let Some((_, it)) = cr.data.equipment.iter().find(|(_, i)| i.object.id.0 == id)
        {
            return Some(it.clone());
        }
    }
    r.server.party.items.iter().find(|i| i.object.id.0 == id).cloned()
}

/// The list entry for an item the script named (ShowUpgradeScreen's oItem): worn by one of
/// `creatures`, or in the repository; None for an item the lists do not hold.
pub fn listed_item(r: &Runner, creatures: &[u32], id: u32) -> Option<Listed> {
    listed(r, creatures, 0).into_iter().find(|l| l.item == id)
}

/// The first item of the party (worn, then the repository) with this tag, compared without case.
pub fn find_by_tag(r: &Runner, tag: &str) -> Option<u32> {
    for &c in &r.server.party.creatures {
        if let Some(cr) = r.creature_of(c)
            && let Some((_, it)) = cr.data.equipment.iter().find(|(_, i)| i.object.tag.eq_ignore_ascii_case(tag.as_bytes()))
        {
            return Some(it.object.id.0);
        }
    }
    find_in_party(r, tag.as_bytes())
}
