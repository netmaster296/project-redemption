//! tsl-items' UnequipItem and EquipItem over every creature of the test saves, on what the game
//! saved: each worn item taken off and put back in its slot as a
//! load puts it back (EquipItem, `loading` 1, which is how ReadItemsFromGff
//! equips a saved creature's Equip_ItemList) must leave the creature as the game saved it:
//! the same slots, and the same appearance - the appearance a save holds is the one the game's
//! own EquipItem left when it loaded and equipped the creature, so it is a fixed point of the
//! armour's appearance.2da columns (ModelA..ModelL by body variation, "&N", Handmaiden's robes).
//! A wrong column letter, a wrong row, a wrong Handmaiden rule or a slot left wrong shows here.
//!
//! The item's properties go with it (RemoveItemProperties' remove handlers and creator sweep
//! ApplyItemProperties' apply handlers: tsl-items' properties.rs): taken off, no effect of the
//! item is left on the creature; put back, the creature's numbers (the saves, GetArmorClass
//! GetMaxHitPoints, GetMaxForcePoints, the current points) are what they were.
//!
//! The saves are <test-saves> (TSL_TEST_SAVES); skipped without them.

use std::path::PathBuf;

use tsl_sim::Thing;
use tsl_sim::script::Runner;
use tsl_sim::server::Server;
use tsl_world::rules::{Rules as _, Table};

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

/// What the rules give for a creature: the saves, GetArmorClass, GetMaxHitPoints(1),
/// GetMaxForcePoints, and its current hit and Force points.
fn numbers(r: &mut Runner, id: u32) -> Option<[i32; 8]> {
    let current = {
        let c = r.creature_of(id)?;
        (c.data.object.current_hp as i16 as i32, c.data.stats.rules.current_force_points as i32)
    };
    tsl_sim::combat::with_view(r, &mut tsl_sim::script::Quiet, |v| {
        use tsl_rules::Creatures;
        let c = tsl_world::ObjectId(id);
        let s = v.creature_stats(c)?;
        Some([
            tsl_rules::stats::fort_save(v, s, false).ok()?,
            tsl_rules::stats::reflex_save(v, s, false).ok()?,
            tsl_rules::stats::will_save(v, s, false).ok()?,
            tsl_rules::creature::armor_class(v, c).ok()? as i32,
            tsl_rules::creature::max_hit_points_virtual(v, c, true).ok()? as i32,
            tsl_rules::creature::max_force_points(v, c).ok()? as i32,
            current.0,
            current.1,
        ])
    })
    .flatten()
}

/// A creature's slots (bit, item id), sorted, and its appearance.
fn state(r: &Runner, id: u32) -> (Vec<(u32, u32)>, u16, u16) {
    let c = r.creature_of(id).expect("a creature");
    let mut slots: Vec<(u32, u32)> = c.data.equipment.iter().map(|(m, i)| (*m, i.object.id.0)).collect();
    slots.sort();
    (slots, c.data.stats.appearance_type, c.data.appearance.appearance_type)
}

#[test]
fn saved_creatures_take_their_equipment_off_and_back_on_unchanged() {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let saves = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" });
    if !game.join("chitin.key").exists() || !saves.is_dir() {
        eprintln!("no install or test saves; skipped");
        return;
    }
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&saves).unwrap().filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_dir() && !p.file_name().unwrap().to_string_lossy().starts_with('_')).collect();
    dirs.sort();
    let (mut creatures, mut items, mut body_armour, mut switched, mut left) = (0, 0, 0, 0, 0);
    let (mut with_effects, mut numbers_compared) = (0, 0);
    let mut leftovers = Vec::new();
    // The effects the creator sweep stepped over, by type.
    let mut stepped_over = std::collections::BTreeMap::new();
    // How often the armour's column held an "&N" cell (the appearance rule had something to do).
    let mut columns_with_switch = 0;
    let mut different = Vec::new();
    for save in &dirs {
        let Ok(server) = Server::load_save(&game, save) else {
            eprintln!("{}: doesn't load; skipped", save.display());
            continue;
        };
        let mut r = Runner::new(server, defs.clone());
        if save == &dirs[0] {
            // The install's appearance.2da: how many rows have an "&N" in ModelA..ModelL at all.
            let rows = r.server.rules.rows(Table::Appearance).unwrap_or(0);
            let cells: Vec<String> = (0..rows)
                .flat_map(|row| (b'A'..=b'L').map(move |l| (row, l)))
                .filter_map(|(row, l)| {
                    let (t, found) = r.server.rules.string(Table::Appearance, row, &format!("Model{}", l as char))?;
                    (found && t.first() == Some(&b'&')).then(|| format!("{row} Model{}={}", l as char, String::from_utf8_lossy(&t)))
                })
                .collect();
            eprintln!("appearance.2da: {rows} rows; the \"&N\" model cells: {cells:?}");
        }
        let ids: Vec<u32> = r.server.area.as_ref().map_or(Vec::new(), |a| a.objects.iter().filter(|(_, t)| matches!(t, Thing::Creature(_))).map(|(id, _)| id.0).collect());
        for id in ids {
            let worn: Vec<(u32, u32)> = state(&r, id).0;
            if worn.is_empty() {
                continue;
            }
            creatures += 1;
            for (mask, item) in worn {
                let before = state(&r, id);
                let numbers_before = numbers(&mut r, id);
                if r.creature_of(id).unwrap().data.effects.iter().any(|e| e.creator == item) {
                    with_effects += 1;
                }
                // The creature's effects in list order (id, creator), before.
                let order: Vec<(u64, u32)> = r.creature_of(id).unwrap().data.effects.iter().map(|e| (e.id, e.creator)).collect();
                // The item sits aside between the two (the game's UnequipItem only drops the id):
                // one SimItems for both.
                let (off_ok, stayed, answer) = {
                    let mut w = tsl_sim::items::SimItems::new(&mut r);
                    w.pin_creature(id);
                    let off = tsl_items::equip::unequip_item(&mut w, id, item);
                    let stayed: Vec<(u64, u16)> = w.runner.creature_of(id).unwrap().data.effects.iter().filter(|e| e.creator == item).map(|e| (e.id, e.kind)).collect();
                    let off_ok = off.is_ok();
                    (off_ok, stayed, off.and_then(|()| tsl_items::equip::equip_item(&mut w, id, mask, item, 1, 1, 0)))
                };
                // After the remove handlers, the creator sweep removes the item's
                // effects - and moves on after each removal, so the effect that took the removed
                // one's place is never looked at: of two of the item's effects one after the
                // other that the handlers left, the second stays on, as in the game. (The
                // deflection removals, /, compare integer 0 - the
                // subtype - with the cost value, and leave a lightsaber's two deflection effects
                // to the sweep.) Anything else that stays is wrong.
                for (effect, kind) in &stayed {
                    let at = order.iter().position(|(e, _)| e == effect);
                    if at.is_some_and(|at| at > 0 && order[at - 1].1 == item) {
                        *stepped_over.entry(*kind).or_insert(0) += 1;
                    } else if off_ok && leftovers.len() < 20 {
                        leftovers.push(format!("{} creature {id:#x} item {item:#x}: effect {effect} (type {kind}) stayed", save.display()));
                    }
                }
                items += 1;
                if mask == tsl_items::slot::BODY {
                    body_armour += 1;
                    let variation = r.creature_of(id).unwrap().data.equipment.iter().find(|(m, _)| *m == mask).map_or(0, |(_, i)| i.body_variation);
                    let column = format!("Model{}", (b'@' + variation.clamp(1, 12)) as char);
                    if let Some((text, true)) = r.server.rules.string(Table::Appearance, before.1 as i32, &column)
                        && text.first() == Some(&b'&')
                    {
                        columns_with_switch += 1;
                    }
                }
                if answer.is_err() {
                    // Left: something the lift doesn't model (a base item the table lacks).
                    left += 1;
                    continue;
                }
                let after = state(&r, id);
                if after.1 != before.1 || after.2 != before.2 {
                    switched += 1;
                }
                let numbers_after = numbers(&mut r, id);
                if numbers_before.is_some() {
                    numbers_compared += 1;
                    if numbers_after != numbers_before && different.len() < 20 {
                        let name = save.file_name().unwrap().to_string_lossy().into_owned();
                        different.push(format!("{name} creature {id:#x} item {item:#x}: numbers {numbers_before:?} -> {numbers_after:?}"));
                    }
                }
                if after != before && different.len() < 20 {
                    let name = save.file_name().unwrap().to_string_lossy().into_owned();
                    let tag = String::from_utf8_lossy(&r.creature_of(id).unwrap().data.object.tag).into_owned();
                    different.push(format!("{name} creature {id:#x} {tag} slot {mask:#x} item {item:#x}: before {before:?}, after {after:?}"));
                }
            }
        }
    }
    eprintln!("{} saves, {creatures} creatures, {items} worn items ({body_armour} body armour): {} different, {left} left; the armour's column held \"&N\" {columns_with_switch} times; appearance switched {switched} times", dirs.len(), different.len());
    eprintln!("the items' effects: {with_effects} items had effects on their wearer; numbers compared after off and on {numbers_compared} times; stepped over by the creator sweep (type: count) {stepped_over:?}; {} left otherwise", leftovers.len());
    assert!(items > 0, "no worn items in the test saves");
    assert!(with_effects > 0, "no worn item's properties applied at load");
    assert!(leftovers.is_empty(), "{}", leftovers.join("\n"));
    assert!(different.is_empty(), "{}", different.join("\n"));
}
