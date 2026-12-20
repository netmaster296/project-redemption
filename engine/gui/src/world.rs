//! The world the GUI functions act on: the game's memory, the game's other functions (the
//! renderer, resources, strings, the talk table), and its GFF readers.
//!
//! Every function in `funcs` is written against `World`, mirroring the game's code offset for
//! offset, so the same Rust runs:
//! - inside the game (legacy-hook's gui.rs), on the game's own memory (replace mode), or on an
//! `Overlay` of it that keeps every write to itself (in verification: the game then runs its own
//! function and the two outcomes are compared)

use std::fmt;

pub type Res<T> = Result<T, Stop>;

/// Why a Rust function didn't finish (the game then answers).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    /// A twin world met a game function it can't run (no Rust model, and not a pure one it may
    /// call): in verification leaves the whole call to the game.
    Unmodelled(u32),
    /// Memory the world can't read or write (the game would fault there).
    Fault(u32),
    /// The Rust side declines for another reason.
    Declined(&'static str),
}

impl fmt::Display for Stop {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Stop::Unmodelled(at) => write!(f, "unmodelled call to {at:#010x}"),
            Stop::Fault(at) => write!(f, "fault at {at:#010x}"),
            Stop::Declined(why) => f.write_str(why),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Conv {
    This,
    Cdecl,
}

/// A CResList: the index of the struct holding the list field, and the field's label.
pub type GffList = [u8; 20];

/// GFF field types the GUI reads (CResGFF::ReadFieldX checks the stored type exactly).
pub const BYTE: u32 = 0;
pub const DWORD: u32 = 4;
pub const INT: u32 = 5;
pub const FLOAT: u32 = 8;

pub trait World {
    fn read(&mut self, at: u32, out: &mut [u8]) -> Res<()>;
    fn write(&mut self, at: u32, data: &[u8]) -> Res<()>;
    /// Calls the game's function at `f`. A world decides what
    /// runs: the game's code, or Rust's model of it.
    fn call(&mut self, f: u32, conv: Conv, this: u32, args: &[u32]) -> Res<u32>;

    /// CResGFF::GetTopLevelStruct on the CResGFF at `gff`.
    fn gff_top(&mut self, gff: u32) -> Res<Option<u32>>;
    /// GetStructFromStruct.
    fn gff_struct(&mut self, gff: u32, s: u32, label: &[u8]) -> Res<Option<u32>>;
    /// GetList (None leaves the caller's CResList as it was).
    fn gff_list(&mut self, gff: u32, s: u32, label: &[u8]) -> Res<Option<GffList>>;
    fn gff_list_count(&mut self, gff: u32, list: &GffList) -> Res<u32>;
    fn gff_list_element(&mut self, gff: u32, list: &GffList, index: u32) -> Res<Option<u32>>;
    /// ReadFieldBYTE / DWORD / INT / FLOAT (`kind`): the stored 4 bytes (masked to the type's
    /// width), None when the field is absent or of another type.
    fn gff_scalar(&mut self, gff: u32, s: u32, label: &[u8], kind: u32) -> Res<Option<u32>>;
    /// ReadFieldCResRef: the stored name, as CResRef's (char*, len) constructor copies it.
    fn gff_resref(&mut self, gff: u32, s: u32, label: &[u8]) -> Res<Option<[u8; 16]>>;
    /// ReadFieldCExoString: the text up to its NUL.
    fn gff_string(&mut self, gff: u32, s: u32, label: &[u8]) -> Res<Option<Vec<u8>>>;
    fn gff_vector(&mut self, gff: u32, s: u32, label: &[u8]) -> Res<Option<[u32; 3]>>;

    /// `CExoString::operator=(char const *)` on the CExoString at `at` (None: a null char*).
    fn exo_set(&mut self, at: u32, text: Option<&[u8]>) -> Res<()>;
    /// The text of the CExoString at `at`, up to its NUL ("" for a null buffer).
    fn exo_get(&mut self, at: u32) -> Res<Vec<u8>> {
        let mut word = [0u8; 4];
        self.read(at, &mut word)?;
        let text = u32::from_le_bytes(word);
        if text == 0 {
            return Ok(Vec::new());
        }
        // Byte by byte: a string can end right before memory that can't be read.
        let mut out = Vec::new();
        loop {
            let mut b = [0u8; 1];
            self.read(text.wrapping_add(out.len() as u32), &mut b)?;
            if b[0] == 0 {
                return Ok(out);
            }
            out.push(b[0]);
            if out.len() > 1 << 20 {
                return Err(Stop::Declined("runaway string"));
            }
        }
    }
    /// `CExoString::CExoString(char const *)` into uninitialized memory at `at`.
    fn exo_init(&mut self, at: u32, text: &[u8]) -> Res<()>;
    /// `CExoString::~CExoString` at `at`.
    fn exo_drop(&mut self, at: u32) -> Res<()>;
    /// CTlkTable::Fetch's text for a strref.
    fn tlk(&mut self, strref: u32) -> Res<Vec<u8>>;
    /// The game's operator new.
    fn alloc(&mut self, size: u32) -> Res<u32>;
    /// Zeroed memory for Rust's own temporaries passed by pointer (out-parameters, CResStructs,
    /// CExoStrings), alive until the world is dropped. A twin keeps it out of its comparison.
    fn scratch(&mut self, size: u32) -> Res<u32>;
    /// `size` bytes at `at` are about to be given back to the heap (a model that knows the
    /// block's size says so before its operator delete): a twin forgets what it wrote there,
    /// as the game's memory there becomes whatever the heap puts in it next.
    fn freed(&mut self, _at: u32, _size: u32) {}
}

/// Typed access on top of `World::read` / `write`.
pub trait Mem: World {
    fn r8(&mut self, at: u32) -> Res<u8> {
        let mut b = [0u8; 1];
        self.read(at, &mut b)?;
        Ok(b[0])
    }
    fn r16(&mut self, at: u32) -> Res<u16> {
        let mut b = [0u8; 2];
        self.read(at, &mut b)?;
        Ok(u16::from_le_bytes(b))
    }
    fn ri16(&mut self, at: u32) -> Res<i16> {
        Ok(self.r16(at)? as i16)
    }
    fn r32(&mut self, at: u32) -> Res<u32> {
        let mut b = [0u8; 4];
        self.read(at, &mut b)?;
        Ok(u32::from_le_bytes(b))
    }
    fn ri32(&mut self, at: u32) -> Res<i32> {
        Ok(self.r32(at)? as i32)
    }
    fn rf32(&mut self, at: u32) -> Res<f32> {
        Ok(f32::from_bits(self.r32(at)?))
    }
    fn rbytes<const N: usize>(&mut self, at: u32) -> Res<[u8; N]> {
        let mut b = [0u8; N];
        self.read(at, &mut b)?;
        Ok(b)
    }
    fn w8(&mut self, at: u32, v: u8) -> Res<()> {
        self.write(at, &[v])
    }
    fn w16(&mut self, at: u32, v: u16) -> Res<()> {
        self.write(at, &v.to_le_bytes())
    }
    fn w32(&mut self, at: u32, v: u32) -> Res<()> {
        self.write(at, &v.to_le_bytes())
    }
    fn wi32(&mut self, at: u32, v: i32) -> Res<()> {
        self.w32(at, v as u32)
    }
    fn wf32(&mut self, at: u32, v: f32) -> Res<()> {
        self.w32(at, v.to_bits())
    }
    /// The `i`th pointer of a CExoArrayList<T*> at `list` (its data pointer read each time, as
    /// the game does).
    fn elem(&mut self, list: u32, i: i32) -> Res<u32> {
        let data = self.r32(list)?;
        self.r32(data.wrapping_add((i as u32).wrapping_mul(4)))
    }
    /// A CSWGuiExtent (left, top, width, height).
    fn rext(&mut self, at: u32) -> Res<crate::rect::Extent> {
        Ok(crate::rect::Extent::new(self.ri32(at)?, self.ri32(at + 4)?, self.ri32(at + 8)?, self.ri32(at + 12)?))
    }
    fn wext(&mut self, at: u32, e: crate::rect::Extent) -> Res<()> {
        let mut b = [0u8; 16];
        for (i, v) in e.words().iter().enumerate() {
            b[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        self.write(at, &b)
    }
    /// Read-modify-write of a 32-bit flags word: `(old & !mask) | (value & mask)`.
    fn wbits(&mut self, at: u32, mask: u32, value: u32) -> Res<()> {
        let old = self.r32(at)?;
        self.w32(at, (old & !mask) | (value & mask))
    }
    /// on `this`'s dispatch table slot (a byte offset).
    fn vcall(&mut self, this: u32, slot: u32, args: &[u32]) -> Res<u32> {
        if this == 0 {
            return Err(Stop::Fault(slot));
        }
        let vtable = self.r32(this)?;
        let f = self.r32(vtable.wrapping_add(slot))?;
        self.call(f, Conv::This, this, args)
    }
    /// A direct.
    fn tcall(&mut self, f: u32, this: u32, args: &[u32]) -> Res<u32> {
        self.call(f, Conv::This, this, args)
    }
    /// A direct call.
    fn ccall(&mut self, f: u32, args: &[u32]) -> Res<u32> {
        self.call(f, Conv::Cdecl, 0, args)
    }
}

impl<W: World + ?Sized> Mem for W {}

/// A label as the game passes one to the GFF readers.
pub fn label(text: &str) -> &[u8] {
    text.as_bytes()
}
