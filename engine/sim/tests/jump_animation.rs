use std::path::PathBuf;

use tsl_nwscript::commands::actions::{ANIMATION_READY, kind};
use tsl_sim::Thing;
use tsl_sim::actions::Param;
use tsl_sim::script::{Lenient, Runner};
use tsl_sim::server::Server;
use tsl_world::ObjectId;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn runner() -> Option<(Runner, Lenient)> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join("301NAR-party");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or 301NAR-party test save; skipped");
        return None;
    }
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(Server::load_save(&game, &save).unwrap(), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    Some((r, lenient))
}

fn position(r: &Runner, id: u32) -> [f32; 3] {
    r.server.area.as_ref().unwrap().get(ObjectId(id)).unwrap().object().position()
}

fn not_modelled(r: &Runner, kind: u32) -> u64 {
    r.stats.actions_not_modelled.get(&kind).copied().unwrap_or(0)
}

#[test]
fn a_script_jumps_a_creature_to_a_waypoint_and_has_it_play_an_animation() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let pc = r.server.party.creatures[0];
    let Some((waypoint, at)) = r.server.area.as_ref().unwrap().objects.iter().find_map(|(id, t)| match t {
        Thing::Waypoint(w) if position_far(w.object.position(), position(&r, pc)) => Some((id.0, w.object.position())),
        _ => None,
    }) else {
        eprintln!("no waypoint away from the player; skipped");
        return;
    };
    // ActionJumpToObject(waypoint), ActionPlayAnimation(0x2712, 1.0, 1.0): a 1 s loop.
    r.queue_mut(pc).add(kind::JUMP_TO_OBJECT, 0xffff, vec![Param::Object(waypoint), Param::Int(1)]);
    r.queue_mut(pc).add(kind::PLAY_ANIMATION, 0xffff, vec![Param::Int(0x2712), Param::Float(1.0), Param::Float(1.0), Param::Int(1)]);
    let (jumps, plays) = (not_modelled(&r, kind::JUMP_TO_OBJECT), not_modelled(&r, kind::PLAY_ANIMATION));
    let mut shown = 0;
    let mut frames = 0;
    for frame in 0..200 {
        r.frame(33_333, &mut lenient);
        frames = frame + 1;
        if r.server.state(pc).is_some_and(|s| s.motion.animation == 0x2712) {
            shown += 1;
        }
        if r.server.state(pc).is_none_or(|s| s.actions.nodes.is_empty() && s.actions.running == 0xffff) && frame > 3 {
            break;
        }
    }
    assert!(frames < 200, "the queue finished");
    // The jump: ComputeSafeLocation put the creature within its 20 m range of the waypoint.
    let now = position(&r, pc);
    let gap = ((now[0] - at[0]).powi(2) + (now[1] - at[1]).powi(2)).sqrt();
    assert!(gap < 20.0, "at the waypoint: {gap}");
    assert!(r.server.state(pc).unwrap().actions.jumped, "set");
    // The animation: shown while the loop ran, about a second of frames, then the ready stance.
    assert!(shown >= 20 && shown <= 40, "shown for {shown} frames");
    assert_eq!(r.server.state(pc).unwrap().motion.animation, ANIMATION_READY as u32);
    assert_eq!(not_modelled(&r, kind::JUMP_TO_OBJECT), jumps);
    assert_eq!(not_modelled(&r, kind::PLAY_ANIMATION), plays);
}

fn position_far(a: [f32; 3], b: [f32; 3]) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) > 3.0
}

#[test]
fn a_jump_to_a_point_faces_the_way_the_node_says() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let pc = r.server.party.creatures[0];
    let area = r.server.area_id();
    let from = position(&r, pc);
    let point = [from[0] + 2.0, from[1], from[2]];
    // ActionJumpToLocation: the point, the area, the line test, a range, the facing (0, 1).
    r.queue_mut(pc).add(
        kind::JUMP_TO_POINT,
        0xffff,
        vec![Param::Float(point[0]), Param::Float(point[1]), Param::Float(point[2]), Param::Object(area), Param::Int(1), Param::Float(3.0), Param::Float(0.0), Param::Float(1.0)],
    );
    let before = not_modelled(&r, kind::JUMP_TO_POINT);
    for _ in 0..10 {
        r.frame(33_333, &mut lenient);
    }
    assert_eq!(not_modelled(&r, kind::JUMP_TO_POINT), before);
    let now = position(&r, pc);
    assert!((now[0] - point[0]).hypot(now[1] - point[1]) <= 3.0, "within the range of the point");
    let facing = r.server.area.as_ref().unwrap().get(ObjectId(pc)).unwrap().object().orientation();
    assert_eq!([facing[0], facing[1]], [0.0, 1.0]);
    // Another area than this one: the action fails and nothing moves.
    let there = position(&r, pc);
    r.queue_mut(pc).add(kind::JUMP_TO_POINT, 0xffff, vec![Param::Float(0.0), Param::Float(0.0), Param::Float(0.0), Param::Object(0x1234_5678)]);
    for _ in 0..10 {
        r.frame(33_333, &mut lenient);
    }
    assert_eq!(position(&r, pc), there);
}
