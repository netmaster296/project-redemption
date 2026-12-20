//! the engine lists a recipe by making its item into a temporary CSWSStore (the screen's own, never
//! in the module); here the templates are plain items the screen holds, in the order the list shows
//! them (the store adds each at the front and the list walks it from the end: table order).

use tsl_items::create::{self, Bench, BreakFacts, Cells, Character, Scan};
use tsl_items::{INVALID, World};
use tsl_world::Item;
use tsl_world::c2da::C2da;
use tsl_world::rules::Table;

use crate::items::SimItems;
use crate::script::Runner;

/// A 2da as the lists read it.
pub struct Sheet(pub C2da);

impl Cells for Sheet {
    fn rows(&self) -> usize {
        self.0.rows().max(0) as usize
    }
    fn int(&self, row: usize, column: &str) -> Option<i32> {
        match self.0.int_entry(row as i32, column.as_bytes()) {
            (Some(v), true) => Some(v),
            _ => None,
        }
    }
    fn string(&self, row: usize, column: &str) -> Option<Vec<u8>> {
        match self.0.string_entry(row as i32, column.as_bytes()) {
            (s, true) => Some(s),
            _ => None,
        }
    }
    fn assigned(&self, row: usize, column: &str) -> Vec<u8> {
        self.0.string_entry(row as i32, column.as_bytes()).0
    }
    fn int_out(&self, row: usize, column: &str, before: i32) -> i32 {
        self.0.int_entry(row as i32, column.as_bytes()).0.unwrap_or(before)
    }
}

/// The 2da of a bench (CSWRules' `ItemCreate` / `ChemicalCreate`), None if the install has none.
pub fn load_sheet(r: &Runner, bench: Bench) -> Option<Sheet> {
    let name = match bench {
        Bench::Components => "itemcreate",
        Bench::Chemicals => "chemicalcreate",
    };
    load_named(r, name)
}

pub fn load_named(r: &Runner, name: &str) -> Option<Sheet> {
    r.server.resman.read(name, tsl_formats::ResType(2017)).ok().flatten().and_then(|b| C2da::load(&b).ok()).map(Sheet)
}

/// The sheet the workbench lists recipes from: CSWRules' `ItemCreate`, or the 2da the upgrade selection
/// named.
pub fn recipe_sheet(r: &Runner, bench: Bench, override_2da: &str) -> Option<Sheet> {
    if bench == Bench::Components && !override_2da.is_empty() { load_named(r, override_2da) } else { load_sheet(r, bench) }
}

pub fn excluded_sheet(r: &Runner, override_2da: &str) -> Option<Sheet> {
    if override_2da.is_empty() { load_sheet(r, Bench::Chemicals) } else { load_named(r, "tutchemcreate") }
}

/// One listed recipe.
#[derive(Clone, Debug)]
pub struct Recipe {
    pub row: Option<usize>,
    pub item: Item,
    /// The 2da `label`: the template the item is made from.
    pub template: Vec<u8>,
    /// The skill rank reaches what the recipe asks.
    pub craftable: bool,
    /// The rank the recipe asks and the skill it is in.
    pub need: i32,
    pub skill: u8,
}

/// The party's stock of the bench's currency: the party table's for a
/// party member, else the creature's own.
pub fn stock(r: &Runner, bench: Bench, character: u32) -> i32 {
    if r.party_member(character)
        && let Some(t) = r.server.party.table.as_ref()
    {
        return match bench {
            Bench::Components => t.components as i32,
            Bench::Chemicals => t.chemicals as i32,
        };
    }
    r.creature_of(character).map_or(0, |c| match bench {
        Bench::Components => c.data.item_component as i32,
        Bench::Chemicals => c.data.chemicals as i32,
    })
}

pub fn set_stock(r: &mut Runner, bench: Bench, character: u32, amount: i32) {
    let amount = amount.min(999_999_999);
    if r.party_member(character)
        && let Some(t) = r.server.party.table.as_mut()
    {
        match bench {
            Bench::Components => t.components = i64::from(amount),
            Bench::Chemicals => t.chemicals = i64::from(amount),
        }
        return;
    }
    if let Some(crate::area::Thing::Creature(c)) = r.server.area.as_mut().and_then(|a| a.objects.get_mut(&tsl_world::ObjectId(character))) {
        match bench {
            Bench::Components => c.data.item_component = amount as u32,
            Bench::Chemicals => c.data.chemicals = amount as u32,
        }
    }
}

/// The creature's stored rank in a skill (the stat's rank, without bonuses).
pub fn rank(r: &Runner, who: u32, skill: u8) -> i8 {
    r.creature_of(who).map_or(0, |c| c.data.stats.rules.skill_ranks.get(skill as usize).copied().unwrap_or(0))
}

pub fn skill_rank(r: &mut Runner, who: u32, skill: u8) -> i8 {
    let stored = rank(r, who, skill);
    crate::combat::with_view(r, &mut crate::script::Quiet, |v| tsl_rules::stats::skill_rank(v, tsl_world::ObjectId(who), skill, None, false).ok())
        .flatten()
        .map_or(stored, |x| x as i8)
}

/// The player creature's level (GetLevel(0)); None when the engine finds no creature.
pub fn level(r: &Runner, who: u32) -> Option<u8> {
    let rules = &r.creature_of(who)?.data.stats.rules;
    Some(rules.classes.iter().take(rules.class_count as usize).map(|c| u32::from(c.level)).sum::<u32>() as u8)
}

fn good_evil(r: &Runner, who: u32) -> i16 {
    r.creature_of(who).map_or(50, |c| c.data.stats.good_evil as i16)
}

/// the engine makes each listed template an item and adds it to the screen's temporary CSWSStore
/// : a plot item is refused (the store never lists it), and an item the store already holds
/// by tag that CompareItem calls equal is not added again but raises the held one's stack by one (an
/// infinite one stays as it is). The entries reads back are those.
pub fn recipes(r: &mut Runner, bench: Bench, sheet: &Sheet, category: i32, who: u32) -> (Vec<Recipe>, bool) {
    let ranks: Vec<i8> = (0..8).map(|s| skill_rank(r, who, s)).collect();
    let rank_of = |s: u8| ranks.get(s as usize).copied().unwrap_or(0);
    let character = Character { level: level(r, who).unwrap_or(0), good_evil: good_evil(r, who), rank: &rank_of };
    let scan: Scan = match bench {
        Bench::Components => create::component_rows(sheet, category, &character),
        Bench::Chemicals => create::chemical_rows(sheet, category, &character),
    };
    let mut out: Vec<Recipe> = Vec::new();
    for &row in &scan.rows {
        let Some(label) = sheet.string(row, "label") else { continue };
        let Some(item) = crate::workbench::item_from_template(r, &label) else { continue };
        if item.object.plot != 0 {
            continue;
        }
        // CItemRepository::FindItemWithTag answers the first item of that tag only: when that one is
        // not equal, the item is added as a new entry whatever the later ones are.
        if let Some(held) = out.iter_mut().find(|x| x.item.object.tag.eq_ignore_ascii_case(&item.object.tag)).filter(|x| x.item.compare(&item) == Some(true)) {
            if held.item.flags & 4 == 0 {
                held.item.stack_size += 1;
            }
            continue;
        }
        // The entry's own row: the first whose override tag or label is the item's tag. A missing cell on the way ends
        // / before the entry is added: it is not listed.
        let (found, skill, need, craftable) = match create::recipe_entry(bench, sheet, &item.object.tag) {
            create::RecipeEntry::Row { row, skill, need } => (Some(row), skill, need, create::craftable(need, rank_of(skill))),
            create::RecipeEntry::NoRow => (None, 0, 0, true),
            create::RecipeEntry::Ended => continue,
        };
        out.push(Recipe { row: found, item, template: label, craftable, need, skill });
    }
    (out, scan.aborted)
}

pub use create::type_match;

pub fn break_list_with(r: &mut Runner, bench: Bench, mode: u32, who: u32, override_2da: &str, uses: &dyn Fn(&Item) -> Option<bool>) -> Vec<Item> {
    let chem = match bench {
        Bench::Components => excluded_sheet(r, override_2da),
        Bench::Chemicals => None,
    };
    // the engine lists the repository of the character's creature : the party's.
    let _ = who;
    let items: Vec<Item> = r.server.party.items.clone();
    let mut facts = Vec::new();
    for it in &items {
        let slots = tsl_world::rules::int_value(&r.server.rules, Table::BaseItems, it.base_item as i32, "equipableslots").unwrap_or(0) as u32;
        let item_type = crate::workbench::item_type(r, it);
        facts.push(BreakFacts { slots, item_type, has_cost: it.cost(1.0) != 0, leader_uses: uses(it) });
    }
    let mut label: Vec<u8> = Vec::new();
    match bench {
        Bench::Components => items
            .into_iter()
            .zip(facts)
            .filter(|(it, f)| {
                // Not a plot item, no chemical recipe's label TypeMatch-ing its tag (every item runs the scan, the
                // label string living on across rows and items), and the mode.
                let chemical = chem.as_ref().is_some_and(|s| create::excluded_by_row(s, &it.object.tag, &mut label));
                it.object.plot == 0 && !chemical && create::mode_accepts(mode, f)
            })
            .map(|(it, _)| it)
            .collect(),
        Bench::Chemicals => {
            let sheet = load_sheet(r, Bench::Chemicals);
            let mut listed = Vec::new();
            for (it, f) in items.iter().zip(&facts) {
                let sort = tsl_world::rules::int_value(&r.server.rules, Table::BaseItems, it.base_item as i32, "storepanelsort").unwrap_or(0) as u8;
                // A chemical recipe's label TypeMatches the tag, unless the first such row is in group 5.
                let matched = sheet.as_ref().is_some_and(|s| create::lab_row_matches(s, &it.object.tag, &mut label));
                listed.push((sort, it.object.plot == 0 && matched && f.has_cost));
            }
            create::chemical_break_order(&listed).into_iter().map(|i| items[i].clone()).collect()
        }
    }
}

/// The same with the standalone flow's own answer for the "useable" modes: the character may use the item
/// (strict, at its current hit points), without test of the
/// item's activation (the screen adds that one).
pub fn break_list(r: &mut Runner, bench: Bench, mode: u32, who: u32) -> Vec<Item> {
    let hp = hit_points(r, who);
    let usable: std::collections::HashMap<u32, bool> = match hp {
        Some(hp) => r.server.party.items.iter().filter_map(|i| crate::equip_rules::can_use(&r.server, who, i.object.id.0, hp).map(|u| (i.object.id.0, u))).collect(),
        None => Default::default(),
    };
    break_list_with(r, bench, mode, who, "", &|i| hp.map(|_| usable.get(&i.object.id.0).copied().unwrap_or(false)))
}

/// The creature's current and maximum hit points (the rules' maximum, as the screens show it).
pub fn hit_points(r: &mut Runner, who: u32) -> Option<(i16, i16)> {
    let current = r.creature_of(who)?.data.object.current_hit_points() as i16;
    let fallback = r.creature_of(who).map_or(0, |c| c.data.object.max_hp as i16);
    let id = tsl_world::ObjectId(who);
    let from_rules: Option<i16> = crate::combat::with_view(r, &mut crate::script::Quiet, |v| tsl_rules::creature::max_hit_points(v, id, true).ok()).unwrap_or(None);
    Some((current, from_rules.unwrap_or(fallback)))
}

pub fn held_in_repository(r: &Runner, item: &Item) -> i32 {
    match r.server.party.items.iter().find(|i| i.base_item == item.base_item && i.model_variation == item.model_variation && i.compare(item) == Some(true)) {
        Some(i) if i.flags & 4 != 0 => -1,
        Some(i) => i.stack_size as i32,
        None => 0,
    }
}

pub fn worn_copies(r: &Runner, item: &Item) -> i32 {
    r.server
        .party
        .creatures
        .iter()
        .take(3)
        .filter_map(|&c| r.creature_of(c))
        .map(|c| c.data.equipment.iter().filter(|(slot, i)| create::worn_slot_counted(*slot) && i.base_item == item.base_item && i.model_variation == item.model_variation && i.compare(item) == Some(true)).count() as i32)
        .sum()
}

/// What a break down of the item pays and whether it goes ahead without asking.
pub struct BreakQuote {
    pub value: u32,
    pub ratio: f32,
    pub pays: i32,
    pub at_once: bool,
}

pub fn quote_break(r: &mut Runner, bench: Bench, who: u32, item: &Item) -> BreakQuote {
    let ratio = create::skill_ratio(skill_rank(r, who, bench.skill()));
    let value = bench.value(item.cost(1.0));
    BreakQuote { value, ratio, pays: create::break_down_yield(value, ratio), at_once: create::break_down_at_once(value, ratio, bench.break_limit(level(r, who))) }
}

/// / on a repository item: its yield joins the stock, and the item (one of
/// a stack) leaves the party's repository. Returns the yield, None when the item is not there.
pub fn break_down(r: &mut Runner, bench: Bench, who: u32, id: u32) -> Option<i32> {
    let item = r.server.party.items.iter().find(|i| i.object.id.0 == id).cloned()?;
    let q = quote_break(r, bench, who, &item);
    let now = stock(r, bench, who);
    set_stock(r, bench, who, now.saturating_add(q.pays));
    SimItems::new(r).release_party_item(id)?;
    Some(q.pays)
}

/// / : the stock pays the recipe's value, and a copy of the template goes to
/// the player's inventory. Returns the item's id.
pub fn create_item(r: &mut Runner, bench: Bench, who: u32, recipe: &Recipe) -> Option<u32> {
    let cost = bench.value(recipe.item.cost(1.0));
    let now = stock(r, bench, who);
    set_stock(r, bench, who, now.saturating_sub(cost as i32));
    let player = r.server.party.controlled_creature();
    let mut w = SimItems::new(r);
    let id = w.construct_item().ok()?;
    if !w.load_template(id, &recipe.template).ok()? {
        w.delete_item(id);
        return None;
    }
    let mut held = Some(id);
    tsl_items::acquire::creature_acquire_item(&mut w, player, &mut held, INVALID, INVALID, 1).ok()?;
    Some(id)
}
