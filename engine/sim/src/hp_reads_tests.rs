//! - GetNearestCreature's candidates: the same GetDead / / GetCurrentHitPoints(0)
//! - the movement AI's handlers: GetDead and GetCurrentHitPoints(0)
//!
//! Each skipped without the install.

use tsl_actions::ai_update::AiUpdateWorld;
use tsl_actions::move_checks::MoveCheckWorld;
use crate::perception::Senses;
use tsl_nwscript::commands::nearest::Candidate;

use crate::ai_update::SimAiUpdate;
use crate::host::SimCandidate;
use crate::move_checks::SimMoveChecks;
use crate::script::{Quiet, Runner};
use crate::test_world::{new_game, outsider, set_hit_points};

fn gone(r: &Runner, id: u32) -> Option<bool> {
    let data = r.creature_of(id).unwrap().data.clone();
    SimCandidate { c: &data, target_is_creature: false, seen_heard: (0, 0), rules: &r.server.rules, reputation: &|| None }.gone()
}

fn perceived_dead(r: &Runner, id: u32) -> bool {
    let area = r.server.area.as_ref().unwrap();
    crate::perception::SimSenses::new(&r.server, area).dead(id)
}

/// A creature that was killed after its file was read: its live points are 0, its raw field says 20.
#[test]
fn a_dead_creature_is_dead_whatever_its_save_field_says() {
    let Some((mut r, _)) = new_game() else { return };
    let id = outsider(&r);
    set_hit_points(&mut r, id, 20, 0);
    let mut observer = Quiet;
    assert_eq!(SimAiUpdate { r: &mut r, id, observer: &mut observer }.dead(), 1, "AIUpdate: GetDead");
    assert!(r.creature_of(id).unwrap().passed_over(), "NoCreaturesOnLine: GetDead");
    assert_eq!(gone(&r, id), Some(true), "GetNearestCreature: dead");
    assert_eq!(r.creature_scripts(id).map(|s| s.2), Some(true), "SpawnInHeartbeatPerception: GetDead");
    assert!(perceived_dead(&r, id), "perception: GetDead");
}

/// A creature whose save field holds 0 but whose points are 10 (a creature a script made, the
/// 101PER arrival save's player: that field 0, live points 26) is alive and walks.
#[test]
fn a_living_creature_is_alive_whatever_its_save_field_says() {
    let Some((mut r, _)) = new_game() else { return };
    let id = outsider(&r);
    set_hit_points(&mut r, id, 0, 10);
    let mut observer = Quiet;
    assert_eq!(SimAiUpdate { r: &mut r, id, observer: &mut observer }.dead(), 0, "AIUpdate: GetDead");
    assert_eq!(SimAiUpdate { r: &mut r, id, observer: &mut observer }.current_hit_points(), 10, "AIUpdate: GetCurrentHitPoints(0)");
    assert!(!r.creature_of(id).unwrap().passed_over(), "NoCreaturesOnLine");
    assert_eq!(gone(&r, id), Some(false), "GetNearestCreature");
    assert_eq!(r.creature_scripts(id).map(|s| s.2), Some(false), "SpawnInHeartbeatPerception");
    assert_eq!(SimMoveChecks { r: &mut r, id }.current_hit_points().ok(), Some(10), "the movement AI's GetCurrentHitPoints(0)");
    assert!(!perceived_dead(&r, id), "perception");
}

/// A party member is never GetDead (CSWSCreature::GetDead: set answers 0 whatever the
/// points), but at 0 points or below the creature test passes over him and a
/// GetNearestCreature search skips him; the points are read live in both.
#[test]
fn a_party_member_at_zero_points_is_passed_over_not_dead() {
    let Some((mut r, _)) = new_game() else { return };
    let pc = *r.server.party.creatures.first().expect("the player");
    set_hit_points(&mut r, pc, 24, 0);
    assert!(r.party_member(pc));
    let mut observer = Quiet;
    assert_eq!(SimAiUpdate { r: &mut r, id: pc, observer: &mut observer }.dead(), 0, "GetDead is false for a party member");
    assert_eq!(SimAiUpdate { r: &mut r, id: pc, observer: &mut observer }.current_hit_points(), 0);
    assert!(r.creature_of(pc).unwrap().passed_over(), "the creature test passes over a party member at 0");
    assert_eq!(gone(&r, pc), Some(true), "GetNearestCreature skips a party member at 0");
    assert!(!perceived_dead(&r, pc), "perception's GetDead: never a party member");
    // The raw field 24 does not make him walk: a move of the dying is refused.
    assert!(r.dead_or_dying(pc));
    set_hit_points(&mut r, pc, 0, 26);
    assert!(!r.dead_or_dying(pc), "live points 26 over a raw field of 0 walk");
}

#[test]
fn a_creature_with_the_players_flag_is_dead_only_below_minus_nine() {
    assert!(!crate::area::object_get_dead(-9, true) && crate::area::object_get_dead(-10, true));
    assert!(!crate::area::object_get_dead(1, false) && crate::area::object_get_dead(0, false));
    let Some((mut r, _)) = new_game() else { return };
    let id = outsider(&r);
    if let Some(crate::area::Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&tsl_world::ObjectId(id)) {
        c.data.stats.is_pc = 1;
    }
    set_hit_points(&mut r, id, 20, -5);
    let mut observer = Quiet;
    assert!(!r.get_dead(id), "Runner::get_dead");
    assert_eq!(SimAiUpdate { r: &mut r, id, observer: &mut observer }.dead(), 0, "AIUpdate: GetDead");
    assert!(!r.creature_of(id).unwrap().passed_over(), "NoCreaturesOnLine: GetDead");
    assert_eq!(gone(&r, id), Some(false), "GetNearestCreature");
    assert!(!perceived_dead(&r, id), "perception");
    assert_eq!(SimMoveChecks { r: &mut r, id }.dead().ok(), Some(0), "the movement AI's GetDead");
    assert!(!crate::event_handlers::dead(&r, id), "the handlers' GetDead");
    set_hit_points(&mut r, id, 20, -10);
    assert!(r.get_dead(id) && r.creature_of(id).unwrap().passed_over() && perceived_dead(&r, id));
    assert_eq!(gone(&r, id), Some(true));
}
