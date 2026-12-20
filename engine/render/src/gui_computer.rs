//! The computer terminal's conversation window (CSWGuiDialogComputer, computer_p.gui; "Galaxy
//! map and terminal screens"): what a conversation whose DLG has ConversationType 1 shows in place of the
//! cinematic bars (CGuiInGame::IsCameraDialog is false for it: no camera, no looks).

use tsl_gui::mem::MemWorld;
use tsl_gui::obj::{control, listbox};
use tsl_gui::world::{Mem, Res, World};

use crate::gui::ResHost;
use crate::gui_dialog::{EV_ACCEPT, EV_REPLY_1, flag};
use crate::gui_menu::{self, Panel, TextBox};

const MAX_REPLIES: usize = 30;
/// The terminal's loop and its volume (the constructor's SetVolume(0x1e)).
pub const LOOP_SOUND: &str = "computer_lp_04";
pub const LOOP_VOLUME: u8 = 0x1e;

/// What the constructor and the two panel virtuals do to the loop, in order (the model of the source's calls).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Loop {
    /// `new CExoSoundSource(resref)`.
    Make(&'static str),
    SetLooping(bool),
    SetVolume(u8),
    /// virtual method: CExoSoundSource::Play.
    Play,
    /// virtual method: Decref, which shuts the source down.
    ShutDown,
}

/// The constructor's calls on the loop.
pub fn loop_made() -> Vec<Loop> {
    vec![Loop::Make(LOOP_SOUND), Loop::SetLooping(true), Loop::SetVolume(LOOP_VOLUME)]
}

/// CSWGuiDialogComputerCamera's constructor (the symbol says CSWGuiBlackenedLabel: it is inlined there
/// computercam_p.gui, a CSWGuiDialog with the LBL_RETURN label ): the panel takes the window's whole size at
/// its own left and top, and LBL_RETURN is centred across it (`(window - its width) / 2`, C division) and put
/// `scale x 75` above the bottom (`ftol(window height - scale x 75.0)`, scale). Returns the panel's
/// extent and the label's (left, top, width, height).
pub fn camera_extents(window: (i32, i32), panel_at: (i32, i32), label: (i32, i32)) -> ([i32; 4], [i32; 4]) {
    let scale = gui_menu::gui_scale(window.0);
    let top = (f64::from(window.1) - f64::from(scale) * 75.0) as i32;
    ([panel_at.0, panel_at.1, window.0, window.1], [(window.0 - label.0) / 2, top, label.0, label.1])
}

/// (the camera dialog's setter): bit 1 of the word is the argument's bit 0.
pub fn camera_flag(word: u32, on: u32) -> u32 {
    word & !2 | (on & 1) << 1
}

/// virtual method: the argument back (the resolution strings it builds are not kept).
#[allow(dead_code)]
pub fn panel_query_state(arg: u32) -> u32 {
    arg
}
const SELECTED: [f32; 3] = tsl_render::gui_colours::WHITE;
/// A label's text colour within the label.
const LABEL_TEXT_COLOR: u32 = LABEL_PARAMS + tsl_gui::obj::text::P_COLOR;
/// The constructor's loads in its order.
const LOADS: [&str; 20] = [
    "LB_MESSAGE", "LB_REPLIES", "LBL_COMP_SKILL", "LBL_COMP_SKILL_VAL", "LBL_REP_SKILL", "LBL_REP_SKILL_VAL", "LBL_COMP_SPIKES", "LBL_COMP_SPIKES_VAL", "LBL_REP_UNITS", "LBL_REP_UNITS_VAL", "LBL_BAR1",
    "LBL_BAR2", "LBL_BAR3", "LBL_BAR4", "LBL_BAR5", "LBL_BAR6", "LBL_BAR7", "LBL_BAR8", "LBL_BAR9", "LBL_BAR10",
];
const V_INITIALIZE_LIKE: u32 = 0x98;
const F_SET_FONT_RENAME: u32 = 0x0041_6e10;
const F_SET_COLOR: u32 = 0x0041_7010;
const LABEL_PARAMS: u32 = 0xf0;

pub struct CameraPanel {
    pub p: Panel,
    pub up: bool,
}

impl CameraPanel {
    /// after CSWGuiDialog's constructor: computercam_p loaded, the panel's extent the window's size at its own
    /// left and top, LBL_RETURN loaded, then centred and `scale x 75` above the bottom.
    pub fn new(w: &mut MemWorld<ResHost>) -> Res<CameraPanel> {
        let p = gui_menu::build(w, "computercam_p", &[("LBL_RETURN", 1), ("LBL_MESSAGE", 1)])?;
        let window = (w.ri32(tsl_gui::addr::SCREEN_WIDTH)?, w.ri32(tsl_gui::addr::SCREEN_HEIGHT)?);
        let pe = w.rext(p.panel + tsl_gui::obj::panel::EXTENT)?;
        let label = p.get("LBL_RETURN").unwrap_or(0);
        let le = w.rext(label + control::EXTENT)?;
        let (panel_extent, label_extent) = camera_extents(window, (pe.left, pe.top), (le.width, le.height));
        let at = gui_menu::put_extent(w, panel_extent)?;
        w.vcall(p.panel, 0x04, &[at])?;
        if label != 0 {
            let at = gui_menu::put_extent(w, label_extent)?;
            w.vcall(label, 0x04, &[at])?;
        }
        w.reset_scratch();
        Ok(CameraPanel { p, up: false })
    }

    pub fn set_return_shown(&mut self, w: &mut MemWorld<ResHost>, flag: u32) -> Res<()> {
        if let Some(label) = self.p.get("LBL_RETURN") {
            let word = w.r32(label + control::FLAGS)?;
            w.w32(label + control::FLAGS, camera_flag(word, flag))?;
        }
        Ok(())
    }

    /// Updates LBL_MESSAGE on the computer camera overlay when present (holo logs).
    pub fn set_message(&self, w: &mut MemWorld<ResHost>, text: &[u8]) -> Res<()> {
        if let Some(msg) = self.p.get("LBL_MESSAGE") {
            crate::gui_dialog::set_text(w, msg, text)?;
            flag(w, msg, control::VISIBLE, !text.is_empty())?;
        }
        Ok(())
    }

    /// Whether LBL_RETURN is shown.
    pub fn return_shown(&self, w: &mut MemWorld<ResHost>) -> bool {
        self.p.get("LBL_RETURN").is_some_and(|l| w.r32(l + control::FLAGS).is_ok_and(|f| f & control::VISIBLE != 0))
    }
}

/// What UpdateSkills reads (the leader's ranks, the party's spikes and parts).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Skills {
    pub computer: i32,
    pub repair: i32,
    pub spikes: i32,
    pub parts: i32,
}

pub struct Computer {
    p: Panel,
    list: u32,
    labels: Vec<u32>,
    message: TextBox,
    count: usize,
    shown: Vec<usize>,
    current: i32,
    message_mode: bool,
    highlighted: Option<u32>,
    pub skills: Skills,
    /// : the replies' text colour (the list prototype's).
    pub normal: [f32; 3],
    /// The loop's source (`ui_audio`, when there is sound) and the calls made on it, for the log and the tests.
    sound: Option<tsl_audio::system::SourceId>,
    pub loop_calls: Vec<Loop>,
    /// The computer camera dialog that takes the window's place for a placed camera's entry.
    pub camera: Option<CameraPanel>,
}

fn vector(w: &mut MemWorld<ResHost>, v: [f32; 3]) -> Res<u32> {
    let at = w.scratch(12)?;
    for (i, c) in v.iter().enumerate() {
        w.wf32(at + 4 * i as u32, *c)?;
    }
    Ok(at)
}

fn set_color(w: &mut MemWorld<ResHost>, label: u32, colour: [f32; 3]) -> Res<()> {
    let v = vector(w, colour)?;
    w.tcall(F_SET_COLOR, label + LABEL_PARAMS, &[v])?;
    Ok(())
}

impl Computer {
    pub fn new(w: &mut MemWorld<ResHost>) -> Res<Computer> {
        let mut labels = Vec::with_capacity(MAX_REPLIES);
        for _ in 0..MAX_REPLIES {
            labels.push(w.new_control(tsl_gui::snapshot::Class::Label)?);
        }
        let loads: Vec<(&str, u32)> = LOADS.iter().map(|t| (*t, 1)).collect();
        let p = gui_menu::build(w, "computer_p", &loads)?;
        let (Some(list), Some(message)) = (p.get("LB_REPLIES"), p.get("LB_MESSAGE")) else { return Err(tsl_gui::Stop::Fault(p.panel)) };
        // Each reply label like LB_REPLIES' PROTOITEM (its colour with it), as wide as the list inside its padding, 20
        // high, with the events 0 and 1.
        let proto = w.r32(list + listbox::PROTO)?;
        let width = w.ri32(list + listbox::INNER_WIDTH)? - 2 * i32::from(w.r8(list + listbox::PADDING)?);
        for &l in &labels {
            let at = w.scratch(16)?;
            for (i, v) in [0, 0, width, 20].iter().enumerate() {
                w.wi32(at + 4 * i as u32, *v)?;
            }
            w.vcall(l, V_INITIALIZE_LIKE, &[at, proto, 1f32.to_bits()])?;
            w.reset_scratch();
        }
        let message = TextBox::like_proto(w, message, None)?;
        let mproto = w.r32(message.list + listbox::PROTO)?;
        let mut normal = [0f32; 3];
        if mproto != 0 {
            for (i, v) in normal.iter_mut().enumerate() {
                *v = w.rf32(mproto + LABEL_TEXT_COLOR + 4 * i as u32)?;
            }
        }
        set_color(w, message.label, normal)?;
        w.reset_scratch();
        // The loop sound the constructor makes: computer_lp_04, looping, volume 0x1e.
        let sound = crate::ui_audio::with(|a| a.sample_loop_new(LOOP_SOUND, true, LOOP_VOLUME));
        let camera = CameraPanel::new(w).ok();
        Ok(Computer { p, list, labels, message, count: 0, shown: Vec::new(), current: -1, message_mode: false, highlighted: None, skills: Skills::default(), normal, sound, loop_calls: loop_made(), camera })
    }

    /// The panels drawn: the computer camera dialog while it is up in the window's place, else the window.
    pub fn panels(&self) -> Vec<u32> {
        match self.camera.as_ref() {
            Some(c) if c.up => vec![c.p.panel],
            _ => vec![self.p.panel],
        }
    }

    #[allow(dead_code)]
    pub fn panel(&self) -> &Panel {
        &self.p
    }

    pub fn attach(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        crate::gui_dialog::clear_capture(w)?;
        let m = w.manager;
        w.tcall(gui_menu::F_ADD_PANEL, m, &[self.p.panel, 0, 1])?;
        w.reset_scratch();
        // virtual method: the loop plays, then the base class's OnPanelAdded (run by AddPanel here).
        self.loop_calls.push(Loop::Play);
        if let Some(id) = self.sound {
            crate::ui_audio::with(|a| a.sample_loop_play(id));
        }
        Ok(())
    }

    fn reset_labels(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        for &l in &self.labels {
            set_color(w, l, self.normal)?;
            crate::gui_dialog::set_text(w, l, b"")?;
        }
        self.highlighted = None;
        Ok(())
    }

    pub fn detach(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        crate::gui_dialog::clear_capture(w)?;
        let m = w.manager;
        w.tcall(gui_menu::F_REMOVE_PANEL, m, &[self.p.panel])?;
        let _ = self.reset_labels(w);
        if let Some(cam) = self.camera.as_ref() {
            let _ = cam.set_message(w, b"");
        }
        w.reset_scratch();
        // virtual method: the source's Decref.
        self.loop_calls.push(Loop::ShutDown);
        if let Some(id) = self.sound {
            crate::ui_audio::with(|a| a.sample_loop_stop(id));
        }
        Ok(())
    }

    pub fn is_message(&self) -> bool {
        self.message_mode
    }

    /// UpdateSkills: the four numbers into their labels.
    fn update_skills(&self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let s = self.skills;
        for (tag, v) in [("LBL_COMP_SKILL_VAL", s.computer), ("LBL_REP_SKILL_VAL", s.repair), ("LBL_COMP_SPIKES_VAL", s.spikes), ("LBL_REP_UNITS_VAL", s.parts)] {
            gui_menu::set_text(w, &self.p, tag, v.to_string().as_bytes())?;
        }
        Ok(())
    }

    /// The reply rectangles on screen, in the order shown (the panel's origin plus the label's extent).
    pub fn reply_rects(&self, w: &mut MemWorld<ResHost>) -> Res<Vec<[i32; 4]>> {
        let p = [w.ri32(self.p.panel + 4)?, w.ri32(self.p.panel + 8)?];
        let mut out = Vec::new();
        for &i in &self.shown {
            let l = self.labels[i];
            out.push([p[0] + w.ri32(l + 4)?, p[1] + w.ri32(l + 8)?, w.ri32(l + 0xc)?, w.ri32(l + 0x10)?]);
        }
        Ok(out)
    }

    /// The player's turn: virtual method (SetReplies, then UpdateSkills) and the line.
    pub fn show_replies(&mut self, w: &mut MemWorld<ResHost>, entry: &[u8], replies: &[Vec<u8>]) -> Res<()> {
        self.message_mode = false;
        self.reset_labels(w)?;
        self.update_skills(w)?;
        self.message.set(w, entry)?;
        if let Some(cam) = self.camera.as_ref() {
            cam.set_message(w, entry)?;
        }
        flag(w, self.message.list, control::VISIBLE, true)?;
        // SetReplies: "N. text" in each label, the labels as the list's items.
        self.count = replies.len().min(MAX_REPLIES);
        self.shown.clear();
        let mut items = Vec::new();
        for (i, reply) in replies.iter().take(self.count).enumerate() {
            if reply.is_empty() {
                continue;
            }
            let l = self.labels[i];
            let mut line = format!("{}. ", i + 1).into_bytes();
            line.extend_from_slice(reply);
            crate::gui_dialog::set_text(w, l, &line)?;
            w.tcall(F_SET_FONT_RENAME, l + LABEL_PARAMS, &[])?;
            let mut e = [w.ri32(l + 4)?, w.ri32(l + 8)?, w.ri32(l + 0xc)?, w.ri32(l + 0x10)?];
            e[3] = w.vcall(l + tsl_gui::obj::label::TEXT, 0x08, &[])? as i32;
            let at = w.scratch(16)?;
            for (k, v) in e.iter().enumerate() {
                w.wi32(at + 4 * k as u32, *v)?;
            }
            w.vcall(l, 0x04, &[at])?;
            items.push(l);
            self.shown.push(i);
            w.reset_scratch();
        }
        if std::env::var_os("TSL_VIEW_DEBUG").is_some() {
            eprintln!("computer: {} replies, {} shown", replies.len(), items.len());
        }
        let array = w.scratch(4 * items.len().max(1) as u32)?;
        for (i, l) in items.iter().enumerate() {
            w.w32(array + 4 * i as u32, *l)?;
        }
        let list = w.scratch(12)?;
        w.w32(list, array)?;
        w.wi32(list + 4, items.len() as i32)?;
        w.wi32(list + 8, items.len() as i32)?;
        w.tcall(gui_menu::F_LB_SET_ITEMS, self.list, &[list, 0, 0, 1])?;
        flag(w, self.list, control::VISIBLE, true)?;
        w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, self.p.panel, &[self.list, 0])?;
        self.current = 0;
        w.tcall(gui_menu::F_LB_SET_SELECTED, self.list, &[0, 0])?;
        let bottom = w.r16(self.list + listbox::BOTTOM)? as i16 as i32;
        let n = w.ri32(self.list + listbox::ITEM_COUNT)?;
        w.wbits(self.list + listbox::FLAGS, listbox::DRAW_SCROLLBAR, if bottom < n - 1 { listbox::DRAW_SCROLLBAR } else { 0 })?;
        let m = w.manager;
        crate::gui_dialog::clear_capture(w)?;
        let (mx, my) = (w.r32(m + tsl_gui::obj::manager::MOUSE_X)?, w.r32(m + tsl_gui::obj::manager::MOUSE_Y)?);
        w.tcall(crate::gui::F_MOUSE_MOVE, m, &[mx, my])?;
        w.reset_scratch();
        self.highlight(w)
    }

    /// The speaker's line with no replies to pick: LB_MESSAGE alone, the replies cleared.
    pub fn show_message(&mut self, w: &mut MemWorld<ResHost>, entry: &[u8]) -> Res<()> {
        crate::gui_dialog::clear_capture(w)?;
        self.message_mode = true;
        self.reset_labels(w)?;
        self.update_skills(w)?;
        self.message.set(w, entry)?;
        if let Some(cam) = self.camera.as_ref() {
            cam.set_message(w, entry)?;
        }
        flag(w, self.message.list, control::VISIBLE, true)?;
        w.tcall(gui_menu::F_LB_CLEAR, self.list, &[])?;
        flag(w, self.list, control::VISIBLE, false)?;
        self.shown.clear();
        self.count = 0;
        self.current = -1;
        w.reset_scratch();
        Ok(())
    }

    fn selected(&self, w: &mut MemWorld<ResHost>) -> Res<Option<usize>> {
        let s = w.r16(self.list + listbox::SELECTED)? as i16;
        Ok(usize::try_from(s).ok().and_then(|s| self.shown.get(s).copied()))
    }

    fn highlight(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        if self.message_mode {
            return Ok(());
        }
        let now = self.selected(w)?.map(|i| self.labels[i]);
        if now != self.highlighted {
            if let Some(l) = self.highlighted {
                set_color(w, l, self.normal)?;
            }
            if let Some(l) = now {
                set_color(w, l, SELECTED)?;
            }
            self.highlighted = now;
        }
        w.reset_scratch();
        Ok(())
    }

    /// virtual method then CSWGuiDialog::HandleInputEvent: 0x39 and 0x3a press up and down on LB_MESSAGE
    /// a number picks that reply, accept the selected one (or ends a message), up and down move the selection.
    pub fn input(&mut self, w: &mut MemWorld<ResHost>, event: u32) -> Res<Option<usize>> {
        if event == 0x39 || event == 0x3a {
            let up_down = if event == 0x39 { 0x31 } else { 0x32 };
            w.tcall(0x0040_eaa0, self.message.list, &[up_down, 1]).ok();
            w.reset_scratch();
            return Ok(None);
        }
        if self.message_mode {
            if event == EV_ACCEPT || event == 0x2d {
                return Ok(Some(0));
            }
            return Ok(None);
        }
        match event {
            e if (EV_REPLY_1..=EV_REPLY_1 + 8).contains(&e) => {
                let i = (e - EV_REPLY_1) as usize;
                if i < self.count {
                    crate::gui_hud::play_gui_sound(w, 0);
                    return Ok(Some(i));
                }
            }
            EV_ACCEPT | 0x2d => {
                if let Some(i) = self.selected(w)? {
                    crate::gui_hud::play_gui_sound(w, 0);
                    return Ok(Some(i));
                }
            }
            0x31 | 0x3d if self.current > 0 => self.current -= 1,
            0x32 | 0x3e if self.current < self.count as i32 - 1 => self.current += 1,
            _ => {}
        }
        w.tcall(gui_menu::F_PANEL_HANDLE_INPUT, self.p.panel, &[event, 1])?;
        w.reset_scratch();
        self.highlight(w)?;
        Ok(None)
    }

    pub fn mouse_moved(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        self.highlight(w)
    }

    /// The replies shown (SetReplies' count).
    pub fn reply_count(&self) -> i32 {
        self.count as i32
    }

    pub fn is_reply_control(&self, c: u32) -> bool {
        c == self.list || self.labels.contains(&c)
    }

    pub fn over_reply_scrollbar(&self, w: &mut MemWorld<ResHost>) -> bool {
        crate::gui_dialog::over_listbox_scrollbar(w, self.list)
    }

    pub fn clicked(&mut self, w: &mut MemWorld<ResHost>, over: u32) -> Res<Option<usize>> {
        if self.message_mode {
            return Ok(Some(0));
        }
        if over == self.list || self.labels.contains(&over) {
            if over == self.list && crate::gui_dialog::over_listbox_scrollbar(w, self.list) {
                return Ok(None);
            }
            let picked = self.selected(w)?;
            if picked.is_some() {
                crate::gui_hud::play_gui_sound(w, 0);
            }
            return Ok(picked);
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// sound, and in order: made looping at volume 30, played when the panel is added
    /// shut down when it is removed; virtual method hands its argument back.
    #[test]
    fn the_camera_dialog_covers_the_window_and_centres_its_return_label() {
        // 1280 x 720: the scale is 1 (a width of 1022 or less to 2045 gives 1.0 + 0.5 per 1024 past 1022: 1280 - 1022
        // = 258, under 1024, so 1.0).
        let (p, l) = camera_extents((1280, 720), (0, 0), (300, 40));
        assert_eq!(p, [0, 0, 1280, 720]);
        assert_eq!(l, [490, 720 - 75, 300, 40]);
        // A window 2100 wide has the scale 1.5: 2100 - 1022 = 1078, one whole 1024.
        let (_, l) = camera_extents((2100, 1200), (0, 0), (301, 40));
        assert_eq!(l, [(2100 - 301) / 2, (1200.0 - 1.5 * 75.0) as i32, 301, 40]);
        assert_eq!(camera_flag(0b1101, 1), 0b1111);
        assert_eq!(camera_flag(0b1111, 2), 0b1101);
    }

    #[test]
    fn the_camera_dialog_takes_the_terminals_place_while_a_placed_camera_shows() {
        let Some(game) = tsl_render::steam_install() else { return };
        let mut w = crate::gui::Gui::world(&game, None, 1280, 720).expect("the GUI's world");
        let mut c = Computer::new(&mut w).expect("the computer window");
        let terminal = c.panels();
        let camera = c.camera.as_mut().expect("computercam_p");
        let pe = w.rext(camera.p.panel + tsl_gui::obj::panel::EXTENT).unwrap();
        assert_eq!([pe.width, pe.height], [1280, 720]);
        let label = camera.p.get("LBL_RETURN").expect("LBL_RETURN");
        let le = w.rext(label + control::EXTENT).unwrap();
        let (_, expected) = camera_extents((1280, 720), (pe.left, pe.top), (le.width, le.height));
        assert_eq!([le.left, le.top, le.width, le.height], expected);
        camera.set_return_shown(&mut w, 0).unwrap();
        assert!(!camera.return_shown(&mut w));
        camera.set_return_shown(&mut w, 1).unwrap();
        assert!(camera.return_shown(&mut w));
        let panel = camera.p.panel;
        camera.up = true;
        assert_eq!(c.panels(), [panel]);
        c.camera.as_mut().unwrap().up = false;
        assert_eq!(c.panels(), terminal);
    }

    #[test]
    fn the_replies_take_the_prototypes_colour_and_white_when_selected() {
        assert_eq!(SELECTED, [1.0; 3]);
        let Some(game) = tsl_render::steam_install() else { return };
        let mut w = crate::gui::Gui::world(&game, None, 1280, 720).expect("world");
        let c = Computer::new(&mut w).expect("computer");
        let colour = |w: &mut MemWorld<ResHost>, c: u32| [0, 4, 8].map(|i| w.rf32(c + LABEL_TEXT_COLOR + i).unwrap());
        let replies = w.r32(c.list + listbox::PROTO).unwrap();
        let message = w.r32(c.message.list + listbox::PROTO).unwrap();
        assert_eq!(colour(&mut w, c.labels[0]), colour(&mut w, replies));
        assert_eq!(c.normal, colour(&mut w, message));
        assert_eq!(colour(&mut w, c.message.label), c.normal);
        let extent = |w: &mut MemWorld<ResHost>, c: u32| (1..5).map(|i| w.ri32(c + 4 * i).unwrap()).collect::<Vec<_>>();
        assert_eq!(extent(&mut w, c.message.label), extent(&mut w, message));
    }

    #[test]
    fn the_loop_is_made_played_and_shut_down() {
        assert_eq!(loop_made(), vec![Loop::Make("computer_lp_04"), Loop::SetLooping(true), Loop::SetVolume(30)]);
        assert_eq!(panel_query_state(0x1234_5678), 0x1234_5678);
        let Some(game) = tsl_render::steam_install() else { return };
        let mut w = crate::gui::Gui::world(&game, None, 1280, 720).expect("world");
        let mut c = Computer::new(&mut w).expect("computer");
        assert_eq!(c.loop_calls, loop_made());
        c.attach(&mut w).expect("attach");
        c.detach(&mut w).expect("detach");
        assert_eq!(c.loop_calls[3..], [Loop::Play, Loop::ShutDown]);
    }

    /// The sample the loop names, `computer_lp_04`, is in neither the chitin key nor StreamSounds of the install (the
    /// computer sounds shipped are al_computer01..): CExoSoundSource::Play finds nothing to load and answers 0, so
    /// the game's terminal is silent. The source is still made looping at volume 30 and shut down by Decref.
    #[test]
    fn the_loop_sample_is_not_shipped_so_the_terminal_is_silent() {
        let Some(game) = tsl_render::steam_install() else { return };
        let mut res = tsl_resman::ResMan::new(&game);
        res.add("HD0:CHITIN", tsl_resman::Kind::KeyFile, 0).expect("chitin");
        res.add("OVERRIDE:", tsl_resman::Kind::Directory, 0).expect("override");
        assert!(!tsl_audio::area::sample_exists(&res, LOOP_SOUND));
        assert!(tsl_audio::area::sample_exists(&res, "al_computer04"));
        assert!(!game.join("StreamSounds").join("computer_lp_04.wav").exists());
        let mixer = std::sync::Arc::new(std::sync::Mutex::new(tsl_audio::mixer::Mixer::new(48000)));
        let backend = tsl_audio::mixer::MixerBackend::new(mixer, res, tsl_audio::files::SoundFiles::new(&game));
        let mut sys = tsl_audio::system::SoundSystem::new(Box::new(backend), Default::default(), Default::default());
        let id = sys.new_sample();
        sys.sample_set_resref(id, LOOP_SOUND);
        sys.sample_set_looping(id, true);
        sys.sample_set_volume(id, LOOP_VOLUME);
        assert_eq!(sys.sample_play(id, false), 0);
        assert!(!sys.sample_playing(id));
        sys.sample_stop(id);
        assert_eq!(sys.sample(id).map(|s| s.volume), Some(30));
    }
}
