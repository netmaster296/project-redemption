//! The options as the main menu has them (`redemption --gui mainmenu`, its Options button, and
//! `--gui optionsmain`): CSWGuiOptionsMain (gui_optscreens.rs) added over the main menu and the
//! screens it opens stacked above each other. The in-game menu keeps the same stack in
//! gui_menu.rs, with the simulation that menu needs; here there is none, so the screens run on
//! `OCtx` alone.

use tsl_gui::mem::MemWorld;
use tsl_gui::world::{Mem, Res};

use crate::client_options::{self, ClientOptions};
use crate::gui::ResHost;
use crate::gui_menu::{self, Act, Request};
use crate::gui_options::{Kind, OCtx, OptScreen};

pub struct MainOptions {
    stack: Vec<Box<dyn OptScreen>>,
    pub options: ClientOptions,
    /// The ini the options are written to (None: kept for the session).
    pub ini: Option<std::path::PathBuf>,
    tables: crate::menu_data::Tables,
    pub log: Vec<String>,
    requests: Vec<Request>,
    hover: u32,
    /// The Main screen was closed: the main menu has the input again.
    pub closed: bool,
    /// The renderer, sound and font state the setters' calls set (options_effects.rs).
    pub applied: crate::options_effects::Applied,
    /// The display the Resolution screen's OK chose, for the window to take.
    pub display: Option<client_options::Display>,
}

impl MainOptions {
    pub fn new(options: ClientOptions, ini: Option<std::path::PathBuf>) -> MainOptions {
        MainOptions { stack: Vec::new(), options, ini, tables: Default::default(), log: Vec::new(), requests: Vec::new(), hover: 0, closed: false, applied: Default::default(), display: None }
    }

    fn cx(&mut self) -> OCtx<'_> {
        OCtx { tables: &mut self.tables, log: &mut self.log, requests: &mut self.requests, options: &mut self.options }
    }

    /// The main menu's BTN_OPTIONS: CSWGuiOptionsMain built and added.
    pub fn open(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        self.closed = false;
        self.push(w, Kind::Main)
    }

    /// The main menu's Co-op: its screen alone on the stack (coop_menu.rs).
    pub fn open_coop(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        self.closed = false;
        let mut s: Box<dyn OptScreen> = Box::new(crate::coop_menu::CoopScreen::new(w)?);
        let m = w.manager;
        w.tcall(gui_menu::F_ADD_PANEL, m, &[s.panel().panel, 2, 1])?;
        w.reset_scratch();
        self.hover = 0;
        s.opened(w, &mut self.cx())?;
        self.stack.push(s);
        self.process();
        Ok(())
    }

    /// A key for the top screen's text field; true when taken.
    pub fn text_key(&mut self, w: &mut MemWorld<ResHost>, key: winit::keyboard::KeyCode) -> Res<bool> {
        let Some(mut s) = self.stack.pop() else { return Ok(false) };
        let r = s.text_key(w, &mut self.cx(), key);
        self.stack.push(s);
        self.process();
        r
    }

    /// A screen built (the Graphics screen with 0: its Resolution button works), added modally
    /// and filled.
    pub fn push(&mut self, w: &mut MemWorld<ResHost>, kind: Kind) -> Res<()> {
        let mut s = crate::gui_options::make(w, kind, false)?;
        let m = w.manager;
        w.tcall(gui_menu::F_ADD_PANEL, m, &[s.panel().panel, 2, 1])?;
        w.reset_scratch();
        self.hover = 0;
        s.opened(w, &mut self.cx())?;
        self.stack.push(s);
        self.process();
        Ok(())
    }

    /// The screen on top away; the one under it shown again (and the options written when it was
    /// the Main screen: -> ).
    fn pop(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let Some(s) = self.stack.pop() else { return Ok(()) };
        let m = w.manager;
        for p in s.panels().into_iter().rev() {
            w.tcall(gui_menu::F_REMOVE_PANEL, m, &[p])?;
        }
        w.reset_scratch();
        self.hover = 0;
        if self.stack.is_empty() {
            self.save();
            self.closed = true;
        } else if let Some(mut under) = self.stack.pop() {
            let r = under.resumed(w, &mut self.cx());
            self.stack.push(under);
            r?;
        }
        self.process();
        Ok(())
    }

    /// SaveOptions into the ini, when there is one.
    pub fn save(&mut self) {
        let line = match &self.ini {
            Some(ini) => match self.options.save(ini) {
                Ok(()) => format!("options written to {}", ini.display()),
                Err(e) => format!("options not written to {}: {e}", ini.display()),
            },
            None => "options kept for this session (no ini to write: --ini FILE)".into(),
        };
        self.log.push(line);
    }

    /// The requests the screens made: ini keys written, the rest logged (the main menu has no
    /// renderer or sound engine to restart).
    fn process(&mut self) {
        for r in std::mem::take(&mut self.requests) {
            match r {
                Request::WriteKey { section, key, value }
                    if section == client_options::MODS && key == client_options::MOD_REDEEMED_COMBAT_KEY =>
                {
                    let enabled = value != "0";
                    match client_options::save_redeemed_combat_pref(self.ini.as_deref(), enabled) {
                        Ok(()) => self.log.push(format!("ui: {key}={value} saved to mod preferences")),
                        Err(e) => self.log.push(format!("ui: mod preferences save failed: {e}")),
                    }
                }
                Request::WriteKey { section, key, value }
                    if section == client_options::MODS && key == client_options::MOD_AUTO_UPDATE_KEY =>
                {
                    let enabled = value != "0";
                    match client_options::save_auto_update_pref(self.ini.as_deref(), enabled) {
                        Ok(()) => self.log.push(format!("ui: {key}={value} saved to mod preferences")),
                        Err(e) => self.log.push(format!("ui: mod preferences save failed: {e}")),
                    }
                }
                Request::WriteKey { section, key, value } => match &self.ini {
                    Some(ini) => {
                        let text = std::fs::read_to_string(ini).unwrap_or_default();
                        match std::fs::write(ini, client_options::write_entry(&text, &section, &key, &value)) {
                            Ok(()) => self.log.push(format!("ui: {key}={value} written to {}", ini.display())),
                            Err(e) => self.log.push(format!("ui: {}: {e}", ini.display())),
                        }
                    }
                    None => self.log.push(format!("ui: {key}={value} kept for this session")),
                },
                Request::Display(d) => {
                    self.log.push(format!("ui: display {}x{} @ {} Hz (mode {})", d.width, d.height, d.refresh, d.mode));
                    self.display = Some(d);
                }
                Request::Reinit => self.log.push("ui: renderer restarted with the options (ReInitAurora)".into()),
                Request::Resound => self.log.push("ui: sound restarted with the options".into()),
                Request::Effects(effects) => {
                    for e in effects {
                        if let Some(line) = self.applied.apply(e) {
                            self.log.push(format!("ui: {line}"));
                        }
                    }
                }
                Request::Options(o) => {
                    tsl_render::force_wheel::set_live_rb_hold_threshold_ms(o.rb_wheel_hold_ms);
                }
                _ => {}
            }
        }
    }

    fn act(&mut self, w: &mut MemWorld<ResHost>, act: Act) -> Res<()> {
        match act {
            Act::Close => self.pop(w),
            Act::Options(kind) => self.push(w, kind),
            // : the three panels away and the main screen and Graphics built again.
            Act::ResolutionDone => {
                let m = w.manager;
                while let Some(s) = self.stack.pop() {
                    for p in s.panels().into_iter().rev() {
                        w.tcall(gui_menu::F_REMOVE_PANEL, m, &[p])?;
                    }
                }
                w.reset_scratch();
                self.process();
                self.push(w, Kind::Main)?;
                self.push(w, Kind::Graphics)
            }
            _ => Ok(()),
        }
    }

    pub fn is_open(&self) -> bool {
        !self.closed && !self.stack.is_empty()
    }

    pub fn panels(&self) -> Vec<u32> {
        self.stack.last().map(|s| s.panels()).unwrap_or_default()
    }

    pub fn controls(&self) -> crate::gui::Controls {
        self.stack.last().map(|s| s.controls()).unwrap_or_default()
    }

    /// How many screens are stacked.
    #[cfg(test)]
    pub fn depth(&self) -> usize {
        self.stack.len()
    }

    /// The per-frame update.
    pub fn frame(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        if let Some(mut s) = self.stack.pop() {
            let r = s.update(w, &mut self.cx());
            let close = s.wants_close();
            self.stack.push(s);
            r?;
            if close {
                self.pop(w)?;
            }
        }
        self.process();
        Ok(())
    }

    /// An input event: the screen's handler, then the panel's; Accept reaches the active control
    /// as its click.
    pub fn input(&mut self, w: &mut MemWorld<ResHost>, event: u32) -> Res<()> {
        let event = match event {
            gui_menu::EV_ESCAPE => gui_menu::EV_BACK,
            gui_menu::EV_LEFT => 0x2f,
            gui_menu::EV_RIGHT => 0x30,
            other => other,
        };
        let Some(mut s) = self.stack.pop() else { return Ok(()) };
        let act = s.input(w, &mut self.cx(), event);
        let panel = s.panel().panel;
        self.stack.push(s);
        let act = act?;
        if act == Act::Pass {
            w.tcall(gui_menu::F_PANEL_HANDLE_INPUT, panel, &[event, 1])?;
            w.reset_scratch();
            if event == gui_menu::EV_ACCEPT {
                let active = w.r32(panel + tsl_gui::obj::panel::ACTIVE)?;
                if active != 0 {
                    return self.clicked(w, active);
                }
            }
            return Ok(());
        }
        self.act(w, act)?;
        self.process();
        Ok(())
    }

    /// The left button released over `c`.
    pub fn clicked(&mut self, w: &mut MemWorld<ResHost>, c: u32) -> Res<()> {
        let Some(mut s) = self.stack.pop() else { return Ok(()) };
        let act = s.clicked(w, &mut self.cx(), c);
        self.stack.push(s);
        let act = act?;
        self.act(w, act)?;
        self.process();
        Ok(())
    }

    /// After the manager's HandleMouseMove: a new hover control is the screen's event 0.
    pub fn mouse_moved(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let c = w.r32(w.manager + tsl_gui::obj::manager::HOVER)?;
        if c != self.hover {
            self.hover = c;
            if c != 0
                && let Some(mut s) = self.stack.pop()
            {
                let r = s.hovered(w, &mut self.cx(), c);
                self.stack.push(s);
                r?;
            }
        }
        Ok(())
    }

    /// A key the screen on top may take (the key mapping screen waiting for one).
    pub fn key(&mut self, w: &mut MemWorld<ResHost>, name: &str) -> Res<bool> {
        let Some(mut s) = self.stack.pop() else { return Ok(false) };
        let r = s.key(w, &mut self.cx(), name);
        self.stack.push(s);
        self.process();
        r
    }

    pub fn take_log(&mut self) -> Vec<String> {
        std::mem::take(&mut self.log)
    }
}

#[cfg(test)]
#[path = "gui_optmain_tests.rs"]
mod tests;
