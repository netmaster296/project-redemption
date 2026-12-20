//! A co-op guest's attack order, as the host's server handles it ("The
//! guest's attack round"; legacy-hook's coop_orders.rs): on 231TEL's test save a party member
//! that is not the leader, with the party AI off for it (local boolean 87, k_inc_generic's
//! SW_FLAG_AI_OFF, which coop_orders.rs sets on a guest's creature), gets the client's attack
//! message (6/2) on a cannok 2 m away. Needs the install and the 231TEL test save
//! (TSL_GAME_DIR, TSL_TEST_SAVES); skipped without them.
//!
//! - As the game runs it: the order starts the round at once (AddAttackActions' queued path
//! then AIActionCombat takes the round's action), the creature attacks in that round, and
//! then stands: EndCombatRound gives the next round's attacks
//! (CreateNewAttackActions) only to the host client's player character, and runs every other
//! creature's ScriptEndRound, k_hen_combend01 -> k_ai_master, which the AI-off flag stops.
//! - With the creature counted as a player character at the round's end (what
//! `coop_guest_rounds = on` makes the game's test at answer), it fights on.

use std::path::PathBuf;

use tsl_nwscript::commands::globals::Kind;
use tsl_nwscript::commands::locals;
use tsl_sim::script::{Lenient, Runner};
use tsl_sim::server::Server;
use tsl_world::ObjectId;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn frame(major: u8, minor: u8, fields: &[&[u8]]) -> Vec<u8> {
    let mut f = vec![b'p', major, minor];
    for x in fields {
        f.extend_from_slice(x);
    }
    f
}

/// SW_FLAG_AI_OFF.
const AI_OFF: i32 = 87;

/// The 231TEL save loaded; the party's second member (a guest's creature in co-op) with its AI
/// off, and a cannok 2 m from it with hit points to outlast the test; None without the install.
fn guest_creature_and_a_cannok() -> Option<(Runner, Lenient, u32, u32)> {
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
    assert!(party.len() >= 2, "the save's party: {party:x?}");
    let guest = party[1];
    assert!(locals::set(&mut r.server.state_mut(guest).locals, AI_OFF, 1, Kind::Boolean));
    let area = r.server.area.as_ref().unwrap();
    let foe = area.list.iter().find(|id| area.creature(**id).is_some_and(|c| c.data.object.tag.eq_ignore_ascii_case(b"cannok"))).expect("a cannok").0;
    let at = area.creature(ObjectId(guest)).unwrap().data.object.position.map(f32::from_bits);
    if let Some(tsl_sim::area::Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(foe)) {
        c.data.object.current_hp = 5000;
    }
    r.set_position(foe, [at[0] + 2.0, at[1], at[2]]);
    Some((r, lenient, guest, foe))
}

/// The guest's clear and attack order, then 12 s (as the live test waited): the guest's
/// attacks on the cannok, and when the last one was (in frames).
fn order_and_fight(r: &mut Runner, lenient: &mut Lenient, guest: u32, foe: u32) -> (usize, usize) {
    // The guest's BNXC clear, then its 6/2 (the target's client id, attack kind 0). The host's
    // party doesn't join a guest's attack (coop_orders.rs answers the assist loop "solo"; net.rs
    // takes the creature out of the host's client party): the loop is left out by emptying the
    // simulation's party list for the call.
    r.clear_all_actions(guest, true);
    let party = std::mem::take(&mut r.server.party.creatures);
    let out = r.handle_client_frame(1, guest, &frame(6, 2, &[&(foe | 0x8000_0000).to_le_bytes(), &0u16.to_le_bytes()]));
    r.server.party.creatures = party;
    assert_eq!(out.handled.as_ref().map(|h| h.ret), Ok(Some(1)), "{out:?}");
    let kinds = r.server.state(guest).map(|s| s.actions.nodes.iter().map(|n| n.kind).collect::<Vec<_>>()).unwrap_or_default();
    assert_eq!(kinds, [0x3f], "the queued path: the combat action alone");
    r.attack_log = Some(Vec::new());
    let (mut count, mut last) = (0, 0);
    for i in 0..360 {
        r.frame(33_333, lenient);
        let n = r.attack_log.as_mut().unwrap().drain(..).filter(|a| a.attacker == guest && a.target == foe).count();
        if n > 0 {
            count += n;
            last = i;
        }
    }
    (count, last)
}

#[test]
fn a_guests_creature_with_its_ai_off_attacks_one_round_only() {
    let Some((mut r, mut lenient, guest, foe)) = guest_creature_and_a_cannok() else { return };
    let (count, last) = order_and_fight(&mut r, &mut lenient, guest, foe);
    eprintln!("{guest:#x}: {count} attacks on the cannok, the last in frame {last}");
    // The first round's attacks (one or two), all in its 3 s, then nothing.
    assert!((1..=2).contains(&count) && last < 90, "{count} attacks, the last in frame {last}");
    let kinds = r.server.state(guest).map(|s| s.actions.nodes.len()).unwrap_or(0);
    assert_eq!(kinds, 0, "it stands with nothing queued");
}

#[test]
fn counted_as_a_player_character_at_the_rounds_end_it_fights_on() {
    let Some((mut r, mut lenient, guest, foe)) = guest_creature_and_a_cannok() else { return };
    // tsl-sim's player character (EndCombatRound's test) is the party list's first creature.
    let i = r.server.party.creatures.iter().position(|&c| c == guest).unwrap();
    r.server.party.creatures.swap(0, i);
    let (count, last) = order_and_fight(&mut r, &mut lenient, guest, foe);
    eprintln!("{guest:#x} as the player character: {count} attacks on the cannok, the last in frame {last}");
    // A round is 3 s: three rounds or more in 12 s, the last attack in the final rounds.
    assert!(count >= 3 && last >= 240, "{count} attacks, the last in frame {last}");
}
