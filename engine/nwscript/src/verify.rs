//! Static checks over compiled scripts: every jump lands on an instruction, every engine call
//! names a real routine with a valid argument count, and the stack depth is consistent along
//! every path. The depth check uses each engine function's signature, so it also checks the
//! routine table and the decoder against the game's own bytecode.

use std::collections::{HashMap, HashSet};

use crate::Type;
use crate::ncs::{Arg, CODE_START, Ncs, Op, qualifier as q};
use crate::nss::Definitions;
use crate::vm::{Host, OBJECT_INVALID, StoredAction, Value, Vm, VmError};

/// Structured result of static verification, separating genuine bytecode/routine errors from
/// known BioWare `nwnnsscomp` compiler dead-`MOVSP` stack-leak quirks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CheckReport {
    /// Hard errors (bad jumps, unknown routines, wrong arg counts, stack underflow, or
    /// unexplained stack depth mismatches).
    pub errors: Vec<String>,
    /// Non-fatal BioWare `nwnnsscomp` compiler quirks (`break;`/`continue;` inside a `switch`
    /// or loop jumping past dead `MOVSP -N` cleanup, harmless at runtime in `vm.rs`).
    pub quirks: Vec<String>,
}

/// Problems found in a script; empty if it checks out (excluding known BioWare compiler
/// dead-`MOVSP` switch/loop stack-leak quirks, which are reported in [`check_detailed`]).
pub fn check(ncs: &Ncs, defs: &Definitions) -> Vec<String> {
    check_detailed(ncs, defs).errors
}

/// Runs static checks and classifies known BioWare `nwnnsscomp` compiler dead-`MOVSP` leaks
/// separately from hard errors.
pub fn check_detailed(ncs: &Ncs, defs: &Definitions) -> CheckReport {
    let mut report = CheckReport::default();
    for ins in &ncs.instructions {
        if matches!(ins.op, Op::Jmp | Op::Jsr | Op::Jz | Op::Jnz) {
            match ins.jump_target() {
                Some(target) if ncs.at(target).is_some() => {}
                Some(target) => {
                    report.errors.push(format!("{:#x}: {} to {target:#x}, not an instruction", ins.offset, ins.op.mnemonic()));
                }
                None => {
                    report.errors.push(format!("{:#x}: {} target before code start", ins.offset, ins.op.mnemonic()));
                }
            }
        }
        if let Arg::Action { routine, argc } = ins.arg {
            match defs.functions.get(routine as usize) {
                None => report.errors.push(format!("{:#x}: no engine routine {routine}", ins.offset)),
                Some(f) if (argc as usize) < f.required() || argc as usize > f.params.len() => report.errors.push(format!(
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
    if !report.errors.is_empty() {
        return report;
    }
    let mut depth = Depths { ncs, defs, effects: HashMap::new(), in_progress: Vec::new(), quirks: Vec::new() };
    match depth.function(CODE_START, true) {
        Ok(Some((end, _))) if end == 0 || end == 1 => {}
        Ok(Some((end, budget))) if end > 1 && end - 1 <= budget => {
            depth.quirks.push(format!("script ends with {end} slots on the stack (BioWare compiler dead-MOVSP leak)"));
        }
        Ok(Some((end, _))) => report.errors.push(format!("script ends with {end} slots on the stack")),
        Ok(None) => {}
        Err(e) => report.errors.push(e),
    }
    report.quirks = depth.quirks;
    report
}

/// Stack depth analysis: each subroutine's net effect (in slots) and leak budget at its RETN.
struct Depths<'a> {
    ncs: &'a Ncs,
    defs: &'a Definitions,
    effects: HashMap<usize, Option<(i32, i32)>>,
    in_progress: Vec<usize>,
    quirks: Vec<String>,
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
    /// Slots cleaned up by negative `MOVSP` instructions bypassed by an unconditional `JMP`
    /// from `jmp_at` to `target` (BioWare's `nwnnsscomp` `break;`/`continue;` quirk).
    fn bypassed_movsp_slots(&self, jmp_at: usize, target: usize) -> i32 {
        let Some(jmp_idx) = self.ncs.index_of(jmp_at) else { return 0 };
        let Some(target_idx) = self.ncs.index_of(target) else { return 0 };
        let mut slots = 0i32;

        // 1. Dead `MOVSP -N` immediately following the unconditional `JMP` (e.g. `break; }`).
        let mut i = jmp_idx + 1;
        while let Some(ins) = self.ncs.instructions.get(i) {
            if ins.offset == target {
                break;
            }
            if let (Op::MovSp, Arg::Int(off)) = (ins.op, &ins.arg)
                && *off < 0
            {
                slots = slots.saturating_add((-off) >> 2);
                i += 1;
            } else {
                break;
            }
        }

        // 2. Scope-end `MOVSP -N` immediately preceding `target` (e.g. loop-body cleanup skipped
        // by a `continue;` jump to the loop condition, or final case cleanup before switch exit).
        if target_idx > jmp_idx + 1 {
            let mut k = target_idx;
            let mut before_target = 0i32;
            while k > jmp_idx + 1 {
                k -= 1;
                let ins = &self.ncs.instructions[k];
                if let (Op::MovSp, Arg::Int(off)) = (ins.op, &ins.arg)
                    && *off < 0
                {
                    before_target = before_target.saturating_add((-off) >> 2);
                } else {
                    break;
                }
            }
            slots = slots.max(before_target);
        }

        // 3. For `if (cond) break/continue;` inside a case or loop body, scan up to the enclosing
        // block's sibling `JMP target` and sum any negative `MOVSP`s directly preceding it.
        let scan_end = if target_idx > jmp_idx { target_idx } else { self.ncs.instructions.len() };
        for k in (jmp_idx + 1)..scan_end {
            let ins = &self.ncs.instructions[k];
            if ins.op == Op::Retn {
                break;
            }
            if ins.op == Op::Jmp && ins.jump_target() == Some(target) {
                let mut m = k;
                let mut sibling = 0i32;
                while m > jmp_idx + 1 {
                    m -= 1;
                    let prev = &self.ncs.instructions[m];
                    if let (Op::MovSp, Arg::Int(off)) = (prev.op, &prev.arg)
                        && *off < 0
                    {
                        sibling = sibling.saturating_add((-off) >> 2);
                    } else {
                        break;
                    }
                }
                slots = slots.max(sibling);
                break;
            }
        }
        slots
    }

    /// The net stack effect of the code at `entry` when it returns (None if it never does,
    /// or only through recursion). The top level may not reach below its starting depth;
    /// subroutines do, to drop the arguments their caller pushed.
    fn function(&mut self, entry: usize, top_level: bool) -> Result<Option<(i32, i32)>, String> {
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

    fn walk(&mut self, entry: usize, top_level: bool) -> Result<Option<(i32, i32)>, String> {
        let mut depths: HashMap<usize, (i32, i32)> = HashMap::new();
        let mut visited: HashSet<(usize, i32, Top)> = HashSet::new();
        let mut work = vec![(entry, 0i32, UNKNOWN, 0i32)];
        let mut returns: Option<(i32, i32)> = None;
        while let Some((at, depth, top, budget)) = work.pop() {
            if let Some(&(before, before_budget)) = depths.get(&at) {
                if before != depth {
                    let (lo_d, lo_b, hi_d, hi_b) =
                        if before < depth { (before, before_budget, depth, budget) } else { (depth, budget, before, before_budget) };
                    let delta = hi_d - lo_d;
                    if delta <= hi_b {
                        self.quirks.push(format!("{at:#x}: reached with {before} and {depth} slots (BioWare compiler dead-MOVSP leak)"));
                        if depth < before {
                            // Prefer the clean (lower) depth if the leaky branch arrived first.
                            depths.insert(at, (lo_d, lo_b));
                        } else {
                            // Keep exploring only the clean baseline depth so loops don't diverge.
                            continue;
                        }
                    } else {
                        return Err(format!("{at:#x}: reached with {before} and {depth} slots"));
                    }
                } else if budget < before_budget {
                    depths.insert(at, (depth, budget));
                }
            } else {
                depths.insert(at, (depth, budget));
            }
            if !visited.insert((at, depth, top)) {
                continue;
            }
            if top_level && depth < 0 {
                return Err(format!("{at:#x}: stack below the script's start"));
            }
            let ins = self.ncs.at(at).ok_or_else(|| format!("{at:#x}: not an instruction"))?;
            let next = at + ins.len;
            match ins.op {
                Op::Retn => match returns {
                    Some((r, rb)) if r != depth => {
                        let (lo_d, lo_b, hi_d, hi_b) =
                            if r < depth { (r, rb, depth, budget) } else { (depth, budget, r, rb) };
                        let delta = hi_d - lo_d;
                        if delta <= hi_b {
                            self.quirks.push(format!("{at:#x}: returns with {depth} slots, elsewhere {r} (BioWare compiler dead-MOVSP leak)"));
                            returns = Some((lo_d, lo_b));
                        } else {
                            return Err(format!("{at:#x}: returns with {depth} slots, elsewhere {r}"));
                        }
                    }
                    Some((r, rb)) => returns = Some((r, rb.min(budget))),
                    None => returns = Some((depth, budget)),
                },
                Op::Jmp => {
                    let target = ins.jump_target().ok_or("bad jump")?;
                    let extra = self.bypassed_movsp_slots(at, target);
                    work.push((target, depth, top, budget.saturating_add(extra)));
                }
                Op::Jz | Op::Jnz => {
                    let target = ins.jump_target().ok_or("bad jump")?;
                    // After the pop, the slot below holds the same value if the popped one
                    // was its copy.
                    let after = |value: bool| Top { known: top.duplicate.then_some(value), duplicate: false };
                    // JZ falls through on non-zero, JNZ on zero; skip whichever way the known
                    // value rules out.
                    let falls_on_nonzero = ins.op == Op::Jz;
                    if top.known != Some(!falls_on_nonzero) {
                        work.push((next, depth - 1, after(falls_on_nonzero), budget));
                    }
                    if top.known != Some(falls_on_nonzero) {
                        work.push((target, depth - 1, after(!falls_on_nonzero), budget));
                    }
                }
                Op::Jsr => {
                    let target = ins.jump_target().ok_or("bad jump")?;
                    if let Some((effect, sub_budget)) = self.function(target, false)? {
                        work.push((next, depth + effect, UNKNOWN, budget.saturating_add(sub_budget)));
                    }
                }
                Op::StoreState | Op::StoreStateAll => {
                    // The stored action runs later on its own stack; check it on its own.
                    self.function(at + ins.qualifier as usize, false)?;
                    work.push((next, depth, UNKNOWN, budget));
                }
                Op::CpTopSp if ins.arg == (Arg::Copy { offset: -4, size: 4 }) => {
                    work.push((next, depth + 1, Top { known: top.known, duplicate: true }, budget));
                }
                Op::Const if ins.qualifier == q::INT => {
                    let known = match ins.arg {
                        Arg::Int(v) => Some(v != 0),
                        _ => None,
                    };
                    work.push((next, depth + 1, Top { known, duplicate: false }, budget));
                }
                _ => work.push((next, depth + self.effect(ins.op, ins.qualifier, &ins.arg, at)?, UNKNOWN, budget)),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ncs::tests::assemble;

    fn empty_defs() -> Definitions {
        Definitions::parse("").unwrap()
    }

    #[test]
    fn const_int_one_prunes_unreachable_jz_branch() {
        // while (TRUE) { break; } -> CONSTI 1; JZ +8 (unreachable stack-imbalanced branch); RETN
        let ncs = Ncs::decode(&assemble(&[
            &[0x04, 0x03, 0, 0, 0, 1], // 0x0d CONSTI 1
            &[0x1f, 0x00, 0, 0, 0, 8], // 0x13 JZ -> 0x1b (unreachable)
            &[0x20, 0x00],             // 0x19 RETN
            &[0x04, 0x03, 0, 0, 0, 9], // 0x1b dead CONSTI 9
            &[0x04, 0x03, 0, 0, 0, 9], // dead CONSTI 9
            &[0x20, 0x00],             // RETN (would be 2 slots if reached)
        ]))
        .unwrap();
        let report = check_detailed(&ncs, &empty_defs());
        assert!(report.errors.is_empty(), "{report:?}");
        assert!(report.quirks.is_empty(), "{report:?}");
    }

    #[test]
    fn bioware_switch_break_dead_movsp_is_quirk_not_error() {
        // Emulates a_sion_cut3: branch A declares local & JMPs over dead MOVSP -4 to join;
        // branch B reaches join cleanly; join returns.
        let ncs = Ncs::decode(&assemble(&[
            &[0x04, 0x03, 0, 0, 0, 0],             // 0x0d cond (pushed unknown? use RSADD)
            &[0x1b, 0x00, 0xff, 0xff, 0xff, 0xfc], // 0x13 MOVSP -4
            &[0x02, 0x03],                         // 0x19 RSADD int (unknown cond)
            &[0x1f, 0x00, 0, 0, 0, 0x16],          // 0x1b JZ -> 0x31 (case 2)
            &[0x02, 0x03],                         // 0x21 case 1 local
            &[0x1d, 0x00, 0, 0, 0, 0x0c],          // 0x23 JMP -> 0x2f (skipping dead MOVSP -4)
            &[0x1b, 0x00, 0xff, 0xff, 0xff, 0xfc], // 0x29 dead MOVSP -4
            &[0x20, 0x00],                         // 0x2f switch_end: RETN
            &[0x1d, 0x00, 0xff, 0xff, 0xff, 0xfe], // 0x31 case 2 -> JMP 0x2f
        ]))
        .unwrap();
        let report = check_detailed(&ncs, &empty_defs());
        assert!(report.errors.is_empty(), "{report:?}");
        assert!(!report.quirks.is_empty(), "expected compiler quirk note: {report:?}");
    }

    #[test]
    fn genuine_unexplained_depth_mismatch_remains_hard_error() {
        // Branch A pushes an int without any bypassed MOVSP; branch B does not.
        let ncs = Ncs::decode(&assemble(&[
            &[0x02, 0x03],                // 0x0d RSADD int (unknown cond)
            &[0x1f, 0x00, 0, 0, 0, 0x08], // 0x0f JZ -> 0x17
            &[0x02, 0x03],                // 0x15 RSADD int (leaked without MOVSP)
            &[0x20, 0x00],                // 0x17 RETN (reached with 0 and 1 slots)
        ]))
        .unwrap();
        let report = check_detailed(&ncs, &empty_defs());
        assert!(!report.errors.is_empty(), "expected hard error: {report:?}");
    }
}
