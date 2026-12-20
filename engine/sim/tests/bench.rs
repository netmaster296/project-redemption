use std::path::PathBuf;

use tsl_items::create::{self, Bench};
use tsl_sim::bench::*;
use tsl_sim::script::{Lenient, Runner};
use tsl_sim::server::Server;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn runner() -> Option<Runner> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join("301NAR-party");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or 301NAR-party test save; skipped");
        return None;
    }
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(Server::load_save(&game, &save).unwrap(), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    Some(r)
}

#[test]
fn the_recipe_lists_follow_the_rank_and_the_category() {
    let Some(mut r) = runner() else { return };
    let who = r.server.party.controlled_creature();
    let sheet = load_sheet(&r, Bench::Components).expect("itemcreate.2da");
    let mut total = 0;
    for category in 0..5 {
        let (list, aborted) = recipes(&mut r, Bench::Components, &sheet, category, who);
        assert!(!aborted, "itemcreate.2da has every cell");
        for rec in &list {
            let row = rec.row.expect("every listed template is a row's label");
            let need = create::Cells::int(&sheet, row, "skill").unwrap();
            let skill = create::Cells::int(&sheet, row, "base_skill").unwrap() as u8;
            // Listed: rank + 8 reaches it; craftable: rank reaches it.
            // (GetSkillRank(skill, 0, 0):,.)
            let rank = skill_rank(&mut r, who, skill);
            assert!(need <= i32::from(rank) + 8);
            assert_eq!(rec.craftable, need <= i32::from(rank));
            assert_eq!(create::Cells::int(&sheet, row, "group"), Some(category));
        }
        total += list.len();
    }
    eprintln!("component recipes listed over the five categories: {total}");
    let sheet = load_sheet(&r, Bench::Chemicals).expect("chemicalcreate.2da");
    let (list, aborted) = recipes(&mut r, Bench::Chemicals, &sheet, 0, who);
    assert!(!aborted);
    eprintln!("chemical recipes in group 0: {}", list.len());
}

#[test]
fn a_break_down_pays_the_yield_and_takes_one_item() {
    let Some(mut r) = runner() else { return };
    let who = r.server.party.controlled_creature();
    let list = break_list(&mut r, Bench::Components, 0, who);
    let Some(item) = list.first().cloned() else {
        eprintln!("the party carries nothing to break down; skipped");
        return;
    };
    let id = item.object.id.0;
    let before = stock(&r, Bench::Components, who);
    let count = r.server.party.items.len();
    let stack = r.server.party.items.iter().find(|i| i.object.id.0 == id).unwrap().stack_size;
    let q = quote_break(&mut r, Bench::Components, who, &item);
    // The yield is the truncated product, one at the least.
    let expect = ((f64::from(Bench::Components.value(item.cost(1.0))) * f64::from(q.ratio)) as i32).max(1);
    assert_eq!(q.pays, expect);
    assert_eq!(break_down(&mut r, Bench::Components, who, id), Some(expect));
    assert_eq!(stock(&r, Bench::Components, who), before + expect);
    if stack > 1 {
        assert_eq!(r.server.party.items.iter().find(|i| i.object.id.0 == id).unwrap().stack_size, stack - 1);
    } else {
        assert_eq!(r.server.party.items.len(), count - 1);
    }
}

#[test]
fn a_creation_costs_the_value_and_adds_the_item() {
    let Some(mut r) = runner() else { return };
    let who = r.server.party.controlled_creature();
    let sheet = load_sheet(&r, Bench::Components).unwrap();
    let (list, _) = recipes(&mut r, Bench::Components, &sheet, 4, who);
    let Some(rec) = list.iter().find(|x| x.craftable).cloned() else {
        eprintln!("no craftable misc recipe; skipped");
        return;
    };
    set_stock(&mut r, Bench::Components, who, 1000);
    let cost = Bench::Components.value(rec.item.cost(1.0)) as i32;
    let made = create_item(&mut r, Bench::Components, who, &rec).expect("created");
    assert_eq!(stock(&r, Bench::Components, who), 1000 - cost);
    let held = r.server.party.items.iter().any(|i| i.object.id.0 == made || i.object.tag.eq_ignore_ascii_case(&rec.item.object.tag));
    assert!(held, "the new item joined the party's inventory");
    // The stock is capped as caps it.
    set_stock(&mut r, Bench::Components, who, i32::MAX);
    assert_eq!(stock(&r, Bench::Components, who), 999_999_999);
}

fn sheet_of(text: &str) -> Sheet {
    Sheet(tsl_world::c2da::C2da::load(text.as_bytes()).expect("a text 2da"))
}

/// -> : the temporary store merges equal templates (same tag, CompareItem equal
/// not infinite: the held item's stack + 1) and refuses a plot item. The template is a real one the
/// install's itemcreate.2da lists; the rows are written here.
#[test]
fn the_temporary_store_merges_equal_templates() {
    let Some(mut r) = runner() else { return };
    let who = r.server.party.controlled_creature();
    let real = load_sheet(&r, Bench::Components).expect("itemcreate.2da");
    let label = (0..create::Cells::rows(&real))
        .find(|&row| create::Cells::int(&real, row, "group") == Some(4) && create::Cells::int(&real, row, "skill") == Some(1))
        .and_then(|row| create::Cells::string(&real, row, "label"))
        .map(|l| String::from_utf8_lossy(&l).into_owned());
    let Some(label) = label else {
        eprintln!("no easy misc recipe in itemcreate.2da; skipped");
        return;
    };
    let text = format!("2DA V2.0\n\n label group skill level align base_skill OverrideTag\n0 {label} 4 0 0 0 5 ****\n1 {label} 4 0 0 0 5 ****\n2 {label} 4 0 0 0 5 ****\n");
    let sheet = sheet_of(&text);
    let (list, aborted) = recipes(&mut r, Bench::Components, &sheet, 4, who);
    assert!(!aborted);
    assert_eq!(list.len(), 1, "three rows of one template are one entry");
    let single = sheet_of(&format!("2DA V2.0\n\n label group skill level align base_skill OverrideTag\n0 {label} 4 0 0 0 5 ****\n"));
    let (one, _) = recipes(&mut r, Bench::Components, &single, 4, who);
    let base = one[0].item.stack_size;
    if one[0].item.flags & 4 == 0 {
        assert_eq!(list[0].item.stack_size, base + 2, "raises the held stack by one per equal template");
    }
}

/// and : the first equal item of the repository (-1 when infinite), and the worn
/// copies of the party's first three in the slots counts.
#[test]
fn the_stock_counts_follow_the_first_equal_item_and_the_worn_slots() {
    let Some(mut r) = runner() else { return };
    let Some(first) = r.server.party.items.first().cloned() else {
        eprintln!("the party carries nothing; skipped");
        return;
    };
    let expect = if first.flags & 4 != 0 { -1 } else { first.stack_size as i32 };
    // The first equal item is the first of the list (an item equals itself).
    assert_eq!(held_in_repository(&r, &first), expect);
    let mut gone = first.clone();
    gone.base_item = 0x7fff;
    assert_eq!(held_in_repository(&r, &gone), 0);
    let mut infinite = r.server.party.items[0].clone();
    infinite.flags |= 4;
    r.server.party.items[0] = infinite.clone();
    assert_eq!(held_in_repository(&r, &infinite), -1);
    // A worn item of one of the first three counts once; moved to a slot the engine skips (0x4000) it does not.
    let who = r.server.party.creatures[0];
    let worn = r.creature_of(who).and_then(|c| c.data.equipment.iter().find(|(slot, _)| create::worn_slot_counted(*slot)).map(|(_, i)| i.clone()));
    if let Some(worn) = worn {
        assert!(worn_copies(&r, &worn) >= 1);
    }
}

/// : a missing label cell keeps the row before's, and an empty string matches every tag
/// (TypeMatch); the excluded 2da is `tutchemcreate` when the screen names a 2da.
#[test]
fn the_break_list_keeps_out_what_a_chemical_row_names() {
    assert!(type_match(b"G_I_MEDPAC01", b"G_I_MEDPAC01"));
    assert!(!type_match(b"G_I_MEDPAC01", b"g_i_medpac01"), "strcmp, not case-blind");
    assert!(!type_match(b"", b"anything") && !type_match(b"anything", b"") && type_match(b"", b""));
    let Some(r) = runner() else { return };
    assert!(excluded_sheet(&r, "").is_some(), "chemicalcreate.2da");
    // The named 2da (ShowUpgradeScreen's override) switches both lists: the recipes to it, the exclusions to tutchemcreate.
    let tut = excluded_sheet(&r, "anything");
    assert_eq!(tut.is_some(), load_named(&r, "tutchemcreate").is_some());
}

/// GetSkillRank(skill, 0, 0) is the stored rank plus the effects, the key ability and the feats
/// : on the party's leader some skill differs from the
/// stored rank, and the break down ratio follows it ( GetSkillRank(5, 0, 0)).
#[test]
fn the_skill_rank_carries_the_bonuses() {
    let Some(mut r) = runner() else { return };
    let who = r.server.party.controlled_creature();
    let differs = (0..8u8).filter(|&s| skill_rank(&mut r, who, s) != rank(&r, who, s)).count();
    assert!(differs > 0, "the ability modifiers and feats add to a skill the leader trained");
    let item = r.server.party.items.first().cloned().expect("the party carries items");
    let q = quote_break(&mut r, Bench::Components, who, &item);
    assert_eq!(q.ratio, create::skill_ratio(skill_rank(&mut r, who, Bench::Components.skill())));
}

#[test]
fn the_useable_filter_asks_strictly_at_the_current_hit_points() {
    let Some(mut r) = runner() else { return };
    let who = r.server.party.controlled_creature();
    let hp = hit_points(&mut r, who).expect("the leader's hit points");
    let Some(medical) = r.server.party.items.iter().find(|i| matches!(tsl_sim::workbench::item_type(&r, i), 0x2d | 0x1a) && i.cost(1.0) != 0 && i.object.plot == 0).cloned() else {
        eprintln!("the party carries no medical supply; skipped");
        return;
    };
    let id = medical.object.id.0;
    assert_eq!(tsl_sim::equip_rules::can_use(&r.server, who, id, (hp.1, hp.1)), Some(false), "full health refuses a medical supply when strict");
    let listed = break_list(&mut r, Bench::Components, 3, who).iter().any(|i| i.object.id.0 == id);
    assert_eq!(listed, tsl_sim::equip_rules::can_use(&r.server, who, id, hp).unwrap_or(false));
    if hp.0 == hp.1 {
        assert!(!listed, "at full health the medical supply is not under the useable filter");
    }
}
