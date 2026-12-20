//! These pin the standalone flow itself: the old approximation (TSL_SIM_OLD_HEADS) queued one move and no
//! check, turn or attack node, never wrote the pathfinding record and never took a round action
//! but an attack.

use std::path::PathBuf;

use tsl_combat::Calls as _;
use tsl_combat::cast::Casts as _;
use tsl_combat::heads::{self, ActionNode, ActionParam, Approach, MoveToFront};
use tsl_combat::{CreatureField, Fields as _, RoundActionData, RoundValue, Rounds};
use tsl_sim::script::{Lenient, Quiet, Runner};
use tsl_sim::server::Server;
use tsl_world::ObjectId;
use tsl_world::heads_view::{HeadNode, HeadRecord};

const INVALID: u32 = 0x7f00_0000;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn arena() -> Option<(Runner, Lenient)> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_ARENA_SAVE", "");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or arena save; skipped");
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
    Some((r, lenient))
}

/// A CSWSCreature field as the view keeps it.
fn creature_field(r: &mut Runner, id: u32, at: u16) -> u32 {
    tsl_sim::combat::with_head_view(r, &mut Quiet, id, None, |v| v.creature_field(ObjectId(id), CreatureField(at, 4))).expect("the head view")
}

fn position(r: &Runner, id: u32) -> [f32; 3] {
    r.creature_of(id).expect("a creature").data.object.position.map(f32::from_bits)
}

/// The player and the nearest living creature outside the party, made hostile.
fn player_and_hostile(r: &mut Runner) -> (u32, u32) {
    let player = r.server.party.creatures[0];
    let party = r.server.party.creatures.clone();
    let at = position(r, player);
    let area = r.server.area.as_ref().expect("an area");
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
    let target = others.first().expect("a creature outside the party").0;
    if let Some(area) = r.server.area.as_mut()
        && let Some(tsl_sim::area::Thing::Creature(c)) = area.objects.get_mut(&ObjectId(target))
    {
        c.data.stats.faction = 1;
    }
    (player, target)
}

/// What the head reads about the pair before it runs (inputs, not the standalone flow's answers): the
/// choreographed state, DesiredAttackRange, MaxAttackRange, RangeWeaponEquipped, the target's
/// personal space, its area and position, and the leader.
#[derive(Debug, Clone, Copy)]
struct Inputs {
    choreographed: bool,
    desired: f32,
    max: f32,
    ranged: bool,
    space: f32,
    /// (the simulation sets it only through AddPartyMember and a player switch, so the
    /// save's player reads 0 here).
    party: bool,
    area: u32,
    target_at: [f32; 3],
    leader: u32,
}

fn inputs(r: &mut Runner, id: u32, target: u32) -> Inputs {
    use tsl_combat::heads::HeadCalls as _;
    tsl_sim::combat::with_head_view(r, &mut Quiet, id, Some(target), |v| {
        let c = ObjectId(id);
        let choreographed = tsl_combat::range::resolve_choreographed_state(v, c, target).unwrap();
        let desired = heads::desired_attack_range(v, c, target, choreographed).unwrap();
        let max = v.max_attack_range(c, target, choreographed as u32, 0).unwrap();
        let ranged = heads::range_weapon_equipped(v, c).unwrap();
        let space = v.personal_space(ObjectId(target)).unwrap();
        let party = tsl_rules::Creatures::party_member(v, c) != 0;
        let (_, area, target_at) = v.game_object(target).unwrap().expect("the target object");
        let leader = v.party_leader_id().unwrap();
        Inputs { choreographed, desired, max, ranged, space, party, area, target_at, leader }
    })
    .expect("the head view")
}

/// The attack node as AddAction(0xc, ...) lays it: forced, target, kind, animation, duration,
/// flag, the feat.
fn attack_node(target: u32) -> ActionNode {
    ActionNode { group: 7, words: vec![0, target, 1, 0x2719, 1500, 0, 0] }
}

/// The node AIActionPhysicalAttacks puts back at the front (ten pairs, the
/// first an integer, the target an object, the rest integers; group the node's ).
fn attack_again(node: &ActionNode, target: u32, animation: u32) -> HeadNode {
    let w = |i| node.word(i);
    HeadNode::Action {
        kind: 0xc,
        group: node.group,
        params: vec![
            ActionParam::Int(w(0)),
            ActionParam::Object(target),
            ActionParam::Int(w(2)),
            ActionParam::Int(animation),
            ActionParam::Int(w(4)),
            ActionParam::Int(w(5)),
            ActionParam::Int(w(6)),
            // Not forced: the three more are 0, 4, 0 (the head's defaults).
            ActionParam::Int(0),
            ActionParam::Int(4),
            ActionParam::Int(0),
        ],
    }
}

fn run_approach(r: &mut Runner, id: u32, target: u32, node: &mut ActionNode) -> (Approach, HeadRecord) {
    tsl_sim::combat::with_head_view(r, &mut Quiet, id, Some(target), |v| {
        let a = heads::approach(v, ObjectId(id), node).expect("the head answers");
        (a, v.combat.heads.clone())
    })
    .expect("the head view")
}

#[test]
fn out_of_reach_the_attack_goes_back_behind_the_check_the_turn_and_the_move() {
    let Some((mut r, _)) = arena() else { return };
    let (player, target) = player_and_hostile(&mut r);
    let at = position(&r, target);
    r.set_position(player, [at[0] + 1.2, at[1], at[2]]);
    let i = inputs(&mut r, player, target);
    assert_eq!(i.leader, player, "the player leads (the check and the move aren't the leader's alone)");
    // Out of reach: (max + 0.1)^2 below the squared ground distance.
    let away = i.max + 1.5;
    r.set_position(player, [i.target_at[0] + away, i.target_at[1], i.target_at[2]]);
    let mut node = attack_node(target);
    let before = node.clone();
    let (answer, rec) = run_approach(&mut r, player, target, &mut node);
    assert_eq!(answer, Approach::Return(heads::DONE));
    assert_eq!(node, before, "the node itself isn't written");
    let animation = if i.choreographed { heads::ANIMATION_CHOREOGRAPHED as u32 } else { 0x2719 };
    let range = if i.ranged { i.max } else { i.desired };
    let p = ObjectId(player);
    let expected = vec![
        (p, attack_again(&before, target, animation)),
        (
            p,
            HeadNode::Action {
                kind: 0x11,
                group: 7,
                params: vec![ActionParam::Object(target), ActionParam::Int(1), ActionParam::Float(range), ActionParam::Float(i.max), ActionParam::Int(1), ActionParam::Int(0), ActionParam::Int(i.ranged as u32)],
            },
        ),
        (p, HeadNode::Action { kind: 0x13, group: 7, params: vec![ActionParam::Object(target)] }),
        (p, HeadNode::Move(MoveToFront::new(7, i.target_at, i.area, target, 1, range, 0.0, i.ranged as u32))),
    ];
    assert_eq!(rec.nodes, expected);
    assert_eq!(rec.pathing, vec![(p, None, Some(0.0)), (p, Some(INVALID), None), (p, None, Some(i.desired - i.space)), (p, Some(target), None)]);
    let messages = if i.party { vec![(p, heads::PARTY_MESSAGE_ATTACKING), (p, heads::PARTY_MESSAGE_APPROACHING)] } else { vec![] };
    assert_eq!(rec.party_messages, messages);
    assert_eq!(creature_field(&mut r, player, 0x570), 3000, "the combat script timer");
    // The nodes went to the front of the queue in that order: the move runs first.
    let kinds: Vec<u32> = r.server.state(player).unwrap().actions.nodes.iter().take(4).map(|n| n.kind).collect();
    assert_eq!(kinds, [tsl_nwscript::commands::actions::kind::MOVE_TO_POINT, 0x13, 0x11, 0xc]);
}

#[test]
fn too_close_the_attacker_steps_back_to_the_desired_range() {
    let Some((mut r, _)) = arena() else { return };
    let (player, hostile) = player_and_hostile(&mut r);
    let at = position(&r, player);
    r.set_position(hostile, [at[0] + 1.4, at[1], at[2]]);
    let i = inputs(&mut r, hostile, player);
    assert!(!i.party);
    assert!(1.4f32 * 1.4 < i.desired * i.desired - 0.2, "1.4 m is too close for the desired range {}", i.desired);
    let own = position(&r, hostile);
    let mut node = attack_node(player);
    let before = node.clone();
    let (answer, rec) = run_approach(&mut r, hostile, player, &mut node);
    assert_eq!(answer, Approach::Return(heads::DONE));
    // The point, step by step as the game stores each float.
    let d = [own[0] - i.target_at[0], own[1] - i.target_at[1], 0.0f32];
    let n = tsl_combat::roll::normalize([-d[0], -d[1], -d[2]]);
    let scaled = n.map(|c| (i.desired as f64 * c as f64) as f32);
    let point = [i.target_at[0] - scaled[0], i.target_at[1] - scaled[1], i.target_at[2] - scaled[2]];
    // On the attacker's side, the desired range from the target.
    assert!(point[0] > i.target_at[0]);
    let h = ObjectId(hostile);
    let animation = if i.choreographed { heads::ANIMATION_CHOREOGRAPHED as u32 } else { 0x2719 };
    let expected = vec![(h, attack_again(&before, player, animation)), (h, HeadNode::Move(MoveToFront::new(7, point, i.area, INVALID, 0, 0.0, 0.0, 0)))];
    assert_eq!(rec.nodes, expected);
    assert_eq!(rec.pathing, vec![(h, None, Some(0.0)), (h, Some(INVALID), None)]);
    assert!(rec.party_messages.is_empty(), "not a party member");
}

#[test]
fn in_reach_the_round_starts_paused_and_the_attack_resolves() {
    let Some((mut r, _)) = arena() else { return };
    let (player, target) = player_and_hostile(&mut r);
    let at = position(&r, target);
    r.set_position(player, [at[0] + 1.2, at[1], at[2]]);
    let i = inputs(&mut r, player, target);
    // Between the desired range and the reach (too close only matters outside the party).
    let gap = (i.desired + i.max) / 2.0;
    r.set_position(player, [i.target_at[0] + gap, i.target_at[1], i.target_at[2]]);
    let d2 = gap * gap;
    let reach = (i.max + 0.1) * (i.max + 0.1);
    assert!(d2 < reach && d2 >= i.desired * i.desired - 0.2, "{gap} m is in reach and not too close (max {}, desired {})", i.max, i.desired);
    let round = |r: &Runner, at: usize| r.creature_of(player).unwrap().data.combat_round.get(at, 4);
    assert_eq!(round(&r, 0xab8), 0);
    let mut node = attack_node(target);
    let (answer, rec) = run_approach(&mut r, player, target, &mut node);
    let Approach::Engage(e) = answer else { panic!("in reach the head goes on: {answer:?}") };
    assert!(rec.nodes.is_empty(), "nothing queued: {:?}", rec.nodes);
    assert!(!e.thrown);
    assert_eq!(e.distance2, heads::ground_distance2(position(&r, player), i.target_at));
    let (answer, resolved) = tsl_sim::combat::with_head_view(&mut r, &mut Quiet, player, Some(target), |v| {
        let a = heads::engage(v, ObjectId(player), &mut node, &e).expect("the round half answers");
        (a, v.resolving.first().map(|r| r.0))
    })
    .expect("the head view");
    assert_eq!(answer, heads::DONE);
    assert_eq!(resolved, Some(target), "ResolveAttack ran on the target");
    assert_eq!(round(&r, 0xa84), 1, "the round is active");
    assert_eq!(round(&r, 0xab8), 1, "one attack started");
    assert_eq!(round(&r, 0xaa8), 1, "paused");
    assert_eq!(round(&r, 0xaac), player, "by the attacker");
    assert_eq!(creature_field(&mut r, player, 0x550), target, "the last attack target");
}

#[test]
fn the_combat_action_takes_the_round_s_head_when_it_may() {
    let Some((mut r, _)) = arena() else { return };
    let (player, hostile) = player_and_hostile(&mut r);
    let at = position(&r, player);
    r.set_position(hostile, [at[0] + 1.2, at[1], at[2]]);
    let run = |r: &mut Runner, setup: &dyn Fn(&mut tsl_world::rules_view::RulesView, ObjectId)| {
        let (a, word) = tsl_sim::combat::with_head_view(r, &mut Quiet, hostile, Some(player), |v| {
            let c = ObjectId(hostile);
            setup(v, c);
            let mut node = ActionNode { group: 3, words: vec![1] };
            let a = heads::ai_action_combat(v, c, &mut node).expect("the combat action answers");
            (a, node.word(0))
        })
        .expect("the head view");
        let left: Vec<u8> = r.creature_of(hostile).unwrap().data.combat_round.actions.iter().map(|a| a.kind).collect();
        (a, word, left)
    };
    let pause = RoundActionData { due: 0, kind: 3, duration: 700, target: INVALID, ..RoundActionData::default() };
    let with_head = |v: &mut tsl_world::rules_view::RulesView, c: ObjectId, paused: u32, started: u32, active: u32| {
        v.round_actions_clear(c).unwrap();
        v.round_action_push(c, pause.clone()).unwrap();
        v.round_set(c, RoundValue::Timer, 0);
        v.round_set(c, RoundValue::Paused, paused);
        v.round_set(c, RoundValue::AttacksStarted, started);
        v.round_set(c, RoundValue::Active, active);
    };
    assert_eq!(run(&mut r, &|v, c| with_head(v, c, 1, 0, 1)), (heads::IN_PROGRESS, 1, vec![3]), "paused: nothing taken");
    assert_eq!(run(&mut r, &|v, c| with_head(v, c, 0, 1, 1)), (heads::IN_PROGRESS, 1, vec![3]), "an attack started, active");
    assert_eq!(run(&mut r, &|v, c| with_head(v, c, 0, 1, 0)), (heads::DONE, 1, vec![3]), "an attack started, inactive");
    // Not due yet (its due time past the timer): says nothing is due.
    let later = |v: &mut tsl_world::rules_view::RulesView, c: ObjectId| {
        with_head(v, c, 0, 0, 1);
        v.round_actions_clear(c).unwrap();
        v.round_action_push(c, RoundActionData { due: 500, ..pause.clone() }).unwrap();
    };
    assert_eq!(run(&mut r, &later), (heads::IN_PROGRESS, 1, vec![3]), "not due");
    assert_eq!(run(&mut r, &|v, c| with_head(v, c, 0, 0, 1)), (heads::IN_PROGRESS, 0, vec![]), "taken: the node's first word 0");
    let round = |r: &Runner, at: usize, width: u8| r.creature_of(hostile).unwrap().data.combat_round.get(at, width);
    assert_eq!((round(&r, 0xb1c, 1), round(&r, 0xb24, 1)), (3, 3), "the taken kind");
    assert_eq!((round(&r, 0xaa8, 4), round(&r, 0xaac, 4), round(&r, 0xab0, 4)), (1, hostile, 700), "paused by the creature for the action's duration");
}
