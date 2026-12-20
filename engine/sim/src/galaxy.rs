use tsl_nwscript::vm::Value;

use crate::script::Runner;

/// ShowPartySelectionGUI as the client is told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartySelectionOpen {
    /// The script run when the player is done.
    pub exit_script: String,
    /// The NPCs that must be in the party.
    pub forced: [i32; 2],
    /// : the screen may be left with Back.
    pub can_cancel: bool,
}

/// The galaxy map screens the scripts have asked for (the planet each), until a viewer takes them.
pub fn take_galaxy_opens(r: &mut Runner) -> Vec<i32> {
    std::mem::take(&mut r.server.client_galaxy_maps)
}

/// The party selection screens the scripts have asked for, until a viewer takes them.
pub fn take_party_selection_opens(r: &mut Runner) -> Vec<PartySelectionOpen> {
    std::mem::take(&mut r.server.client_party_selections)
}

pub fn show_galaxy_map(r: &mut Runner, a: &[Value]) {
    if let Some(Value::Int(planet)) = a.first() {
        r.server.client_galaxy_maps.push(*planet);
    }
}

/// ShowPartySelectionGUI: the script's name first, then (past two arguments) the two
/// NPC numbers, and (past three) the cancel flag; an argument not given keeps the handler's
/// default: -1, -1, 0.
pub fn show_party_selection(r: &mut Runner, a: &[Value]) {
    let Some(Value::String(script)) = a.first() else { return };
    let int = |i: usize, default: i32| match a.get(i) {
        Some(Value::Int(v)) => *v,
        _ => default,
    };
    let (n1, n2) = if a.len() > 2 { (int(1, -1), int(2, -1)) } else { (-1, -1) };
    let can_cancel = a.len() > 3 && int(3, 0) != 0;
    r.server.client_party_selections.push(PartySelectionOpen { exit_script: script.clone(), forced: [n1, n2], can_cancel });
}

// --- the party table's planet fields, for the screen ---------

use tsl_party::table as ptable;

/// : what GetPlanetAvailable answers
/// and the map's buttons show by.
pub fn planet_available(r: &mut Runner, planet: i32) -> u32 {
    crate::party_world::run(r, |w| ptable::planet_available(w, planet as u32))
}

pub fn planet_selectable(r: &mut Runner, planet: i32) -> u32 {
    crate::party_world::run(r, |w| ptable::planet_selectable(w, planet as u32))
}

/// The selected planet.
pub fn selected_planet(r: &mut Runner) -> i32 {
    crate::party_world::run(r, |w| tsl_party::int(w, tsl_party::at::GALAXY_SELECTED))
}

/// : the planet becomes the selected one if it is available.
pub fn select_planet(r: &mut Runner, planet: i32) {
    crate::party_world::run(r, |w| ptable::select_planet(w, planet));
}
