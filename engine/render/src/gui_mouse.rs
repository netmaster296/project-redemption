//! The mouse as the engine hands it to the GUI manager, for the screens the manager's own buttons serve (the title
//! menu's screens: the plain panels with Music, Movies, the developer list, Credits and the Debug menus; the options
//! screens; the save and load screen; the new game's and the level up's screens, and the level up over the in-game
//! menu through `manager_button`).
//!
//! Every method here is what the window's events call (gui.rs `App::window_event`) and what the headless steps call
//! (`wheel=`, `mclick=`, `rclick=`, `dclick=`, `sbclick=`, `sbdown=`, `unclick=`, `sbdrag=`), and each prints one line per
//! decision with its inputs.

use super::*;
use tsl_gui::funcs::lists::F_SCROLLBAR_HIT;
use tsl_gui::obj::listbox;

pub(crate) const F_MANAGER_LMOUSE_DOWN: u32 = 0x0041_31e0;
pub(crate) const F_MANAGER_LMOUSE_UP: u32 = 0x0041_32e0;
pub(crate) const F_MANAGER_RMOUSE_DOWN: u32 = 0x0041_3350;
pub(crate) const F_MANAGER_RMOUSE_UP: u32 = 0x0041_33c0;
pub(crate) const F_MANAGER_WHEEL: u32 = 0x0041_34a0;
/// A notch of the wheel (WM_MOUSEWHEEL's delta; the manager's loop takes 0x78 off per line).
pub(crate) const NOTCH: i32 = 120;
/// What a control that was clicked is sent (CSWGuiControl::HandleLMouseUp, the list box's HandleLMouseUp).
const EV_CLICKED: u32 = 0x27;

/// The manager's left button on the GUI world for a screen that is not one of the window's own kinds (the in-game menu's
/// level up, gui_menu.rs): with `double` on a press, on a release. The control the press went to
/// (HandleLMouseDown: the hover control after the manager's re-check, none when it answered 0), or the one the release
/// clicked (the first that event 0x27 reached and that is not a list box); and a line for the log.
pub(crate) fn manager_button(w: &mut MemWorld<ResHost>, down: bool, double: bool) -> Res<(Option<u32>, String)> {
    let m = w.manager;
    let (x, y) = (w.ri32(m + manager::MOUSE_X)?, w.ri32(m + manager::MOUSE_Y)?);
    w.take_events();
    if down {
        let answer = w.tcall(F_MANAGER_LMOUSE_DOWN, m, &[u32::from(double)])?;
        w.reset_scratch();
        let events = w.take_events();
        let pressed = if answer != 0 { w.r32(m + manager::HOVER).ok().filter(|&c| c != 0) } else { None };
        return Ok((pressed, format!("left down at ({x}, {y}): the manager answers {answer}, pressed {pressed:#x?}, {} events", events.len())));
    }
    let capture = w.r32(m + manager::CAPTURE)?;
    w.tcall(F_MANAGER_LMOUSE_UP, m, &[])?;
    w.reset_scratch();
    let events = w.take_events();
    let mut clicked = None;
    for c in events.iter().filter(|e| e.1 == EV_CLICKED && e.2 != 0).map(|e| e.0) {
        if w.vcall(c, 0x70, &[]).map(|r| r == 0).unwrap_or(true) {
            clicked = Some(c);
            break;
        }
    }
    Ok((clicked, format!("left up at ({x}, {y}), the mouse held by {capture:#x}: clicked {clicked:#x?}, {} events", events.len())))
}

/// The mouse buttons the window can report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Button {
    Left,
    Right,
    /// The wheel's button: event 0x45, void_return.
    Middle,
    /// Back, forward and the rest: the engine has no event for them.
    Other,
}

impl Button {
    pub(crate) fn of(b: MouseButton) -> Button {
        match b {
            MouseButton::Left => Button::Left,
            MouseButton::Right => Button::Right,
            MouseButton::Middle => Button::Middle,
            _ => Button::Other,
        }
    }
}

/// WM_MOUSEWHEEL's distance for winit's delta: 120 a notch (as exo_backend.rs feeds the input layer); a touch pad's
/// pixels as they come.
pub(crate) fn wheel_distance(delta: MouseScrollDelta) -> i32 {
    match delta {
        MouseScrollDelta::LineDelta(_, y) => (y * NOTCH as f32) as i32,
        MouseScrollDelta::PixelDelta(p) => p.y as i32,
    }
}

/// The scroll bar's parts by the word the steps use (HitCheckScrollbar's answers).
pub(crate) fn bar_part(word: &str) -> Option<u32> {
    Some(match word {
        "up" => 1,
        "down" => 2,
        "thumb" => 3,
        "pageup" => 4,
        "pagedown" => 5,
        _ => return None,
    })
}

impl Gui {
    /// The window's cursor (pixels of `window`, the surface) as the GUI's mouse (GUI pixels): HandleMouseMove. The line
    /// to print when the control under it changed.
    pub(super) fn window_cursor(&mut self, x: f64, y: f64, window: (u32, u32)) -> Option<String> {
        let gx = (x * f64::from(self.width) / f64::from(window.0.max(1))) as i32;
        let gy = (y * f64::from(self.height) / f64::from(window.1.max(1))) as i32;
        let before = self.hover().map(|h| h.0);
        if let Err(e) = self.mouse_move(gx, gy) {
            eprintln!("HandleMouseMove: {e}");
        }
        let after = self.hover();
        (after.as_ref().map(|h| h.0) != before).then(|| format!("over {}", after.map(|h| h.1).unwrap_or_else(|| "nothing".into())))
    }

    /// The window is about to go up: a double click is the system's from here (GetDoubleClickTime, SM_CXDOUBLECLK and
    /// SM_CYDOUBLECLK), as Windows itself decides it for the game's window. Headless runs and the tests keep Windows'
    /// defaults.
    pub(super) fn window_double_rule(&mut self) {
        self.double_rule = crate::double_click::system_rule();
        let r = self.double_rule;
        println!("mouse: a double click is a second press within {} ms and {} x {} pixels of the first (the system's settings)", r.time_ms, r.width, r.height);
    }

    pub(super) fn mouse_button(&mut self, button: Button, down: bool) -> Option<String> {
        let state = if down { "down" } else { "up" };
        match button {
            Button::Left => {
                let mut double = false;
                if down {
                    let m = self.world.manager;
                    let (x, y) = (self.world.ri32(m + manager::MOUSE_X).unwrap_or(0), self.world.ri32(m + manager::MOUSE_Y).unwrap_or(0));
                    double = matches!(self.last_press, Some((t, px, py)) if crate::double_click::is_double(u128::from(self.ms.saturating_sub(t)), x - px, y - py, self.double_rule));
                    // After a double click the next press starts a new pair, as Windows' does.
                    self.last_press = if double { None } else { Some((self.ms, x, y)) };
                }
                let tag = self.click_with(down, double);
                if !down { tag } else { None }
            }
            Button::Right => {
                self.right_button(down);
                None
            }
            Button::Middle => {
                println!("mouse: middle button {state}: the game's event 0x45 goes to void_return, nothing happens");
                None
            }
            Button::Other => {
                println!("mouse: another button {state}: the engine has no input event for it, nothing happens");
                None
            }
        }
    }

    fn right_button(&mut self, down: bool) {
        let state = if down { "down" } else { "up" };
        if !Self::manager_mouse(&self.kind) {
            println!("mouse: right button {state}: this screen takes no right button here");
            return;
        }
        let m = self.world.manager;
        let over = self.hover().map_or_else(|| "nothing".to_string(), |h| h.1);
        self.world.take_events();
        let f = if down { F_MANAGER_RMOUSE_DOWN } else { F_MANAGER_RMOUSE_UP };
        let answer = self.world.tcall(f, m, &[]);
        self.world.reset_scratch();
        let events = self.world.take_events();
        match answer {
            Ok(r) => println!("mouse: right button {state} over {over}: the manager answers {r}, events {}", self.describe(&events)),
            Err(e) => eprintln!("mouse: right button {state}: {e}"),
        }
    }

    /// The left button for the screens the manager serves: its on a press (the hovered control's
    /// HandleLMouseDown, which for a list box presses an item or a scroll bar part and captures the mouse), its
    /// on a release (the capture holder's HandleLMouseUp). The control a screen's handler is for on a
    /// release: the first control event 0x27 was delivered to that is not a list box; none when the release clicked
    /// nothing (a scroll bar's arrow, the track, the thumb, a press that ended elsewhere).
    pub(super) fn manager_left(&mut self, down: bool, double: bool) -> Res<Option<(u32, String)>> {
        let m = self.world.manager;
        let (x, y) = (self.world.ri32(m + manager::MOUSE_X)?, self.world.ri32(m + manager::MOUSE_Y)?);
        self.world.take_events();
        if down {
            let over = self.hover();
            let capture = self.world.r32(m + manager::CAPTURE)?;
            let answer = self.world.tcall(F_MANAGER_LMOUSE_DOWN, m, &[u32::from(double)])?;
            self.world.reset_scratch();
            let events = self.world.take_events();
            // The control that got HandleLMouseDown: the hover control after own re-check
            // none when the manager answered 0 (the left button's capture held elsewhere, or nothing under the mouse).
            let pressed = if answer != 0 { self.hover() } else { None };
            println!(
                "mouse: left down at ({x}, {y}) over {}{}: the manager answers {answer}{}, pressed {}, events {}",
                over.as_ref().map_or("nothing", |h| h.1.as_str()),
                if double { "internal" } else { "" },
                if capture != 0 { format!(" (the left capture was held by {capture:#x})") } else { String::new() },
                pressed.as_ref().map_or("nothing", |h| h.1.as_str()),
                self.describe(&events)
            );
            return Ok(pressed);
        }
        let capture = self.world.r32(m + manager::CAPTURE)?;
        self.world.tcall(F_MANAGER_LMOUSE_UP, m, &[])?;
        self.world.reset_scratch();
        let events = self.world.take_events();
        let delivered: Vec<u32> = events.iter().filter(|e| e.1 == EV_CLICKED && e.2 != 0).map(|e| e.0).collect();
        let mut target = None;
        for c in delivered {
            if !self.is_list(c) {
                target = Some(c);
                break;
            }
        }
        let controls = self.controls_now();
        let held = controls.iter().find(|t| t.2 == capture).map_or_else(|| if capture == 0 { "none".to_string() } else { format!("{capture:#x}") }, |t| t.0.clone());
        let found = target.map(|c| (c, controls.iter().find(|t| t.2 == c).map_or_else(|| "?".to_string(), |t| t.0.clone())));
        println!(
            "mouse: left up at ({x}, {y}), the mouse held by {held}: {} (events {})",
            match &found {
                Some((_, tag)) => format!("clicked {tag}"),
                None => "nothing clicked".to_string(),
            },
            self.describe(&events)
        );
        Ok(found)
    }

    /// A list's top row, selected row and row count.
    pub(super) fn list_info(&mut self, list: u32) -> Res<(i32, i32, i32)> {
        Ok((i32::from(self.world.r16(list + listbox::TOP)? as i16), i32::from(self.world.r16(list + listbox::SELECTED)? as i16), self.world.ri32(list + listbox::ITEM_COUNT)?))
    }

    /// Whether `c` is a list box.
    fn is_list(&mut self, c: u32) -> bool {
        self.world.vcall(c, 0x70, &[]).map(|r| r != 0).unwrap_or(false)
    }

    /// The events as "TAG:0xNN" for a log line (the first dozen).
    fn describe(&mut self, events: &[(u32, u32, u32)]) -> String {
        let controls = self.controls_now();
        let name = |c: u32| controls.iter().find(|t| t.2 == c).map_or_else(|| format!("{c:#x}"), |t| t.0.clone());
        let mut out: Vec<String> = events.iter().take(12).map(|e| format!("{}:{:#x}{}", name(e.0), e.1, if e.2 == 0 { "(up)" } else { "" })).collect();
        if events.len() > 12 {
            out.push(format!("and {} more", events.len() - 12));
        }
        format!("[{}]", out.join(", "))
    }

    /// The wheel (`distance`, 120 a notch, up positive): in a conversation or an in-game menu the screen's own wheel
    /// event, on the title menu's screens the manager's : the control under the mouse becomes the hover
    /// control, a list box under it scrolls a line a notch (0x1f4 up, 0x1f5 down, the top row moves, the items under
    /// the mouse are found again) and takes no click.
    pub(super) fn wheel(&mut self, distance: i32) {
        if distance == 0 {
            return;
        }
        match &self.kind {
            Kind::Dialog(_) | Kind::Menu(_) | Kind::Trade(_) | Kind::Pazaak(_) => {
                let event = if distance > 0 { gui_dialog::EV_WHEEL_UP } else { gui_dialog::EV_WHEEL_DOWN };
                println!("mouse: wheel {distance}: event {event:#x} to the screen");
                if let Err(e) = self.input(event) {
                    eprintln!("wheel: {e}");
                }
            }
            // The new game's screens too: the game's wheel is the manager's for every screen ( only calls
            // ), and their lists (the feats chart, the descriptions) are list boxes like any other.
            Kind::Plain | Kind::Options(_) | Kind::SaveLoad(_) | Kind::Chargen(_) => {
                if let Err(e) = self.manager_wheel(distance) {
                    eprintln!("wheel: {e}");
                }
            }
            _ => println!("mouse: wheel {distance}: this screen takes no wheel"),
        }
    }

    fn manager_wheel(&mut self, distance: i32) -> Res<()> {
        let m = self.world.manager;
        let list_state = |g: &mut Gui| -> Option<(i32, i32, i32)> {
            let (c, _) = g.hover()?;
            let lb = g.world.vcall(c, 0x70, &[]).ok().filter(|&l| l != 0)?;
            Some((i32::from(g.world.r16(lb + listbox::TOP).ok()? as i16), i32::from(g.world.r16(lb + listbox::SELECTED).ok()? as i16), g.world.ri32(lb + listbox::ITEM_COUNT).ok()?))
        };
        let (x, y) = (self.world.ri32(m + manager::MOUSE_X)?, self.world.ri32(m + manager::MOUSE_Y)?);
        self.world.take_events();
        let before = list_state(self);
        let answer = self.world.tcall(F_MANAGER_WHEEL, m, &[distance as u32])?;
        self.world.reset_scratch();
        let events = self.world.take_events();
        let after = list_state(self);
        let over = self.hover().map_or_else(|| "nothing".to_string(), |h| h.1);
        match (before, after) {
            (Some(b), Some(a)) => println!(
                "mouse: wheel {distance} at ({x}, {y}) over {over}: a list of {} rows, top row {} -> {}, selected {} -> {}; the manager answers {answer}, events {}",
                a.2,
                b.0,
                a.0,
                b.1,
                a.1,
                self.describe(&events)
            ),
            _ => println!("mouse: wheel {distance} at ({x}, {y}) over {over}: no list under the mouse; the manager answers {answer}, events {}", self.describe(&events)),
        }
        // A selection the wheel moved is the screen's own business as a hover's (the Music screen's frame notices it).
        Ok(())
    }

    /// The point (panel coordinates) over `part` of the list's scroll bar: the middle of the run of rows down the
    /// bar's centre line the game's own HitCheckScrollbar answers `part` for.
    fn bar_point(&mut self, list: u32, part: u32) -> Result<(i32, i32), String> {
        let bar = list + listbox::SCROLLBAR;
        let e = self.world.rext(bar + 4).map_err(stop)?;
        let x = e.left + e.width / 2;
        let mut ys = Vec::new();
        for y in e.top - 1..=e.top + e.height + 1 {
            if self.world.tcall(F_SCROLLBAR_HIT, bar, &[x as u32, y as u32]).map_err(stop)? == part {
                ys.push(y);
            }
        }
        self.world.reset_scratch();
        match ys.get(ys.len() / 2) {
            Some(&y) => Ok((x, y)),
            None => Err(format!("the scroll bar has no part {part} to point at (extent {e:?}, nothing to scroll?)")),
        }
    }

    /// The mouse over the scroll bar's `part` of the list tagged `tag` (GUI pixels).
    fn point_at_bar(&mut self, tag: &str, part: u32) -> Result<(), String> {
        let list = self.controls_now().iter().rev().find(|t| t.0.eq_ignore_ascii_case(tag)).map(|t| t.2).ok_or_else(|| format!("no {tag} on the screen up"))?;
        let (x, y) = self.bar_point(list, part)?;
        let (ox, oy) = self.panel_origin()?;
        self.mouse_move(ox + x, oy + y).map_err(stop)
    }

    /// The headless steps of the mouse: `wheel=TAG:+N` or `-N` (N notches over the control), `mclick=TAG`, `rclick=TAG`,
    /// `dclick=TAG` (press, release, press as a double click, release), `sbclick=TAG:PART` (a press and a release on
    /// the list's scroll bar: PART up, down, pageup, pagedown or thumb), `sbdown=TAG:PART` (the press only: `wait=` then
    /// lets the held arrow repeat), `unclick=1` (the release) and `sbdrag=TAG:DY` (the thumb pressed, the mouse taken
    /// DY pixels down, the release). True when the step was one of these.
    pub(super) fn mouse_step(&mut self, what: &str, value: &str) -> Result<bool, String> {
        let split = |value: &str| -> Result<(String, String), String> { value.rsplit_once(':').map(|(a, b)| (a.to_string(), b.to_string())).ok_or_else(|| format!("{what}=TAG:ARGUMENT, not {value}")) };
        match what {
            "wheel" => {
                let (tag, n) = split(value)?;
                let notches: i32 = n.trim_start_matches('+').parse().map_err(|e| format!("wheel notches {n}: {e}"))?;
                self.press_tag(&tag, false)?;
                self.wheel(notches * NOTCH);
            }
            "mclick" | "rclick" => {
                self.press_tag(value, false)?;
                let button = if what == "mclick" { Button::Middle } else { Button::Right };
                self.mouse_button(button, true);
                self.mouse_button(button, false);
            }
            "dclick" => {
                self.press_tag(value, false)?;
                for down in [true, false, true, false] {
                    if let Some(tag) = self.mouse_button(Button::Left, down) {
                        println!("clicked {tag}");
                    }
                }
            }
            "sbclick" | "sbdown" => {
                let (tag, word) = split(value)?;
                let part = bar_part(&word).ok_or_else(|| format!("no scroll bar part {word} (up, down, pageup, pagedown, thumb)"))?;
                self.point_at_bar(&tag, part)?;
                self.mouse_button(Button::Left, true);
                if what == "sbclick"
                    && let Some(tag) = self.mouse_button(Button::Left, false)
                {
                    println!("clicked {tag}");
                }
            }
            // `lclick=TAG`: the mouse to the middle of the control (the front-most screen's with that tag), then the left
            // button down and up there through the window's own entry (`mouse_button`: the manager's and
            // where the screen's mouse goes through the manager).
            "lclick" => {
                self.press_tag(value, false)?;
                for down in [true, false] {
                    if let Some(tag) = self.mouse_button(Button::Left, down) {
                        println!("clicked {tag}");
                    }
                }
            }
            "unclick" => {
                if let Some(tag) = self.mouse_button(Button::Left, false) {
                    println!("clicked {tag}");
                }
            }
            "sbdrag" => {
                let (tag, dy) = split(value)?;
                let dy: i32 = dy.trim_start_matches('+').parse().map_err(|e| format!("sbdrag {dy}: {e}"))?;
                let list = self.controls_now().iter().rev().find(|t| t.0.eq_ignore_ascii_case(&tag)).map(|t| t.2).ok_or_else(|| format!("no {tag} on the screen up"))?;
                let before = self.list_info(list).map_err(stop)?;
                self.point_at_bar(&tag, 3)?;
                self.mouse_button(Button::Left, true);
                let m = self.world.manager;
                let (x, y) = (self.world.ri32(m + manager::MOUSE_X).map_err(stop)?, self.world.ri32(m + manager::MOUSE_Y).map_err(stop)?);
                self.mouse_move(x, y + dy).map_err(stop)?;
                self.frame(1.0 / 30.0).map_err(stop)?;
                let after = self.list_info(list).map_err(stop)?;
                println!("mouse: the thumb of {tag} dragged {dy} pixels: top row {} -> {}, selected {} -> {} (of {} rows)", before.0, after.0, before.1, after.1, after.2);
                if let Some(tag) = self.mouse_button(Button::Left, false) {
                    println!("clicked {tag}");
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// The origin of the panel the controls' extents are relative to, where it is not the screen's: the pazaak and
    /// trade windows, the debug menus' centred panel, the options' centred panels.
    pub(super) fn panel_origin(&mut self) -> Result<(i32, i32), String> {
        let first = match &self.kind {
            Kind::Pazaak(p) => p.ui.panels().last().copied(),
            Kind::Trade(t) => t.trade.panels().first().copied(),
            Kind::Options(o) => o.panels().first().copied(),
            _ => match &self.front {
                Some(f) if f.takes_arrows() => f.panels().first().copied(),
                _ => None,
            },
        };
        match first {
            Some(panel) => {
                let origin = self.world.rext(panel + tsl_gui::obj::panel::EXTENT).map_err(stop)?;
                Ok((origin.left, origin.top))
            }
            None => Ok((0, 0)),
        }
    }

    /// The origin of the panel `c` sits on, for the screens whose boxes are panels of their own (centred, CenterPanel):
    /// the new game's and the level up's, and the save and load screen's (its confirmations); the drawn panel, from the
    /// front, whose control list holds `c`. Else `panel_origin`.
    pub(super) fn panel_origin_of(&mut self, c: u32) -> Result<(i32, i32), String> {
        if matches!(self.kind, Kind::Chargen(_) | Kind::SaveLoad(_)) {
            for panel in self.drawn().into_iter().rev() {
                let n = self.world.ri32(panel + tsl_gui::obj::panel::CONTROL_COUNT).map_err(stop)?;
                for i in 0..n.max(0) {
                    if self.world.elem(panel + tsl_gui::obj::panel::CONTROLS, i).map_err(stop)? == c {
                        let origin = self.world.rext(panel + tsl_gui::obj::panel::EXTENT).map_err(stop)?;
                        return Ok((origin.left, origin.top));
                    }
                }
            }
        }
        self.panel_origin()
    }

    /// The display the Resolution screen chose, once.
    pub(crate) fn take_display(&mut self) -> Option<tsl_render::overlay::DisplayChange> {
        self.display.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wheel_is_120_a_notch() {
        assert_eq!(wheel_distance(MouseScrollDelta::LineDelta(0.0, 1.0)), 120);
        assert_eq!(wheel_distance(MouseScrollDelta::LineDelta(0.0, -2.0)), -240);
        assert_eq!(wheel_distance(MouseScrollDelta::PixelDelta(winit::dpi::PhysicalPosition::new(0.0, -7.0))), -7);
    }

    #[test]
    fn only_three_buttons_have_an_event() {
        assert_eq!(Button::of(MouseButton::Middle), Button::Middle);
        assert_eq!(Button::of(MouseButton::Back), Button::Other);
        assert_eq!(bar_part("pagedown"), Some(5));
        assert_eq!(bar_part("side"), None);
    }
    // --- the title menu's lists, over the install (each returns without it) ---------------------------------------

    /// The main menu, its gate open (six Draws).
    fn menu() -> Option<Gui> {
        menu_with(|_| {})
    }

    fn menu_with(set: impl FnOnce(&mut Args)) -> Option<Gui> {
        let game = tsl_render::steam_install()?;
        let mut args = Args::new(game);
        set(&mut args);
        let mut gui = Gui::new(&args).expect("gui");
        for _ in 0..6 {
            gui.frame(1.0 / 30.0).expect("frame");
        }
        Some(gui)
    }

    fn control(gui: &Gui, tag: &str) -> u32 {
        gui.controls_now().iter().rev().find(|t| t.0 == tag).map(|t| t.2).unwrap_or_else(|| panic!("no {tag} on the screen"))
    }

    fn has(gui: &Gui, tag: &str) -> bool {
        gui.controls_now().iter().any(|t| t.0 == tag)
    }

    /// (top row, selected row, rows) of the list tagged `tag`.
    fn rows(gui: &mut Gui, tag: &str) -> (i32, i32, i32) {
        let list = control(gui, tag);
        gui.list_info(list).expect("the list")
    }

    /// How many rows the list shows at once (its scroll bar's visible count).
    fn visible(gui: &mut Gui, tag: &str) -> i32 {
        let list = control(gui, tag);
        gui.world.ri32(list + listbox::SCROLLBAR + tsl_gui::obj::scrollbar::VISIBLE).expect("visible")
    }

    /// What the Music screen has done: (a track started, the screen closed).
    fn music_state(gui: &Gui) -> (bool, bool) {
        match &gui.front {
            Some(crate::gui_front::Front::Music(m)) => (m.music.playing, m.closed),
            _ => panic!("the Music screen is not up"),
        }
    }

    /// The Music screen: the wheel scrolls the list a row a notch and starts nothing; a click on the scroll bar's
    /// arrows and track scrolls and starts nothing; the wheel's button does nothing; a click on a row starts its
    /// track and never moves the list back to its top. (The window used to ignore the wheel and take every release
    /// on the list, the scroll bar's included, for the selected row's click: a track started.)
    #[test]
    fn the_music_list_scrolls_by_the_wheel_and_its_scroll_bar_and_only_a_row_plays() {
        let Some(mut gui) = menu() else { return };
        gui.step("click=BTN_MUSIC").expect("Music");
        let (top, _, count) = rows(&mut gui, "LB_MUSIC");
        let shown = visible(&mut gui, "LB_MUSIC");
        assert!(count > shown + 6 && top == 0, "{count} rows, {shown} shown, top {top}");
        assert_eq!(music_state(&gui), (false, false));
        // The wheel: a row a notch, down and back up, over the list.
        gui.step("wheel=LB_MUSIC:-3").expect("wheel down");
        assert_eq!(rows(&mut gui, "LB_MUSIC").0, 3);
        gui.step("wheel=LB_MUSIC:+1").expect("wheel up");
        assert_eq!(rows(&mut gui, "LB_MUSIC").0, 2);
        gui.frame(1.0 / 30.0).expect("a frame");
        assert_eq!(music_state(&gui), (false, false), "the wheel plays nothing");
        // The scroll bar: the down arrow a row, the up arrow a row, the track a page; the screen stays and plays nothing.
        gui.step("sbclick=LB_MUSIC:down").expect("down arrow");
        assert_eq!(rows(&mut gui, "LB_MUSIC").0, 3);
        gui.step("sbclick=LB_MUSIC:up").expect("up arrow");
        assert_eq!(rows(&mut gui, "LB_MUSIC").0, 2);
        gui.step("sbclick=LB_MUSIC:pagedown").expect("track");
        assert_eq!(rows(&mut gui, "LB_MUSIC").0, 2 + shown, "a page down");
        gui.step("sbclick=LB_MUSIC:pageup").expect("track");
        assert_eq!(rows(&mut gui, "LB_MUSIC").0, 2);
        gui.frame(1.0 / 30.0).expect("a frame");
        assert_eq!(music_state(&gui), (false, false), "the scroll bar plays nothing and closes nothing");
        // The thumb dragged: the top row follows, nothing plays.
        gui.step("sbdrag=LB_MUSIC:30").expect("thumb");
        assert!(rows(&mut gui, "LB_MUSIC").0 > 2);
        gui.step("wheel=LB_MUSIC:+60").expect("back to the top by the wheel");
        assert_eq!(rows(&mut gui, "LB_MUSIC").0, 0);
        assert_eq!(music_state(&gui), (false, false));
        // The middle button over the list and over a row: nothing at all.
        gui.step("wheel=LB_MUSIC:-4").expect("wheel");
        let before = rows(&mut gui, "LB_MUSIC");
        gui.step("mclick=LB_MUSIC").expect("middle");
        gui.step("mclick=ROW5").expect("middle");
        gui.frame(1.0 / 30.0).expect("a frame");
        assert_eq!(rows(&mut gui, "LB_MUSIC").0, before.0, "the middle button does not take the list back to its top");
        assert_eq!(music_state(&gui), (false, false), "the middle button clicks nothing");
        // The right button: the manager's, no handler on this screen.
        gui.step("rclick=ROW5").expect("right");
        assert_eq!(music_state(&gui), (false, false));
        // A click on a row: its track starts, the list stays where it was.
        let top = rows(&mut gui, "LB_MUSIC").0;
        gui.step(&format!("click=ROW{}", top + 2)).expect("a row");
        assert_eq!(music_state(&gui), (true, false), "a row's click plays it");
        assert_eq!(rows(&mut gui, "LB_MUSIC").0, top, "a click never moves the list back to its top");
        assert_eq!(rows(&mut gui, "LB_MUSIC").1, top + 2, "the clicked row is the selected one");
    }

    /// Music's Back is a button and closes it; the list between it and nothing else does.
    #[test]
    fn the_music_screens_back_button_closes_it_and_the_list_does_not() {
        let Some(mut gui) = menu() else { return };
        gui.step("click=BTN_MUSIC").expect("Music");
        gui.step("sbclick=LB_MUSIC:down").expect("down arrow");
        assert!(gui.front.is_some());
        gui.step("click=BTN_BACK").expect("Back");
        assert!(gui.front.is_none(), "Back closes the screen");
    }

    /// The Movies screen: the same, and a row's click starts its movie.
    #[test]
    fn the_movies_list_scrolls_by_the_wheel_and_its_scroll_bar_and_only_a_row_starts_a_movie() {
        let Some(mut gui) = menu() else { return };
        gui.step("click=BTN_MOVIES").expect("Movies");
        assert!(gui.movies.is_some());
        let (_, _, count) = rows(&mut gui, "LB_MOVIES");
        let shown = visible(&mut gui, "LB_MOVIES");
        for step in ["wheel=LB_MOVIES:-2", "wheel=LB_MOVIES:+1", "sbclick=LB_MOVIES:down", "sbclick=LB_MOVIES:pagedown", "sbclick=LB_MOVIES:up", "mclick=LB_MOVIES", "mclick=ROW", "rclick=ROW"] {
            // The scroll bar has nothing to move when every row is shown: the parts are not there to press.
            if count <= shown && step.starts_with("sbclick") {
                continue;
            }
            // A row in view: the one after the top row.
            let step = &step.replace("ROW", &format!("ROW{}", rows(&mut gui, "LB_MOVIES").0 + 1));
            gui.step(step).unwrap_or_else(|e| panic!("{step}: {e}"));
            assert!(gui.movie.is_none() && gui.movies.is_some() && !gui.done, "{step} started a movie or left the screen");
        }
        if count > shown + 2 {
            assert!(rows(&mut gui, "LB_MOVIES").0 > 0, "the list scrolled");
        }
        let top = rows(&mut gui, "LB_MOVIES").0;
        gui.step(&format!("click=ROW{top}")).expect("a row");
        assert!(gui.movie.is_some(), "a row's click starts its movie");
        assert_eq!(rows(&mut gui, "LB_MOVIES").0, top, "and does not move the list");
    }

    /// The Resolution screen: the scroll bar and the wheel scroll it and the screen stays up; a click on a row takes
    /// the mode and asks the window for it; the middle button does nothing.
    #[test]
    fn the_resolution_list_scrolls_and_stays_up_until_a_row_or_ok_takes_a_mode() {
        let Some(mut gui) = menu() else { return };
        for tag in ["BTN_OPTIONS", "BTN_GRAPHICS", "BTN_RESOLUTION"] {
            gui.step(&format!("click={tag}")).expect(tag);
        }
        assert!(has(&gui, "LB_RESOLUTIONS"));
        let (top, current, count) = rows(&mut gui, "LB_RESOLUTIONS");
        let shown = visible(&mut gui, "LB_RESOLUTIONS");
        assert!(count > shown + 3 && top == 0, "{count} modes, {shown} shown");
        // Up and down, the track and the thumb: the screen stays, no mode taken.
        gui.step("sbclick=LB_RESOLUTIONS:down").expect("down");
        assert_eq!(rows(&mut gui, "LB_RESOLUTIONS").0, 1);
        gui.step("sbclick=LB_RESOLUTIONS:up").expect("up");
        assert_eq!(rows(&mut gui, "LB_RESOLUTIONS").0, 0);
        gui.step("wheel=LB_RESOLUTIONS:-2").expect("wheel");
        assert_eq!(rows(&mut gui, "LB_RESOLUTIONS").0, 2);
        gui.step("sbclick=LB_RESOLUTIONS:pagedown").expect("track");
        gui.step("sbdrag=LB_RESOLUTIONS:10").expect("thumb");
        gui.step("mclick=LB_RESOLUTIONS").expect("middle");
        gui.step("rclick=LB_RESOLUTIONS").expect("right");
        gui.step("wheel=LB_RESOLUTIONS:+100").expect("to the top");
        assert!(has(&gui, "LB_RESOLUTIONS"), "the screen is still up");
        assert!(gui.take_display().is_none(), "no mode was taken by the scroll bar, the wheel or the other buttons");
        assert_eq!(rows(&mut gui, "LB_RESOLUTIONS").0, 0);
        // A row's click takes its mode: another than the current one (the preselected row) asks the window for it.
        let pick = (0..shown.min(count)).find(|&i| i != current).expect("a row to pick");
        let texts: Vec<String> = (0..count).map(|i| {
            let row = control(&gui, &format!("ROW{i}"));
            gui_menu::text_of(&mut gui.world, Class::Button, row)
        }).collect();
        gui.step(&format!("click=ROW{pick}")).expect("a row");
        let d = gui.take_display().expect("the window is asked for the mode");
        let text = &texts[pick as usize];
        assert!(text.starts_with(&format!("{} x {}", d.width, d.height)), "{text} is {}x{}", d.width, d.height);
        assert!(gui.take_display().is_none(), "asked once");
        assert!(matches!(gui.kind, Kind::Options(_)), "the options screens are back, built again at the new mode");
    }

    /// OK takes the selected mode, a key moves the selection without taking it.
    #[test]
    fn the_resolution_screens_ok_takes_the_selected_row() {
        let Some(mut gui) = menu() else { return };
        for tag in ["BTN_OPTIONS", "BTN_GRAPHICS", "BTN_RESOLUTION"] {
            gui.step(&format!("click={tag}")).expect(tag);
        }
        let (_, current, count) = rows(&mut gui, "LB_RESOLUTIONS");
        let key = if current + 1 < count { "down" } else { "up" };
        gui.step(&format!("key={key}")).expect("a key");
        assert!(gui.take_display().is_none(), "a key only moves the selection");
        assert_ne!(rows(&mut gui, "LB_RESOLUTIONS").1, current);
        gui.step("click=BTN_OK").expect("OK");
        assert!(gui.take_display().is_some(), "OK takes the selected mode");
    }

    /// A scratch saves folder of `n` numbered slots (a savenfo.res from the test library and a stub SAVEGAME.sav).
    fn saves(name: &str, n: usize) -> Option<std::path::PathBuf> {
        let nfo = std::fs::read(Path::new(match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join("201TEL").join("savenfo.res")).ok()?;
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("target").join("saveload-tests").join(name);
        let _ = std::fs::remove_dir_all(&dir);
        for i in 0..n {
            let d = dir.join(format!("{:06} - Game{}", i + 3, i + 2));
            std::fs::create_dir_all(&d).ok()?;
            std::fs::write(d.join("savenfo.res"), &nfo).ok()?;
            std::fs::write(d.join("SAVEGAME.sav"), b"stub").ok()?;
        }
        Some(dir)
    }

    /// The Load Game screen over thirty slots: the wheel and the scroll bar scroll the list, the middle button does
    /// nothing, and none of them loads a slot or closes the screen; a row's click selects it.
    #[test]
    fn the_load_game_list_scrolls_and_loads_nothing_by_the_wheel_or_its_scroll_bar() {
        let Some(dir) = saves("mouse", 30) else { return };
        let Some(mut gui) = menu_with(|a| a.saves = Some(dir.clone())) else { return };
        gui.step("click=BTN_LOADGAME").expect("Load Game");
        assert!(matches!(gui.kind, Kind::SaveLoad(_)));
        let (top, _, count) = rows(&mut gui, "LB_GAMES");
        let shown = visible(&mut gui, "LB_GAMES");
        assert!(count == 30 && count > shown + 4 && top == 0, "{count} rows, {shown} shown");
        gui.step("wheel=LB_GAMES:-2").expect("wheel");
        assert_eq!(rows(&mut gui, "LB_GAMES").0, 2);
        gui.step("sbclick=LB_GAMES:down").expect("down");
        assert_eq!(rows(&mut gui, "LB_GAMES").0, 3);
        gui.step("sbclick=LB_GAMES:up").expect("up");
        gui.step("mclick=LB_GAMES").expect("middle");
        gui.step("mclick=ROW4").expect("middle");
        gui.step("rclick=ROW4").expect("right");
        gui.frame(1.0 / 30.0).expect("a frame");
        assert!(matches!(gui.kind, Kind::SaveLoad(_)) && gui.loaded.is_none() && !gui.done);
        assert_eq!(rows(&mut gui, "LB_GAMES").0, 2, "the middle button does not take the list back to its top");
        gui.step("click=ROW4").expect("a row");
        assert_eq!(rows(&mut gui, "LB_GAMES").0, 2, "a click on a row leaves the list where it is");
        assert_eq!(rows(&mut gui, "LB_GAMES").1, 4, "the clicked row is selected");
        assert!(matches!(gui.kind, Kind::SaveLoad(_)) && gui.loaded.is_none(), "and loads nothing: Load is its own button");
    }

    #[test]
    fn a_double_click_on_a_load_game_row_selects_it_and_loads_nothing() {
        let Some(dir) = saves("double", 8) else { return };
        let Some(mut gui) = menu_with(|a| a.saves = Some(dir.clone())) else { return };
        gui.step("click=BTN_LOADGAME").expect("Load Game");
        gui.step("dclick=ROW3").expect("a double click on a row");
        assert_eq!(rows(&mut gui, "LB_GAMES").1, 3, "the row is selected");
        gui.frame(1.0 / 30.0).expect("a frame");
        assert!(matches!(gui.kind, Kind::SaveLoad(_)) && gui.loaded.is_none() && !gui.done, "and nothing is loaded");
    }

    /// A second press within the double click time and rectangle is the double click (the manager's argument 1, event
    /// 0x43's -1); the pair starts again after it, a slow second press is a new first one.
    #[test]
    fn a_second_press_close_in_time_and_place_is_a_double_click() {
        let Some(mut gui) = menu() else { return };
        gui.step("mouse=300,300").expect("mouse");
        gui.mouse_button(Button::Left, true);
        gui.mouse_button(Button::Left, false);
        assert!(gui.last_press.is_some());
        gui.mouse_button(Button::Left, true);
        assert!(gui.last_press.is_none(), "the double click used the pair");
        gui.mouse_button(Button::Left, false);
        gui.ms += u64::from(gui.double_rule.time_ms) + 1;
        gui.mouse_button(Button::Left, true);
        assert!(gui.last_press.is_some(), "a slow press is a first one");
        gui.mouse_button(Button::Left, false);
        gui.step("mouse=400,300").expect("mouse");
        gui.mouse_button(Button::Left, true);
        assert!(gui.last_press.is_some(), "a press elsewhere is a first one");
    }

    /// The window's pixels are the GUI's (the window has the size of a mode chosen since): 1280x720 GUI in 2560x1440.
    #[test]
    fn the_cursor_is_scaled_from_the_window_to_the_gui() {
        let Some(mut gui) = menu() else { return };
        gui.window_cursor(640.0, 360.0, (2560, 1440));
        let m = gui.world.manager;
        assert_eq!((gui.world.ri32(m + manager::MOUSE_X).unwrap(), gui.world.ri32(m + manager::MOUSE_Y).unwrap()), (320, 180));
    }
    /// The developer module list (the developer switch) and the debug menus' lists: the wheel and the scroll bar scroll
    /// them and start no module; the middle button does nothing; a row starts its module.
    #[test]
    fn the_developer_lists_scroll_and_start_nothing_by_the_wheel_or_the_scroll_bar() {
        let Some(mut gui) = menu_with(|a| a.debug_menus = true) else { return };
        gui.step("click=BTN_WARP").expect("warp");
        assert!(gui.dev_modules.is_some());
        let (top, _, count) = rows(&mut gui, "LB_MODULES");
        let shown = visible(&mut gui, "LB_MODULES");
        assert!(count > shown + 4 && top == 0, "{count} modules, {shown} shown");
        gui.step("wheel=LB_MODULES:-3").expect("wheel");
        assert_eq!(rows(&mut gui, "LB_MODULES").0, 3);
        gui.step("sbclick=LB_MODULES:down").expect("down");
        assert_eq!(rows(&mut gui, "LB_MODULES").0, 4);
        gui.step("sbclick=LB_MODULES:pagedown").expect("track");
        gui.step("sbclick=LB_MODULES:pageup").expect("track");
        gui.step("mclick=LB_MODULES").expect("middle");
        gui.step("rclick=LB_MODULES").expect("right");
        gui.frame(1.0 / 30.0).expect("a frame");
        assert!(gui.dev_modules.is_some() && gui.module_start.is_none() && !gui.done, "nothing was started");
        let top = rows(&mut gui, "LB_MODULES").0;
        gui.step(&format!("click=ROW{}", top + 1)).expect("a row");
        assert!(gui.module_start.is_some() && gui.done, "a row starts its module");
        assert_eq!(rows(&mut gui, "LB_MODULES").0, top, "and the list stayed where it was");
    }

    /// The debug menu's list (Create Item): its wheel scrolls, its scroll bar's part presses nothing (Back at the
    /// top is a row: a stray release on the list used to be the selected row's click).
    #[test]
    fn the_debug_menus_list_scrolls_and_presses_nothing_by_the_wheel_or_the_scroll_bar() {
        let Some(game) = tsl_render::steam_install() else { return };
        let mut a = Args::new(game);
        a.debug_menus = true;
        a.screen = Some("debugitems".into());
        let mut gui = Gui::new(&a).expect("gui");
        let list = gui.controls_now().iter().find(|t| t.1 == Class::ListBox).map(|t| (t.0.clone(), t.2)).expect("the list");
        let shown = visible(&mut gui, &list.0);
        assert!(rows(&mut gui, &list.0).2 > shown + 4);
        gui.step(&format!("wheel={}:-3", list.0)).expect("wheel");
        assert_eq!(rows(&mut gui, &list.0).0, 3);
        gui.step(&format!("sbclick={}:down", list.0)).expect("down");
        assert_eq!(rows(&mut gui, &list.0).0, 4);
        gui.step(&format!("mclick={}", list.0)).expect("middle");
        gui.frame(1.0 / 30.0).expect("a frame");
        assert!(gui.front.is_some() && !gui.done, "nothing was pressed and the menu is still up");
    }
    /// The held arrow of a scroll bar (the list box's Draw: the timer starts at 0.5 s, then an event every 0.1 s while
    /// the mouse stays on the arrow; the step is the frame's seconds): a row at once, nothing more for half a second,
    /// then about ten a second, and the release adds nothing. (The step was 1.0 a frame: five rows every frame.)
    #[test]
    fn a_held_arrow_repeats_after_half_a_second_and_then_every_tenth() {
        let Some(mut gui) = menu() else { return };
        gui.step("click=BTN_MUSIC").expect("Music");
        gui.step("sbdown=LB_MUSIC:down").expect("the arrow held");
        assert_eq!(rows(&mut gui, "LB_MUSIC").0, 1, "a row at once");
        gui.step("wait=0.4").expect("wait");
        assert_eq!(rows(&mut gui, "LB_MUSIC").0, 1, "nothing for the first half second");
        gui.step("wait=0.6").expect("wait");
        let held = rows(&mut gui, "LB_MUSIC").0;
        assert!((5..=7).contains(&held), "about five repeats in the next half second: top row {held}");
        gui.step("unclick=1").expect("release");
        gui.step("wait=0.5").expect("wait");
        assert_eq!(rows(&mut gui, "LB_MUSIC").0, held, "the release stops it");
        assert_eq!(music_state(&gui), (false, false));
    }
}
