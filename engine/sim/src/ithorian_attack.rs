//! `204tel` Ithorian Compound Mercenary Attack Fixes & Atmosphere:
//!
//! 1. **Mercenary Leader Interrogation Fix (`merc_leader`, `merc_bguard1`, `merc_bguard2`):**
//!    In retail `204tel`, `203_merc005` (`merc_leader`) and his two bodyguards spawn with
//!    `FactionID = 2` (`Friendly_1`, which has reputation `0` toward `Hostile_1`) so they don't
//!    aggro the player before `merclead.dlg` runs `a_merclead`. However, the courtyard encounter
//!    squad `merc_main` (`FactionID = 1`, `Hostile_1`) spawns 13–19 m away on the other side of
//!    closed door `d_ith_office` — within `PercepRngDefault` (20 m) hearing range! Because
//!    `Friendly_1` and `Hostile_1` are mortal enemies, `merc_leader` hears his own mercenary
//!    allies through the closed door and sprints from Chodo Habat (`wp_mercl_01`) straight down
//!    to `d_ith_office`, piling up right in front of the door!
//!    Setting them to `FactionID = 5` (`Neutral`, reputation 50 toward both `Player` and
//!    `Hostile_1`) until `a_merclead` flips all three to `Hostile_1 (1)` keeps them strictly at
//!    their interrogation posts in front of Chodo Habat (and heals pre-existing saves where they
//!    already drifted to `d_ith_office` while the door is still closed).
//!
//! 2. **Fallen Ithorian Corpses During the Attack (Cleaned Up on Next Area Load):**
//!    While `203TEL_Czerka_Attack == 1 && 204TEL_Mercs_Dead < 3`, spawns 5 fallen Ithorian
//!    corpses (`pr_ith_corpse_1..5`) lying dead (`0x2716`) across the Reception Hall and
//!    Fountain Court on walkmesh-verified clear spots (never blocking doorways or planters).
//!    They remain on the floor through the fight and Chodo Habat's rescue, then are cleaned up
//!    automatically the next time `204tel` loads once Habat has been saved (`PR_204_ITH_CORPSES`).
//!
//! 3. **Dynamic Recessed Star Wars Emergency Lighting State (`is_ithorian_attack_active`):**
//!    Exposes the exact vanilla attack-active vs Habat-saved state so the renderer dynamically
//!    shifts the 48 recessed Star Wars louvered wall lights (`204telf mesh52`, `204tele mesh41`),
//!    ceiling rings (`mesh48`, `mesh35`), and room lights between pulsing crimson-red emergency
//!    alert during the attack and serene sanctuary cyan-white once Habat is saved.

use tsl_nwscript::commands::globals;
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::script::Runner;

/// Retail global: `1` while the Czerka mercenary raid on the Ithorian Compound is active,
/// `>= 2` once Chodo Habat has been rescued and acknowledged the attack's end.
pub const GLOBAL_CZERKA_ATTACK: &str = "203TEL_Czerka_Attack";
/// Retail global: incremented by `k_mercl_death.ncs` for each of the 3 office mercenaries
/// (`merc_leader`, `merc_bguard1`, `merc_bguard2`); reaching `3` saves Chodo Habat.
pub const GLOBAL_MERCS_DEAD: &str = "204TEL_Mercs_Dead";
/// Persistent `<= 21`-byte `KIND_NUMBER` global tracking attack-corpse lifecycle:
/// `0` = not spawned, `1` = spawned during attack, `2` = cleaned up on subsequent load.
pub const GLOBAL_ITH_CORPSES: &str = "PR_204_ITH_CORPSES";

const CORPSE_NONE: u8 = 0;
const CORPSE_PRESENT: u8 = 1;
const CORPSE_CLEANED: u8 = 2;

const FACTION_HOSTILE_1: u32 = 1;
const FACTION_FRIENDLY_1: u32 = 2;
const FACTION_STANDARD_NEUTRAL: u32 = 5;

/// Retail `appearance.2da` row `72` (`c_ithorian001`, Ithorian citizen).
const APP_ITHORIAN_CITIZEN: u16 = 72;
/// `CSWSObject` server animation ID for dead prone (`ANIMATION_LOOPING_DEAD_FRONT` / `0x2716`).
const ANIM_DEAD: u32 = 0x2716;

/// Canonical `204tel.git` interrogation positions in Chodo Habat's Sanctuary (`204tele`).
const CHODO_HABAT_POS: [f32; 2] = [-59.96, -23.80];
const MERC_POSTS: [(&[u8], [f32; 3]); 3] = [
    (b"merc_leader", [-61.10, -25.27, 0.0]),
    (b"merc_bguard1", [-58.85, -24.61, 0.0]),
    (b"merc_bguard2", [-57.27, -32.86, 0.0]),
];

/// Five walkmesh-verified (`material 10 Metal`, `Z = 0.0000`) open floor placements for fallen
/// Ithorian corpses during the `204tel` mercenary attack — every point is >= 2.5 m clear of all
/// `204tel.lyt` doors, planters, and Chodo Habat's office cutscene path!
pub const FALLEN_ITHORIAN_CORPSES: [(&[u8], [f32; 3], f32); 5] = [
    // Reception Hall (`204telf`), east & west of the reception desk
    (b"pr_ith_corpse_1", [-39.80, -26.20, 0.0], 0.85),
    (b"pr_ith_corpse_2", [-47.80, -30.50, 0.0], -2.15),
    // Fountain Court (`204tele`), west walkway, south-east fountain rim, and east vivarium approach
    (b"pr_ith_corpse_3", [-50.20, -46.80, 0.0], 1.40),
    (b"pr_ith_corpse_4", [-40.20, -54.80, 0.0], -0.65),
    (b"pr_ith_corpse_5", [-32.50, -45.50, 0.0], 2.60),
];

fn active_module_lower(runner: &Runner) -> String {
    let m = if !runner.server.module.name.is_empty() {
        &runner.server.module.name
    } else {
        &runner.server.module.entry_area
    };
    m.trim().to_ascii_lowercase()
}

fn ensure_number_global(runner: &mut Runner, name: &str) {
    let bytes = name.as_bytes();
    if globals::find(&runner.server.globals, bytes).is_none() {
        let _ = globals::add(&mut runner.server.globals, bytes, globals::KIND_NUMBER);
    }
}

fn get_global(runner: &Runner, name: &str) -> u8 {
    globals::get_value_number(&runner.server.globals, name.as_bytes()).1
}

fn set_global(runner: &mut Runner, name: &str, value: u8) {
    ensure_number_global(runner, name);
    globals::set_value_number(&mut runner.server.globals, name.as_bytes(), value);
}

/// Returns `true` strictly while the player is in `204tel` and the Czerka mercenary attack on
/// the Ithorian Compound is actively underway (before all 3 office mercenaries are defeated and
/// before Chodo Habat concludes his rescue state).
pub fn is_ithorian_attack_active(runner: &Runner) -> bool {
    active_module_lower(runner) == "204tel"
        && get_global(runner, GLOBAL_CZERKA_ATTACK) == 1
        && get_global(runner, GLOBAL_MERCS_DEAD) < 3
}

/// Returns `true` once Chodo Habat has been saved (either all 3 office mercenaries were killed
/// or `203TEL_Czerka_Attack` advanced past `1`).
pub fn is_ithorian_attack_resolved(runner: &Runner) -> bool {
    get_global(runner, GLOBAL_MERCS_DEAD) >= 3 || get_global(runner, GLOBAL_CZERKA_ATTACK) >= 2
}

fn door_is_closed(runner: &Runner, tag: &[u8]) -> bool {
    let Some(area) = runner.server.area.as_ref() else {
        return false;
    };
    area.list.iter().any(|&oid| {
        matches!(
            area.get(oid),
            Some(Thing::Door(d))
                if d.object.tag.eq_ignore_ascii_case(tag)
                    && d.current_open_state == crate::door::CLOSED
        )
    })
}

fn find_creature_by_tag(runner: &Runner, tag: &[u8]) -> Option<u32> {
    let area = runner.server.area.as_ref()?;
    area.list.iter().find_map(|&oid| match area.get(oid) {
        Some(Thing::Creature(c)) if c.data.object.tag.eq_ignore_ascii_case(tag) => Some(oid.0),
        _ => None,
    })
}

/// Keeps `merc_leader`, `merc_bguard1`, and `merc_bguard2` neutral (`FactionID = 5`) before
/// `a_merclead.ncs` turns them hostile (`FactionID = 1`), preventing them from hearing and
/// aggroing their own `Hostile_1` encounter allies (`merc_main`) through closed `d_ith_office`
/// and sprinting down to pile up in front of the door!
///
/// If a pre-existing save already stranded them near `d_ith_office` while `d_ith_office` is
/// still closed and they are not yet hostile, snaps them cleanly back to their canonical
/// interrogation waypoints facing Chodo Habat.
pub fn reconcile_204tel_merc_interrogation(runner: &mut Runner) {
    if !is_ithorian_attack_active(runner) {
        return;
    }
    let office_closed = door_is_closed(runner, b"d_ith_office");
    for &(tag, post) in &MERC_POSTS {
        let Some(cid) = find_creature_by_tag(runner, tag) else {
            continue;
        };
        let (faction, alive, pos) = {
            let Some(c) = runner.creature_of(cid) else {
                continue;
            };
            (
                c.data.stats.faction,
                (c.data.object.current_hit_points() as i32) > 0,
                c.data.object.position(),
            )
        };
        if !alive || faction == FACTION_HOSTILE_1 {
            continue;
        }
        // Switch `Friendly_1 (2)` -> `Neutral (5)` so they never fight `Hostile_1` mercs outside!
        if faction == FACTION_FRIENDLY_1 {
            if let Some(Thing::Creature(c)) = runner
                .server
                .area
                .as_mut()
                .and_then(|a| a.objects.get_mut(&ObjectId(cid)))
            {
                c.data.stats.faction = FACTION_STANDARD_NEUTRAL;
            }
            runner.clear_all_actions(cid, true);
        }
        // If `d_ith_office` is still closed and the mercenary wandered > 1.5 m away from their
        // interrogation post (e.g. sprinted down to `d_ith_office` in an earlier save), restore
        // them cleanly at their canonical waypoint facing Chodo Habat!
        let dist = (pos[0] - post[0]).hypot(pos[1] - post[1]);
        if office_closed && dist > 1.5 {
            runner.clear_all_actions(cid, true);
            let dx = CHODO_HABAT_POS[0] - post[0];
            let dy = CHODO_HABAT_POS[1] - post[1];
            let yaw = dy.atan2(dx);
            if let Some(Thing::Creature(c)) = runner
                .server
                .area
                .as_mut()
                .and_then(|a| a.objects.get_mut(&ObjectId(cid)))
            {
                c.data.object.set_position(post.map(f32::to_bits), false);
                c.data
                    .object
                    .set_orientation([yaw.cos(), yaw.sin(), 0.0].map(f32::to_bits));
            }
        }
    }
}

fn spawn_fallen_ithorian_corpses(runner: &mut Runner) -> usize {
    if get_global(runner, GLOBAL_ITH_CORPSES) != CORPSE_NONE {
        return 0;
    }
    let mut added = 0usize;
    for &(tag, pos, yaw) in &FALLEN_ITHORIAN_CORPSES {
        if find_creature_by_tag(runner, tag).is_some() {
            continue;
        }
        let id = runner.server.ids.allocate(false);
        let mut c = tsl_world::Creature::new(id);
        c.object.tag = tag.to_vec();
        c.object.set_position(pos.map(f32::to_bits), false);
        c.object
            .set_orientation([yaw.cos(), yaw.sin(), 0.0].map(f32::to_bits));
        c.object.max_hp = 20;
        c.object.set_current_hp(-11);
        c.current_hit_points_read = -11;
        c.object.animation = ANIM_DEAD;
        c.stats.first_name = tsl_world::loc::Loc {
            strref: u32::MAX,
            strings: vec![(0, b"Fallen Ithorian".to_vec())],
            fetched: false,
        };
        c.stats.is_pc = 0;
        c.player_created = 0;
        c.party_member = 0;
        c.commandable = 0;
        c.is_destroyable = 0;
        c.is_raiseable = 0;
        c.dead_selectable = 0;
        c.stats.race = 6;
        c.stats.gender = 0;
        c.stats.faction = FACTION_STANDARD_NEUTRAL;
        c.appearance.appearance_type = APP_ITHORIAN_CITIZEN;
        c.stats.appearance_type = APP_ITHORIAN_CITIZEN;
        c.stats.head = 0;
        c.stats.duplicating_head = 0xff;
        for slot in &mut c.scripts {
            slot.clear();
        }
        runner.server.register_creature(c, None);
        let state = runner.server.state_mut(id.0);
        state.spawned = true;
        state.commandable = false;
        state.destroyable = (0, 0, 0);
        state.motion.animation = ANIM_DEAD;
        added += 1;
    }
    set_global(runner, GLOBAL_ITH_CORPSES, CORPSE_PRESENT);
    added
}

fn cleanup_fallen_ithorian_corpses(runner: &mut Runner) -> usize {
    let mut removed = 0usize;
    let ids: Vec<u32> = runner
        .server
        .area
        .as_ref()
        .map(|area| {
            area.list
                .iter()
                .filter_map(|&oid| match area.get(oid) {
                    Some(Thing::Creature(c))
                        if c.data.object.tag.starts_with(b"pr_ith_corpse_") =>
                    {
                        Some(oid.0)
                    }
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    for id in ids {
        runner.destroy(id);
        removed += 1;
    }
    if removed > 0 || get_global(runner, GLOBAL_ITH_CORPSES) == CORPSE_PRESENT {
        set_global(runner, GLOBAL_ITH_CORPSES, CORPSE_CLEANED);
    }
    removed
}

/// Module-entry / save-load hook called by `phase_a::ensure_module_spawns` on every area load:
/// - Neutralizes & repositions `merc_leader`/`merc_bguard1`/`merc_bguard2` if the attack is active.
/// - Spawns the 5 fallen Ithorian corpses during the attack (`PR_204_ITH_CORPSES = 1`).
/// - Cleans up all fallen Ithorian corpses on the NEXT load of `204tel` once Chodo Habat is saved
///   (`PR_204_ITH_CORPSES = 2`), while leaving them undisturbed during the rescue visit itself!
pub fn ensure_module_hooks(runner: &mut Runner) -> usize {
    if active_module_lower(runner) != "204tel" {
        return 0;
    }
    ensure_number_global(runner, GLOBAL_ITH_CORPSES);
    if is_ithorian_attack_active(runner) {
        reconcile_204tel_merc_interrogation(runner);
        return spawn_fallen_ithorian_corpses(runner);
    }
    if is_ithorian_attack_resolved(runner) {
        cleanup_fallen_ithorian_corpses(runner);
    }
    0
}

/// Cheap per-frame sim hook (`Runner::frame`) while in `204tel`:
/// catches `merc_leader`/`merc_bguard1`/`merc_bguard2` on the exact frame `k_204tel_enter.ncs`
/// spawns them and spawns the fallen Ithorian corpses if the attack activates mid-load.
/// Intentionally does NOT delete corpses mid-session — cleanup runs strictly on next area load!
pub fn tick_204tel_attack(runner: &mut Runner) {
    if !is_ithorian_attack_active(runner) {
        return;
    }
    reconcile_204tel_merc_interrogation(runner);
    if get_global(runner, GLOBAL_ITH_CORPSES) == CORPSE_NONE {
        let _ = spawn_fallen_ithorian_corpses(runner);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::Server;
    use tsl_nwscript::nss::Definitions;

    fn make_204tel_runner() -> Runner {
        let mut server = Server::blank_for_test();
        server.module.name = "204tel".to_string();
        server.module.entry_area = "204tel".to_string();
        let area_id = server.ids.allocate(false);
        let mut area = crate::server::SimArea::new(
            tsl_world::Area::new(area_id),
            tsl_walkmesh::test_mesh::two_rooms(),
        );
        // Closed office door `d_ith_office`
        let door_id = server.ids.allocate(false);
        let mut d = tsl_world::Door::new(door_id);
        d.object.tag = b"d_ith_office".to_vec();
        d.current_open_state = crate::door::CLOSED;
        area.objects.insert(door_id, Thing::Door(Box::new(d)));
        area.add_to_list(door_id);
        server.area = Some(area);
        Runner::new(server, Definitions::parse("").unwrap())
    }

    #[test]
    fn merc_leader_is_neutralized_and_snapped_back_from_door_until_hostile() {
        let mut r = make_204tel_runner();
        set_global(&mut r, GLOBAL_CZERKA_ATTACK, 1);
        set_global(&mut r, GLOBAL_MERCS_DEAD, 0);

        // Spawn merc_leader with retail FactionID=2 stranded right in front of d_ith_office!
        let mid = r.server.ids.allocate(false);
        let mut m = tsl_world::Creature::new(mid);
        m.object.tag = b"merc_leader".to_vec();
        m.object.max_hp = 50;
        m.object.current_hp = 50;
        m.current_hit_points_read = 50;
        m.stats.faction = FACTION_FRIENDLY_1;
        m.object.set_position([-64.40f32, -36.90, 0.0].map(f32::to_bits), false);
        r.server.register_creature(m, None);

        tick_204tel_attack(&mut r);

        let c = r.creature_of(mid.0).expect("merc_leader present");
        assert_eq!(
            c.data.stats.faction, FACTION_STANDARD_NEUTRAL,
            "merc_leader must switch from Friendly_1 (2) to Neutral (5) so he never aggros merc_main"
        );
        let pos = c.data.object.position();
        assert!(
            (pos[0] - (-61.10)).abs() < 1e-3 && (pos[1] - (-25.27)).abs() < 1e-3,
            "stranded merc_leader must snap back to wp_mercl_01 in front of Chodo Habat: got {pos:?}"
        );

        // Once a_merclead flips him to Hostile_1 (1), we must NEVER touch his faction or position!
        if let Some(Thing::Creature(cr)) = r.server.area.as_mut().unwrap().objects.get_mut(&mid) {
            cr.data.stats.faction = FACTION_HOSTILE_1;
            cr.data.object.set_position([-63.0f32, -30.0, 0.0].map(f32::to_bits), false);
        }
        tick_204tel_attack(&mut r);
        let c = r.creature_of(mid.0).unwrap();
        assert_eq!(c.data.stats.faction, FACTION_HOSTILE_1);
        assert!((c.data.object.position()[1] - (-30.0)).abs() < 1e-3);
    }

    #[test]
    fn fallen_ithorian_corpses_spawn_during_attack_persist_until_reload_then_clean_up() {
        let mut r = make_204tel_runner();
        assert!(!is_ithorian_attack_active(&r));
        assert_eq!(ensure_module_hooks(&mut r), 0);

        // Attack begins!
        set_global(&mut r, GLOBAL_CZERKA_ATTACK, 1);
        set_global(&mut r, GLOBAL_MERCS_DEAD, 0);
        assert!(is_ithorian_attack_active(&r));
        assert_eq!(ensure_module_hooks(&mut r), 5);
        assert_eq!(get_global(&r, GLOBAL_ITH_CORPSES), CORPSE_PRESENT);
        for &(tag, _, _) in &FALLEN_ITHORIAN_CORPSES {
            let id = find_creature_by_tag(&r, tag).expect("fallen Ithorian corpse spawned");
            let c = r.creature_of(id).unwrap();
            assert!(r.get_dead(id), "fallen Ithorian corpse must satisfy get_dead()");
            assert!((c.data.object.current_hit_points() as i32) <= -11);
            assert_eq!(c.data.object.animation, ANIM_DEAD);
            assert_eq!(c.data.dead_selectable, 0);
        }

        // Player saves Chodo Habat (`204TEL_Mercs_Dead = 3`): lights turn normal immediately,
        // while corpses stay on the floor during THIS visit (`tick_204tel_attack` leaves them!).
        set_global(&mut r, GLOBAL_MERCS_DEAD, 3);
        assert!(!is_ithorian_attack_active(&r), "emergency red lights must turn off immediately when Habat is saved");
        assert!(is_ithorian_attack_resolved(&r));
        tick_204tel_attack(&mut r);
        assert!(find_creature_by_tag(&r, b"pr_ith_corpse_1").is_some(), "corpses remain until next area load");

        // Next time `204tel` loads (`ensure_module_hooks`), all corpses are cleaned up!
        ensure_module_hooks(&mut r);
        assert_eq!(get_global(&r, GLOBAL_ITH_CORPSES), CORPSE_CLEANED);
        for &(tag, _, _) in &FALLEN_ITHORIAN_CORPSES {
            assert!(find_creature_by_tag(&r, tag).is_none(), "corpse {tag:?} must be cleaned up on next load");
        }
    }

    #[test]
    fn live_204tel_fallen_ithorian_corpses_are_grounded_and_clear_of_all_doors() {
        let game = [
            std::env::var_os("REDEMPTION_GAME_DIR").map(std::path::PathBuf::from),
            std::env::var_os("TSL_GAME_DIR").map(std::path::PathBuf::from),
            Some(std::path::PathBuf::from(r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II")),
        ]
        .into_iter()
        .flatten()
        .find(|p| p.join("chitin.key").exists());
        let Some(game) = game else { return };
        let defs = crate::script::definitions(&game).expect("nwscript defs");
        let server = Server::load_module(&game, "204tel").expect("load 204tel");
        let r = Runner::new(server, defs);
        let area = r.server.area.as_ref().unwrap();
        let door_positions: Vec<[f32; 3]> = area
            .list
            .iter()
            .filter_map(|&oid| match area.get(oid) {
                Some(Thing::Door(d)) => Some(d.object.position()),
                _ => None,
            })
            .collect();
        for &(tag, pos, _) in &FALLEN_ITHORIAN_CORPSES {
            let pt = [pos[0], pos[1], pos[2] + 0.3];
            assert!(area.walkmesh.position_walkable(pt).unwrap_or(false), "{tag:?} must be walkable");
            let (wz, _) = area.walkmesh.compute_height(pt, true, None).expect("walkable height");
            assert!((pos[2] - wz).abs() < 0.05, "{tag:?} z={} vs wok={wz}", pos[2]);
            for dp in &door_positions {
                let d = (pos[0] - dp[0]).hypot(pos[1] - dp[1]);
                assert!(d >= 2.5, "{tag:?} too close to door ({d:.2}m < 2.5m)");
            }
        }
    }
}
