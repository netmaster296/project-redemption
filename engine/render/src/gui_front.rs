//! The title menu's own screens (the Music chooser, the credits, the tutorial help windows)
//! as the viewer's `Gui` holds them: one `Front` at a time over the plain panels. Each screen's
//! logic is its own module (gui_titlemusic.rs, gui_credits.rs, gui_tutorial.rs); this is the glue
//! gui.rs calls (a click, an input event, a frame).

use tsl_gui::mem::MemWorld;
use tsl_gui::world::Res;

use crate::gui::{Controls, ResHost};

pub enum Front {
    Music(Box<crate::gui_titlemusic::Screen>),
    Credits(Box<crate::gui_credits::Screen>),
    /// The developer debug menus (gui_debug.rs), behind the developer switch.
    Debug(Box<crate::gui_debug::Screen>),
}

impl Front {
    pub fn panels(&self) -> Vec<u32> {
        match self {
            Front::Music(m) => m.panels(),
            Front::Credits(m) => m.panels(),
            Front::Debug(m) => m.panels(),
        }
    }

    /// The arrow keys are input events for this screen (its list box moves and its counters follow).
    pub fn takes_arrows(&self) -> bool {
        matches!(self, Front::Debug(_))
    }

    /// A module the screen asked to start (the Load Module menu's warp).
    pub fn take_module_start(&mut self) -> Option<String> {
        match self {
            Front::Debug(m) => m.module_start.take(),
            _ => None,
        }
    }

    pub fn controls(&self) -> Controls {
        match self {
            Front::Music(m) => m.controls(),
            Front::Credits(m) => m.controls(),
            Front::Debug(m) => m.controls(),
        }
    }

    /// A control released.
    pub fn clicked(&mut self, w: &mut MemWorld<ResHost>, c: u32) -> Res<()> {
        match self {
            Front::Music(m) => m.clicked(w, c),
            Front::Credits(m) => m.clicked(w, c),
            Front::Debug(m) => m.clicked(w, c),
        }
    }

    /// An input event of the game's numbering (0x28 back, 0x27 accept, ...).
    pub fn event(&mut self, w: &mut MemWorld<ResHost>, event: u32) -> Res<()> {
        match self {
            Front::Music(m) => m.event(w, event),
            Front::Credits(m) => m.event(w, event),
            Front::Debug(m) => m.event(w, event),
        }
    }

    /// Once a frame of `dt` seconds.
    pub fn frame(&mut self, w: &mut MemWorld<ResHost>, dt: f32) -> Res<()> {
        match self {
            Front::Music(m) => m.frame(w),
            Front::Credits(m) => m.frame(w, dt),
            Front::Debug(m) => m.frame(w),
        }
    }

    /// The lines the screen has to print.
    pub fn take_log(&mut self) -> Vec<String> {
        match self {
            Front::Music(m) => std::mem::take(&mut m.log),
            Front::Credits(m) => std::mem::take(&mut m.log),
            Front::Debug(m) => std::mem::take(&mut m.log),
        }
    }

    /// The screen has closed.
    pub fn closed(&self) -> bool {
        match self {
            Front::Music(m) => m.closed,
            Front::Credits(m) => m.closed,
            Front::Debug(m) => m.closed,
        }
    }
}
