//! The creature AI in the simulation. The decision is k_ai_master's (the script
//! host runs it); the engine code it and the combat round lean on is tsl-ai's. Here: what a
//! searcher's target search needs that tsl-world doesn't hold (`AiSenses`: the area's list
//! its visible list, the personal spaces, a line of sight over the area's walkmesh) and the
//! reputations both ways between it and every listed object, for the combat view
//! (`combat::with_view_for`).

use std::collections::HashMap;

use tsl_world::ObjectId;
use tsl_world::ai_view::{AiSenses, LineOfSight};

use crate::area::Thing;
use crate::script::Runner;

/// The AI can be switched off (TSL_SIM_NO_AI set): the round's search finds no target, as
/// before tsl-ai.
pub fn enabled() -> bool {
    std::env::var_os("TSL_SIM_NO_AI").is_none()
}

/// The searcher's senses, with no line of sight yet (`rooms_line_of_sight` borrows the area's
/// walkmesh beside the view's creatures).
pub fn senses_for(runner: &Runner, searcher: u32) -> Option<AiSenses<'static>> {
    let area = runner.server.area.as_ref()?;
    let list: Vec<u32> = area.list.iter().map(|o| o.0).collect();
    let mut objects = HashMap::new();
    let mut personal_spaces = HashMap::new();
    for &id in &list {
        match area.get(ObjectId(id)) {
            Some(Thing::Creature(c)) => {
                personal_spaces.insert(id, c.pathfind.personal_space);
            }
            Some(t) => {
                objects.insert(id, t.object().position.map(f32::from_bits));
            }
            None => {}
        }
    }
    let seen = runner.server.state(searcher).map(|s| s.perception.visible.iter().filter(|e| e.seen()).map(|e| e.id).collect()).unwrap_or_default();
    Some(AiSenses { searcher, list, objects, seen, personal_spaces, line_of_sight: Box::new(|_, _| None) })
}

/// CSWSObject::GetReputation both ways between the searcher and every object of the area's
/// list, as (of, toward, value) for `RulesView::reputations`.
pub fn reputations_for(runner: &Runner, searcher: u32) -> Vec<(u32, u32, i32)> {
    let Some(area) = runner.server.area.as_ref() else { return Vec::new() };
    let mut out = Vec::with_capacity(area.list.len() * 2);
    for o in &area.list {
        // runner.reputation(target, source): how the target regards the source, stored as
        // (source, target, r) - RulesView::reputations' order.
        if let Some(r) = runner.reputation(o.0, searcher) {
            out.push((searcher, o.0, r));
        }
        if let Some(r) = runner.reputation(searcher, o.0) {
            out.push((o.0, searcher, r));
        }
    }
    out
}

/// The line of sight the search draws, over the area's rooms (tsl-walkmesh's
/// ClearLineOfSight). The doors and placeables in the way aren't tested here: the view holds
/// the area's objects while the search runs (perception.rs's `line_of_sight` tests them).
pub fn rooms_line_of_sight(rooms: &tsl_walkmesh::Area) -> LineOfSight<'_> {
    Box::new(move |from, to| tsl_walkmesh::clear_line_of_sight(rooms, from, to, true, None).ok().map(|(clear, _)| clear))
}
