use crate::exo_resman::Table;
use crate::keytable::CRC_TABLE;

/// "2DA " and the two versions, as the dwords the engine compares.
pub const MAGIC: u32 = 0x2041_4432;
pub const BINARY: u32 = 0x622e_3256;
pub const TEXT: u32 = 0x302e_3256;

/// CRes2DA's fields after the CRes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Res2da {
    pub parsed: u32,
    pub body_size: u32,
    pub body: u32,
    pub data: u32,
    pub binary: u32,
}

impl Res2da {
    pub fn on_resource_freed(&mut self) -> u32 {
        *self = Res2da::default();
        1
    }

    pub fn on_resource_serviced(&mut self, data: u32, size: u32, header: [u32; 2]) -> u32 {
        if data == 0 {
            return 0;
        }
        if self.parsed != 0 {
            return 1;
        }
        self.body_size = size.wrapping_sub(8);
        self.data = data;
        if header[0] != MAGIC {
            self.on_resource_freed();
            return 0;
        }
        if header[1] == BINARY {
            self.binary = 1;
        } else if header[1] != TEXT {
            self.on_resource_freed();
            return 0;
        }
        self.body = data.wrapping_add(8);
        self.parsed = 1;
        1
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewKeyTable {
    pub head: [u32; 8],
    pub tail: [u32; 2],
    /// The global table it fills.
    pub crc: &'static [u32; 256],
}

pub fn new_key_table() -> NewKeyTable {
    NewKeyTable { head: [0, 0, 0, 0, 0, 0, u32::MAX, 0], tail: [0, 0], crc: &CRC_TABLE }
}

/// The model's view of a table as the constructor leaves it (exo_resman.rs's `Table`).
pub fn constructed_table(handle: usize) -> Table {
    Table { handle, skip: 0, class: 0, slots_at: 0, slots: Vec::new(), kind: 0, name: Vec::new(), id: 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serviced_parses_the_two_versions_and_frees_the_rest() {
        let mut s = Res2da::default();
        assert_eq!(s.on_resource_serviced(0, 100, [MAGIC, TEXT]), 0);
        assert_eq!(s, Res2da::default(), "no data: nothing written");
        assert_eq!(s.on_resource_serviced(0x1000, 100, [MAGIC, TEXT]), 1);
        assert_eq!(s, Res2da { parsed: 1, body_size: 92, body: 0x1008, data: 0x1000, binary: 0 });
        assert_eq!(s.on_resource_serviced(0x2000, 5, [0, 0]), 1, "parsed already: kept");
        let mut s = Res2da::default();
        assert_eq!(s.on_resource_serviced(0x1000, 4, [MAGIC, BINARY]), 1);
        assert_eq!((s.binary, s.body_size), (1, u32::MAX - 3));
        for header in [[MAGIC, 0x312e_3256], [0x2041_4433, TEXT]] {
            let mut s = Res2da { binary: 7, ..Res2da::default() };
            assert_eq!(s.on_resource_serviced(0x1000, 50, header), 0);
            assert_eq!(s, Res2da::default(), "freed: everything zeroed");
        }
        let mut s = Res2da { parsed: 1, body_size: 2, body: 3, data: 4, binary: 5 };
        assert_eq!(s.on_resource_freed(), 1);
        assert_eq!(s, Res2da::default());
    }

    #[test]
    fn a_new_key_table_starts_empty_with_the_crc_table() {
        let t = new_key_table();
        assert_eq!(t.head[6], u32::MAX);
        assert_eq!(t.crc[1], 0x7707_3096);
        assert_eq!(t.crc[255], 0x2d02_ef8d);
        assert_eq!(constructed_table(0x40).handle, 0x40);
    }
}
