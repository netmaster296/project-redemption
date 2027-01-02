use tsl_gui::mem::MemWorld;
use tsl_gui::obj::{button, control, navigable};
use tsl_gui::snapshot::Class;
use tsl_gui::world::{Mem, Res};

use crate::client_options;
use crate::display;
use crate::gui::ResHost;
use crate::gui_menu::{self, Act, EV_BACK, Panel, Request, Rows, TextBox};
use crate::gui_options::{Kind, OCtx, OptScreen, clear_highlight, hint};

fn describe(w: &mut MemWorld<ResHost>, desc: &TextBox, strref: u32) -> Res<()> {
    let text = w.host.talk(strref);
    desc.set(w, &text)
}

fn active(w: &mut MemWorld<ResHost>, p: &Panel) -> Res<u32> {
    w.r32(p.panel + tsl_gui::obj::panel::ACTIVE)
}

fn set_active(w: &mut MemWorld<ResHost>, p: &Panel, tag: &str) -> Res<()> {
    if let Some(c) = p.get(tag) {
        w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, p.panel, &[c, 0])?;
        w.reset_scratch();
    }
    Ok(())
}

/// The strrefs a constructor stores in controls'.
fn store_customs(w: &mut MemWorld<ResHost>, p: &Panel, customs: &[(&str, u32)]) -> Res<()> {
    for &(tag, strref) in customs {
        if let Some(c) = p.get(tag) {
            w.w32(c + control::CUSTOM, strref)?;
        }
    }
    Ok(())
}

fn set_toggle(w: &mut MemWorld<ResHost>, p: &Panel, tag: &str, on: bool) -> Res<()> {
    if let Some(c) = p.get(tag) {
        w.wbits(c + button::TOGGLE_FLAGS, 1, u32::from(on))?;
    }
    Ok(())
}

fn set_enabled(w: &mut MemWorld<ResHost>, p: &Panel, tag: &str, on: bool) -> Res<()> {
    if let Some(c) = p.get(tag) {
        w.vcall(c, gui_menu::V_SET_ENABLED, &[u32::from(on)])?;
        w.reset_scratch();
    }
    Ok(())
}

/// The description of a hovered control, when it has one.
fn hover_description(w: &mut MemWorld<ResHost>, desc: &TextBox, c: u32) -> Res<()> {
    let strref = w.r32(c + control::CUSTOM)?;
    if strref != 0 {
        describe(w, desc, strref)?;
    }
    Ok(())
}

// --- CSWGuiOptionsMain -----------------------------------------------------------------------------

/// The main menu's options: five buttons for the sections (the in-game options screen has the
/// same, plus Load, Save and Exit) and a description of the one under the mouse.
pub struct OptionsMain {
    p: Panel,
    desc: TextBox,
}

impl OptionsMain {
    /// The constructor,.
    pub fn new(w: &mut MemWorld<ResHost>) -> Res<OptionsMain> {
        let loads: Vec<(&str, u32)> = ["LBL_TITLE", "LB_DESC", "BTN_GAMEPLAY", "BTN_FEEDBACK", "BTN_AUTOPAUSE", "BTN_GRAPHICS", "BTN_SOUND", "BTN_BACK", "LBL_BAR1", "LBL_BAR2", "LBL_BAR3"].iter().map(|t| (*t, 1)).collect();
        let mut p = gui_menu::build(w, "optionsmain_p", &loads)?;
        // Add a native-styled "Mods" section button directly beneath BTN_SOUND using the exact
        // layout spacing between BTN_GRAPHICS and BTN_SOUND so it scales cleanly at any resolution.
        if let (Some(btn_graphics), Some(btn_sound)) = (p.get("BTN_GRAPHICS"), p.get("BTN_SOUND")) {
            let g_ext = gui_menu::extent_of(w, btn_graphics + control::EXTENT)?;
            let s_ext = gui_menu::extent_of(w, btn_sound + control::EXTENT)?;
            let pitch = (s_ext[1] - g_ext[1]).max(s_ext[3] + 4);
            let mods_ext = [s_ext[0], s_ext[1] + pitch, s_ext[2], s_ext[3]];
            let btn_mods = w.new_control(Class::Button)?;
            let ext_at = gui_menu::put_extent(w, mods_ext)?;
            w.vcall(btn_mods, gui_menu::V_INITIALIZE_LIKE, &[ext_at, btn_sound, 1f32.to_bits()])?;
            gui_menu::set_text_at(w, gui_menu::text_params(Class::Button, btn_mods), b"Mods")?;
            w.tcall(gui_menu::F_PANEL_ADD_CONTROL, p.panel, &[btn_mods])?;
            // Wire keyboard/gamepad vertical navigation between Sound and Mods.
            w.w32(btn_sound + navigable::DOWN, btn_mods)?;
            w.w32(btn_mods + navigable::UP, btn_sound)?;
            w.w32(btn_mods + navigable::DOWN, 0)?;
            w.w32(btn_mods + navigable::LEFT, 0)?;
            w.w32(btn_mods + navigable::RIGHT, 0)?;
            w.reset_scratch();
            p.controls.push(("BTN_MODS".to_string(), Class::Button, btn_mods));
        }
        // Enable pulsing highlight border on all section buttons including Mods.
        for tag in ["BTN_GAMEPLAY", "BTN_FEEDBACK", "BTN_AUTOPAUSE", "BTN_GRAPHICS", "BTN_SOUND", "BTN_MODS"] {
            if let Some(c) = p.get(tag) {
                w.tcall(gui_menu::F_BORDER_SET_PULSING, c + tsl_gui::obj::button::HILIGHT + tsl_gui::obj::border::PARAMS, &[1, 1, 0])?;
                w.reset_scratch();
            }
        }
        let desc = TextBox::new(w, p.get("LB_DESC").unwrap_or(0))?;
        store_customs(w, &p, &[("BTN_GAMEPLAY", 0xa521), ("BTN_FEEDBACK", 0x2147a), ("BTN_AUTOPAUSE", 0xa523), ("BTN_GRAPHICS", 0xbe2f), ("BTN_SOUND", 0xbe30)])?;
        // : the first button active.
        set_active(w, &p, "BTN_GAMEPLAY")?;
        Ok(OptionsMain { p, desc })
    }

    /// The screen a section button opens. The Graphics screen is
    /// built with 0 here: the Resolution button works.
    pub fn section(tag: &str) -> Option<Kind> {
        Some(match tag {
            "BTN_GAMEPLAY" => Kind::Gameplay,
            "BTN_FEEDBACK" => Kind::Feedback,
            "BTN_AUTOPAUSE" => Kind::Autopause,
            "BTN_GRAPHICS" => Kind::Graphics,
            "BTN_SOUND" => Kind::Sound,
            "BTN_MODS" => Kind::Mods,
            _ => return None,
        })
    }
}

impl OptScreen for OptionsMain {
    fn panel(&self) -> &Panel {
        &self.p
    }

    fn opened(&mut self, _w: &mut MemWorld<ResHost>, cx: &mut OCtx) -> Res<()> {
        cx.log.push("options main up".into());
        Ok(())
    }

    /// virtual method: Back and the back key close it (the options are then written:
    /// -> ); 0x39 and 0x3a scroll the description.
    fn input(&mut self, w: &mut MemWorld<ResHost>, _cx: &mut OCtx, event: u32) -> Res<Act> {
        match event {
            EV_BACK | 0x2e => Ok(Act::Close),
            0x39 | 0x3a => {
                let step = if event == 0x39 { 0x31 } else { 0x32 };
                w.vcall(self.desc.list, 0x3c, &[step, 1])?;
                w.reset_scratch();
                Ok(Act::Done)
            }
            _ => Ok(Act::Pass),
        }
    }

    fn clicked(&mut self, _w: &mut MemWorld<ResHost>, cx: &mut OCtx, c: u32) -> Res<Act> {
        let tag = self.p.tag(c).unwrap_or("").to_string();
        if tag == "BTN_BACK" {
            return Ok(Act::Close);
        }
        Ok(match Self::section(&tag) {
            Some(kind) => {
                cx.log.push(format!("options main: {}", kind.name()));
                Act::Options(kind)
            }
            None => Act::Done,
        })
    }

    fn hovered(&mut self, w: &mut MemWorld<ResHost>, _cx: &mut OCtx, c: u32) -> Res<()> {
        if self.p.tag(c) == Some("BTN_MODS") {
            return self.desc.set(
                w,
                b"Enable or disable installed mods and engine overhauls, including Redeemed Combat and detected TSLRCM content.",
            );
        }
        hover_description(w, &self.desc, c)
    }
}

// --- CSWGuiOptionsResolution -------------------------------------------------------------------------

/// The Resolution screen: the display modes in a list, OK and Cancel.
pub struct Resolution {
    p: Panel,
    rows: Rows,
    shown: Vec<display::Listed>,
    modes: Vec<display::Mode>,
}

impl Resolution {
    /// The constructor, the modes are `ClientOptions::modes` when the host gave them
    /// else EnumDisplaySettingsA's.
    pub fn new(w: &mut MemWorld<ResHost>) -> Res<Resolution> {
        let loads: Vec<(&str, u32)> = ["LBL_RESOLUTION", "LB_RESOLUTIONS", "BTN_OK", "BTN_CANCEL"].iter().map(|t| (*t, 1)).collect();
        let p = gui_menu::build(w, "optresolution_p", &loads)?;
        let list = p.get("LB_RESOLUTIONS").unwrap_or(0);
        // : CSWGuiPanel::CenterPanel before the panel is added.
        w.tcall(0x0040_ea00, p.panel, &[])?;
        w.reset_scratch();
        // (options_lifted::resolution): OK's and Cancel's highlight bit cleared, the pad's 'a' and 'b' glyphs.
        clear_highlight(w, &p, &["BTN_OK", "BTN_CANCEL"])?;
        hint(w, &p, "BTN_OK", 0x61)?;
        hint(w, &p, "BTN_CANCEL", 0x62)?;
        set_active(w, &p, "LB_RESOLUTIONS")?;
        Ok(Resolution { p, rows: Rows::new(w, list, Class::Button, 0), shown: Vec::new(), modes: Vec::new() })
    }

    /// The list, filled from the modes (the constructor's loop) and the current mode selected.
    fn fill(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx) -> Res<()> {
        let (modes, desktop) = match &cx.options.modes {
            Some((m, d)) => (m.clone(), *d),
            None => (display::modes(), display::desktop().unwrap_or((cx.options.display.width, cx.options.display.height))),
        };
        let d = cx.options.display;
        self.shown = display::listed(&modes, desktop, (d.width, d.height, d.refresh));
        self.modes = modes;
        if cx.options.display.mode == u32::MAX
            && let Some(l) = self.shown.iter().find(|l| l.current)
        {
            cx.options.display.mode = l.index;
        }
        let texts: Vec<Vec<u8>> = self.shown.iter().map(|l| l.text.clone().into_bytes()).collect();
        self.rows.set(w, &texts)?;
        for (row, l) in self.rows.rows.clone().into_iter().zip(&self.shown) {
            w.w32(row + control::CUSTOM, l.index)?;
        }
        // The constructor keeps the last row that is the current mode (options_lifted::resolution's `selected`).
        if let Some(i) = self.shown.iter().rposition(|l| l.current) {
            gui_menu::select(w, self.rows.list, i as i32)?;
        }
        Ok(())
    }

    /// : the selected mode taken (its refresh rate into the display, the window
    /// changed to it when it is not the one running) and written to swkotor2.ini's Graphics
    /// Options (Width, Height, RefreshRate).
    fn apply(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx) -> Res<Act> {
        let Some((_, control)) = gui_menu::selected(w, self.rows.list)? else { return Ok(Act::Done) };
        let index = w.r32(control + control::CUSTOM)?;
        let Some(&m) = self.modes.get(index as usize) else { return Ok(Act::Done) };
        cx.options.display.refresh = m.frequency;
        // : only when the mode is not the one the window runs in.
        if cx.options.display.mode != index {
            cx.options.display = client_options::Display { width: m.width, height: m.height, refresh: m.frequency, bits: m.bits, mode: index };
            cx.requests.push(Request::Display(cx.options.display));
        }
        let d = cx.options.display;
        for (key, v) in [("Width", d.width), ("Height", d.height), ("RefreshRate", d.refresh)] {
            cx.requests.push(Request::WriteKey { section: client_options::GRAPHICS.into(), key: key.into(), value: v.to_string() });
        }
        cx.log.push(format!("options resolution: {} x {} @ {} Hz", d.width, d.height, d.refresh));
        Ok(Act::ResolutionDone)
    }
}

impl OptScreen for Resolution {
    fn panel(&self) -> &Panel {
        &self.p
    }

    /// The rows as ROW0, ROW1 .. (for the steps and the clicks).
    fn controls(&self) -> crate::gui::Controls {
        let mut c = self.p.controls.clone();
        c.extend(self.rows.rows.iter().take(self.shown.len()).enumerate().map(|(i, &r)| (format!("ROW{i}"), Class::Button, r)));
        c
    }

    fn opened(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx) -> Res<()> {
        self.fill(w, cx)?;
        cx.log.push(format!("options resolution up ({} modes)", self.shown.len()));
        Ok(())
    }

    fn input(&mut self, _w: &mut MemWorld<ResHost>, _cx: &mut OCtx, event: u32) -> Res<Act> {
        Ok(if matches!(event, EV_BACK | 0x2e) { Act::Close } else { Act::Pass })
    }

    fn clicked(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx, c: u32) -> Res<Act> {
        match self.p.tag(c) {
            Some("BTN_CANCEL") => Ok(Act::Close),
            Some("BTN_OK") => self.apply(w, cx),
            // A row (or the list the mouse is in): the list has selected it.
            _ if self.rows.rows.contains(&c) || c == self.rows.list => {
                if self.rows.rows.contains(&c) {
                    let i = self.rows.rows.iter().position(|&r| r == c).unwrap_or(0);
                    gui_menu::select(w, self.rows.list, i as i32)?;
                }
                self.apply(w, cx)
            }
            _ => Ok(Act::Done),
        }
    }
}

// --- CSWGuiOptionsGraphicsAdvanced -------------------------------------------------------------------

/// The Advanced Graphics screen: anti-aliasing, texture quality and anisotropy steppers, the frame
/// buffer, soft shadows and v-sync boxes. The values are the panel's until it closes.
pub struct GraphicsAdvanced {
    p: Panel,
    desc: TextBox,
    pub texture: i32,
    texture_max: i32,
    pub anti_aliasing: i32,
    pub anisotropy: i32,
    pub frame_buffer: u32,
    pub vsync: u32,
    pub soft_shadows: u32,
    /// : something changed, so the renderer is restarted on close.
    pub changed: bool,
    /// : Cancel was pressed.
    pub cancel: bool,
}

const GA_LOADS: [&str; 18] = [
    "LBL_TITLE", "LB_DESC", "BTN_ANTIALIAS", "BTN_ANTIALIASLEFT", "BTN_ANTIALIASRIGHT", "BTN_TEXQUAL", "BTN_TEXQUALLEFT", "BTN_TEXQUALRIGHT", "CB_FRAMEBUFF", "BTN_ANISOTROPY", "BTN_ANISOTROPYLEFT",
    "BTN_ANISOTROPYRIGHT", "CB_SOFTSHADOWS", "CB_VSYNC", "LBL_BAR1", "LBL_BAR2", "LBL_BAR3", "LBL_BAR4",
];

impl GraphicsAdvanced {
    /// The constructor,.
    pub fn new(w: &mut MemWorld<ResHost>) -> Res<GraphicsAdvanced> {
        let mut loads: Vec<(&str, u32)> = GA_LOADS.iter().map(|t| (*t, 1)).collect();
        loads.extend([("BTN_BACK", 1), ("BTN_DEFAULT", 1), ("BTN_CANCEL", 1)]);
        let p = crate::gui_optcheck::build(w, "optgraphicadv_p", &loads)?;
        if let Some(c) = p.get("BTN_DEFAULT") {
            crate::gui_optcheck::fit_default(w, c)?;
        }
        let desc = TextBox::new(w, p.get("LB_DESC").unwrap_or(0))?;
        store_customs(
            w,
            &p,
            &[
                ("BTN_ANTIALIAS", 0xbe49),
                ("BTN_ANTIALIASLEFT", 0xbe49),
                ("BTN_ANTIALIASRIGHT", 0xbe49),
                ("BTN_TEXQUAL", 0xbe48),
                ("BTN_TEXQUALLEFT", 0xbe48),
                ("BTN_TEXQUALRIGHT", 0xbe48),
                ("CB_FRAMEBUFF", 0xbe4a),
                ("BTN_ANISOTROPY", 0xbe4b),
                ("BTN_ANISOTROPYLEFT", 0xbe4b),
                ("BTN_ANISOTROPYRIGHT", 0xbe4b),
                ("CB_SOFTSHADOWS", 0xbe47),
                ("CB_VSYNC", 0xbe4c),
            ],
        )?;
        // (options_lifted::graphics_advanced): Back applies ('a'), Cancel 'b', Default 'y'; the three buttons'
        // highlight bit cleared.
        clear_highlight(w, &p, &["BTN_BACK", "BTN_DEFAULT", "BTN_CANCEL"])?;
        hint(w, &p, "BTN_BACK", 0x61)?;
        hint(w, &p, "BTN_CANCEL", 0x62)?;
        hint(w, &p, "BTN_DEFAULT", 0x79)?;
        set_active(w, &p, "BTN_ANTIALIAS")?;
        Ok(GraphicsAdvanced { p, desc, texture: 0, texture_max: 0, anti_aliasing: 0, anisotropy: 0, frame_buffer: 0, vsync: 0, soft_shadows: 0, changed: false, cancel: false })
    }

    fn visible(&self, w: &mut MemWorld<ResHost>, tag: &str, on: bool) -> Res<()> {
        gui_menu::set_visible(w, &self.p, tag, on)
    }

    /// : the anti-aliasing text, the arrows (the right one hidden from the highest
    /// supported mode on), changed.
    fn show_anti_aliasing(&mut self, w: &mut MemWorld<ResHost>, cx: &OCtx) -> Res<()> {
        let strref = match self.anti_aliasing {
            0 => Some(0xbe62),
            2 => Some(0xbe63),
            4 => Some(0xbe65),
            6 => Some(0xbe68),
            8 => Some(0xbe69),
            _ => None,
        };
        if let Some(s) = strref {
            gui_menu::set_strref(w, &self.p, "BTN_ANTIALIAS", s)?;
        }
        self.visible(w, "BTN_ANTIALIASLEFT", self.anti_aliasing != 0)?;
        let best = [2i32, 4, 6, 8].into_iter().filter(|&m| cx.options.caps.anti_aliasing_mode(m as u32)).max().unwrap_or(0);
        self.visible(w, "BTN_ANTIALIASRIGHT", !(self.anti_aliasing == 8 || best <= self.anti_aliasing))?;
        self.changed = true;
        Ok(())
    }

    /// : the next lower supported mode (0 when there is none).
    pub fn aa_left(&mut self, w: &mut MemWorld<ResHost>, cx: &OCtx) -> Res<()> {
        if self.anti_aliasing <= 0 {
            return Ok(());
        }
        let mut found = false;
        if self.anti_aliasing > 7 {
            self.anti_aliasing = 6;
            found = cx.options.caps.anti_aliasing_mode(6);
        }
        if self.anti_aliasing > 5 && !found {
            self.anti_aliasing = 4;
            found = cx.options.caps.anti_aliasing_mode(4);
        }
        if self.anti_aliasing > 3 && !found {
            self.anti_aliasing = 2;
            found = cx.options.caps.anti_aliasing_mode(2);
        }
        if !found {
            self.anti_aliasing = 0;
        }
        self.show_anti_aliasing(w, cx)
    }

    /// : the next higher supported mode (the mode stays when there is none).
    pub fn aa_right(&mut self, w: &mut MemWorld<ResHost>, cx: &OCtx) -> Res<()> {
        if self.anti_aliasing == 8 {
            return Ok(());
        }
        let mut found = false;
        let mut local = self.anti_aliasing;
        for (below, mode) in [(1i32, 2i32), (3, 4), (5, 6), (7, 8)] {
            if local < below && !found {
                local = mode;
                found = cx.options.caps.anti_aliasing_mode(mode as u32);
            }
        }
        if found {
            self.anti_aliasing = local;
        }
        self.show_anti_aliasing(w, cx)
    }

    /// : the texture quality's name (texpacks.2da's StrrefName), the arrows (the right
    /// one hidden at 2).
    fn show_texture(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx) -> Res<()> {
        if cx.tables.rows(&w.host, "texpacks") > 0 {
            if let Some(strref) = cx.tables.int(&w.host, "texpacks", self.texture, "StrrefName") {
                gui_menu::set_strref(w, &self.p, "BTN_TEXQUAL", strref as u32)?;
            }
            self.visible(w, "BTN_TEXQUALLEFT", self.texture != 0)?;
            self.visible(w, "BTN_TEXQUALRIGHT", self.texture != 2)?;
            self.changed = true;
        }
        Ok(())
    }

    /// : the anisotropy's text, the arrows.
    fn show_anisotropy(&mut self, w: &mut MemWorld<ResHost>, cx: &OCtx) -> Res<()> {
        let strref = match self.anisotropy {
            1 => Some(0xbf6a),
            2 => Some(0xbf6b),
            4 => Some(0xbf6c),
            8 => Some(0xbf6d),
            16 => Some(0xbf6e),
            _ => None,
        };
        if let Some(s) = strref {
            gui_menu::set_strref(w, &self.p, "BTN_ANISOTROPY", s)?;
        }
        let max = cx.options.caps.max_anisotropy as i32;
        self.visible(w, "BTN_ANISOTROPYLEFT", true)?;
        self.visible(w, "BTN_ANISOTROPYRIGHT", true)?;
        if self.anisotropy < 2 {
            self.visible(w, "BTN_ANISOTROPYLEFT", false)?;
        } else if max <= self.anisotropy || self.anisotropy > 15 {
            self.visible(w, "BTN_ANISOTROPYRIGHT", false)?;
        }
        self.changed = true;
        Ok(())
    }

    /// : the values and the widgets from CClientOptions (and the machine's limits).
    pub fn fill(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx) -> Res<()> {
        let o = cx.options.clone();
        if !o.caps.frame_buffer {
            set_toggle(w, &self.p, "CB_FRAMEBUFF", false)?;
            set_enabled(w, &self.p, "CB_FRAMEBUFF", false)?;
            self.frame_buffer = 0;
        } else {
            self.frame_buffer = o.frame_buffer;
            set_toggle(w, &self.p, "CB_FRAMEBUFF", self.frame_buffer & 1 != 0)?;
        }
        self.anisotropy = o.anisotropy as i32;
        if !o.caps.soft_shadows {
            set_toggle(w, &self.p, "CB_SOFTSHADOWS", false)?;
            set_enabled(w, &self.p, "CB_SOFTSHADOWS", false)?;
            self.soft_shadows = 0;
        } else {
            self.soft_shadows = o.soft_shadows;
            set_toggle(w, &self.p, "CB_SOFTSHADOWS", self.soft_shadows & 1 != 0)?;
        }
        self.vsync = o.vsync;
        set_toggle(w, &self.p, "CB_VSYNC", self.vsync & 1 != 0)?;
        self.anti_aliasing = i32::from(o.anti_aliasing);
        self.texture = i32::from(o.texture_quality);
        self.show_anti_aliasing(w, cx)?;
        self.show_anisotropy(w, cx)?;
        let rows = cx.tables.rows(&w.host, "texpacks");
        if rows > 0 {
            self.texture_max = rows - 1;
            self.show_texture(w, cx)?;
        }
        Ok(())
    }

    /// The close: the panel's values into the options (
    /// the setters, 2f0, 330, 4f0, 520, 260, and the shadows on with soft shadows)
    /// unless Cancel was pressed, and the renderer restarted when something changed.
    fn close(&mut self, cx: &mut OCtx) -> Act {
        if !self.cancel {
            let o = &mut *cx.options;
            o.anti_aliasing = self.anti_aliasing as u8;
            o.texture_quality = self.texture as u8;
            o.frame_buffer = self.frame_buffer;
            o.anisotropy = self.anisotropy as u32;
            o.vsync = self.vsync;
            o.soft_shadows = self.soft_shadows;
            if self.soft_shadows != 0 {
                o.shadows = 1;
            }
            if self.changed {
                // ReInitAurora(width, height, bits, fullscreen): the renderer takes the new values.
                cx.requests.push(Request::Reinit);
                cx.log.push("options advanced graphics: renderer restarted (ReInitAurora)".into());
            }
            cx.requests.push(Request::Options(Box::new(cx.options.clone())));
        }
        self.cancel = false;
        self.changed = false;
        Act::Close
    }

    fn default(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx) -> Res<()> {
        cx.options.default_advanced_graphics();
        self.fill(w, cx)
    }

    /// Whether the active control is the stepper `tag`.
    fn is_active(&self, w: &mut MemWorld<ResHost>, tag: &str) -> Res<bool> {
        Ok(self.p.get(tag) == Some(active(w, &self.p)?) && self.p.get(tag).is_some())
    }
}

impl OptScreen for GraphicsAdvanced {
    fn panel(&self) -> &Panel {
        &self.p
    }

    fn opened(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx) -> Res<()> {
        // The constructor: no anti-aliasing mode at all, and the stepper is off.
        if !(2..=8).step_by(2).any(|m| cx.options.caps.anti_aliasing_mode(m)) {
            // BTN_ANTIALIAS disabled with its text grey (SetColor), then the two arrows.
            set_enabled(w, &self.p, "BTN_ANTIALIAS", false)?;
            gui_menu::set_color(w, &self.p, "BTN_ANTIALIAS", tsl_render::gui_colours::GREY)?;
            for t in ["BTN_ANTIALIASLEFT", "BTN_ANTIALIASRIGHT"] {
                set_enabled(w, &self.p, t, false)?;
            }
        }
        self.fill(w, cx)?;
        // is followed by nothing that counts as a change: the screen starts clean.
        self.changed = false;
        cx.log.push("options advanced graphics up".into());
        Ok(())
    }

    fn input(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx, event: u32) -> Res<Act> {
        match event {
            EV_BACK | 0x2e => Ok(self.close(cx)),
            0x2a => {
                self.default(w, cx)?;
                Ok(Act::Done)
            }
            // The keys the three steppers answer (events 0x2f/0x30, the pad's 0x3f/0x40).
            0x2f | 0x3f | 0x30 | 0x40 => {
                let left = matches!(event, 0x2f | 0x3f);
                if self.is_active(w, "BTN_ANTIALIAS")? {
                    if left { self.aa_left(w, cx)? } else { self.aa_right(w, cx)? }
                    return Ok(Act::Done);
                }
                if self.is_active(w, "BTN_TEXQUAL")? {
                    self.step_texture(w, cx, !left)?;
                    return Ok(Act::Done);
                }
                if self.is_active(w, "BTN_ANISOTROPY")? {
                    self.step_anisotropy(w, cx, !left)?;
                    return Ok(Act::Done);
                }
                Ok(Act::Pass)
            }
            _ => Ok(Act::Pass),
        }
    }

    fn clicked(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx, c: u32) -> Res<Act> {
        let tag = self.p.tag(c).unwrap_or("").to_string();
        match tag.as_str() {
            "BTN_BACK" => return Ok(self.close(cx)),
            "BTN_CANCEL" => {
                self.cancel = true;
                return Ok(self.close(cx));
            }
            "BTN_DEFAULT" => self.default(w, cx)?,
            "BTN_ANTIALIASLEFT" => self.aa_left(w, cx)?,
            "BTN_ANTIALIASRIGHT" => self.aa_right(w, cx)?,
            "BTN_TEXQUALLEFT" => self.step_texture(w, cx, false)?,
            "BTN_TEXQUALRIGHT" => self.step_texture(w, cx, true)?,
            "BTN_ANISOTROPYLEFT" => self.step_anisotropy(w, cx, false)?,
            "BTN_ANISOTROPYRIGHT" => self.step_anisotropy(w, cx, true)?,
            // : the frame buffer flipped from its own value (the widget then follows).
            "CB_FRAMEBUFF" => {
                self.frame_buffer = u32::from(self.frame_buffer == 0);
                self.changed = true;
                set_toggle(w, &self.p, "CB_FRAMEBUFF", self.frame_buffer & 1 != 0)?;
            }
            "CB_SOFTSHADOWS" => {
                self.soft_shadows = u32::from(self.soft_shadows == 0);
                self.changed = true;
                set_toggle(w, &self.p, "CB_SOFTSHADOWS", self.soft_shadows & 1 != 0)?;
            }
            // : v-sync flips without marking a change.
            "CB_VSYNC" => {
                self.vsync = u32::from(self.vsync == 0);
                set_toggle(w, &self.p, "CB_VSYNC", self.vsync & 1 != 0)?;
            }
            _ => {}
        }
        Ok(Act::Done)
    }

    fn hovered(&mut self, w: &mut MemWorld<ResHost>, _cx: &mut OCtx, c: u32) -> Res<()> {
        hover_description(w, &self.desc, c)
    }
}

impl GraphicsAdvanced {
    pub fn step_texture(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx, up: bool) -> Res<()> {
        if up && self.texture < self.texture_max {
            self.texture += 1;
        } else if !up && self.texture > 0 {
            self.texture -= 1;
        } else {
            return Ok(());
        }
        self.show_texture(w, cx)
    }

    pub fn step_anisotropy(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx, up: bool) -> Res<()> {
        if up {
            if self.anisotropy < cx.options.caps.max_anisotropy as i32 {
                self.anisotropy <<= 1;
                self.show_anisotropy(w, cx)?;
            }
        } else if self.anisotropy > 0 {
            self.anisotropy /= 2;
            if self.anisotropy < 1 {
                self.anisotropy = 1;
            }
            self.show_anisotropy(w, cx)?;
        }
        Ok(())
    }
}

// --- CSWGuiOptionsSoundAdvanced ------------------------------------------------------------------------

pub struct SoundAdvanced {
    p: Panel,
    desc: TextBox,
    pub eax: i32,
    pub software: u32,
    /// : something changed, so the sound engine is restarted on close.
    pub changed: bool,
    /// .. Cancel pressed.
    pub cancel: bool,
}

impl SoundAdvanced {
    /// The constructor,.
    pub fn new(w: &mut MemWorld<ResHost>) -> Res<SoundAdvanced> {
        let loads: Vec<(&str, u32)> = ["CB_FORCESOFTWARE", "BTN_EAX", "BTN_EAXRIGHT", "BTN_EAXLEFT", "LBL_TITLE", "LB_DESC", "BTN_BACK", "BTN_DEFAULT", "BTN_CANCEL", "LBL_BAR1", "LBL_BAR2", "LBL_BAR3", "LBL_BAR4"].iter().map(|t| (*t, 1)).collect();
        let p = crate::gui_optcheck::build(w, "optsoundadv_p", &loads)?;
        if let Some(c) = p.get("BTN_DEFAULT") {
            crate::gui_optcheck::fit_default(w, c)?;
        }
        let desc = TextBox::new(w, p.get("LB_DESC").unwrap_or(0))?;
        store_customs(w, &p, &[("CB_FORCESOFTWARE", 0xbe4e), ("BTN_EAX", 0xbe4f)])?;
        // (options_lifted::sound_advanced): the three buttons' highlight bit cleared; 'b' on Back and Cancel, 'y' on
        // Default.
        clear_highlight(w, &p, &["BTN_BACK", "BTN_DEFAULT", "BTN_CANCEL"])?;
        hint(w, &p, "BTN_BACK", 0x62)?;
        hint(w, &p, "BTN_CANCEL", 0x62)?;
        hint(w, &p, "BTN_DEFAULT", 0x79)?;
        set_active(w, &p, "CB_FORCESOFTWARE")?;
        Ok(SoundAdvanced { p, desc, eax: 0, software: 0, changed: false, cancel: false })
    }

    fn max(cx: &OCtx) -> i32 {
        cx.options.caps.eax.min(3) as i32
    }

    fn show(&mut self, w: &mut MemWorld<ResHost>, cx: &OCtx) -> Res<()> {
        let strref = match self.eax {
            0 => 0xbe6a,
            2 => 0xbe6c,
            3 => 0xbe6d,
            _ => 0xbe6b,
        };
        gui_menu::set_strref(w, &self.p, "BTN_EAX", strref)?;
        gui_menu::set_visible(w, &self.p, "BTN_EAXLEFT", self.eax != 0)?;
        gui_menu::set_visible(w, &self.p, "BTN_EAXRIGHT", self.eax != Self::max(cx))
    }

    /// (options_lifted::eax_enabled): BTN_EAX on or off, its text the normal green or the grey
    /// then BTN_EAXRIGHT and BTN_EAXLEFT.
    fn enable(&self, w: &mut MemWorld<ResHost>, on: bool) -> Res<()> {
        set_enabled(w, &self.p, "BTN_EAX", on)?;
        gui_menu::set_color(w, &self.p, "BTN_EAX", if on { tsl_render::gui_colours::NORMAL } else { tsl_render::gui_colours::GREY })?;
        for t in ["BTN_EAXRIGHT", "BTN_EAXLEFT"] {
            set_enabled(w, &self.p, t, on)?;
        }
        Ok(())
    }

    pub fn fill(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx) -> Res<()> {
        self.eax = i32::from(cx.options.eax);
        self.show(w, cx)?;
        self.software = cx.options.force_software;
        set_toggle(w, &self.p, "CB_FORCESOFTWARE", self.software & 1 != 0)?;
        self.enable(w, cx.options.force_software == 0)?;
        self.changed = false;
        Ok(())
    }

    /// The close: the panel's values into the options; when something changed the
    /// sound engine is started again and "return value" and "Force Software" go to the ini.
    fn close(&mut self, cx: &mut OCtx) -> Act {
        if !self.cancel {
            cx.options.eax = self.eax as u8;
            cx.options.force_software = self.software;
            if self.changed {
                cx.requests.push(Request::Resound);
                for (key, v) in [("EAX", u32::from(cx.options.eax)), ("Force Software", cx.options.force_software)] {
                    cx.requests.push(Request::WriteKey { section: client_options::SOUND.into(), key: key.into(), value: v.to_string() });
                }
                cx.log.push(format!("options advanced sound: EAX {}, Force Software {}", cx.options.eax, cx.options.force_software));
            }
            cx.requests.push(Request::Options(Box::new(cx.options.clone())));
        }
        self.cancel = false;
        self.changed = false;
        Act::Close
    }
}

impl OptScreen for SoundAdvanced {
    fn panel(&self) -> &Panel {
        &self.p
    }

    fn opened(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx) -> Res<()> {
        self.fill(w, cx)?;
        cx.log.push("options advanced sound up".into());
        Ok(())
    }

    fn input(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx, event: u32) -> Res<Act> {
        match event {
            EV_BACK | 0x2e => Ok(self.close(cx)),
            0x2a => {
                self.default(w, cx)?;
                Ok(Act::Done)
            }
            _ => Ok(Act::Pass),
        }
    }

    fn clicked(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx, c: u32) -> Res<Act> {
        match self.p.tag(c).unwrap_or("") {
            "BTN_BACK" => return Ok(self.close(cx)),
            "BTN_CANCEL" => {
                self.cancel = true;
                return Ok(self.close(cx));
            }
            "BTN_DEFAULT" => self.default(w, cx)?,
            "BTN_EAXLEFT" => {
                if self.eax > 0 {
                    self.eax -= 1;
                    self.show(w, cx)?;
                    self.changed = true;
                }
            }
            "BTN_EAXRIGHT" => {
                if self.eax != Self::max(cx) {
                    self.eax += 1;
                    self.show(w, cx)?;
                    self.changed = true;
                }
            }
            // : Force Software flipped; the level goes to 0 when it is turned off.
            "CB_FORCESOFTWARE" => {
                self.software = u32::from(self.software == 0);
                if self.software == 0 {
                    self.eax = 0;
                    self.show(w, cx)?;
                }
                set_toggle(w, &self.p, "CB_FORCESOFTWARE", self.software & 1 != 0)?;
                self.enable(w, self.software == 0)?;
                self.changed = true;
            }
            _ => {}
        }
        Ok(Act::Done)
    }

    fn hovered(&mut self, w: &mut MemWorld<ResHost>, _cx: &mut OCtx, c: u32) -> Res<()> {
        // : the box 0xbe4e, the level and its arrows 0xbe4f.
        let strref = match self.p.tag(c) {
            Some("CB_FORCESOFTWARE") => 0xbe4e,
            Some("BTN_EAX" | "BTN_EAXLEFT" | "BTN_EAXRIGHT") => 0xbe4f,
            _ => return Ok(()),
        };
        describe(w, &self.desc, strref)
    }
}

impl SoundAdvanced {
    fn default(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx) -> Res<()> {
        cx.options.default_advanced_sound();
        self.fill(w, cx)?;
        self.changed = true;
        Ok(())
    }
}

// --- OptionsMods ---------------------------------------------------------------------------------------

/// Main Menu -> Options -> Mods screen.
///
/// Reuses `optautopause_p` through `gui_optcheck::build` so every toggle renders with the authentic
/// KOTOR II circle-filled-with-an-X checkbox widget (`uibit_checkbxoff` / `uibit_checkbxon`),
/// matching hover colours, description box (`LB_DETAILS`), Default, and Back buttons.
pub struct OptionsMods {
    p: Panel,
    desc: TextBox,
    update_check: Option<crate::updater::BackgroundCheck>,
    update_status: Option<String>,
    close_for_update: bool,
}

const MODS_LOADS: [&str; 14] = [
    "CB_ENDROUND",
    "CB_ENEMYSIGHTED",
    "CB_MINESIGHTED",
    "CB_PARTYKILLED",
    "CB_ACTIONMENU",
    "CB_TRIGGERS",
    "LBL_TITLE",
    "LB_DETAILS",
    "BTN_DEFAULT",
    "BTN_BACK",
    "LBL_BAR1",
    "LBL_BAR2",
    "LBL_BAR3",
    "LBL_BAR4",
];

impl OptionsMods {
    pub fn new(w: &mut MemWorld<ResHost>) -> Res<OptionsMods> {
        let loads: Vec<(&str, u32)> = MODS_LOADS.iter().map(|t| (*t, 1)).collect();
        let mut p = crate::gui_optcheck::build(w, "optautopause_p", &loads)?;
        if let Some(c) = p.get("BTN_DEFAULT") {
            crate::gui_optcheck::fit_default(w, c)?;
        }
        let list = p.get("LB_DETAILS").unwrap_or(0);
        let desc = TextBox::like_proto(w, list, None)?;
        hint(w, &p, "BTN_BACK", 0x62)?;
        hint(w, &p, "BTN_DEFAULT", 0x79)?;
        clear_highlight(w, &p, &["BTN_BACK", "BTN_DEFAULT"])?;
        gui_menu::set_text(w, &p, "LBL_TITLE", b"Mods Options")?;

        // Build a native KOTOR II cycle button for "RB Wheel Hold" in the unused 5th row slot
        // (`CB_ACTIONMENU`'s exact retail extent) before hiding/removing the unused checkboxes so
        // it fits cleanly at every resolution with zero overlap against all sibling controls.
        if let (Some(slot_row), Some(proto_btn)) = (p.get("CB_ACTIONMENU"), p.get("BTN_BACK")) {
            let row_ext = gui_menu::extent_of(w, slot_row + control::EXTENT)?;
            let btn_hold = w.new_control(Class::Button)?;
            let ext_at = gui_menu::put_extent(w, row_ext)?;
            w.vcall(btn_hold, gui_menu::V_INITIALIZE_LIKE, &[ext_at, proto_btn, 1f32.to_bits()])?;
            let init_label = format!(
                "RB Wheel Hold: {}",
                tsl_render::force_wheel::rb_hold_label(
                    tsl_render::force_wheel::RB_HOLD_ARM_THRESHOLD_DEFAULT_MS
                )
            );
            gui_menu::set_text_at(w, gui_menu::text_params(Class::Button, btn_hold), init_label.as_bytes())?;
            w.wbits(btn_hold + control::FLAGS, control::HIGHLIGHTS, control::HIGHLIGHTS)?;
            w.tcall(
                gui_menu::F_BORDER_SET_PULSING,
                btn_hold + button::HILIGHT + tsl_gui::obj::border::PARAMS,
                &[1, 1, 0],
            )?;
            w.tcall(gui_menu::F_PANEL_ADD_CONTROL, p.panel, &[btn_hold])?;
            w.w32(btn_hold + navigable::LEFT, 0)?;
            w.w32(btn_hold + navigable::RIGHT, 0)?;
            w.reset_scratch();
            p.controls.push(("BTN_RBWHEELHOLD".to_string(), Class::Button, btn_hold));
        }

        // Rename the first four checkboxes plus the 6th row cleanly for Redeemed Combat, TSLRCM,
        // Auto-Updates, Check for Updates, and Floating Damage Numbers; hide only CB_ACTIONMENU
        // whose exact retail extent is now occupied by BTN_RBWHEELHOLD.
        gui_menu::set_visible(w, &p, "CB_ACTIONMENU", false)?;
        set_enabled(w, &p, "CB_ACTIONMENU", false)?;
        p.controls.retain(|c| c.0 != "CB_ACTIONMENU");
        for c in &mut p.controls {
            if c.0 == "CB_ENDROUND" {
                c.0 = "CB_REDEEMED".to_string();
            } else if c.0 == "CB_ENEMYSIGHTED" {
                c.0 = "CB_TSLRCM".to_string();
            } else if c.0 == "CB_MINESIGHTED" {
                c.0 = "CB_AUTOUPDATE".to_string();
            } else if c.0 == "CB_PARTYKILLED" {
                c.0 = "CB_CHECKUPDATE".to_string();
            } else if c.0 == "CB_TRIGGERS" {
                c.0 = "CB_FLOATINGDMG".to_string();
            }
        }
        gui_menu::set_text(w, &p, "CB_REDEEMED", b"Redeemed Combat")?;
        gui_menu::set_text(w, &p, "CB_TSLRCM", b"TSLRCM")?;
        gui_menu::set_text(w, &p, "CB_AUTOUPDATE", b"Auto-Updates")?;
        gui_menu::set_text(w, &p, "CB_CHECKUPDATE", b"Check for Updates")?;
        gui_menu::set_text(w, &p, "CB_FLOATINGDMG", b"Floating Damage Numbers")?;

        // Link directional navigation cleanly across all six visible rows.
        let nav_order: Vec<u32> = [
            "CB_REDEEMED",
            "CB_TSLRCM",
            "CB_AUTOUPDATE",
            "CB_CHECKUPDATE",
            "BTN_RBWHEELHOLD",
            "CB_FLOATINGDMG",
        ]
        .iter()
        .filter_map(|tag| p.get(tag))
        .collect();
        if nav_order.len() >= 2 {
            for (i, &c) in nav_order.iter().enumerate() {
                let up = nav_order[(i + nav_order.len() - 1) % nav_order.len()];
                let down = nav_order[(i + 1) % nav_order.len()];
                w.w32(c + navigable::UP, up)?;
                w.w32(c + navigable::DOWN, down)?;
            }
        }
        set_active(w, &p, "CB_REDEEMED")?;
        Ok(OptionsMods { p, desc, update_check: None, update_status: None, close_for_update: false })
    }

    fn show_rb_wheel_hold(&self, w: &mut MemWorld<ResHost>, cx: &OCtx) -> Res<()> {
        if let Some(c) = self.p.get("BTN_RBWHEELHOLD") {
            let label = format!(
                "RB Wheel Hold: {}",
                tsl_render::force_wheel::rb_hold_label(cx.options.rb_wheel_hold_ms)
            );
            gui_menu::set_text_at(w, gui_menu::text_params(Class::Button, c), label.as_bytes())?;
        }
        Ok(())
    }

    fn step_rb_wheel_hold(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx, forward: bool) -> Res<()> {
        let next = tsl_render::force_wheel::step_rb_hold_ms(cx.options.rb_wheel_hold_ms, forward);
        cx.options.rb_wheel_hold_ms = next;
        self.show_rb_wheel_hold(w, cx)?;
        cx.requests.push(Request::WriteKey {
            section: client_options::REDEMPTION.into(),
            key: client_options::RB_WHEEL_HOLD_MS_KEY.into(),
            value: next.to_string(),
        });
        cx.requests.push(Request::Options(Box::new(cx.options.clone())));
        cx.log.push(format!(
            "options mods: RB Wheel Hold {}",
            tsl_render::force_wheel::rb_hold_label(next)
        ));
        self.describe_tag(w, cx, "BTN_RBWHEELHOLD")
    }

    fn fill(&mut self, w: &mut MemWorld<ResHost>, cx: &OCtx) -> Res<()> {
        set_toggle(
            w,
            &self.p,
            "CB_REDEEMED",
            cx.options.redeemed_combat && cx.options.redeemed_pack_available,
        )?;
        let tslrcm_label: &[u8] = if cx.options.tslrcm_detected {
            b"TSLRCM (Install Override)"
        } else {
            b"TSLRCM (Not Detected)"
        };
        gui_menu::set_text(w, &self.p, "CB_TSLRCM", tslrcm_label)?;
        set_toggle(w, &self.p, "CB_TSLRCM", cx.options.tslrcm_detected)?;
        set_toggle(w, &self.p, "CB_AUTOUPDATE", cx.options.auto_update)?;
        set_toggle(w, &self.p, "CB_CHECKUPDATE", self.update_check.is_some())?;
        set_toggle(w, &self.p, "CB_FLOATINGDMG", cx.options.floating_damage_numbers_enabled())?;
        self.show_rb_wheel_hold(w, cx)?;
        Ok(())
    }

    fn describe_tag(&mut self, w: &mut MemWorld<ResHost>, cx: &OCtx, tag: &str) -> Res<()> {
        let owned: String;
        let text: &[u8] = match tag {
            "CB_REDEEMED" => {
                if cx.options.redeemed_pack_available {
                    b"Redeemed Combat: Enables real-time martial-arts, duelist, Force, and gun-fu combat, the 8-slot KOTOR II action bar, dual Saber & Force forms, and Disturbances in the Force superbosses. Toggle ON or OFF at any time here or press F7 in-game to switch seamlessly between Redeemed Action and Classic KOTOR II."
                } else {
                    b"Redeemed Combat: No combat pack (redeemed_anim.toml) was found beside the executable, in your ProjectRedemption user pack folder, or via --redeemed-pack. Install the Redeemed Combat pack into pack/redeemed_anim.toml to activate this overhaul."
                }
            }
            "CB_TSLRCM" => {
                if cx.options.tslrcm_detected {
                    b"TSLRCM (The Sith Lords Restored Content Mod): Detected directly inside your KOTOR II installation's Override/Workshop files and loaded automatically. Manage TSLRCM through your game installation to disable it."
                } else {
                    b"TSLRCM (The Sith Lords Restored Content Mod): Not detected in your KOTOR II Override folder or Steam Workshop directory. Install TSLRCM into your KOTOR II folder to enable restored content."
                }
            }
            "CB_AUTOUPDATE" => {
                owned = format!(
                    "Auto-Updates ({}): Automatically checks GitHub Releases in the background on startup without delaying launch. When a new version is published, Project Redemption prompts to download, verify (SHA-256), install, and restart automatically.",
                    crate::updater::version_banner()
                );
                owned.as_bytes()
            }
            "CB_CHECKUPDATE" => {
                owned = match &self.update_status {
                    Some(status) => format!("Check for Updates ({}): {status}", crate::updater::version_banner()),
                    None => format!(
                        "Check for Updates ({}): Click to check GitHub Releases right now for a newer Project Redemption version or hotfix build.",
                        crate::updater::version_banner()
                    ),
                };
                owned.as_bytes()
            }
            "BTN_RBWHEELHOLD" => {
                b"RB Wheel Hold Delay: How long to hold RB before opening the Force & Items Wheel (0.25s, 0.50s, 0.75s, 1.00s Default, 1.25s, or 1.50s). Tapping RB shorter than this delay cycles targets without flashing the wheel or slowing time. Takes effect immediately."
            }
            "CB_FLOATINGDMG" => {
                b"Floating Damage Numbers: Shows world-projected combat damage numbers, critical hits, heals, miss/parry callouts, and door or container bash hits in both Classic and Redeemed combat. Default ON."
            }
            "BTN_DEFAULT" => b"Restore default mod settings.",
            "BTN_BACK" => b"Return to the Options menu and save mod preferences.",
            _ => return Ok(()),
        };
        self.desc.set(w, text)
    }

    fn default(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx) -> Res<()> {
        cx.options.redeemed_combat = cx.options.redeemed_pack_available;
        cx.options.auto_update = true;
        cx.options.rb_wheel_hold_ms = tsl_render::force_wheel::RB_HOLD_ARM_THRESHOLD_DEFAULT_MS;
        cx.options.set_floating_damage_numbers(true);
        self.fill(w, cx)?;
        cx.requests.push(Request::WriteKey {
            section: client_options::MODS.into(),
            key: client_options::MOD_REDEEMED_COMBAT_KEY.into(),
            value: u8::from(cx.options.redeemed_combat).to_string(),
        });
        cx.requests.push(Request::WriteKey {
            section: client_options::MODS.into(),
            key: client_options::MOD_AUTO_UPDATE_KEY.into(),
            value: "1".into(),
        });
        cx.requests.push(Request::WriteKey {
            section: client_options::REDEMPTION.into(),
            key: client_options::RB_WHEEL_HOLD_MS_KEY.into(),
            value: cx.options.rb_wheel_hold_ms.to_string(),
        });
        cx.requests.push(Request::WriteKey {
            section: client_options::REDEMPTION.into(),
            key: client_options::FLOATING_DAMAGE_NUMBERS_KEY.into(),
            value: "1".into(),
        });
        cx.requests.push(Request::Options(Box::new(cx.options.clone())));
        cx.log.push(format!(
            "options mods: defaults (redeemed_combat {}, auto_update on, rb_wheel_hold {}, floating_damage_numbers on)",
            if cx.options.redeemed_combat { "on" } else { "off" },
            tsl_render::force_wheel::rb_hold_label(cx.options.rb_wheel_hold_ms),
        ));
        Ok(())
    }
}

impl OptScreen for OptionsMods {
    fn panel(&self) -> &Panel {
        &self.p
    }

    fn opened(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx) -> Res<()> {
        self.fill(w, cx)?;
        self.describe_tag(w, cx, "CB_REDEEMED")?;
        cx.log.push(format!(
            "options mods up (redeemed_combat {}, pack_available {}, tslrcm_detected {}, auto_update {})",
            if cx.options.redeemed_combat { "on" } else { "off" },
            cx.options.redeemed_pack_available,
            cx.options.tslrcm_detected,
            if cx.options.auto_update { "on" } else { "off" },
        ));
        Ok(())
    }

    fn update(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx) -> Res<()> {
        let Some(res) = self.update_check.as_mut().and_then(crate::updater::BackgroundCheck::poll) else {
            return Ok(());
        };
        self.update_check = None;
        let _ = set_toggle(w, &self.p, "CB_CHECKUPDATE", false);
        match res {
            Ok(crate::updater::CheckOutcome::UpToDate { local_version, latest_tag }) => {
                let msg = format!(
                    "You are up to date (installed v{}, latest {}).",
                    local_version.trim_start_matches(['v', 'V']),
                    latest_tag
                );
                cx.log.push(format!("updater: {msg}"));
                self.update_status = Some(msg);
                self.describe_tag(w, cx, "CB_CHECKUPDATE")?;
            }
            Ok(crate::updater::CheckOutcome::Available(offer)) => {
                let msg = format!("Update {} is available!", offer.remote_tag);
                cx.log.push(format!("updater: {msg}"));
                self.update_status = Some(msg);
                self.describe_tag(w, cx, "CB_CHECKUPDATE")?;
                if crate::updater::prompt_user_for_update(&offer) {
                    crate::updater::set_pending_manual_update(offer);
                    self.close_for_update = true;
                } else {
                    crate::updater::record_declined(&offer);
                }
            }
            Err(e) => {
                let msg = format!("Could not reach GitHub Releases: {e}");
                cx.log.push(format!("updater: {msg}"));
                self.update_status = Some(msg);
                self.describe_tag(w, cx, "CB_CHECKUPDATE")?;
            }
        }
        Ok(())
    }

    fn wants_close(&self) -> bool {
        self.close_for_update
    }

    fn input(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx, event: u32) -> Res<Act> {
        match event {
            EV_BACK | 0x2e => Ok(Act::Close),
            0x2a => {
                self.default(w, cx)?;
                Ok(Act::Done)
            }
            0x2d => {
                if self.p.get("BTN_RBWHEELHOLD") == Some(active(w, &self.p)?)
                    && self.p.get("BTN_RBWHEELHOLD").is_some()
                {
                    self.step_rb_wheel_hold(w, cx, true)?;
                    return Ok(Act::Done);
                }
                Ok(Act::Pass)
            }
            0x2f | 0x3f | 0x30 | 0x40 => {
                if self.p.get("BTN_RBWHEELHOLD") == Some(active(w, &self.p)?)
                    && self.p.get("BTN_RBWHEELHOLD").is_some()
                {
                    self.step_rb_wheel_hold(w, cx, matches!(event, 0x30 | 0x40))?;
                    return Ok(Act::Done);
                }
                Ok(Act::Pass)
            }
            _ => Ok(Act::Pass),
        }
    }

    fn clicked(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx, c: u32) -> Res<Act> {
        match self.p.tag(c).unwrap_or("") {
            "BTN_BACK" => return Ok(Act::Close),
            "BTN_DEFAULT" => self.default(w, cx)?,
            "CB_REDEEMED" => {
                if !cx.options.redeemed_pack_available {
                    cx.options.redeemed_combat = false;
                    set_toggle(w, &self.p, "CB_REDEEMED", false)?;
                    cx.log.push("options mods: Redeemed Combat unavailable (no redeemed_anim.toml pack found)".into());
                    self.describe_tag(w, cx, "CB_REDEEMED")?;
                    return Ok(Act::Done);
                }
                cx.options.redeemed_combat = !cx.options.redeemed_combat;
                set_toggle(w, &self.p, "CB_REDEEMED", cx.options.redeemed_combat)?;
                cx.requests.push(Request::WriteKey {
                    section: client_options::MODS.into(),
                    key: client_options::MOD_REDEEMED_COMBAT_KEY.into(),
                    value: u8::from(cx.options.redeemed_combat).to_string(),
                });
                cx.requests.push(Request::Options(Box::new(cx.options.clone())));
                cx.log.push(format!(
                    "options mods: Redeemed Combat {}",
                    if cx.options.redeemed_combat { "on" } else { "off" }
                ));
                self.describe_tag(w, cx, "CB_REDEEMED")?;
            }
            "CB_TSLRCM" => {
                // TSLRCM is baked into the game's Override/Modules folder; keep checkbox synced to
                // true installation state and show its explanation in the description box.
                set_toggle(w, &self.p, "CB_TSLRCM", cx.options.tslrcm_detected)?;
                self.describe_tag(w, cx, "CB_TSLRCM")?;
            }
            "CB_AUTOUPDATE" => {
                cx.options.auto_update = !cx.options.auto_update;
                set_toggle(w, &self.p, "CB_AUTOUPDATE", cx.options.auto_update)?;
                cx.requests.push(Request::WriteKey {
                    section: client_options::MODS.into(),
                    key: client_options::MOD_AUTO_UPDATE_KEY.into(),
                    value: u8::from(cx.options.auto_update).to_string(),
                });
                cx.requests.push(Request::Options(Box::new(cx.options.clone())));
                cx.log.push(format!(
                    "options mods: Auto-Updates {}",
                    if cx.options.auto_update { "on" } else { "off" }
                ));
                self.describe_tag(w, cx, "CB_AUTOUPDATE")?;
            }
            "CB_CHECKUPDATE" => {
                if self.update_check.is_none() {
                    crate::updater::clear_declined();
                    self.update_status = Some("Checking GitHub Releases for updates...".into());
                    self.update_check = Some(crate::updater::BackgroundCheck::spawn());
                    set_toggle(w, &self.p, "CB_CHECKUPDATE", true)?;
                    cx.log.push("updater: manual update check started".into());
                }
                self.describe_tag(w, cx, "CB_CHECKUPDATE")?;
            }
            "BTN_RBWHEELHOLD" => {
                self.step_rb_wheel_hold(w, cx, true)?;
            }
            "CB_FLOATINGDMG" => {
                let next = !cx.options.floating_damage_numbers_enabled();
                cx.options.set_floating_damage_numbers(next);
                set_toggle(w, &self.p, "CB_FLOATINGDMG", next)?;
                cx.requests.push(Request::WriteKey {
                    section: client_options::REDEMPTION.into(),
                    key: client_options::FLOATING_DAMAGE_NUMBERS_KEY.into(),
                    value: u8::from(next).to_string(),
                });
                cx.requests.push(Request::Options(Box::new(cx.options.clone())));
                cx.log.push(format!(
                    "options mods: Floating Damage Numbers {}",
                    if next { "on" } else { "off" }
                ));
                self.describe_tag(w, cx, "CB_FLOATINGDMG")?;
            }
            _ => {}
        }
        Ok(Act::Done)
    }

    fn hovered(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx, c: u32) -> Res<()> {
        let tag = self.p.tag(c).unwrap_or("").to_string();
        self.describe_tag(w, cx, &tag)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client_options::ClientOptions;
    use tsl_gui::world::World;

    struct LiveHoldRestoreGuard(u32);
    impl Drop for LiveHoldRestoreGuard {
        fn drop(&mut self) {
            tsl_render::force_wheel::set_live_rb_hold_threshold_ms(self.0);
        }
    }

    #[test]
    fn rb_wheel_hold_options_labels_and_steps_work_headless() {
        use tsl_render::force_wheel::{
            RB_HOLD_ARM_THRESHOLD_DEFAULT_MS, RB_WHEEL_HOLD_PRESETS_MS, rb_hold_label,
            step_rb_hold_ms,
        };
        let o = ClientOptions::default();
        assert_eq!(o.rb_wheel_hold_ms, RB_HOLD_ARM_THRESHOLD_DEFAULT_MS);
        assert_eq!(o.rb_wheel_hold_ms, 1000);
        let expected_labels = [
            (250, "0.25s"),
            (500, "0.50s"),
            (750, "0.75s"),
            (1000, "1.00s (Default)"),
            (1250, "1.25s"),
            (1500, "1.50s"),
        ];
        assert_eq!(RB_WHEEL_HOLD_PRESETS_MS.len(), expected_labels.len());
        for (ms, label) in expected_labels {
            let got = rb_hold_label(ms);
            assert!(got.is_ascii());
            assert_eq!(got, label);
        }
        assert_eq!(step_rb_hold_ms(1000, true), 1250);
        assert_eq!(step_rb_hold_ms(1500, true), 250);
        assert_eq!(step_rb_hold_ms(250, false), 1500);
        assert_eq!(step_rb_hold_ms(1000, false), 750);
    }

    #[test]
    fn mods_rb_wheel_hold_button_has_zero_overlap_cycles_persists_and_drives_live_wheel() {
        use tsl_render::force_wheel::{
            FORCE_WHEEL_TIME_SCALE, ForceWheelCastContext, ForceWheelSfx, ForceWheelState,
            live_rb_hold_threshold_ms, set_live_rb_hold_threshold_ms,
        };
        use tsl_render::gamepad::{PadFrame, button as pad_btn};

        let Some(game) = tsl_render::steam_install() else { return };
        let _restore = LiveHoldRestoreGuard(live_rb_hold_threshold_ms());
        set_live_rb_hold_threshold_ms(1000);

        for (width, height) in [(1280u32, 720u32), (2560, 1440)] {
            let mut w = crate::gui::Gui::world(&game, None, width, height).expect("GUI world");
            let mut s = OptionsMods::new(&mut w).expect("Mods screen");
            let btn_hold = s.p.get("BTN_RBWHEELHOLD").expect("BTN_RBWHEELHOLD created");
            let hold_ext = gui_menu::extent_of(&mut w, btn_hold + control::EXTENT).unwrap();
            assert!(
                hold_ext[2] > 0 && hold_ext[3] > 0,
                "BTN_RBWHEELHOLD has non-zero size at {width}x{height}"
            );
            assert_ne!(
                w.r32(btn_hold + control::FLAGS).unwrap() & control::HIGHLIGHTS,
                0,
                "BTN_RBWHEELHOLD must retain hover/focus highlight flag"
            );
            // Must sit strictly inside LBL_BAR4 with ZERO overlap against every visible sibling control.
            if let Some(bar4_ctl) = s.p.get("LBL_BAR4") {
                let bar4 = gui_menu::extent_of(&mut w, bar4_ctl + control::EXTENT).unwrap();
                assert!(
                    hold_ext[0] >= bar4[0]
                        && hold_ext[1] >= bar4[1]
                        && hold_ext[0] + hold_ext[2] <= bar4[0] + bar4[2]
                        && hold_ext[1] + hold_ext[3] <= bar4[1] + bar4[3],
                    "BTN_RBWHEELHOLD {hold_ext:?} must fit cleanly inside LBL_BAR4 {bar4:?} at {width}x{height}"
                );
            }
            let overlaps = |a: [i32; 4], b: [i32; 4]| {
                a[0] < b[0] + b[2] && a[0] + a[2] > b[0] && a[1] < b[1] + b[3] && a[1] + a[3] > b[1]
            };
            for tag in [
                "CB_REDEEMED",
                "CB_TSLRCM",
                "CB_AUTOUPDATE",
                "CB_CHECKUPDATE",
                "CB_FLOATINGDMG",
                "LB_DETAILS",
                "BTN_DEFAULT",
                "BTN_BACK",
                "LBL_TITLE",
            ] {
                if let Some(other) = s.p.get(tag) {
                    let o_ext = gui_menu::extent_of(&mut w, other + control::EXTENT).unwrap();
                    assert!(
                        !overlaps(hold_ext, o_ext),
                        "BTN_RBWHEELHOLD {hold_ext:?} overlaps {tag} {o_ext:?} at {width}x{height}"
                    );
                }
            }

            // Directional nav links CB_CHECKUPDATE <-> BTN_RBWHEELHOLD <-> CB_FLOATINGDMG <-> CB_REDEEMED cleanly.
            let cb_check = s.p.get("CB_CHECKUPDATE").unwrap();
            let cb_float = s.p.get("CB_FLOATINGDMG").expect("CB_FLOATINGDMG exposed");
            let cb_red = s.p.get("CB_REDEEMED").unwrap();
            assert_eq!(w.r32(cb_check + navigable::DOWN).unwrap(), btn_hold);
            assert_eq!(w.r32(btn_hold + navigable::UP).unwrap(), cb_check);
            assert_eq!(w.r32(btn_hold + navigable::DOWN).unwrap(), cb_float);
            assert_eq!(w.r32(cb_float + navigable::UP).unwrap(), btn_hold);
            assert_eq!(w.r32(cb_float + navigable::DOWN).unwrap(), cb_red);
            assert_eq!(w.r32(cb_red + navigable::UP).unwrap(), cb_float);

            // Verify Floating Damage Numbers label, pure 7-bit ASCII description, zero overlap, toggle & persistence.
            let float_ext = gui_menu::extent_of(&mut w, cb_float + control::EXTENT).unwrap();
            assert!(float_ext[2] > 0 && float_ext[3] > 0);
            let float_lbl = w.exo_get(gui_menu::text_params(Class::Button, cb_float)).unwrap();
            assert_eq!(float_lbl, b"Floating Damage Numbers");
            assert!(String::from_utf8_lossy(&float_lbl).is_ascii());
            for tag in [
                "CB_REDEEMED",
                "CB_TSLRCM",
                "CB_AUTOUPDATE",
                "CB_CHECKUPDATE",
                "BTN_RBWHEELHOLD",
                "LB_DETAILS",
                "BTN_DEFAULT",
                "BTN_BACK",
                "LBL_TITLE",
            ] {
                if let Some(other) = s.p.get(tag) {
                    let o_ext = gui_menu::extent_of(&mut w, other + control::EXTENT).unwrap();
                    assert!(
                        !overlaps(float_ext, o_ext),
                        "CB_FLOATINGDMG {float_ext:?} overlaps {tag} {o_ext:?} at {width}x{height}"
                    );
                }
            }

            let (mut tables, mut log, mut requests, mut options) =
                (Default::default(), Vec::new(), Vec::new(), ClientOptions::default());
            let mut cx = OCtx {
                tables: &mut tables,
                log: &mut log,
                requests: &mut requests,
                options: &mut options,
            };
            s.opened(&mut w, &mut cx).unwrap();
            let init_txt = w.exo_get(gui_menu::text_params(Class::Button, btn_hold)).unwrap();
            assert_eq!(init_txt, b"RB Wheel Hold: 1.00s (Default)");

            // Hover populates LB_DETAILS with pure-ASCII description.
            s.hovered(&mut w, &mut cx, btn_hold).unwrap();
            let desc_txt = w.exo_get(gui_menu::text_params(Class::Label, s.desc.label)).unwrap();
            let desc_str = String::from_utf8_lossy(&desc_txt);
            assert!(desc_str.is_ascii(), "description must be pure ASCII: {desc_str}");
            assert!(desc_str.contains("1.00s Default"), "description missing default: {desc_str}");

            // Clicking cycles 1000 -> 1250 -> 1500 -> 250 -> 500 -> 750 -> 1000, emitting WriteKey + Options!
            let cycle = [
                (1250u32, "RB Wheel Hold: 1.25s"),
                (1500, "RB Wheel Hold: 1.50s"),
                (250, "RB Wheel Hold: 0.25s"),
                (500, "RB Wheel Hold: 0.50s"),
                (750, "RB Wheel Hold: 0.75s"),
                (1000, "RB Wheel Hold: 1.00s (Default)"),
            ];
            for (want_ms, want_label) in cycle {
                cx.requests.clear();
                s.clicked(&mut w, &mut cx, btn_hold).unwrap();
                assert_eq!(cx.options.rb_wheel_hold_ms, want_ms);
                assert_eq!(
                    w.exo_get(gui_menu::text_params(Class::Button, btn_hold)).unwrap(),
                    want_label.as_bytes()
                );
                assert!(
                    cx.requests.iter().any(|r| matches!(
                        r,
                        Request::WriteKey { section, key, value }
                            if section == client_options::REDEMPTION
                                && key == client_options::RB_WHEEL_HOLD_MS_KEY
                                && value == &want_ms.to_string()
                    )),
                    "must emit WriteKey RbWheelHoldMs={want_ms}"
                );
                assert!(
                    cx.requests.iter().any(|r| matches!(r, Request::Options(o) if o.rb_wheel_hold_ms == want_ms)),
                    "must emit Request::Options with rb_wheel_hold_ms={want_ms}"
                );
            }

            // Left arrow (0x2f) steps backward (1000 -> 750 -> 500 -> 250); apply live to ForceWheelState!
            set_active(&mut w, &s.p, "BTN_RBWHEELHOLD").unwrap();
            s.input(&mut w, &mut cx, 0x2f).unwrap();
            assert_eq!(cx.options.rb_wheel_hold_ms, 750);
            s.input(&mut w, &mut cx, 0x2f).unwrap();
            assert_eq!(cx.options.rb_wheel_hold_ms, 500);
            s.input(&mut w, &mut cx, 0x2f).unwrap();
            assert_eq!(cx.options.rb_wheel_hold_ms, 250);

            // Live wiring check on 1280x720 pass: 0.25 s -> 1.50 s -> Default (1.00 s).
            if width == 1280 {
                let mut fw = ForceWheelState::new();
                fw.sync_known_powers(&[26, 35, 37, 28]);
                let fw_ctx = ForceWheelCastContext::default();
                let rb = PadFrame { buttons: 1 << pad_btn::RIGHT_SHOULDER, ..PadFrame::default() };

                set_live_rb_hold_threshold_ms(cx.options.rb_wheel_hold_ms); // 250 ms
                let pre25 = fw.step_pad(&rb, 0.24, &fw_ctx);
                assert!(!fw.is_open() && pre25.sfx.is_empty() && pre25.time_scale == 1.0);
                let open25 = fw.step_pad(&rb, 0.01, &fw_ctx);
                assert!(fw.is_open() && open25.sfx.contains(&ForceWheelSfx::Open));
                assert!((open25.time_scale - FORCE_WHEEL_TIME_SCALE).abs() < 1e-5);
                let _ = fw.step_pad(&PadFrame::default(), 0.05, &fw_ctx);

                // Step to 1.50 s via Right arrow / Enter (250 -> 500 -> 750 -> 1000 -> 1250 -> 1500)
                s.input(&mut w, &mut cx, 0x30).unwrap(); // 500
                s.input(&mut w, &mut cx, 0x30).unwrap(); // 750
                s.input(&mut w, &mut cx, 0x2d).unwrap(); // 1000
                s.input(&mut w, &mut cx, 0x2d).unwrap(); // 1250
                s.input(&mut w, &mut cx, 0x2d).unwrap(); // 1500
                assert_eq!(cx.options.rb_wheel_hold_ms, 1500);
                set_live_rb_hold_threshold_ms(cx.options.rb_wheel_hold_ms);
                for step_s in [0.20f32, 0.20, 0.20, 0.20, 0.20, 0.20, 0.20, 0.09] {
                    let pre = fw.step_pad(&rb, step_s, &fw_ctx);
                    assert!(!fw.is_open() && pre.sfx.is_empty() && pre.time_scale == 1.0);
                }
                let open150 = fw.step_pad(&rb, 0.01, &fw_ctx); // 1.50 s
                assert!(fw.is_open() && open150.sfx.contains(&ForceWheelSfx::Open));
                let _ = fw.step_pad(&PadFrame::default(), 0.05, &fw_ctx);

                // Persist to INI text & reload cleanly.
                let saved_ini = cx.options.written("");
                let reloaded = ClientOptions::from_ini(&saved_ini);
                assert_eq!(reloaded.rb_wheel_hold_ms, 1500);
            }

            // Default button restores 1000 ms (1.00s (Default)) and Floating Damage Numbers ON.
            cx.requests.clear();
            s.hovered(&mut w, &mut cx, cb_float).unwrap();
            let f_desc = w.exo_get(gui_menu::text_params(Class::Label, s.desc.label)).unwrap();
            let f_desc_str = String::from_utf8_lossy(&f_desc);
            assert!(f_desc_str.is_ascii() && f_desc_str.contains("Floating Damage Numbers"));

            s.clicked(&mut w, &mut cx, cb_float).unwrap();
            assert!(!cx.options.floating_damage_numbers_enabled());
            assert!(cx.requests.iter().any(|r| matches!(
                r,
                Request::WriteKey { section, key, value }
                    if section == client_options::REDEMPTION
                        && key == client_options::FLOATING_DAMAGE_NUMBERS_KEY
                        && value == "0"
            )));

            cx.requests.clear();
            s.clicked(&mut w, &mut cx, s.p.get("BTN_DEFAULT").unwrap()).unwrap();
            assert_eq!(cx.options.rb_wheel_hold_ms, 1000);
            assert!(cx.options.floating_damage_numbers_enabled());
            assert_eq!(
                w.exo_get(gui_menu::text_params(Class::Button, btn_hold)).unwrap(),
                b"RB Wheel Hold: 1.00s (Default)"
            );
            assert!(cx.requests.iter().any(|r| matches!(
                r,
                Request::WriteKey { section, key, value }
                    if section == client_options::REDEMPTION
                        && key == client_options::RB_WHEEL_HOLD_MS_KEY
                        && value == "1000"
            )));
            assert!(cx.requests.iter().any(|r| matches!(
                r,
                Request::WriteKey { section, key, value }
                    if section == client_options::REDEMPTION
                        && key == client_options::FLOATING_DAMAGE_NUMBERS_KEY
                        && value == "1"
            )));
        }
    }
}
