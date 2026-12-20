//! The target menu's lists read from tsl-sim's
//! server for the selected target: what the per-kind builders ask of the target, the player
//! character and the party's items.

use tsl_render::action_lists::Entry;
use tsl_render::target_lists::{self, DoorIn, ItemIn, Kind, PlaceableIn, PlayerIn};
use tsl_sim::Thing;
use tsl_world::ObjectId;
use tsl_world::rules::{Table, int_value};

use crate::hud_actions::HostileAsk;
use crate::menu_data;
use crate::playsim::PlaySim;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TargetMenu {
    pub kind: i8,
    pub lists: [Vec<Entry>; 3],
}

/// What the builders know of the target.
struct Target {
    kind: Kind,
    /// A placeable that IsHostile (placeables.2da Hostile) and regards the player at 10 or less
    hostile_placeable: bool,
    door: DoorIn,
    placeable: PlaceableIn,
    /// A creature's.
    race: Option<(i16, u8)>,
    position: [f32; 3],
}

fn target(sim: &PlaySim, id: u32) -> Option<Target> {
    let r = &sim.runner;
    let thing = r.server.area.as_ref()?.get(ObjectId(id))?;
    let position = thing.object().position();
    let mut t = Target { kind: Kind::Other, hostile_placeable: false, door: DoorIn::default(), placeable: PlaceableIn::default(), race: None, position };
    match thing {
        Thing::Creature(c) => {
            // CSWCCreature::IsHostile: the client's, which the server's update sets from
            // the creature's reputation toward the player (10 or less).
            let hostile = r.reputation(id, sim.pc).is_some_and(|v| v <= 10);
            t.kind = Kind::Creature { hostile };
            t.race = Some((c.data.stats.race as i16, c.data.stats.subrace_index));
        }
        Thing::Door(d) => {
            t.kind = Kind::Door;
            t.door = DoorIn { open: matches!(d.current_open_state, 1 | 2), is_static: d.is_static != 0, locked: d.locked != 0, plot: d.object.plot != 0, flag_108: false, key_required: Some(d.key_required != 0) };
        }
        Thing::Placeable(p) => {
            let inventory = p.has_inventory != 0;
            t.kind = Kind::Placeable { inventory };
            t.placeable = PlaceableIn { inventory: Some(inventory), plot: p.object.plot != 0, locked: p.locked != 0 };
            let hostile = int_value(&r.server.rules, Table::Placeables, p.appearance as i32, "Hostile") == Some(1);
            t.hostile_placeable = hostile && r.reputation(id, sim.pc).is_some_and(|v| v < 0xb);
        }
        Thing::Trigger(_) => t.kind = Kind::Trigger,
        _ => {}
    }
    Some(t)
}

/// The party's items as the item builders read them (the party's repository).
pub(crate) fn items(sim: &PlaySim, leader: u32) -> Vec<ItemIn> {
    let r = &sim.runner;
    let spells = r.server.rules.rule_tables.as_ref().and_then(|t| t.level_rules.as_ref()).map(|l| &l.spells);
    menu_data::loose_items(r, leader)
        .into_iter()
        .map(|it| {
            let active = it.properties.first().and_then(|l| l.first());
            let cast = it.properties.iter().flatten().find(|p| p.kind == 10);
            ItemIn {
                id: it.object.id.0,
                icon: menu_data::item_icon(r, it),
                itemtype: menu_data::base_int(r, it.base_item, "itemtype"),
                plot: it.object.plot != 0,
                stack: it.stack_size as i32,
                charges: it.charges as i32,
                first_subtype: active.map(|p| p.subtype),
                security: it.properties.iter().flatten().any(|p| p.kind == 0x25),
                cast_targeting: cast.and_then(|p| spells?.get(p.subtype as usize)).map(|s| s.item_targeting),
            }
        })
        .collect()
}

/// skills.2da's Icon for row 6 (Security): CSWRules skill 6, the Security entry's
/// icon.
pub(crate) fn security_icon(sim: &PlaySim) -> String {
    static ICON: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    ICON.get_or_init(|| {
        let Some(ext) = tsl_formats::ResType::from_extension("2da") else { return String::new() };
        let Some(data) = sim.runner.server.resman.read("skills", ext).ok().flatten() else { return String::new() };
        let Ok(t) = tsl_formats::twoda::TwoDA::parse(&data) else { return String::new() };
        t.get(6, "Icon").unwrap_or_default().trim().to_ascii_lowercase()
    })
    .clone()
}

/// reads of the object.
pub(crate) fn kind_of(sim: &PlaySim, id: u32) -> Kind {
    target(sim, id).map_or(Kind::Other, |t| t.kind)
}

/// The client door's fields reads (target_lists.rs `door_list`).
pub(crate) fn door_in(sim: &PlaySim, id: u32) -> DoorIn {
    target(sim, id).map(|t| t.door).unwrap_or_default()
}

/// The client placeable's fields reads (target_lists.rs `placeable_list`).
pub(crate) fn placeable_in(sim: &PlaySim, id: u32) -> PlaceableIn {
    target(sim, id).map(|t| t.placeable).unwrap_or_default()
}

/// What needs of `target_id` for the hostile powers, when the target takes them
/// (a hostile creature, or a hostile placeable that regards the player at 10 or less); `leader`
/// is the player character's position.
pub fn hostile_ask(sim: &PlaySim, target_id: u32, leader: [f32; 3]) -> Option<HostileAsk> {
    let t = target(sim, target_id)?;
    let takes = matches!(t.kind, Kind::Creature { hostile: true }) || (matches!(t.kind, Kind::Placeable { inventory: false }) && t.hostile_placeable);
    if !takes {
        return None;
    }
    let (exclusion, beast) = target_lists::hostile_exclusion(t.race);
    let d2 = dot_prod_d2(t.position, leader);
    Some(HostileAsk { target: target_id, d2, exclusion, beast, restricted: sim.runner.server.area_header.restrict_mode != 0 })
}

/// `dotProd(local_2c, local_2c)` of `a - b`: Vector::operator-= rounds each part
/// to a float; dotProd is x87 `fld; fmul` per part, `faddp` twice, one :
/// at the game's 53-bit precision the f32 products are exact in f64, the two sums round to f64
/// the store to f32.
pub fn dot_prod_d2(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]].map(f64::from);
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]) as f32
}

pub fn menu(sim: &mut PlaySim, host: &crate::gui::ResHost, leader: u32, target_id: u32, hostile: &[Entry]) -> Option<TargetMenu> {
    let t = target(sim, target_id)?;
    let changing = false;
    let kind = target_lists::menu_kind(Some(t.kind), changing);
    let restricted = sim.runner.server.area_header.restrict_mode != 0;
    let ranks = menu_data::skill_ranks(&mut sim.runner, leader, 7);
    let r = &sim.runner;
    // lightsaber test of the right hand's item (slot 0x10: its, not traced
    // taken as clear, or ItemType 0x27-0x29).
    let right = menu_data::equipped(r, leader, 0x10);
    let saber = right.is_some_and(|i| (0x27..=0x29).contains(&menu_data::base_int(r, i.base_item, "itemtype")));
    // GetCanUseSkill(6) and (1): the skill's base rank above 0 (the skills.2da class test isn't
    // read, as hud_actions' Demolitions).
    let player_in = PlayerIn { restricted, security: ranks.get(6).is_some_and(|x| x.0 > 0), demolitions: ranks.get(1).is_some_and(|x| x.0 > 0), saber };
    let items = items(sim, leader);
    let icon = security_icon(sim);
    let mut b = crate::hud_builders_sim::SimBuild::new(sim, host, leader);
    b.hostile = hostile;
    b.player_in = player_in;
    b.demolitions = player_in.demolitions;
    b.items = items;
    b.security_icon = icon;
    let mut lists: [Vec<Entry>; 3] = Default::default();
    for (i, list) in lists.iter_mut().enumerate() {
        let mut out = tsl_render::hud_builders::EntryList::default();
        tsl_render::hud_builders::target_entries(&mut b, leader, target_id, i as u32, &mut out);
        *list = crate::hud_builders_sim::entries(&out);
    }
    crate::hud_builders_sim::trace("target menu", &lists);
    Some(TargetMenu { kind, lists })
}
