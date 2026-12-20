//! The HUD's minimap: the module's map object (CSWSAreaMap, the
//! module's ) as LoadAreaHeader sets it up from the.are's `Map` struct, the world-to-map
//! transform the server's UpdateMapData feeds with the party's positions, and the HUD's
//! placement of the map picture and the arrow (CSWGuiMainInterface: InitializeMap, the
//! per-frame draw, the constructor's arrow).
//!
//! The map picture is `lbl_map<module>` (the module's area name; LoadAreaHeader only sets the
//! map up when that texture exists as a TGA or TPC, and InitializeMap formats the same name), a
//! 588 x 294 pixel space that the map label's.gui size
//! stands for.

use tsl_formats::gff::{Struct, Value};
use tsl_gui::fpu::ftol;

/// The map space's width and height in map pixels (GetMapPixelFromWorldCoord
/// accepts 0..=0x24c and 0..=0x126).
pub const MAP_WIDTH: f64 = 588.0;
pub const MAP_HEIGHT: f64 = 294.0;
/// cap on MapResX (and its value for 0).
pub const RES_X_MAX: i32 = 0x58;

/// The arguments LoadAreaHeader passes from the.are's `Map` struct: MapResX
/// NorthAxis, WorldPt1X/1Y/2X/2Y, MapPt1X/1Y/2X/2Y (map pixels), MapZoom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapFields {
    pub res_x: i32,
    pub north_axis: i32,
    pub world: [f32; 4],
    pub map: [i32; 4],
    pub zoom: i32,
}

/// A float map point as LoadAreaHeader rounds it (0x524f..): times `scale` stored as a float,
/// plus 0.5 stored as a float, floor stored as a float, then _ftol.
pub fn map_point(v: f32, scale: f64) -> i32 {
    let scaled = (v as f64 * scale) as f32;
    let half = (scaled as f64 + 0.5) as f32;
    let floor = (half as f64).floor() as f32;
    ftol(floor as f64)
}

fn int(s: &Struct, label: &str, default: i32) -> i32 {
    match s.get(label) {
        Some(Value::Float(_)) | None => default,
        Some(v) => v.as_int().map_or(default, |i| i as i32),
    }
}

fn float(s: &Struct, label: &str) -> f32 {
    match s.get(label) {
        Some(Value::Float(f)) => *f,
        _ => 0.0,
    }
}

/// The map fields of an.are's root: None without a `Map`
/// struct or with MapResX 0 (the "no map" call). MapZoom defaults to 1, NorthAxis to 0; map
/// points stored as floats are fractions of the map space (times 588 and 294), as ints pixels.
pub fn map_fields(are: &Struct) -> Option<MapFields> {
    let Some(Value::Struct(m)) = are.get("Map") else { return None };
    let res_x = int(m, "MapResX", 0);
    if res_x == 0 {
        return None;
    }
    let map = if matches!(m.get("MapPt1X"), Some(Value::Float(_))) {
        [("MapPt1X", MAP_WIDTH), ("MapPt1Y", MAP_HEIGHT), ("MapPt2X", MAP_WIDTH), ("MapPt2Y", MAP_HEIGHT)].map(|(l, s)| map_point(float(m, l), s))
    } else {
        ["MapPt1X", "MapPt1Y", "MapPt2X", "MapPt2Y"].map(|l| int(m, l, 0))
    };
    Some(MapFields {
        res_x,
        north_axis: int(m, "NorthAxis", 0),
        world: ["WorldPt1X", "WorldPt1Y", "WorldPt2X", "WorldPt2Y"].map(|l| float(m, l)),
        map,
        zoom: int(m, "MapZoom", 1),
    })
}

/// What GetMapData writes through its three pointers: the explored block's size in dwords,
/// MapResX and the rows.
pub type MapSize = (u32, i32, i32);

#[derive(Clone, Debug, PartialEq)]
pub struct AreaMap {
    /// The explored bits (+0, a block of +4 dwords); empty: no map.
    pub explored: Vec<u32>,
    pub res_x: i32,
    pub res_y: i32,
    pub north_axis: i32,
    /// 1 / MapZoom.
    pub zoom_scale: f32,
    pub scale: [f32; 2],
    pub offset: [f32; 2],
    pub members: [(i32, i32); 3],
    /// Their map yaws.
    pub facing: [f32; 3],
}

impl Default for AreaMap {
    fn default() -> AreaMap {
        AreaMap::new()
    }
}

/// The north axis' turn of a world point (the swaps and negations and
/// GetMapPixelFromWorldCoord make, each through a float store): 3 takes (x, y) to (-y, x), 1 to
/// (-x, -y), 2 to (y, -x).
fn axis(north: i32, x: f32, y: f32) -> (f32, f32) {
    match north {
        3 => (-y, x),
        1 => (-x, -y),
        2 => (y, -x),
        _ => (x, y),
    }
}

impl AreaMap {
    pub fn new() -> AreaMap {
        AreaMap { explored: Vec::new(), res_x: 0, res_y: 0, north_axis: 0, zoom_scale: 0.0, scale: [0.0; 2], offset: [0.0; 2], members: [(-1, -1); 3], facing: [0.0; 3] }
    }

    /// The map as LoadAreaHeader leaves a fresh one: with the fields, or the "no
    /// map" call (which changes nothing).
    pub fn of(fields: Option<&MapFields>) -> AreaMap {
        let mut m = AreaMap::new();
        if let Some(f) = fields {
            m.set_up(f);
        }
        m
    }

    /// Whether there is a map (+4, the explored block's size, is not 0).
    pub fn has_map(&self) -> bool {
        !self.explored.is_empty()
    }

    pub fn set_up(&mut self, f: &MapFields) {
        let res_x = if f.res_x > RES_X_MAX || f.res_x == 0 { RES_X_MAX } else { f.res_x };
        self.res_x = res_x;
        self.res_y = ftol(res_x as f64 * MAP_HEIGHT / MAP_WIDTH).max(1);
        self.zoom_scale = (1.0 / f.zoom as f64) as f32;
        self.north_axis = f.north_axis;
        if !self.explored.is_empty() {
            return;
        }
        let cells = (res_x + 1).wrapping_mul(self.res_y + 1);
        let dwords = (cells / 32).wrapping_add(1);
        self.explored = vec![0; dwords.max(0) as usize];
        let (x1, y1) = axis(f.north_axis, f.world[0], f.world[1]);
        let (x2, y2) = axis(f.north_axis, f.world[2], f.world[3]);
        let [mx1, my1, mx2, my2] = f.map;
        let dx = (x2 as f64 - x1 as f64) as f32;
        let sx = (dx as f64 / mx2.wrapping_sub(mx1) as f64) as f32;
        let dy = (y2 as f64 - y1 as f64) as f32;
        let sy = (dy as f64 / my2.wrapping_sub(my1) as f64) as f32;
        self.scale = [sx, sy];
        self.offset = [(x1 as f64 - mx1 as f64 * sx as f64) as f32, (y1 as f64 - my1 as f64 * sy as f64) as f32];
    }

    pub fn map_pixel(&self, x: f32, y: f32) -> (bool, i32, i32) {
        let (x, y) = axis(self.north_axis, x, y);
        let px = ftol((x as f64 - self.offset[0] as f64) / self.scale[0] as f64 + 0.5);
        let py = ftol((y as f64 - self.offset[1] as f64) / self.scale[1] as f64 + 0.5);
        if px < 0 || px > 0x24c || py < 0 || py > 0x126 { (false, -1, -1) } else { (true, px, py) }
    }

    /// CSWSAreaMap::SetPartyMemberWorldLocation: with a map and a member below 3, its
    /// map pixel when the point is on the map (else the last one stays).
    pub fn set_member_location(&mut self, member: usize, x: f32, y: f32) {
        if !self.has_map() || member >= 3 {
            return;
        }
        let (ok, px, py) = self.map_pixel(x, y);
        if ok {
            self.members[member] = (px, py);
        }
    }

    /// CSWSAreaMap::SetPartyMemberWorldOrientation: the member's map yaw.
    pub fn set_member_orientation(&mut self, member: usize, dir: [f32; 3]) {
        if self.has_map() && member < 3 {
            self.facing[member] = self.map_yaw(dir);
        }
    }

    pub fn member(&self, member: usize) -> Option<(i32, i32)> {
        if !self.has_map() || member >= 3 || self.members[member].0 == -1 {
            return None;
        }
        Some(self.members[member])
    }

    pub fn map_yaw(&self, dir: [f32; 3]) -> f32 {
        let y = yaw(dir);
        match self.north_axis {
            1 => (y as f64 + 180.0) as f32,
            2 => (y as f64 + 90.0) as f32,
            3 => (y as f64 + 270.0) as f32,
            _ => y,
        }
    }
}

impl AreaMap {
    pub fn grid_pixel(&self, px: i32, py: i32) -> (bool, i32, i32) {
        if px > 0x24c || px < 0 || py > 0x126 || py < 0 {
            return (false, -1, -1);
        }
        let cw = (MAP_WIDTH / self.res_x as f64) as f32;
        let ch = (MAP_HEIGHT / self.res_y as f64) as f32;
        (true, ftol(px as f64 / cw as f64 + 0.5), ftol(py as f64 / ch as f64 + 0.5))
    }

    /// The explored bit of grid cell (gx, gy): bit (MapResX + 1) gy + gx (a signed division by
    /// 32 picks the dword, the signed remainder the bit).
    fn bit(&self, gx: i32, gy: i32) -> (i32, u32) {
        let n = (self.res_x.wrapping_add(1)).wrapping_mul(gy).wrapping_add(gx);
        (n / 32, (n % 32) as u32 & 0x1f)
    }

    pub fn explore_pixel(&mut self, px: i32, py: i32) {
        if px > 0x24c || px < 0 || py > 0x126 || py < 0 {
            return;
        }
        let (ok, gx, gy) = self.grid_pixel(px, py);
        if !ok {
            return;
        }
        let (word, bit) = self.bit(gx, gy);
        // `if (word <= +4)`: one past the block's last dword passes the game's test.
        if word >= 0 && (word as usize) < self.explored.len() {
            self.explored[word as usize] |= 1 << bit;
        }
    }

    pub fn set_world_point_explored(&mut self, x: f32, y: f32, radius: i32) {
        if !self.has_map() {
            return;
        }
        let (ok, px, py) = self.map_pixel(x, y);
        if !ok {
            return;
        }
        let (sx, sy) = (0x24c / self.res_x, 0x126 / self.res_y);
        for i in -radius..=radius {
            let span = radius - i.abs();
            for j in -span..=span {
                let mx = (sx.wrapping_mul(i).wrapping_add(px)).clamp(0, 0x24c);
                let my = (sy.wrapping_mul(j).wrapping_add(py)).clamp(0, 0x126);
                self.explore_pixel(mx, my);
            }
        }
    }

    pub fn is_world_point_explored(&self, x: f32, y: f32) -> bool {
        if !self.has_map() {
            return false;
        }
        let (ok, px, py) = self.map_pixel(x, y);
        if !ok {
            return false;
        }
        let (ok, gx, gy) = self.grid_pixel(px, py);
        if !ok {
            return false;
        }
        let (word, bit) = self.bit(gx, gy);
        if word > self.explored.len() as i32 {
            return false;
        }
        self.explored.get(word as usize).is_some_and(|w| w & (1 << bit) != 0)
    }

    /// CSWSAreaMap::LoadSavedAreaMapData: a save's explored bits (the GIT's AreaMap:
    /// AreaMapData, AreaMapDataSize / 4 dwords, AreaMapResX, AreaMapResY) copied in when the
    /// sizes are this map's.
    pub fn load_saved(&mut self, data: &[u32], res_x: i32, res_y: i32) {
        if self.has_map() && res_x == self.res_x && res_y == self.res_y && data.len() == self.explored.len() {
            self.explored.copy_from_slice(data);
        }
    }

    /// The explored grid's cell is set (the hider's test).
    pub fn explored_bit(&self, n: i32) -> bool {
        let (word, bit) = ((n / 32), (n % 32) as u32 & 0x1f);
        word >= 0 && self.explored.get(word as usize).is_some_and(|w| w & (1 << bit) != 0)
    }

    pub fn map_data(&self) -> Option<(&[u32], MapSize)> {
        if self.explored.is_empty() {
            return None;
        }
        Some((&self.explored, (self.explored.len() as u32, self.res_x, self.res_y)))
    }

    pub fn member_yaw(&self, member: i32) -> Option<f32> {
        if self.explored.is_empty() || member >= 3 {
            return Some(0.0);
        }
        (member >= 0).then(|| self.facing[member as usize])
    }

    /// : with a
    /// block (+0 not NULL), every explored bit set (`memset(block, 0xff, size * 4)`).
    pub fn explore_all(&mut self) {
        for w in self.explored.iter_mut() {
            *w = u32::MAX;
        }
    }

    /// : with a block, allocator on it, then +0 NULL
    /// and its size 0.
    pub fn free_explored(&mut self) {
        self.explored = Vec::new();
    }
}

/// The GIT's AreaMap struct: (the explored dwords, AreaMapResX, AreaMapResY), as the module's
/// loader reads them for LoadSavedAreaMapData (0x52xxxx's AreaMap reader, global_0052).
pub fn saved_explored(git: &Struct) -> Option<(Vec<u32>, i32, i32)> {
    let Some(Value::Struct(m)) = git.get("AreaMap") else { return None };
    let Some(Value::Void(data)) = m.get("AreaMapData") else { return None };
    let size = int(m, "AreaMapDataSize", 0) as usize;
    let words = data[..size.min(data.len())].chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    Some((words, int(m, "AreaMapResX", 0), int(m, "AreaMapResY", 0)))
}

pub fn yaw(dir: [f32; 3]) -> f32 {
    if dir[1] == 0.0 && dir[0] == 0.0 {
        return 0.0;
    }
    let a = (-(dir[0] as f64)).atan2(dir[1] as f64) as f32;
    (a as f64 * 57.295_776_367_187_5) as f32
}

/// The HUD's view of the map: LBL_MAPVIEW's extent (the constructor copies it to from a
/// label it loads on the stack), LBL_MAP's size from its.gui and LBL_ARROW's
/// size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    pub view: (i32, i32, i32, i32),
    pub label: (i32, i32),
    pub arrow: (i32, i32),
}

impl Frame {
    /// InitializeMap: LBL_MAP's size, ftol(zoom scale x the .gui size) (`fld dword; fimul`).
    pub fn map_size(&self, zoom_scale: f32) -> (i32, i32) {
        (ftol(zoom_scale as f64 * self.label.0 as f64), ftol(zoom_scale as f64 * self.label.1 as f64))
    }

    /// : LBL_MAP's origin in the view for the leader's map pixel: the pixel scaled
    /// to the label's.gui size (ftol(p x size / 588), ftol(p x size / 294)), then ftol(half the
    /// view (an int halved toward zero) - that x the zoom scale).
    pub fn map_origin(&self, pixel: (i32, i32), zoom_scale: f32) -> (i32, i32) {
        let px = ftol(pixel.0 as f64 * self.label.0 as f64 / MAP_WIDTH);
        let py = ftol(pixel.1 as f64 * self.label.1 as f64 / MAP_HEIGHT);
        let x = ftol((self.view.2 / 2) as f64 - px as f64 * zoom_scale as f64);
        let y = ftol((self.view.3 / 2) as f64 - py as f64 * zoom_scale as f64);
        (x, y)
    }

    pub fn hider(&self, m: &AreaMap, map: (i32, i32)) -> Vec<[f32; 4]> {
        let mut out = Vec::new();
        if !m.has_map() {
            return out;
        }
        let (res_x, res_y) = (m.res_x, m.res_y);
        let cw = (self.label.0 as f64 / res_x as f64) as f32;
        let ch = (self.label.1 as f64 / res_y as f64) as f32;
        let qw = (cw as f64 * 4.0) as f32;
        let qh = (ch as f64 * 4.0) as f32;
        let (vw, vh) = (self.view.2, self.view.3);
        let pad_x = ftol(qw as f64 * 0.5 / cw as f64);
        let pad_y = ftol(qh as f64 * 0.5 / ch as f64);
        let mut c0 = -ftol(map.0 as f64 / cw as f64) - pad_x;
        let mut c1 = ftol(vw as f64 / cw as f64) + c0 + 2 * pad_x;
        let mut r0 = -ftol(map.1 as f64 / ch as f64) - pad_y;
        let mut r1 = ftol(vh as f64 / ch as f64) + r0 + 2 * pad_y;
        let mut fy = (r0 as f64 * ch as f64 + map.1 as f64) as f32;
        let mut index = (res_x + 1).wrapping_mul(r0);
        if r0 < 0 {
            fy = (-r0 as f64 * ch as f64 + fy as f64) as f32;
            index = (res_x + 1).wrapping_mul(-r0).wrapping_add(index);
            r0 = 0;
        }
        r1 = r1.min(res_y);
        c0 = c0.max(0);
        c1 = c1.min(res_x);
        for _ in r0..=r1 {
            let mut fx = (c0 as f64 * cw as f64 + map.0 as f64) as f32;
            for c in c0..=c1 {
                if !m.explored_bit(index.wrapping_add(c)) {
                    let x = ((fx as f64 - qw as f64 * 0.5) / vw as f64) as f32;
                    let y = ((fy as f64 - qh as f64 * 0.5) / vh as f64) as f32;
                    out.push([x, y, (qw as f64 / vw as f64) as f32, (qh as f64 / vh as f64) as f32]);
                }
                fx = (fx as f64 + cw as f64) as f32;
            }
            fy = (fy as f64 + ch as f64) as f32;
            index = index.wrapping_add(res_x + 1);
        }
        out
    }

    /// The constructor: LBL_ARROW centred in the view ((view - arrow) / 2, ints
    /// halved toward zero), its size kept.
    pub fn arrow_origin(&self) -> (i32, i32) {
        ((self.view.2 - self.arrow.0) / 2, (self.view.3 - self.arrow.1) / 2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 201TEL's Map struct (Modules/201tel.mod's 201tel.are, TSLRCM): MapResX 24, NorthAxis 0,
    /// WorldPt1 (-52.85, 66.55), WorldPt2 (127.14, -30.69), MapPt1 (0.199, 0.17), MapPt2 (0.814,
    /// 0.834) as floats, MapZoom 1.
    fn telos(north_axis: i32) -> MapFields {
        let map = [map_point(0.199, MAP_WIDTH), map_point(0.17, MAP_HEIGHT), map_point(0.814, MAP_WIDTH), map_point(0.834, MAP_HEIGHT)];
        MapFields { res_x: 24, north_axis, world: [-52.85, 66.55, 127.14, -30.69], map, zoom: 1 }
    }

    // The expected numbers below come from an independent model of the game's steps (Python
    // doubles for the x87's 53-bit precision, struct-packed floats for its ).

    #[test]
    fn map_points_round_as_the_loader() {
        // 0.199 x 588 = 117.01.. -> 117.51.. -> 117; 0.17 x 294 = 49.98 -> 50.48 -> 50.
        assert_eq!(telos(0).map, [117, 50, 479, 245]);
        // 0.5 x 294 = 147 exactly: + 0.5 floors back to 147.
        assert_eq!(map_point(0.5, MAP_HEIGHT), 147);
        assert_eq!(map_point(f32::NAN, MAP_WIDTH), i32::MIN);
    }

    #[test]
    fn set_up_caps_the_resolution_and_sizes_the_explored_block() {
        let m = AreaMap::of(Some(&telos(0)));
        // ftol(24 x 294 / 588) = 12; (25 x 13) / 32 + 1 = 11.
        assert_eq!((m.res_x, m.res_y, m.explored.len()), (24, 12, 11));
        assert_eq!(m.zoom_scale, 1.0);
        let mut f = telos(0);
        f.res_x = 0x70;
        let m = AreaMap::of(Some(&f));
        // Capped at 0x58: 44 rows, (89 x 45) / 32 + 1 = 126.
        assert_eq!((m.res_x, m.res_y, m.explored.len()), (0x58, 44, 126));
        f.zoom = 2;
        assert_eq!(AreaMap::of(Some(&f)).zoom_scale, 0.5);
        f.zoom = 3;
        assert_eq!(AreaMap::of(Some(&f)).zoom_scale.to_bits(), 0x3eaa_aaab);
        assert!(!AreaMap::of(None).has_map());
    }

    #[test]
    fn telos_transform_and_pixels() {
        let m = AreaMap::of(Some(&telos(0)));
        assert_eq!(m.scale.map(f32::to_bits), [0x3efe_924c, 0xbeff_513e]);
        assert_eq!(m.offset.map(f32::to_bits), [0xc2de_0c10, 0x42b6_f778]);
        assert_eq!(m.map_pixel(0.0, 0.0), (true, 223, 183));
        assert_eq!(m.map_pixel(10.5, 20.25), (true, 244, 143));
        // The two world points land on their map points.
        assert_eq!(m.map_pixel(-52.85, 66.55), (true, 117, 50));
        assert_eq!(m.map_pixel(127.14, -30.69), (true, 479, 245));
        assert_eq!(m.map_pixel(-500.0, 0.0), (false, -1, -1));
    }

    #[test]
    fn nar_shaddaa_transform_and_pixels() {
        // 301nar.are: WorldPt1 (67.68, 28.97), WorldPt2 (-76.17, 9.61), MapPt1 (0.846, 0.349),
        // MapPt2 (0.348, 0.487): the map runs right to left.
        let map = [map_point(0.846, MAP_WIDTH), map_point(0.349, MAP_HEIGHT), map_point(0.348, MAP_WIDTH), map_point(0.487, MAP_HEIGHT)];
        assert_eq!(map, [497, 103, 205, 143]);
        let m = AreaMap::of(Some(&MapFields { res_x: 24, north_axis: 0, world: [67.68, 28.97, -76.17, 9.61], map, zoom: 1 }));
        assert_eq!(m.scale.map(f32::to_bits), [0x3efc_3aeb, 0xbef7_ceda]);
        assert_eq!(m.offset.map(f32::to_bits), [0xc331_291d, 0x429d_a4dd]);
        assert_eq!(m.map_pixel(0.0, 0.0), (true, 360, 163));
        assert_eq!(m.map_pixel(-52.85, 66.55), (true, 252, 25));
        assert_eq!(m.map_pixel(127.14, -30.69), (false, -1, -1));
    }

    #[test]
    fn turned_north_axes() {
        // 201TEL's points with each north axis (no shipped area is needed for the arithmetic).
        for (north, scale, offset, origin, p) in [
            (1, [0xbefe_924c, 0x3eff_513e], [0x42de_0c10, 0xc2b6_f778], (223, 183), (244, 143)),
            (2, [0xbe89_8867, 0xbf6c_4b68], [0x42c3_f4f1, 0x42c6_00a8], (365, 107), (289, 119)),
            (3, [0x3e89_8867, 0x3f6c_4b68], [0xc2c3_f4f1, 0xc2c6_00a8], (365, 107), (289, 119)),
        ] {
            let m = AreaMap::of(Some(&telos(north)));
            assert_eq!(m.scale.map(f32::to_bits), scale, "axis {north}");
            assert_eq!(m.offset.map(f32::to_bits), offset, "axis {north}");
            assert_eq!(m.map_pixel(0.0, 0.0), (true, origin.0, origin.1), "axis {north}");
            assert_eq!(m.map_pixel(10.5, 20.25), (true, p.0, p.1), "axis {north}");
            assert_eq!(m.map_pixel(-52.85, 66.55), (true, 117, 50), "axis {north}");
        }
    }

    #[test]
    fn members_keep_their_last_pixel_off_the_map() {
        let mut m = AreaMap::of(Some(&telos(0)));
        assert_eq!(m.member(0), None);
        m.set_member_location(0, 0.0, 0.0);
        assert_eq!(m.member(0), Some((223, 183)));
        m.set_member_location(0, -500.0, 0.0);
        assert_eq!(m.member(0), Some((223, 183)));
        m.set_member_location(3, 0.0, 0.0);
        assert_eq!(m.member(3), None);
        let mut none = AreaMap::new();
        none.set_member_location(0, 0.0, 0.0);
        assert_eq!(none.member(0), None);
    }

    #[test]
    fn yaw_is_degrees_counterclockwise_from_north() {
        assert_eq!(yaw([0.0, 0.0, 1.0]), 0.0);
        assert_eq!(yaw([0.0, 1.0, 0.0]), 0.0);
        // atan2(-1, 0) = -pi/2 as a float, times 57.2957763671875.
        let quarter = ((-std::f64::consts::FRAC_PI_2) as f32 as f64 * 57.295_776_367_187_5) as f32;
        assert_eq!(yaw([1.0, 0.0, 0.0]), quarter);
        let mut m = AreaMap::new();
        m.north_axis = 3;
        assert_eq!(m.map_yaw([1.0, 0.0, 0.0]), (quarter as f64 + 270.0) as f32);
        m.north_axis = 1;
        assert_eq!(m.map_yaw([0.0, 1.0, 0.0]), 180.0);
    }

    #[test]
    fn the_hud_places_the_map_under_the_arrow() {
        // Round numbers for the arithmetic (gui_hud's test reads mipc28x6_p's own sizes).
        let f = Frame { view: (680, 8, 113, 113), label: (440, 220), arrow: (32, 32) };
        assert_eq!(f.map_size(1.0), (440, 220));
        assert_eq!(f.map_size(0.5), (220, 110));
        // Pixel (294, 147) of 588 x 294 is the label's middle: (220, 110); the view's half is 56.
        assert_eq!(f.map_origin((294, 147), 1.0), (56 - 220, 56 - 110));
        // ftol(223 x 440 / 588) = ftol(166.87..) = 166; ftol(183 x 220 / 294) = ftol(136.93..) = 136.
        assert_eq!(f.map_origin((223, 183), 1.0), (56 - 166, 56 - 136));
        // Zoom 2: ftol(56 - 166 x 0.5) = -27; ftol(56 - 136 x 0.5) = -12.
        assert_eq!(f.map_origin((223, 183), 0.5), (-27, -12));
        // ftol truncates toward zero: ftol(152 x 440 / 588) = 113, ftol(56 - 113 x 0.5) =
        // ftol(-0.5) = 0.
        assert_eq!(f.map_origin((152, 0), 0.5).0, 0);
        assert_eq!(f.map_origin((153, 0), 0.5).0, -1);
        assert_eq!(f.arrow_origin(), (40, 40));
    }

    #[test]
    fn the_map_data_and_the_member_yaws() {
        // : `cmp 0, size; sbb; neg` - no block, NULL and nothing written.
        let mut m = AreaMap::new();
        assert_eq!((m.map_data(), m.member_yaw(0)), (None, Some(0.0)));
        m.set_up(&telos(0));
        m.facing = [10.0, 20.0, 30.0];
        let (block, (size, res_x, res_y)) = m.map_data().unwrap();
        assert_eq!((block.len() as u32, size, res_x, res_y), (m.explored.len() as u32, m.explored.len() as u32, m.res_x, m.res_y));
        // : member 3 on is 0.0 (signed: a negative one reads the fields before).
        assert_eq!((m.member_yaw(2), m.member_yaw(3), m.member_yaw(-1)), (Some(30.0), Some(0.0), None));
        m.explore_all();
        assert!(m.explored.iter().all(|w| *w == u32::MAX) && m.explored_bit(5));
        m.free_explored();
        assert!(!m.has_map() && m.map_data().is_none());
    }

    #[test]
    fn explored_cells_and_the_saved_bits() {
        let mut m = AreaMap::of(Some(&telos(0)));
        // (0, 0) is map pixel (223, 183): cell (ftol(223 / 24.5 + 0.5), ftol(183 / 24.5 + 0.5)) =
        // (9, 7), bit 25 x 7 + 9 = 184.
        assert_eq!(m.grid_pixel(223, 183), (true, 9, 7));
        assert_eq!(m.grid_pixel(589, 0), (false, -1, -1));
        assert!(!m.is_world_point_explored(0.0, 0.0));
        m.set_world_point_explored(0.0, 0.0, 0);
        assert_eq!(m.explored[184 / 32], 1 << (184 % 32));
        assert!(m.is_world_point_explored(0.0, 0.0));
        // Radius 1: the diamond's four neighbours (steps of 588 / 24 = 24 and 294 / 12 = 24 map
        // pixels): cells (8, 7), (10, 7), (9, 6) and (9, 8) too.
        m.set_world_point_explored(0.0, 0.0, 1);
        for n in [184 - 1, 184 + 1, 184 - 25, 184 + 25] {
            assert!(m.explored_bit(n), "{n}");
        }
        assert!(!m.explored_bit(184 - 26));
        let saved = m.explored.clone();
        let mut fresh = AreaMap::of(Some(&telos(0)));
        fresh.load_saved(&saved, 24, 13);
        assert!(fresh.explored.iter().all(|&w| w == 0));
        fresh.load_saved(&saved, 24, 12);
        assert_eq!(fresh.explored, saved);
    }

    /// quads, pinned to an independent model of its steps (Python doubles and
    /// struct floats): LBL_MAP's.gui size 934 x 307 at 1280x720, a 144-pixel view, MapResX 24.
    #[test]
    fn the_hider_covers_the_unexplored_cells() {
        let f = Frame { view: (18, 8, 144, 144), label: (934, 307), arrow: (20, 20) };
        let mut m = AreaMap::of(Some(&telos(0)));
        let quads = f.hider(&m, (-366, -260));
        // Columns 7..=14, rows 8..=12: 40 cells, none explored.
        assert_eq!(quads.len(), 40);
        assert_eq!(quads[0].map(f32::to_bits), [0xbf98_5ed0, 0xbf3d_5555, 0x3f8a_5ed1, 0x3f35_ed0a]);
        assert_eq!(quads[1][0].to_bits(), 0xbf6b_8e38);
        for n in [208, 233] {
            m.explored[n / 32] |= 1 << (n % 32);
        }
        assert_eq!(f.hider(&m, (-366, -260)).len(), 38);
        // The map's corner in view: rows and columns from 0.
        let quads = f.hider(&AreaMap::of(Some(&telos(0))), (40, 30));
        assert_eq!(quads.len(), 35);
        assert_eq!(quads[0].map(f32::to_bits), [0xbe86_84be, 0xbe16_84bd, 0x3f8a_5ed1, 0x3f35_ed0a]);
        assert!(f.hider(&AreaMap::new(), (0, 0)).is_empty());
    }

    #[test]
    fn save_map_round_trips_into_saved_explored_and_load_saved() {
        let mut explored = AreaMap::of(Some(&telos(0)));
        explored.set_world_point_explored(0.0, 0.0, 1);
        let (bits, (_, rx, ry)) = explored.map_data().expect("map data");
        let saved_data = tsl_world::save::git::AreaMapData { data: bits.to_vec(), res_x: rx, res_y: ry };
        let mut out = tsl_world::save::gff::Out::new(u32::MAX);
        tsl_world::save::git::save_map(&mut out, &saved_data);
        let bytes = tsl_world::save::gff::write_gff(b"GIT ", &out);
        let parsed = tsl_formats::gff::Gff::parse(&bytes).expect("parse GIT");
        let (words, got_x, got_y) = saved_explored(&parsed.root).expect("AreaMap struct");
        assert_eq!((got_x, got_y, words.as_slice()), (rx, ry, bits));
        let mut reloaded = AreaMap::of(Some(&telos(0)));
        reloaded.load_saved(&words, got_x, got_y);
        assert!(reloaded.is_world_point_explored(0.0, 0.0));
        assert_eq!(reloaded.explored, explored.explored);
    }
}
