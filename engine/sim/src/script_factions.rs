//! The faction script routines over the simulation, through tsl-world's
//! faction.rs (the CSWSFaction scans legacy-hook's world/batch20.rs runs over game memory):
//! GetFactionAverageGoodEvilAlignment, GetFactionAverageLevel, GetFactionAverageXP
//! GetFactionAverageReputation, GetFactionGold, GetFactionMostFrequentClass
//! GetFactionWeakestMember, GetFactionStrongestMember, GetFactionMostDamagedMember
//! GetFactionLeastDamagedMember, GetFactionBestAC, GetFactionWorstAC and GetFactionLeader.
//!
//! The simulation keeps the faction matrix (`Server::factions`) but no CSWSFaction member lists.
//! An NPC faction's members are taken as the area's creatures of that faction in id order: the
//! order LoadGIT's loads join them in (each creature's AddMember as it is loaded, the ids given
//! in the same order). Creatures the game keeps in the faction from the module's other areas
//! aren't in the simulation's one area, and a player's faction (not an NPC faction, built at run
//! time by CSWSFaction's player constructor) is left not modelled.

use tsl_nwscript::vm::Value;
use tsl_world::ObjectId;
use tsl_world::faction::{self as faction_ops, INVALID, Members};
use tsl_world::factions::{Faction, Manager};
use tsl_world::rules_view::RulesView;

use crate::area::Thing;
use crate::script::{Answer, Runner};

/// The routines this module answers.
pub const ROUTINES: [&str; 13] = [
    "GetFactionAverageGoodEvilAlignment",
    "GetFactionAverageLevel",
    "GetFactionAverageXP",
    "GetFactionAverageReputation",
    "GetFactionGold",
    "GetFactionMostFrequentClass",
    "GetFactionWeakestMember",
    "GetFactionStrongestMember",
    "GetFactionMostDamagedMember",
    "GetFactionLeastDamagedMember",
    "GetFactionBestAC",
    "GetFactionWorstAC",
    "GetFactionLeader",
];

const UNSURE: &str = "a faction scan the simulation can't answer (a read the rules leave, or where the game faults)";

/// The area's creatures as faction.rs reads them.
struct SimMembers<'a> {
    runner: &'a Runner,
    view: Option<RulesView<'a>>,
}

impl SimMembers<'_> {
    fn data(&self, id: u32) -> Option<&tsl_world::creature::Creature> {
        self.runner.creature_of(id).map(|c| &c.data)
    }
}

impl Members for SimMembers<'_> {
    fn creature(&self, id: u32) -> Option<bool> {
        Some(self.runner.creature_of(id).is_some())
    }
    fn level(&self, id: u32) -> Option<u8> {
        tsl_rules::stats::level(self.view.as_ref()?, ObjectId(id), false).ok()
    }
    fn experience(&self, id: u32) -> Option<i32> {
        Some(self.data(id)?.stats.experience as i32)
    }
    fn good_evil(&self, id: u32) -> Option<i16> {
        Some(self.data(id)?.stats.good_evil as i16)
    }
    fn classes(&self, id: u32) -> Option<Vec<u8>> {
        let r = &self.data(id)?.stats.rules;
        Some(r.classes.iter().take(r.class_count as usize).map(|c| c.class).collect())
    }
    fn player_character(&self, id: u32) -> Option<i32> {
        Some(self.data(id)?.stats.is_pc as i32)
    }
    /// the creature's PC flag, which the simulation keeps as the stats' (as
    /// event_handlers.rs's `dead` does).
    fn controlled(&self, id: u32) -> Option<i32> {
        Some(self.data(id)?.stats.is_pc as i32)
    }
    fn challenge_rating(&self, id: u32) -> Option<f32> {
        Some(f32::from_bits(self.data(id)?.stats.challenge_rating))
    }
    fn dead(&self, id: u32) -> Option<bool> {
        Some(crate::event_handlers::dead(self.runner, id))
    }
    fn party_member(&self, id: u32) -> Option<bool> {
        Some(self.runner.party_member(id))
    }
    fn max_hit_points(&self, id: u32) -> Option<i16> {
        tsl_rules::creature::max_hit_points_virtual(self.view.as_ref()?, ObjectId(id), true).ok()
    }
    fn current_hit_points(&self, id: u32) -> Option<i16> {
        let o = &self.data(id)?.object;
        Some((o.current_hp as u16).wrapping_add(o.bonus_hp as u16) as i16)
    }
    fn reputation(&self, target: u32, source: u32) -> Option<i32> {
        self.runner.reputation(target, source)
    }
    fn has_area(&self, id: u32) -> Option<bool> {
        Some(self.runner.server.area.as_ref().is_some_and(|a| a.get(ObjectId(id)).is_some()))
    }
    fn line_of_sight(&self, from: u32, to: u32) -> Option<bool> {
        let area = self.runner.server.area.as_ref()?;
        let (a, b) = (self.data(from)?.object.position(), self.data(to)?.object.position());
        tsl_walkmesh::clear_line_of_sight_whole(&area.walkmesh, area, a, b, Vec::new(), None, false).ok().map(|l| l.clear)
    }
}

/// The creature's faction as the simulation can list it: Ok(None) when it is no creature (the
/// routine's default); Err for a faction it can't list.
fn faction_of(runner: &Runner, id: u32) -> Result<Option<Faction>, &'static str> {
    let Some(c) = runner.creature_of(id) else { return Ok(None) };
    let index = c.data.stats.faction as i32;
    let count = runner.server.factions.count;
    if !(1..=count).contains(&index) {
        return Err("a player's faction (the simulation keeps no CSWSFaction lists)");
    }
    let Some(area) = runner.server.area.as_ref() else { return Err("no area") };
    let mut members: Vec<u32> = area
        .objects
        .iter()
        .filter_map(|(id, t)| match t {
            Thing::Creature(c) if c.data.stats.faction as i32 == index => Some(id.0),
            _ => None,
        })
        .collect();
    members.sort_unstable();
    Ok(Some(Faction { members, index, ..Faction::default() }))
}

/// One of `ROUTINES`, answered; None for another routine.
pub fn answer(runner: &Runner, name: &str, args: &[Value]) -> Option<Answer> {
    if !ROUTINES.contains(&name) {
        return None;
    }
    let object = |i: usize| match args.get(i) {
        Some(Value::Object(v)) => Some(*v),
        _ => None,
    };
    let int = |i: usize| match args.get(i) {
        Some(Value::Int(v)) => Some(*v),
        _ => None,
    };
    let id = object(0)?;
    let f = match faction_of(runner, id) {
        Ok(f) => f,
        Err(why) => return Some(Answer::NotModelled(why)),
    };
    let tables = runner.server.rules.rule_tables.as_ref();
    let creatures = match runner.server.area.as_ref() {
        Some(area) => area.objects.values().filter_map(|t| if let Thing::Creature(c) = t { Some(&c.data) } else { None }).collect(),
        None => Vec::new(),
    };
    let view = tables.map(|t| RulesView::new(t, creatures, crate::creature_stats::rules_server(runner)));
    let w = SimMembers { runner, view };
    let must_see = if args.len() > 1 { int(1).unwrap_or(1) } else { 1 };
    let int_of = |v: Option<i32>| v.map_or(Answer::NotModelled(UNSURE), |v| Answer::Push(vec![Value::Int(v)]));
    let obj_of = |v: Option<u32>| v.map_or(Answer::NotModelled(UNSURE), |v| Answer::Push(vec![Value::Object(v)]));
    let Some(f) = f else {
        return Some(match name {
            "GetFactionWeakestMember" | "GetFactionStrongestMember" | "GetFactionMostDamagedMember" | "GetFactionLeastDamagedMember" | "GetFactionBestAC"
            | "GetFactionWorstAC" | "GetFactionLeader" => obj_of(Some(INVALID)),
            _ => int_of(Some(-1)),
        });
    };
    Some(match name {
        "GetFactionAverageGoodEvilAlignment" => int_of(faction_ops::average_good_evil(&f, &w)),
        "GetFactionAverageLevel" => int_of(faction_ops::average_level(&f, &w)),
        "GetFactionAverageXP" => int_of(faction_ops::average_experience(&f, &w)),
        "GetFactionAverageReputation" => int_of(object(1).and_then(|t| faction_ops::average_reputation(&f, &w, t))),
        "GetFactionGold" => int_of(faction_ops::gold(&f, &w)),
        "GetFactionMostFrequentClass" => int_of(faction_ops::most_frequent_class(&f, &w)),
        "GetFactionWeakestMember" => obj_of(faction_ops::level_extreme(&f, &w, id, must_see, false)),
        "GetFactionStrongestMember" => obj_of(faction_ops::level_extreme(&f, &w, id, must_see, true)),
        "GetFactionMostDamagedMember" => obj_of(faction_ops::damage_extreme(&f, &w, id, must_see, true)),
        "GetFactionLeastDamagedMember" => obj_of(faction_ops::damage_extreme(&f, &w, id, must_see, false)),
        "GetFactionBestAC" | "GetFactionWorstAC" => obj_of(faction_ops::armor_class_extreme(&f, &w)),
        _ => {
            let m = Manager { count: runner.server.factions.count, ..Manager::default() };
            obj_of(faction_ops::leader(&f, Some(&m), &w))
        }
    })
}
