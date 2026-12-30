//! BumpFriends is the simulation's: the game's step calls it only on -3 with a creature of the server's area at
//! the hit's, and `bump_friends` here records that call (`PlayerController::bumps`, with the creature's id as the
//! walking world has it); the viewer's frame hands it to tsl-sim's `Runner::bump_friends` (walk_creatures.rs), where
//! decides whether anyone is bumped. The step goes on as the game's does: the line again, the safe place
//! the slide along the circle of a creature that was not bumped.
//!
//! Not modelled here (each logged under TSL_STEP_TRACE=1 as it comes): the subareas the
//! step updates (CServerExoApp's : redemption `Play::travel` runs them right after Control, with the same from
//! and to); UpDatePlayerPosition (in --play the viewer's player is its own server creature: the end the step returns is
//! where it stands); CSWPartyFollowDataArray::ProcessPoint (no follower walks the leader's trail in redemption).
//!
//! `TSL_STEP_TRACE=1` prints a `step:` line for each TestDirectLine (from, to, the answer, the hit's kind, detail and
//! object), each slide (the next try's end) and the end (where the step put the creature, or the refusal).

use glam::Vec3;
use tsl_walkmesh::WalkHitInfo;

use crate::creature_combat::{Bits3, Mem};
use crate::creature_equip::Block;
use crate::creature_step::{self as step, StepHost};
use crate::player::{PlayerController, Walkmesh};

const THIS: u32 = 0x0001_0000;
const SERVER: u32 = 0x0002_0000;
const INFO: u32 = 0x0003_0000;
const PATHFIND: u32 = 0x0003_1000;
const MODULE: u32 = 0x0004_0000;
/// The client area and the server area (CSWSObject::GetArea): addresses only.
const AREA: u32 = 0x0004_1000;
const SERVER_AREA: u32 = 0x0004_2000;
const TARGET: u32 = 0x0005_0000;
const MANAGER: u32 = 0x0006_0000;
const CLIENT_APP: u32 = 0x0006_1000;
const SERVER_APP: u32 = 0x0006_2000;
const PARTY: u32 = 0x0007_0000;
/// The friends GetCreatureByGameObjectID gives (their id in the low bits).
const FRIEND: u32 = 0x0100_0000;

/// Whether `TSL_STEP_TRACE` is set.
pub fn step_trace() -> bool {
    std::env::var_os("TSL_STEP_TRACE").is_some_and(|v| v != "0")
}

/// What a step did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stepped {
    /// The whole step, to the target.
    Walked,
    /// Taken, but slid off the target (along a wall, past a corner, or from a safe place).
    Slid,
    /// Refused (the tries ran out, or the walk left the walkmesh).
    Refused,
}

/// The player and the walkmesh as SetPrecalculatedPosition's host.
pub struct StepScene<'a, W: Walkmesh> {
    pub player: &'a mut PlayerController,
    pub walk: &'a W,
    blocks: Vec<(u32, Vec<u32>)>,
    globals: Vec<(u32, u32)>,
    trace: bool,
    tries: u32,
    last_end: Option<Bits3>,
    /// Where the creature's SetPosition put it: the step taken.
    placed: Option<Bits3>,
    /// The creatures GetCreatureByGameObjectID answered: the token handed to the step and the walking world's id.
    friends: Vec<(u32, u32)>,
}

fn put3(b: &mut [u32], offset: usize, v: [f32; 3]) {
    for (k, x) in v.iter().enumerate() {
        b[offset / 4 + k] = x.to_bits();
    }
}

fn show(v: Bits3) -> String {
    let [x, y, z] = v.map(f32::from_bits);
    format!("({x:.3}, {y:.3}, {z:.3})")
}

impl<'a, W: Walkmesh> StepScene<'a, W> {
    /// The player `player` (its position, radius and height) facing `facing`, its object `id`.
    pub fn new(player: &'a mut PlayerController, walk: &'a W, id: u32, facing: [f32; 3]) -> StepScene<'a, W> {
        let mut me = vec![0u32; 0x480 / 4];
        me[1] = id;
        put3(&mut me, 0x24, player.pos.to_array());
        put3(&mut me, 0x30, facing);
        me[0x3c0 / 4] = 1;
        let mut server = vec![0u32; 0x1200 / 4];
        server[0x380 / 4] = INFO;
        server[0x1114 / 4] = 0xffff;
        let mut info = vec![0u32; 0x40 / 4];
        info[1] = player.radius.to_bits();
        let mut pathfind = vec![0u32; 0x40 / 4];
        pathfind[0x14 / 4] = player.height.to_bits();
        let mut module = vec![0u32; 0x60 / 4];
        module[0x48 / 4] = AREA;
        let mut manager = vec![0u32; 4];
        manager[1] = CLIENT_APP;
        manager[2] = SERVER_APP;
        let blocks = vec![
            (THIS, me),
            (SERVER, server),
            (INFO, info),
            (PATHFIND, pathfind),
            (MODULE, module),
            (TARGET, vec![0; 4]),
            (MANAGER, manager),
            (PARTY, vec![0; 0x300 / 4]),
        ];
        let globals = vec![
            (crate::creature_state::APP_MANAGER, MANAGER),
            (step::UP, 0.0f32.to_bits()),
            (step::UP + 4, 0.0f32.to_bits()),
            (step::UP + 8, 1.0f32.to_bits()),
        ];
        StepScene { player, walk, blocks, globals, trace: step_trace(), tries: 0, last_end: None, placed: None, friends: Vec::new() }
    }

    /// SetPrecalculatedPosition toward `target`: the player put where the step ends (its height and room from
    /// ComputeZValue's), or left where it stands when refused.
    pub fn step(&mut self, target: [f32; 3]) -> Stepped {
        for (k, x) in target.iter().enumerate() {
            self.poke(TARGET, 4 * k as u32, x.to_bits());
        }
        let answer = step::set_precalculated_position(self, TARGET);
        let Some(at) = self.placed.filter(|_| answer == 1) else {
            let kept = v3([0, 4, 8].map(|k| self.peek(THIS, 0x24 + k)));
            if kept != self.player.pos {
                if self.trace {
                    println!("step: refused after {} tries; the creature stays where ComputeSafeLocation put it, {}", self.tries, show(kept.to_array().map(f32::to_bits)));
                }
                self.player.pos = kept;
            } else if self.trace {
                println!("step: refused after {} tries (the creature stays at {})", self.tries, show(self.player.pos.to_array().map(f32::to_bits)));
            }
            return if answer == 1 { Stepped::Walked } else { Stepped::Refused };
        };
        let end = Vec3::from(at.map(f32::from_bits));
        let slid = end.x != target[0] || end.y != target[1];
        if self.trace {
            println!("step: at {} after {} tries{}", show(at), self.tries, if slid { ", slid off the target" } else { "" });
        }
        self.player.pos = end;
        if slid { Stepped::Slid } else { Stepped::Walked }
    }
}

impl<W: Walkmesh> Block for StepScene<'_, W> {
    fn dword(&self, offset: usize) -> u32 {
        self.peek(THIS, offset as u32)
    }
    fn set_dword(&mut self, offset: usize, value: u32) {
        self.poke(THIS, offset as u32, value);
    }
}

impl<W: Walkmesh> Mem for StepScene<'_, W> {
    fn this(&self) -> u32 {
        THIS
    }
    fn peek(&self, object: u32, offset: u32) -> u32 {
        let at = object.wrapping_add(offset);
        self.blocks.iter().find(|(b, v)| at >= *b && ((at - b) as usize) / 4 < v.len()).map_or(0, |(b, v)| v[(at - b) as usize / 4])
    }
    fn poke(&mut self, object: u32, offset: u32, value: u32) {
        let at = object.wrapping_add(offset);
        if let Some((b, v)) = self.blocks.iter_mut().find(|(b, v)| at >= *b && ((at - *b) as usize) / 4 < v.len()) {
            v[(at - *b) as usize / 4] = value;
        }
    }
    fn global(&self, address: u32) -> u32 {
        self.globals.iter().rev().find(|g| g.0 == address).map_or(0, |g| g.1)
    }
    fn exo_text(&self, _address: u32) -> String {
        String::new()
    }
}

fn v3(b: Bits3) -> Vec3 {
    Vec3::from(b.map(f32::from_bits))
}

impl<W: Walkmesh> StepHost for StepScene<'_, W> {
    fn server_creature(&mut self) -> u32 {
        SERVER
    }
    fn is_debilitated(&mut self, _creature: u32, _flag: u32) -> u32 {
        0
    }
    fn drive_animation_blocked(&mut self) -> u32 {
        0
    }
    fn object_area(&mut self, _object: u32) -> u32 {
        SERVER_AREA
    }
    fn own_set_position(&mut self, position: Bits3) {
        // CSWCCreature::SetPosition: the position; the anim base follows when the scene draws it.
        self.placed = Some(position);
        for (k, x) in position.iter().enumerate() {
            self.poke(THIS, 0x24 + 4 * k as u32, *x);
        }
    }
    fn client_module(&mut self, _app: u32) -> u32 {
        MODULE
    }
    fn party(&mut self, _app: u32) -> u32 {
        PARTY
    }
    fn pathfind_information(&mut self, _app: u32, _id: u32) -> u32 {
        PATHFIND
    }
    fn creature_by_id(&mut self, _app: u32, id: u32) -> u32 {
        if !self.walk.has_creature(id) {
            return 0;
        }
        let token = FRIEND | (id & 0x00ff_ffff);
        if !self.friends.iter().any(|f| f.0 == token && f.1 == id) {
            self.friends.push((token, id));
        }
        token
    }
    fn update_subareas_on_move_to(&mut self, _app: u32, _id: u32, _from: Bits3, _to: Bits3) {}
    fn update_player_position(&mut self, _app: u32, _id: u32, _position: Bits3, _orientation: Bits3) {}
    fn test_direct_line(&mut self, _area: u32, _id: u32, start: Bits3, end: Bits3, radius: f32, height: f32, _flag: u32, hit: &mut [u32; 18]) -> i32 {
        self.tries += 1;
        let mut report = WalkHitInfo::from_words(*hit);
        let code = self.walk.test_direct_line_hit(v3(start), v3(end), radius, height, &mut report).unwrap_or(0);
        *hit = report.to_words();
        if self.trace {
            if let Some(last) = self.last_end.filter(|l| *l != end) {
                println!("step: slid from {} to {}", show(last), show(end));
            }
            println!(
                "step: TestDirectLine {} -> {}: {code} (hit kind {}, detail {}, object {:#x})",
                show(start),
                show(end),
                hit[step::hit::KIND],
                hit[step::hit::DETAIL],
                hit[step::hit::OBJECT]
            );
        }
        self.last_end = Some(end);
        code
    }
    fn bump_friends(&mut self, _creature: u32, friend: u32, a: Bits3, b: Bits3) {
        // CSWSCreature::BumpFriends(friend, &position, &target) on the server creature: the simulation's, asked by the
        // viewer's frame with what the step recorded.
        let Some(&(_, id)) = self.friends.iter().rev().find(|f| f.0 == friend) else { return };
        if self.trace {
            println!("step: BumpFriends {id:#x} from {} toward {} (the simulation answers it)", show(a), show(b));
        }
        self.player.bumps.push(crate::player::Bump { friend: id, from: v3(a), to: v3(b) });
    }
    fn test_safe_location_point(&mut self, _area: u32, point: Bits3, _pathfind: u32) -> u32 {
        u32::from(self.walk.safe_point(v3(point)).unwrap_or(true))
    }
    fn compute_safe_location(&mut self, _area: u32, point: Bits3, range: f32, _pathfind: u32, flag: u32, out: u32) {
        if let Some(p) = self.walk.safe_location(v3(point), range, flag != 0) {
            if self.trace {
                println!("step: ComputeSafeLocation moved the creature from {} to {}", show(point), show(p.to_array().map(f32::to_bits)));
            }
            for (k, x) in p.to_array().iter().enumerate() {
                self.poke(out, 4 * k as u32, x.to_bits());
            }
        }
    }
    fn compute_z_value(&mut self, _area: u32, target: Bits3, _z: f32, _d: u32) -> u32 {
        // CSWCCreature::ComputeZValue: z 0, then CServerExoApp::ComputeHeight (CSWSArea::ComputeHeight with no room
        // hint, the found face's plane); 0.0 over no room.
        let mut p = v3(target);
        p.z = 0.0;
        match self.walk.compute_height(p, None) {
            Some((z, room)) => {
                self.player.room_hint = Some(room);
                z.to_bits()
            }
            None => 0.0f32.to_bits(),
        }
    }
    fn yaw(&mut self, v: Bits3) -> f32 {
        crate::combat_fx::vector_yaw(v.map(f32::from_bits))
    }
    fn process_point(&mut self, _follow: u32, _point: Bits3, _yaw: f32, _radius: f32) {}
    fn server_module(&mut self, _app: u32) -> u32 {
        0
    }
    fn module_area(&mut self, _module: u32) -> u32 {
        0
    }
    fn closest_path_point(&mut self, _area: u32, _point: Bits3) -> (u32, u32) {
        (0, 0)
    }
    fn compute_height(&mut self, _app: u32, _area: u32, _point: Bits3, _flag: u32) -> f32 {
        0.0
    }
    fn room_index(&mut self, _area: u32, _point: Bits3, _flag: u32) -> u32 {
        0
    }
    fn room(&mut self, _area: u32, _index: u32) -> u32 {
        0
    }
    fn face_at(&mut self, _mesh: u32, _point: Bits3, _flag: u32, _v: Bits3) -> u32 {
        u32::MAX
    }
    fn face_vertices(&mut self, _mesh: u32, _a: u32, _face: u32) -> (u32, u32, u32) {
        (0, 0, 0)
    }
    fn vertex(&mut self, _mesh: u32, _index: u32) {}
    fn clear_line_of_sight(&mut self, _area: u32, _from: Bits3, _to: Bits3, _a: u32, _b: u32, _c: u32, _d: u32, _e: u32) {}
    fn line_hit_init(&mut self, _value: u32) {}
    fn line_face(&mut self, _mesh: u32, _from: Bits3, _to: Bits3) -> u32 {
        u32::MAX
    }
    fn remove_drawable_square(&mut self, _id: u32) {}
    fn add_drawable_square(&mut self, _corners: [Bits3; 4], _colour: u32, _file: u32, _line: u32) -> u32 {
        u32::MAX
    }
    fn sprintf(&mut self, _format: u32, _args: &[u32]) {}
    fn set_global(&mut self, address: u32, value: u32) {
        self.globals.push((address, value));
    }
}

/// Wraps `AreaObjects` (+ `Statics`) for a single `start -> end` movement step so a creature `C`
/// that ALREADY overlaps `start` (`dist_xy(start, C) <= r_pc + r_C + 0.015`) never welds the
/// player in place when walking away from `C`.
///
/// - Non-overlapping creatures (`dist_xy(start, C) > r_sum`) remain 100% solid blockers (zero
///   walk-through regression).
/// - Already-overlapping creatures are skipped ONLY when the step increases horizontal separation
///   (`dist_xy(end, C) > dist_xy(start, C)`) or moves out of a dead-center stack (`<= 0.12 m`).
pub(crate) struct OverlapEscapeObjects<'a, O> {
    pub inner: &'a O,
    pub walker: &'a tsl_walkmesh::Walker,
    pub start: [f32; 3],
    pub end: [f32; 3],
}

impl<O: tsl_walkmesh::AreaObjects> tsl_walkmesh::AreaObjects for OverlapEscapeObjects<'_, O> {
    fn count(&self) -> usize {
        self.inner.count()
    }

    fn id(&self, index: usize) -> u32 {
        self.inner.id(index)
    }

    fn x(&self, id: u32) -> Option<f32> {
        self.inner.x(id)
    }

    fn creature(&self, id: u32) -> Option<tsl_walkmesh::Creature> {
        let mut c = self.inner.creature(id)?;
        if c.passed_over
            || id == self.walker.id
            || id == self.walker.ignore[0]
            || id == self.walker.ignore[1]
        {
            return Some(c);
        }
        let both = f64::from(self.walker.personal_space) + f64::from(c.personal_space) + 0.015;
        let sx = f64::from(self.start[0]) - f64::from(c.position[0]);
        let sy = f64::from(self.start[1]) - f64::from(c.position[1]);
        let start_d2 = sx * sx + sy * sy;
        if start_d2 <= both * both {
            let ex = f64::from(self.end[0]) - f64::from(c.position[0]);
            let ey = f64::from(self.end[1]) - f64::from(c.position[1]);
            let end_d2 = ex * ex + ey * ey;
            let dx = f64::from(self.end[0]) - f64::from(self.start[0]);
            let dy = f64::from(self.end[1]) - f64::from(self.start[1]);
            let step_d2 = dx * dx + dy * dy;
            if end_d2 > start_d2 + 1e-6 || (start_d2 <= 0.12 * 0.12 && step_d2 > 1e-8) {
                c.passed_over = true;
            }
        }
        Some(c)
    }

    fn passes_over(&self, walker: u32, other: u32) -> tsl_walkmesh::Checked<bool> {
        self.inner.passes_over(walker, other)
    }

    fn no_doors_or_placeables(&self, start: [f32; 3], end: [f32; 3], min_z: f32, max_z: f32, radius: f32, leave_out: u32) -> tsl_walkmesh::Checked<bool> {
        self.inner.no_doors_or_placeables(start, end, min_z, max_z, radius, leave_out)
    }

    fn no_doors_or_placeables_near(&self, start: [f32; 3], end: [f32; 3], min_z: f32, max_z: f32, radius: f32) -> tsl_walkmesh::Checked<bool> {
        self.inner.no_doors_or_placeables_near(start, end, min_z, max_z, radius)
    }
}

impl<O: tsl_walkmesh::Statics> tsl_walkmesh::Statics for OverlapEscapeObjects<'_, O> {
    fn box_count(&self) -> usize {
        self.inner.box_count()
    }

    fn static_box(&self, index: usize) -> tsl_walkmesh::StaticBox {
        self.inner.static_box(index)
    }

    fn door(&self, id: u32) -> Option<Option<u8>> {
        self.inner.door(id)
    }

    fn walkmesh_clear(&self, id: u32, start: [f32; 3], end: [f32; 3], min_z: f32, max_z: f32, radius: f32, report: Option<&mut WalkHitInfo>) -> tsl_walkmesh::Checked<bool> {
        self.inner.walkmesh_clear(id, start, end, min_z, max_z, radius, report)
    }
}

/// TestDirectLine's walls, doors and placeables and creatures with the CWalkHitInfo each fills (CSWSArea::TestDirectLine
/// passes its own on to NoNonWalkPolysOnRoom, NoNonWalkPolysDetailed and NoCreaturesOnLine): the walls' report
/// (collision.rs `no_non_walk_polys_report`), the objects' and the creatures'
/// (safe.rs `no_creatures_on_line_report`, TestDirectLine's test).
pub struct ReportObjects<'a, O> {
    pub objects: Option<&'a O>,
    pub walker: &'a tsl_walkmesh::Walker,
    pub report: &'a mut WalkHitInfo,
}

impl<O: tsl_walkmesh::AreaObjects + tsl_walkmesh::Statics> tsl_walkmesh::DirectLineObjects for ReportObjects<'_, O> {
    fn walls(&mut self, mesh: &tsl_walkmesh::RoomMesh, start: [f32; 3], end: [f32; 3], min_z: f32, max_z: f32, radius: f32) -> tsl_walkmesh::Checked<bool> {
        tsl_walkmesh::no_non_walk_polys_report(mesh, start, end, min_z, max_z, radius, Some(&mut *self.report))
    }

    fn objects(&mut self, start: [f32; 3], end: [f32; 3], min_z: f32, max_z: f32) -> tsl_walkmesh::Checked<bool> {
        let Some(objects) = self.objects else { return Ok(true) };
        // TestDirectLine widens the heights by 1000 each way.
        let (low, high) = ((f64::from(min_z) - 1000.0) as f32, (f64::from(max_z) + 1000.0) as f32);
        let ignore = [self.walker.object];
        Ok(tsl_walkmesh::no_non_walk_polys_detailed(objects, start, end, low, high, self.walker.radius, &ignore, Some(&mut *self.report), false)?.0)
    }

    fn creatures(&mut self, start: [f32; 3], end: [f32; 3]) -> tsl_walkmesh::Checked<bool> {
        let Some(objects) = self.objects else { return Ok(true) };
        if self.walker.skip_creatures {
            return Ok(true);
        }
        // The engine's test fails a radius of 0 or less, and NaN.
        let radius = self.walker.radius;
        if radius.is_nan() || radius <= 0.0 {
            return Ok(false);
        }
        let test = tsl_walkmesh::CreatureTest::DIRECT_LINE;
        let escape = OverlapEscapeObjects { inner: objects, walker: self.walker, start, end };
        let line = tsl_walkmesh::no_creatures_on_line_report(&escape, start, end, self.walker, test, Some(&mut *self.report))?;
        if let Some(blocker_id) = line.blocker {
            // When `start` is already inside an overlapping creature's circle and the player pushes
            // inward, `report_creature` finds 0 circle crossings and leaves `kind == 0`, preventing
            // tangent sliding. Provide an outward separation normal so `SetPrecalculatedPosition`
            // smoothly slides around the overlapping NPC instead of locking in place.
            if self.report.kind == 0
                && let Some(other) = objects.creature(blocker_id)
            {
                let dx = start[0] - other.position[0];
                let dy = start[1] - other.position[1];
                let len = (dx * dx + dy * dy).sqrt();
                if len > 1e-4 {
                    let nx = dx / len;
                    let ny = dy / len;
                    let tx = -ny;
                    let ty = nx;
                    self.report.kind = 1;
                    self.report.stop = start;
                    self.report.normal = [nx, ny, 0.0];
                    self.report.from = [start[0] - tx, start[1] - ty, start[2]];
                    self.report.to = [start[0] + tx, start[1] + ty, start[2]];
                    self.report.detail = 1;
                    self.report.face_normal = [nx, ny, 0.0];
                    self.report.object = blocker_id;
                }
            }
            return Ok(false);
        }
        Ok(true)
    }
}
