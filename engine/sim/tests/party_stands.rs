//! Does a party member ever stand in front of a hostile and not fight? (needs the install and the
//! 301NAR-party test save; skipped without them.) Four hostile creatures are put round the player
//! at several distances, so the party's approach to them ends at the stop distance of its move
//! (AIActionMoveToPoint keeps it for a goal beyond it; the attack's move asks for
//! DesiredAttackRange, AIActionPhysicalAttacks ), and the fight runs for 40 s. Every frame
//! each party member's ground distance to the nearest living hostile is kept with what it did.
//! A party member within 3 m of a hostile with no attack of its own for 10 s and no cast
//! (action 0xf) on its queue stands there without fighting.
//!
//! Written for the fight replay's drop of 0xc on 0x2ea (tests/fight.rs), which looked like this
//! and was the replay's: the same run on master before that fix (c420b8f8) gives the same
//! frames as after it, a party that fights round after round. What the run does show, before and
//! after: a member that has not yet seen a hostile that came to it follows its leader for 3 to
//! 4 s before its first attack (queue 0x3d, FOLLOW_LEADER), and a round that opens with a cast has
//! no attack for the cast's seconds.

use std::collections::BTreeMap;
use std::path::PathBuf;

use tsl_nwscript::vm::Value;
use tsl_sim::script::{Lenient, Runner};
use tsl_sim::server::Server;
use tsl_world::ObjectId;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

const FRAME_US: u64 = 33_333;
const FOES: [&str; 4] = ["refugee", "duros", "commm3", "rodian"];
/// 10 s at 30 frames a second.
const STANDING: u32 = 300;

fn position(r: &Runner, id: u32) -> Option<[f32; 3]> {
    r.creature_of(id).map(|c| c.data.object.position.map(f32::from_bits))
}

fn ground(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

fn alive(r: &Runner, id: u32) -> bool {
    r.creature_of(id).is_some_and(|c| (c.data.object.current_hp as i32) > 0)
}

/// The save loaded, its party and the foes (hostile, 5000 hit points so the fight lasts, `ring`
/// metres from the player round the compass, the first attacking the player).
fn scene(ring: f32) -> Option<(Runner, Lenient, Vec<u32>, Vec<u32>)> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join("301NAR-party");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or 301NAR-party save; skipped");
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
    let at = position(&r, party[0]).unwrap();
    let mut foes = Vec::new();
    for (i, tag) in FOES.iter().enumerate() {
        let area = r.server.area.as_ref().unwrap();
        let foe = area.list.iter().find(|id| area.creature(**id).is_some_and(|c| c.data.object.tag.eq_ignore_ascii_case(tag.as_bytes()))).unwrap_or_else(|| panic!("no creature {tag}")).0;
        if let Some(tsl_sim::area::Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(foe)) {
            c.data.object.current_hp = 5000;
            c.data.object.max_hp = 5000;
            c.data.stats.faction = 1;
        }
        let a = (i as f32) * std::f32::consts::FRAC_PI_2;
        r.set_position(foe, [at[0] + ring * a.cos(), at[1] + ring * a.sin(), at[2]]);
        foes.push(foe);
    }
    assert_eq!(r.action_call(foes[0], "ActionAttack", &[Value::Object(party[0]), Value::Int(0)], None), tsl_sim::actions::Called::Done);
    Some((r, lenient, party, foes))
}

/// What a fight left: the stretches a member stood (member, from, to in seconds), the attacks
/// each creature resolved, and the party's ids.
struct Fought {
    standing: Vec<String>,
    attacks: BTreeMap<u32, u32>,
    party: Vec<u32>,
}

fn fight(ring: f32, seconds: u32) -> Option<Fought> {
    let (mut r, mut lenient, party, foes) = scene(ring)?;
    r.attack_log = Some(Vec::new());
    let mut last: BTreeMap<u32, u32> = party.iter().map(|&p| (p, 0)).collect();
    let mut stood: BTreeMap<u32, (u32, u32)> = BTreeMap::new();
    let mut standing = Vec::new();
    let mut attacks = BTreeMap::new();
    for frame in 1..=seconds * 30 {
        r.frame(FRAME_US, &mut lenient);
        for a in r.attack_log.as_mut().unwrap().drain(..) {
            *attacks.entry(a.attacker).or_insert(0u32) += 1;
            last.insert(a.attacker, frame);
        }
        for &p in &party[1..] {
            if !alive(&r, p) {
                continue;
            }
            let at = position(&r, p).unwrap();
            let near = foes.iter().copied().filter(|&f| alive(&r, f)).filter_map(|f| position(&r, f).map(|q| ground(at, q))).min_by(f32::total_cmp);
            let casting = r.server.state(p).is_some_and(|s| s.actions.nodes.iter().any(|n| n.kind == 0xf));
            if near.is_some_and(|d| d <= 3.0) && frame - last[&p] >= STANDING && !casting {
                stood.entry(p).or_insert((frame, 0)).1 = frame;
            } else if let Some((from, to)) = stood.remove(&p) {
                standing.push(format!("{p:#x} from {:.1} s to {:.1} s", from as f32 / 30.0, to as f32 / 30.0));
            }
        }
    }
    for (p, (from, to)) in stood {
        let queue: Vec<String> = r.server.state(p).map(|s| s.actions.nodes.iter().map(|n| format!("{:x}", n.kind)).collect()).unwrap_or_default();
        standing.push(format!("{p:#x} from {:.1} s to the end ({:.1} s), queue {queue:?}", from as f32 / 30.0, to as f32 / 30.0));
    }
    eprintln!("ring {ring}: attacks by attacker {attacks:x?}; foes' hit points {:?}; standing {standing:?}", foes.iter().map(|&f| r.creature_of(f).map(|c| c.data.object.current_hp as i32)).collect::<Vec<_>>());
    Some(Fought { standing, attacks, party })
}

#[test]
fn a_party_member_in_front_of_a_hostile_does_not_stand_without_fighting() {
    for ring in [7.0, 20.0] {
        let Some(f) = fight(ring, 40) else { return };
        assert!(f.standing.is_empty(), "ring {ring}: a party member stood within 3 m of a hostile for 10 s with no attack and no cast: {:?}", f.standing);
        // Both companions fought, round after round: a round is 3 s, so 40 s is a dozen attacks
        // (8 is what a fight that loses time to a cast and to the approach still makes).
        for &member in &f.party[1..] {
            let n = f.attacks.get(&member).copied().unwrap_or(0);
            assert!(n >= 8, "ring {ring}: {member:#x} attacked {n} times in 40 s: {:x?}", f.attacks);
        }
    }
}
