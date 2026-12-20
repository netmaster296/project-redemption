//! Static checks over compiled scripts: every jump lands on an instruction, every engine call
//! names a real routine with a valid argument count, and the stack depth is consistent along
//! every path. The depth check uses each engine function's signature, so it also checks the
//! routine table and the decoder against the game's own bytecode.

use std::collections::{HashMap, HashSet};

use crate::Type;
use crate::ncs::{Arg, CODE_START, Ncs, Op, qualifier as q};
use crate::nss::Definitions;
use crate::vm::{Host, OBJECT_INVALID, StoredAction, Value, Vm, VmError};

/// Problems found in a script; empty if it checks out.
pub fn check(ncs: &Ncs, defs: &Definitions) -> Vec<String> {
    let mut problems = Vec::new();
    for ins in &ncs.instructions {
        if let Some(target) = ins.jump_target()
            && ncs.at(target).is_none()
        {
            problems.push(format!("{:#x}: {} to {target:#x}, not an instruction", ins.offset, ins.op.mnemonic()));
        }
        if let Arg::Action { routine, argc } = ins.arg {
            match defs.functions.get(routine as usize) {
                None => problems.push(format!("{:#x}: no engine routine {routine}", ins.offset)),
                Some(f) if (argc as usize) < f.required() || argc as usize > f.params.len() => problems.push(format!(
                    "{:#x}: {} called with {argc} arguments, takes {}..={}",
                    ins.offset,
                    f.name,
                    f.required(),
                    f.params.len()
                )),
                Some(_) => {}
            }
        }
    }
    if !problems.is_empty() {
        return problems;
    }
    let mut depth = Depths { ncs, defs, effects: HashMap::new(), in_progress: Vec::new() };
    match depth.function(CODE_START, true) {
        Ok(Some(end)) if end == 0 || end == 1 => {}
        Ok(Some(end)) => problems.push(format!("script ends with {end} slots on the stack")),
        Ok(None) => {}
        Err(e) => problems.push(e),
    }
    problems
}

/// Stack depth analysis: each subroutine's net effect (in slots) at its RETN.
struct Depths<'a> {
    ncs: &'a Ncs,
    defs: &'a Definitions,
    effects: HashMap<usize, Option<i32>>,
    in_progress: Vec<usize>,
}

/// What a path knows about the top of the stack. BioWare's compiler duplicates a condition
/// before testing it (`CPTOPSP -4,4; JZ`) and then tests the duplicate again where it's known
/// non-zero, so some branches can never be taken; following them would report false depth
/// mismatches.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Top {
    /// Known value of the top slot: Some(true) non-zero, Some(false) zero.
    known: Option<bool>,
    /// The top slot is a copy of the one below it.
    duplicate: bool,
}

const UNKNOWN: Top = Top { known: None, duplicate: false };

impl Depths<'_> {
    /// The net stack effect of the code at `entry` when it returns (None if it never does,
    /// or only through recursion). The top level may not reach below its starting depth;
    /// subroutines do, to drop the arguments their caller pushed.
    fn function(&mut self, entry: usize, top_level: bool) -> Result<Option<i32>, String> {
        if let Some(&effect) = self.effects.get(&entry) {
            return Ok(effect);
        }
        if self.in_progress.contains(&entry) {
            // Recursion: the callee's effect isn't known yet, so this path isn't followed.
            return Ok(None);
        }
        self.in_progress.push(entry);
        let result = self.walk(entry, top_level);
        self.in_progress.pop();
        let effect = result?;
        self.effects.insert(entry, effect);
        Ok(effect)
    }

    fn walk(&mut self, entry: usize, top_level: bool) -> Result<Option<i32>, String> {
        let mut depths: HashMap<usize, i32> = HashMap::new();
        let mut visited: HashSet<(usize, Top)> = HashSet::new();
        let mut work = vec![(entry, 0i32, UNKNOWN)];
        let mut returns = None;
        while let Some((at, depth, top)) = work.pop() {
            match depths.get(&at) {
                Some(&before) if before != depth => {
                    return Err(format!("{at:#x}: reached with {before} and {depth} slots"));
                }
                _ => {
                    depths.insert(at, depth);
                }
            }
            if !visited.insert((at, top)) {
                continue;
            }
            if top_level && depth < 0 {
                return Err(format!("{at:#x}: stack below the script's start"));
            }
            let ins = self.ncs.at(at).ok_or_else(|| format!("{at:#x}: not an instruction"))?;
            let next = at + ins.len;
            match ins.op {
                Op::Retn => match returns {
                    Some(r) if r != depth => return Err(format!("{at:#x}: returns with {depth} slots, elsewhere {r}")),
                    _ => returns = Some(depth),
                },
                Op::Jmp => work.push((ins.jump_target().ok_or("bad jump")?, depth, top)),
                Op::Jz | Op::Jnz => {
                    let target = ins.jump_target().ok_or("bad jump")?;
                    // After the pop, the slot below holds the same value if the popped one
                    // was its copy.
                    let after = |value: bool| Top { known: top.duplicate.then_some(value), duplicate: false };
                    // JZ falls through on non-zero, JNZ on zero; skip whichever way the known
                    // value rules out.
                    let falls_on_nonzero = ins.op == Op::Jz;
                    if top.known != Some(!falls_on_nonzero) {
                        work.push((next, depth - 1, after(falls_on_nonzero)));
                    }
                    if top.known != Some(falls_on_nonzero) {
                        work.push((target, depth - 1, after(!falls_on_nonzero)));
                    }
                }
                Op::Jsr => {
                    let target = ins.jump_target().ok_or("bad jump")?;
                    if let Some(effect) = self.function(target, false)? {
                        work.push((next, depth + effect, UNKNOWN));
                    }
                }
                Op::StoreState | Op::StoreStateAll => {
                    // The stored action runs later on its own stack; check it on its own.
                    self.function(at + ins.qualifier as usize, false)?;
                    work.push((next, depth, UNKNOWN));
                }
                Op::CpTopSp if ins.arg == (Arg::Copy { offset: -4, size: 4 }) => {
                    work.push((next, depth + 1, Top { known: top.known, duplicate: true }));
                }
                _ => work.push((next, depth + self.effect(ins.op, ins.qualifier, &ins.arg, at)?, UNKNOWN)),
            }
        }
        Ok(returns)
    }

    /// Slots pushed minus slots popped by a straight-line instruction.
    fn effect(&self, op: Op, qual: u8, arg: &Arg, at: usize) -> Result<i32, String> {
        let slots = |bytes: i32| bytes >> 2;
        Ok(match (op, arg) {
            (Op::CpDownSp | Op::CpDownBp | Op::Neg | Op::Comp | Op::NotI | Op::Nop, _) => 0,
            (Op::DecISp | Op::IncISp | Op::DecIBp | Op::IncIBp, _) => 0,
            (Op::CpTopSp | Op::CpTopBp, Arg::Copy { size, .. }) => slots(*size as i16 as i32),
            (Op::RsAdd | Op::Const | Op::SaveBp, _) => 1,
            (Op::RestoreBp, _) => -1,
            (Op::Action, Arg::Action { routine, argc }) => {
                let f = &self.defs.functions[*routine as usize];
                let popped: usize = f.params[..*argc as usize].iter().map(|p| p.ty.slots()).sum();
                f.returns.slots() as i32 - popped as i32
            }
            (Op::LogAnd | Op::LogOr | Op::IncOr | Op::ExcOr | Op::BoolAnd, _) => -1,
            (Op::Geq | Op::Gt | Op::Lt | Op::Leq | Op::ShLeft | Op::ShRight | Op::UShRight | Op::Mod, _) => -1,
            (Op::Equal | Op::NEqual, Arg::StructSize(size)) => 1 - 2 * slots(*size as i16 as i32),
            (Op::Equal | Op::NEqual, _) => -1,
            (Op::Add | Op::Sub | Op::Mul | Op::Div, _) => match qual {
                q::STRING_STRING if op == Op::Add => -1,
                q::STRING_STRING => -2,
                q::VECTOR_VECTOR if matches!(op, Op::Add | Op::Sub) => -3,
                q::VECTOR_VECTOR => -6,
                _ => -1,
            },
            (Op::MovSp, Arg::Int(offset)) => slots(*offset),
            (Op::Destruct, Arg::Destruct { size, keep_size, .. }) => slots(*keep_size as i32) - slots(*size as i32),
            _ => return Err(format!("{at:#x}: can't size {}", op.mnemonic())),
        })
    }
}

/// A host for running scripts away from the game: every engine function pops its arguments
/// by its signature and returns its type's default (0, 0.0, "", OBJECT_INVALID, ...). Stored
/// actions are collected so they can be run afterwards.
pub struct StubHost<'d> {
    defs: &'d Definitions,
    pub actions: Vec<StoredAction>,
    pub calls: u64,
}

impl<'d> StubHost<'d> {
    pub fn new(defs: &'d Definitions) -> StubHost<'d> {
        StubHost { defs, actions: Vec::new(), calls: 0 }
    }
}

impl Host for StubHost<'_> {
    fn call(&mut self, vm: &mut Vm, routine: u16, argc: u8) -> Result<(), VmError> {
        self.calls += 1;
        let f = self.defs.functions.get(routine as usize).ok_or(VmError::Engine(-1))?;
        for param in &f.params[..(argc as usize).min(f.params.len())] {
            match param.ty {
                Type::Int => drop(vm.pop_int()?),
                Type::Float => drop(vm.pop_float()?),
                Type::String => drop(vm.pop_string()?),
                Type::Object => drop(vm.pop_object()?),
                Type::Vector => drop(vm.pop_vector()?),
                Type::Engine(kind) => drop(vm.pop_engine(kind)?),
                Type::Action => self.actions.extend(vm.stored_action()),
                Type::Void => {}
            }
        }
        match f.returns {
            Type::Int => vm.push(Value::Int(0)),
            Type::Float => vm.push(Value::Float(0.0)),
            Type::String => vm.push(Value::String(String::new())),
            Type::Object => vm.push(Value::Object(OBJECT_INVALID)),
            Type::Vector => vm.push_vector([0.0; 3]),
            Type::Engine(kind) => vm.push(Value::Engine(kind, 0)),
            Type::Void | Type::Action => {}
        }
        Ok(())
    }
}
