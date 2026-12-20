//! From the engine:
//! - **** (the texture): the panel's alpha 1.0, CSWGuiPanel::SetBackground with the texture
//! the start again the timer.
//! - **virtual method**: from start + time
//! on, cleared, CGuiInGame::StartGlobalFade(1, 0, 1.0, black) and.
//! - **virtual method**: from start + twice the time, cleared, the
//! panel's flags bit 7 cleared and bits 8-9 set to 2 (taken down), the same fade and.
//! - **** (its dismissal): with one up, a pause request unless paused, the input class 0
//! the screen's flags as virtual method sets them, cleared.

// The input, frame and in-game GUI handlers wait for the play loop to drain tsl-nwscript's ShowDemoScreen request
// (nothing does yet: `--gui demo` shows the screen); the tests use them all.
#![cfg_attr(not(test), allow(dead_code))]

use tsl_gui::mem::MemWorld;
use tsl_gui::obj::control;
use tsl_gui::world::{Mem, Res, World};

use crate::gui::ResHost;
use crate::gui_menu::{self, Panel};

/// The panel's fields (CSWGuiPanel is 0x68 bytes).
pub const START: u32 = 0x68;
pub const TIME: u32 = 0x6c;
pub const UP: u32 = 0x1bc;
/// The panel's alpha and flags.
const ALPHA: u32 = 0x50;
const FLAGS: u32 = 0x48;

const F_PANEL_SET_EXTENT: u32 = 0x0040_e980;
const F_PANEL_SET_BACKGROUND: u32 = 0x0040_f390;

/// What the screen asks of the game around it.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// CGuiInGame::StartGlobalFade(kind, wait, length, colour).
    GlobalFade { kind: u32, wait: f32, length: f32, colour: [f32; 3] },
    /// : the in-game GUI lets the screen go.
    Dismiss,
    /// (the sound engine's group pause the two in-game GUI functions set and clear).
    SoundGroups(u32, u32),
    /// CSWCMessage::SendPlayerToServerInput_TogglePauseRequest.
    TogglePause,
    /// CClientExoApp::SetInputClass(class, 1).
    InputClass(u32),
}

/// The fade both handlers start: StartGlobalFade(1, 0, 1.0, black).
pub const FADE: Effect = Effect::GlobalFade { kind: 1, wait: 0.0, length: 1.0, colour: [0.0; 3] };

/// The label's place: the layout's, with x and y where they are not 0.
pub fn label_extent(layout: [i32; 4], x: i32, y: i32) -> [i32; 4] {
    [if x != 0 { x } else { layout[0] }, if y != 0 { y } else { layout[1] }, layout[2], layout[3]]
}

/// `start + time <= now` in the game's unsigned dwords.
pub fn after(start: u32, time: u32, now: u32) -> bool {
    start.wrapping_add(time) <= now
}

/// The screen.
pub struct Demo {
    pub p: Panel,
}

impl Demo {
    /// The constructor: `text` is the talk table's string for the strref (None: strref 0).
    pub fn new(w: &mut MemWorld<ResHost>, time: u32, text: Option<&[u8]>, x: i32, y: i32, now: u32) -> Res<Demo> {
        let p = gui_menu::build(w, "demo_p", &[("LBL_DEMOTEXT", 1)])?;
        let m = w.manager;
        let size = [0, 0, w.ri16(m + tsl_gui::obj::manager::WIDTH)? as i32, w.ri16(m + tsl_gui::obj::manager::HEIGHT)? as i32];
        let at = gui_menu::put_extent(w, size)?;
        w.tcall(F_PANEL_SET_EXTENT, p.panel, &[at])?;
        w.w32(p.panel + START, 0)?;
        w.w32(p.panel + TIME, time)?;
        w.w32(p.panel + START, now)?;
        w.w32(p.panel + UP, 1)?;
        match text {
            None => gui_menu::set_text(w, &p, "LBL_DEMOTEXT", b"")?,
            Some(text) => {
                if let Some(label) = p.get("LBL_DEMOTEXT") {
                    let layout = gui_menu::extent_of(w, label + control::EXTENT)?;
                    gui_menu::set_text(w, &p, "LBL_DEMOTEXT", text)?;
                    let at = gui_menu::put_extent(w, label_extent(layout, x, y))?;
                    w.vcall(label, gui_menu::V_SET_EXTENT, &[at])?;
                    w.wbits(label + control::FLAGS, control::VISIBLE, control::VISIBLE)?;
                }
            }
        }
        w.reset_scratch();
        Ok(Demo { p })
    }

    /// : alpha 1, the background, the start again.
    pub fn show(&self, w: &mut MemWorld<ResHost>, texture: &str, now: u32) -> Res<()> {
        w.wf32(self.p.panel + ALPHA, 1.0)?;
        let r = w.scratch(16)?;
        w.write(r, &tsl_gui::funcs::draw::resref_of(texture.as_bytes()))?;
        w.tcall(F_PANEL_SET_BACKGROUND, self.p.panel, &[r])?;
        w.w32(self.p.panel + START, now)?;
        w.reset_scratch();
        Ok(())
    }

    fn times(&self, w: &mut MemWorld<ResHost>) -> Res<(u32, u32)> {
        Ok((w.r32(self.p.panel + START)?, w.r32(self.p.panel + TIME)?))
    }

    /// virtual method (any input event): the fade and the dismissal from start + time on.
    pub fn input(&self, w: &mut MemWorld<ResHost>, now: u32) -> Res<Vec<Effect>> {
        let (start, time) = self.times(w)?;
        if !after(start, time, now) {
            return Ok(Vec::new());
        }
        w.w32(self.p.panel + UP, 0)?;
        Ok(vec![FADE, Effect::Dismiss])
    }

    /// virtual method (each frame): from start + twice the time, the panel taken down, the fade and the dismissal.
    pub fn frame(&self, w: &mut MemWorld<ResHost>, now: u32) -> Res<Vec<Effect>> {
        let (start, time) = self.times(w)?;
        if !after(start, time.wrapping_mul(2), now) {
            return Ok(Vec::new());
        }
        w.w32(self.p.panel + UP, 0)?;
        take_down(w, self.p.panel)?;
        Ok(vec![FADE, Effect::Dismiss])
    }
}

/// The flags both virtual method and write: bit 7 cleared, bits 8-9 = 2.
pub fn take_down(w: &mut MemWorld<ResHost>, panel: u32) -> Res<()> {
    w.wbits(panel + FLAGS, 0x80, 0)?;
    w.wbits(panel + FLAGS, 0x300, 0x200)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InGame {
    /// : built.
    pub built: bool,
    /// : a manager.
    pub manager: bool,
    /// : a demo screen up.
    pub demo_up: bool,
    /// : the game paused already.
    pub paused: bool,
}

/// effects before and after the screen is made (None: it is not shown), and the state after.
pub fn open(g: InGame) -> Option<(Vec<Effect>, InGame)> {
    if !g.built || !g.manager || g.demo_up {
        return None;
    }
    let mut out = vec![Effect::SoundGroups(4, 0)];
    if !g.paused {
        out.push(Effect::TogglePause);
    }
    // The screen made, added at 3, 1; with the texture; then:
    out.push(Effect::InputClass(2));
    Some((out, InGame { demo_up: true, ..g }))
}

/// effects (the screen's flags are `take_down`'s) and the state after.
pub fn close(g: InGame) -> (Vec<Effect>, InGame) {
    if !g.built || !g.manager || !g.demo_up {
        return (Vec::new(), g);
    }
    let mut out = Vec::new();
    if !g.paused {
        out.push(Effect::TogglePause);
    }
    out.push(Effect::InputClass(0));
    out.push(Effect::SoundGroups(0, 0));
    (out, InGame { demo_up: false, ..g })
}

/// `--gui demo[:TEXTURE[:MS[:STRREF[:X[:Y]]]]]`: the screen as ShowDemoScreen would put it up (the clock 0).
pub fn of_spec(w: &mut MemWorld<ResHost>, spec: &str) -> Res<Demo> {
    let mut it = spec.split(':').skip(1);
    let texture = it.next().filter(|t| !t.is_empty()).unwrap_or("load_default").to_string();
    let mut num = || it.next().and_then(|v| v.parse::<i64>().ok());
    let (time, strref, x, y) = (num().unwrap_or(3000) as u32, num().unwrap_or(0) as u32, num().unwrap_or(0) as i32, num().unwrap_or(0) as i32);
    let text = (strref != 0).then(|| w.host.talk(strref));
    let d = Demo::new(w, time, text.as_deref(), x, y, 0)?;
    d.show(w, &texture, 0)?;
    Ok(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The constructor's x and y replace the label's place only where they are not 0.
    #[test]
    fn the_label_moves_only_where_x_or_y_is_given() {
        assert_eq!(label_extent([10, 20, 300, 40], 0, 0), [10, 20, 300, 40]);
        assert_eq!(label_extent([10, 20, 300, 40], 55, 0), [55, 20, 300, 40]);
        assert_eq!(label_extent([10, 20, 300, 40], 0, -7), [10, -7, 300, 40]);
    }

    /// virtual method compares `start + time <= now` and virtual method `start + 2 time <= now`, unsigned and wrapping.
    #[test]
    fn the_times_are_unsigned_dwords() {
        assert!(!after(1000, 3000, 3999));
        assert!(after(1000, 3000, 4000));
        assert!(!after(1000, 6000, 6999));
        // A start near the top wraps: start + time is small, so any later clock passes.
        assert!(after(u32::MAX - 10, 100, 89));
    }

    /// shows nothing without the GUI, its manager, or with a demo screen already up; it requests the
    /// pause only when the game is not paused. undoes it.
    #[test]
    fn the_in_game_gui_opens_and_closes_it() {
        let g = InGame { built: true, manager: true, demo_up: false, paused: false };
        let (fx, up) = open(g).unwrap();
        assert_eq!(fx, [Effect::SoundGroups(4, 0), Effect::TogglePause, Effect::InputClass(2)]);
        assert!(up.demo_up);
        assert!(open(up).is_none());
        assert!(open(InGame { built: false, ..g }).is_none());
        assert!(open(InGame { manager: false, ..g }).is_none());
        let (fx, _) = open(InGame { paused: true, ..g }).unwrap();
        assert_eq!(fx, [Effect::SoundGroups(4, 0), Effect::InputClass(2)]);
        let (fx, down) = close(up);
        assert_eq!(fx, [Effect::TogglePause, Effect::InputClass(0), Effect::SoundGroups(0, 0)]);
        assert!(!down.demo_up);
        assert_eq!(close(down).0, []);
    }

    /// The screen over the install: the panel over the GUI (no label: the layout is missing), its alpha and start
    /// input before the time does nothing, after it the fade and the dismissal; the frame handler
    /// only at twice the time, taking the panel down.
    #[test]
    fn the_screen_goes_on_a_key_after_its_time_or_by_itself_after_twice() {
        let Some(game) = tsl_render::steam_install() else { return };
        let mut w = crate::gui::Gui::world(&game, None, 1280, 720).expect("the GUI's world");
        let d = Demo::new(&mut w, 2000, Some(b"words"), 40, 0, 500).unwrap();
        d.show(&mut w, "load_default", 1000).unwrap();
        let panel = w.rext(d.p.panel + tsl_gui::obj::panel::EXTENT).unwrap();
        assert_eq!(panel.words(), [0, 0, 1280, 720]);
        assert!(d.p.get("LBL_DEMOTEXT").is_none());
        assert_eq!(w.rf32(d.p.panel + ALPHA).unwrap(), 1.0);
        assert_eq!(w.r32(d.p.panel + START).unwrap(), 1000);
        assert!(d.input(&mut w, 2999).unwrap().is_empty());
        assert_eq!(d.frame(&mut w, 4999).unwrap(), []);
        assert_eq!(d.input(&mut w, 3000).unwrap(), [FADE, Effect::Dismiss]);
        assert_eq!(w.r32(d.p.panel + UP).unwrap(), 0);
        assert_eq!(d.frame(&mut w, 5000).unwrap(), [FADE, Effect::Dismiss]);
        assert_eq!(w.r32(d.p.panel + FLAGS).unwrap() & 0x380, 0x200);
    }
}
