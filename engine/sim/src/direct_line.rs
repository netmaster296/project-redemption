//! CSWSArea::TestDirectLine with the CWalkHitInfo it fills, over the simulation's area: the
//! verdict `tsl_walkmesh::test_direct_line` gives, and the report the game's three tests write into the
//! caller's hit record (the engine passes its last argument on to each of them).

use tsl_walkmesh::{Checked, DirectLine, DirectLineObjects, RoomMesh, Vec3, WalkHitInfo, Walker};

use crate::server::SimArea;

/// The area's three object tests as TestDirectLine passes its report to them.
struct HitObjects<'a> {
    area: &'a SimArea,
    walker: &'a Walker,
    report: &'a mut WalkHitInfo,
}

impl DirectLineObjects for HitObjects<'_> {
    fn walls(&mut self, mesh: &RoomMesh, start: Vec3, end: Vec3, min_z: f32, max_z: f32, radius: f32) -> Checked<bool> {
        tsl_walkmesh::no_non_walk_polys_report(mesh, start, end, min_z, max_z, radius, Some(&mut *self.report))
    }

    /// NoNonWalkPolysDetailed with the heights widened by 1000 each way (TestDirectLine's), the walker's
    /// radius and the report; no ignore list and every door.
    fn objects(&mut self, start: Vec3, end: Vec3, min_z: f32, max_z: f32) -> Checked<bool> {
        let (low, high) = ((f64::from(min_z) - 1000.0) as f32, (f64::from(max_z) + 1000.0) as f32);
        Ok(tsl_walkmesh::no_non_walk_polys_detailed(self.area, start, end, low, high, self.walker.radius, &[], Some(&mut *self.report), false)?.0)
    }

    /// NoCreaturesOnLine as TestDirectLine asks it (the walker's skip flag lets everything through; a radius
    /// of 0 or less, or NaN, fails).
    fn creatures(&mut self, start: Vec3, end: Vec3) -> Checked<bool> {
        if self.walker.skip_creatures {
            return Ok(true);
        }
        let radius = self.walker.radius;
        if radius.is_nan() || radius <= 0.0 {
            return Ok(false);
        }
        let test = tsl_walkmesh::CreatureTest::DIRECT_LINE;
        Ok(tsl_walkmesh::no_creatures_on_line_report(self.area, start, end, self.walker, test, Some(&mut *self.report))?.blocker.is_none())
    }
}

/// CSWSArea::TestDirectLine(start, end, &radius, height, 0, &hit) as `walker` walks it: the verdict, and
/// `hit` (a fresh `WalkHitInfo::new` at the caller: CWalkHitInfo's constructor) filled as the tests above
/// fill it.
pub fn test_direct_line_hit(area: &SimArea, walker: &Walker, start: Vec3, end: Vec3, radius: f32, height: f32, hit: &mut WalkHitInfo) -> Checked<DirectLine> {
    let mut objects = HitObjects { area, walker, report: hit };
    tsl_walkmesh::test_direct_line(&area.walkmesh, start, end, radius, height, &mut objects)
}
