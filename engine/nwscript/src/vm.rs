//! The interpreter, following the game's handler by
//! handler: the same operand handling, limits and error codes, and its quirks:
//! - EQUAL/NEQUAL compare slot by slot using the top operand's types: ints, floats and objects
//! by their raw bits (so 0.0!= -0.0), strings ignoring case, engine structures via the host.
//! - SHRIGHT shifts the magnitude (-((-a) >> b) for negative a); USHRIGHT is arithmetic.
//! - An object constant is OBJECT_SELF only for 0 (and only with a self object), else invalid.
//! - SUB/MUL/DIV on two strings, and MUL/DIV on two vectors, pop their operands and push
//! nothing.
//!
//! The stack holds typed slots (the game keeps a type tag per 4-byte slot); popping the wrong
//! type fails the script like an empty stack does. It is behind the `Stack` trait: `VecStack`
//! here, and inside the game the game's own stack, so strings and engine structures stay in
//! memory the game owns.

use std::fmt;

use crate::ncs::{Arg, CODE_START, Instruction, Ncs, Op, qualifier as q};

pub const OBJECT_INVALID: u32 = 0x7f00_0000;
/// The game aborts a script after this many instructions.
pub const MAX_INSTRUCTIONS: u32 = 0x1_ffff;
/// The return-address stack's size, including the end-of-script entry it starts with.
pub const MAX_RETURNS: usize = 0x80;
/// Safety cap on VM stack slots to prevent runaway `CpTopSp`/`RsAdd` OOM DoS in mod scripts.
pub const MAX_STACK_SLOTS: usize = 65_536;
/// Safety cap on concatenated string length in bytes to prevent string-doubling OOM DoS.
pub const MAX_STRING_BYTES: usize = 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Int(i32),
    Float(f32),
    /// One char per byte (the game's strings are 8-bit).
    String(String),
    Object(u32),
    /// An engine structure (effect, event, location, talent) the host owns: kind and handle.
    Engine(u8, u32),
}

/// Why a script stopped early, with the code the game's interpreter returns for it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VmError {
    /// -0x61: a qualifier the opcode doesn't accept.
    BadQualifier,
    /// -100: popped the wrong type, an empty stack, or an offset outside the stack.
    BadStack,
    /// -99: the return-address stack is full.
    Overflow,
    /// -0x65: an unknown opcode, or a jump into the middle of an instruction.
    BadOpcode,
    /// -0x69: division or modulus by zero.
    DivideByZero,
    /// -0x6b: ran off the end of the code.
    RanOffEnd,
    /// -0x5d: more than MAX_INSTRUCTIONS executed.
    TooManyInstructions,
    /// -0x6d: a struct comparison met a slot of no known type.
    BadType,
    /// An engine function failed, with the host's own code.
    Engine(i32),
}

impl VmError {
    pub fn code(self) -> i32 {
        match self {
            VmError::BadQualifier => -0x61,
            VmError::BadStack => -100,
            VmError::Overflow => -99,
            VmError::BadOpcode => -0x65,
            VmError::DivideByZero => -0x69,
            VmError::RanOffEnd => -0x6b,
            VmError::TooManyInstructions => -0x5d,
            VmError::BadType => -0x6d,
            VmError::Engine(code) => code,
        }
    }
}

impl fmt::Display for VmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?} ({})", self.code())
    }
}

/// Where the VM keeps its typed slots and its base pointer.
pub trait Stack {
    /// The stack pointer: the number of slots.
    fn len(&self) -> usize;
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    fn bp(&self) -> usize;
    fn set_bp(&mut self, bp: usize);
    /// Drops the slots from `len` up (freeing strings and engine structures).
    fn truncate(&mut self, len: usize);
    /// Pushes a value; an engine structure is pushed as a copy of the one with that handle
    /// (handle 0: a new default one).
    fn push(&mut self, value: Value);
    /// A slot's value; for an engine structure, its handle (still owned by the stack).
    fn get(&self, index: usize) -> Option<Value>;
    /// Copies slot `from` over slot `to`, or pushes a copy if `to` is the length.
    fn copy(&mut self, from: usize, to: usize) -> Result<(), VmError>;
    /// Adds to the int in a slot.
    fn add_int(&mut self, index: usize, delta: i32) -> Result<(), VmError>;
}

/// The VM's own stack, for running scripts outside the game.
#[derive(Clone, Debug, Default)]
pub struct VecStack {
    pub values: Vec<Value>,
    pub bp: usize,
}

impl Stack for VecStack {
    fn len(&self) -> usize {
        self.values.len()
    }

    fn bp(&self) -> usize {
        self.bp
    }

    fn set_bp(&mut self, bp: usize) {
        self.bp = bp;
    }

    fn truncate(&mut self, len: usize) {
        self.values.truncate(len);
    }

    fn push(&mut self, value: Value) {
        self.values.push(value);
    }

    fn get(&self, index: usize) -> Option<Value> {
        self.values.get(index).cloned()
    }

    fn copy(&mut self, from: usize, to: usize) -> Result<(), VmError> {
        let value = self.values.get(from).cloned().ok_or(VmError::BadStack)?;
        match to.cmp(&self.values.len()) {
            std::cmp::Ordering::Less => self.values[to] = value,
            std::cmp::Ordering::Equal => self.values.push(value),
            std::cmp::Ordering::Greater => return Err(VmError::BadStack),
        }
        Ok(())
    }

    fn add_int(&mut self, index: usize, delta: i32) -> Result<(), VmError> {
        match self.values.get_mut(index) {
            Some(Value::Int(v)) => {
                *v = v.wrapping_add(delta);
                Ok(())
            }
            _ => Err(VmError::BadStack),
        }
    }
}

/// The engine side: runs engine functions and compares engine structures.
pub trait Host<S: Stack = VecStack> {
    /// Runs engine function `routine` with `argc` arguments on `vm`'s stack (the first argument
    /// on top), pushing its result, like the game's command implementer.
    fn call(&mut self, vm: &mut Vm<'_, S>, routine: u16, argc: u8) -> Result<(), VmError>;

    /// Whether two engine structures of `kind` are equal.
    fn engine_equal(&mut self, kind: u8, a: u32, b: u32) -> bool {
        let _ = kind;
        a == b
    }

    /// A STORESTATE ran: the next action argument resumes at `resume_at` (a file offset) with
    /// `bp_bytes` of globals and `sp_bytes` of locals. Inside the game this is where the
    /// engine's DelayCommand looks.
    fn store_state(&mut self, resume_at: usize, bp_bytes: u32, sp_bytes: u32) {
        let _ = (resume_at, bp_bytes, sp_bytes);
    }
}

/// An action stored for later (DelayCommand, AssignCommand, ActionDoCommand): where to resume
/// and the stack to resume with, globals first.
#[derive(Clone, Debug, PartialEq)]
pub struct StoredAction {
    pub resume_at: usize,
    pub stack: Vec<Value>,
    pub bp: usize,
}

/// Whether a stored action came from `STORESTATEALL` or `STORESTATE(bp_bytes, sp_bytes)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StoreKind {
    All,
    Sized { bp_bytes: u32, sp_bytes: u32 },
}

pub struct Vm<'a, S: Stack = VecStack> {
    ncs: &'a Ncs,
    stack: S,
    returns: Vec<usize>,
    /// Return addresses already in use by scripts this one runs inside (the game shares one
    /// return stack between nested scripts).
    return_base: usize,
    /// Set by STORESTATE / STORESTATEALL: (resume offset, kind).
    stored: Option<(usize, StoreKind)>,
    self_object: Option<u32>,
    executed: u32,
}

/// Marks the end of the script on the return-address stack.
const END: usize = usize::MAX;

impl<'a> Vm<'a, VecStack> {
    pub fn new(ncs: &'a Ncs) -> Vm<'a, VecStack> {
        Vm::with_stack(ncs, VecStack::default())
    }

    pub fn stack(&self) -> &[Value] {
        &self.stack.values
    }

    /// Runs a stored action, as CVirtualMachineInternal::RunScriptSituation does.
    pub fn run_action(&mut self, action: &StoredAction, host: &mut dyn Host) -> Result<(), VmError> {
        self.stack = VecStack { values: action.stack.clone(), bp: action.bp };
        self.run_from(action.resume_at, host)
    }

    /// The action the last STORESTATE / STORESTATEALL set up, for an engine function taking an
    /// action argument: the globals below BP and the top locals, as the game copies them.
    pub fn stored_action(&self) -> Option<StoredAction> {
        let (resume_at, kind) = self.stored?;
        let values = &self.stack.values;
        let bp = self.stack.bp.min(values.len());
        let (globals, locals) = match kind {
            StoreKind::All => (bp, values.len().saturating_sub(bp)),
            StoreKind::Sized { bp_bytes, sp_bytes } => {
                let globals = ((bp_bytes >> 2) as usize).min(bp);
                let locals = ((sp_bytes >> 2) as usize).min(values.len().saturating_sub(bp));
                (globals, locals)
            }
        };
        let mut stack = values[bp - globals..bp].to_vec();
        stack.extend_from_slice(&values[values.len() - locals..]);
        Some(StoredAction { resume_at, stack, bp: globals })
    }
}

impl<'a, S: Stack> Vm<'a, S> {
    pub fn with_stack(ncs: &'a Ncs, stack: S) -> Vm<'a, S> {
        Vm { ncs, stack, returns: Vec::new(), return_base: 0, stored: None, self_object: None, executed: 0 }
    }

    /// The object OBJECT_SELF refers to.
    pub fn with_self(mut self, object: u32) -> Vm<'a, S> {
        self.self_object = Some(object);
        self
    }

    /// Return addresses already in use (by enclosing scripts), counting against MAX_RETURNS.
    pub fn with_return_depth(mut self, depth: usize) -> Vm<'a, S> {
        self.return_base = depth;
        self
    }

    /// Current total return-stack depth (enclosing scripts plus active JSR frames in this VM).
    pub fn return_depth(&self) -> usize {
        self.return_base + self.returns.len()
    }

    pub fn self_object(&self) -> Option<u32> {
        self.self_object
    }

    /// Runs the script from its entry point. What's left on the stack is the result (a
    /// StartingConditional's int, for instance).
    pub fn run(&mut self, host: &mut dyn Host<S>) -> Result<(), VmError> {
        self.run_from(CODE_START, host)
    }

    /// Runs from a file offset. The instruction count carries on from where it was, as the
    /// game's does across scripts run inside a script.
    pub fn run_from(&mut self, start: usize, host: &mut dyn Host<S>) -> Result<(), VmError> {
        self.returns = vec![END];
        let mut ip = start;
        loop {
            if ip == END {
                return Ok(());
            }
            if self.ncs.len <= ip + 1 {
                return Err(VmError::RanOffEnd);
            }
            self.executed += 1;
            if self.executed > MAX_INSTRUCTIONS {
                return Err(VmError::TooManyInstructions);
            }
            let ncs = self.ncs;
            let ins = ncs.at(ip).ok_or(VmError::BadOpcode)?;
            ip = self.step(ins, host)?;
        }
    }

    pub fn instructions_executed(&self) -> u32 {
        self.executed
    }

    pub fn set_instructions_executed(&mut self, count: u32) {
        self.executed = count;
    }

    // --- for hosts ------------------------------------------------------------------------

    pub fn push(&mut self, value: Value) {
        self.stack.push(value);
    }

    pub fn push_vector(&mut self, v: [f32; 3]) {
        for c in v {
            self.stack.push(Value::Float(c));
        }
    }

    pub fn pop(&mut self) -> Result<Value, VmError> {
        let top = self.stack.len().checked_sub(1).ok_or(VmError::BadStack)?;
        let value = self.stack.get(top).ok_or(VmError::BadStack)?;
        self.stack.truncate(top);
        Ok(value)
    }

    pub fn pop_int(&mut self) -> Result<i32, VmError> {
        match self.pop()? {
            Value::Int(v) => Ok(v),
            _ => Err(VmError::BadStack),
        }
    }

    pub fn pop_float(&mut self) -> Result<f32, VmError> {
        match self.pop()? {
            Value::Float(v) => Ok(v),
            _ => Err(VmError::BadStack),
        }
    }

    pub fn pop_string(&mut self) -> Result<String, VmError> {
        match self.pop()? {
            Value::String(v) => Ok(v),
            _ => Err(VmError::BadStack),
        }
    }

    pub fn pop_object(&mut self) -> Result<u32, VmError> {
        match self.pop()? {
            Value::Object(v) => Ok(v),
            _ => Err(VmError::BadStack),
        }
    }

    pub fn pop_engine(&mut self, kind: u8) -> Result<u32, VmError> {
        match self.pop()? {
            Value::Engine(k, v) if k == kind => Ok(v),
            _ => Err(VmError::BadStack),
        }
    }

    /// x, y, z (z is on top).
    pub fn pop_vector(&mut self) -> Result<[f32; 3], VmError> {
        let z = self.pop_float()?;
        let y = self.pop_float()?;
        Ok([self.pop_float()?, y, z])
    }

    // --- the interpreter --------------------------------------------------------------------

    /// Executes one instruction; returns the next instruction's offset.
    fn step(&mut self, ins: &Instruction, host: &mut dyn Host<S>) -> Result<usize, VmError> {
        let next = ins.offset + ins.len;
        let qual = ins.qualifier;
        match ins.op {
            Op::CpDownSp | Op::CpDownBp => {
                let Arg::Copy { offset, size } = ins.arg else { return Err(VmError::BadOpcode) };
                let from_sp = ins.op == Op::CpDownSp;
                let base = self.slot(if from_sp { self.stack.len() } else { self.stack.bp() }, offset)?;
                let n = (size as i16 >> 2).max(0) as usize;
                let top = self.stack.len().checked_sub(n).ok_or(VmError::BadStack)?;
                for i in 0..n {
                    if base + i >= self.stack.len() {
                        return Err(VmError::BadStack);
                    }
                    self.stack.copy(top + i, base + i)?;
                }
            }
            Op::CpTopSp | Op::CpTopBp => {
                let Arg::Copy { offset, size } = ins.arg else { return Err(VmError::BadOpcode) };
                let from_sp = ins.op == Op::CpTopSp;
                let base = self.slot(if from_sp { self.stack.len() } else { self.stack.bp() }, offset)?;
                let count = (size as i16 >> 2).max(0) as usize;
                self.ensure_stack_room(count)?;
                for i in 0..count {
                    let len = self.stack.len();
                    if base + i >= len {
                        return Err(VmError::BadStack);
                    }
                    self.stack.copy(base + i, len)?;
                }
            }
            Op::RsAdd => {
                self.ensure_stack_room(1)?;
                self.stack.push(match qual {
                    q::INT => Value::Int(0),
                    q::FLOAT => Value::Float(0.0),
                    q::STRING => Value::String(String::new()),
                    q::OBJECT => Value::Object(OBJECT_INVALID),
                    0x10..=0x19 => Value::Engine(qual - q::ENGINE_0, 0),
                    _ => return Err(VmError::BadQualifier),
                });
            }
            Op::Const => {
                self.ensure_stack_room(1)?;
                self.stack.push(match (&ins.arg, qual) {
                    (Arg::Int(v), q::INT) => Value::Int(*v),
                    (Arg::Float(v), q::FLOAT) => Value::Float(*v),
                    // One char per byte, so game strings (Windows-1252) round-trip exactly.
                    (Arg::Str(s), q::STRING) => Value::String(s.iter().map(|&b| b as char).collect()),
                    (Arg::Int(0), q::OBJECT) => Value::Object(self.self_object.unwrap_or(OBJECT_INVALID)),
                    (Arg::Int(_), q::OBJECT) => Value::Object(OBJECT_INVALID),
                    _ => return Err(VmError::BadQualifier),
                });
            }
            Op::Action => {
                let Arg::Action { routine, argc } = ins.arg else { return Err(VmError::BadOpcode) };
                host.call(self, routine, argc)?;
            }
            Op::LogAnd | Op::LogOr | Op::IncOr | Op::ExcOr | Op::BoolAnd => {
                if qual != q::INT_INT {
                    return Err(VmError::BadQualifier);
                }
                let b = self.pop_int()?;
                let a = self.pop_int()?;
                self.stack.push(Value::Int(match ins.op {
                    Op::LogAnd => (a != 0 && b != 0) as i32,
                    Op::LogOr => (a != 0 || b != 0) as i32,
                    Op::IncOr => a | b,
                    Op::ExcOr => a ^ b,
                    _ => a & b,
                }));
            }
            Op::Equal | Op::NEqual => {
                let accepted = matches!(qual, 0x20..=0x24 | 0x30..=0x39);
                if !accepted {
                    return Err(VmError::BadQualifier);
                }
                let bytes = match ins.arg {
                    Arg::StructSize(size) => size as i16 as i32,
                    _ => 4,
                };
                let equal = self.compare_top(bytes, host)?;
                self.stack.push(Value::Int((equal == (ins.op == Op::Equal)) as i32));
            }
            Op::Geq | Op::Gt | Op::Lt | Op::Leq => {
                let result = match qual {
                    q::INT_INT => {
                        let b = self.pop_int()?;
                        let a = self.pop_int()?;
                        compare_ordered(ins.op, a.cmp(&b))
                    }
                    q::FLOAT_FLOAT => {
                        let b = self.pop_float()?;
                        let a = self.pop_float()?;
                        match ins.op {
                            Op::Geq => a >= b,
                            Op::Gt => a > b,
                            Op::Lt => a < b,
                            _ => a <= b,
                        }
                    }
                    _ => return Err(VmError::BadQualifier),
                };
                self.stack.push(Value::Int(result as i32));
            }
            Op::ShLeft | Op::ShRight | Op::UShRight => {
                if qual != q::INT_INT {
                    return Err(VmError::BadQualifier);
                }
                let shift = (self.pop_int()? & 0x1f) as u32;
                let a = self.pop_int()?;
                self.stack.push(Value::Int(match ins.op {
                    Op::ShLeft => a.wrapping_shl(shift),
                    Op::ShRight if a < 0 => a.wrapping_neg().wrapping_shr(shift).wrapping_neg(),
                    // USHRIGHT is an arithmetic shift in the game, despite its name.
                    _ => a.wrapping_shr(shift),
                }));
            }
            Op::Add | Op::Sub | Op::Mul | Op::Div => self.arithmetic(ins.op, qual)?,
            Op::Mod => {
                if qual != q::INT_INT {
                    return Err(VmError::BadQualifier);
                }
                let b = self.pop_int()?;
                let a = self.pop_int()?;
                if b == 0 {
                    return Err(VmError::DivideByZero);
                }
                self.stack.push(Value::Int(a.wrapping_rem(b)));
            }
            Op::Neg => match qual {
                q::INT => {
                    let a = self.pop_int()?;
                    self.stack.push(Value::Int(a.wrapping_neg()));
                }
                q::FLOAT => {
                    let a = self.pop_float()?;
                    self.stack.push(Value::Float(-a));
                }
                _ => return Err(VmError::BadQualifier),
            },
            Op::Comp | Op::NotI => {
                if qual != q::INT {
                    return Err(VmError::BadQualifier);
                }
                let a = self.pop_int()?;
                self.stack.push(Value::Int(if ins.op == Op::Comp { !a } else { (a == 0) as i32 }));
            }
            Op::MovSp => {
                let Arg::Int(offset) = ins.arg else { return Err(VmError::BadOpcode) };
                let to = self.slot(self.stack.len(), offset)?;
                if to > self.stack.len() {
                    return Err(VmError::BadStack);
                }
                self.stack.truncate(to);
            }
            Op::StoreStateAll => self.store_state(ins.offset + qual as usize, StoreKind::All, host),
            Op::StoreState => {
                let Arg::StoreState { bp_size, sp_size } = ins.arg else { return Err(VmError::BadOpcode) };
                self.store_state(ins.offset + qual as usize, StoreKind::Sized { bp_bytes: bp_size, sp_bytes: sp_size }, host);
            }
            Op::Jmp => return ins.jump_target().ok_or(VmError::BadOpcode),
            Op::Jsr => {
                self.returns.push(next);
                if self.return_base + self.returns.len() >= MAX_RETURNS {
                    return Err(VmError::Overflow);
                }
                return ins.jump_target().ok_or(VmError::BadOpcode);
            }
            Op::Jz | Op::Jnz => {
                let value = self.pop_int()?;
                if (value == 0) == (ins.op == Op::Jz) {
                    return ins.jump_target().ok_or(VmError::BadOpcode);
                }
            }
            Op::Retn => return self.returns.pop().ok_or(VmError::BadStack),
            Op::Destruct => {
                let Arg::Destruct { size, keep_offset, keep_size } = ins.arg else { return Err(VmError::BadOpcode) };
                let (size, offset, keep) = ((size >> 2) as isize, (keep_offset >> 2) as isize, (keep_size >> 2) as isize);
                let base = self.stack.len() as isize - size;
                if base < 0 || offset < 0 || keep < 0 || offset + keep > size {
                    return Err(VmError::BadStack);
                }
                let (base, offset, keep) = (base as usize, offset as usize, keep as usize);
                for i in 0..keep {
                    self.stack.copy(base + offset + i, base + i)?;
                }
                self.stack.truncate(base + keep);
            }
            Op::DecISp | Op::IncISp | Op::DecIBp | Op::IncIBp => {
                if qual == q::INT {
                    let Arg::Int(offset) = ins.arg else { return Err(VmError::BadOpcode) };
                    let from_sp = matches!(ins.op, Op::DecISp | Op::IncISp);
                    let at = self.slot(if from_sp { self.stack.len() } else { self.stack.bp() }, offset)?;
                    let delta = if matches!(ins.op, Op::IncISp | Op::IncIBp) { 1 } else { -1 };
                    self.stack.add_int(at, delta)?;
                }
            }
            Op::SaveBp => {
                self.ensure_stack_room(1)?;
                let old = self.stack.bp();
                self.stack.set_bp(self.stack.len());
                self.stack.push(Value::Int(old as i32));
            }
            Op::RestoreBp => {
                let bp = self.pop_int()?;
                let bp = usize::try_from(bp).map_err(|_| VmError::BadStack)?;
                if bp > self.stack.len() {
                    return Err(VmError::BadStack);
                }
                self.stack.set_bp(bp);
            }
            Op::Nop => {}
        }
        Ok(next)
    }

    fn ensure_stack_room(&self, extra: usize) -> Result<(), VmError> {
        if self.stack.len().saturating_add(extra) > MAX_STACK_SLOTS {
            return Err(VmError::Overflow);
        }
        Ok(())
    }

    fn store_state(&mut self, resume_at: usize, kind: StoreKind, host: &mut dyn Host<S>) {
        self.stored = Some((resume_at, kind));
        let (bp_bytes, sp_bytes) = match kind {
            StoreKind::All => (0, 0),
            StoreKind::Sized { bp_bytes, sp_bytes } => (bp_bytes, sp_bytes),
        };
        host.store_state(resume_at, bp_bytes, sp_bytes);
    }

    /// The slot at a byte offset from `base` (SP or BP), computed as the game does.
    fn slot(&self, base: usize, offset: i32) -> Result<usize, VmError> {
        let slot = base as i64 - ((-(offset as i64)) >> 2);
        usize::try_from(slot).map_err(|_| VmError::BadStack)
    }

    /// EQUAL/NEQUAL: compares the top two operands of `bytes` bytes each, slot by slot.
    fn compare_top(&mut self, bytes: i32, host: &mut dyn Host<S>) -> Result<bool, VmError> {
        let n = (bytes >> 2).max(0) as usize;
        let sp = self.stack.len();
        if sp < 2 * n {
            return Err(VmError::BadStack);
        }
        let mut equal = true;
        for i in 0..n {
            let a = self.stack.get(sp - 2 * n + i).ok_or(VmError::BadStack)?;
            let b = self.stack.get(sp - n + i).ok_or(VmError::BadStack)?;
            let same = match (&b, &a) {
                (Value::Int(x), Value::Int(y)) => x == y,
                (Value::Float(x), Value::Float(y)) => x.to_bits() == y.to_bits(),
                (Value::Object(x), Value::Object(y)) => x == y,
                (Value::String(x), Value::String(y)) => x.eq_ignore_ascii_case(y),
                (Value::Engine(kind, x), Value::Engine(_, y)) => host.engine_equal(*kind, *x, *y),
                // The game compares raw slot values by the top operand's type; mixed types
                // only arise from bad bytecode.
                _ => false,
            };
            equal &= same;
        }
        self.stack.truncate(sp - 2 * n);
        Ok(equal)
    }

    fn arithmetic(&mut self, op: Op, qual: u8) -> Result<(), VmError> {
        match qual {
            q::INT_INT => {
                let b = self.pop_int()?;
                let a = self.pop_int()?;
                let v = match op {
                    Op::Add => a.wrapping_add(b),
                    Op::Sub => a.wrapping_sub(b),
                    Op::Mul => a.wrapping_mul(b),
                    _ if b == 0 => return Err(VmError::DivideByZero),
                    _ => a.wrapping_div(b),
                };
                self.stack.push(Value::Int(v));
            }
            q::INT_FLOAT | q::FLOAT_INT | q::FLOAT_FLOAT => {
                let b = if qual == q::FLOAT_INT { self.pop_int()? as f32 } else { self.pop_float()? };
                let a = if qual == q::INT_FLOAT { self.pop_int()? as f32 } else { self.pop_float()? };
                let v = match op {
                    Op::Add => a + b,
                    Op::Sub => a - b,
                    Op::Mul => a * b,
                    _ if b == 0.0 => return Err(VmError::DivideByZero),
                    _ => a / b,
                };
                self.stack.push(Value::Float(v));
            }
            q::STRING_STRING => {
                let b = self.pop_string()?;
                let a = self.pop_string()?;
                if op == Op::Add {
                    if a.len().saturating_add(b.len()) > MAX_STRING_BYTES {
                        return Err(VmError::Overflow);
                    }
                    self.stack.push(Value::String(a + &b));
                }
            }
            q::VECTOR_VECTOR => {
                let b = self.pop_vector()?;
                let a = self.pop_vector()?;
                match op {
                    Op::Add => self.push_vector([a[0] + b[0], a[1] + b[1], a[2] + b[2]]),
                    Op::Sub => self.push_vector([a[0] - b[0], a[1] - b[1], a[2] - b[2]]),
                    _ => {}
                }
            }
            q::VECTOR_FLOAT | q::FLOAT_VECTOR => {
                let (v, f) = if qual == q::VECTOR_FLOAT {
                    let f = self.pop_float()?;
                    (self.pop_vector()?, f)
                } else {
                    let v = self.pop_vector()?;
                    (v, self.pop_float()?)
                };
                match op {
                    Op::Mul => self.push_vector(v.map(|c| c * f)),
                    Op::Div if f == 0.0 => return Err(VmError::DivideByZero),
                    Op::Div => self.push_vector(v.map(|c| c / f)),
                    _ => return Err(VmError::BadQualifier),
                }
            }
            _ => return Err(VmError::BadQualifier),
        }
        Ok(())
    }
}

fn compare_ordered(op: Op, ordering: std::cmp::Ordering) -> bool {
    use std::cmp::Ordering::*;
    match op {
        Op::Geq => ordering != Less,
        Op::Gt => ordering == Greater,
        Op::Lt => ordering == Less,
        _ => ordering != Greater,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ncs::tests::assemble;

    /// Records engine calls; routine 0 is PrintString(string), routine 1 Random(int) -> 4.
    #[derive(Default)]
    struct TestHost {
        printed: Vec<String>,
        stored: Vec<StoredAction>,
    }

    impl Host for TestHost {
        fn call(&mut self, vm: &mut Vm, routine: u16, _argc: u8) -> Result<(), VmError> {
            match routine {
                0 => {
                    let s = vm.pop_string()?;
                    self.printed.push(s);
                }
                1 => {
                    vm.pop_int()?;
                    vm.push(Value::Int(4));
                }
                2 => {
                    // DelayCommand(float, action)
                    vm.pop_float()?;
                    self.stored.push(vm.stored_action().ok_or(VmError::BadStack)?);
                }
                _ => return Err(VmError::Engine(-1)),
            }
            Ok(())
        }
    }

    fn int(v: i32) -> Vec<u8> {
        [&[0x04, 0x03][..], &v.to_be_bytes()].concat()
    }

    fn string(s: &str) -> Vec<u8> {
        [&[0x04, 0x05][..], &(s.len() as u16).to_be_bytes(), s.as_bytes()].concat()
    }

    fn run(code: &[&[u8]]) -> (Result<Vec<Value>, VmError>, TestHost) {
        let ncs = Ncs::decode(&assemble(code)).unwrap();
        let mut host = TestHost::default();
        let mut vm = Vm::new(&ncs);
        let result = vm.run(&mut host).map(|()| vm.stack().to_vec());
        (result, host)
    }

    const RETN: &[u8] = &[0x20, 0x00];

    #[test]
    fn arithmetic_and_quirks() {
        let (stack, _) = run(&[
            &int(7), &int(3), &[0x14, 0x20], // 10
            &int(-9), &int(1), &[0x12, 0x20], // SHRIGHT: -(9 >> 1) = -4
            &int(-9), &int(1), &[0x13, 0x20], // USHRIGHT is arithmetic: -5
            &string("Abc"), &string("aBC"), &[0x0b, 0x23], // strings equal ignoring case
            RETN,
        ]);
        assert_eq!(stack.unwrap(), [Value::Int(10), Value::Int(-4), Value::Int(-5), Value::Int(1)]);

        let (result, _) = run(&[&int(1), &int(0), &[0x17, 0x20], RETN]);
        assert_eq!(result.unwrap_err().code(), -0x69);
    }

    #[test]
    fn subroutine_with_globals_and_return_value() {
        // int g = 5; int f(int x) { return x + g; } the script's result is f(2).
        let (stack, _) = run(&[
            &int(5),                                     // 0x0d global g
            &[0x2a, 0x00],                               // 0x13 SAVEBP (BP -> the saved word)
            &[0x02, 0x03],                               // 0x15 RSADD int: f's return slot
            &int(2),                                     // 0x17 x = 2
            &[0x1e, 0x00, 0, 0, 0, 0x18],                // 0x1d JSR f (0x35)
            &[0x01, 0x01, 0xff, 0xff, 0xff, 0xf4, 0, 4], // 0x23 CPDOWNSP -12: result over g
            &[0x1b, 0x00, 0xff, 0xff, 0xff, 0xfc],       // 0x2b MOVSP -4
            &[0x2b, 0x00],                               // 0x31 RESTOREBP
            RETN,                                        // 0x33
            &[0x03, 0x01, 0xff, 0xff, 0xff, 0xfc, 0, 4], // 0x35 f: CPTOPSP -4 (x)
            &[0x27, 0x01, 0xff, 0xff, 0xff, 0xfc, 0, 4], // 0x3d CPTOPBP -4 (g)
            &[0x14, 0x20],                               // 0x45 ADD
            &[0x01, 0x01, 0xff, 0xff, 0xff, 0xf4, 0, 4], // 0x47 CPDOWNSP -12: return slot
            &[0x1b, 0x00, 0xff, 0xff, 0xff, 0xf8],       // 0x4f MOVSP -8 (sum and x)
            RETN,                                        // 0x55
        ]);
        assert_eq!(stack.unwrap(), [Value::Int(7)]);
    }

    #[test]
    fn engine_calls_and_stored_actions() {
        let ncs = Ncs::decode(&assemble(&[
            &string("hello"), &[0x05, 0x00, 0, 0, 1], // 0x0d PrintString("hello")
            &int(10), &[0x05, 0x00, 0, 1, 1],          // 0x1b Random(10) -> 4
            &[0x2c, 0x10, 0, 0, 0, 0, 0, 0, 0, 4],     // 0x26 STORESTATE: keep 1 local
            &[0x1d, 0x00, 0, 0, 0, 8],                 // 0x30 JMP over the action body
            RETN,                                      // 0x36 the action body
            &[0x04, 0x04, 0x3f, 0x80, 0, 0],           // 0x38 CONST 1.0
            &[0x05, 0x00, 0, 2, 2],                    // 0x3e DelayCommand(1.0, action)
            RETN,
        ]))
        .unwrap();
        let mut host = TestHost::default();
        let mut vm = Vm::new(&ncs);
        vm.run(&mut host).unwrap();
        assert_eq!(host.printed, ["hello"]);
        assert_eq!(vm.stack(), [Value::Int(4)]);
        let action = host.stored[0].clone();
        assert_eq!((action.resume_at, action.stack.clone(), action.bp), (0x36, vec![Value::Int(4)], 0));
        Vm::new(&ncs).run_action(&action, &mut host).unwrap();
    }

    #[test]
    fn instruction_limit() {
        // JMP to itself forever.
        let (result, _) = run(&[&[0x1d, 0x00, 0, 0, 0, 0]]);
        assert_eq!(result.unwrap_err(), VmError::TooManyInstructions);
    }

    #[test]
    fn store_state_zero_captures_empty_unlike_store_state_all() {
        // STORESTATE(0, 0) with sp = 2, bp = 0 must capture 0 slots (not conflated with STORESTATEALL).
        let ncs = Ncs::decode(&assemble(&[
            &int(11),
            &int(22),
            &[0x2c, 0x10, 0, 0, 0, 0, 0, 0, 0, 0], // STORESTATE bp=0, sp=0
            &[0x1d, 0x00, 0, 0, 0, 8],             // JMP over RETN
            RETN,
            &[0x04, 0x04, 0x3f, 0x80, 0, 0],       // CONST 1.0
            &[0x05, 0x00, 0, 2, 2],                // DelayCommand(1.0, action)
            RETN,
        ]))
        .unwrap();
        let mut host = TestHost::default();
        let mut vm = Vm::new(&ncs);
        vm.run(&mut host).unwrap();
        assert_eq!(host.stored.len(), 1);
        assert!(host.stored[0].stack.is_empty(), "STORESTATE(0,0) leaked slots: {:?}", host.stored[0].stack);
        assert_eq!(host.stored[0].bp, 0);

        // STORESTATEALL with sp = 2, bp = 0 must capture all 2 slots.
        let ncs_all = Ncs::decode(&assemble(&[
            &int(11),
            &int(22),
            &[0x1c, 0x08],                   // STORESTATEALL (+8 -> RETN)
            &[0x1d, 0x00, 0, 0, 0, 8],       // JMP over RETN
            RETN,
            &[0x04, 0x04, 0x3f, 0x80, 0, 0], // CONST 1.0
            &[0x05, 0x00, 0, 2, 2],          // DelayCommand(1.0, action)
            RETN,
        ]))
        .unwrap();
        let mut host = TestHost::default();
        let mut vm = Vm::new(&ncs_all);
        vm.run(&mut host).unwrap();
        assert_eq!(host.stored[0].stack, [Value::Int(11), Value::Int(22)]);
        assert_eq!(host.stored[0].bp, 0);
    }

    #[test]
    fn stored_action_guards_bp_and_local_overlap() {
        // RestoreBp with bp > stack.len() must error with BadStack rather than panicking later.
        let (result, _) = run(&[&int(99), &[0x2b, 0x00], RETN]);
        assert_eq!(result.unwrap_err(), VmError::BadStack);

        // MovSp shrinking values below BP followed by STORESTATE must clamp safely (no slice panic),
        // and sp_bytes exceeding locals above BP must not duplicate globals below BP.
        let ncs = Ncs::decode(&assemble(&[
            &int(1),                               // global 0
            &int(2),                               // global 1
            &[0x2a, 0x00],                         // SAVEBP (bp = 2, pushes old bp = 0 -> sp = 3)
            &int(99),                              // local (sp = 4)
            &[0x2c, 0x10, 0, 0, 0, 8, 0, 0, 0, 40], // STORESTATE bp=8 (2 globals), sp=40 (exceeds 2 locals)
            &[0x1d, 0x00, 0, 0, 0, 8],
            RETN,
            &[0x04, 0x04, 0x3f, 0x80, 0, 0],
            &[0x05, 0x00, 0, 2, 2],
            RETN,
        ]))
        .unwrap();
        let mut host = TestHost::default();
        Vm::new(&ncs).run(&mut host).unwrap();
        // 2 globals [1, 2] + at most 2 locals [0, 99] (not duplicating [1, 2]).
        assert_eq!(host.stored[0].stack, [Value::Int(1), Value::Int(2), Value::Int(0), Value::Int(99)]);
        assert_eq!(host.stored[0].bp, 2);

        // MovSp truncating below bp followed by stored_action() must not panic.
        let ncs_trunc = Ncs::decode(&assemble(&[
            &int(1),
            &int(2),
            &[0x2a, 0x00],                         // bp = 2, sp = 3
            &[0x1b, 0x00, 0xff, 0xff, 0xff, 0xf8], // MOVSP -8 -> sp = 1 (< bp = 2)
            &[0x2c, 0x10, 0, 0, 0, 8, 0, 0, 0, 4],
            &[0x1d, 0x00, 0, 0, 0, 8],
            RETN,
            &[0x04, 0x04, 0x3f, 0x80, 0, 0],
            &[0x05, 0x00, 0, 2, 2],
            RETN,
        ]))
        .unwrap();
        let mut host = TestHost::default();
        Vm::new(&ncs_trunc).run(&mut host).unwrap();
        assert_eq!(host.stored[0].stack, [Value::Int(1)]);
    }

    #[test]
    fn jump_to_minus_one_errors_instead_of_ending_cleanly() {
        // At CODE_START (13), rel = -14 gives target = -1 (previously wrapped to usize::MAX == END).
        let (result, _) = run(&[&[0x1d, 0x00, 0xff, 0xff, 0xff, 0xf2], RETN]);
        assert_eq!(result.unwrap_err(), VmError::BadOpcode);
    }

    #[test]
    fn string_doubling_oom_trips_overflow() {
        // Loop doubling a 1 KiB string until exceeding MAX_STRING_BYTES.
        let seed = "a".repeat(1024);
        let (result, _) = run(&[
            &string(&seed),
            &[0x03, 0x01, 0xff, 0xff, 0xff, 0xfc, 0, 4], // CPTOPSP -4, 4
            &[0x14, 0x23],                               // ADD string+string
            &[0x1d, 0x00, 0xff, 0xff, 0xff, 0xf6],       // JMP -10 back to CPTOPSP
        ]);
        assert_eq!(result.unwrap_err(), VmError::Overflow);
    }

    #[test]
    fn return_depth_tracks_base_plus_frames() {
        let ncs = Ncs::decode(&assemble(&[RETN])).unwrap();
        let vm = Vm::new(&ncs).with_return_depth(10);
        assert_eq!(vm.return_depth(), 10);
    }
}
