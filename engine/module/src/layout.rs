/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;

/// What a constructor leaves at an offset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// A value of `width` bytes (1, 2 or 4; a float as its bits).
    Value { width: u8, value: u32 },
    /// A dispatch table pointer.
    Vtable(u32),
    /// CExoString::CExoString: { text 0, length 0 } (8 bytes).
    EmptyString,
    /// CResRef::CResRef: 16 zero bytes.
    EmptyResRef,
    EmptyArray,
    /// CExoLinkedList's constructor: a pointer to a new CExoLinkedListInternal { head 0, tail
    /// 0, count 0 }.
    EmptyLinkedList,
    /// CExoLocString::CExoLocString: a pointer to a new CExoLocStringInternal and the
    /// string reference 0xffffffff (8 bytes).
    EmptyLocString,
    /// A pointer to a block the constructor allocates (operator new); what the block holds
    /// isn't stated (a fresh block holds the heap's leftovers).
    Allocated,
    /// `n` zero bytes.
    Zeroes(usize),
}

/// A part at an offset of the object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub offset: usize,
    pub part: Part,
}

pub const fn value(offset: usize, width: u8, value: u32) -> Slot {
    Slot { offset, part: Part::Value { width, value } }
}

pub const fn dword(offset: usize, v: u32) -> Slot {
    value(offset, 4, v)
}

pub const fn byte(offset: usize, v: u32) -> Slot {
    value(offset, 1, v)
}

pub const fn part(offset: usize, part: Part) -> Slot {
    Slot { offset, part }
}

impl Part {
    /// The bytes the part covers.
    pub fn size(self) -> usize {
        match self {
            Part::Value { width, .. } => width as usize,
            Part::Vtable(_) | Part::EmptyLinkedList | Part::Allocated => 4,
            Part::EmptyString | Part::EmptyLocString => 8,
            Part::EmptyResRef => 16,
            Part::EmptyArray => 12,
            Part::Zeroes(n) => n,
        }
    }
}

/// Reads an object's memory for `check`: None where it can't be read.
pub trait Memory {
    fn read(&self, at: usize, n: usize) -> Option<Vec<u8>>;
}

/// The slots of `layout` the object at `base` doesn't hold as stated, each as "+off: what's
/// wrong" (later slots win where two state the same bytes, as the constructor's later write
/// does).
pub fn check(memory: &dyn Memory, base: usize, layout: &[Slot]) -> Vec<String> {
    let mut out = Vec::new();
    for (i, slot) in layout.iter().enumerate() {
        // A later slot at the same offset replaces this one.
        if layout[i + 1..].iter().any(|s| s.offset == slot.offset) {
            continue;
        }
        if let Some(problem) = check_slot(memory, base, *slot) {
            out.push(format!("+{:#x}: {problem}", slot.offset));
        }
    }
    out
}

fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

fn check_slot(memory: &dyn Memory, base: usize, slot: Slot) -> Option<String> {
    let at = base + slot.offset;
    let Some(b) = memory.read(at, slot.part.size()) else { return Some("not readable".into()) };
    let pointer_to = |p: u32, n: usize| if p == 0 { None } else { memory.read(p as usize, n) };
    match slot.part {
        Part::Value { width, value } => {
            let got = match width {
                1 => b[0] as u32,
                2 => u16::from_le_bytes([b[0], b[1]]) as u32,
                _ => u32_at(&b, 0),
            };
            (got != value).then(|| format!("{got:#x}, constructed {value:#x}"))
        }
        Part::Vtable(v) => (u32_at(&b, 0) != v).then(|| format!("vtable {:#x}, constructed {v:#x}", u32_at(&b, 0))),
        Part::EmptyString => (u32_at(&b, 4) != 0).then(|| format!("a string of {} characters, constructed empty", u32_at(&b, 4))),
        Part::EmptyResRef => b.iter().any(|&c| c != 0).then(|| format!("resref {:?}, constructed empty", String::from_utf8_lossy(&b).trim_end_matches('\0'))),
        Part::EmptyArray => (u32_at(&b, 4) != 0 || u32_at(&b, 8) != 0).then(|| format!("array of {} (capacity {}), constructed empty", u32_at(&b, 4), u32_at(&b, 8))),
        Part::EmptyLinkedList => match pointer_to(u32_at(&b, 0), 12) {
            None => Some(format!("list {:#x} not readable", u32_at(&b, 0))),
            Some(l) => (u32_at(&l, 8) != 0).then(|| format!("list of {}, constructed empty", u32_at(&l, 8))),
        },
        Part::EmptyLocString => {
            if u32_at(&b, 0) == 0 || pointer_to(u32_at(&b, 0), 4).is_none() {
                Some(format!("loc string internal {:#x} not readable", u32_at(&b, 0)))
            } else {
                (u32_at(&b, 4) != u32::MAX).then(|| format!("loc string strref {:#x}, constructed 0xffffffff", u32_at(&b, 4)))
            }
        }
        Part::Allocated => (u32_at(&b, 0) == 0).then(|| "null, constructed allocated".to_string()),
        Part::Zeroes(_) => b.iter().position(|&c| c != 0).map(|i| format!("byte {i} is {:#x}, constructed 0", b[i])),
    }
}

/// A plain memory image for tests: `base` the address of `bytes[0]`; pointers into it resolve.
pub struct Image {
    pub base: usize,
    pub bytes: Vec<u8>,
}

impl Image {
    /// An object image of `size` bytes holding what `layout` states, with the pointers it
    /// states pointing at zeroed blocks past the object and `fill` everywhere the layout doesn't
    /// reach (a dirty heap block).
    pub fn constructed(size: usize, layout: &[Slot], fill: u8) -> Image {
        let base = 0x1000_0000;
        let mut bytes = vec![fill; size];
        let put = |bytes: &mut Vec<u8>, at: usize, data: &[u8]| bytes[at..at + data.len()].copy_from_slice(data);
        for slot in layout {
            let at = slot.offset;
            match slot.part {
                Part::Value { width, value } => put(&mut bytes, at, &value.to_le_bytes()[..width as usize]),
                Part::Vtable(v) => put(&mut bytes, at, &v.to_le_bytes()),
                Part::EmptyString | Part::EmptyResRef | Part::EmptyArray | Part::Zeroes(_) => put(&mut bytes, at, &vec![0; slot.part.size()]),
                Part::EmptyLinkedList | Part::EmptyLocString | Part::Allocated => {
                    let block = bytes.len();
                    bytes.extend_from_slice(&[0; 16]);
                    put(&mut bytes, at, &((base + block) as u32).to_le_bytes());
                    if slot.part == Part::EmptyLocString {
                        put(&mut bytes, at + 4, &u32::MAX.to_le_bytes());
                    }
                }
            }
        }
        Image { base, bytes }
    }
}

impl Memory for Image {
    fn read(&self, at: usize, n: usize) -> Option<Vec<u8>> {
        let i = at.checked_sub(self.base)?;
        self.bytes.get(i..i + n).map(<[u8]>::to_vec)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_reads_each_part_and_names_what_differs() {
        let layout = [
            dword(0, 5),
            byte(4, 1),
            part(8, Part::EmptyString),
            part(0x10, Part::EmptyResRef),
            part(0x20, Part::EmptyArray),
            part(0x2c, Part::EmptyLinkedList),
            part(0x30, Part::EmptyLocString),
            part(0x38, Part::Allocated),
            part(0x3c, Part::Zeroes(4)),
            dword(0, 6),
        ];
        let mut image = Image::constructed(0x40, &layout, 0xcd);
        assert!(check(&image, image.base, &layout).is_empty());
        image.bytes[4] = 2;
        image.bytes[0x24] = 3;
        let d = check(&image, image.base, &layout);
        assert_eq!(d.len(), 2, "{d:?}");
        assert!(d[0].contains(": 0x2"), "{d:?}");
        assert!(d[1].contains(": array of 3"), "{d:?}");
    }
}
