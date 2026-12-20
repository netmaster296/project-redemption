//! Nothing here changes what the simulation does: every note is made from state the handlers
//! already hold. A line that would repeat every update (the game's retry loop of a move that
//! finds no path asks again every tenth of a second) is printed the first time and then at its
//! 10th, 100th and 1000th time, with the count.

use crate::actions::{Node, Param};
use crate::script::Runner;

/// How long (game time) the tail of a party member's queue may stay unchanged, the creature
/// standing where it stands, before the line that says what it waits for: the longest wait the
/// game's own actions make (a pathfinding wait is 2 to 4 s, a use's opening animation a second
/// or two) with room to spare.
pub const STUCK_MS: u32 = 6000;

/// The reason for an answer 3 this port gave because it does not model what the handler met
/// (tsl-actions or tsl-walkmesh declined, or no handler is wired): not one of the game's tests.
pub const NOT_MODELLED: &str = "this port does not model the case the handler met (declined, counted in actions_not_modelled): not the game's answer";

/// An action this port could not run (`NOT_MODELLED`): counted, and the reason left for `failed`
/// unless the handler already gave one.
pub fn not_modelled(runner: &mut Runner, kind: u32) {
    *runner.stats.actions_not_modelled.entry(kind).or_default() += 1;
    runner.stats.action_why.get_or_insert_with(|| NOT_MODELLED.to_string());
}

/// One line in the presentation log.
pub fn note(runner: &mut Runner, line: String) {
    let log = &mut runner.server.presentation.log;
    if log.len() >= crate::module_change::KEEP {
        log.remove(0);
    }
    log.push(format!("actions: {line}"));
}

/// A line that may come again: the first time as it is, then at the 10th, 100th and 1000th time
/// with the count. `key` says what is the same (an object, an action type, a reason).
pub fn note_keyed(runner: &mut Runner, key: (u32, u32, &str), line: String) {
    let k = (key.0, key.1, hash(key.2));
    let seen = runner.stats.action_seen.entry(k).or_insert(0);
    *seen += 1;
    let n = *seen;
    match n {
        1 => note(runner, line),
        10 | 100 | 1000 => note(runner, format!("{line} [the {n}th time]")),
        _ => {}
    }
}

/// Whether `note_keyed` with this key would write its line now (the first time, the 10th, 100th and 1000th),
/// for a line that costs something to make.
pub fn will_note(runner: &Runner, key: (u32, u32, &str)) -> bool {
    let n = runner.stats.action_seen.get(&(key.0, key.1, hash(key.2))).copied().unwrap_or(0) + 1;
    matches!(n, 1 | 10 | 100 | 1000)
}

fn hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// An object as a line names it: its id and its tag.
pub fn who(runner: &Runner, id: u32) -> String {
    let tag = crate::dialogue::tag_of(runner, id).map(|t| String::from_utf8_lossy(&t).into_owned()).unwrap_or_default();
    format!("{id:#x} ({tag})")
}

/// The name RunActions' switch gives an action type (`tsl_actions::run::CALLS`), with the address
/// of the handler it calls.
pub fn action_name(kind: u32) -> String {
    match tsl_actions::run::CALLS.iter().find(|c| c.kind == kind) {
        Some(c) => format!("action {kind:#x} {} (handler {:#x})", c.name, c.function),
        None => format!("action {kind:#x}"),
    }
}

/// The node's target (its first parameter) when it is an object, as a line names it; else the
/// empty text.
pub fn target_of(runner: &Runner, node: &Node) -> String {
    match node.params.first() {
        Some(Param::Object(o)) if *o != tsl_nwscript::commands::INVALID => format!(" on {}", who(runner, *o)),
        _ => String::new(),
    }
}

/// The queue as a line lists it: each action's type, the head first.
pub fn queue_list(runner: &Runner, id: u32) -> String {
    let Some(s) = runner.server.state(id) else { return "[]".into() };
    let kinds: Vec<String> = s.actions.nodes.iter().map(|n| format!("{:#x}", n.kind)).collect();
    format!("[{}]", kinds.join(", "))
}

/// RunActions' answer 3 for an action: who ran it, what it was, and the reason the handler
/// gave (`InteractWorld::refused`, or a note the move handler left), if it gave one.
pub fn failed(runner: &mut Runner, id: u32, node: &Node) {
    // Only what a player queued or a script queued for a creature that matters: every object's
    // failed wait would flood the log (a door's, a trigger's), so the party's and the actions
    // that carry a target say it, and the rest only count.
    let why = runner.stats.action_why.take();
    let party = runner.party_member(id);
    if !party && why.is_none() {
        return;
    }
    let reason = why.unwrap_or_else(|| "the handler gave no reason (answer 3 from a test this port does not name yet)".to_string());
    let line = format!("{} of {}{} (group {}) failed, RunActions deletes it: {reason}", action_name(node.kind), who(runner, id), target_of(runner, node), node.group);
    let key = (id, node.kind, reason.clone());
    note_keyed(runner, (key.0, key.1, &key.2), line);
}

/// A queue emptied by ClearAllActions: what it held, who asked is the caller's (`caller`).
pub fn dropped(runner: &mut Runner, id: u32, nodes: &[Node], kept: usize, why: &str) {
    if nodes.is_empty() || !runner.party_member(id) {
        return;
    }
    let kinds: Vec<String> = nodes.iter().map(|n| format!("{:#x}", n.kind)).collect();
    let by = match runner.stats.scripts_running.last() {
        Some((script, object)) => format!(", asked by the script {script} running on {}", who(runner, *object)),
        None => ", asked by the game's own code (an action, an event or the client's input)".to_string(),
    };
    let line = format!("ClearAllActions on {} dropped {} of its {} queued actions [{}]{by} ({why})", who(runner, id), nodes.len() - kept, nodes.len(), kinds.join(", "));
    note(runner, line);
}

/// ActionPlayAnimation / PlayAnimation with a negative duration: why no action was queued
/// and what the engine does instead (`Runner::play_animation_at_once` did it): for an animation constant
/// from 0 to 46 or above 10000 it calls the object's virtual 0x7c, SetAnimation, at once with the mapped
/// animation, and for any other it does nothing.
pub(crate) fn negative_animation(name: &str, done: &crate::actions::AtOnce) -> String {
    let crate::actions::AtOnce { animation, seconds, played } = done;
    match played {
        Some((mapped, via)) => format!(
            "{name} with a negative duration ({seconds}): the engine queues no action and calls the object's SetAnimation at once, for the constant {animation} (via {via}) with the model's animation {mapped:#x}"
        ),
        None => format!(
            "{name} with a negative duration ({seconds}) on animation {animation}, which is neither 0 to 46 nor above 10000: the engine queues no action and does nothing"
        ),
    }
}

/// A script's or the viewer's `Action*` call that added nothing to a party member's queue: why
/// (`why`: the call's own reason, as `negative_animation` gives one), else what the call's gates
/// read (the caller is an object of the area, a creature, and takes commands: SetCommandable, a
/// stun or a conversation's hold).
pub fn not_queued(runner: &mut Runner, me: u32, name: &str, why: Option<&str>) {
    let commandable = runner.commandable(me);
    let by = match runner.stats.scripts_running.last() {
        Some((script, object)) => format!(", asked by the script {script} running on {}", who(runner, *object)),
        None => ", asked by the game's own code (the client's input or a drive)".to_string(),
    };
    let reason = match why {
        Some(why) => why.to_string(),
        None => format!("the call's gate refused it (the creature takes commands: {commandable}; an object of the area: {})", runner.thing(me).is_some()),
    };
    let line = format!("{name} on {} added nothing to its queue{by}: {reason}", who(runner, me));
    note_keyed(runner, (me, 0xffff, name), line);
}

/// What a party member's queue was doing when it was last looked at.
#[derive(Clone, Debug, Default)]
pub struct Watch {
    /// The queue's last action (the one a player or a script queued: the handlers put what they
    /// add at the head), by type, group and first parameter.
    pub signature: (u32, u16, u32),
    /// How near the creature has come to what it walks to (`goal`), in centimetres: the closest
    /// yet. A walk that ends Blocked every cycle moves back and forth (0.14 m in the prologue's
    /// gate) without coming nearer; only coming 5 cm nearer is progress. Without a goal, where
    /// the creature stands (rounded to 5 cm) is the measure.
    pub nearest: i32,
    /// Where it stood (rounded to 5 cm), for a queue with no goal.
    pub at: [i32; 3],
    /// The world time the signature first held, or the last progress.
    pub since: (u32, u32),
    /// The line was said for this signature.
    pub said: bool,
}

fn rounded(p: [f32; 3]) -> [i32; 3] {
    p.map(|v| (v * 20.0).round() as i32)
}

/// What the queue walks to: the goal of its first move to a point (parameters 0 to 2), else the
/// last action's target object (its first parameter) where it stands.
fn goal(runner: &Runner, id: u32) -> Option<[f32; 3]> {
    let s = runner.server.state(id)?;
    if let Some(n) = s.actions.nodes.iter().find(|n| n.kind == tsl_nwscript::commands::actions::kind::MOVE_TO_POINT) {
        return Some([n.float(0), n.float(1), n.float(2)]);
    }
    match s.actions.nodes.back()?.params.first()? {
        Param::Object(o) if *o != tsl_nwscript::commands::INVALID && *o != id => runner.thing(*o).map(|t| t.object().position()),
        _ => None,
    }
}

/// Each frame's look at the party's queues (`Runner::frame`): an action that has stood at the
/// tail of a queue for `STUCK_MS`, the creature coming no nearer to what it walks to (or, with
/// nothing to walk to, not moving), says once what it waits for.
pub fn watch(runner: &mut Runner) {
    let members: Vec<u32> = runner.server.party.creatures.clone();
    let now = runner.now();
    for id in members {
        let Some(thing) = runner.thing(id) else { continue };
        let position = thing.object().position();
        let at = rounded(position);
        let Some(state) = runner.server.state(id) else { continue };
        let Some(tail) = state.actions.nodes.back() else {
            runner.stats.action_watch.remove(&id);
            continue;
        };
        let first = tail.params.first().map_or(0, |p| match p {
            Param::Object(o) => *o,
            Param::Int(v) => *v as u32,
            _ => 0,
        });
        let signature = (tail.kind, tail.group, first);
        let distance = goal(runner, id).map(|g| {
            let d = [g[0] - position[0], g[1] - position[1], g[2] - position[2]];
            ((d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() * 100.0).round() as i32
        });
        let w = runner.stats.action_watch.entry(id).or_default();
        let progress = match distance {
            Some(cm) => cm + 5 <= w.nearest,
            None => w.at != at,
        };
        if w.signature != signature {
            *w = Watch { signature, nearest: distance.unwrap_or(i32::MAX), at, since: now, said: false };
            continue;
        }
        if progress {
            w.nearest = distance.unwrap_or(i32::MAX);
            w.at = at;
            w.since = now;
            w.said = false;
            continue;
        }
        if w.said {
            continue;
        }
        let waited = runner.server.clock.subtract(now, w.since).map_or(0, |d| d.1 + d.0.wrapping_mul(86_400_000));
        if waited < STUCK_MS {
            continue;
        }
        if let Some(w) = runner.stats.action_watch.get_mut(&id) {
            w.said = true;
        }
        let line = waiting(runner, id);
        note(runner, line);
    }
}

/// What the client party's follow movement holds for a follower (tsl-sim's `ClientFollow`): its follow mode, how
/// far it stands from the follow point it heads for and from the leader, and whether the follow
/// walk itself stood it: last call for it made no move in x or y and told its client creature to look
/// at the leader (CSWCCreature::LookAt(leader, 8.0); a call that moved it looks at OBJECT_INVALID). That is the game's
/// own answer, not a distance this port picked.
struct FollowState {
    kind: i32,
    from_point: f32,
    from_leader: f32,
    /// The length of the follower's formation offset: its formation spot is the point the walk heads
    /// for plus the offset turned by the point's angle, so a follower at rest in mode 1 or 6 stands about that far from the
    /// follow point.
    offset: f32,
    stood: bool,
}

/// None for a creature with no slot in the party the follow movement keeps (the leader, a creature outside the
/// party, a sim whose follow movement is off).
fn follow_state(runner: &Runner, id: u32) -> Option<FollowState> {
    use tsl_party::client_party::layout;
    let follow = &runner.server.party.client_follow;
    let index = follow.index_of(id).filter(|&i| i > 0)?;
    let image = follow.image.as_ref()?;
    let word = |offset: usize| image.read(layout::slot(index as i32, offset));
    let point = [0, 1, 2].map(|k| f32::from_bits(word(layout::FOLLOW_POINT + 4 * k)));
    let here = runner.thing(id)?.object().position();
    let leader = runner.thing(image.read(layout::slot(0, layout::ID))).map_or(here, |t| t.object().position());
    let flat = |a: [f32; 3], b: [f32; 3]| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt();
    let leader_id = image.read(layout::slot(0, layout::ID));
    let stood = follow.looks.get(&id) == Some(&leader_id);
    let offset = flat([0, 1, 2].map(|k| f32::from_bits(word(layout::OFFSET + 4 * k))), [0.0; 3]);
    Some(FollowState { kind: word(layout::STATE) as i32, from_point: flat(here, point), from_leader: flat(here, leader), offset, stood })
}

/// The line for an action still waiting: the queue, and what its head is waiting for.
fn waiting(runner: &Runner, id: u32) -> String {
    let Some(s) = runner.server.state(id) else { return String::new() };
    let tail = s.actions.nodes.back().map(|n| format!("{}{} (group {})", action_name(n.kind), target_of(runner, n), n.group)).unwrap_or_default();
    let head = s.actions.nodes.front().map(|n| action_name(n.kind)).unwrap_or_default();
    let at = runner.thing(id).map_or([0.0; 3], |t| t.object().position());
    let m = &s.motion;
    let last = match m.stop {
        Some(stop) => format!("the last move ended {stop:?}"),
        None => "no move has ended yet".to_string(),
    };
    let dialog = if runner.server.dialogue.gui_state != 0 { format!("; the GUI's dialog state is {} (a conversation is starting or up)", runner.server.dialogue.gui_state) } else { String::new() };
    // : a client steers it. Its walk is UpdateState's quick walk, and AIActionMoveToPoint
    // answers "in progress" at once while the movement state is 0, 4, 5 or 6.
    let steered = if runner.steered(id) {
        let held = if matches!(m.movement_state, 0 | 4 | 5 | 6) { ": AIActionMoveToPoint waits on the quick walk" } else { "" };
        format!("client-steered{held}")
    } else {
        String::new()
    };
    let state = follow_state(runner, id);
    let follow = state
        .as_ref()
        .map(|f| format!("the party's follow movement: mode {}, {:.1} m from the follow point it heads for, {:.1} m from the leader", f.kind, f.from_point, f.from_leader))
        .unwrap_or_default();
    // A follower the follow walk itself stood is where the engine leaves it, not stuck: it goes when the leader's trail moves it.
    if let Some(f) = state.filter(|f| f.stood) {
        return format!(
            "{} stands at ({:.2}, {:.2}, {:.2}) by the party's follow walk: follow mode {}, {:.1} m from the follow point it heads for (its formation offset is {:.1} m long), {:.1} m from the leader; it goes on when the leader's trail takes it",
            who(runner, id),
            at[0],
            at[1],
            at[2],
            f.kind,
            f.from_point,
            f.offset,
            f.from_leader,
        );
    }
    format!(
        "{} has stood at ({:.2}, {:.2}, {:.2}) for {} s (no nearer what it walks to) with {tail} still on its queue {}: the head is {head}, movement state {}{steered}, {last}{dialog}{follow}",
        who(runner, id),
        at[0],
        at[1],
        at[2],
        STUCK_MS / 1000,
        queue_list(runner, id),
        m.movement_state,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::area::Thing;

    /// An answer 3 this port gave because it does not model what the handler met says so, not that
    /// an exe test it cannot name refused it; a reason the handler gave stays.
    #[test]
    fn a_handler_this_port_declined_says_so() {
        let Some((mut r, _)) = crate::test_world::new_game() else { return };
        let pc = *r.server.party.creatures.first().expect("the player");
        let node = Node { kind: 0xb, group: 7, params: Vec::new(), clearable: true };
        r.server.presentation.log.clear();
        r.stats.action_why = None;
        not_modelled(&mut r, node.kind);
        failed(&mut r, pc, &node);
        let line = r.server.presentation.log.last().cloned().unwrap_or_default();
        assert!(line.contains("failed, RunActions deletes it") && line.contains(NOT_MODELLED), "{line}");
        assert!(r.stats.actions_not_modelled.get(&0xb).is_some_and(|&n| n >= 1));
        // A handler's own reason is not replaced.
        r.stats.action_why = Some("the game's test (0x1234)".into());
        not_modelled(&mut r, node.kind);
        assert_eq!(r.stats.action_why.as_deref(), Some("the game's test (0x1234)"));
    }

    /// A creature that moves back and forth (a walk that ends Blocked every cycle moves 0.14 m)
    /// but comes no nearer what it walks to has stood still all the same: the line comes once
    /// after `STUCK_MS`, and it says the player is client-steered.
    #[test]
    fn a_walker_that_comes_no_nearer_is_said_to_stand() {
        use tsl_nwscript::commands::actions::kind;
        let Some((mut r, mut lenient)) = crate::test_world::new_game() else { return };
        for _ in 0..10 {
            r.frame(33_333, &mut lenient);
        }
        let pc = crate::dialogue::player_creature(&r);
        assert!(r.server.party.creatures.contains(&pc));
        let start = r.thing(pc).unwrap().object().position();
        let far = r.server.area.as_ref().unwrap().list.iter().map(|o| o.0).filter(|&o| o != pc).max_by(|&a, &b| {
            let d = |o: u32| r.thing(o).map_or(0.0, |t| {
                let p = t.object().position();
                (p[0] - start[0]).powi(2) + (p[1] - start[1]).powi(2)
            });
            d(a).total_cmp(&d(b))
        }).expect("an object");
        r.queue_mut(pc).nodes.clear();
        r.queue_mut(pc).add(kind::WAIT, 0x7200, vec![Param::Float(100.0)]);
        r.queue_mut(pc).add(kind::USE_OBJECT, 0x7201, vec![Param::Object(far)]);
        r.server.presentation.log.clear();
        for i in 0..(8 * 30) {
            let x = if i % 2 == 0 { start[0] } else { start[0] + 0.14 };
            r.set_position(pc, [x, start[1], start[2]]);
            r.frame(33_333, &mut lenient);
        }
        let lines: Vec<String> = r.server.presentation.log.iter().filter(|l| l.contains("has stood at")).cloned().collect();
        assert_eq!(lines.len(), 1, "{:#?}", r.server.presentation.log);
        assert!(lines[0].contains("client-steered") && lines[0].contains("no nearer what it walks to"), "{}", lines[0]);
    }

    /// A follow-leader action RunActions deletes names the game's test that refused it
    /// where the line used to say the handler gave no reason: the player's (the leader's) own queue
    /// holds one when a module is entered, and it fails.
    #[test]
    fn a_follow_leader_that_fails_says_which_exe_test_refused_it() {
        let Some((mut r, _)) = crate::test_world::new_game() else { return };
        let pc = *r.server.party.creatures.first().expect("the player");
        let node = Node { kind: 0x3d, group: 1, params: Vec::new(), clearable: true };
        r.server.presentation.log.clear();
        r.stats.action_why = None;
        let answer = r.move_check(pc, &node);
        assert!(matches!(answer, tsl_nwscript::commands::actions::Outcome::Failed), "{answer:?}");
        failed(&mut r, pc, &node);
        let line = r.server.presentation.log.last().cloned().unwrap_or_default();
        assert!(line.contains("ActionFollowLeader") && line.contains("internal") && line.contains("the test at 0x5bf9"), "{line}");
        assert!(!line.contains("gave no reason"), "{line}");
    }

    /// The first object of the new game's area that is a placeable (`door`: false) or a door.
    fn first_of(r: &crate::script::Runner, door: bool) -> Option<u32> {
        let area = r.server.area.as_ref()?;
        area.list.iter().map(|i| i.0).find(|&id| matches!(r.thing(id), Some(Thing::Door(_)) if door) || matches!(r.thing(id), Some(Thing::Placeable(_)) if !door))
    }

    fn animation_of(r: &crate::script::Runner, id: u32) -> u32 {
        match r.thing(id) {
            Some(Thing::Creature(_)) => r.server.state(id).map_or(0, |s| s.motion.animation),
            Some(thing) => thing.object().animation,
            None => 0,
        }
    }

    /// ActionPlayAnimation and PlayAnimation with a negative duration: no action is queued, and
    /// for a constant from 0 to 46 or above 10000 the object's SetAnimation (virtual 0x7c) is called at once
    /// with the MAPPED animation: CSWSCreature::SetAnimation for a creature, CSWSObject::SetAnimation for a
    /// placeable or a door. Any other constant does nothing. The line says which.
    #[test]
    fn a_negative_animation_duration_plays_at_once_as_expected() {
        use tsl_nwscript::vm::Value;
        let Some((mut r, _)) = crate::test_world::new_game() else { return };
        let pc = *r.server.party.creatures.first().expect("the player");
        let queued = |r: &crate::script::Runner, id: u32| r.server.state(id).map_or(0, |s| s.actions.nodes.len());
        let before = queued(&r, pc);
        let ready = tsl_nwscript::commands::actions::ANIMATION_READY as u32;
        assert_eq!(animation_of(&r, pc), ready);

        // The player: 35 maps to 0x28b2, the call a_grenn_intro makes for the
        // player and Kreia. The line names the routine and says what the engine does, not that a gate refused it.
        r.server.presentation.log.clear();
        let called = r.action_call(pc, "ActionPlayAnimation", &[Value::Int(35), Value::Float(1.0), Value::Float(-1.0)], None);
        assert!(matches!(called, crate::actions::Called::Done), "{called:?}");
        assert_eq!(animation_of(&r, pc), 0x28b2, "the creature's SetAnimation was not called");
        assert_eq!(queued(&r, pc), before, "a negative duration queues nothing");
        let line = r.server.presentation.log.last().cloned().unwrap_or_default();
        assert!(line.contains("added nothing to its queue") && line.contains("a negative duration (-1)"), "{line}");
        assert!(line.contains("calls the object's SetAnimation at once") && line.contains("0x28b2") && line.contains("CSWSCreature::SetAnimation"), "{line}");
        assert!(!line.contains("gate refused") && !line.contains("client-side"), "{line}");
        assert!(r.stats.engine_not_modelled.keys().all(|k| !k.contains("a negative duration")), "it is modelled now");

        // The model's own (above 10000): the constant less 10000; PlayAnimation too.
        r.action_call(pc, "PlayAnimation", &[Value::Int(10000 + 0x2790), Value::Float(1.0), Value::Float(-2.5)], None);
        assert_eq!(animation_of(&r, pc), 0x2790);
        assert_eq!(queued(&r, pc), before);

        // A constant that is neither 0 to 46 nor above 10000 (113 is a creature's) does nothing, and says so.
        r.server.presentation.log.clear();
        r.stats.action_seen.clear();
        r.action_call(pc, "ActionPlayAnimation", &[Value::Int(113), Value::Float(1.0), Value::Float(-1.0)], None);
        assert_eq!(animation_of(&r, pc), 0x2790, "113 is not played at once");
        let line = r.server.presentation.log.last().cloned().unwrap_or_default();
        assert!(line.contains("does nothing") && line.contains("113"), "{line}");

        // A creature outside the party is played at once too, and the line is made for it (no party gate).
        let other = crate::test_world::outsider(&r);
        r.server.presentation.log.clear();
        r.action_call(other, "ActionPlayAnimation", &[Value::Int(35), Value::Float(1.0), Value::Float(-1.0)], None);
        assert_eq!(animation_of(&r, other), 0x28b2);
        assert!(r.server.presentation.log.last().is_some_and(|l| l.contains("calls the object's SetAnimation at once") && l.contains(&format!("{other:#x}"))), "{:?}", r.server.presentation.log.last());

        // A placeable: the table at maps every constant of the two ranges to 10000, and CSWSObject::SetAnimation stores it.
        {
            let placeable = first_of(&r, false).expect("a placeable in 001EBO");
            r.server.area.as_mut().unwrap().objects.get_mut(&tsl_world::ObjectId(placeable)).unwrap().object_mut().set_animation(7);
            r.server.presentation.log.clear();
            r.action_call(placeable, "ActionPlayAnimation", &[Value::Int(3), Value::Float(1.0), Value::Float(-1.0)], None);
            assert_eq!(animation_of(&r, placeable), 10000);
            assert!(r.server.presentation.log.last().is_some_and(|l| l.contains("CSWSObject::SetAnimation")), "{:?}", r.server.presentation.log.last());
        }
        // A door: the script's own value.
        {
            let door = first_of(&r, true).expect("a door in 001EBO");
            r.action_call(door, "ActionPlayAnimation", &[Value::Int(20), Value::Float(1.0), Value::Float(-1.0)], None);
            assert_eq!(animation_of(&r, door), 20);
        }

        // A duration of 0 or more, or not a number, queues the action and plays nothing at once; another routine is not this one.
        let held = animation_of(&r, pc);
        assert!(r.play_animation_at_once(pc, "ActionPlayAnimation", &[Value::Int(0), Value::Float(1.0), Value::Float(0.0)]).is_none());
        assert!(r.play_animation_at_once(pc, "ActionPlayAnimation", &[Value::Int(0), Value::Float(1.0), Value::Float(f32::NAN)]).is_none());
        assert!(r.play_animation_at_once(pc, "ActionWait", &[Value::Int(0), Value::Float(1.0), Value::Float(-1.0)]).is_none());
        r.action_call(pc, "ActionPlayAnimation", &[Value::Int(0), Value::Float(1.0), Value::Float(f32::NAN)], None);
        assert_eq!(animation_of(&r, pc), held);
        assert_eq!(queued(&r, pc), before + 1, "a duration that is not a number takes the queueing way");
    }
}
