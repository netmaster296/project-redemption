use std::sync::OnceLock;

use tsl_render::action_lists::{self, Act, Caster, Entry, Power, ScriptRow};
use tsl_world::ObjectId;

use crate::menu_data;
use crate::playsim::PlaySim;

/// What PopulateMenus reads for the leader each frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Leader {
    pub id: u32,
    /// The lists 0-5.
    pub lists: [Vec<Entry>; 6],
    /// PopulateMenus' local_10: the leader dead, or a party member at 0 hit points or fewer;
    /// every slot's icon is then drawn as unusable.
    pub disabled: bool,
    /// remembered entries for a new leader.
    pub defaults: [Option<u32>; 6],
    /// The target menu's list 1 for a hostile target, when asked.
    pub hostile: Vec<Entry>,
}

/// What reads of the target for the hostile powers (target_lists.rs).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HostileAsk {
    pub target: u32,
    /// dotProd(target - player): the squared distance compares the ranges with.
    pub d2: f32,
    /// target_lists::hostile_exclusion.
    pub exclusion: u32,
    pub beast: bool,
    /// The area's RestrictMode: no list.
    pub restricted: bool,
}

/// Effect 0x6e (Force Body): param_9 is its first integer.
const EFFECT_FORCE_BODY: u16 = 0x6e;
/// The equipped slots lists first (CSWCCreature::GetEquippedItemID): the arms
/// and the belt.
const ITEM_SLOTS: [u32; 3] = [0x80, 0x100, 0x400];

/// aiscripts.2da's NAME_STRREF and AISTATE (CSWGuiScriptSelect reads the 2DA the 2DA holder
/// keeps; the one with those columns), read once.
fn ai_scripts(sim: &PlaySim) -> &'static [ScriptRow] {
    static ROWS: OnceLock<Vec<ScriptRow>> = OnceLock::new();
    ROWS.get_or_init(|| {
        let server = &sim.runner.server;
        let Some(ext) = tsl_formats::ResType::from_extension("2da") else { return Vec::new() };
        let Some(data) = server.resman.read("aiscripts", ext).ok().flatten() else { return Vec::new() };
        let Ok(t) = tsl_world::c2da::C2da::load(&data) else { return Vec::new() };
        (0..t.rows()).map(|r| (t.int_entry(r, b"NAME_STRREF").0, t.int_entry(r, b"AISTATE").0)).collect()
    })
}

/// feat.2da's ICON by row, lower case, read once; None
/// for a row the table doesn't have.
pub fn feat_icon(sim: &PlaySim, feat: u16) -> Option<String> {
    static ICONS: OnceLock<Vec<String>> = OnceLock::new();
    let icons = ICONS.get_or_init(|| {
        let server = &sim.runner.server;
        let Some(ext) = tsl_formats::ResType::from_extension("2da") else { return Vec::new() };
        let Some(data) = server.resman.read("feat", ext).ok().flatten() else { return Vec::new() };
        let Ok(t) = tsl_formats::twoda::TwoDA::parse(&data) else { return Vec::new() };
        (0..t.rows()).map(|r| t.get(r, "ICON").unwrap_or_default().trim().to_ascii_lowercase()).collect()
    });
    icons.get(feat as usize).cloned()
}

/// CSWSCreatureStats::HasFeat on the server creature.
pub fn has_feat(sim: &PlaySim, id: u32, feat: u16) -> bool {
    menu_data::creature(&sim.runner, id).is_some_and(|c| c.stats.rules.has_feat(feat))
}

fn resref(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).to_ascii_lowercase()
}

/// Entry #132 / #155: upgrades unconfigured (`0`) or un-overridden auto-default Aggressive (`9`)
/// Force-caster party leaders (Kreia, Consular/Master/Sith Lord/Echo Manipulator) to `Jedi Support`
/// (`13` / `0x0d`) BEFORE reading `ai_state` and BEFORE `ai_state_fix` can reset `0 -> 9`.
fn prepare_leader_ai_state(runner: &mut tsl_sim::script::Runner, id: u32) {
    tsl_sim::party_world::ensure_default_jedi_support_ai(runner, id);
}

/// The leader's lists, or None without a leader in the area.
pub fn leader(sim: &mut PlaySim, hostile: Option<HostileAsk>, host: &crate::gui::ResHost) -> Option<Leader> {
    let id = crate::menu_data::party(&sim.runner).first().copied()?;
    prepare_leader_ai_state(&mut sim.runner, id);
    let o = ObjectId(id);
    // The creature's reads (the client stats mirror the server's: the known powers class by
    // class, the alignment).
    let (known, alignment, flag_98, force_body, form, ai_state, last_jedi, implant_feat, equipped_types, droid) = {
        let r = &sim.runner;
        let c = menu_data::creature(r, id)?;
        let rules = &c.stats.rules;
        let slots = (rules.class_count as usize).min(rules.classes.len());
        let known: Vec<u32> = rules.classes[..slots].iter().flat_map(|s| s.known[0].iter().map(|&k| k as u32)).collect();
        let force_body = c.effects.iter().find(|e| e.data.kind == EFFECT_FORCE_BODY).map_or(-1, |e| e.data.ints.as_ref().and_then(|v| v.first().copied()).unwrap_or(0));
        let last_jedi = slots > 0 && tsl_world::chargen::is_jedi(rules.classes[slots - 1].class);
        // : the equipped base item types (slots 0-19).
        let mut types = 0u32;
        for slot in 0..20u32 {
            if let Some((_, item)) = c.equipment.iter().rev().find(|(bit, _)| *bit == 1 << slot) {
                types |= match menu_data::base_int(r, item.base_item, "itemtype") {
                    0x1f => 1,
                    0x20 => 2,
                    0x21 => 4,
                    0x22 => 8,
                    0x23 => 0x10,
                    0x24 => 0x20,
                    0x27..=0x29 => 0x40,
                    _ => 0,
                };
            }
        }
        (known, c.stats.good_evil as i16, c.effect_fields.flag_98, force_body, c.current_form as i32, c.stats.ai_state, last_jedi, rules.feats.contains(&0xcb), types, c.stats.race == 5)
    };
    // The rules: hit points, death, the party flag, and each known power's cost (
    // with alignment, party member 1, the zone, the form and the Charisma modifier).
    let level_spells = |sim: &PlaySim, id: u32| -> Option<Power> {
        let s = sim.runner.server.rules.rule_tables.as_ref()?.level_rules.as_ref()?.spells.get(id as usize)?;
        Some(Power { id, icon: resref(&s.icon), categories: s.priorities.clone(), exclusion: s.exclusion as u32, forbid: s.forbid_mask as u32, require: s.require_mask as u32, range: s.range.first().copied().unwrap_or(0), name: s.name })
    };
    let powers: Vec<(u32, Power)> = known.iter().filter_map(|&k| level_spells(sim, k).map(|p| (k, p))).collect();
    let computed = tsl_sim::combat::with_creature_view(&mut sim.runner, id, |v| {
        use tsl_rules::{CreatureStats, Creatures, Tables};
        let hp = v.current_hit_points(o).ok();
        let max = tsl_rules::creature::max_hit_points_virtual(v, o, true).ok();
        let dead = v.dead(o).unwrap_or(false);
        let party = v.party_member(o) != 0;
        let cha = v.ability_modifier(o, tsl_rules::Ability::Cha);
        // : the area's alignment zone at the creature (0 without zones; an area
        // with zones isn't modelled: 0).
        let zone = 0;
        let costs: Vec<(u32, u32)> = known
            .iter()
            .map(|&k| {
                let cost = v.spell(k as i32).and_then(|s| tsl_rules::stats::force_point_cost(v, s, alignment as i32, true, zone, form, cha).ok());
                (k, cost.unwrap_or(0).max(0) as u32)
            })
            .collect();
        (hp, max, dead, party, costs)
    })?;
    let (hp, max, dead, party, costs) = computed;
    let hp = hp.unwrap_or(0);
    let force_points = if flag_98 == 0 {
        let c = menu_data::creature(&sim.runner, id)?;
        (c.stats.rules.current_force_points as u16).wrapping_add(c.stats.rules.force_points_bonus) as i16 as i32 as u32
    } else {
        hp as i32 as u32
    };
    let globals = &sim.runner.server.globals;
    let global = |name: &str| -> i8 { tsl_nwscript::commands::globals::name_arg(name).map_or(0, |n| globals.get(&n, tsl_nwscript::commands::globals::Kind::Number) as i8) };
    let power = |k: u32| powers.iter().find(|(id, _)| *id == k).map(|(_, p)| p.clone());
    let cost = |p: &Power| costs.iter().find(|(id, _)| *id == p.id).map_or(0, |c| c.1);
    let rules = &sim.runner.server.rules;
    // (tsl-world client_stats::secondary_range) over CSWRules, ranges.2da's SecondaryRange of
    // rows 1, 2, 3, 4 and 19 as the rules loader keeps them; another letter reads the function's unwritten local (0 here).
    let secondary = |letter: u8| -> f32 {
        let float = |row: i32| tsl_world::rules::Rules::float(rules, tsl_world::rules::Table::Ranges, row, "SecondaryRange").filter(|f| f.1).map_or(0.0, |f| f.0).to_bits();
        tsl_world::client_stats::secondary_range(&[letter], [float(1), float(2), float(3), float(4), float(19)]).map_or(0.0, f32::from_bits)
    };
    let caster = Caster {
        known: known.clone(),
        alignment,
        force_points,
        exclusion_mask: 0,
        item_types: equipped_types,
        target_d2: action_lists::HUD_TARGET_D2,
        force_body,
        hit_points: hp as i32,
        forms: false,
        beast: false,
    };
    let powers = action_lists::power_list(&caster, 3, &power, &cost, &secondary, &global);
    let hostile = match hostile {
        // A droid player character takes (its devices' spells) in place of the
        // powers; the droid-target entry comes first for either.
        Some(h) if !h.restricted && droid => {
            let droid_spell = |k: u32| level_spells(sim, k);
            let slots = droid_items(sim, id, &droid_spell);
            let mut out = Vec::new();
            if h.exclusion & 2 != 0 && (has_feat(sim, id, 0xea) || has_feat(sim, id, 0xeb)) {
                out.extend(droid_entry(sim, host, id, h.target));
            }
            out.extend(tsl_render::target_lists::droid_list(&slots, 1, h.exclusion, equipped_types, h.target));
            out
        }
        Some(h) if !h.restricted => {
            let mut out = Vec::new();
            if h.exclusion & 2 != 0 && (has_feat(sim, id, 0xea) || has_feat(sim, id, 0xeb)) {
                out.extend(droid_entry(sim, host, id, h.target));
            }
            let c = Caster { exclusion_mask: h.exclusion, target_d2: h.d2, beast: h.beast, ..caster.clone() };
            out.extend(action_lists::power_list(&c, 1, &power, &cost, &secondary, &global).into_iter().map(|e| Entry { act: Act::HostileCast, target: h.target, ..e }));
            out
        }
        _ => Vec::new(),
    };
    let list5: Vec<Entry> = action_lists::form_list(&known, alignment, &power, &cost, &secondary, &global).into_iter().map(|e| Entry { act: Act::Form, target: id, ..e }).collect();
    let list4: Vec<Entry> = action_lists::script_list(ai_scripts(sim), last_jedi)
        .into_iter()
        .map(|(e, n)| Entry { act: Act::AiScript, target: id, name: if n >= 0 { action_lists::Name::Strref(n as u32) } else { action_lists::Name::None }, ..e })
        .collect();
    // List 0: : Implant Switching's entries (which first sets
    // CANDEROUS_CUR_IMPLANT to 1 when it isn't 1-4), Wookiee Rage's, the powers.
    if implant_feat
        && let Some(fix) = action_lists::implant_global_fix(global("CANDEROUS_CUR_IMPLANT"))
        && let Some(name) = tsl_nwscript::commands::globals::name_arg("CANDEROUS_CUR_IMPLANT")
    {
        sim.runner.server.globals.set(&name, tsl_nwscript::commands::globals::Kind::Number, fix as i32);
        println!("ui: Implant Switching: CANDEROUS_CUR_IMPLANT set to {fix}");
    }
    let globals = &sim.runner.server.globals;
    let global = |name: &str| -> i8 { tsl_nwscript::commands::globals::name_arg(name).map_or(0, |n| globals.get(&n, tsl_nwscript::commands::globals::Kind::Number) as i8) };
    let list0 = action_lists::personal_list(id, &|f| has_feat(sim, id, f), &|f| feat_icon(sim, f), powers);
    let implant = implant_feat.then(|| global("CANDEROUS_CUR_IMPLANT"));
    let defaults = action_lists::leader_defaults(implant, ai_state, form);
    // CSWGuiScriptSelect's constructor puts
    // an AI state outside 9, 0xb, 0xc and 0xd back to 9 on the server creature.
    if let Some(fix) = tsl_render::hud_callbacks::ai_state_fix(ai_state) {
        if let Some(c) = crate::hud_apply::creature_mut(sim, id) {
            c.stats.ai_state = fix;
        }
        println!("ui: AI behaviour {ai_state} reset to {fix} (CSWGuiScriptSelect)");
    }
    let hit_points = (hp, max.unwrap_or(hp));
    // : Demolitions trained (its base rank above 0; the skills.2da flag that
    // asks the classes instead isn't read).
    let demolitions = menu_data::skill_ranks(&mut sim.runner, id, 2).get(1).is_some_and(|r| r.0 > 0);
    let items = |kind: u8| item_list(sim, host, id, kind, hit_points, demolitions);
    let (list1, list2, list3) = (items(1), items(4), items(2));
    crate::hud_builders_sim::trace("item lists 1-3", &[list1.clone(), list2.clone(), list3.clone()]);
    Some(Leader { id, lists: [list0, list1, list2, list3, list4, list5], disabled: dead || (party && hp < 1), defaults, hostile })
}

/// (tsl-render's hud_builders.rs `droid_entry` over hud_builders_sim.rs): a droid
/// target's Confusion or Disable entry for the leader `id`, calling on the target.
fn droid_entry(sim: &PlaySim, host: &crate::gui::ResHost, id: u32, target: u32) -> Vec<Entry> {
    let mut b = crate::hud_builders_sim::SimBuild::new(sim, host, id);
    let mut out = tsl_render::hud_builders::EntryList::default();
    tsl_render::hud_builders::droid_entry(&mut b, id, &mut out, target);
    crate::hud_builders_sim::entries(&out)
}

/// 15 slots for a droid player character: the equipped items (slot n = bit
/// 1 << n), each with the spell its first property names, the server item's active property 0
/// (its cost value) and 's uses left.
fn droid_items(sim: &PlaySim, id: u32, power: &dyn Fn(u32) -> Option<Power>) -> Vec<tsl_render::target_lists::DroidItem> {
    use tsl_items::examine::{Item as View, Property, property_uses};
    let r = &sim.runner;
    let Some(c) = menu_data::creature(r, id) else { return Vec::new() };
    (0..15u32)
        .filter_map(|n| c.equipment.iter().rev().find(|(bit, _)| *bit == 1 << n).map(|(_, it)| it))
        .filter(|it| it.flags & tsl_world::item::flags::DELETING == 0)
        .map(|it| {
            // : the item's CastSpell (kind 10) property resolved via spells.2da (R2-34).
            let cast_prop = it.properties[0]
                .iter()
                .find(|p| p.kind == 10)
                .or_else(|| it.properties.iter().flatten().find(|p| p.kind == 10));
            let spell = cast_prop.and_then(|p| power(p.subtype as u32));
            let active = &it.properties[0];
            let view = View {
                base: it.base_item as i32,
                active: active.iter().map(|p| Property { kind: p.kind, subtype: p.subtype, cost_table: p.cost_table, cost_value: p.cost_value, param: p.param1, param_value: p.param1_value, useable: p.useable as u8, uses_per_day: p.uses_per_day, upgrade: p.upgrade_type }).collect(),
                stack: it.stack_size,
                charges: it.charges as i32,
                ..Default::default()
            };
            tsl_render::target_lists::DroidItem { id: it.object.id.0, icon: menu_data::item_icon(r, it), spell, active_cost_value: active.first().map(|p| p.cost_value), uses: property_uses(&view, 0) }
        })
        .collect()
}

fn item_list(sim: &PlaySim, host: &crate::gui::ResHost, leader: u32, kind: u8, hit_points: (i16, i16), demolitions: bool) -> Vec<Entry> {
    let r = &sim.runner;
    let mut ids: Vec<(u32, u32)> = Vec::new();
    if r.server.area_header.restrict_mode == 0 {
        for slot in ITEM_SLOTS {
            if let Some(it) = menu_data::equipped(r, leader, slot)
                && it.flags & tsl_world::item::flags::DELETING == 0
            {
                ids.push((it.object.id.0, 1));
            }
        }
    }
    for it in menu_data::loose_items(r, leader) {
        if it.flags & tsl_world::item::flags::DELETING != 0 {
            continue;
        }
        static HUD_TRACE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if *HUD_TRACE.get_or_init(|| std::env::var_os("TSL_HUD_TRACE").is_some()) {
            let cast = property(it, 10).map(|p| (p.subtype, p.useable));
            eprintln!("hud: list kind {kind}: {} base {} itemtype {} plot {} cast {cast:?} props {}", String::from_utf8_lossy(&it.object.tag), it.base_item, menu_data::base_int(r, it.base_item, "itemtype"), it.object.plot, it.properties.iter().map(|l| l.len()).sum::<usize>());
        }
        ids.push((it.object.id.0, 0));
    }
    let mut b = crate::hud_builders_sim::SimBuild::new(sim, host, leader);
    b.hit_points = hit_points;
    b.demolitions = demolitions;
    let mut out = tsl_render::hud_builders::EntryList::default();
    for (id, equipped) in ids {
        tsl_render::hud_builders::usable_item_entry(&mut b, leader, &mut out, id, equipped, kind);
    }
    crate::hud_builders_sim::entries(&out)
}

/// : the first active property of the kind (an upgrade slot's only
/// with that upgrade in), the active list before the other.
pub(crate) fn property(it: &tsl_world::Item, kind: u16) -> Option<&tsl_world::properties::ItemProperty> {
    it.properties.iter().flatten().find(|p| p.kind == kind && (p.upgrade_type == 0xff || (1u32.wrapping_shl(p.upgrade_type as u32) & it.upgrades) != 0))
}

/// Whether a medical/repair consumable (`0x19`, `0x2d`, `0x2f` for humans; `0x1a` for droids)
/// belongs in the hotbar list of `kind` for a leader of `leader_race`. Returns `None` for
/// non-medical item types so `usable_kind` continues to the stim/shield/device checks.
pub(crate) fn medical_slot_allowed(itemtype: i32, leader_race: Option<u16>, kind: u8) -> Option<bool> {
    if !matches!(itemtype, 0x19 | 0x2d | 0x2f | 0x1a) {
        return None;
    }
    if kind & 1 == 0 {
        return Some(false);
    }
    let required_race = if itemtype == 0x1a { 5 } else { 6 };
    Some(leader_race == Some(required_race))
}

/// : whether the item belongs in a list of `kind` (1 the
/// medical items, 2 the trap kits, 4 the items casting a spell on their user). A trap kit
/// (ItemType 0x1c) for kind 2 needs its Trap property usable and the Demolitions skill; the
/// medical types (0x19, 0x2d, 0x2f: human leader; 0x1a: droid leader) for kind 1 need their
/// CastSpell property usable (not asked of a plot item); otherwise kind 4 and a CastSpell
/// property (usable unless the item is a plot item) whose spell's ItemTargeting is 1, worn if
/// its ItemType is 0xc, 0xd or 0x14. Those that pass (tsl-items).
pub(crate) fn usable_kind(sim: &PlaySim, leader: u32, it: &tsl_world::Item, kind: u8, hit_points: (i16, i16), demolitions: bool) -> bool {
    let r = &sim.runner;
    if it.flags & tsl_world::item::flags::DELETING != 0 {
        return false;
    }
    let plot = it.object.plot != 0;
    let itemtype = menu_data::base_int(r, it.base_item, "itemtype");
    let limits = || tsl_sim::equip_rules::can_use(&r.server, leader, it.object.id.0, hit_points).unwrap_or(false);
    if kind & 2 != 0 && itemtype == 0x1c {
        if let Some(p) = property(it, 0x2e)
            && (p.useable & 0xff == 0 || !demolitions)
        {
            return false;
        }
        return limits();
    }
    if !plot
        && let Some(allowed) = medical_slot_allowed(itemtype, menu_data::creature(r, leader).map(|c| c.stats.race), kind)
    {
        if !allowed || property(it, 10).is_some_and(|p| p.useable & 0xff == 0) {
            return false;
        }
        return true;
    }
    let Some(p) = property(it, 10) else { return false };
    if !plot && p.useable & 0xff == 0 {
        return false;
    }
    if itemtype != 0 {
        let worn_type = (0xc..=0xd).contains(&itemtype) || itemtype == 0x14;
        if worn_type {
            let worn = menu_data::creature(r, leader).is_some_and(|c| c.equipment.iter().any(|(_, i)| i.object.id == it.object.id));
            if !worn || kind & 4 == 0 {
                return false;
            }
        } else if kind & 4 == 0 {
            return false;
        }
    }
    let targeting = r.server.rules.rule_tables.as_ref().and_then(|t| t.level_rules.as_ref()).and_then(|l| l.spells.get(p.subtype as usize)).map(|s| s.item_targeting);
    targeting == Some(1) && limits()
}

#[cfg(test)]
mod tests {
    use super::{medical_slot_allowed, prepare_leader_ai_state};
    use tsl_sim::party_world::{
        CLASS_JEDI_CONSULAR, NPC_AISTYLE_JEDI_SUPPORT, NPC_AISTYLE_PARTY_AGGRO, NPC_KREIA,
        mark_explicit_ai_style_override,
    };
    use tsl_sim::script::Runner;
    use tsl_sim::server::Server;
    use tsl_world::ObjectId;

    #[test]
    fn prepare_leader_ai_state_upgrades_consulars_before_ai_state_fix_and_respects_override() {
        let mut server = Server::blank_for_test();
        let masks = tsl_walkmesh::MaterialMasks { walkable: 0, walk_check: 0, line_of_sight: 0, all: 0 };
        let walkmesh = tsl_walkmesh::Area::new(
            &tsl_formats::lyt::Layout::default(),
            tsl_walkmesh::SurfaceMaterials::from_masks(masks),
            |_| Ok(None),
        )
        .unwrap();
        let mut area = tsl_sim::area::Area::new(tsl_world::Area::new(ObjectId(1)), walkmesh);

        // 1. Fresh Consular Exile PC at ai_state == 0: must upgrade to 13 BEFORE ai_state_fix!
        let pc_id = 0x7fff_ffffu32;
        let mut pc = tsl_world::Creature::new(ObjectId(pc_id));
        pc.stats.is_pc = 1;
        pc.party_member = 1;
        pc.stats.abilities = [10, 14, 14, 16, 12, 16];
        pc.stats.rules.class_count = 1;
        pc.stats.rules.classes[0].class = CLASS_JEDI_CONSULAR;
        pc.stats.rules.classes[0].level = 4;
        area.objects.insert(ObjectId(pc_id), tsl_sim::area::Thing::Creature(Box::new(tsl_sim::area::Creature {
            data: pc,
            pathfind: tsl_walkmesh::Walker::new(pc_id, 0.4, 0.4, 1.8),
        })));
        area.list.push(ObjectId(pc_id));

        // 2. Loaded save Kreia at un-overridden auto-default ai_state == 9: must upgrade to 13!
        let kreia_id = 0x100u32;
        let mut kreia = tsl_world::Creature::new(ObjectId(kreia_id));
        kreia.object.tag = b"Kreia".to_vec();
        kreia.party_member = 1;
        kreia.stats.ai_state = NPC_AISTYLE_PARTY_AGGRO;
        kreia.stats.abilities = [10, 16, 14, 16, 12, 12];
        kreia.stats.rules.class_count = 1;
        kreia.stats.rules.classes[0].class = CLASS_JEDI_CONSULAR;
        kreia.stats.rules.classes[0].level = 6;
        area.objects.insert(ObjectId(kreia_id), tsl_sim::area::Thing::Creature(Box::new(tsl_sim::area::Creature {
            data: kreia,
            pathfind: tsl_walkmesh::Walker::new(kreia_id, 0.4, 0.4, 1.8),
        })));
        area.list.push(ObjectId(kreia_id));

        server.area = Some(area);
        server.party.creatures = vec![pc_id, kreia_id];
        server.party.npcs = vec![-1, NPC_KREIA];
        let mut runner = Runner::new(server, tsl_nwscript::nss::Definitions::parse("").unwrap());

        prepare_leader_ai_state(&mut runner, pc_id);
        let pc_ai = runner.creature_of(pc_id).unwrap().data.stats.ai_state;
        assert_eq!(pc_ai, NPC_AISTYLE_JEDI_SUPPORT);
        assert_eq!(tsl_render::hud_callbacks::ai_state_fix(pc_ai), None);

        prepare_leader_ai_state(&mut runner, kreia_id);
        let kreia_ai = runner.creature_of(kreia_id).unwrap().data.stats.ai_state;
        assert_eq!(kreia_ai, NPC_AISTYLE_JEDI_SUPPORT);
        assert_eq!(tsl_render::hud_callbacks::ai_state_fix(kreia_ai), None);

        // 3. Explicit player override to Aggressive (9) stays 9 across frame-1 prepare!
        if let Some(tsl_sim::area::Thing::Creature(c)) =
            runner.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(kreia_id))
        {
            c.data.stats.ai_state = NPC_AISTYLE_PARTY_AGGRO;
        }
        mark_explicit_ai_style_override(&mut runner, kreia_id);
        prepare_leader_ai_state(&mut runner, kreia_id);
        assert_eq!(runner.creature_of(kreia_id).unwrap().data.stats.ai_state, NPC_AISTYLE_PARTY_AGGRO);
    }

    #[test]
    fn repair_kits_are_restricted_to_droid_leaders_and_medpacs_to_human_leaders() {
        // Human leader (race 6): Medpacs/Squad Recovery allowed on medical slot (kind 1), Repair Kits denied.
        assert_eq!(medical_slot_allowed(0x1a, Some(6), 1), Some(false), "human must not get repair kits");
        assert_eq!(medical_slot_allowed(0x1a, Some(6), 4), Some(false), "repair kits must not leak into stim slot");
        assert_eq!(medical_slot_allowed(0x2d, Some(6), 1), Some(true));
        assert_eq!(medical_slot_allowed(0x2f, Some(6), 1), Some(true));
        assert_eq!(medical_slot_allowed(0x19, Some(6), 1), Some(true));

        // Droid leader (race 5): Repair Kits allowed on medical slot (kind 1), human Medpacs denied.
        assert_eq!(medical_slot_allowed(0x1a, Some(5), 1), Some(true), "droid gets repair kits");
        assert_eq!(medical_slot_allowed(0x1a, Some(5), 4), Some(false), "repair kits stay in medical slot only");
        assert_eq!(medical_slot_allowed(0x2d, Some(5), 1), Some(false), "droid must not get human medpacs");
        assert_eq!(medical_slot_allowed(0x2f, Some(5), 1), Some(false));

        // Non-medical items (stims/shields) fall through to kind 4.
        assert_eq!(medical_slot_allowed(0x14, Some(6), 4), None);
        assert_eq!(medical_slot_allowed(0x0c, Some(6), 4), None);
    }
}
