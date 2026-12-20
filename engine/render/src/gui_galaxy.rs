//! The galaxy map standalone (CSWGuiInGameGalaxyMap, galaxymap_p.gui; "Galaxy map and
//! terminal screens"): the Ebon Hawk's star map, opened by ShowGalaxyMap(nPlanet).
//!
//! **The constructor** loads LBL_DESC, LBL_PLANETNAME, 3D_PlanetModel, 3D_PlanetDisplay
//! LBL_BAR1, LBL_BAR2, BTN_ACCEPT and BTN_BACK, then for each of planetary.2da's sixteen rows the control
//! its GUITag names (a blank tag loads nothing) as a button whose flag 4 (highlights on its own) is cleared
//! with the event 0x27 bound to. Each row's Icon is the button's border and highlight fill, its
//! Name and Description strrefs and Model resref are kept, the button is made
//! inactive; two scene views are built (the star field `galaxy` behind the buttons, the planet's own).
//!
//! **The two scene views** (gui_scene.rs, drawn every frame as CSWGui3DSceneView::Draw draws them): the star
//! field `galaxy` playing "default" with the camera on its camerahook, and the planet DisplayPlanet adds
//! playing "zoomin" once and then "rotate" (`gui_scene::display_planet_calls`): the camera comes in with zoomin
//! and stays there while rotate turns the texture. `TSL_GALAXY_AT=SECONDS` runs a new planet's scene that far at
//! once (a screenshot of the zoomed planet without waiting).
//!
//! Not here: the controller's glyphs puts before Accept and Back; the pause and input class of
//! (the host holds the game still while the map is up).

use tsl_gui::mem::MemWorld;
use tsl_gui::obj::{border, button, control};
use tsl_gui::world::{Mem, Res};
use tsl_nwscript::commands::INVALID;
use tsl_sim::galaxy;

use crate::gui::ResHost;
use crate::gui_menu::{self, Act, Ctx, Message, Panel, Screen};
use crate::menu_data::Tables;

/// planetary.2da's rows the screen reads.
const PLANETS: usize = 16;
/// The constructor's loads before the planets' buttons.
const LOADS: [&str; 8] = ["LBL_DESC", "LBL_PLANETNAME", "3D_PlanetModel", "3D_PlanetDisplay", "LBL_BAR1", "LBL_BAR2", "BTN_ACCEPT", "BTN_BACK"];
/// The message of choosing the planet the ship is at.
const HERE: u32 = 0x1eabd;
/// The script Accept runs.
pub const TRAVEL_SCRIPT: &str = "k_sup_galaxymap";
/// The star field's model ( AddModel("galaxy")).
const GALAXY_MODEL: &str = "galaxy";

/// What the constructor keeps of a planetary.2da row.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    pub guitag: String,
    pub icon: String,
    pub model: String,
    /// Name and Description strrefs (a blank cell: 0, GetINTEntry's answer for it).
    pub name: u32,
    pub description: u32,
    pub locked_out: Option<u32>,
    /// The button the GUITag loaded, 0: none.
    pub button: u32,
}

pub struct Galaxy {
    p: Panel,
    rows: Vec<Row>,
    shown: i32,
    here: i32,
    message: Option<Message>,
}

fn text(t: &mut Tables, host: &ResHost, row: i32, column: &str) -> String {
    String::from_utf8_lossy(&t.string(host, "planetary", row, column)).into_owned()
}

impl Galaxy {
    pub fn new(w: &mut MemWorld<ResHost>) -> Res<Galaxy> {
        let mut t = Tables::default();
        let mut rows = vec![Row::default(); PLANETS];
        for (i, r) in rows.iter_mut().enumerate() {
            let row = i as i32;
            *r = Row {
                guitag: text(&mut t, &w.host, row, "guitag"),
                icon: text(&mut t, &w.host, row, "icon"),
                model: text(&mut t, &w.host, row, "model"),
                name: t.int(&w.host, "planetary", row, "name").unwrap_or(0) as u32,
                description: t.int(&w.host, "planetary", row, "description").unwrap_or(0) as u32,
                locked_out: t.int(&w.host, "planetary", row, "lockedoutreason").map(|v| v as u32),
                button: 0,
            };
        }
        let mut loads: Vec<(&str, u32)> = LOADS.iter().map(|t| (*t, 1)).collect();
        loads.extend(rows.iter().filter(|r| !r.guitag.is_empty()).map(|r| (r.guitag.as_str(), 1)));
        // The planets' buttons are the .gui's buttons (CONTROLTYPE 6).
        let p = gui_menu::build(w, "galaxymap_p", &loads)?;
        for r in rows.iter_mut() {
            r.button = if r.guitag.is_empty() { 0 } else { p.get(&r.guitag).unwrap_or(0) };
            if r.button == 0 {
                continue;
            }
            // Flag 4 (highlights on its own) cleared, the icon the border's and highlight's fill, inactive.
            w.wbits(r.button + control::FLAGS, control::HIGHLIGHTS, 0)?;
            if !r.icon.is_empty() {
                gui_menu::set_fill_at(w, r.button + button::BORDER + border::PARAMS, &r.icon)?;
                gui_menu::set_fill_at(w, r.button + button::HILIGHT + border::PARAMS, &r.icon)?;
            }
            w.vcall(r.button, gui_menu::V_SET_ACTIVE, &[0])?;
        }
        w.reset_scratch();
        Ok(Galaxy { p, rows, shown: -1, here: -1, message: None })
    }

    #[cfg(test)]
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    #[cfg(test)]
    pub fn shown(&self) -> i32 {
        self.shown
    }

    #[cfg(test)]
    pub fn here(&self) -> i32 {
        self.here
    }

    fn button(&self, planet: i32) -> u32 {
        usize::try_from(planet).ok().and_then(|i| self.rows.get(i)).map_or(0, |r| r.button)
    }

    fn set_active(&self, w: &mut MemWorld<ResHost>, planet: i32, on: bool) -> Res<()> {
        let b = self.button(planet);
        if b != 0 {
            w.vcall(b, gui_menu::V_SET_ACTIVE, &[on as u32])?;
            w.reset_scratch();
        }
        Ok(())
    }

    /// CSWGuiMessageBox with `strref` (SetAllowCancel(0), SetCallback(0, 0, 0)): logged, up on the host's next look.
    fn say(&mut self, w: &MemWorld<ResHost>, cx: &mut Ctx, strref: u32) {
        let text = w.host.talk(strref);
        cx.log.push(format!("galaxy: message: {}", String::from_utf8_lossy(&text)));
        self.message = Some(Message { text, cancel: false, token: 0 });
    }

    /// CSWGuiInGameGalaxyMap::DisplayPlanet.
    fn display(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, planet: i32) -> Res<()> {
        if planet == -1 || planet == self.shown {
            return Ok(());
        }
        let Some(row) = usize::try_from(planet).ok().and_then(|i| self.rows.get(i)).cloned() else { return Ok(()) };
        let (mut name, mut description) = (Vec::new(), Vec::new());
        if row.name != 0 {
            name = w.host.talk(row.name);
        }
        if row.description != 0 {
            description = w.host.talk(row.description);
        }
        gui_menu::set_text(w, &self.p, "LBL_PLANETNAME", &name)?;
        gui_menu::set_text(w, &self.p, "LBL_DESC", &description)?;
        self.shown = planet;
        self.planet_view(w, cx)?;
        cx.log.push(format!("galaxy: planet {planet} {}: {} (model {})", row.guitag, String::from_utf8_lossy(&name), row.model));
        Ok(())
    }

    /// DisplayPlanet's scene part (`gui_scene::display_planet_calls`): the planet's model in 3D_PlanetModel, a new
    /// scene for it (RemoveModel and AddModel), "zoomin" once and then "rotate", drawn every frame from now on.
    fn planet_view(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        let Some(row) = usize::try_from(self.shown).ok().and_then(|i| self.rows.get(i)) else { return Ok(()) };
        if row.model.is_empty() || cx.tables.views_off {
            return Ok(());
        }
        let model = row.model.clone();
        if crate::gui_scene::show_planet(w, &self.p, "3D_PlanetModel", &model)? {
            let at = std::env::var("TSL_GALAXY_AT").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
            if at > 0.0
                && let Some(label) = self.p.get("3D_PlanetModel")
            {
                crate::gui_scene::advance(w, label, at);
            }
        }
        Ok(())
    }

    fn move_by(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, step: i32) -> Res<()> {
        // NextPlanet / PrevPlanet: from the selected planet the next available one, the
        // sixteen round; the equality with the selected one is tested before the wrap.
        let selected = galaxy::selected_planet(cx.runner);
        if selected == -1 {
            return Ok(());
        }
        self.set_active(w, selected, false)?;
        let mut c = selected;
        loop {
            c += step;
            if c == selected {
                break;
            }
            if step > 0 && c > 15 {
                c = 0;
            }
            if step < 0 && c < 0 {
                c = 15;
            }
            if galaxy::planet_available(cx.runner, c) != 0 {
                galaxy::select_planet(cx.runner, c);
                break;
            }
        }
        let now = galaxy::selected_planet(cx.runner);
        self.set_active(w, now, true)?;
        self.display(w, cx, now)
    }

    /// Accept (0x27, 0x2d).
    fn accept(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<Act> {
        let selected = galaxy::selected_planet(cx.runner);
        if selected == self.here {
            self.say(w, cx, HERE);
            return Ok(Act::Done);
        }
        if galaxy::planet_selectable(cx.runner, selected) == 0 {
            if selected != -1
                && let Some(reason) = self.rows.get(selected as usize).and_then(|r| r.locked_out)
            {
                self.say(w, cx, reason);
            }
            return Ok(Act::Done);
        }
        // (non-zero in the running game) -> the script runs for OBJECT_INVALID, with the GUI's
        // raised round it; then HideGalaxyMapGui.
        cx.log.push(format!("galaxy: {TRAVEL_SCRIPT} for planet {selected} ({})", self.rows[selected as usize].guitag));
        let ran = cx.runner.run_script(TRAVEL_SCRIPT.as_bytes(), INVALID, &mut tsl_sim::script::Quiet);
        cx.log.push(format!(
            "galaxy: {TRAVEL_SCRIPT} {}",
            match ran {
                None => "is not in the install".to_string(),
                Some(Ok(())) => "ran".to_string(),
                Some(Err(e)) => format!("stopped: {e:?}"),
            }
        ));
        Ok(Act::Close)
    }
}

impl Screen for Galaxy {
    fn panel(&self) -> &Panel {
        &self.p
    }

    fn take_message(&mut self) -> Option<Message> {
        self.message.take()
    }

    /// virtual method.
    fn opened(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        // virtual method ran when the map last came down: every planet button made inactive.
        for i in 0..16 {
            self.set_active(w, i, false)?;
        }
        // The two scene views draw their model, not the .gui labels' text ("Galaxy", "Animating Planet Model").
        for tag in ["3D_PlanetDisplay", "3D_PlanetModel"] {
            gui_menu::set_text(w, &self.p, tag, b"")?;
        }
        let mut selected = galaxy::selected_planet(cx.runner);
        self.here = selected;
        self.shown = -1;
        if selected == -1 {
            for i in 0..16 {
                if galaxy::planet_available(cx.runner, i) != 0 && galaxy::planet_selectable(cx.runner, i) != 0 {
                    galaxy::select_planet(cx.runner, i);
                    break;
                }
            }
            selected = galaxy::selected_planet(cx.runner);
        }
        self.set_active(w, selected, true)?;
        self.display(w, cx, selected)?;
        for i in 0..16 {
            let b = self.button(i);
            if b != 0 {
                crate::gui_dialog::flag(w, b, control::VISIBLE, galaxy::planet_available(cx.runner, i) & 1 != 0)?;
            }
        }
        // The star field behind the buttons: AddModel("galaxy"), PlayAnimation("default", 1.0, 0
        // 0) and the camera on its camerahook, drawn every frame.
        if !cx.tables.views_off {
            crate::gui_scene::show_model(w, &self.p, "3D_PlanetDisplay", GALAXY_MODEL, Some(&crate::gui_scene::Play::Loop("default".into())))?;
        }
        let mut listed = Vec::new();
        for i in 0..16 {
            if galaxy::planet_available(cx.runner, i) != 0 {
                let locked = if galaxy::planet_selectable(cx.runner, i) != 0 { "" } else { " (locked)" };
                listed.push(format!("{i} {}{locked}", self.rows[i as usize].guitag.trim_start_matches("LBL_Planet_")));
            }
        }
        cx.log.push(format!("galaxy: at planet {}, selected {}; available: {}", self.here, selected, listed.join(", ")));
        Ok(())
    }

    /// Draw: the selected planet's button active again (the two scene views are drawn
    /// with the panel: gui_scene.rs `frame`).
    fn update(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        let selected = galaxy::selected_planet(cx.runner);
        self.set_active(w, selected, true)?;
        Ok(())
    }

    /// HandleInputEvent.
    fn input(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, event: u32) -> Res<Act> {
        match event {
            0x27 | 0x2d => {
                play(w, 0);
                self.accept(w, cx)
            }
            0x28 | 0x2e | 0xdf => {
                play(w, 0);
                Ok(Act::Close)
            }
            0x2f | 0x31 | 0x3d | 0x3f => {
                play(w, 1);
                self.move_by(w, cx, -1)?;
                Ok(Act::Done)
            }
            0x30 | 0x32 | 0x3e | 0x40 => {
                play(w, 1);
                self.move_by(w, cx, 1)?;
                Ok(Act::Done)
            }
            _ => Ok(Act::Pass),
        }
    }

    fn clicked(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, c: u32) -> Res<Act> {
        match self.p.tag(c).unwrap_or("") {
            "BTN_ACCEPT" => self.input(w, cx, 0x27),
            "BTN_BACK" => self.input(w, cx, 0x28),
            _ => {
                // : a planet's button that isn't the selected planet's.
                if let Some(planet) = self.rows.iter().position(|r| r.button == c && c != 0) {
                    let planet = planet as i32;
                    let selected = galaxy::selected_planet(cx.runner);
                    if selected == -1 || selected != planet {
                        if selected != -1 {
                            self.set_active(w, selected, false)?;
                        }
                        galaxy::select_planet(cx.runner, planet);
                        let now = galaxy::selected_planet(cx.runner);
                        self.display(w, cx, now)?;
                    }
                }
                Ok(Act::Done)
            }
        }
    }
}

fn play(w: &mut MemWorld<ResHost>, row: u32) {
    let m = w.manager;
    let _ = w.tcall(0x0041_22a0, m, &[row]);
    w.reset_scratch();
}
