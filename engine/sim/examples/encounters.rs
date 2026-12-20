//! Lists the encounters of the install's modules: python-free survey for tests/encounters.rs.
//! `cargo run --release -p tsl-sim --example encounters [MODULE...]`

use std::path::PathBuf;

use tsl_sim::Thing;
use tsl_sim::server::Server;

fn main() {
    let game = std::env::var_os("TSL_GAME_DIR").map(PathBuf::from).unwrap_or_else(|| match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" }.into());
    let mut modules: Vec<String> = std::env::args().skip(1).collect();
    if modules.is_empty() {
        for e in std::fs::read_dir(game.join("modules")).unwrap().flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if let Some(m) = n.strip_suffix(".mod").or_else(|| n.strip_suffix(".rim")) {
                if !m.ends_with("_s") && !m.ends_with("_dlg") && !modules.iter().any(|x| x.eq_ignore_ascii_case(m)) {
                    modules.push(m.to_string());
                }
            }
        }
        modules.sort();
    }
    for m in modules {
        let Ok(server) = Server::load_module(&game, &m) else { continue };
        let Some(area) = server.area.as_ref() else { continue };
        let mut ids: Vec<_> = area.objects.iter().filter_map(|(id, t)| if let Thing::Encounter(e) = t { Some((id.0, e)) } else { None }).collect();
        ids.sort_by_key(|x| x.0);
        for (id, e) in ids {
            println!(
                "{m} {id:#x} tag {} active {} faction {} rec {} max {} creatures {} spawnpts {} points {} bounds {:?} reset {} respawns {} spawn_list {}",
                String::from_utf8_lossy(&e.object.tag), e.active, e.faction, e.rec_creatures, e.max_creatures, e.creatures.len(), e.spawn_points.len(), e.points.len(),
                e.bounds.map(f32::from_bits), e.reset, e.respawns as i32, e.spawn_entries.len()
            );
        }
    }
}
