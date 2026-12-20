//! A fight in the simulation: an attack action against a hostile creature runs the combat
//! round through tsl-combat and lands its hits (needs the install and the arena save; skipped
//! without them).

use std::path::PathBuf;

use tsl_nwscript::vm::Value;
use tsl_sim::combat::{LAST_ATTACKER, field};
use tsl_sim::script::{Lenient, Runner};
use tsl_sim::server::Server;
use tsl_world::ObjectId;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn places() -> Option<(PathBuf, PathBuf)> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_ARENA_SAVE", "");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or arena save; skipped");
        return None;
    }
    Some((game, save))
}

fn hp(r: &Runner, id: u32) -> i32 {
    r.creature_of(id).map_or(-1, |c| c.data.object.current_hp as i32)
}

#[test]
fn an_attack_action_runs_the_round_and_lands_hits() {
    let Some((game, save)) = places() else { return };
    let server = Server::load_save(&game, &save).unwrap();
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(server, defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    r.queue_load_events();
    r.run_due_events(&mut lenient);
    tsl_sim::load::leader_change_begins(&mut r);
    tsl_sim::load::leader_set(&mut r);
    let player = r.server.party.creatures[0];
    let party = r.server.party.creatures.clone();
    let area = r.server.area.as_ref().expect("an area");
    let mut others: Vec<(u32, [f32; 3])> = area
        .list
        .iter()
        .filter_map(|id| area.creature(*id).map(|c| (id.0, c.data.object.position.map(f32::from_bits), c.data.object.current_hp)))
        .filter(|(id, _, hp)| !party.contains(id) && *hp > 0)
        .map(|(id, at, _)| (id, at))
        .collect();
    assert!(!others.is_empty(), "a creature outside the party to attack");
    let at = r.creature_of(player).expect("the player").data.object.position.map(f32::from_bits);
    others.sort_by(|a, b| {
        let d = |p: [f32; 3]| (p[0] - at[0]).powi(2) + (p[1] - at[1]).powi(2);
        d(a.1).total_cmp(&d(b.1))
    });
    let (target, target_at) = others[0];
    // Hostile, and within reach.
    if let Some(area) = r.server.area.as_mut()
        && let Some(tsl_sim::area::Thing::Creature(c)) = area.objects.get_mut(&ObjectId(target))
    {
        c.data.stats.faction = 1;
    }
    if let Some(area) = r.server.area.as_mut()
        && let Some(tsl_sim::area::Thing::Creature(c)) = area.objects.get_mut(&ObjectId(player))
    {
        c.data.object.position = [target_at[0] + 1.2, target_at[1], target_at[2]].map(f32::to_bits);
    }
    let before = hp(&r, target);
    assert!(before > 0);
    let called = r.action_call(player, "ActionAttack", &[Value::Object(target), Value::Int(0)], None);
    eprintln!("ActionAttack: {called:?}");
    let round = |r: &Runner| r.creature_of(player).map(|c| c.data.combat_round.get(0xa84, 4)).unwrap_or(0);
    let mut started = false;
    let mut attacked = false;
    for frame in 0..600 {
        r.frame(33_000, &mut lenient);
        if round(&r) == 1 {
            started = true;
        }
        if field(&r, target, LAST_ATTACKER) == player {
            attacked = true;
        }
        if frame % 60 == 0 {
            eprintln!("t={}s round active {} target hp {} attacker field {:#x}", frame / 30, round(&r), hp(&r, target), field(&r, target, LAST_ATTACKER));
        }
    }
    assert!(started, "the player's combat round never started");
    assert!(attacked, "no attack reached the target");
    assert!(hp(&r, target) < before, "no hit landed in 20 s: {} -> {}", before, hp(&r, target));
}

/// Who a creature's round is attacking.
fn attack_target(r: &Runner, id: u32) -> u32 {
    tsl_sim::combat::field(r, id, tsl_combat::creature_field::ATTACK_TARGET)
}

/// The AI chooses the attacks: two creatures of the arena made hostile next to
/// the player; the player attacks the first. Its k_ai_master (GN_DetermineCombatRound
/// through the script host) answers with ActionAttack on the player; when the first dies, the
/// player's round finds the second through tsl-ai's target search (CreateNewAttackActions ->
/// ) and attacks it without a new ActionAttack.
#[test]
fn the_ai_chooses_the_attacks() {
    let Some((game, save)) = places() else { return };
    let server = Server::load_save(&game, &save).unwrap();
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(server, defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    r.queue_load_events();
    r.run_due_events(&mut lenient);
    tsl_sim::load::leader_change_begins(&mut r);
    tsl_sim::load::leader_set(&mut r);
    let player = r.server.party.creatures[0];
    let party = r.server.party.creatures.clone();
    let area = r.server.area.as_ref().expect("an area");
    let at = r.creature_of(player).expect("the player").data.object.position.map(f32::from_bits);
    let mut others: Vec<(u32, f32)> = area
        .list
        .iter()
        .filter_map(|id| area.creature(*id).map(|c| (id.0, c.data.object.position.map(f32::from_bits), c.data.object.current_hp)))
        .filter(|(id, _, hp)| !party.contains(id) && *hp > 0)
        .map(|(id, p, _)| (id, (p[0] - at[0]).powi(2) + (p[1] - at[1]).powi(2)))
        .collect();
    assert!(others.len() >= 2, "two creatures outside the party");
    others.sort_by(|a, b| a.1.total_cmp(&b.1));
    let (first, second) = (others[0].0, others[1].0);
    for id in [first, second] {
        if let Some(area) = r.server.area.as_mut()
            && let Some(tsl_sim::area::Thing::Creature(c)) = area.objects.get_mut(&ObjectId(id))
        {
            c.data.stats.faction = 1;
            // The second outlasts the party's own attacks on it (its members fight too) until
            // the player turns to it; the first lasts long enough for its AI to strike back (the
            // attack and damage bonuses of the player's weapons, applied at load since
            // creature-stats, end it within four seconds otherwise).
            if id == second {
                c.data.object.current_hp = 5000;
            } else {
                c.data.object.current_hp = 400;
            }
        }
    }
    // The player 1.2 m from the first; the second 2 m from the player where the player's line
    // of sight (the search's: 1.5 m up, over the rooms) reaches it.
    let first_at = r.creature_of(first).unwrap().data.object.position.map(f32::from_bits);
    let me = [first_at[0] + 1.2, first_at[1], first_at[2]];
    r.set_position(player, me);
    let eyes = |p: [f32; 3]| [p[0], p[1], p[2] + 1.5];
    let spot = {
        let area = r.server.area.as_ref().unwrap();
        let los = tsl_sim::ai::rooms_line_of_sight(&area.walkmesh);
        [(2.0f32, 0.0f32), (0.0, 2.0), (0.0, -2.0), (1.4, 1.4), (1.4, -1.4)]
            .into_iter()
            .map(|(dx, dy)| [me[0] + dx, me[1] + dy, me[2]])
            .find(|&p| los(eyes(me), eyes(p)) == Some(true))
            .expect("a spot the player sees")
    };
    r.set_position(second, spot);
    r.action_call(player, "ActionAttack", &[Value::Object(first), Value::Int(0)], None);
    let mut first_struck_back = false;
    let mut first_died_at = None;
    let mut turned_to_second = false;
    for frame in 0..1800 {
        r.frame(33_000, &mut lenient);
        if field(&r, player, LAST_ATTACKER) == first || attack_target(&r, first) == player {
            first_struck_back = true;
        }
        if first_died_at.is_none() && hp(&r, first) <= 0 {
            first_died_at = Some(frame);
        }
        if first_died_at.is_some() && attack_target(&r, player) == second && field(&r, second, LAST_ATTACKER) == player {
            turned_to_second = true;
            break;
        }
    }
    eprintln!("first {first:#x} struck back {first_struck_back}, died at frame {first_died_at:?}; the player turned to the second {second:#x}: {turned_to_second}");
    assert!(first_struck_back, "the attacked creature's AI never attacked the player");
    assert!(first_died_at.is_some(), "the first creature never died");
    assert!(turned_to_second, "the player's round didn't find the second creature with the AI's target search");
}

/// The melee ranges are the game's (tsl-combat's `range`, AIActionPhysicalAttacks' measures):
/// for two creatures that don't duel, 1.6 plus both appearances' HITRADIUS, half a metre more
/// at most; the player put just inside that reach (beyond the old 2.3 m approximation when the
/// radii allow) attacks from where it stands, without walking.
#[test]
fn an_attack_within_the_games_reach_starts_without_a_move() {
    use tsl_world::rules::{Rules, Table};
    let Some((game, save)) = places() else { return };
    let server = Server::load_save(&game, &save).unwrap();
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(server, defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    r.queue_load_events();
    r.run_due_events(&mut lenient);
    tsl_sim::load::leader_change_begins(&mut r);
    tsl_sim::load::leader_set(&mut r);
    let player = r.server.party.creatures[0];
    let party = r.server.party.creatures.clone();
    let area = r.server.area.as_ref().expect("an area");
    let at = r.creature_of(player).expect("the player").data.object.position.map(f32::from_bits);
    let mut others: Vec<(u32, [f32; 3])> = area
        .list
        .iter()
        .filter_map(|id| area.creature(*id).map(|c| (id.0, c.data.object.position.map(f32::from_bits), c.data.object.current_hp)))
        .filter(|(id, _, hp)| !party.contains(id) && *hp > 0)
        .map(|(id, p, _)| (id, p))
        .collect();
    others.sort_by(|a, b| {
        let d = |p: [f32; 3]| (p[0] - at[0]).powi(2) + (p[1] - at[1]).powi(2);
        d(a.1).total_cmp(&d(b.1))
    });
    let (target, target_at) = others[0];
    let (desired, max) = tsl_sim::combat::attack_ranges(&mut r, player, target).expect("ranges for a creature target");
    let radius = |id: u32| {
        let row = r.creature_of(id).unwrap().data.appearance.appearance_type as i32;
        r.server.rules.float(Table::Appearance, row, "HITRADIUS").map_or(0.0, |(v, _)| v)
    };
    if desired != 1.4 {
        assert_eq!(desired, 1.6f32 + radius(player) + radius(target));
        assert_eq!(max, (desired as f64 + 0.5) as f32);
    } else {
        assert_eq!(max, (1.4f32 as f64 + 0.1f32 as f64) as f32);
    }
    eprintln!("desired {desired}, max {max}");
    if let Some(area) = r.server.area.as_mut()
        && let Some(tsl_sim::area::Thing::Creature(c)) = area.objects.get_mut(&ObjectId(target))
    {
        c.data.stats.faction = 1;
    }
    let start = [target_at[0] + max - 0.05, target_at[1], target_at[2]];
    if let Some(area) = r.server.area.as_mut()
        && let Some(tsl_sim::area::Thing::Creature(c)) = area.objects.get_mut(&ObjectId(player))
    {
        c.data.object.position = start.map(f32::to_bits);
    }
    r.action_call(player, "ActionAttack", &[Value::Object(target), Value::Int(0)], None);
    let mut started = false;
    for _ in 0..90 {
        r.frame(33_000, &mut lenient);
        let now = r.creature_of(player).unwrap().data.object.position.map(f32::from_bits);
        assert_eq!(now, start, "the player walked though in reach");
        if r.creature_of(player).is_some_and(|c| c.data.combat_round.get(0xa84, 4) == 1) {
            started = true;
            break;
        }
    }
    assert!(started, "the round never started");
}

/// The arena's runner, loaded as the game loads the save, with the party's leader set.
fn arena() -> Option<(Runner, Lenient)> {
    let (game, save) = places()?;
    let server = Server::load_save(&game, &save).unwrap();
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(server, defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    r.queue_load_events();
    r.run_due_events(&mut lenient);
    tsl_sim::load::leader_change_begins(&mut r);
    tsl_sim::load::leader_set(&mut r);
    Some((r, lenient))
}

/// The nearest living creature outside the party, made hostile, with the player 1.2 m from it.
fn hostile_next_to_player(r: &mut Runner) -> (u32, u32) {
    hostile_next_to_player_where(r, |_, _| true)
}

/// `hostile_next_to_player` over the creatures `keep` accepts.
fn hostile_next_to_player_where(r: &mut Runner, keep: impl Fn(&Runner, u32) -> bool) -> (u32, u32) {
    let player = r.server.party.creatures[0];
    let party = r.server.party.creatures.clone();
    let at = r.creature_of(player).expect("the player").data.object.position.map(f32::from_bits);
    let area = r.server.area.as_ref().expect("an area");
    let mut others: Vec<(u32, [f32; 3])> = area
        .list
        .iter()
        .filter_map(|id| area.creature(*id).map(|c| (id.0, c.data.object.position.map(f32::from_bits), c.data.object.current_hp)))
        .filter(|(id, _, hp)| !party.contains(id) && *hp > 0)
        .map(|(id, p, _)| (id, p))
        .collect();
    others.retain(|(id, _)| keep(r, *id));
    others.sort_by(|a, b| {
        let d = |p: [f32; 3]| (p[0] - at[0]).powi(2) + (p[1] - at[1]).powi(2);
        d(a.1).total_cmp(&d(b.1))
    });
    let (target, target_at) = *others.first().expect("a creature outside the party");
    if let Some(area) = r.server.area.as_mut()
        && let Some(tsl_sim::area::Thing::Creature(c)) = area.objects.get_mut(&ObjectId(target))
    {
        c.data.stats.faction = 1;
    }
    r.set_position(player, [target_at[0] + 1.2, target_at[1], target_at[2]]);
    (player, target)
}

#[test]
fn an_engaged_attack_shortens_each_round_by_the_pause_once() {
    let Some((mut r, mut lenient)) = arena() else { return };
    let (player, target) = hostile_next_to_player(&mut r);
    // The target not fighting anyone (the arena's creatures are, in the save): no round, no
    // attack targets, nothing queued, so the player's attack engages it.
    r.clear_all_actions(target, true);
    if let Some(area) = r.server.area.as_mut()
        && let Some(tsl_sim::area::Thing::Creature(c)) = area.objects.get_mut(&ObjectId(target))
    {
        let fields = std::mem::take(&mut c.data.combat_round.creature_fields);
        c.data.combat_round = Default::default();
        c.data.combat_round.creature_fields = fields;
        let fields = &mut c.data.combat_round.creature_fields;
        fields.retain(|f| ![tsl_combat::creature_field::LAST_ATTACK_TARGET.0, tsl_combat::creature_field::SECOND_TARGET.0].contains(&f.0));
        fields.push((tsl_combat::creature_field::LAST_ATTACK_TARGET.0, 0x7f00_0000));
        fields.push((tsl_combat::creature_field::SECOND_TARGET.0, 0x7f00_0000));
    }
    r.action_call(player, "ActionAttack", &[Value::Object(target), Value::Int(0)], None);
    let round = |r: &Runner, id: u32, at: usize| r.creature_of(id).map_or(0, |c| c.data.combat_round.get(at, 4));
    for _ in 0..300 {
        r.frame(33_000, &mut lenient);
        // AttacksStarted: the first attack has resolved.
        if round(&r, player, 0xab8) > 0 {
            break;
        }
    }
    assert!(round(&r, player, 0xab8) > 0, "the player's attack never resolved");
    let c = r.creature_of(player).unwrap();
    let rd = &c.data.combat_round;
    // The current attack's delay: the pause.
    let pause = rd.get(tsl_world::round::CombatRound::attack_offset(rd.current_attack()) + 8, 2) as i32;
    let (engaged, is_master) = (round(&r, player, 0xb08), round(&r, player, 0xb0c));
    let mine = round(&r, player, 0xa9c) as i32;
    let theirs = round(&r, target, 0xa9c) as i32;
    eprintln!("pause {pause}, engaged {engaged} master {is_master}; lengths: player {mine}, target {theirs}; target {target:#x} last {:#x} second {:#x} active {}", field(&r, target, tsl_combat::creature_field::LAST_ATTACK_TARGET), field(&r, target, tsl_combat::creature_field::SECOND_TARGET), round(&r, target, 0xa84));
    assert!(pause > 0, "the attack has no pause");
    assert_eq!((engaged, is_master), (1, 1), "the player is the engaged pair's master");
    assert_eq!(mine, 3000 - pause, "the attacker's round loses the pause once");
    assert_eq!(theirs, 3000 - pause, "the target's round loses the pause (the reaction it plays)");
}

/// The special attacks' saving throws are against the attacker's level (GetLevel(0) on its own
/// stats: for Power Attack's knockdown) plus its STR modifier, not the target's
/// level: the DC goes into the attacker's attack messages (SavingThrowRoll into the attack).
#[test]
fn a_special_attacks_save_is_against_the_attackers_level() {
    use tsl_combat::{AttackField, Attacks};
    use tsl_rules::CombatRounds as _;
    use tsl_rules::{Ability, CreatureStats as _, Creatures as _};
    let Some((mut r, mut lenient)) = arena() else { return };
    // A target its equipment makes immune to nothing (an Immunity property's effect, 22, would
    // stop the knockdown's saving throw: GetEffectImmunity).
    let (player, target) = hostile_next_to_player_where(&mut r, |r, id| r.creature_of(id).is_some_and(|c| !c.data.effects.iter().any(|e| e.kind == 22)));
    // Power Attack (feat 8) for the player.
    if let Some(area) = r.server.area.as_mut()
        && let Some(tsl_sim::area::Thing::Creature(c)) = area.objects.get_mut(&ObjectId(player))
        && !c.data.stats.rules.feats.contains(&8)
    {
        c.data.stats.rules.feats.push(8);
    }
    let levels = tsl_sim::combat::with_view(&mut r, &mut lenient, |v| {
        let mine = v.creature_stats(ObjectId(player)).unwrap();
        let theirs = v.creature_stats(ObjectId(target)).unwrap();
        let level = |s| tsl_rules::stats::level(v, s, false).unwrap() as i32;
        let (own, their, strength) = (level(mine), level(theirs), v.ability_modifier(mine, Ability::Str) as i32);
        let rd = tsl_combat::round::round_of(v, ObjectId(player)).unwrap();
        let a = v.attack(rd, 0);
        v.attack_set(a, AttackField::Special, 8);
        v.attack_set(a, AttackField::Result, 1);
        tsl_combat::special::melee_special_attacks(v, ObjectId(player), 0, Some(ObjectId(target))).unwrap();
        (own, their, strength)
    })
    .expect("a view");
    let (own, their, strength) = levels;
    let messages = r.creature_of(player).unwrap().data.combat_round.lists(0).messages.clone();
    let save = messages.iter().find(|m| m.kind == 1).expect("the target's saving throw, noted in the attack");
    eprintln!("levels: attacker {own}, target {their}; STR {strength}; save message {save:?}");
    assert_ne!(own, their, "the arena's pair should differ in level for this to tell");
    assert_eq!(save.ints[5] as i32, own + strength, "the DC is the attacker's level plus its STR modifier");
}

#[test]
fn an_idle_creature_forgets_whom_it_fought_and_its_attacker_masters_the_pair() {
    let Some((mut r, mut lenient)) = arena() else { return };
    let (player, target) = hostile_next_to_player(&mut r);
    r.clear_all_actions(target, true);
    let other = r.server.party.creatures.get(1).copied().unwrap_or(0x7f00_0000);
    if let Some(area) = r.server.area.as_mut()
        && let Some(tsl_sim::area::Thing::Creature(c)) = area.objects.get_mut(&ObjectId(target))
    {
        // The target's round as an earlier pair's master left it: engaged, master, the player
        // its last attack target and its slave.
        let fields = std::mem::take(&mut c.data.combat_round.creature_fields);
        c.data.combat_round = Default::default();
        c.data.combat_round.creature_fields = fields;
        c.data.combat_round.set(0xb08, 4, 1);
        c.data.combat_round.set(0xb0c, 4, 1);
        c.data.combat_round.set(0xb10, 4, target);
        c.data.combat_round.set(0xb14, 4, player);
        let fields = &mut c.data.combat_round.creature_fields;
        fields.retain(|f| ![tsl_combat::creature_field::LAST_ATTACK_TARGET.0, tsl_combat::creature_field::SECOND_TARGET.0].contains(&f.0));
        fields.push((tsl_combat::creature_field::LAST_ATTACK_TARGET.0, player));
        fields.push((tsl_combat::creature_field::SECOND_TARGET.0, other));
    }
    // One update (AIUpdate's RunActions) with nothing queued: the targets are forgotten.
    assert!(r.server.state(target).is_none_or(|s| s.actions.nodes.is_empty()));
    r.update_actions(target, &mut lenient);
    assert_eq!(field(&r, target, tsl_combat::creature_field::LAST_ATTACK_TARGET), 0x7f00_0000, "the idle creature's last attack target");
    assert_eq!(field(&r, target, tsl_combat::creature_field::SECOND_TARGET), 0x7f00_0000, "the idle creature's second target");
    r.clear_all_actions(target, true);
    r.action_call(player, "ActionAttack", &[Value::Object(target), Value::Int(0)], None);
    let round = |r: &Runner, id: u32, at: usize| r.creature_of(id).map_or(0, |c| c.data.combat_round.get(at, 4));
    for _ in 0..300 {
        r.frame(33_000, &mut lenient);
        if round(&r, player, 0xab8) > 0 {
            break;
        }
    }
    assert!(round(&r, player, 0xab8) > 0, "the player's attack never resolved: it waited as a slave");
    assert_eq!((round(&r, player, 0xb08), round(&r, player, 0xb0c)), (1, 1), "the player masters the pair");
}

/// ActionAttack calls AddAttackActions' queued path (p8 = 0): the attack goes into the
/// round (CSWSCombatRound::AddAttackAction) whatever the queue holds, and only the combat action
/// (0x3f) waits on GetNodeById(0x3f). A creature whose combat action is already queued gets the
/// new attack in its round all the same, and AIActionCombat turns it into the attack.
#[test]
fn action_attack_with_the_combat_action_queued_puts_the_attack_in_the_round() {
    use tsl_nwscript::commands::actions::{GROUP_NEW, kind};
    let Some((mut r, mut lenient)) = arena() else { return };
    let (player, attacker) = hostile_next_to_player(&mut r);
    r.queue_mut(attacker).add_to_front(kind::COMBAT, GROUP_NEW, vec![tsl_sim::actions::Param::Int(1)]);
    let actions = |r: &Runner| r.creature_of(attacker).map(|c| c.data.combat_round.actions.iter().map(|a| (a.kind, a.target)).collect::<Vec<_>>()).unwrap_or_default();
    let combat_nodes = |r: &Runner| r.server.state(attacker).map_or(0, |s| s.actions.nodes.iter().filter(|n| n.kind == kind::COMBAT).count());
    assert!(actions(&r).is_empty());
    let before = combat_nodes(&r);
    assert!(before >= 1);
    let called = r.action_call(attacker, "ActionAttack", &[Value::Object(player), Value::Int(0)], None);
    eprintln!("ActionAttack: {called:?}, round actions {:x?}, queue {:x?}", actions(&r), r.server.state(attacker).map(|s| s.actions.nodes.iter().map(|n| n.kind).collect::<Vec<_>>()));
    assert_eq!(actions(&r), vec![(1, player)], "the attack is in the round");
    assert_eq!(combat_nodes(&r), before, "no second combat action");
    let mut attacked = false;
    for _ in 0..120 {
        r.frame(33_000, &mut lenient);
        if attack_target(&r, attacker) == player {
            attacked = true;
            break;
        }
    }
    assert!(attacked, "AIActionCombat took the round's attack: the attack target is the player");
}
