//! The party fights alongside its leader (needs the install and the 231TEL test save; skipped
//! without them): a cannok made to attack the player where the party stands, and the party's
//! members, run by their own k_hen_* scripts and k_ai_master on the VM, take it on round after
//! round through tsl-combat's rounds.
//!
//! What starts a party member's next round in the game is its OnEndCombatRound: EndCombatRound
//! runs the creature's ScriptEndRound (k_hen_combend01 -> k_ai_master 2003 ->
//! GN_DetermineCombatRound: ClearAllActions, ActionAttack). tsl-combat ran slot 1 there
//! (ScriptOnNotice, k_hen_percept01), which does nothing without a new perception, so after
//! the first round a party member stood with its combat action and nothing in its round.

use std::path::PathBuf;

use tsl_nwscript::vm::Value;
use tsl_sim::script::{Lenient, Runner};
use tsl_sim::server::Server;
use tsl_world::ObjectId;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

/// The 231TEL save loaded and its first cannok (hostile in the save) put 1.2 m from the player,
/// attacking it; None without the install or the save.
fn cannok_attacks_the_player() -> Option<(Runner, Lenient, Vec<u32>, u32)> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join("231TEL");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or 231TEL save; skipped");
        return None;
    }
    let server = Server::load_save(&game, &save).unwrap();
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(server, defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    r.queue_load_events();
    r.run_due_events(&mut lenient);
    tsl_sim::load::leader_change_begins(&mut r);
    tsl_sim::load::leader_set(&mut r);
    let party = r.server.party.creatures.clone();
    assert!(party.len() >= 3, "the save's party: {party:x?}");
    let area = r.server.area.as_ref().unwrap();
    let foe = area.list.iter().find(|id| area.creature(**id).is_some_and(|c| c.data.object.tag.eq_ignore_ascii_case(b"cannok"))).expect("a cannok").0;
    let at = area.creature(ObjectId(party[0])).unwrap().data.object.position.map(f32::from_bits);
    // It outlasts the fight.
    if let Some(tsl_sim::area::Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(foe)) {
        c.data.object.current_hp = 5000;
    }
    r.set_position(foe, [at[0] + 1.2, at[1], at[2]]);
    assert_eq!(r.action_call(foe, "ActionAttack", &[Value::Object(party[0]), Value::Int(0)], None), tsl_sim::actions::Called::Done);
    Some((r, lenient, party, foe))
}

#[test]
fn party_members_fight_round_after_round() {
    let Some((mut r, mut lenient, party, foe)) = cannok_attacks_the_player() else { return };
    r.attack_log = Some(Vec::new());
    let mut attacks = Vec::new();
    // 30 s at 30 frames a second.
    for _ in 0..900 {
        r.frame(33_333, &mut lenient);
        attacks.extend(r.attack_log.as_mut().unwrap().drain(..));
    }
    let on_foe = |who: u32| attacks.iter().filter(|a| a.attacker == who && a.target == foe).count();
    let foe_hp = r.creature_of(foe).map_or(0, |c| c.data.object.current_hp);
    eprintln!("attacks on the cannok {foe:#x}: {:?}; its hit points 5000 -> {foe_hp}; its attacks on the player {}", party.iter().map(|&p| (p, on_foe(p))).collect::<Vec<_>>(), attacks.iter().filter(|a| a.attacker == foe).count());
    // A round is 3 s: a member that fights round after round attacks a few times a round for
    // most of the 30 s (one that only answered the first perception attacked in one round). The
    // counts follow the dice: 9 and 9 until the load's SetLeader handed the old first slot's
    // perception over (rc-sim-wave1-gaps: its UpdateVisibleList(0) draws rand for its rolls),
    // 7 and 9 since, with the cannok stunned longer by the members' Critical Strikes.
    for &member in &party[1..] {
        assert!(on_foe(member) >= 6, "{member:#x} attacked the cannok {} times in 30 s", on_foe(member));
    }
    assert!(foe_hp < 5000 - 200, "the party's hits landed: {foe_hp}");
    assert!(attacks.iter().filter(|a| a.attacker == foe).count() >= 3, "the cannok fought on");
}
