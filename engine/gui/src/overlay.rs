//! A twin of the game's memory for in verification: reads see the game's memory as it is, writes
//! stay here. Rust's model of a function runs on the twin first, then the game's own function
//! runs for real, and `compare` checks that the game wrote what Rust did.
//!
//! What the twin does with calls:
//! - a function Rust models (`Models`) runs on the twin
//! - the renderer's objects (CAurGUIImageInternal, CAurGUIStringInternal): one the twin made
//! itself takes every call for real, so its
//! getters answer as the game's would. On a string the game already had, the methods Rust
//! models (funcs/aurstring.rs: the text, colour, alignment, rectangle, WrapStrings, the
//! heights) run on the twin, so its getters answer after the twin's own changes; on any
//! other object getters run for real, and anything else is only recorded (after which its
//! getters stop the twin, and a string the twin's models changed stops the twin there)
//! - a few of the game's other functions that change nothing (`Pure`) run for real
//! - anything else stops the twin (`Stop::Unmodelled`): the game answers alone.
//!
//! Memory the twin allocates is fake: addresses from FAKE_BASE that never
//! reach the game. `compare` follows a fake pointer to the real one the game stored in the
//! same place and compares the two objects.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::addr;
use crate::world::{Conv, GffList, Mem, Res, Stop, World};

/// Fake allocations: 64 KB apart from here.
pub const FAKE_BASE: u32 = 0xf000_0000;
const FAKE_SPACING: u32 = 0x1_0000;

/// A Rust model of a game function.
pub type Model = fn(&mut dyn World, u32, &[u32]) -> Res<u32>;

/// Which game functions the twin may run as Rust, and which for real.
pub trait Models {
    fn model(&self, f: u32) -> Option<Model>;
    /// Game functions that change nothing (they may run for real on the twin's behalf).
    fn pure(&self, f: u32) -> bool;
    /// Game functions whose effects lie outside what the twin compares (a sound played, a
    /// resource released): recorded, not made.
    fn recordable(&self, f: u32) -> bool;
}

/// The renderer's vtables: CAurGUIStringInternal, CAurGUIImageInternal.
pub const STRING_VTABLE: u32 = 0x0098_c0cc;
pub const IMAGE_VTABLE: u32 = 0x0098_c1fc;

/// Getter slots of the renderer's objects (the string's is SetPositionBoundingRect with
/// floats, a setter).
fn renderer_getter(vtable: u32, slot: u32) -> bool {
    match vtable {
        STRING_VTABLE => matches!(slot, 0x08 | 0x10 | 0x20 | 0x28 | 0x30 | 0x38 | 0x40 | 0x48 | 0x50 | 0x54 | 0x58 | 0x5c | 0x68 | 0x6c),
        IMAGE_VTABLE => matches!(slot, 0x0c | 0x10),
        _ => false,
    }
}

/// One call the twin recorded instead of making.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recorded {
    pub function: u32,
    pub this: u32,
    pub args: Vec<u32>,
}

/// A difference `compare` found: where, what the game left, what Rust wanted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diff {
    pub at: u32,
    pub game: Vec<u8>,
    pub rust: Vec<u8>,
    pub what: &'static str,
}

pub struct Overlay<'a> {
    base: &'a mut dyn World,
    models: &'a dyn Models,
    bytes: BTreeMap<u32, u8>,
    /// Fake allocations: start -> size.
    fakes: BTreeMap<u32, u32>,
    next_fake: u32,
    strings: HashMap<u32, Vec<u8>>,
    /// Renderer objects made by the twin (real; the caller deletes them afterwards).
    made: Vec<u32>,
    made_set: HashSet<u32>,
    /// The game's renderer objects the twin recorded a change to.
    dirty: HashSet<u32>,
    /// The game's renderer strings the twin's models changed or read.
    modelled: HashSet<u32>,
    /// Bytes of the twin's own allocations read before anything was written there: as fresh
    /// heap memory in the game, they hold whatever the heap held (the twin reads them as 0).
    undefined: HashSet<u32>,
    pub recorded: Vec<Recorded>,
    /// Calls the twin made, for the log.
    pub depth: u32,
    /// Rust's temporaries: real memory, read and written directly, never compared.
    scratch: Vec<(u32, u32)>,
}

impl<'a> Overlay<'a> {
    pub fn new(base: &'a mut dyn World, models: &'a dyn Models) -> Overlay<'a> {
        Overlay {
            base,
            models,
            bytes: BTreeMap::new(),
            fakes: BTreeMap::new(),
            // The first block a gap past the start, so that a read just before a fake block
            // (WrapStrings looks at the byte before a text that starts with a hyphen, as the
            // game reads its heap block's header) stays in fake memory.
            next_fake: FAKE_BASE + FAKE_SPACING,
            strings: HashMap::new(),
            made: Vec::new(),
            made_set: HashSet::new(),
            dirty: HashSet::new(),
            modelled: HashSet::new(),
            undefined: HashSet::new(),
            recorded: Vec::new(),
            depth: 0,
            scratch: Vec::new(),
        }
    }

    /// Whether `at` is in one of the twin's scratch blocks (and so read and written directly).
    fn in_scratch(&self, at: u32, len: usize) -> bool {
        self.scratch.iter().any(|&(start, size)| at >= start && at as u64 + len as u64 <= start as u64 + size as u64)
    }

    /// The renderer objects the twin made (to be deleted once the comparison is done).
    pub fn made(&self) -> &[u32] {
        &self.made
    }

    pub fn written(&self) -> usize {
        self.bytes.len()
    }

    fn is_fake(at: u32) -> bool {
        at >= FAKE_BASE
    }

    fn fake_alloc(&mut self, size: u32) -> Res<u32> {
        let at = self.next_fake;
        if at >= FAKE_BASE + 0x0f00_0000 || size > FAKE_SPACING * 64 {
            return Err(Stop::Declined("twin out of fake memory"));
        }
        self.next_fake += size.div_ceil(FAKE_SPACING).max(1) * FAKE_SPACING;
        self.fakes.insert(at, size);
        Ok(at)
    }

    /// A call made for real (on a renderer object): arguments pointing into twin objects
    /// (a colour, an out parameter) are copied out to scratch memory around the call, and
    /// what the call changed there copied back.
    fn call_real(&mut self, f: u32, conv: Conv, this: u32, args: &[u32]) -> Res<u32> {
        const SPAN: usize = 64;
        let mut args = args.to_vec();
        let mut copies = Vec::new();
        for (i, a) in args.iter_mut().enumerate() {
            // Inside one of the twin's allocations (a float or -1 can look fake).
            let inside = self.fakes.range(..=*a).next_back().is_some_and(|(&s, &z)| *a < s + z.max(1));
            if Self::is_fake(*a) && inside {
                let mut before = [0u8; SPAN];
                self.read(*a, &mut before)?;
                let real = self.scratch(SPAN as u32)?;
                self.write(real, &before)?;
                copies.push((i, *a, real, before));
                *a = real;
            }
        }
        let result = self.base.call(f, conv, this, &args)?;
        for (_, twin_at, real, before) in copies {
            let mut after = [0u8; SPAN];
            self.read(real, &mut after)?;
            for k in 0..SPAN {
                if after[k] != before[k] {
                    self.write(twin_at + k as u32, &after[k..k + 1])?;
                }
            }
        }
        Ok(result)
    }

    /// The twin's writes over `size` bytes at `at` dropped (and the CExoStrings it set there).
    fn drop_bytes(&mut self, at: u32, size: u32) {
        let end = at.saturating_add(size);
        let gone: Vec<u32> = self.bytes.range(at..end).map(|(&a, _)| a).collect();
        for a in gone {
            self.bytes.remove(&a);
        }
        self.strings.retain(|&s, _| !(at..end).contains(&s));
    }

    /// A game string the twin's models changed, deleted: the twin forgets its writes to the
    /// object, its text and its two lists' blocks (blocks the twin allocated go with them).
    fn forget_string(&mut self, this: u32) -> Res<()> {
        use crate::funcs::aurstring::s;
        let text = self.r32(this + s::TEXT)?;
        let mut len = 0u32;
        while text != 0 && self.r8(text.wrapping_add(len))? != 0 && len < 1 << 20 {
            len += 1;
        }
        let mut owned = vec![(text, len + 1)];
        for list in [s::WIDTHS, s::LENGTHS] {
            let data = self.r32(this + list)?;
            let cap = self.r32(this + list + 8)?;
            owned.push((data, cap.wrapping_mul(4)));
        }
        self.drop_bytes(this, s::SIZE);
        for (p, size) in owned {
            if p == 0 {
                continue;
            }
            if Self::is_fake(p) {
                if let Some(z) = self.fakes.remove(&p) {
                    self.drop_bytes(p, z.max(1));
                }
            } else {
                self.drop_bytes(p, size);
            }
        }
        Ok(())
    }

    /// Which slot of the renderer object's dispatch table `f` is.
    fn slot_of(&mut self, vtable: u32, f: u32) -> Res<Option<u32>> {
        for s in (0..0x80).step_by(4) {
            if self.r32(vtable + s)? == f {
                return Ok(Some(s));
            }
        }
        Ok(None)
    }

    /// The dispatch table of a renderer object at `this` (as the twin sees it), if it is one.
    fn renderer_vtable(&mut self, this: u32) -> Option<u32> {
        if this == 0 || Self::is_fake(this) {
            return None;
        }
        let vtable = self.r32(this).ok()?;
        (vtable == STRING_VTABLE || vtable == IMAGE_VTABLE).then_some(vtable)
    }

    /// Compares what the twin wrote with the game's memory after the game's own function ran.
    /// `game` reads the real memory.
    pub fn compare(&self, game: &mut dyn World) -> Vec<Diff> {
        self.compare_seeded(game, &[])
    }

    /// Whether `v` is one of the twin's fake allocations (a pointer only the twin has).
    pub fn is_fake_allocation(&self, v: u32) -> bool {
        self.fakes.contains_key(&v)
    }

    /// `compare`, with pairs (the twin's fake allocation, the game's object) known beforehand:
    /// the objects a call returned rather than stored.
    pub fn compare_seeded(&self, game: &mut dyn World, seeds: &[(u32, u32)]) -> Vec<Diff> {
        let mut diffs = Vec::new();
        // Fake allocation -> the real object the game stored where the twin stored the fake.
        let mut mapped: HashMap<u32, u32> = seeds.iter().copied().filter(|(f, _)| self.fakes.contains_key(f)).collect();
        let mut runs: Vec<(u32, Vec<u8>)> = Vec::new();
        for (&at, &b) in &self.bytes {
            match runs.last_mut() {
                Some((start, run)) if *start + run.len() as u32 == at => run.push(b),
                _ => runs.push((at, vec![b])),
            }
        }
        // Real addresses first; fake ones once their real counterpart is known.
        let mut pending: Vec<(u32, Vec<u8>)> = Vec::new();
        for (start, run) in runs {
            if Self::is_fake(start) {
                pending.push((start, run));
            } else {
                self.compare_run(game, start, start, &run, &mut mapped, &mut diffs);
            }
        }
        // Fake objects, as far as their pointers were found (objects pointing at objects).
        let mut progress = true;
        while progress && !pending.is_empty() {
            progress = false;
            let mut left = Vec::new();
            for (start, run) in pending {
                match self.real_of(start, &mapped) {
                    Some(real) => {
                        self.compare_run(game, start, real, &run, &mut mapped, &mut diffs);
                        progress = true;
                    }
                    None => left.push((start, run)),
                }
            }
            pending = left;
        }
        for (start, run) in pending {
            diffs.push(Diff { at: start, game: Vec::new(), rust: run, what: "twin object the game has no counterpart of" });
        }
        for (&at, text) in &self.strings {
            if self.in_scratch(at, 8) {
                // The twin's own temporaries.
                continue;
            }
            let real = if Self::is_fake(at) { self.real_of(at, &mapped) } else { Some(at) };
            let Some(real) = real else {
                diffs.push(Diff { at, game: Vec::new(), rust: text.clone(), what: "string in a twin object the game has no counterpart of" });
                continue;
            };
            match game.exo_get(real) {
                Ok(t) if &t == text => {}
                Ok(t) => diffs.push(Diff { at: real, game: t, rust: text.clone(), what: "string" }),
                Err(_) => diffs.push(Diff { at: real, game: Vec::new(), rust: text.clone(), what: "unreadable string" }),
            }
        }
        diffs
    }

    /// The real address of a twin address inside a fake allocation, once mapped.
    fn real_of(&self, at: u32, mapped: &HashMap<u32, u32>) -> Option<u32> {
        let (&start, _) = self.fakes.range(..=at).next_back()?;
        mapped.get(&start).map(|&real| real.wrapping_add(at - start))
    }

    #[allow(clippy::too_many_arguments)]
    fn compare_run(&self, game: &mut dyn World, twin_at: u32, real_at: u32, run: &[u8], mapped: &mut HashMap<u32, u32>, diffs: &mut Vec<Diff>) {
        let mut actual = vec![0u8; run.len()];
        // The game stored one of the twin's fake addresses: it never had memory there.
        if Self::is_fake(real_at) {
            diffs.push(Diff { at: twin_at, game: real_at.to_le_bytes().to_vec(), rust: run.to_vec(), what: "fake address in the game's memory" });
            return;
        }
        if game.read(real_at, &mut actual).is_err() {
            diffs.push(Diff { at: real_at, game: Vec::new(), rust: run.to_vec(), what: "unreadable" });
            return;
        }
        let mut i = 0;
        while i < run.len() {
            // A CExoString the twin set: compared as text below, not as its buffer pointer.
            if self.strings.contains_key(&(twin_at + i as u32)) {
                i += 8;
                continue;
            }
            // A fake pointer the twin stored: the game must have stored a real one there.
            if i + 4 <= run.len() && (twin_at + i as u32).is_multiple_of(4) {
                let word = u32::from_le_bytes(run[i..i + 4].try_into().unwrap());
                // A pointer to a fake allocation or into one (an object's own member).
                let inside = self.fakes.range(..=word).next_back().filter(|(s, z)| word < **s + (**z).max(1)).map(|(s, _)| *s);
                if inside.is_some() || self.made_set.contains(&word) {
                    let real = u32::from_le_bytes(actual[i..i + 4].try_into().unwrap());
                    if real == 0 {
                        diffs.push(Diff { at: real_at + i as u32, game: actual[i..i + 4].to_vec(), rust: run[i..i + 4].to_vec(), what: "pointer (null in the game)" });
                    } else if let Some(start) = inside {
                        let offset = word - start;
                        match mapped.get(&start) {
                            Some(&r) if r.wrapping_add(offset) != real => {
                                diffs.push(Diff { at: real_at + i as u32, game: actual[i..i + 4].to_vec(), rust: run[i..i + 4].to_vec(), what: "pointer (to another object in the game)" });
                            }
                            Some(_) => {}
                            None => {
                                mapped.insert(start, real.wrapping_sub(offset));
                            }
                        }
                    }
                    i += 4;
                    continue;
                }
            }
            // A byte of a fresh allocation the twin read before writing (a bitfield set by
            // read-modify-write, as the game's constructors set flags): the game's holds the
            // heap's leftover bits too, so the twin's bits need only be among the game's.
            if run[i] != actual[i] && self.undefined.contains(&(twin_at + i as u32)) && run[i] & !actual[i] == 0 {
                i += 1;
                continue;
            }
            if run[i] != actual[i] {
                // Report the whole aligned word around the first differing byte.
                let w = (i as u32 + twin_at) & !3;
                let from = (w.wrapping_sub(twin_at) as usize).min(i);
                let to = (from + 4).min(run.len());
                diffs.push(Diff { at: real_at + from as u32, game: actual[from..to].to_vec(), rust: run[from..to].to_vec(), what: "bytes" });
                i = to;
                continue;
            }
            i += 1;
        }
    }
}

impl World for Overlay<'_> {
    fn read(&mut self, at: u32, out: &mut [u8]) -> Res<()> {
        if self.in_scratch(at, out.len()) {
            return self.base.read(at, out);
        }
        let end = at.wrapping_add(out.len() as u32);
        let any = end > at && self.bytes.range(at..end).next().is_some();
        if Self::is_fake(at) {
            for (i, b) in out.iter_mut().enumerate() {
                let a = at + i as u32;
                *b = match self.bytes.get(&a) {
                    Some(&v) => v,
                    None => {
                        self.undefined.insert(a);
                        0
                    }
                };
            }
            return Ok(());
        }
        self.base.read(at, out)?;
        if any {
            for (i, b) in out.iter_mut().enumerate() {
                if let Some(&v) = self.bytes.get(&(at + i as u32)) {
                    *b = v;
                }
            }
        }
        Ok(())
    }

    fn write(&mut self, at: u32, data: &[u8]) -> Res<()> {
        if at == 0 {
            return Err(Stop::Fault(0));
        }
        if self.in_scratch(at, data.len()) {
            return self.base.write(at, data);
        }
        for (i, &b) in data.iter().enumerate() {
            self.bytes.insert(at.wrapping_add(i as u32), b);
        }
        // A CExoString the twin set and code then overwrote (a constructor clearing it): its
        // recorded text is gone.
        let end = at.wrapping_add(data.len() as u32);
        if !self.strings.is_empty() && end > at {
            self.strings.retain(|&s, _| !(s < end && s.wrapping_add(8) > at));
        }
        Ok(())
    }

    fn call(&mut self, f: u32, conv: Conv, this: u32, args: &[u32]) -> Res<u32> {
        // A renderer object the twin made (for real) takes every call for real, whichever
        // renderer made it (the game's, or a standalone world's).
        if conv == Conv::This && self.made_set.contains(&this) {
            if let Some(vtable) = self.renderer_vtable(this)
                && self.slot_of(vtable, f)? == Some(addr::gui_image::DELETE)
            {
                // A twin-made object deleted by the twin: forget it (it's freed for real).
                self.made_set.remove(&this);
                self.made.retain(|&m| m != this);
            }
            return self.call_real(f, conv, this, args);
        }
        if conv == Conv::This
            && let Some(vtable) = self.renderer_vtable(this)
        {
            let Some(slot) = self.slot_of(vtable, f)? else { return Err(Stop::Unmodelled(f)) };
            // The game's string: what Rust models runs on the twin (its getters then answer
            // after the twin's own changes), unless a change the twin only recorded came first.
            if vtable == STRING_VTABLE
                && !self.dirty.contains(&this)
                && let Some(model) = self.models.model(f)
            {
                self.modelled.insert(this);
                self.depth += 1;
                let result = model(self, this, args);
                self.depth -= 1;
                return result;
            }
            if renderer_getter(vtable, slot) {
                if self.dirty.contains(&this) {
                    return Err(Stop::Declined("getter on a renderer object the twin changed"));
                }
                return self.call_real(f, conv, this, args);
            }
            if self.modelled.contains(&this) {
                if slot == addr::gui_image::DELETE {
                    // Deleted (by the game, for real, in its own run): what the twin's models
                    // wrote to it and the blocks it owns isn't compared with the heap's memory.
                    self.forget_string(this)?;
                    self.modelled.remove(&this);
                    self.dirty.insert(this);
                    self.recorded.push(Recorded { function: f, this, args: args.to_vec() });
                    return Ok(0);
                }
                // The twin's models already changed it: what this call does to it can't be
                // followed (a new font, a draw's lazy widths).
                return Err(Stop::Declined("a call Rust doesn't model on a renderer string the twin changed"));
            }
            self.dirty.insert(this);
            self.recorded.push(Recorded { function: f, this, args: args.to_vec() });
            return Ok(0);
        }
        if let Some(model) = self.models.model(f) {
            self.depth += 1;
            let result = model(self, this, args);
            self.depth -= 1;
            return result;
        }
        match f {
            addr::NEW_GUI_STRING | addr::NEW_GUI_IMAGE => {
                // Made for real: the twin's own object, which takes every call for real. A
                // colour in a twin object is copied out for it.
                let mut args = args.to_vec();
                if f == addr::NEW_GUI_STRING && args.len() > 2 && Self::is_fake(args[2]) {
                    let colour: [u8; 12] = self.rbytes(args[2])?;
                    let real = self.scratch(12)?;
                    self.write(real, &colour)?;
                    args[2] = real;
                }
                let made = self.base.call(f, conv, this, &args)?;
                if made != 0 {
                    self.made.push(made);
                    self.made_set.insert(made);
                }
                Ok(made)
            }
            addr::OPERATOR_NEW => self.fake_alloc(args.first().copied().unwrap_or(0)),
            addr::OPERATOR_DELETE => {
                let p = args.first().copied().unwrap_or(0);
                self.recorded.push(Recorded { function: f, this, args: args.to_vec() });
                if Self::is_fake(p)
                    && let Some(size) = self.fakes.remove(&p)
                {
                    // Freed: what the twin wrote there is gone (and has no counterpart).
                    let end = p + size.max(1);
                    let gone: Vec<u32> = self.bytes.range(p..end).map(|(&at, _)| at).collect();
                    for at in gone {
                        self.bytes.remove(&at);
                    }
                    self.strings.retain(|&at, _| !(p..end).contains(&at));
                }
                Ok(0)
            }
            _ if self.models.pure(f) => self.base.call(f, conv, this, args),
            _ if self.models.recordable(f) => {
                self.recorded.push(Recorded { function: f, this, args: args.to_vec() });
                Ok(0)
            }
            _ => Err(Stop::Unmodelled(f)),
        }
    }

    fn gff_top(&mut self, gff: u32) -> Res<Option<u32>> {
        self.base.gff_top(gff)
    }
    fn gff_struct(&mut self, gff: u32, s: u32, label: &[u8]) -> Res<Option<u32>> {
        self.base.gff_struct(gff, s, label)
    }
    fn gff_list(&mut self, gff: u32, s: u32, label: &[u8]) -> Res<Option<GffList>> {
        self.base.gff_list(gff, s, label)
    }
    fn gff_list_count(&mut self, gff: u32, list: &GffList) -> Res<u32> {
        self.base.gff_list_count(gff, list)
    }
    fn gff_list_element(&mut self, gff: u32, list: &GffList, index: u32) -> Res<Option<u32>> {
        self.base.gff_list_element(gff, list, index)
    }
    fn gff_scalar(&mut self, gff: u32, s: u32, label: &[u8], kind: u32) -> Res<Option<u32>> {
        self.base.gff_scalar(gff, s, label, kind)
    }
    fn gff_resref(&mut self, gff: u32, s: u32, label: &[u8]) -> Res<Option<[u8; 16]>> {
        self.base.gff_resref(gff, s, label)
    }
    fn gff_string(&mut self, gff: u32, s: u32, label: &[u8]) -> Res<Option<Vec<u8>>> {
        self.base.gff_string(gff, s, label)
    }
    fn gff_vector(&mut self, gff: u32, s: u32, label: &[u8]) -> Res<Option<[u32; 3]>> {
        self.base.gff_vector(gff, s, label)
    }

    fn exo_set(&mut self, at: u32, text: Option<&[u8]>) -> Res<()> {
        let text = text.unwrap_or_default();
        let end = text.iter().position(|&b| b == 0).unwrap_or(text.len());
        self.strings.insert(at, text[..end].to_vec());
        Ok(())
    }

    fn exo_init(&mut self, at: u32, text: &[u8]) -> Res<()> {
        self.exo_set(at, Some(text))
    }

    fn exo_drop(&mut self, at: u32) -> Res<()> {
        // Only the twin's own temporaries are dropped by Rust; they never reach the game.
        self.strings.remove(&at);
        Ok(())
    }

    fn exo_get(&mut self, at: u32) -> Res<Vec<u8>> {
        if let Some(text) = self.strings.get(&at) {
            return Ok(text.clone());
        }
        if Self::is_fake(at) {
            // A CExoString in a twin object the twin never set: as constructed, empty.
            return Ok(Vec::new());
        }
        let text = self.r32(at)?;
        if text == 0 {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        loop {
            let b = self.r8(text.wrapping_add(out.len() as u32))?;
            if b == 0 {
                return Ok(out);
            }
            out.push(b);
            if out.len() > 1 << 20 {
                return Err(Stop::Declined("runaway string"));
            }
        }
    }

    fn tlk(&mut self, strref: u32) -> Res<Vec<u8>> {
        self.base.tlk(strref)
    }

    fn alloc(&mut self, size: u32) -> Res<u32> {
        self.fake_alloc(size)
    }

    fn freed(&mut self, at: u32, size: u32) {
        // A real block the code frees (a CExoArrayList grown into a new one): the game's memory
        // there is the heap's afterwards, so what the twin wrote there isn't compared.
        if Self::is_fake(at) || size == 0 {
            return;
        }
        let end = at.saturating_add(size);
        let gone: Vec<u32> = self.bytes.range(at..end).map(|(&a, _)| a).collect();
        for a in gone {
            self.bytes.remove(&a);
        }
        self.strings.retain(|&s, _| !(at..end).contains(&s));
    }

    fn scratch(&mut self, size: u32) -> Res<u32> {
        // The base world's own temporaries (the game's memory under Native, alive as long as
        // it is): real, so the calls the twin makes for real can use them.
        let at = self.base.scratch(size)?;
        self.scratch.push((at, size.max(1)));
        Ok(at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::funcs::{self, Table};
    use crate::mem::{Font, Host, MemWorld};
    use crate::obj::text;

    struct NoHost;

    impl Host for NoHost {
        fn gui(&mut self, _: &str) -> Option<Vec<u8>> {
            None
        }
        fn tlk(&mut self, _: u32) -> Vec<u8> {
            Vec::new()
        }
        fn texture_size(&mut self, _: &str) -> Option<(u32, u32)> {
            None
        }
        fn font(&mut self, _: &str) -> Option<Font> {
            None
        }
    }

    /// Fresh heap memory as the game's operator new hands it out: whatever was there before
    /// (here GFF field labels, as in the crashed session's objects).
    fn dirty_block(w: &mut MemWorld<NoHost>, size: u32) -> u32 {
        let at = w.alloc(size).expect("alloc");
        let junk: Vec<u8> = b"ALPHCORNEDGEFILL".iter().copied().cycle().take(size as usize).collect();
        w.write(at, &junk).expect("junk");
        at
    }

    #[test]
    fn a_text_built_on_dirty_memory_reads_its_string_through_the_twin() {
        let mut base = MemWorld::new(NoHost, 800, 600).expect("world");
        let t = dirty_block(&mut base, text::SIZE);
        let table = Table;
        let mut twin = Overlay::new(&mut base, &table);
        let ctor = funcs::find(0x0041_71a0).expect("CSWGuiText::CSWGuiText");
        assert_eq!((ctor.run)(&mut twin, t, &[]), Ok(t));
        assert_eq!(twin.exo_get(t + text::PARAMS).expect("text"), b"");
    }

    /// A CExoString the twin set, then cleared by raw writes, reads as cleared.
    #[test]
    fn raw_writes_over_a_string_drop_its_text() {
        let mut base = MemWorld::new(NoHost, 800, 600).expect("world");
        let at = dirty_block(&mut base, 16);
        let table = Table;
        let mut twin = Overlay::new(&mut base, &table);
        twin.exo_set(at, Some(b"hello")).expect("set");
        assert_eq!(twin.exo_get(at).expect("get"), b"hello");
        twin.write(at, &[0u8; 8]).expect("clear");
        assert_eq!(twin.exo_get(at).expect("get"), b"");
    }

    /// A real block the code frees (a CExoArrayList grown into a new one): what the twin wrote
    /// there isn't compared with what the heap put there afterwards.
    #[test]
    fn writes_to_a_freed_block_are_forgotten() {
        let mut base = MemWorld::new(NoHost, 800, 600).expect("world");
        let block = base.alloc(16).expect("block");
        let table = Table;
        let mut twin = Overlay::new(&mut base, &table);
        twin.w32(block + 4, 0).expect("entry");
        let mut game = MemWorld::new(NoHost, 800, 600).expect("world");
        assert_eq!(game.alloc(16).expect("block"), block);
        game.w32(block + 4, 4).expect("reused");
        assert_eq!(twin.compare(&mut game).len(), 1);
        twin.freed(block, 16);
        assert_eq!(twin.compare(&mut game), Vec::new());
    }

    /// A bitfield set by read-modify-write in an object the twin allocated (the PROTOITEM's
    /// flags in the load-by-tag difference): the game's copy keeps the heap's leftover bits.
    #[test]
    fn fresh_allocations_compare_the_bits_the_code_set() {
        let mut base = MemWorld::new(NoHost, 800, 600).expect("world");
        let slot = base.alloc(4).expect("slot");
        let table = Table;
        let mut twin = Overlay::new(&mut base, &table);
        let fake = twin.ccall(addr::OPERATOR_NEW, &[8]).expect("new");
        twin.wbits(fake, 3, 2).expect("flags");
        twin.wbits(fake + 4, 0x3f, 0x12).expect("alignment");
        twin.w32(slot, fake).expect("pointer");
        // The game's run, in its own memory: the same object with garbage around the bits.
        let mut game = MemWorld::new(NoHost, 800, 600).expect("world");
        assert_eq!(game.alloc(4).expect("slot"), slot);
        let real = dirty_block(&mut game, 8);
        game.w32(real, 0x2c6d_6562).expect("flags");
        game.w32(real + 4, 0x6574_6912).expect("alignment");
        game.w32(slot, real).expect("pointer");
        assert_eq!(twin.compare(&mut game), Vec::new());
        // A bit the twin set that the game's object lacks is still a difference.
        game.w32(real, 0x2c6d_6561).expect("flags");
        assert_eq!(twin.compare(&mut game).len(), 1);
    }
}
