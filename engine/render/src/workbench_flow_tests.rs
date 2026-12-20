use super::*;
use std::collections::BTreeMap;
use tsl_items::create::{self, Bench, BreakFacts, Cells, Character, RecipeEntry, StockLabel};
use tsl_net::client::world_host::Recording;
use tsl_sim::bench::Sheet;
use tsl_world::c2da::C2da;

const MANAGER: u32 = 0x1000;
const CLIENT: u32 = 0x1100;
const SERVER: u32 = 0x1200;
const RULES_BLOCK: u32 = 0x1300;
const TWO_DAS: u32 = 0x1400;
const P: u32 = 0x10_0000;
const STORE: u32 = 0x20_0000;
const REPO: u32 = 0x21_0000;
const CREATURE: u32 = 0x30_0000;
const STATS: u32 = 0x31_0000;
const C2DA: u32 = 0x40_0000;
const ENTRY: u32 = 0x51_0000;
const ITEM: u32 = 0x88_0000;

/// A recording host whose C2DA readers answer from `tables` (by the C2DA's address), GetSkillRank by the skill,
/// ItemListGetItem by the index, and the calls in `by_item` by (function, `this`).
struct Host {
    r: Recording,
    tables: BTreeMap<u32, C2da>,
    ranks: BTreeMap<u32, u32>,
    items: Vec<u32>,
    by_item: BTreeMap<(u32, u32), u32>,
}

impl Host {
    fn new() -> Host {
        let mut r = Recording::new();
        r.poke(APP_MANAGER, MANAGER);
        r.poke(MANAGER + 4, CLIENT);
        r.poke(MANAGER + 8, SERVER);
        r.poke(RULES, RULES_BLOCK);
        r.poke(RULES_BLOCK + 0x130, TWO_DAS);
        r.answer(c::PLAYER_CREATURE_ID, &[7]);
        r.answer(c::CREATURE_BY_ID, &[CREATURE]);
        r.poke(CREATURE + 0x1198, STATS);
        // The colour globals hold their own addresses, so a colour argument names its global.
        for g in [CHOSEN, ACCENT, ACCENT_DARK, LOCKED, RED] {
            for i in 0..3 {
                r.poke(g + 4 * i, g + 4 * i);
            }
        }
        Host { r, tables: BTreeMap::new(), ranks: BTreeMap::new(), items: Vec::new(), by_item: BTreeMap::new() }
    }

    fn table(&mut self, global: u32, table: C2da) {
        self.r.poke(C2DA + 0x24, table.rows() as u32);
        self.r.poke(TWO_DAS + global, C2DA);
        self.tables.insert(C2DA, table);
    }

    fn calls_to(&self, f: u32) -> Vec<Vec<Arg>> {
        self.r.calls.iter().filter(|c| c.0 == f).map(|c| c.2.clone()).collect()
    }

    fn calls_on(&self, f: u32, this: u32) -> Vec<Vec<Arg>> {
        self.r.calls.iter().filter(|c| c.0 == f && c.1 == this).map(|c| c.2.clone()).collect()
    }
}

fn int(a: &Arg) -> u32 {
    match a {
        Arg::Int(v) => *v,
        _ => panic!("{a:?}"),
    }
}

fn text_of(a: &Arg) -> Vec<u8> {
    match a {
        Arg::Text(t) => t.clone(),
        _ => panic!("{a:?}"),
    }
}

fn row_column(args: &[Arg]) -> (i32, Vec<u8>) {
    let column = match args.get(1) {
        Some(Arg::Text(t)) => t.clone(),
        _ => Vec::new(),
    };
    (int(&args[0]) as i32, column)
}

impl WorldHost for Host {
    fn read(&mut self, at: u32) -> u32 {
        self.r.read(at)
    }
    fn read_word(&mut self, at: u32) -> u16 {
        self.r.read_word(at)
    }
    fn read_byte(&mut self, at: u32) -> u8 {
        self.r.read_byte(at)
    }
    fn write(&mut self, at: u32, value: u32) {
        self.r.write(at, value)
    }
    fn write_word(&mut self, at: u32, value: u16) {
        self.r.write_word(at, value)
    }
    fn write_byte(&mut self, at: u32, value: u8) {
        self.r.write_byte(at, value)
    }
    fn text(&mut self, at: u32) -> Vec<u8> {
        self.r.text(at)
    }
    fn set_text(&mut self, at: u32, text: &[u8]) {
        self.r.set_text(at, text)
    }
    fn call(&mut self, f: u32, this: u32, args: &[Arg]) -> u32 {
        let first = match args.first() {
            Some(Arg::Int(v)) => *v,
            _ => 0,
        };
        let answer = match f {
            c::SKILL_RANK => Some(self.ranks.get(&(first & 0xff)).copied().unwrap_or(0)),
            c::ITEM_AT => Some(self.items.get(first as usize).copied().unwrap_or(0)),
            _ => self.by_item.get(&(f, this)).copied(),
        };
        match answer {
            Some(v) => {
                self.r.calls.push((f, this, args.to_vec()));
                v
            }
            None => self.r.call(f, this, args),
        }
    }
    fn call_float(&mut self, f: u32, this: u32, args: &[Arg]) -> f32 {
        self.r.call_float(f, this, args)
    }
    fn call_string(&mut self, f: u32, this: u32, args: &[Arg]) -> (u32, Vec<u8>) {
        if f == c::STRING_ENTRY
            && let Some(t) = self.tables.get(&this)
        {
            self.r.calls.push((f, this, args.to_vec()));
            let (row, column) = row_column(args);
            let (text, found) = t.string_entry(row, &column);
            return (u32::from(found), text);
        }
        self.r.call_string(f, this, args)
    }
    fn message(&mut self) -> u32 {
        self.r.message()
    }
    fn call_out(&mut self, f: u32, this: u32, args: &[Arg], local: &mut u32) -> u32 {
        if f == c::INT_ENTRY
            && let Some(t) = self.tables.get(&this)
        {
            self.r.calls.push((f, this, args.to_vec()));
            let (row, column) = row_column(args);
            let (value, found) = t.int_entry(row, &column);
            if let Some(v) = value {
                *local = v as u32;
            }
            return u32::from(found);
        }
        self.r.call_out(f, this, args, local)
    }
    fn call_resref(&mut self, f: u32, this: u32, args: &[Arg]) -> (u32, [u8; 16]) {
        self.r.call_resref(f, this, args)
    }
    fn loc_text(&mut self, loc: &tsl_net::loc::LocWire) -> Vec<u8> {
        self.r.loc_text(loc)
    }
}

struct Rng(u32);

impl Rng {
    fn next(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }
    fn pick<T: Copy>(&mut self, v: &[T]) -> T {
        v[self.next() as usize % v.len()]
    }
    fn chance(&mut self, n: u32) -> bool {
        self.next().is_multiple_of(n)
    }
}

/// Tags the random tables and items share (cases mixed: CompareNoCase and `==` see both).
const TAGS: [&str; 8] = ["g_i_medeqpmnt01", "G_I_MEDEQPMNT01", "u_r_targ_01", "g_w_sonicdet02", "g_i_trapkit001", "hkpart01", "x", "a_b"];

/// A random 2DA text with the creation tables' columns (now and then one left out, cells `****`).
fn random_table(r: &mut Rng, chemical: bool) -> Vec<u8> {
    let mut columns: Vec<&str> = if chemical { vec!["label", "skillLevel", "group", "base_skill"] } else { vec!["label", "skill", "group", "level", "align", "base_skill", "OverrideTag"] };
    if r.chance(6) {
        let k = r.next() as usize % columns.len();
        columns.remove(k);
    }
    let mut text = format!("2DA V2.0\n\n{}\n", columns.join(" "));
    for i in 0..r.next() % 9 {
        text.push_str(&i.to_string());
        for &col in &columns {
            let cell = if r.chance(9) {
                "****".to_string()
            } else {
                match col {
                    "label" => r.pick(&TAGS).to_string(),
                    "OverrideTag" => {
                        if r.chance(2) {
                            "****".to_string()
                        } else {
                            r.pick(&TAGS).to_string()
                        }
                    }
                    "group" => r.pick(&[0u32, 1, 2, 3, 4, 5]).to_string(),
                    "align" => r.pick(&[0u32, 0, 1, 2, 3]).to_string(),
                    "level" => r.pick(&[0u32, 0, 3, 9, 20]).to_string(),
                    "base_skill" => r.pick(&[3u32, 5, 6, 7, 0x105]).to_string(),
                    _ => (r.next() % 30).to_string(),
                }
            };
            text.push(' ');
            text.push_str(&cell);
        }
        text.push('\n');
    }
    text.into_bytes()
}

/// The install's 2DA (the override's copy first), None without the install.
fn install_2da(name: &str) -> Option<Vec<u8>> {
    let game = crate::steam_install()?;
    if let Ok(b) = std::fs::read(game.join("override").join(format!("{name}.2da"))) {
        return Some(b);
    }
    tsl_formats::Install::open(&game).ok()?.bif_resource(name, tsl_formats::ResType(2017)).ok().flatten()
}

/// The tables a test runs over: the install's (when found) and `n` random ones.
fn tables(r: &mut Rng, chemical: bool, n: usize) -> Vec<Vec<u8>> {
    let mut out: Vec<Vec<u8>> = install_2da(if chemical { "chemicalcreate" } else { "itemcreate" }).into_iter().filter(|b| C2da::load(b).is_ok()).collect();
    out.extend((0..n).map(|_| random_table(r, chemical)));
    out
}

fn sheet(text: &[u8]) -> Sheet {
    Sheet(C2da::load(text).expect("a 2DA"))
}

fn ranks(r: &mut Rng) -> BTreeMap<u32, u32> {
    [3u32, 5, 6, 7].iter().map(|&s| (s, r.pick(&[0u32, 2, 4, 10, 20, 0xf8, 0x80, 0x7f]))).collect()
}

/// The twelve DWORDs is given for four colour globals (each global holds its own address here).
fn colour_args(colours: [u32; 4]) -> Vec<Arg> {
    colours.iter().flat_map(|&g| (0..3).map(move |i| Arg::Int(g + 4 * i))).collect()
}

/// and against create.rs's component_rows and chemical_rows: the templates loaded (in table
/// order) are the rows the scan keeps, and the list is built unless the scan stopped on a missing cell.
#[test]
fn the_recipe_scans_match_flow() {
    let mut rng = Rng(0x008d_26b0);
    let mut compared = 0;
    for chemical in [false, true] {
        let l = if chemical { &LAB } else { &WORKBENCH };
        for text in tables(&mut rng, chemical, 80) {
            for category in 0..l.category_count {
                for _ in 0..3 {
                    let level = rng.pick(&[1u32, 3, 9, 20, 0x110]);
                    let good_evil = rng.pick(&[0u16, 40, 41, 59, 60, 100, 0xfff0]);
                    let ranks = ranks(&mut rng);
                    let mut h = Host::new();
                    h.table(if chemical { 0x140 } else { 0x13c }, C2da::load(&text).unwrap());
                    h.ranks = ranks.clone();
                    h.r.poke(P + l.store, STORE);
                    h.r.poke(STORE + 0x270, REPO);
                    h.r.poke(P + l.category, category);
                    h.r.answer(c::LEVEL, &[level]);
                    h.r.write_word(STATS + 0x18a, good_evil);
                    h.r.answer(c::NEW, &[0x60_0000]);
                    h.r.answer(c::ITEM, &[0x61_0000]);
                    if chemical { chem_recipes(&mut h, P) } else { recipes(&mut h, P) }
                    let loaded: Vec<[u8; 16]> = h.calls_to(c::LOAD_TEMPLATE).iter().map(|a| if let Arg::ResRef(r) = a[0] { r } else { [0; 16] }).collect();
                    let listed = !h.calls_to(if chemical { f::LAB_FILL_CREATE } else { f::FILL_CREATE }).is_empty();
                    let s = sheet(&text);
                    let rank = |k: u8| ranks.get(&u32::from(k)).copied().unwrap_or(0) as u8 as i8;
                    let who = Character { level: level as u8, good_evil: good_evil as i16, rank: &rank };
                    let scan = if chemical { create::chemical_rows(&s, category as i32, &who) } else { create::component_rows(&s, category as i32, &who) };
                    let want: Vec<[u8; 16]> = scan.rows.iter().map(|&row| resref(&s.assigned(row, "label"))).collect();
                    let what = format!("{} category {category}, level {level:#x}, good/evil {good_evil}, ranks {ranks:?}:\n{}", if chemical { "lab station" } else { "workbench" }, String::from_utf8_lossy(&text));
                    assert_eq!(loaded, want, "{what}");
                    assert_eq!(listed, !scan.aborted, "{what}");
                    compared += 1;
                }
            }
        }
    }
    assert!(compared > 1000, "{compared}");
}

#[test]
fn a_recipes_entry_matches_flow() {
    let mut rng = Rng(0x008d_3900);
    let mut compared = 0;
    for chemical in [false, true] {
        let bench = if chemical { Bench::Chemicals } else { Bench::Components };
        for text in tables(&mut rng, chemical, 60) {
            let s = sheet(&text);
            let mut tags: Vec<Vec<u8>> = TAGS.iter().map(|t| t.as_bytes().to_vec()).collect();
            tags.push(Vec::new());
            for row in 0..s.rows().min(40) {
                for column in ["label", "OverrideTag"] {
                    let t = s.assigned(row, column);
                    tags.push(t.to_ascii_uppercase());
                    tags.push(t);
                }
            }
            tags.sort();
            tags.dedup();
            for tag in tags {
                let ranks = ranks(&mut rng);
                let mut h = Host::new();
                h.table(if chemical { 0x140 } else { 0x13c }, C2da::load(&text).unwrap());
                h.ranks = ranks.clone();
                h.r.answer(c::NEW, &[0x50_0000]);
                h.r.answer(c::STORE_ENTRY, &[ENTRY]);
                let (index_at, list_at) = (0x70_0000, 0x71_0000);
                if chemical { chem_entry(&mut h, P, index_at, list_at, 9, 0, &tag) } else { entry(&mut h, P, index_at, list_at, 9, 0, &tag) };
                let filled = !h.calls_to(c::ENTRY_FILL).is_empty();
                let coloured = h.calls_to(c::ENTRY_COLOURS);
                let what = format!("{bench:?} tag {:?}:\n{}", String::from_utf8_lossy(&tag), String::from_utf8_lossy(&text));
                match create::recipe_entry(bench, &s, &tag) {
                    RecipeEntry::Ended => assert!(!filled && h.r.read(index_at) == 0, "{what}"),
                    RecipeEntry::NoRow => assert!(filled && coloured.is_empty() && h.r.read(index_at) == 1, "{what}"),
                    RecipeEntry::Row { row, skill, need } => {
                        let rank = ranks.get(&u32::from(skill)).copied().unwrap_or(0) as u8 as i8;
                        let craftable = create::craftable(need, rank);
                        assert!(filled && coloured.len() == 1, "{what}");
                        assert_eq!((h.r.read(ENTRY + 0x3b0) as usize, h.r.read(ENTRY + 0x3b4) != 0), (row, craftable), "{what}");
                        assert_eq!(coloured[0], colour_args(if craftable { CRAFTABLE_COLOURS } else { LOCKED_COLOURS }), "{what}");
                    }
                }
                compared += 1;
            }
        }
    }
    assert!(compared > 500, "{compared}");
}

fn tagged_items(h: &mut Host, rng: &mut Rng, tags: &[Vec<u8>], n: u32) -> Vec<(u32, Vec<u8>, bool)> {
    let mut out = Vec::new();
    for i in 0..n {
        let item = 0x80_0000 + i * 0x1000;
        let tag = tags[rng.next() as usize % tags.len()].clone();
        let plot = rng.chance(5);
        h.r.texts.insert(item + 0x28, tag.clone());
        h.r.poke(item + 0x10c, u32::from(plot));
        h.r.poke(item + 0x14, 100 + i);
        out.push((item, tag, plot));
    }
    h.items = out.iter().map(|x| x.0).collect();
    h.r.answer(c::REPOSITORY, &[REPO]);
    h.r.poke(REPO + 0x10, n);
    out
}

/// (the workbench's break down list: the items no chemical row's label equals, filtered) and
/// (the lab station's: the items a row's label equals and whose first such row is not group 5, by
/// StorePanelSort) against create.rs's excluded_by_row, lab_row_matches and chemical_break_order.
#[test]
fn the_break_lists_match_flow() {
    let mut rng = Rng(0x008d_2ff0);
    let mut compared = 0;
    for text in tables(&mut rng, true, 80) {
        let s = sheet(&text);
        let mut tags: Vec<Vec<u8>> = TAGS.iter().map(|t| t.as_bytes().to_vec()).collect();
        tags.push(Vec::new());
        tags.extend((0..s.rows().min(20)).map(|row| s.assigned(row, "label")));
        for _ in 0..4 {
            let n = rng.next() % 7;
            // The workbench.
            let mut h = Host::new();
            h.table(0x140, C2da::load(&text).unwrap());
            let items = tagged_items(&mut h, &mut rng, &tags, n);
            h.r.answer(f::FILTER, &[1]);
            break_list(&mut h, P);
            let filtered: Vec<u32> = h.calls_to(f::FILTER).iter().map(|a| int(&a[0])).collect();
            let mut label = Vec::new();
            let want: Vec<u32> = items.iter().filter(|(_, tag, plot)| !create::excluded_by_row(&s, tag, &mut label) && !plot).map(|x| x.0).collect();
            assert_eq!(filtered, want, "{items:?}:\n{}", String::from_utf8_lossy(&text));
            // The lab station.
            let mut h = Host::new();
            h.table(0x140, C2da::load(&text).unwrap());
            let items = tagged_items(&mut h, &mut rng, &tags, n);
            let mut listed = Vec::new();
            for (i, (item, tag, plot)) in items.iter().enumerate() {
                let base = 0x90_0000 + i as u32 * 0x100;
                let sort = rng.pick(&[0u8, 0, 1, 2, 3, 7]);
                let cost = rng.pick(&[0u32, 5, 5, 5]);
                h.r.write_byte(base + 0x30, sort);
                h.by_item.insert((c::BASE_ITEM, *item), base);
                h.by_item.insert((c::COST, *item), cost);
                let mut label = Vec::new();
                listed.push((sort, !plot && create::lab_row_matches(&s, tag, &mut label) && cost != 0));
            }
            chem_break_list(&mut h, P);
            let order: Vec<u32> = h.calls_to(LAB.entry_f).iter().map(|a| int(&a[2])).collect();
            let want: Vec<u32> = create::chemical_break_order(&listed).into_iter().map(|i| 100 + i as u32).collect();
            assert_eq!(order, want, "{items:?} {listed:?}:\n{}", String::from_utf8_lossy(&text));
            compared += 2;
        }
    }
    assert!(compared > 500, "{compared}");
}

/// against create.rs's mode_accepts over every mode, the base item's slots and type, the cost and the
/// client creature's two answers.
#[test]
fn the_break_filter_is_the_flow() {
    let mut compared = 0;
    for mode in [0u32, 1, 2, 3, 4, 5, 0xffff_ffff] {
        for slots in [0u32, 0x10, 0x20, 0x2, 0x80, 0x78b, 0x400, 0x1] {
            for item_type in [0x18u8, 0x17, 0] {
                for cost in [0u32, 5] {
                    for (client, usable, now) in [(0u32, 1u32, 1u32), (0x77, 0, 1), (0x77, 1, 0), (0x77, 1, 1)] {
                        let mut h = Host::new();
                        let base = 0x90_0000;
                        h.r.poke(P + 0x3ee8, mode);
                        h.r.poke(base + 4, slots);
                        h.r.write_byte(base + 0xac, item_type);
                        h.r.answer(c::BASE_ITEM, &[base]);
                        h.r.answer(c::COST, &[cost]);
                        h.r.answer(c::CLIENT_CREATURE, &[client]);
                        h.r.answer(c::CLIENT_USABLE, &[usable]);
                        h.r.answer(c::USABLE_NOW, &[now]);
                        let keep = filter(&mut h, P, ITEM, CREATURE, 0) != 0;
                        let facts = BreakFacts { slots, item_type, has_cost: cost != 0, leader_uses: (client != 0).then_some(usable != 0 && now != 0) };
                        assert_eq!(keep, create::mode_accepts(mode, &facts), "mode {mode:#x}, slots {slots:#x}, type {item_type:#x}, cost {cost}, client {client:#x} {usable} {now}");
                        compared += 1;
                    }
                }
            }
        }
    }
    assert_eq!(compared, 7 * 8 * 3 * 2 * 4);
}

#[test]
fn the_values_ratios_and_yields_match_flow() {
    for (l, bench) in [(&WORKBENCH, Bench::Components), (&LAB, Bench::Chemicals)] {
        for cost in [0u32, 1, 2, 3, 19, 20, 21, 39, 40, 399, 0x7fff_ffff, u32::MAX] {
            let mut h = Host::new();
            h.r.answer(c::COST, &[cost]);
            assert_eq!(value(&mut h, l, ITEM), bench.value(cost), "{bench:?} cost {cost}");
        }
        assert_eq!(value(&mut Host::new(), l, 0), 0, "no item: 0");
        for rank in 0..=255u32 {
            let mut h = Host::new();
            h.ranks.insert(if l.lab { 7 } else { 5 }, rank);
            if l.lab { lab_ctor(&mut h, P, 0x5000, INVALID) } else { workbench_ctor(&mut h, P, 0x5000, 0x22) };
            let ratio = h.r.read(P + l.ratio);
            assert_eq!(ratio, create::skill_ratio(rank as u8 as i8).to_bits(), "{bench:?} rank {rank}");
            for v in [0u32, 1, 2, 7, 19, 20, 99, 1000, 0x0ccc_cccc] {
                let mut h = Host::new();
                h.r.answer(c::REPOSITORY, &[REPO]);
                h.r.answer(l.value, &[v]);
                h.r.poke(P + l.ratio, ratio);
                break_down(&mut h, l, P, ITEM);
                assert_eq!(h.r.read(P + l.stock) as i32, create::break_down_yield(v, f32::from_bits(ratio)), "{bench:?} value {v}, rank {rank}");
            }
        }
    }
}

/// / strrefs (the title, Accept, Examine, the cost label) and key glyphs against
/// create.rs's view_strings and hints.
#[test]
fn the_views_strings_match_flow() {
    for create_view in [true, false] {
        let mut h = Host::new();
        view(&mut h, P, create_view);
        let strref = |h: &Host, at: u32| h.calls_on(c::SET_STRREF, P + at).last().map(|a| int(&a[0]));
        let v = create::view_strings(Bench::Components, create_view);
        assert_eq!(strref(&h, TITLE_TEXT), Some(v.title));
        assert_eq!(strref(&h, ACCEPT_TEXT), Some(v.accept));
        assert_eq!(strref(&h, EXAMINE_TEXT), Some(v.examine));
        assert_eq!(strref(&h, COST_TEXT), Some(v.cost));
        let glyphs: Vec<(u32, u32)> = h.calls_to(c::GLYPH).iter().map(|a| (int(&a[0]), int(&a[1]))).collect();
        assert_eq!(glyphs, [(P + BTN_ACCEPT, u32::from(create::HINT_ACCEPT)), (P + BTN_EXAMINE, u32::from(create::HINT_EXAMINE))]);
    }
    assert_eq!(KEY_CANCEL, u32::from(create::HINT_CANCEL));
}

/// / against create.rs's skill_line, requirement_text, break_down_yield and stock_label: the
/// create view's skill line (with and without a player creature), the requirement before the description (the
/// workbench's tokens parsed, the lab station's as the item gives it), the break down view's yield, the stock label.
#[test]
fn the_focused_entrys_texts_match_flow() {
    let mut rng = Rng(0x008d_50e0);
    for (l, chemical) in [(&WORKBENCH, false), (&LAB, true)] {
        let table: &[u8] = if chemical { b"2DA V2.0\n\nlabel skillLevel group base_skill\n0 a 12 0 7\n" } else { b"2DA V2.0\n\nlabel skill group level align base_skill\n0 a 12 1 0 0 5\n" };
        let (skill_text, cost_text, stock_text) = if chemical { (0xe44, 0x244c, 0x26dc) } else { (RELATEDSKILL_TEXT, COST_VALUE_TEXT, STOCK_VALUE_TEXT) };
        for k in 0..300 {
            let create_view = rng.chance(2);
            let creature = !rng.chance(5);
            let repository = !rng.chance(5);
            let rank = rng.pick(&[0u32, 3, 12, 30, 0xff]);
            let v = rng.pick(&[1u32, 7, 100]);
            let held = rng.pick(&[0u32, 2, 0xffff_ffff]);
            let infinite = rng.chance(3);
            let stack = rng.pick(&[1u32, 4]);
            let worn = [rng.pick(&[0u32, 1]), rng.pick(&[0u32, 2])];
            let ratio = create::skill_ratio(rng.pick(&[0i8, 5, 10, 20])).to_bits();
            let mut h = Host::new();
            h.table(if chemical { 0x140 } else { 0x13c }, C2da::load(table).unwrap());
            h.ranks.insert(if chemical { 7 } else { 5 }, rank);
            if !creature {
                h.r.answer(c::CREATURE_BY_ID, &[0]);
            }
            h.r.answer(c::REPOSITORY, &[if repository { REPO } else { 0 }]);
            h.r.poke(ENTRY + 0x50, 1);
            h.r.poke(ENTRY + 0x3b4, u32::from(rng.chance(2)));
            h.r.answer(c::ITEM_BY_ID, &[ITEM]);
            h.r.poke(P + l.create_list + 0x48, if create_view { 2 } else { 0 });
            h.r.poke(P + l.ratio, ratio);
            h.r.answer(l.value, &[v]);
            h.r.poke(ITEM + 0x2c8, if infinite { 4 } else { 0 });
            h.r.poke(ITEM + 0x2cc, stack);
            h.r.answer(c::HELD, &[held]);
            h.r.answer(c::CHARACTER, &[0x66, 0, 0x67]);
            h.r.answer(c::WORN, &worn);
            h.r.strings.insert(c::NAME_TEXT, b"Repair".to_vec());
            h.r.strings.insert(c::DESCRIPTION, b"Heals <CUSTOM0>.".to_vec());
            h.r.strings.insert(c::PARSE, b"Heals 5.".to_vec());
            h.r.strings.insert(c::SIMPLE_STRING, b"Requires:".to_vec());
            if chemical { lab_describe(&mut h, P, ENTRY) } else { describe(&mut h, P, ENTRY) }
            let set = |h: &Host, at: u32| h.calls_on(c::SET_TEXT, P + at).last().map(|a| text_of(&a[0]));
            let what = format!("{} case {k}", if chemical { "lab station" } else { "workbench" });
            let description: &[u8] = if chemical { b"Heals <CUSTOM0>." } else { b"Heals 5." };
            assert_eq!(h.calls_to(c::PARSE).is_empty(), chemical, "{what}: only the workbench parses the tokens");
            let boxed = h.calls_to(if chemical { f::LAB_DESCRIPTION_BOX } else { f::DESCRIPTION_BOX }).first().map(|a| text_of(&a[0]));
            if create_view {
                assert_eq!(set(&h, cost_text), Some(v.to_string().into_bytes()), "{what}");
                let rank = if creature { i32::from(rank as u8 as i8) } else { -1 };
                assert_eq!(set(&h, skill_text), Some(create::skill_line(b"Repair", rank)), "{what}");
                assert_eq!(boxed, Some(create::requirement_text(b"Requires:", b"Repair", 12, description)), "{what}");
            } else {
                assert_eq!(set(&h, cost_text), Some(create::break_down_yield(v, f32::from_bits(ratio)).to_string().into_bytes()), "{what}");
                assert_eq!(boxed, Some(description.to_vec()), "{what}");
            }
            let worn_total = (worn[0] + worn[1]) as i32;
            let (got, want) = match create::stock_label(create_view, creature && repository, infinite, stack, held as i32, worn_total) {
                StockLabel::Number(n) => (set(&h, stock_text), n.to_string().into_bytes()),
                StockLabel::Strref(s) => (h.calls_on(c::SET_STRREF, P + stock_text).last().map(|a| int(&a[0]).to_string().into_bytes()), s.to_string().into_bytes()),
            };
            assert_eq!(got, Some(want), "{what}");
        }
    }
}

/// The constructor facts the viewer reads: the loads without the repeated tag, and the category and filter buttons by
/// the each constructor stores (the standalone flow' recordings): chemical_p's mines are category 2, its grenades 3.
#[test]
fn the_buttons_slots_are_the_constructors() {
    for l in [&WORKBENCH, &LAB] {
        let mut h = Host::new();
        if l.lab { lab_ctor(&mut h, P, 0x5000, INVALID) } else { workbench_ctor(&mut h, P, 0x5000, 0x22) };
        let loaded: Vec<(u32, Vec<u8>)> = h.calls_to(c::LOAD).iter().map(|a| (int(&a[0]) - P, text_of(&a[1]))).collect();
        let mut tags: Vec<&[u8]> = Vec::new();
        for (_, t) in &loaded {
            if !tags.contains(&t.as_slice()) {
                tags.push(t);
            }
        }
        assert_eq!(tags, loads(l).iter().map(|t| t.as_bytes()).collect::<Vec<_>>());
        for (slot, tag) in category_tags(l).iter().enumerate() {
            let at = l.categories + slot as u32 * 0x1d0;
            assert!(loaded.contains(&(at, tag.as_bytes().to_vec())), "{tag} at +{at:#x}");
            assert_eq!(h.r.read(P + at + 0x5c), slot as u32, "{tag}'s");
        }
    }
    assert_eq!(category_tags(&LAB), ["BTN_CREATE_HEALTH", "BTN_CREATE_STIMS", "BTN_CREATE_MINES", "BTN_CREATE_GRENADES"]);
    assert_eq!(category_tags(&WORKBENCH), ["BTN_CREATE_ARMOR", "BTN_CREATE_RANGED", "BTN_CREATE_MELEE", "BTN_CREATE_LIGHTSABER", "BTN_CREATE_MISC"]);
    assert_eq!(filter_tags(), create::BREAK_MODES);
    assert_eq!(loads(&LAB).len(), 24);
    assert_eq!(loads(&WORKBENCH).len(), 30);
}
