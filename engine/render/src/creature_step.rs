//! What it does:
//! - The developer switches first, each behind its global: (the server area's closest path point and its
//! height, all thrown away but the area's ), (the room and face under the target, the line of
//! sight two metres along the server creature's facing from 1.5 m above its feet: the debug drawing's queries).
//! - The gates, each answering 1 with nothing moved: the server creature debilitated (IsDebilitated(0)), its
//! bit 2 clear (an effect restricts the drive), IsDriveAnimationBlocked; the creature not driven ( other than
//! 1), no client module or no area.
//! - The way (target − position, normalized) and back (position − target, normalized); the radius from the server
//! creature's pathfinding information, the height from GetCreaturePathfindInformation's, whose
//! is set to OBJECT_INVALID.
//! - Up to six tries while TestDirectLine answers -1, -2 or -3 (a wall, a door or placeable, a creature): on -3 the
//! creature in the way is bumped aside (BumpFriends) and the line tried again, then, still -3 and
//! the position not a safe one, the position itself moved to the nearest safe location (ComputeSafeLocation into
//! ) and the line tried once more. With the hit's +0 at 1 the target slides: along the side met (the target
//! less its part along the hit's normal, the stop point the reference), or past a corner (the hit's at 2: 0.06
//! m across the way, the side the normal faces), or, when the side met turned the other way from the one before
//! (from the second try), 0.03 m across past the corner (the face's normal the side), any other kind of hit ending
//! the tries.
//! - Clear (1): the target's height (ComputeZValue), the subareas (UpdateSubareasOnMoveTo), the creature put there
//! and, the server creature too (UpDatePlayerPosition, co-op's seam) and the
//! party's follow trail (CSWPartyFollowDataArray::ProcessPoint with the facing's Yaw and the radius); 1. Anything
//! else after the tries: 0.

use crate::combat_fx::normalize;
use crate::creature_combat::{Bits3, Mem, peek_u16, peek3};
use crate::creature_model::x87_float_copy;
use crate::creature_state::{client_app, server_app};

/// The developer switches (0 in the image): the closest path point, the line of sight, the debug squares and the
/// sprintf of each slide.
pub const DEV_PATH_POINT: u32 = 0x00a7_eb14;
pub const DEV_LINE_OF_SIGHT: u32 = 0x00a7_eb18;
pub const DEV_SQUARES: u32 = 0x00a7_eb10;
pub const DEV_TRACE: u32 = 0x00a7_eb0c;
/// The debug squares' ids.
pub const SQUARES: u32 = 0x00a1_0698;
/// The static Z axis (..6c: (0, 0, 1), set by a static constructor).
pub const UP: u32 = 0x00a7_d864;
/// AurAddDrawableSquare's file and line (".\\nwccreature.cpp", 0x2e97) and the trace's format.
pub const SQUARE_FILE: u32 = 0x0099_f208;
pub const SQUARE_LINE: u32 = 0x2e97;
pub const TRACE_FORMAT: u32 = 0x0099_f1c8;
/// ComputeSafeLocation's range.
pub const SAFE_RANGE: f32 = -1.01;
/// The slides past a corner and past a corner that turned.
pub const SIDE_SLIDE: f32 = 0.06;
pub const CORNER_SLIDE: f32 = 0.03;
/// The line of sight's eye above the feet and its length.
const EYE: f64 = 1.5;
const LOOK: f32 = 2.0;
/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;
/// The tries the loop makes at most.
pub const TRIES: i32 = 6;

/// The calls SetPrecalculatedPosition makes out of itself. Positions are handed on as the three dwords behind the
/// pointer the engine passes (its log's Vec3), the CWalkHitInfo as its 18 words.
#[allow(clippy::too_many_arguments)]
pub trait StepHost: Mem {
    // --- the creature and its server creature
    /// CSWCCreature::GetServerCreature.
    fn server_creature(&mut self) -> u32;
    /// CSWSCreature::IsDebilitated (`(flag)`).
    fn is_debilitated(&mut self, creature: u32, flag: u32) -> u32;
    /// CSWCCreature::IsDriveAnimationBlocked.
    fn drive_animation_blocked(&mut self) -> u32;
    /// CSWSObject::GetArea of a server object.
    fn object_area(&mut self, object: u32) -> u32;
    fn own_set_position(&mut self, position: Bits3);

    // --- the client app (g_pAppManager +4)
    /// CClientExoApp::GetModule.
    fn client_module(&mut self, app: u32) -> u32;
    /// CClientExoApp::GetSWParty.
    fn party(&mut self, app: u32) -> u32;

    // --- the server app (g_pAppManager +8)
    fn pathfind_information(&mut self, app: u32, id: u32) -> u32;
    /// CServerExoApp::GetCreatureByGameObjectID (`(id)`).
    fn creature_by_id(&mut self, app: u32, id: u32) -> u32;
    fn update_subareas_on_move_to(&mut self, app: u32, id: u32, from: Bits3, to: Bits3);
    /// CServerExoApp::UpDatePlayerPosition (`(id, &position, &orientation)`): the server creature's
    /// SetPosition and SetOrientation. Co-op's seam.
    fn update_player_position(&mut self, app: u32, id: u32, position: Bits3, orientation: Bits3);

    // --- the walkmesh
    fn test_direct_line(&mut self, area: u32, id: u32, start: Bits3, end: Bits3, radius: f32, height: f32, flag: u32, hit: &mut [u32; 18]) -> i32;
    /// CSWSCreature::BumpFriends (`(friend, &a, &b)`) on the server creature.
    fn bump_friends(&mut self, creature: u32, friend: u32, a: Bits3, b: Bits3);
    /// CSWSArea::TestSafeLocationPoint (`(&point, pathfind)`).
    fn test_safe_location_point(&mut self, area: u32, point: Bits3, pathfind: u32) -> u32;
    /// CSWSArea::ComputeSafeLocation (`(&point, range, pathfind, flag, &out)`): `out` is the creature's
    /// which the host writes when the area finds a place.
    fn compute_safe_location(&mut self, area: u32, point: Bits3, range: f32, pathfind: u32, flag: u32, out: u32);
    /// CSWCCreature::ComputeZValue (`(area, &target, z, d)`) on the step's target: the z it leaves in the
    /// target (`z` when it writes nothing).
    fn compute_z_value(&mut self, area: u32, target: Bits3, z: f32, d: u32) -> u32;
    fn yaw(&mut self, v: Bits3) -> f32;
    fn process_point(&mut self, follow: u32, point: Bits3, yaw: f32, radius: f32);

    // --- the developer switches
    /// CServerExoApp::GetModule.
    fn server_module(&mut self, app: u32) -> u32;
    /// CSWSModule::GetArea.
    fn module_area(&mut self, module: u32) -> u32;
    /// CSWSArea::ClosestPathPoint (`(&point, &index)`): its answer and the index it wrote.
    fn closest_path_point(&mut self, area: u32, point: Bits3) -> (u32, u32);
    /// CServerExoApp::ComputeHeight (`(area, &point, flag)`, x87).
    fn compute_height(&mut self, app: u32, area: u32, point: Bits3, flag: u32) -> f32;
    /// (`(&point, flag)`): the room index under the point.
    fn room_index(&mut self, area: u32, point: Bits3, flag: u32) -> u32;
    /// (`(index)`): the room.
    fn room(&mut self, area: u32, index: u32) -> u32;
    /// on the room's mesh (`(&point, flag, v by value)`): the face under the point.
    fn face_at(&mut self, mesh: u32, point: Bits3, flag: u32, v: Bits3) -> u32;
    /// on the mesh (`(a, face, &v0, &v1, &v2)`): the face's three vertex indices.
    fn face_vertices(&mut self, mesh: u32, a: u32, face: u32) -> (u32, u32, u32);
    /// on the mesh (`(index, &out)`): a vertex (thrown away).
    fn vertex(&mut self, mesh: u32, index: u32);
    /// CSWSArea::ClearLineOfSight (`(&from, &to, &out, a, b, c, d, e)`).
    fn clear_line_of_sight(&mut self, area: u32, from: Bits3, to: Bits3, a: u32, b: u32, c: u32, d: u32, e: u32);
    /// (`(-1)`) on a local of the line's hit.
    fn line_hit_init(&mut self, value: u32);
    /// on the mesh (`(from by value, to by value, &local)`): the face the line meets.
    fn line_face(&mut self, mesh: u32, from: Bits3, to: Bits3) -> u32;
    fn remove_drawable_square(&mut self, id: u32);
    fn add_drawable_square(&mut self, corners: [Bits3; 4], colour: u32, file: u32, line: u32) -> u32;
    /// sprintf into a local: the format and the dwords after it.
    fn sprintf(&mut self, format: u32, args: &[u32]);
    /// Writes the engine global at `address`.
    fn set_global(&mut self, address: u32, value: u32);
}

// The float steps, as the engine stores them

fn w(x: f32) -> f64 {
    f64::from(x)
}

fn f3(v: Bits3) -> [f32; 3] {
    v.map(f32::from_bits)
}

fn b3(v: [f32; 3]) -> Bits3 {
    v.map(f32::to_bits)
}

/// Vector::operator-: each part.
fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [(w(a[0]) - w(b[0])) as f32, (w(a[1]) - w(b[1])) as f32, (w(a[2]) - w(b[2])) as f32]
}

/// operator*: each part.
fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [(w(b[0]) + w(a[0])) as f32, (w(b[1]) + w(a[1])) as f32, (w(b[2]) + w(a[2])) as f32]
}

/// vectorComponentMult: each part.
fn scale(v: [f32; 3], s: f32) -> [f32; 3] {
    [(w(s) * w(v[0])) as f32, (w(s) * w(v[1])) as f32, (w(s) * w(v[2])) as f32]
}

/// dotProd: summed in order, stored as a float.
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((w(a[0]) * w(b[0]) + w(a[1]) * w(b[1])) + w(a[2]) * w(b[2])) as f32
}

/// The static Z axis crossed the way the loop writes it out: `(v.z·up.y − v.y·up.z, v.x·up.z − v.z·up.x,
/// v.y·up.x − v.x·up.y)` (`fld; fmul; fld; fmul; fsubrp; fstp` per part: up × v).
fn cross_up(v: [f32; 3], up: [f32; 3]) -> [f32; 3] {
    [
        (w(v[2]) * w(up[1]) - w(v[1]) * w(up[2])) as f32,
        (w(v[0]) * w(up[2]) - w(v[2]) * w(up[0])) as f32,
        (w(v[1]) * w(up[0]) - w(v[0]) * w(up[1])) as f32,
    ]
}

/// `fcomp 0.0; fnstsw; test ah, 0x41; jne`: at or below zero, or unordered.
fn at_most_zero(x: f32) -> bool {
    x <= 0.0 || x.is_nan()
}

pub mod hit {
    pub const KIND: usize = 0;
    pub const STOP: usize = 1;
    pub const NORMAL: usize = 4;
    pub const FROM: usize = 7;
    pub const TO: usize = 10;
    pub const FACE_NORMAL: usize = 13;
    pub const OBJECT: usize = 16;
    pub const DETAIL: usize = 17;
}

fn hit3(hit: &[u32; 18], at: usize) -> [f32; 3] {
    [f32::from_bits(hit[at]), f32::from_bits(hit[at + 1]), f32::from_bits(hit[at + 2])]
}

// ---------------------------------------------------------------------------------------------------------------
// The function

/// CSWCCreature::SetPrecalculatedPosition: see the module's notes. `target` is the address of the three
/// floats the step aims at (read through `Mem`). Answers 1 for a gate or a step taken, 0 for a step refused.
pub fn set_precalculated_position<H: StepHost + ?Sized>(h: &mut H, target: u32) -> u32 {
    let this = h.this();
    if h.global(DEV_PATH_POINT) != 0 {
        dev_path_point(h);
    }
    if h.global(DEV_LINE_OF_SIGHT) != 0 {
        dev_line_of_sight(h, target);
    }
    let server = h.server_creature();
    if server != 0 && h.is_debilitated(server, 0) != 0 {
        return 1;
    }
    if server != 0 && peek_u16(h, server, 0x1114) & 2 == 0 {
        return 1;
    }
    if h.drive_animation_blocked() != 0 {
        return 1;
    }
    // The radius: `fld; fstp` twice.
    let info = h.peek(server, 0x380);
    let radius = x87_float_copy(h.peek(info, 4));
    let app = client_app(h);
    let module = h.client_module(app);
    let way = normalize(sub(f3(peek3(h, target, 0)), f3(peek3(h, this, 0x24))));
    let mut code: i32 = -1;
    if h.peek(this, 0x3c0) != 1 || module == 0 || h.peek(module, 0x48) == 0 {
        return 1;
    }
    let mut hit = tsl_walkmesh::WalkHitInfo::new().to_words();
    if h.global(DEV_SQUARES) != 0 {
        for i in 0..8u32 {
            let id = h.global(SQUARES + 4 * i);
            if id != u32::MAX {
                h.remove_drawable_square(id);
                h.set_global(SQUARES + 4 * i, u32::MAX);
            }
        }
    }
    let mut before = [0.0f32; 3];
    let back = normalize(sub(f3(peek3(h, this, 0x24)), f3(peek3(h, target, 0))));
    let id = h.peek(this, 4);
    let sapp = server_app(h);
    let pathfind = h.pathfind_information(sapp, id);
    if pathfind != 0 {
        h.poke(pathfind, 0x30, INVALID);
    }
    let mut local: Bits3 = peek3(h, target, 0);
    let up = [f32::from_bits(h.global(UP)), f32::from_bits(h.global(UP + 4)), f32::from_bits(h.global(UP + 8))];
    let mut tries: i32 = 0;
    loop {
        let old = tries;
        tries = tries.wrapping_add(1);
        if old >= TRIES || !matches!(code, -3..=-1) {
            break;
        }
        if h.global(DEV_SQUARES) != 0 {
            let p = peek3(h, this, 0x24);
            let colour = ((tries.wrapping_mul(0x1e).wrapping_mul(0xff) as u32) << 16) | 0x0100_0000;
            let square = h.add_drawable_square([p, p, local, local], colour, SQUARE_FILE, SQUARE_LINE);
            h.set_global(SQUARES.wrapping_add((tries as u32).wrapping_mul(4)), square);
        }
        code = direct_line(h, module, pathfind, local, radius, &mut hit);
        if code == -3 {
            let sapp = server_app(h);
            let friend = h.creature_by_id(sapp, hit[hit::OBJECT]);
            if friend != 0 {
                let p = peek3(h, this, 0x24);
                h.bump_friends(server, friend, p, local);
                code = direct_line(h, module, pathfind, local, radius, &mut hit);
                if code == -3 {
                    let area = h.object_area(server);
                    let p = peek3(h, this, 0x24);
                    if h.test_safe_location_point(area, p, pathfind) == 0 {
                        let area = h.object_area(server);
                        let p = peek3(h, this, 0x24);
                        h.compute_safe_location(area, p, SAFE_RANGE, pathfind, 1, this.wrapping_add(0x24));
                        code = direct_line(h, module, pathfind, local, radius, &mut hit);
                    }
                }
            }
        }
        if !(matches!(code, -3..=-1) && hit[hit::KIND] == 1) {
            continue;
        }
        let normal = hit3(&hit, hit::NORMAL);
        let d1 = dot(cross_up(normal, up), back);
        let d2 = dot(cross_up(before, up), back);
        let turned = tries > 1 && ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0));
        if !turned {
            if hit[hit::DETAIL] == 2 {
                // A corner: 0.06 m across the way, to the side the hit's normal faces.
                let across = scale(cross_up(way, up), SIDE_SLIDE);
                let side = [-normal[1], normal[0], 0.0];
                let p = f3(peek3(h, this, 0x24));
                local = b3(if at_most_zero(dot(side, way)) { add(p, across) } else { sub(p, across) });
            } else {
                // A side: the target less its part along the normal, measured from the stop point.
                let p = f3(peek3(h, this, 0x24));
                let stop = hit3(&hit, hit::STOP);
                let to = f3(local);
                let near = dot(sub(stop, p), sub(stop, p));
                let far = dot(sub(to, p), sub(to, p));
                let k = if far < near { dot(sub(stop, to), normal) } else { dot(sub(to, stop), normal) };
                local = b3(sub(to, scale(normal, k)));
            }
        } else {
            if hit[hit::DETAIL] != 2 {
                break;
            }
            // The side met turned the other way from the last: 0.03 m across past the corner, by the face's normal.
            let across = scale(cross_up(way, up), CORNER_SLIDE);
            let face = hit3(&hit, hit::FACE_NORMAL);
            let side = [-face[1], face[0], 0.0];
            let p = f3(peek3(h, this, 0x24));
            local = b3(if at_most_zero(dot(side, way)) { sub(p, across) } else { add(p, across) });
        }
        before = normal;
        if h.global(DEV_TRACE) == 1 {
            let double = |at: usize| {
                let d = f64::from(f32::from_bits(hit[at]));
                [d.to_bits() as u32, (d.to_bits() >> 32) as u32]
            };
            let mut args = Vec::with_capacity(12);
            for at in [hit::FROM, hit::FROM + 1, hit::TO, hit::TO + 1] {
                args.extend(double(at));
            }
            args.extend([hit[hit::DETAIL], hit[hit::KIND], code as u32, tries as u32]);
            h.sprintf(TRACE_FORMAT, &args);
        }
    }
    if code != 1 {
        return 0;
    }
    let area = h.peek(module, 0x48);
    local[2] = h.compute_z_value(area, local, f32::from_bits(x87_float_copy(local[2])), 0);
    let id = h.peek(this, 4);
    let sapp = server_app(h);
    let from = peek3(h, this, 0x24);
    h.update_subareas_on_move_to(sapp, id, from, local);
    h.own_set_position(local);
    h.poke(this, 0x1e4, local[0]);
    h.poke(this, 0x1e8, local[1]);
    h.poke(this, 0x1ec, local[2]);
    let id = h.peek(this, 4);
    let sapp = server_app(h);
    let orientation = peek3(h, this, 0x30);
    h.update_player_position(sapp, id, local, orientation);
    let app = client_app(h);
    let party = h.party(app);
    let facing = peek3(h, this, 0x30);
    let yaw = h.yaw(facing);
    h.process_point(party.wrapping_add(0x2dc), local, yaw, f32::from_bits(radius));
    1
}

/// One TestDirectLine of the loop: the height from the pathfinding information, the creature's
/// id, the area, from the position to the target.
fn direct_line<H: StepHost + ?Sized>(h: &mut H, module: u32, pathfind: u32, local: Bits3, radius: u32, hit: &mut [u32; 18]) -> i32 {
    let this = h.this();
    let height = f32::from_bits(x87_float_copy(h.peek(pathfind, 0x14)));
    let id = h.peek(this, 4);
    let area = h.peek(module, 0x48);
    let start = peek3(h, this, 0x24);
    h.test_direct_line(area, id, start, local, f32::from_bits(radius), height, 1, hit)
}

/// : the server area's set to the server creature's pathfinding information, the closest path point
/// to the position and the height there (thrown away).
fn dev_path_point<H: StepHost + ?Sized>(h: &mut H) {
    let this = h.this();
    let server = h.server_creature();
    let info = h.peek(server, 0x380);
    let app = server_app(h);
    let module = h.server_module(app);
    let area = h.module_area(module);
    h.poke(area, 0x1b0, info);
    let app = server_app(h);
    let module = h.server_module(app);
    let area = h.module_area(module);
    let p = peek3(h, this, 0x24);
    let (found, index) = h.closest_path_point(area, p);
    if found == 0 {
        return;
    }
    let app = server_app(h);
    let module = h.server_module(app);
    let area = h.module_area(module);
    let at = index << 4;
    let x = x87_float_copy(x87_float_copy(h.peek(h.peek(area, 0x260), at)));
    let y = x87_float_copy(x87_float_copy(h.peek(h.peek(area, 0x260).wrapping_add(4), at)));
    let point = [x, y, 0.0f32.to_bits()];
    let app = server_app(h);
    let module = h.server_module(app);
    let area = h.module_area(module).wrapping_add(0x110);
    let app = server_app(h);
    h.compute_height(app, area, point, 0);
}

/// : the room and face under the target and their vertices, the line of sight from 1.5 m above the server
/// creature's feet two metres along its facing (ClearLineOfSight), and the face that line meets with its vertices: the
/// debug drawing's queries, all thrown away.
fn dev_line_of_sight<H: StepHost + ?Sized>(h: &mut H, target: u32) {
    let server = h.server_creature();
    let area = h.object_area(server);
    let to = peek3(h, target, 0);
    let index = h.room_index(area, to, 0);
    let server = h.server_creature();
    let area = h.object_area(server);
    let room = h.room(area, index);
    if room != 0 {
        let mesh = h.peek(room, 0x3c);
        let to = peek3(h, target, 0);
        let face = h.face_at(mesh, to, 1, b3([1.0, 1.0, 0.0]));
        vertices(h, room, face);
    }
    let server = h.server_creature();
    let p = peek3(h, server, 0x94);
    let eye = [f32::from_bits(p[0]), f32::from_bits(p[1]), (w(f32::from_bits(p[2])) + EYE) as f32];
    let server = h.server_creature();
    let look = scale(f3(peek3(h, server, 0xa0)), LOOK);
    let end = add(eye, look);
    let server = h.server_creature();
    let area = h.object_area(server);
    h.clear_line_of_sight(area, b3(eye), b3(end), 0, INVALID, INVALID, 0, 0);
    if room != 0 {
        h.line_hit_init(u32::MAX);
        let mesh = h.peek(room, 0x3c);
        let face = h.line_face(mesh, b3(eye), b3(end));
        if face != u32::MAX {
            vertices(h, room, face);
        }
    }
}

/// and three times on the room's mesh.
fn vertices<H: StepHost + ?Sized>(h: &mut H, room: u32, face: u32) {
    let mesh = h.peek(room, 0x3c);
    let (a, b, c) = h.face_vertices(mesh, 0, face);
    for v in [a, b, c] {
        let mesh = h.peek(room, 0x3c);
        h.vertex(mesh, v);
    }
}

#[cfg(test)]
mod tests;
