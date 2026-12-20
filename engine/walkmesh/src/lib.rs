//! Walkmesh queries rewritten from the game: which room and face a point is on, the
//! walkmesh height there, whether a creature can walk straight between two points (among the
//! area's doors, placeables and creatures), where it can stand, and whether a line of sight is
//! clear; and the server's pathfinder on top of them (`pathfind`). Movement and pathfinding for
//! the Rust engine, and for co-op guests answering these questions without the host's server.
//!
//! An area's walkmesh is its rooms' walkmeshes (`<room>.wok` for each room of the area's
//! .lyt, in layout order) used as stored. Room walkmeshes are already in area coordinates:
//! they load as binary BWMs whose type field marks them as world-space, so
//! CSWCollisionMesh::LocalToWorld leaves their vertices alone, and
//! CSWRoomSurfaceMesh::TransformToWorld only moves meshes loaded from text. The
//! layout's room positions place the room models, not their walkmeshes. The data agrees:
//! across the game's areas, 2454 of the 2579 perimeter edges leading to another room meet a
//! matching edge leading back in that room's walkmesh as stored, and none do once the rooms
//! are moved by their layout positions (`tsl wok check`).
//!
//! The queries read a mesh through `MeshRef`, borrowed from a parsed file or from the game's
//! own CSWRoomSurfaceMesh in memory, and decline (`Bad`) rather than panic when an index
//! leads outside its table.

// The engine's x87 tests treat NaN their own way; "not (a >= b)" says exactly which.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

mod area;
pub mod area_queries;
mod collision;
mod geometry;
mod mesh;
pub mod pathfind;
mod room;
mod safe;
mod statics;
pub mod use_range;
pub mod walk;
pub mod follow;
pub mod follow_modes;
pub mod move_to_point;
pub mod set_animation;
pub mod drive;
pub mod surface_mesh;
pub mod random_walk;
pub mod bump;
pub mod area_rest;
pub mod mesh_io;
pub mod outline;
pub mod test_mesh;

use tsl_formats::twoda::TwoDA;

pub use area::{
    Area, DirectLine, DirectLineObjects, FoundRoom, NoObjects, Room, Rooms, clear_line_of_sight,
    compute_height, get_room, material_under, position_walkable, room_index, test_direct_line,
};
pub use collision::{WalkHitInfo, no_non_walk_polys, no_non_walk_polys_report};
pub use mesh::{Bad, Checked, MeshRef, Placement};
pub use room::{ClippedSegment, HitReport, NO_FACE_HEIGHT, RoomMesh, SegmentHit, Walk};
pub use statics::{
    LINE_OF_SIGHT_RADIUS, LineOfSight, SeeThrough, StaticBox, Statics, clear_line_of_sight_whole, door_bounding_box, door_in_the_way, door_in_the_way_mode,
    mesh_bounding_box, no_non_walk_polys_detailed, no_non_walk_polys_detailed_mode, no_non_walk_polys_listed,
};
pub use safe::{
    AreaObjects, Creature, CreatureLine, CreatureTest, HitWalkerObjects, NO_OBJECT, NoAreaObjects, Walker, WalkerObjects, compute_safe_location, first_object_by_x,
    no_creatures_on_line, no_creatures_on_line_report, test_safe_location_point,
};
pub use tsl_formats::bwm::Vec3;

/// polyhit for the client's code (tsl-render's PartTrigger: its ear clipping and
/// HitCheckGeom): where the segment from `start` to `end` passes through the polygon from its
/// front, and the plane's unit normal (geometry.rs's, walkmesh-reference's).
pub fn polyhit(poly: &[Vec3], start: Vec3, end: Vec3) -> Option<(Vec3, Vec3)> {
    geometry::polyhit(poly, start, end).map(|h| (h.point, h.normal))
}

/// The mask that selects every material (CSWRoomSurfaceMesh::GetAllMaterialsMask).
pub const ALL_MATERIALS: u32 = u32::MAX;

/// Sets of surfacemat.2da rows as bit masks (bit n = row n), which select the faces a query
/// considers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MaterialMasks {
    /// "Walk" = 1: creatures can stand on it (GetWalkableMaterialMask).
    pub walkable: u32,
    /// "WalkCheck" = 1: walkable or blocking, so it counts when finding the face under a
    /// point and when testing a walk (GetWalkCheckMaterialMask).
    pub walk_check: u32,
    /// "LineOfSight" = 1: blocks line of sight (GetLOSMaterialMask).
    pub line_of_sight: u32,
    /// Every material (GetAllMaterialsMask: the constructor adds up all 32 bits).
    pub all: u32,
}

/// What the walkmesh queries need from surfacemat.2da.
#[derive(Clone, Debug, PartialEq)]
pub struct SurfaceMaterials {
    pub masks: MaterialMasks,
    /// Each row's "Walk" value.
    walk: Vec<i32>,
}

impl SurfaceMaterials {
    /// Reads the table as CSWRoomSurfaceMesh's constructor does: a mask bit is set
    /// when that row, among the first 32, has exactly 1 in the column. Cells are read as
    /// C2DA::GetINTEntry reads a binary 2DA (sscanf "%i"); empty cells and rows past the
    /// table's end are 0.
    pub fn from_2da(table: &TwoDA) -> SurfaceMaterials {
        let value = |row: usize, column: &str| table.get(row, column).map_or(0, c_int);
        let mask = |column: &str| (0..32).filter(|&row| value(row, column) == 1).fold(0, |m, row| m | 1 << row);
        SurfaceMaterials {
            masks: MaterialMasks {
                walkable: mask("Walk"),
                walk_check: mask("WalkCheck"),
                line_of_sight: mask("LineOfSight"),
                all: ALL_MATERIALS,
            },
            walk: (0..table.rows()).map(|row| value(row, "Walk")).collect(),
        }
    }

    /// Masks only, for meshes built without the table (tests, tools).
    pub fn from_masks(masks: MaterialMasks) -> SurfaceMaterials {
        let walk = (0..32).map(|row| i32::from(masks.walkable & 1 << row != 0)).collect();
        SurfaceMaterials { masks, walk }
    }

    /// The material's "Walk" value (0 past the table), as CSWSArea::PositionWalkable reads it.
    pub fn walk(&self, material: u32) -> i32 {
        self.walk.get(material as usize).copied().unwrap_or(0)
    }
}

/// sscanf "%i": optional sign, then hex after "0x", octal after a leading 0, else decimal,
/// stopping at the first other character; no digits read as 0.
fn c_int(text: &str) -> i32 {
    let text = text.trim_start();
    let (negative, digits) = match text.as_bytes().first() {
        Some(b'-') => (true, &text[1..]),
        Some(b'+') => (false, &text[1..]),
        _ => (false, text),
    };
    let (radix, digits) = match digits.as_bytes() {
        [b'0', b'x' | b'X', ..] => (16, &digits[2..]),
        [b'0', ..] => (8, digits),
        _ => (10, digits),
    };
    let value = digits
        .chars()
        .map_while(|c| c.to_digit(radix))
        .fold(0i32, |n, d| n.wrapping_mul(radix as i32).wrapping_add(d as i32));
    if negative { value.wrapping_neg() } else { value }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_from_surfacemat() {
        let table = TwoDA::parse(
            b"2DA V2.0\n\n label walk walkcheck lineofsight\n0 NotDefined 0 0 0\n1 Dirt 1 1 1\n2 Obscuring 0 0 1\n3 Nonwalk 0 1 1\n4 Odd 2 0x1 ****\n",
        )
        .unwrap();
        let materials = SurfaceMaterials::from_2da(&table);
        assert_eq!(materials.masks, MaterialMasks { walkable: 0b10, walk_check: 0b11010, line_of_sight: 0b1110, all: u32::MAX });
        assert_eq!((materials.walk(1), materials.walk(4), materials.walk(99)), (1, 2, 0));
    }

    #[test]
    fn c_integers() {
        assert_eq!([c_int("12"), c_int("-3"), c_int("0x1f"), c_int("010"), c_int(""), c_int("7up")], [12, -3, 31, 8, 0, 7]);
    }
}
