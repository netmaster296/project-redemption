//! - **Break down** (an item of the party's inventory into the currency): the yield is
//! `max(1, ftol(value * ratio))`, where value is [`Bench::value`] of the item's cost; an item
//! whose `value * ratio` is above the level's limit asks first.
//! - **Create** (an item of the recipe list for the currency): it costs [`Bench::value`] with no
//! ratio, is refused when the stock is short (messages 0x1c649 and 0x1c64a) or the recipe's skill
//! rank is out of reach (0x1c644), and asks first above the limit.
//! - The recipe lists are the rows of itemcreate.2da and chemicalcreate.2da (CTwoDimArrays
//! and : `ItemCreate`, `ChemicalCreate`) the character's skills and level allow.

/// A 2da the lists read: only what GetINTEntry and GetCExoStringEntry answer.
pub trait Cells {
    /// The row count.
    fn rows(&self) -> usize;
    /// GetINTEntry: None where the game's call answers 0 (a missing column, `****`).
    fn int(&self, row: usize, column: &str) -> Option<i32>;
    /// GetCExoStringEntry: None where it answers 0.
    fn string(&self, row: usize, column: &str) -> Option<Vec<u8>>;
    /// The text GetCExoStringEntry leaves in its out string, found or not: the cell ("" for `****`), the table's
    /// default for a missing row or column (C2DA's reader assigns it either way: tsl-world's `C2da::string_entry`).
    fn assigned(&self, row: usize, column: &str) -> Vec<u8> {
        self.string(row, column).unwrap_or_default()
    }
    /// The int GetINTEntry leaves in an out int that held `before`, found or not (the stored value, `atol` of the
    /// default for a missing row or column; `before` where the reader writes nothing).
    fn int_out(&self, row: usize, column: &str, before: i32) -> i32 {
        self.int(row, column).unwrap_or(before)
    }
}

/// The two benches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bench {
    /// CSWGuiCreateItem: components, Repair.
    Components,
    /// CSWGuiCreateMedicalItem: chemicals, Treat Injury.
    Chemicals,
}

/// skills.2da rows the benches read.
pub const SKILL_REPAIR: u8 = 5;
pub const SKILL_TREAT_INJURY: u8 = 7;

/// The message boxes the benches raise (GUI string numbers).
pub mod message {
    pub const SKILL_TOO_LOW: u32 = 0x1c644;
    /// Not enough components / chemicals.
    pub const NO_COMPONENTS: u32 = 0x1c649;
    pub const NO_CHEMICALS: u32 = 0x1c64a;
    /// An item with upgrades fitted cannot be broken down (components only).
    pub const HAS_UPGRADES: u32 = 0x1e4d7;
    /// The confirmation boxes, with the level's limit in the custom token.
    pub const CONFIRM_CREATE_COMPONENTS: u32 = 0x1e4d1;
    pub const CONFIRM_CREATE_CHEMICALS: u32 = 0x1e4d2;
    pub const CONFIRM_BREAK_COMPONENTS: u32 = 0x1e4d3;
    pub const CONFIRM_BREAK_CHEMICALS: u32 = 0x1e4d4;
}

impl Bench {
    /// The skill whose rank the bench reads (`GetSkillRank(5 | 7)`).
    pub fn skill(self) -> u8 {
        match self {
            Bench::Components => SKILL_REPAIR,
            Bench::Chemicals => SKILL_TREAT_INJURY,
        }
    }

    /// / on an item's cost: components `max(1, cost / 20)`, chemicals
    /// `max(1, cost >> 1)`.
    pub fn value(self, cost: u32) -> u32 {
        let v = match self {
            Bench::Components => cost / 20,
            Bench::Chemicals => cost >> 1,
        };
        v.max(1)
    }

    /// The limit a break down asks no question below: 250 without a
    /// player creature, else `min(level * 50, 250)`.
    pub fn break_limit(self, level: Option<u8>) -> u32 {
        match level {
            None => 250,
            Some(l) => (u32::from(l) * 50).min(250),
        }
    }

    /// The limit a creation asks no question below: 50 without a
    /// player creature, else `level * 50` (no cap).
    pub fn create_limit(self, level: Option<u8>) -> u32 {
        match level {
            None => 50,
            Some(l) => u32::from(l) * 50,
        }
    }

    /// The message of the stock being short.
    pub fn short_message(self) -> u32 {
        match self {
            Bench::Components => message::NO_COMPONENTS,
            Bench::Chemicals => message::NO_CHEMICALS,
        }
    }

    pub fn confirm_create_message(self) -> u32 {
        match self {
            Bench::Components => message::CONFIRM_CREATE_COMPONENTS,
            Bench::Chemicals => message::CONFIRM_CREATE_CHEMICALS,
        }
    }

    pub fn confirm_break_message(self) -> u32 {
        match self {
            Bench::Components => message::CONFIRM_BREAK_COMPONENTS,
            Bench::Chemicals => message::CONFIRM_BREAK_CHEMICALS,
        }
    }
}

/// The constructor's ratio: `(float)rank / 20.0` (the divisor a double: the x87 divides in
/// extended precision and the store rounds to a float), capped at 1.0 (`1.0 <= x` gives 1.0).
pub fn skill_ratio(rank: i8) -> f32 {
    let ratio = (f64::from(rank) / 20.0) as f32;
    if 1.0 <= ratio { 1.0 } else { ratio }
}

/// What a break down pays: `fild value; fmul ratio; _ftol`, one at
/// the least. The x87 multiplies in the process's 53-bit precision, which f64 is.
pub fn break_down_yield(value: u32, ratio: f32) -> i32 {
    let product = f64::from(value) * f64::from(ratio);
    let got = product as i32;
    if got < 1 { 1 } else { got }
}

/// Whether a break down goes ahead without asking ( at : `fcompp` of the limit
/// against `value * ratio`, the branch taken unless the limit is below the product).
pub fn break_down_at_once(value: u32, ratio: f32, limit: u32) -> bool {
    f64::from(value) * f64::from(ratio) <= f64::from(limit)
}

/// The alignment bucket the component recipes' `align` column is compared with:
/// GoodEvil up to 40 is 3 (dark), below 60 is 1 (neutral), else 2 (light).
pub fn alignment_bucket(good_evil: i16) -> u8 {
    if good_evil <= 0x28 {
        3
    } else if good_evil < 0x3c {
        1
    } else {
        2
    }
}

/// The creature the lists read.
pub struct Character<'a> {
    pub level: u8,
    pub good_evil: i16,
    /// GetSkillRank(skill, 0, 0).
    pub rank: &'a dyn Fn(u8) -> i8,
}

/// What a scan of the recipe table gave.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scan {
    /// The rows listed, in table order.
    pub rows: Vec<usize>,
    /// A cell the game's GetINTEntry did not find stopped the scan where it stood (the function
    /// returns at once, leaving the store with the items made so far, and the list is not rebuilt).
    pub aborted: bool,
}

/// scan of itemcreate.2da for a category (`group`): the columns `group`, `skill`
/// `level`, `align` and `base_skill`, each read for a row in that order, the scan over at the first
/// that is missing. A row is listed when the character's rank in `base_skill` plus 8 reaches `skill`
/// `group` is the category, `level` is 0 or no higher than the character's, and `align` is 0 or the
/// character's bucket.
pub fn component_rows(table: &dyn Cells, category: i32, who: &Character) -> Scan {
    let mut scan = Scan::default();
    let bucket = i32::from(alignment_bucket(who.good_evil));
    for row in 0..table.rows() {
        let Some(group) = table.int(row, "group") else { return aborted(scan) };
        let Some(skill) = table.int(row, "skill") else { return aborted(scan) };
        let Some(level) = table.int(row, "level") else { return aborted(scan) };
        let Some(align) = table.int(row, "align") else { return aborted(scan) };
        let Some(base_skill) = table.int(row, "base_skill") else { return aborted(scan) };
        let rank = i32::from((who.rank)(base_skill as u8));
        if skill <= rank + 8 && group == category && (level == 0 || level <= i32::from(who.level)) && (align == 0 || align == bucket) {
            scan.rows.push(row);
        }
    }
    scan
}

/// scan of chemicalcreate.2da: `group`, `skillLevel` and `base_skill`; a row is listed
/// when the rank plus 8 reaches `skillLevel` and `group` is the category.
pub fn chemical_rows(table: &dyn Cells, category: i32, who: &Character) -> Scan {
    let mut scan = Scan::default();
    for row in 0..table.rows() {
        let Some(group) = table.int(row, "group") else { return aborted(scan) };
        let Some(level) = table.int(row, "skillLevel") else { return aborted(scan) };
        let Some(base_skill) = table.int(row, "base_skill") else { return aborted(scan) };
        let rank = i32::from((who.rank)(base_skill as u8));
        if level <= rank + 8 && group == category {
            scan.rows.push(row);
        }
    }
    scan
}

fn aborted(mut scan: Scan) -> Scan {
    scan.aborted = true;
    scan
}

/// The row of a listed item: the first row whose `OverrideTag` (the
/// workbench's, falling back to `label` when the cell is missing or empty) equals the item's tag
/// without regard to case. A missing `label` ends the search with no row; the lab station reads
/// `label` only. the game's row -1 is None here.
pub fn recipe_row(bench: Bench, table: &dyn Cells, tag: &[u8]) -> Option<usize> {
    for row in 0..table.rows() {
        let mut name = if bench == Bench::Components { table.string(row, "OverrideTag").unwrap_or_default() } else { Vec::new() };
        if name.is_empty() {
            name = table.string(row, "label")?;
        }
        if name.eq_ignore_ascii_case(tag) {
            return Some(row);
        }
    }
    None
}

/// The skill a recipe needs and the rank it asks (`base_skill`, and `skill` or `skillLevel`); None
/// when a cell is missing (the entry is then left as it was made).
pub fn recipe_requirement(bench: Bench, table: &dyn Cells, row: usize) -> Option<(u8, i32)> {
    let base = table.int(row, "base_skill")?;
    let need = table.int(row, if bench == Bench::Components { "skill" } else { "skillLevel" })?;
    Some((base as u8, need))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecipeEntry {
    /// The first row whose tag matched ([`recipe_row`]): the entry is listed, the row, its colours and
    /// by the rank against `need` (`base_skill` as the byte GetSkillRank takes, `skill` or `skillLevel`).
    Row { row: usize, skill: u8, need: i32 },
    /// No row matched: the entry is listed with its colours and as the entry already had them.
    NoRow,
    /// A missing `label` before the match, or a missing `base_skill` or `skill` cell of the matched row, ended the
    /// function: nothing filled, the entry not added to the list, the index not counted.
    Ended,
}

pub fn recipe_entry(bench: Bench, table: &dyn Cells, tag: &[u8]) -> RecipeEntry {
    for row in 0..table.rows() {
        let mut name = if bench == Bench::Components { table.string(row, "OverrideTag").unwrap_or_default() } else { Vec::new() };
        if name.is_empty() {
            match table.string(row, "label") {
                Some(l) => name = l,
                None => return RecipeEntry::Ended,
            }
        }
        if name.eq_ignore_ascii_case(tag) {
            return match recipe_requirement(bench, table, row) {
                Some((skill, need)) => RecipeEntry::Row { row, skill, need },
                None => RecipeEntry::Ended,
            };
        }
    }
    RecipeEntry::NoRow
}

/// Whether the recipe can be made: the rank reaches what it asks (`cmp need, rank; jle`).
pub fn craftable(need: i32, rank: i8) -> bool {
    need <= i32::from(rank)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewStrings {
    pub title: u32,
    pub accept: u32,
    pub examine: u32,
    pub cost: u32,
}

pub fn view_strings(bench: Bench, create_view: bool) -> ViewStrings {
    match (bench, create_view) {
        (Bench::Components, true) => ViewStrings { title: 0x1b3d6, accept: 0xbcfb, examine: 0xbcf5, cost: 0xbcf8 },
        (Bench::Components, false) => ViewStrings { title: 0x1c2e1, accept: 0x1c2e2, examine: 0xbcf7, cost: 0x1c2e3 },
        (Bench::Chemicals, true) => ViewStrings { title: 0x1b3d6, accept: 0xbcfb, examine: 0xbcf5, cost: 0xbd32 },
        (Bench::Chemicals, false) => ViewStrings { title: 0x1c2e1, accept: 0x1c2e2, examine: 0xbcf7, cost: 0x1c2e8 },
    }
}

pub fn skill_line(name: &[u8], rank: i32) -> Vec<u8> {
    let mut line = name.to_vec();
    line.extend_from_slice(b" (");
    line.extend_from_slice(rank.to_string().as_bytes());
    line.push(b')');
    line
}

pub fn requirement_text(label: &[u8], skill_name: &[u8], need: i32, description: &[u8]) -> Vec<u8> {
    let mut text = label.to_vec();
    text.push(b'\n');
    text.extend_from_slice(&skill_line(skill_name, need));
    text.push(b'\n');
    text.extend_from_slice(description);
    text
}

/// The GUI string the requirement text starts with.
pub const REQUIREMENT_LABEL: u32 = 0x1c2e5;

/// The talk table string puts for an infinite stack (`push 0xa3df` into
/// SetStrRef) in the break down view; the create view's infinite case passes the same
/// number to CExoString(int), which prints it as a decimal.
pub const INFINITE_STRREF: u32 = 0xa3df;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StockLabel {
    /// SetStrRef: the talk table's string.
    Strref(u32),
    /// SetText of a number (CExoString(int)).
    Number(i64),
}

pub fn stock_label(create_view: bool, has_repository: bool, own_infinite: bool, own_stack: u32, in_repository: i32, worn: i32) -> StockLabel {
    if !create_view || !has_repository {
        return if own_infinite { StockLabel::Strref(INFINITE_STRREF) } else { StockLabel::Number(i64::from(own_stack)) };
    }
    if in_repository == -1 { StockLabel::Number(i64::from(INFINITE_STRREF)) } else { StockLabel::Number(i64::from(in_repository) + i64::from(worn)) }
}

/// slot loop: bits 0 to 0x13 of the equipment mask, but not 0x4000, 0x8000, 0x10000 and
/// 0x20000 (the creature's own weapons and hide).
pub fn worn_slot_counted(slot: u32) -> bool {
    slot != 0 && slot.is_power_of_two() && slot < 1 << 0x14 && !matches!(slot, 0x4000 | 0x8000 | 0x1_0000 | 0x2_0000)
}

pub fn key_hint(key: u8) -> &'static [u8] {
    match key {
        0x61 => b"\x10 ",
        0x62 => b"\x11 ",
        0x64 => b"\x14 ",
        0x78 => b"\x12 ",
        0x79 => b"\x13 ",
        _ => b"",
    }
}

/// : a button's text with the hint of its key before it.
pub fn hinted(key: u8, text: &[u8]) -> Vec<u8> {
    let mut out = key_hint(key).to_vec();
    out.extend_from_slice(text);
    out
}

/// The keys the screens hint: BTN_Accept 'a' and BTN_Examine 'x' in the view swaps (
/// : 0x61 and 0x78), BTN_Cancel 'b' in virtual method (0x62).
pub const HINT_ACCEPT: u8 = 0x61;
pub const HINT_EXAMINE: u8 = 0x78;
pub const HINT_CANCEL: u8 = 0x62;

/// virtual method's keys 0x39 and 0x3a go on to the shown view's description box (LB_DESCRIPTION, LB_DESCRIPTIONINV) as its up and down events (0x31, 0x32).
pub fn list_key(event: u32) -> Option<u32> {
    match event {
        0x39 => Some(0x31),
        0x3a => Some(0x32),
        _ => None,
    }
}

pub fn with_token(text: &[u8], limit: u32) -> Vec<u8> {
    let marker = b"<CUSTOM0>";
    match text.windows(marker.len()).position(|w| w == marker) {
        Some(at) => {
            let mut out = text[..at].to_vec();
            out.extend_from_slice(limit.to_string().as_bytes());
            out.extend_from_slice(&text[at + marker.len()..]);
            out
        }
        None => text.to_vec(),
    }
}

/// What reads of an item and of the party's leader.
pub struct BreakFacts {
    /// baseitems.2da EquipableSlots (+4).
    pub slots: u32,
    /// baseitems.2da ItemType.
    pub item_type: u8,
    /// CSWSItem::GetCost != 0.
    pub has_cost: bool,
    pub leader_uses: Option<bool>,
}

/// The break down filter's buttons by mode: all, weapons, armour, useable, misc.
pub const BREAK_MODES: [&str; 5] = ["BTN_BREAK_ALL", "BTN_BREAK_WEAPONS", "BTN_BREAK_ARMOR", "BTN_BREAK_USEABLE", "BTN_BREAK_MISC"];

/// : whether the item is listed under a filter mode.
pub fn mode_accepts(mode: u32, f: &BreakFacts) -> bool {
    let by_mode = match mode {
        0 => true,
        1 => f.slots & 0x30 != 0,
        2 => f.slots & 0x78b != 0,
        3 => f.leader_uses == Some(true),
        4 => {
            // ItemType 0x18 and no slot make misc; an item the leader can use does not.
            let mut b = f.item_type != 0x18;
            if f.slots != 0 {
                b = false;
            }
            if f.leader_uses == Some(true) {
                b = false;
            }
            b
        }
        _ => false,
    };
    by_mode && f.has_cost
}

pub fn type_match(a: &[u8], b: &[u8]) -> bool {
    a == b
}

/// at : whether a chemical row's `label` TypeMatches the item's tag. The scan
/// visits every row (a hit does not stop it); the label string lives across rows, items and the whole list, but
/// GetCExoStringEntry assigns it at every row (the default where the cell is missing), so it holds the last row's.
pub fn excluded_by_row(table: &dyn Cells, tag: &[u8], label: &mut Vec<u8>) -> bool {
    let mut hit = false;
    for row in 0..table.rows() {
        *label = table.assigned(row, "label");
        if type_match(tag, label) {
            hit = true;
        }
    }
    hit
}

/// at : the lab station's test, which stops at the first row whose `label`
/// TypeMatches (assigned at every row as above) and then reads its `group` into an int that held 0: 5 is no
/// recipe.
pub fn lab_row_matches(table: &dyn Cells, tag: &[u8], label: &mut Vec<u8>) -> bool {
    for row in 0..table.rows() {
        *label = table.assigned(row, "label");
        if type_match(tag, label) {
            return table.int_out(row, "group", 0) != 5;
        }
    }
    false
}

/// The lab station's break down order: the items by baseitems.2da StorePanelSort
/// ascending (a pass per key, the next key the least above the current), the repository's order
/// within a key; `items` is (StorePanelSort, listed) per repository item. Returns the indexes in
/// list order. (The workbench lists in the repository's order.)
pub fn chemical_break_order(items: &[(u8, bool)]) -> Vec<usize> {
    let listed = items.iter().filter(|(_, l)| *l).count();
    let mut order = Vec::new();
    let (mut key, mut next) = (0i32, 0i32);
    let mut guard = 0;
    while order.len() < listed && guard < 512 {
        guard += 1;
        for (i, (sort, l)) in items.iter().enumerate() {
            let sort = i32::from(*sort);
            if sort == key {
                if *l {
                    order.push(i);
                }
            } else if key < sort && (next == key || sort < next) {
                next = sort;
            }
        }
        if next == key {
            break;
        }
        key = next;
    }
    order
}

#[cfg(test)]
mod tests {
    use super::*;

    type Row = Vec<(&'static str, Option<&'static str>)>;
    struct Table(Vec<Row>);

    impl Cells for Table {
        fn rows(&self) -> usize {
            self.0.len()
        }
        fn int(&self, row: usize, column: &str) -> Option<i32> {
            self.string(row, column).and_then(|s| String::from_utf8(s).ok()?.trim().parse().ok())
        }
        fn string(&self, row: usize, column: &str) -> Option<Vec<u8>> {
            self.0[row].iter().find(|(c, _)| c.eq_ignore_ascii_case(column)).and_then(|(_, v)| v.map(|s| s.as_bytes().to_vec()))
        }
    }

    fn item_row(label: &'static str, group: &'static str, skill: &'static str, level: &'static str, align: &'static str, base: &'static str) -> Row {
        vec![("label", Some(label)), ("group", Some(group)), ("skill", Some(skill)), ("level", Some(level)), ("align", Some(align)), ("base_skill", Some(base)), ("overridetag", None)]
    }

    #[test]
    fn values_are_a_twentieth_and_a_half_of_the_cost_and_never_below_one() {
        assert_eq!(Bench::Components.value(0), 1);
        assert_eq!(Bench::Components.value(19), 1);
        assert_eq!(Bench::Components.value(20), 1);
        assert_eq!(Bench::Components.value(399), 19);
        assert_eq!(Bench::Components.value(u32::MAX), u32::MAX / 20);
        assert_eq!(Bench::Chemicals.value(0), 1);
        assert_eq!(Bench::Chemicals.value(1), 1);
        assert_eq!(Bench::Chemicals.value(7), 3);
    }

    #[test]
    fn the_ratio_is_rank_over_twenty_capped_at_one() {
        assert_eq!(skill_ratio(0), 0.0);
        assert_eq!(skill_ratio(10), 0.5);
        assert_eq!(skill_ratio(19), 0.95);
        assert_eq!(skill_ratio(20), 1.0);
        assert_eq!(skill_ratio(127), 1.0);
        assert!(skill_ratio(-4) < 0.0);
    }

    #[test]
    fn a_break_down_pays_the_truncated_product_and_one_at_the_least() {
        let r = skill_ratio(10);
        assert_eq!(break_down_yield(10, r), 5);
        assert_eq!(break_down_yield(11, r), 5);
        assert_eq!(break_down_yield(1, r), 1);
        assert_eq!(break_down_yield(100, skill_ratio(0)), 1);
        // A negative ratio (a negative rank) still pays one.
        assert_eq!(break_down_yield(100, skill_ratio(-8)), 1);
        assert_eq!(break_down_yield(40, skill_ratio(20)), 40);
    }

    #[test]
    fn the_limits_follow_the_level() {
        let b = Bench::Components;
        assert_eq!(b.break_limit(None), 250);
        assert_eq!(b.break_limit(Some(1)), 50);
        assert_eq!(b.break_limit(Some(5)), 250);
        assert_eq!(b.break_limit(Some(6)), 250);
        assert_eq!(b.create_limit(None), 50);
        assert_eq!(b.create_limit(Some(8)), 400);
        // fcompp: the question is asked only when the limit is below the product.
        assert!(break_down_at_once(100, skill_ratio(20), 100));
        assert!(!break_down_at_once(101, skill_ratio(20), 100));
        assert!(break_down_at_once(200, skill_ratio(10), 100));
    }

    #[test]
    fn the_alignment_buckets_split_at_forty_and_sixty() {
        assert_eq!(alignment_bucket(0), 3);
        assert_eq!(alignment_bucket(40), 3);
        assert_eq!(alignment_bucket(41), 1);
        assert_eq!(alignment_bucket(59), 1);
        assert_eq!(alignment_bucket(60), 2);
        assert_eq!(alignment_bucket(100), 2);
    }

    #[test]
    fn the_component_scan_lists_by_group_skill_level_and_alignment() {
        let t = Table(vec![
            item_row("a", "1", "4", "0", "0", "3"),
            item_row("b", "1", "12", "0", "0", "3"),
            item_row("c", "1", "13", "0", "0", "3"),
            item_row("d", "2", "4", "0", "0", "3"),
            item_row("e", "1", "4", "6", "0", "3"),
            item_row("f", "1", "4", "0", "2", "3"),
            item_row("g", "1", "4", "0", "3", "3"),
        ]);
        let rank = |s: u8| if s == 3 { 4 } else { 0 };
        let who = Character { level: 5, good_evil: 20, rank: &rank };
        // rank 4 + 8 reaches skill 12 but not 13; group 2 and level 6 are out; align 2 is out for a
        // dark character (bucket 3), align 3 is in.
        assert_eq!(component_rows(&t, 1, &who), Scan { rows: vec![0, 1, 6], aborted: false });
        let who = Character { level: 6, good_evil: 80, rank: &rank };
        assert_eq!(component_rows(&t, 1, &who).rows, vec![0, 1, 4, 5]);
    }

    #[test]
    fn a_missing_cell_ends_the_component_scan_at_once() {
        let mut bad = item_row("x", "1", "4", "0", "0", "3");
        bad[3] = ("level", None);
        let t = Table(vec![item_row("a", "1", "4", "0", "0", "3"), bad, item_row("c", "1", "4", "0", "0", "3")]);
        let rank = |_| 0;
        let who = Character { level: 1, good_evil: 50, rank: &rank };
        assert_eq!(component_rows(&t, 1, &who), Scan { rows: vec![0], aborted: true });
    }

    #[test]
    fn the_chemical_scan_reads_skill_level() {
        let row = |l: &'static str, g: &'static str, s: &'static str, b: &'static str| -> Row { vec![("label", Some(l)), ("group", Some(g)), ("skilllevel", Some(s)), ("base_skill", Some(b))] };
        let t = Table(vec![row("a", "0", "1", "7"), row("b", "0", "10", "7"), row("c", "0", "20", "7"), row("d", "1", "1", "7")]);
        let rank = |s: u8| if s == 7 { 3 } else { 0 };
        let who = Character { level: 3, good_evil: 50, rank: &rank };
        // rank 3 + 8 = 11 reaches level 10 but not 20.
        assert_eq!(chemical_rows(&t, 0, &who).rows, vec![0, 1]);
        let rank = |s: u8| if s == 7 { 12 } else { 0 };
        let who = Character { level: 3, good_evil: 50, rank: &rank };
        assert_eq!(chemical_rows(&t, 0, &who).rows, vec![0, 1, 2]);
    }

    #[test]
    fn a_listed_item_finds_its_row_by_the_override_tag_then_the_label() {
        let mut spike = item_row("g_i_progspike01", "4", "5", "0", "0", "0");
        spike[6] = ("overridetag", Some("K_COMPUTER_SPIKE"));
        let t = Table(vec![item_row("u_r_targ_01", "1", "4", "0", "0", "3"), spike]);
        assert_eq!(recipe_row(Bench::Components, &t, b"U_R_TARG_01"), Some(0));
        assert_eq!(recipe_row(Bench::Components, &t, b"k_computer_spike"), Some(1));
        assert_eq!(recipe_row(Bench::Components, &t, b"g_i_progspike01"), None);
        assert_eq!(recipe_row(Bench::Chemicals, &t, b"g_i_progspike01"), Some(1));
        assert_eq!(recipe_requirement(Bench::Components, &t, 0), Some((3, 4)));
        assert!(craftable(4, 4) && !craftable(5, 4));
    }

    #[test]
    fn the_break_filters() {
        let f = |slots: u32, item_type: u8, uses: Option<bool>| BreakFacts { slots, item_type, has_cost: true, leader_uses: uses };
        assert!(mode_accepts(0, &f(0, 0, None)));
        assert!(mode_accepts(1, &f(0x10, 0, None)) && !mode_accepts(1, &f(0x2, 0, None)));
        assert!(mode_accepts(2, &f(0x2, 0, None)) && mode_accepts(2, &f(0x80, 0, None)) && !mode_accepts(2, &f(0x10, 0, None)));
        assert!(mode_accepts(3, &f(0, 0, Some(true))) && !mode_accepts(3, &f(0, 0, Some(false))) && !mode_accepts(3, &f(0, 0, None)));
        assert!(mode_accepts(4, &f(0, 0, Some(false))) && !mode_accepts(4, &f(0, 0x18, Some(false))));
        assert!(!mode_accepts(4, &f(0x10, 0, Some(false))) && !mode_accepts(4, &f(0, 0, Some(true))));
        // No cost, no entry, whatever the mode.
        assert!(!mode_accepts(0, &BreakFacts { slots: 0, item_type: 0, has_cost: false, leader_uses: None }));
        assert!(!mode_accepts(9, &f(0, 0, None)));
    }

    #[test]
    fn the_lab_station_lists_by_panel_sort_then_repository_order() {
        // (StorePanelSort, listed): keys 2, 0, 2, 1 (unlisted), 0, 1.
        let items = [(2, true), (0, true), (2, true), (1, false), (0, true), (1, true)];
        assert_eq!(chemical_break_order(&items), vec![1, 4, 5, 0, 2]);
        assert!(chemical_break_order(&[]).is_empty());
    }

    #[test]
    fn each_view_sets_the_strrefs_expected() {
        let v = view_strings(Bench::Components, true);
        assert_eq!((v.title, v.accept, v.examine, v.cost), (0x1b3d6, 0xbcfb, 0xbcf5, 0xbcf8));
        let v = view_strings(Bench::Components, false);
        assert_eq!((v.title, v.accept, v.examine, v.cost), (0x1c2e1, 0x1c2e2, 0xbcf7, 0x1c2e3));
        let v = view_strings(Bench::Chemicals, true);
        assert_eq!((v.title, v.accept, v.examine, v.cost), (0x1b3d6, 0xbcfb, 0xbcf5, 0xbd32));
        let v = view_strings(Bench::Chemicals, false);
        assert_eq!((v.title, v.accept, v.examine, v.cost), (0x1c2e1, 0x1c2e2, 0xbcf7, 0x1c2e8));
    }

    #[test]
    fn the_skill_line_and_the_requirement_text() {
        // : name + " (" + "%d" + ")"; the description is 0x1c2e5, "\n", name (need), "\n", text.
        assert_eq!(skill_line(b"Repair", 7), b"Repair (7)");
        assert_eq!(skill_line(b"Repair", -1), b"Repair (-1)");
        assert_eq!(requirement_text(b"Requires", b"Repair", 12, b"A plate."), b"Requires\nRepair (12)\nA plate.");
    }

    #[test]
    fn the_stock_label_follows_the_view_and_the_repository() {
        // / : the create view with a repository counts the repository plus the worn.
        assert_eq!(stock_label(true, true, false, 9, 3, 2), StockLabel::Number(5));
        assert_eq!(stock_label(true, true, false, 9, 0, 0), StockLabel::Number(0));
        // : -1 from the repository prints 0xa3df as a number (CExoString(int)).
        assert_eq!(stock_label(true, true, false, 9, -1, 4), StockLabel::Number(0xa3df));
        // The break down view: the entry's own stack, or SetStrRef(0xa3df) for an infinite one.
        assert_eq!(stock_label(false, true, false, 9, 3, 2), StockLabel::Number(9));
        assert_eq!(stock_label(false, true, true, 9, 3, 2), StockLabel::Strref(0xa3df));
        assert_eq!(stock_label(true, false, false, 4, 3, 2), StockLabel::Number(4));
    }

    #[test]
    fn worn_copies_skip_the_creatures_own_slots() {
        // : 1 << 0..0x14 but not 0x4000, 0x8000, 0x10000, 0x20000.
        let counted: Vec<u32> = (0..0x18).map(|b| 1u32 << b).filter(|&m| worn_slot_counted(m)).collect();
        assert_eq!(counted.len(), 16);
        assert!(counted.contains(&0x2000) && !counted.contains(&0x4000) && !counted.contains(&0x20000) && counted.contains(&0x40000) && counted.contains(&0x80000));
        assert!(!worn_slot_counted(0x100000) && !worn_slot_counted(0) && !worn_slot_counted(3));
    }

    #[test]
    fn key_hints_prefix_the_text() {
        // switch: 0x61, 0x62, 0x64, 0x78, 0x79; anything else adds nothing.
        assert_eq!(hinted(HINT_ACCEPT, b"Accept"), b"\x10 Accept");
        assert_eq!(hinted(HINT_CANCEL, b"Back"), b"\x11 Back");
        assert_eq!(hinted(HINT_EXAMINE, b"Examine"), b"\x12 Examine");
        assert_eq!(hinted(0x79, b"x"), b"\x13 x");
        assert_eq!(hinted(0x64, b"x"), b"\x14 x");
        assert_eq!(hinted(0x63, b"x"), b"x");
    }

    #[test]
    fn keys_39_and_3a_are_the_lists_up_and_down() {
        // (cases 0x39 and 0x3a): virtual method of the shown description box with 0x31 / 0x32.
        assert_eq!(list_key(0x39), Some(0x31));
        assert_eq!(list_key(0x3a), Some(0x32));
        assert_eq!(list_key(0x31), None);
    }

    #[test]
    fn the_questions_carry_the_limit_in_custom_token_zero() {
        assert_eq!(with_token(b"Over <CUSTOM0> costs. Go on?", 250), b"Over 250 costs. Go on?");
        assert_eq!(with_token(b"No token", 50), b"No token");
    }

    #[test]
    fn the_chemical_row_scans_compare_the_labels_the_reader_assigns() {
        assert!(type_match(b"G_I_MEDPAC01", b"G_I_MEDPAC01"));
        assert!(!type_match(b"G_I_MEDPAC01", b"g_i_medpac01"));
        assert!(!type_match(b"", b"x") && !type_match(b"x", b"") && type_match(b"", b""));
        let row = |label: Option<&'static str>, group: &'static str| -> Row { vec![("label", label), ("group", Some(group))] };
        let t = Table(vec![row(Some("a"), "0"), row(Some("b"), "5"), row(None, "1"), row(Some("c"), "0")]);
        let mut label = Vec::new();
        assert!(excluded_by_row(&t, b"b", &mut label));
        assert_eq!(label, b"c", "the scan went on to the last row");
        assert!(!excluded_by_row(&t, b"zz", &mut label));
        // The row without a label is "", in either scan: an empty tag finds it, a tag with text does not.
        let mut label = Vec::new();
        assert!(lab_row_matches(&t, b"a", &mut label));
        let mut label = b"stale".to_vec();
        assert!(!lab_row_matches(&t, b"b", &mut label), "the first hit is group 5: no recipe");
        assert_eq!(label, b"b");
        let mut label = Vec::new();
        assert!(lab_row_matches(&t, b"", &mut label), "row 2 (no label, group 1) is the empty tag's");
        assert!(excluded_by_row(&t, b"", &mut label));
        let t = Table(vec![row(Some("a"), "0"), row(Some("b"), "0")]);
        assert!(!lab_row_matches(&t, b"", &mut Vec::new()) && !excluded_by_row(&t, b"", &mut Vec::new()), "no empty label: an empty tag matches nothing");
        // A missing group cell leaves the int at 0: a recipe.
        let t = Table(vec![vec![("label", Some("m"))]]);
        assert!(lab_row_matches(&t, b"m", &mut Vec::new()));
    }

    #[test]
    fn a_recipes_entry_is_listed_unless_a_missing_cell_ends_it() {
        // / : a missing label before the match ends the function (the entry is not listed)
        // as does a missing base_skill or skill of the matched row; no match lists the entry as it was.
        let mut spike = item_row("g_i_progspike01", "4", "5", "0", "0", "0");
        spike[6] = ("overridetag", Some("K_COMPUTER_SPIKE"));
        let t = Table(vec![item_row("u_r_targ_01", "1", "4", "0", "0", "3"), spike]);
        assert_eq!(recipe_entry(Bench::Components, &t, b"U_R_TARG_01"), RecipeEntry::Row { row: 0, skill: 3, need: 4 });
        assert_eq!(recipe_entry(Bench::Components, &t, b"k_computer_spike"), RecipeEntry::Row { row: 1, skill: 0, need: 5 });
        assert_eq!(recipe_entry(Bench::Components, &t, b"nothing"), RecipeEntry::NoRow);
        let mut nameless = item_row("x", "1", "4", "0", "0", "3");
        nameless[0] = ("label", None);
        let t = Table(vec![item_row("a", "1", "4", "0", "0", "3"), nameless, item_row("c", "1", "4", "0", "0", "3")]);
        assert_eq!(recipe_entry(Bench::Components, &t, b"a"), RecipeEntry::Row { row: 0, skill: 3, need: 4 });
        assert_eq!(recipe_entry(Bench::Components, &t, b"c"), RecipeEntry::Ended);
        let mut no_skill = item_row("d", "1", "4", "0", "0", "3");
        no_skill[2] = ("skill", None);
        assert_eq!(recipe_entry(Bench::Components, &Table(vec![no_skill]), b"d"), RecipeEntry::Ended);
    }
}
