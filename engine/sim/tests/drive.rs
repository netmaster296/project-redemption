use std::path::PathBuf;

use tsl_nwscript::commands::actions::kind;
use tsl_sim::script::{Quiet, Runner};
use tsl_sim::server::Server;
use tsl_walkmesh::drive::{self as lift, key};
use tsl_world::ObjectId;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

const STEP_US: u64 = 40_000;

fn load() -> Option<(Runner, u32)> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join("201TEL");
    if !game.is_dir() || !save.is_dir() {
        return None;
    }
    let server = Server::load_save(&game, &save).expect("the save loads");
    let defs = tsl_sim::script::definitions(&game).expect("nwscript.nss");
    let mut r = Runner::new(server, defs);
    tsl_sim::load::run_load(&mut r, 2000, &mut Quiet);
    let pc = tsl_sim::dialogue::player_creature(&r);
    Some((r, pc))
}

fn placed(r: &Runner, id: u32) -> ([f32; 3], [f32; 3]) {
    let c = r.server.area.as_ref().and_then(|a| a.creature(ObjectId(id))).expect("creature");
    (c.data.object.position(), c.data.object.orientation())
}

/// 6/0x1d: x, y, the heading word, the path id and the keys bytes.
fn drive_frame(x: f32, y: f32, angle: u16, path: u8, keys: u8) -> Vec<u8> {
    let mut f = vec![b'p', 6, 0x1d];
    f.extend_from_slice(&x.to_le_bytes());
    f.extend_from_slice(&y.to_le_bytes());
    f.extend_from_slice(&angle.to_le_bytes());
    f.extend_from_slice(&[path, keys]);
    f
}

fn head(r: &Runner, id: u32) -> Option<(u32, Vec<u32>)> {
    r.server.state(id).and_then(|s| s.actions.nodes.front()).map(|n| (n.kind, (0..7).map(|i| n.word(i)).collect()))
}

fn update(r: &mut Runner, id: u32) {
    r.server.clock.advance(STEP_US);
    r.update_actions(id, &mut Quiet);
}

/// The player sent driving forward at `angle` from where it stands; None when the first step
/// can't be planned there (blocked).
fn start(r: &mut Runner, pc: u32, angle: u16, keys: u8, path: u8) -> Option<([f32; 3], [f32; 2])> {
    r.clear_all_actions(pc, true);
    update(r, pc);
    let (at, _) = placed(r, pc);
    let out = r.handle_client_frame(1, pc, &drive_frame(at[0], at[1], angle, path, keys));
    assert_eq!(out.handled.as_ref().map(|h| h.ret), Ok(Some(1)), "{:?}", out.unmodelled);
    // SetCombatMode and the round's reset are the simulation's gaps (inputs.rs), not the drive's.
    assert!(!out.unmodelled.iter().any(|c| matches!(c, tsl_net::toserver::Call::AddDriveAction { .. })), "{:?}", out.unmodelled);
    // AddDriveAction's node: x, y, the heading, the path, the keys, two steps, fresh.
    let (k, p) = head(r, pc).expect("a drive queued");
    assert_eq!(k, kind::DRIVE);
    assert_eq!(p, [at[0].to_bits(), at[1].to_bits(), u32::from(angle), u32::from(path), u32::from(keys), 2, 1]);
    update(r, pc);
    let point = r.server.state(pc)?.motion.path.as_ref()?.info.loaded(tsl_walkmesh::pathfind::field::SMOOTH).map(|b| [b.f(0).unwrap(), b.f(1).unwrap()]);
    match head(r, pc) {
        Some((k, p)) if k == kind::DRIVE && p[6] == 0 => Some((at, point?)),
        _ => None,
    }
}

#[test]
fn a_driven_player_walks_its_steps_and_stands() {
    let Some((mut r, pc)) = load() else {
        eprintln!("no install or 201TEL test save; skipped");
        return;
    };
    // A heading whose step the walkmesh lets through from where the player stands.
    let mut found = None;
    for angle in (0..3600u16).step_by(300) {
        if let Some(s) = start(&mut r, pc, angle, key::FORWARD as u8, 7) {
            found = Some((angle, s));
            break;
        }
    }
    let (angle, (start_at, point)) = found.expect("some heading lets the player walk");
    // Turned to the heading: Vector::Normalize(cos, sin, 0) of the tenths of a degree.
    let [c, s] = lift::heading(i32::from(angle));
    let (_, facing) = placed(&r, pc);
    let len = ((c as f64 * c as f64 + s as f64 * s as f64) as f32 as f64).sqrt() as f32;
    let inv = (1.0 / len as f64) as f32;
    assert_eq!(facing.map(f32::to_bits), [(inv as f64 * c as f64) as f32, (inv as f64 * s as f64) as f32, 0.0].map(f32::to_bits));
    let m = r.server.state(pc).unwrap().motion.clone();
    assert_eq!((m.driving, m.animation), (1, lift::animation::WALK));
    // The first update ran the step too (40 ms): the point lies ten such steps ahead, along
    // the heading.
    let (after_one, _) = placed(&r, pc);
    let step = ((after_one[0] - start_at[0]).powi(2) + (after_one[1] - start_at[1]).powi(2)).sqrt();
    let ahead = ((point[0] - start_at[0]).powi(2) + (point[1] - start_at[1]).powi(2)).sqrt();
    assert!(step > 0.0, "the player didn't move");
    assert!((ahead - 10.0 * step).abs() < 1e-3, "point {ahead} m ahead, a step {step} m");
    assert!(((point[0] - start_at[0]) * s - (point[1] - start_at[1]) * c).abs() < 1e-3, "the point is off the heading");
    // On to the point, then the next drive at the truncated heading with one step left.
    let mut updates = 1;
    while head(&r, pc).is_some_and(|(_, p)| p[5] == 2) && updates < 40 {
        update(&mut r, pc);
        updates += 1;
        let (p, _) = placed(&r, pc);
        let area = r.server.area.as_ref().unwrap();
        let ground = tsl_walkmesh::compute_height(&area.walkmesh, p, false, None).unwrap().0;
        assert_eq!(p[2].to_bits(), ground.to_bits(), "off the walkmesh at {p:?}");
    }
    let (at, facing) = placed(&r, pc);
    assert_eq!([at[0], at[1]], point, "the step ends at its point");
    assert!((10..=12).contains(&updates), "{updates} updates of 40 ms for a 400 ms step");
    let (k, p) = head(&r, pc).expect("the next drive");
    assert_eq!(k, kind::DRIVE);
    assert_eq!(p, [at[0].to_bits(), at[1].to_bits(), u32::from(lift::requeued_angle(facing)), 7, key::FORWARD, 1, 1]);
    // The last step: the player stands, its queue empty.
    let mut more = 0;
    while head(&r, pc).is_some() && more < 40 {
        update(&mut r, pc);
        more += 1;
    }
    assert!(head(&r, pc).is_none(), "still driving after {more} updates");
    let m = r.server.state(pc).unwrap().motion.clone();
    assert_eq!(m.driving, 0);
    assert!(m.animation == lift::animation::READY || m.animation == 0x2711, "{:#x}", m.animation);
    assert!(more >= 2, "the last drive walked its own step");

    // 6/0x21 while the first step runs: the drive ends at its point.
    let Some(_) = start(&mut r, pc, angle, key::FORWARD as u8, 8) else { panic!("the same heading again") };
    let out = r.handle_client_frame(1, pc, &[b'p', 6, 0x21]);
    assert_eq!(out.handled.as_ref().map(|h| h.ret), Ok(Some(1)));
    assert_eq!(head(&r, pc).map(|(_, p)| p[5]), Some(0), "the steps left cleared");
    let mut n = 0;
    while head(&r, pc).is_some() && n < 40 {
        update(&mut r, pc);
        n += 1;
    }
    assert!(head(&r, pc).is_none() && n <= 12, "{n} updates");
}

#[test]
fn a_strafing_player_goes_at_the_strafe_speed() {
    let Some((mut r, pc)) = load() else {
        eprintln!("no install or 201TEL test save; skipped");
        return;
    };
    let mut found = None;
    for angle in (0..3600u16).step_by(300) {
        if let Some(s) = start(&mut r, pc, angle, key::STRAFE_LEFT as u8, 3) {
            found = Some(s);
            break;
        }
    }
    let (start_at, point) = found.expect("some heading lets the player strafe");
    // A strafe alone plans 0.8 m ahead, walked at
    // 1600.0001 mm/s: 64 mm an update.
    let ahead = ((point[0] - start_at[0]).powi(2) + (point[1] - start_at[1]).powi(2)).sqrt();
    assert!((ahead - 0.8).abs() < 1e-4, "{ahead}");
    let (after_one, _) = placed(&r, pc);
    let step = ((after_one[0] - start_at[0]).powi(2) + (after_one[1] - start_at[1]).powi(2)).sqrt();
    assert!((step - 0.064).abs() < 1e-4, "{step}");
    assert_eq!(r.server.state(pc).unwrap().motion.animation, lift::animation::STRAFE_LEFT);
}
