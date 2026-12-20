//! CSWSArea::LoadPathPoints over a.pth read through a `Reader`: tsl-module's lift
//! (`pathpoints::load_path_points`) with the area's four fields collected in `PathData` instead
//! of written. The DLL's `module` shadow compares the area's... with it; tsl-sim's
//! `PathPoints::load` reads the same file.

use tsl_module::pathpoints::{self, PathFile};

use crate::gff::{Reader, Reads};

/// What the loader left in the area. A point or connection whose element wasn't read (another
/// struct id, or GetListElement failed) is `None`: the allocator's leftovers in the game.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PathData {
    /// when Path_Points was there.
    pub point_count: Option<u32>,
    /// entries: x, y, Conections, First_Conection.
    pub points: Vec<Option<[u32; 4]>>,
    /// when Path_Conections was there.
    pub connection_count: Option<u32>,
    /// entries.
    pub connections: Vec<Option<u32>>,
    /// The function's answer.
    pub answer: u32,
}

struct File<'r> {
    gff: &'r dyn Reader,
    out: PathData,
}

impl PathFile for File<'_> {
    type Element = u32;

    fn exists(&mut self) -> bool {
        true
    }

    fn open(&mut self) -> bool {
        true
    }

    fn elements(&mut self, list: &str) -> Option<Vec<Option<(u32, u32)>>> {
        let top = self.gff.top_level()?;
        let list = self.gff.list(top, list.as_bytes())?;
        Some((0..self.gff.list_count(&list)).map(|i| self.gff.list_element(&list, i).map(|e| (e, self.gff.element_type(e)))).collect())
    }

    fn float(&mut self, e: u32, label: &str) -> (bool, u32) {
        // ReadFieldFLOAT's x87 load and store: a signalling NaN comes back quiet.
        self.gff.float(e, label, 0)
    }

    fn dword(&mut self, e: u32, label: &str) -> (bool, u32) {
        self.gff.dword(e, label, 0)
    }

    fn close(&mut self) {}

    fn set_point_count(&mut self, count: u32) {
        self.out.point_count = Some(count);
    }

    fn alloc_points(&mut self, count: u32) {
        self.out.points = vec![None; count as usize];
    }

    fn write_point(&mut self, index: u32, point: [u32; 4]) {
        self.out.points[index as usize] = Some(point);
    }

    fn set_connection_count(&mut self, count: u32) {
        self.out.connection_count = Some(count);
    }

    fn alloc_connections(&mut self, count: u32) {
        self.out.connections = vec![None; count as usize];
    }

    fn write_connection(&mut self, index: u32, destination: u32) {
        self.out.connections[index as usize] = Some(destination);
    }
}

/// LoadPathPoints on a .pth that exists and opened.
pub fn load_path_points(gff: &dyn Reader) -> PathData {
    let mut f = File { gff, out: PathData::default() };
    f.out.answer = pathpoints::load_path_points(&mut f);
    f.out
}
