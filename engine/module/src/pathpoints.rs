/// The struct ids of the two lists' elements.
pub const POINT_STRUCT: u32 = 2;
pub const CONNECTION_STRUCT: u32 = 3;
/// The area's fields: the point count, the points, the connection count, the connections.
pub const AREA_POINT_COUNT: usize = 0x25c;
pub const AREA_POINTS: usize = 0x260;
pub const AREA_CONNECTION_COUNT: usize = 0x264;
pub const AREA_CONNECTIONS: usize = 0x268;
/// A point's size in bytes.
pub const POINT_SIZE: usize = 0x10;

/// The .pth and the area's writes, as LoadPathPoints makes them.
pub trait PathFile {
    /// A list element.
    type Element: Copy;
    /// CExoResMan::Exists(area resref, 0xbbb, 0).
    fn exists(&mut self) -> bool;
    /// allocator(0xa0) and CResGFF(0xbbb, "PTH ", resref); whether it loaded. A
    /// file that didn't is deleted by the host.
    fn open(&mut self) -> bool;
    /// GetTopLevelStruct, GetList(top, label) and GetListCount, then per index GetListElement
    /// (None where it fails) and GetElementType (None: no list).
    fn elements(&mut self, list: &str) -> Option<crate::triggers::Elements<Self::Element>>;
    /// ReadFieldFLOAT(e, label, 0.0): (found, bits).
    fn float(&mut self, e: Self::Element, label: &str) -> (bool, u32);
    /// ReadFieldDWORD(e, label, 0): (found, value).
    fn dword(&mut self, e: Self::Element, label: &str) -> (bool, u32);
    /// The file's deleting destructor.
    fn close(&mut self);
    /// area = count.
    fn set_point_count(&mut self, count: u32);
    /// area = allocator(16 * count).
    fn alloc_points(&mut self, count: u32);
    /// The 16 bytes + 0x10 * index: x, y, Conections, First_Conection.
    fn write_point(&mut self, index: u32, point: [u32; 4]);
    /// area = count.
    fn set_connection_count(&mut self, count: u32);
    /// area = allocator(4 * count).
    fn alloc_connections(&mut self, count: u32);
    /// The DWORD + 4 * index.
    fn write_connection(&mut self, index: u32, destination: u32);
}

/// CSWSArea::LoadPathPoints.
pub fn load_path_points<H: PathFile>(h: &mut H) -> u32 {
    let mut all_found = true;
    if !h.exists() {
        return 1;
    }
    if !h.open() {
        // : after the file's deleting destructor.
        return 0;
    }
    if let Some(points) = h.elements("Path_Points") {
        let count = points.len() as u32;
        h.set_point_count(count);
        if count == 0 {
            h.close();
            // : too, before the jump to the epilogue.
            return 0;
        }
        h.alloc_points(count);
        for (i, e) in points.into_iter().enumerate() {
            let Some((e, kind)) = e else { continue };
            if kind != POINT_STRUCT {
                continue;
            }
            let (f0, x) = h.float(e, "X");
            let (f1, y) = h.float(e, "Y");
            let (f2, n) = h.dword(e, "Conections");
            let (f3, first) = h.dword(e, "First_Conection");
            all_found &= f0 & f1 & f2 & f3;
            h.write_point(i as u32, [x, y, n, first]);
        }
    }
    if let Some(connections) = h.elements("Path_Conections") {
        let count = connections.len() as u32;
        h.set_connection_count(count);
        h.alloc_connections(count);
        for (i, e) in connections.into_iter().enumerate() {
            let Some((e, kind)) = e else { continue };
            if kind != CONNECTION_STRUCT {
                continue;
            }
            let (found, destination) = h.dword(e, "Destination");
            all_found &= found;
            h.write_connection(i as u32, destination);
        }
    }
    h.close();
    u32::from(all_found)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lists of (struct id, fields) and the calls made.
    struct Pth {
        exists: bool,
        opens: bool,
        points: Option<Vec<Option<u32>>>,
        connections: Option<Vec<Option<u32>>>,
        missing: bool,
        calls: Vec<String>,
    }

    impl PathFile for Pth {
        type Element = (bool, usize);
        fn exists(&mut self) -> bool {
            self.calls.push("exists".into());
            self.exists
        }
        fn open(&mut self) -> bool {
            self.calls.push("open".into());
            self.opens
        }
        fn elements(&mut self, list: &str) -> Option<Vec<Option<((bool, usize), u32)>>> {
            self.calls.push(format!("list {list}"));
            let (l, points) = if list == "Path_Points" { (&self.points, true) } else { (&self.connections, false) };
            l.as_ref().map(|l| l.iter().enumerate().map(|(i, k)| k.map(|k| ((points, i), k))).collect())
        }
        fn float(&mut self, e: (bool, usize), label: &str) -> (bool, u32) {
            self.calls.push(format!("float {} {label}", e.1));
            (!self.missing, e.1 as u32)
        }
        fn dword(&mut self, e: (bool, usize), label: &str) -> (bool, u32) {
            self.calls.push(format!("dword {} {label}", e.1));
            (!self.missing, 10 + e.1 as u32)
        }
        fn close(&mut self) {
            self.calls.push("close".into());
        }
        fn set_point_count(&mut self, n: u32) {
            self.calls.push(format!("point count {n}"));
        }
        fn alloc_points(&mut self, n: u32) {
            self.calls.push(format!("alloc points {n}"));
        }
        fn write_point(&mut self, i: u32, p: [u32; 4]) {
            self.calls.push(format!("point {i} {p:?}"));
        }
        fn set_connection_count(&mut self, n: u32) {
            self.calls.push(format!("connection count {n}"));
        }
        fn alloc_connections(&mut self, n: u32) {
            self.calls.push(format!("alloc connections {n}"));
        }
        fn write_connection(&mut self, i: u32, d: u32) {
            self.calls.push(format!("connection {i} {d}"));
        }
    }

    fn pth(points: Option<Vec<Option<u32>>>, connections: Option<Vec<Option<u32>>>) -> Pth {
        Pth { exists: true, opens: true, points, connections, missing: false, calls: Vec::new() }
    }

    #[test]
    fn points_then_connections() {
        let mut p = pth(Some(vec![Some(2), Some(9), None, Some(2)]), Some(vec![Some(3), Some(2)]));
        assert_eq!(load_path_points(&mut p), 1);
        assert_eq!(
            p.calls,
            [
                "exists", "open", "list Path_Points", "point count 4", "alloc points 4",
                "float 0 X", "float 0 Y", "dword 0 Conections", "dword 0 First_Conection", "point 0 [0, 0, 10, 10]",
                "float 3 X", "float 3 Y", "dword 3 Conections", "dword 3 First_Conection", "point 3 [3, 3, 13, 13]",
                "list Path_Conections", "connection count 2", "alloc connections 2", "dword 0 Destination", "connection 0 10", "close"
            ]
        );
    }

    #[test]
    fn no_points_ends_the_load_and_a_missing_file_does_nothing() {
        let mut p = pth(Some(vec![]), Some(vec![Some(3)]));
        assert_eq!(load_path_points(&mut p), 0, ": xor eax, eax");
        assert_eq!(p.calls, ["exists", "open", "list Path_Points", "point count 0", "close"]);
        let mut p = pth(None, Some(vec![]));
        load_path_points(&mut p);
        assert_eq!(p.calls, ["exists", "open", "list Path_Points", "list Path_Conections", "connection count 0", "alloc connections 0", "close"]);
        let mut p = pth(None, None);
        p.exists = false;
        assert_eq!(load_path_points(&mut p), 1);
        assert_eq!(p.calls, ["exists"]);
        let mut p = pth(None, None);
        p.opens = false;
        assert_eq!(load_path_points(&mut p), 0, ": xor eax, eax");
        assert_eq!(p.calls, ["exists", "open"]);
    }

    #[test]
    fn the_answer_is_every_found_flag() {
        let mut p = pth(Some(vec![Some(2)]), None);
        p.missing = true;
        assert_eq!(load_path_points(&mut p), 0);
    }
}
