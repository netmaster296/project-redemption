//! What a KOTOR I compiled script needs in KOTOR II: the constants it hands the engine, found
//! by walking back from each call to the instructions that pushed its arguments.
//!
//! KOTOR II runs KOTOR I's routines 0..767 the same way, so the bytecode
//! stays as it is. What can differ is what its constants mean there: a strref is another
//! string in KOTOR II's talk table, a template or script name may only exist in KOTOR I, a
//! global must be in KOTOR II's globalcat.2da, and party and planet numbers name other
//! characters and worlds.

use std::collections::HashSet;

use tsl_nwscript::Type;
use tsl_nwscript::ncs::{Arg, Instruction, Ncs, Op, qualifier};
use tsl_nwscript::nss::{Definitions, Function};

/// A constant argument of an engine call.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Int(i32),
    Str(String),
}

/// One argument of one call whose value is a constant pushed right before it.
#[derive(Clone, Debug)]
pub struct ConstArg {
    pub routine: u16,
    /// The parameter's index and name in KOTOR I's nwscript.nss.
    pub param: usize,
    pub name: String,
    pub value: Value,
    /// Byte offset of the CONST instruction's operand (int constants are patched there).
    pub operand: usize,
}

/// The stack bytes an instruction pops and pushes, or None at control flow (the walk stops).
fn effect(ins: &Instruction, defs: &Definitions) -> Option<(usize, usize)> {
    let pair = |q: u8| match q {
        qualifier::VECTOR_VECTOR => (24, 12),
        qualifier::VECTOR_FLOAT | qualifier::FLOAT_VECTOR => (16, 12),
        _ => (8, 4),
    };
    Some(match ins.op {
        Op::CpDownSp | Op::CpDownBp => (0, 0),
        Op::RsAdd | Op::Const => (0, 4),
        Op::CpTopSp | Op::CpTopBp => match ins.arg {
            Arg::Copy { size, .. } => (0, size as usize),
            _ => return None,
        },
        Op::Action => {
            let Arg::Action { routine, argc } = ins.arg else { return None };
            let f = defs.functions.get(routine as usize)?;
            let pops: usize = f.params.iter().take(argc as usize).map(|p| p.ty.slots() * 4).sum();
            (pops, f.returns.slots() * 4)
        }
        Op::Equal | Op::NEqual => match ins.arg {
            Arg::StructSize(size) => (2 * size as usize, 4),
            _ => (8, 4),
        },
        Op::LogAnd
        | Op::LogOr
        | Op::IncOr
        | Op::ExcOr
        | Op::BoolAnd
        | Op::Geq
        | Op::Gt
        | Op::Lt
        | Op::Leq
        | Op::ShLeft
        | Op::ShRight
        | Op::UShRight
        | Op::Mod => (8, 4),
        Op::Add | Op::Sub | Op::Mul | Op::Div => pair(ins.qualifier),
        Op::Neg | Op::Comp | Op::NotI => (4, 4),
        Op::MovSp => match ins.arg {
            Arg::Int(n) if n <= 0 => (n.unsigned_abs() as usize, 0),
            _ => return None,
        },
        Op::Destruct => match ins.arg {
            Arg::Destruct { size, keep_size, .. } => (size.max(0) as usize, keep_size.max(0) as usize),
            _ => return None,
        },
        Op::DecISp | Op::IncISp | Op::DecIBp | Op::IncIBp | Op::SaveBp | Op::RestoreBp | Op::Nop => (0, 0),
        Op::StoreState | Op::StoreStateAll | Op::Jmp | Op::Jsr | Op::Jz | Op::Jnz | Op::Retn => return None,
    })
}

/// The instruction that pushed the 4-byte slot `depth` bytes below the top of the stack just
/// before instruction `at`, walking back through straight-line code.
fn producer(ncs: &Ncs, targets: &HashSet<usize>, defs: &Definitions, at: usize, mut depth: usize) -> Option<usize> {
    let mut i = at;
    while i > 0 {
        // Code can arrive at `i` from elsewhere: what was pushed before it isn't known.
        if targets.contains(&ncs.instructions[i].offset) {
            return None;
        }
        i -= 1;
        let (pops, pushes) = effect(&ncs.instructions[i], defs)?;
        if depth < pushes {
            return Some(i);
        }
        depth = depth - pushes + pops;
    }
    None
}

/// Every engine call's arguments that are constants pushed right before it, read with
/// KOTOR I's nwscript.nss (the routine numbers the script was compiled against).
pub fn const_args(ncs: &Ncs, defs: &Definitions) -> Vec<ConstArg> {
    let targets: HashSet<usize> = ncs.instructions.iter().filter_map(Instruction::jump_target).collect();
    let mut out = Vec::new();
    for (i, ins) in ncs.instructions.iter().enumerate() {
        let Arg::Action { routine, argc } = ins.arg else { continue };
        let Some(f) = defs.functions.get(routine as usize) else { continue };
        // Arguments are pushed last first, so the first is on top.
        let mut depth = 0;
        for (p, param) in f.params.iter().take(argc as usize).enumerate() {
            let size = param.ty.slots() * 4;
            if size == 4
                && let Some(j) = producer(ncs, &targets, defs, i, depth)
            {
                let c = &ncs.instructions[j];
                let value = match (&c.op, &c.arg) {
                    (Op::Const, Arg::Int(v)) if c.qualifier == qualifier::INT => Some(Value::Int(*v)),
                    (Op::Const, Arg::Str(s)) => Some(Value::Str(String::from_utf8_lossy(s).into_owned())),
                    _ => None,
                };
                if let Some(value) = value {
                    out.push(ConstArg { routine, param: p, name: param.name.clone(), value, operand: c.offset + 2 });
                }
            }
            depth += size;
        }
    }
    out
}

/// What a parameter holds, from its name and type in nwscript.nss.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Meaning {
    /// A talk-table string number.
    StrRef,
    /// A resource name: a template, script, dialog or sound.
    Resource,
    /// A global variable's name (the first parameter of Get/SetGlobal*).
    Global,
    /// A party member number (NPC_*), which names another character in KOTOR II.
    Npc,
    /// A planet number (PLANET_*), renumbered in KOTOR II.
    Planet,
    /// A journal quest's tag (global.jrl's categories).
    Journal,
    Other,
}

pub fn meaning(f: &Function, param: usize) -> Meaning {
    let Some(p) = f.params.get(param) else { return Meaning::Other };
    let name = p.name.to_ascii_lowercase();
    match p.ty {
        Type::Int if name.contains("strref") => Meaning::StrRef,
        Type::Int if name == "nnpc" || name.starts_with("nnpc") => Meaning::Npc,
        Type::Int if name.contains("planet") => Meaning::Planet,
        Type::String if param == 0 && (f.name.starts_with("GetGlobal") || f.name.starts_with("SetGlobal")) => Meaning::Global,
        Type::String if name.contains("plotid") => Meaning::Journal,
        Type::String if ["template", "resref", "script", "dialog", "sound", "movie"].iter().any(|w| name.contains(w)) => {
            Meaning::Resource
        }
        _ => Meaning::Other,
    }
}

/// The global's type a Get/SetGlobal* routine reads, as globalcat.2da names it.
pub fn global_type(f: &Function) -> Option<&'static str> {
    let rest = f.name.strip_prefix("GetGlobal").or_else(|| f.name.strip_prefix("SetGlobal"))?;
    match rest {
        "Boolean" => Some("Boolean"),
        "Number" => Some("Number"),
        "String" => Some("String"),
        "Location" => Some("Location"),
        _ => None,
    }
}

/// Rewrites the big-endian int operand at `operand`.
pub fn patch_int(data: &mut [u8], operand: usize, value: i32) -> bool {
    match data.get_mut(operand..operand + 4) {
        Some(slot) => {
            slot.copy_from_slice(&value.to_be_bytes());
            true
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn defs() -> Definitions {
        Definitions::parse(
            "void BarkString(object oCreature, int strRef);\n\
             object CreateItemOnObject(string sItemTemplate, object oTarget = OBJECT_SELF, int nStackSize = 1);\n\
             object GetFirstPC();\n",
        )
        .unwrap()
    }

    fn assemble(code: &[&[u8]]) -> Vec<u8> {
        let body: Vec<u8> = code.concat();
        let mut out = b"NCS V1.0\x42".to_vec();
        out.extend(((13 + body.len()) as u32).to_be_bytes());
        out.extend(body);
        out
    }

    #[test]
    fn finds_constant_arguments_through_the_stack() {
        // CreateItemOnObject("g_w_sbrcrstl18", GetFirstPC, 1); BarkString(GetFirstPC, 32125)
        // as k_pdan_dark02 has them (routines renumbered for this table: 0, 1, 2).
        let file = assemble(&[
            &[0x04, 0x03, 0, 0, 0, 1],                                   // CONST 1 (nStackSize)
            &[0x05, 0x00, 0, 2, 0],                                      // GetFirstPC
            &[0x04, 0x05, 0, 14],                                        // CONST "g_w_sbrcrstl18"
            b"g_w_sbrcrstl18",
            &[0x05, 0x00, 0, 1, 3],                                      // CreateItemOnObject
            &[0x1b, 0x00, 0xff, 0xff, 0xff, 0xfc],                       // MOVSP -4
            &[0x04, 0x03, 0, 0, 0x7d, 0x7d],                             // CONST 32125
            &[0x05, 0x00, 0, 2, 0],                                      // GetFirstPC
            &[0x05, 0x00, 0, 0, 2],                                      // BarkString
            &[0x20, 0x00],                                               // RETN
        ]);
        let ncs = Ncs::decode(&file).unwrap();
        let defs = defs();
        let args = const_args(&ncs, &defs);
        let found: Vec<(u16, usize, Value)> = args.iter().map(|a| (a.routine, a.param, a.value.clone())).collect();
        assert_eq!(
            found,
            [(1, 0, Value::Str("g_w_sbrcrstl18".into())), (1, 2, Value::Int(1)), (0, 1, Value::Int(32125))]
        );
        assert_eq!(meaning(&defs.functions[0], 1), Meaning::StrRef);
        assert_eq!(meaning(&defs.functions[1], 0), Meaning::Resource);
        let bark = args.iter().find(|a| a.routine == 0).unwrap();
        let mut patched = file.clone();
        assert!(patch_int(&mut patched, bark.operand, 7));
        let again = Ncs::decode(&patched).unwrap();
        assert_eq!(const_args(&again, &defs).last().unwrap().value, Value::Int(7));
    }
}
