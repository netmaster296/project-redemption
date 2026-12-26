//! NCS: compiled NWScript. "NCS V1.0", then a T instruction (0x42) holding the file size
//! then code from offset 13. Each instruction is an opcode byte, a qualifier byte (usually the
//! operand types), and big-endian operands.

use std::collections::HashMap;
use std::fmt;

pub const CODE_START: usize = 13;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[repr(u8)]
pub enum Op {
    CpDownSp = 0x01,
    RsAdd = 0x02,
    CpTopSp = 0x03,
    Const = 0x04,
    Action = 0x05,
    LogAnd = 0x06,
    LogOr = 0x07,
    IncOr = 0x08,
    ExcOr = 0x09,
    BoolAnd = 0x0a,
    Equal = 0x0b,
    NEqual = 0x0c,
    Geq = 0x0d,
    Gt = 0x0e,
    Lt = 0x0f,
    Leq = 0x10,
    ShLeft = 0x11,
    ShRight = 0x12,
    UShRight = 0x13,
    Add = 0x14,
    Sub = 0x15,
    Mul = 0x16,
    Div = 0x17,
    Mod = 0x18,
    Neg = 0x19,
    Comp = 0x1a,
    MovSp = 0x1b,
    StoreStateAll = 0x1c,
    Jmp = 0x1d,
    Jsr = 0x1e,
    Jz = 0x1f,
    Retn = 0x20,
    Destruct = 0x21,
    NotI = 0x22,
    DecISp = 0x23,
    IncISp = 0x24,
    Jnz = 0x25,
    CpDownBp = 0x26,
    CpTopBp = 0x27,
    DecIBp = 0x28,
    IncIBp = 0x29,
    SaveBp = 0x2a,
    RestoreBp = 0x2b,
    StoreState = 0x2c,
    Nop = 0x2d,
}

impl Op {
    pub fn from_byte(b: u8) -> Option<Op> {
        if (0x01..=0x2d).contains(&b) {
            // SAFETY: Op is repr(u8) with every value in 0x01..=0x2d defined.
            Some(unsafe { std::mem::transmute::<u8, Op>(b) })
        } else {
            None
        }
    }

    pub fn mnemonic(self) -> &'static str {
        match self {
            Op::CpDownSp => "CPDOWNSP",
            Op::RsAdd => "RSADD",
            Op::CpTopSp => "CPTOPSP",
            Op::Const => "CONST",
            Op::Action => "ACTION",
            Op::LogAnd => "LOGAND",
            Op::LogOr => "LOGOR",
            Op::IncOr => "INCOR",
            Op::ExcOr => "EXCOR",
            Op::BoolAnd => "BOOLAND",
            Op::Equal => "EQUAL",
            Op::NEqual => "NEQUAL",
            Op::Geq => "GEQ",
            Op::Gt => "GT",
            Op::Lt => "LT",
            Op::Leq => "LEQ",
            Op::ShLeft => "SHLEFT",
            Op::ShRight => "SHRIGHT",
            Op::UShRight => "USHRIGHT",
            Op::Add => "ADD",
            Op::Sub => "SUB",
            Op::Mul => "MUL",
            Op::Div => "DIV",
            Op::Mod => "MOD",
            Op::Neg => "NEG",
            Op::Comp => "COMP",
            Op::MovSp => "MOVSP",
            Op::StoreStateAll => "STORESTATEALL",
            Op::Jmp => "JMP",
            Op::Jsr => "JSR",
            Op::Jz => "JZ",
            Op::Retn => "RETN",
            Op::Destruct => "DESTRUCT",
            Op::NotI => "NOT",
            Op::DecISp => "DECISP",
            Op::IncISp => "INCISP",
            Op::Jnz => "JNZ",
            Op::CpDownBp => "CPDOWNBP",
            Op::CpTopBp => "CPTOPBP",
            Op::DecIBp => "DECIBP",
            Op::IncIBp => "INCIBP",
            Op::SaveBp => "SAVEBP",
            Op::RestoreBp => "RESTOREBP",
            Op::StoreState => "STORESTATE",
            Op::Nop => "NOP",
        }
    }
}

/// Qualifier values: single operand types, then operand pairs for binary operators.
pub mod qualifier {
    pub const INT: u8 = 0x03;
    pub const FLOAT: u8 = 0x04;
    pub const STRING: u8 = 0x05;
    pub const OBJECT: u8 = 0x06;
    /// Engine structure n is ENGINE_0 + n (KOTOR II uses 0..=3; the VM allows up to 9).
    pub const ENGINE_0: u8 = 0x10;
    pub const INT_INT: u8 = 0x20;
    pub const FLOAT_FLOAT: u8 = 0x21;
    pub const OBJECT_OBJECT: u8 = 0x22;
    pub const STRING_STRING: u8 = 0x23;
    /// Struct comparison; followed by a u16 byte size.
    pub const STRUCT_STRUCT: u8 = 0x24;
    pub const INT_FLOAT: u8 = 0x25;
    pub const FLOAT_INT: u8 = 0x26;
    /// Engine structure pairs are ENGINE_PAIR_0 + n.
    pub const ENGINE_PAIR_0: u8 = 0x30;
    pub const VECTOR_VECTOR: u8 = 0x3a;
    pub const VECTOR_FLOAT: u8 = 0x3b;
    pub const FLOAT_VECTOR: u8 = 0x3c;
}

#[derive(Clone, Debug, PartialEq)]
pub enum Arg {
    None,
    Int(i32),
    Float(f32),
    Str(Vec<u8>),
    /// CPDOWNSP/CPTOPSP/CPDOWNBP/CPTOPBP: byte offset from SP or BP, and byte size.
    Copy { offset: i32, size: u16 },
    Action { routine: u16, argc: u8 },
    /// DESTRUCT: drop `size` bytes from the top except `keep_size` bytes at `keep_offset`.
    Destruct { size: i16, keep_offset: i16, keep_size: i16 },
    StoreState { bp_size: u32, sp_size: u32 },
    StructSize(u16),
}

#[derive(Clone, Debug)]
pub struct Instruction {
    pub offset: usize,
    pub op: Op,
    pub qualifier: u8,
    pub arg: Arg,
    pub len: usize,
}

impl Instruction {
    /// Absolute target of JMP/JSR/JZ/JNZ, or `None` if not a jump or if the target lies before
    /// `CODE_START` (preventing negative offsets like `-1` from colliding with `END`).
    pub fn jump_target(&self) -> Option<usize> {
        match (self.op, &self.arg) {
            (Op::Jmp | Op::Jsr | Op::Jz | Op::Jnz, Arg::Int(rel)) => {
                let target = self.offset as i64 + *rel as i64;
                (target >= CODE_START as i64).then_some(target as usize)
            }
            _ => None,
        }
    }
}

pub struct Ncs {
    pub instructions: Vec<Instruction>,
    index: HashMap<usize, usize>,
    pub len: usize,
}

impl Ncs {
    pub fn decode(data: &[u8]) -> Result<Ncs, String> {
        if data.get(..8) != Some(b"NCS V1.0") {
            return Err("not an NCS V1.0 file".into());
        }
        if data.get(8) != Some(&0x42) {
            return Err("missing T (0x42) size instruction".into());
        }
        let size = be_u32(data, 9)? as usize;
        if size != data.len() {
            return Err(format!("header says {size} bytes, file has {}", data.len()));
        }
        let mut instructions = Vec::new();
        let mut index = HashMap::new();
        let mut at = CODE_START;
        while at < data.len() {
            let instruction = decode_one(data, at)?;
            index.insert(at, instructions.len());
            at += instruction.len;
            instructions.push(instruction);
        }
        Ok(Ncs { instructions, index, len: data.len() })
    }

    /// The instruction starting at byte `offset`, if one does.
    pub fn at(&self, offset: usize) -> Option<&Instruction> {
        self.index.get(&offset).map(|&i| &self.instructions[i])
    }

    pub fn index_of(&self, offset: usize) -> Option<usize> {
        self.index.get(&offset).copied()
    }
}

fn decode_one(data: &[u8], at: usize) -> Result<Instruction, String> {
    let byte = *data.get(at).ok_or("truncated")?;
    let op = Op::from_byte(byte).ok_or_else(|| format!("{at:#x}: unknown opcode {byte:#04x}"))?;
    let qualifier = *data.get(at + 1).ok_or_else(|| format!("{at:#x}: truncated"))?;
    let o = at + 2;
    let (arg, operands) = match op {
        Op::CpDownSp | Op::CpTopSp | Op::CpDownBp | Op::CpTopBp => {
            (Arg::Copy { offset: be_u32(data, o)? as i32, size: be_u16(data, o + 4)? }, 6)
        }
        Op::Const => match qualifier {
            qualifier::INT | qualifier::OBJECT => (Arg::Int(be_u32(data, o)? as i32), 4),
            qualifier::FLOAT => (Arg::Float(f32::from_bits(be_u32(data, o)?)), 4),
            qualifier::STRING => {
                let len = be_u16(data, o)? as usize;
                let bytes = data.get(o + 2..o + 2 + len).ok_or_else(|| format!("{at:#x}: truncated string"))?;
                (Arg::Str(bytes.to_vec()), 2 + len)
            }
            q => return Err(format!("{at:#x}: CONST with qualifier {q:#04x}")),
        },
        Op::Action => (Arg::Action { routine: be_u16(data, o)?, argc: *data.get(o + 2).ok_or("truncated")? }, 3),
        Op::Equal | Op::NEqual if qualifier == qualifier::STRUCT_STRUCT => (Arg::StructSize(be_u16(data, o)?), 2),
        Op::MovSp | Op::Jmp | Op::Jsr | Op::Jz | Op::Jnz | Op::DecISp | Op::IncISp | Op::DecIBp | Op::IncIBp => {
            (Arg::Int(be_u32(data, o)? as i32), 4)
        }
        Op::Destruct => (
            Arg::Destruct {
                size: be_u16(data, o)? as i16,
                keep_offset: be_u16(data, o + 2)? as i16,
                keep_size: be_u16(data, o + 4)? as i16,
            },
            6,
        ),
        Op::StoreState => (Arg::StoreState { bp_size: be_u32(data, o)?, sp_size: be_u32(data, o + 4)? }, 8),
        _ => (Arg::None, 0),
    };
    Ok(Instruction { offset: at, op, qualifier, arg, len: 2 + operands })
}

fn be_u32(data: &[u8], at: usize) -> Result<u32, String> {
    let b = data.get(at..at + 4).ok_or_else(|| format!("{at:#x}: truncated operand"))?;
    Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

fn be_u16(data: &[u8], at: usize) -> Result<u16, String> {
    let b = data.get(at..at + 2).ok_or_else(|| format!("{at:#x}: truncated operand"))?;
    Ok(u16::from_be_bytes([b[0], b[1]]))
}

impl fmt::Display for Instruction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:08x}  {:<13} {:02x}", self.offset, self.op.mnemonic(), self.qualifier)?;
        match &self.arg {
            Arg::None => Ok(()),
            Arg::Int(v) => match self.jump_target() {
                Some(target) => write!(f, "  -> {target:08x}"),
                None => write!(f, "  {v}"),
            },
            Arg::Float(v) => write!(f, "  {v}"),
            Arg::Str(s) => write!(f, "  {:?}", String::from_utf8_lossy(s)),
            Arg::Copy { offset, size } => write!(f, "  {offset}, {size}"),
            Arg::Action { routine, argc } => write!(f, "  routine {routine}, {argc} args"),
            Arg::Destruct { size, keep_offset, keep_size } => write!(f, "  {size}, keep {keep_size} at {keep_offset}"),
            Arg::StoreState { bp_size, sp_size } => write!(f, "  bp {bp_size}, sp {sp_size}"),
            Arg::StructSize(size) => write!(f, "  struct {size}"),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Assembles instructions given as raw bytes into an NCS file.
    pub fn assemble(code: &[&[u8]]) -> Vec<u8> {
        let body: Vec<u8> = code.concat();
        let mut out = b"NCS V1.0\x42".to_vec();
        out.extend(((CODE_START + body.len()) as u32).to_be_bytes());
        out.extend(body);
        out
    }

    #[test]
    fn decodes_each_operand_layout() {
        let file = assemble(&[
            &[0x04, 0x03, 0, 0, 0, 7],                  // CONST int 7
            &[0x04, 0x05, 0, 2, b'h', b'i'],            // CONST string "hi"
            &[0x05, 0x00, 0, 5, 1],                     // ACTION routine 5, 1 arg
            &[0x0b, 0x24, 0, 12],                       // EQUAL struct 12
            &[0x01, 0x01, 0xff, 0xff, 0xff, 0xf8, 0, 4], // CPDOWNSP -8, 4
            &[0x1d, 0x00, 0, 0, 0, 6],                  // JMP +6
            &[0x2c, 0x10, 0, 0, 0, 8, 0, 0, 0, 4],      // STORESTATE bp 8 sp 4
            &[0x20, 0x00],                              // RETN
        ]);
        let ncs = Ncs::decode(&file).unwrap();
        let ops: Vec<Op> = ncs.instructions.iter().map(|i| i.op).collect();
        assert_eq!(ops, [Op::Const, Op::Const, Op::Action, Op::Equal, Op::CpDownSp, Op::Jmp, Op::StoreState, Op::Retn]);
        assert_eq!(ncs.instructions[1].arg, Arg::Str(b"hi".to_vec()));
        assert_eq!(ncs.instructions[3].arg, Arg::StructSize(12));
        assert_eq!(ncs.instructions[4].arg, Arg::Copy { offset: -8, size: 4 });
        let jmp = &ncs.instructions[5];
        assert_eq!(jmp.jump_target(), Some(jmp.offset + 6));
        assert!(ncs.at(jmp.offset + 6).is_some());
    }

    #[test]
    fn rejects_bad_files() {
        assert!(Ncs::decode(b"NCS V1.0\x42\0\0\0\x0f\x99\x00").is_err()); // unknown opcode
        let mut file = assemble(&[&[0x20, 0x00]]);
        file.push(0); // size no longer matches the header
        assert!(Ncs::decode(&file).is_err());
    }
}
