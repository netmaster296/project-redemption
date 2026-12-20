//! The panel's own fields (the step counter) live in the host while the standalone flow runs; the viewer keeps its own state.
//! The panel's dispatch table store is not made: the viewer's panels are CSWGuiPanels whose functions tsl-gui models.

use std::collections::HashMap;

use tsl_gui::mem::MemWorld;
use tsl_gui::obj::panel;
use tsl_gui::snapshot::Class;
use tsl_gui::world::{Mem, World};
use tsl_net::client::world_host::{Arg, Recording, VIRTUAL, WorldHost};
use tsl_render::chargen_panels::{self as panels, callee as c, ctor};

use crate::gui::ResHost;

/// Where a lift sees the panel object (outside the GUI world's heap 0x20000000..0x50000000, its scratch
/// 0x60000000..0x70000000 and the image's range).
pub const BASE: u32 = 0x7800_0000;
/// The panels are smaller than this.
const SPAN: u32 = 0x10_000;

/// A panel's members: (offset, size, tag), from its standalone constructor's run over a recording (the member
/// constructors' and the vector constructor's `this`, the loads' tags).
pub fn members(r: &Recording) -> Vec<(u32, u32, String)> {
    let int = |a: &Arg| if let Arg::Int(v) = a { *v } else { 0 };
    let mut sizes: Vec<(u32, u32)> = Vec::new();
    for (f, this, args) in &r.calls {
        let size = match *f {
            ctor::LABEL => Class::Label.size(),
            ctor::BUTTON => Class::Button.size(),
            ctor::LISTBOX => Class::ListBox.size(),
            ctor::CONTROL => Class::Control.size(),
            ctor::VECTOR_CTOR => {
                let (at, size, n) = (int(&args[0]), int(&args[1]), int(&args[2]));
                for k in 0..n {
                    sizes.push((at.wrapping_sub(BASE) + k * size, size));
                }
                continue;
            }
            _ => continue,
        };
        sizes.push((this.wrapping_sub(BASE), size));
    }
    let mut out = Vec::new();
    for (f, _, args) in &r.calls {
        if *f == ctor::LOAD
            && let (Arg::Int(at), Arg::Text(tag)) = (&args[0], &args[1])
        {
            let off = at.wrapping_sub(BASE);
            let size = sizes.iter().find(|s| s.0 == off).map_or(0x60, |s| s.1);
            out.push((off, size, String::from_utf8_lossy(tag).into_owned()));
        }
    }
    out
}

/// The members of one of the standalone constructors' panels.
pub fn members_of(which: Panel) -> Vec<(u32, u32, String)> {
    let mut r = Recording::new();
    match which {
        Panel::Custom => {
            panels::custom_ctor(&mut r, BASE, 0, 0);
        }
        Panel::Quick => {
            panels::quick_ctor(&mut r, BASE, 0, 0);
        }
        Panel::QuickOrCustom => {
            panels::qorc_ctor(&mut r, BASE, 0, 0);
        }
    }
    members(&r)
}

/// The standalone constructors' panels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Custom,
    Quick,
    QuickOrCustom,
}

/// The functions the host runs through tsl-gui's models (the rest are requests).
const FRAMEWORK: [u32; 9] = [c::SET_COLOR, c::SET_TEXT, c::SET_STRREF, c::SET_FILL, c::LIST_CLEAR, c::LIST_SET_ITEMS, c::LIST_SELECT, c::LINE_HEIGHT, ctor::SET_PULSING];

/// The colour globals the panels set, as the static initializers leave them (gui_colours.rs).
const COLOURS: [u32; 4] = [panels::LIGHT, panels::DARK, panels::NORMAL, panels::GREY];

pub struct LiftHost<'a> {
    pub w: &'a mut MemWorld<ResHost>,
    /// The viewer's panel (the CSWGuiPanel part of the object).
    panel: u32,
    /// (offset, size, the viewer's control).
    map: Vec<(u32, u32, u32)>,
    /// The panel's own fields while the lift runs.
    fields: HashMap<u32, u8>,
    /// Globals the GUI world lacks: the class selection's table, by byte.
    globals: HashMap<u32, u8>,
    /// The calls outside the framework, in order: (function, `this` as the lift gave it, arguments).
    pub requests: Vec<(u32, u32, Vec<Arg>)>,
    /// A framework call the GUI world could not run (the first).
    pub failed: Option<String>,
}

impl<'a> LiftHost<'a> {
    /// The host over `panel`, the members (offset, size, tag) mapped to the controls `control` names (None: not up).
    pub fn new(w: &'a mut MemWorld<ResHost>, panel: u32, members: &[(u32, u32, String)], control: impl Fn(&str) -> Option<u32>) -> LiftHost<'a> {
        let map = members.iter().filter_map(|(off, size, tag)| control(tag).map(|c| (*off, *size, c))).collect();
        let mut h = LiftHost { w, panel, map, fields: HashMap::new(), globals: HashMap::new(), requests: Vec::new(), failed: None };
        // the layout's height the GUI scales by (a static the viewer's GUI world does not hold).
        for (k, b) in 600u32.to_le_bytes().into_iter().enumerate() {
            h.globals.insert(panels::GUI_LINES + k as u32, b);
        }
        for g in COLOURS {
            if let Some(rgb) = tsl_render::gui_colours::by_global(g) {
                for (i, v) in rgb.iter().enumerate() {
                    let _ = h.w.wf32(g + 4 * i as u32, *v);
                }
            }
        }
        h
    }

    /// A member the constructor makes without a tag (the quick or custom panel's description label) mapped too.
    pub fn with_member(mut self, off: u32, size: u32, control: Option<u32>) -> LiftHost<'a> {
        if let Some(c) = control {
            self.map.push((off, size, c));
        }
        self
    }

    /// The class selection's table as tsl-world's SLOTS.
    pub fn with_slots(mut self) -> LiftHost<'a> {
        for (i, s) in tsl_world::chargen::SLOTS.iter().enumerate() {
            let at = panels::SLOTS + 8 * i as u32;
            self.globals.insert(at, s.class);
            self.globals.insert(at + 1, s.gender);
            for (k, b) in s.description.to_le_bytes().into_iter().enumerate() {
                self.globals.insert(at + 4 + k as u32, b);
            }
        }
        self
    }

    /// Where an address the lift uses is in the viewer: a member's control, the panel, or (None) the panel's own
    /// field.
    fn place(&self, at: u32) -> Option<u32> {
        if !(BASE..BASE + SPAN).contains(&at) {
            return Some(at);
        }
        let off = at - BASE;
        if let Some(&(o, _, c)) = self.map.iter().find(|&&(o, size, _)| (o..o + size).contains(&off)) {
            return Some(c + (off - o));
        }
        (off < panel::SIZE).then(|| self.panel + off)
    }

    fn arg(&mut self, a: &Arg) -> u32 {
        match a {
            Arg::Int(v) => self.place(*v).unwrap_or(*v),
            Arg::Text(t) => {
                let at = self.w.scratch(8).unwrap_or(0);
                let _ = self.w.exo_init(at, t);
                at
            }
            Arg::ResRef(r) => {
                let at = self.w.scratch(16).unwrap_or(0);
                let _ = self.w.write(at, r);
                at
            }
            Arg::Floats(v) => {
                // An array the callee reads: its DWORDs that point into the standalone flow's panel (the list box's items
                // array) are the viewer's controls (a float's bits are never in BASE's span: 1e34).
                let at = self.w.scratch(4 * v.len().max(1) as u32).unwrap_or(0);
                for (i, x) in v.iter().enumerate() {
                    let x = if (BASE..BASE + SPAN).contains(x) { self.place(*x).unwrap_or(*x) } else { *x };
                    let _ = self.w.w32(at + 4 * i as u32, x);
                }
                at
            }
            Arg::Local => self.w.scratch(16).unwrap_or(0),
        }
    }

    fn run(&mut self, f: u32, this: u32, args: &[Arg]) -> u32 {
        let target = self.place(this).unwrap_or(this);
        let raw: Vec<u32> = args.iter().map(|a| self.arg(a)).collect();
        let result = if f & VIRTUAL != 0 { self.w.vcall(target, f & !VIRTUAL, &raw) } else { self.w.tcall(f, target, &raw) };
        self.w.reset_scratch();
        match result {
            Ok(v) => v,
            Err(e) => {
                self.failed.get_or_insert_with(|| format!("{f:#x} on {target:#x}: {e}"));
                0
            }
        }
    }
}

impl WorldHost for LiftHost<'_> {
    fn read(&mut self, at: u32) -> u32 {
        u32::from_le_bytes([0, 1, 2, 3].map(|i| self.read_byte(at.wrapping_add(i))))
    }
    fn read_word(&mut self, at: u32) -> u16 {
        u16::from_le_bytes([self.read_byte(at), self.read_byte(at.wrapping_add(1))])
    }
    fn read_byte(&mut self, at: u32) -> u8 {
        if let Some(&b) = self.globals.get(&at) {
            return b;
        }
        match self.place(at) {
            Some(a) => self.w.r8(a).unwrap_or(0),
            None => self.fields.get(&at).copied().unwrap_or(0),
        }
    }
    fn write(&mut self, at: u32, value: u32) {
        for (i, b) in value.to_le_bytes().into_iter().enumerate() {
            self.write_byte(at.wrapping_add(i as u32), b);
        }
    }
    fn write_word(&mut self, at: u32, value: u16) {
        for (i, b) in value.to_le_bytes().into_iter().enumerate() {
            self.write_byte(at.wrapping_add(i as u32), b);
        }
    }
    fn write_byte(&mut self, at: u32, value: u8) {
        // The panel's dispatch table stays the viewer's CSWGuiPanel's.
        if (BASE..BASE + 4).contains(&at) {
            return;
        }
        match self.place(at) {
            Some(a) => {
                let _ = self.w.w8(a, value);
            }
            None => {
                self.fields.insert(at, value);
            }
        }
    }
    fn text(&mut self, at: u32) -> Vec<u8> {
        match self.place(at) {
            Some(a) => self.w.exo_get(a).unwrap_or_default(),
            None => Vec::new(),
        }
    }
    fn set_text(&mut self, at: u32, text: &[u8]) {
        if let Some(a) = self.place(at) {
            let _ = self.w.exo_init(a, text);
        }
    }
    fn call(&mut self, f: u32, this: u32, args: &[Arg]) -> u32 {
        if f & VIRTUAL != 0 || FRAMEWORK.contains(&f) {
            return self.run(f, this, args);
        }
        // CClientExoApp::GetSWGuiManager: the viewer's manager.
        if f == ctor::GUI_MANAGER {
            return self.w.manager;
        }
        self.requests.push((f, this, args.to_vec()));
        0
    }
    fn call_float(&mut self, f: u32, this: u32, args: &[Arg]) -> f32 {
        self.requests.push((f, this, args.to_vec()));
        0.0
    }
    fn call_string(&mut self, f: u32, this: u32, args: &[Arg]) -> (u32, Vec<u8>) {
        let int = |i: usize| if let Some(Arg::Int(v)) = args.get(i) { *v } else { 0 };
        match f {
            c::FETCH => (1, self.w.host.talk(int(0))),
            c::SIMPLE_STRING => (0, self.w.host.talk(int(1))),
            _ => {
                self.requests.push((f, this, args.to_vec()));
                (0, Vec::new())
            }
        }
    }
    fn message(&mut self) -> u32 {
        0
    }
    fn call_out(&mut self, f: u32, this: u32, args: &[Arg], _local: &mut u32) -> u32 {
        self.requests.push((f, this, args.to_vec()));
        0
    }
    fn call_resref(&mut self, f: u32, this: u32, args: &[Arg]) -> (u32, [u8; 16]) {
        self.requests.push((f, this, args.to_vec()));
        (0, [0; 16])
    }
    fn loc_text(&mut self, _loc: &tsl_net::loc::LocWire) -> Vec<u8> {
        Vec::new()
    }
}
