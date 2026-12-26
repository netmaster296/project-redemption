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

use tsl_gui::mem::{Draw, GuiString, Host, MemWorld};
use tsl_gui::obj::{border, button, control};
use tsl_gui::world::{Mem, Res};
use tsl_nwscript::commands::INVALID;
use tsl_sim::galaxy;
use tsl_sim::phase_d::{self, GalacticEconomy, StarfighterMission};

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
    /// Space Combat sidequest contracts discovered across planets & HoloNet (`PR_SPC_DISC`),
    /// rendered directly over the Galaxy Map starfield as interactive targeting beacons.
    discovered: Vec<StarfighterMission>,
    /// Currently targeted Space Contract (when `Some`, `BTN_ACCEPT` launches the Ebon Hawk sortie!).
    selected_mission: Option<StarfighterMission>,
    /// Space Contract currently under the mouse cursor for hover highlighting.
    hovered_mission: Option<StarfighterMission>,
    /// Live Galactic Economic Superiority & G0-T0 Republic Stabilization snapshot.
    econ: GalacticEconomy,
    /// When true (`--no-redeemed` / unpackaged strict Classic Vanilla mode), suppresses
    /// expansion Galactic Economy telemetry strip & Space Contract beacons.
    classic_vanilla_only: bool,
}

fn text(t: &mut Tables, host: &ResHost, row: i32, column: &str) -> String {
    String::from_utf8_lossy(&t.string(host, "planetary", row, column)).into_owned()
}

/// Helper: solid or translucent filled rectangle via `Draw::Viewport` + `Draw::CloseViewport`.
fn push_rect(out: &mut Vec<Draw>, x: i32, y: i32, w: i32, h: i32, color: [f32; 3], alpha: f32) {
    if w <= 0 || h <= 0 || alpha <= 0.0 {
        return;
    }
    out.push(Draw::Viewport { x, y, w, h, color, alpha });
    out.push(Draw::CloseViewport);
}

/// Helper: 1 px rectangular outline built from four thin edges.
fn push_border(out: &mut Vec<Draw>, x: i32, y: i32, w: i32, h: i32, t: i32, color: [f32; 3], alpha: f32) {
    if w <= 0 || h <= 0 || t <= 0 {
        return;
    }
    push_rect(out, x, y, w, t, color, alpha);
    push_rect(out, x, y + h - t, w, t, color, alpha);
    push_rect(out, x, y + t, t, (h - 2 * t).max(0), color, alpha);
    push_rect(out, x + w - t, y + t, t, (h - 2 * t).max(0), color, alpha);
}

/// Helper: single-line native KOTOR II GUI text (`Draw::Text`) using crisp retail `dialogfont16x16b`.
fn push_label(
    w: &mut MemWorld<ResHost>,
    out: &mut Vec<Draw>,
    x: i32,
    y: i32,
    box_w: i32,
    box_h: i32,
    text: &str,
    font_name: &str,
    scale: f32,
    color: [f32; 3],
    alpha: f32,
    alignment: u32,
) {
    if text.is_empty() {
        return;
    }
    let bytes = text.as_bytes().to_vec();
    let screen_w = w.ri32(tsl_gui::addr::SCREEN_WIDTH).unwrap_or(800);
    let global_fs = gui_menu::gui_scale(screen_w);
    let measured = w
        .host
        .font(font_name)
        .map(|f| (f.width(&bytes) * scale).ceil() as i32)
        .unwrap_or_else(|| ((bytes.len() as f32) * 8.0 * scale).ceil() as i32);
    let font = font_name.as_bytes().to_vec();
    out.push(Draw::Text {
        string: GuiString {
            text: bytes.clone(),
            font: font.clone(),
            color,
            alpha,
            alignment,
            position: (x, y),
            size: (box_w.max(measured), box_h.max(18)),
            lines: vec![bytes.clone()],
            widths: vec![measured],
            lengths: vec![bytes.len() as i32],
            scale,
            font_scale: global_fs,
            cursor: -1,
            fonts: [font, Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new()],
        },
        alpha,
    });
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
        Ok(Galaxy {
            p,
            rows,
            shown: -1,
            here: -1,
            message: None,
            discovered: Vec::new(),
            selected_mission: None,
            hovered_mission: None,
            econ: GalacticEconomy::default(),
            classic_vanilla_only: false,
        })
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

    #[cfg(test)]
    pub fn selected_mission(&self) -> Option<StarfighterMission> {
        self.selected_mission
    }

    #[cfg(test)]
    pub fn discovered_missions(&self) -> &[StarfighterMission] {
        &self.discovered
    }

    /// Screen-space `(x, y, w, h)` of `3D_PlanetDisplay` (starfield viewport), accounting for panel centering/scaling.
    fn starfield_rect(&self, w: &mut MemWorld<ResHost>) -> (i32, i32, i32, i32) {
        let pe = w
            .rext(self.p.panel + tsl_gui::obj::panel::EXTENT)
            .map_or((0, 0), |e| (e.left, e.top));
        if let Some(disp) = self.p.get("3D_PlanetDisplay")
            && let Ok(de) = w.rext(disp + control::EXTENT)
            && de.width > 0
            && de.height > 0
        {
            return (pe.0 + de.left, pe.1 + de.top, de.width, de.height);
        }
        (pe.0 + 134, pe.1 + 105, 532, 214)
    }

    /// Screen-space `(bx, by)` center of a discovered Space Contract beacon over the starfield.
    pub fn beacon_screen_pos(&self, w: &mut MemWorld<ResHost>, mission: StarfighterMission) -> (i32, i32) {
        let (sx, sy, sw, sh) = self.starfield_rect(w);
        let (mx, my) = mission.galaxy_map_pos();
        let bx = sx + (((mx - 134) as f32) * (sw as f32 / 532.0)).round() as i32;
        let by = sy + (((my - 105) as f32) * (sh as f32 / 214.0)).round() as i32;
        (bx, by)
    }

    /// Hit-tests all discovered Space Contract beacons + their compact labels at GUI cursor `(gx, gy)`.
    fn mission_at(&self, w: &mut MemWorld<ResHost>, gx: i32, gy: i32) -> Option<StarfighterMission> {
        let mut best: Option<(i32, StarfighterMission)> = None;
        for &m in &self.discovered {
            let (bx, by) = self.beacon_screen_pos(w, m);
            let dx = gx - bx;
            let dy = gy - by;
            let on_beacon = dx.abs() <= 16 && dy.abs() <= 16;
            let on_pill = dx.abs() <= 46 && dy >= 10 && dy <= 28;
            if on_beacon || on_pill {
                let d2 = dx * dx + dy * dy;
                if best.is_none_or(|(bd, _)| d2 < bd) {
                    best = Some((d2, m));
                }
            }
        }
        best.map(|(_, m)| m)
    }

    /// Tracks mouse hover over Space Contract beacons on the Galaxy Map starfield.
    pub fn update_hover_pos(&mut self, w: &mut MemWorld<ResHost>, gx: i32, gy: i32) {
        self.hovered_mission = self.mission_at(w, gx, gy);
    }

    /// Handles left-mouse click release at GUI `(gx, gy)`: clicking a discovered Space Contract beacon
    /// targets it (showing its tactical/economic briefing & 3D sector hologram); clicking an already-
    /// targeted beacon launches the Ebon Hawk straight into the battle!
    pub fn click_pos(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, gx: i32, gy: i32) -> Res<Option<Act>> {
        let Some(mission) = self.mission_at(w, gx, gy) else {
            return Ok(None);
        };
        play(w, 0);
        if self.selected_mission == Some(mission) {
            return self.accept(w, cx).map(Some);
        }
        self.select_mission(w, cx, mission)?;
        Ok(Some(Act::Done))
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

    /// Selects a discovered Space Combat sidequest contract directly on the Galaxy Map.
    pub fn select_mission(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, mission: StarfighterMission) -> Res<()> {
        let selected_planet = galaxy::selected_planet(cx.runner);
        if selected_planet != -1 {
            self.set_active(w, selected_planet, false)?;
        }
        self.selected_mission = Some(mission);
        self.shown = -1;
        self.econ = phase_d::galactic_economy(cx.runner);
        let cleared = (self.econ.cleared_mask & mission.bit()) != 0;
        let title = if cleared {
            format!("[CLEARED CONTRACT] {}", mission.short_map_label())
        } else {
            format!("[SPACE CONTRACT] {}", mission.short_map_label())
        };
        let desc = format!(
            "{}\n\n[G0-T0 TELEMETRY] Republic Stability: {}% ({}) | Dominant: {} | Press TRAVEL to deploy Ebon Hawk.",
            mission.galaxy_brief(),
            self.econ.republic_stability,
            self.econ.stability_label(),
            self.econ.dominant_faction().short_label(),
        );
        gui_menu::set_text(w, &self.p, "LBL_PLANETNAME", title.as_bytes())?;
        gui_menu::set_text(w, &self.p, "LBL_DESC", desc.as_bytes())?;
        if !cx.tables.views_off {
            let model = mission.galaxy_planet_model();
            if crate::gui_scene::show_planet(w, &self.p, "3D_PlanetModel", model)? {
                let at = std::env::var("TSL_GALAXY_AT").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
                if at > 0.0
                    && let Some(label) = self.p.get("3D_PlanetModel")
                {
                    crate::gui_scene::advance(w, label, at);
                }
            }
        }
        cx.log.push(format!("galaxy: space contract {:?}: {}", mission, mission.display_name()));
        Ok(())
    }

    /// CSWGuiInGameGalaxyMap::DisplayPlanet.
    fn display(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, planet: i32) -> Res<()> {
        if planet == -1 || (planet == self.shown && self.selected_mission.is_none()) {
            return Ok(());
        }
        self.selected_mission = None;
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

    /// Cycles exclusively through discovered Space Combat contracts (LB/RB bumper shortcut).
    fn cycle_missions(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, step: i32) -> Res<()> {
        if self.discovered.is_empty() {
            return Ok(());
        }
        let next = match self.selected_mission.and_then(|cur| self.discovered.iter().position(|&m| m == cur)) {
            Some(idx) => {
                let len = self.discovered.len() as i32;
                let n = (idx as i32 + step).rem_euclid(len) as usize;
                self.discovered[n]
            }
            None => {
                if step >= 0 {
                    self.discovered[0]
                } else {
                    *self.discovered.last().unwrap()
                }
            }
        };
        self.select_mission(w, cx, next)
    }

    fn move_by(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, step: i32) -> Res<()> {
        // When no Space Sidequest contracts have been discovered yet, preserve exact vanilla
        // 0..15 planet cycling.
        if self.discovered.is_empty() {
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
            return self.display(w, cx, now);
        }

        // Unified cycle: available retail planets followed by discovered Space Contracts!
        let avail_planets: Vec<i32> = (0..16)
            .filter(|&i| galaxy::planet_available(cx.runner, i) != 0)
            .collect();
        let total = avail_planets.len() + self.discovered.len();
        if total == 0 {
            return Ok(());
        }
        let cur_idx = if let Some(m) = self.selected_mission {
            self.discovered
                .iter()
                .position(|&x| x == m)
                .map(|mi| avail_planets.len() + mi)
                .unwrap_or(0)
        } else {
            let sel = galaxy::selected_planet(cx.runner);
            avail_planets.iter().position(|&p| p == sel).unwrap_or(0)
        };
        let next_idx = (cur_idx as i32 + step).rem_euclid(total as i32) as usize;
        if next_idx < avail_planets.len() {
            let old = galaxy::selected_planet(cx.runner);
            if old != -1 {
                self.set_active(w, old, false)?;
            }
            let p = avail_planets[next_idx];
            galaxy::select_planet(cx.runner, p);
            self.selected_mission = None;
            self.set_active(w, p, true)?;
            self.display(w, cx, p)
        } else {
            let m = self.discovered[next_idx - avail_planets.len()];
            self.select_mission(w, cx, m)
        }
    }

    /// Accept (0x27, 0x2d).
    fn accept(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<Act> {
        if let Some(mission) = self.selected_mission {
            phase_d::launch_space_mission_from_galaxy(cx.runner, mission);
            cx.log.push(format!("galaxy: launching space sidequest {:?} ({})", mission, mission.display_name()));
            return Ok(Act::Close);
        }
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
        let mut lenient = tsl_sim::script::Lenient::new(&cx.runner.scripts.defs);
        let ran = cx.runner.run_script(TRAVEL_SCRIPT.as_bytes(), INVALID, &mut lenient);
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

    /// Holographic overlays drawn directly over `galaxymap_p.gui`:
    /// 1. Top **Galactic Economy & G0-T0 Republic Stabilization Telemetry Strip**
    /// 2. Interactive faction-coded **Discovered Space Contract Sector Beacons** over the starfield
    /// 3. Compact bottom **Navigation & Space Contract Hint Bar** (anchored below `BTN_ACCEPT`)
    pub fn overlay_draws(&self, w: &mut MemWorld<ResHost>) -> Vec<Draw> {
        if self.classic_vanilla_only {
            return Vec::new();
        }
        let mut out = Vec::new();
        let (sx, sy, sw, sh) = self.starfield_rect(w);
        let ui_font = if w.host.font("dialogfont16x16b").is_some() {
            "dialogfont16x16b"
        } else {
            "fnt_d16x16"
        };
        let scale_hdr = (sw as f32 / 850.0).clamp(0.68, 0.92);
        let scale_row = (sw as f32 / 940.0).clamp(0.62, 0.80);
        let scale_tag = (sw as f32 / 1060.0).clamp(0.56, 0.72);

        // 1) TOP GALACTIC ECONOMY & G0-T0 REPUBLIC STABILIZATION TELEMETRY STRIP
        let bar_x = sx - 2;
        let bar_w = sw + 4;
        let bar_h = 66;
        let bar_y = (sy - bar_h - 6).max(4);
        let dom = self.econ.dominant_faction();
        let dom_rgb = dom.rgb();
        let cyan = [0.18, 0.78, 0.86];
        push_rect(&mut out, bar_x, bar_y, bar_w, bar_h, [0.02, 0.05, 0.09], 0.90);
        push_border(&mut out, bar_x, bar_y, bar_w, bar_h, 1, cyan, 0.84);
        // Glowing accent strip along top edge in dominant faction color.
        push_rect(&mut out, bar_x + 1, bar_y + 1, bar_w - 2, 2, dom_rgb, 0.88);

        let hdr_left = format!("GALACTIC ECONOMY // DOMINANT: {}", dom.short_label());
        push_label(w, &mut out, bar_x + 10, bar_y + 6, bar_w - 220, 20, &hdr_left, ui_font, scale_hdr, dom_rgb, 1.0, 9);

        let contracts_txt = format!("CONTRACTS: {}/8", self.discovered.len());
        let contracts_rgb = if self.discovered.is_empty() { [0.62, 0.72, 0.78] } else { [0.98, 0.84, 0.34] };
        push_label(w, &mut out, bar_x + bar_w - 210, bar_y + 6, 200, 20, &contracts_txt, ui_font, scale_hdr, contracts_rgb, 1.0, 12);

        // Row 2: Republic Stability progress meter + G0-T0 65% discount threshold marker + 4 faction scores.
        let stab = self.econ.republic_stability.min(100);
        let stab_rgb = if stab >= 65 {
            [0.24, 0.94, 0.58]
        } else if stab >= 40 {
            [0.98, 0.76, 0.24]
        } else {
            [0.96, 0.30, 0.24]
        };
        let stab_lbl_w = (bar_w as f32 * 0.23).round() as i32;
        push_label(w, &mut out, bar_x + 10, bar_y + 26, stab_lbl_w, 18, "REP STABILITY:", ui_font, scale_row, [0.80, 0.92, 0.96], 1.0, 9);
        let meter_x = bar_x + 10 + (152.0 * scale_row).round() as i32;
        let meter_y = bar_y + 28;
        let compact_row = bar_w < 640;
        let meter_w = if compact_row {
            ((bar_w as f32) * 0.16).round().clamp(72.0, 110.0) as i32
        } else {
            ((bar_w as f32) * 0.20).round().clamp(110.0, 180.0) as i32
        };
        let meter_h = 10;
        push_rect(&mut out, meter_x, meter_y, meter_w, meter_h, [0.07, 0.13, 0.18], 0.96);
        let fill_w = ((meter_w as f32) * (stab as f32 / 100.0)).round() as i32;
        push_rect(&mut out, meter_x, meter_y, fill_w.clamp(0, meter_w), meter_h, stab_rgb, 0.95);
        push_border(&mut out, meter_x, meter_y, meter_w, meter_h, 1, [0.35, 0.65, 0.75], 0.72);
        // 65% G0-T0 Republic Stabilization Discount threshold marker tick!
        let tick_x = meter_x + ((meter_w as f32) * 0.65).round() as i32;
        push_rect(&mut out, tick_x, meter_y - 1, 2, meter_h + 2, [1.0, 0.95, 0.65], 0.94);

        let stab_val = if compact_row {
            format!("{}%", stab)
        } else {
            format!("{}% {}", stab, self.econ.stability_label())
        };
        let stab_x = meter_x + meter_w + 6;
        let stab_box_w = if compact_row { 46 } else { 150 };
        push_label(w, &mut out, stab_x, bar_y + 26, stab_box_w, 18, &stab_val, ui_font, scale_row, stab_rgb, 1.0, 9);

        let scores = format!(
            "REP {} | EXC {} | HUT {} | MND {}",
            self.econ.republic, self.econ.exchange, self.econ.hutt, self.econ.mandalorian
        );
        let scores_scale = if compact_row { (scale_row * 0.88).max(0.52) } else { scale_row };
        let scores_left = (stab_x + stab_box_w + 4).max(bar_x + bar_w - 310);
        let scores_w = (bar_x + bar_w - 8 - scores_left).max(120);
        push_label(w, &mut out, scores_left, bar_y + 26, scores_w, 18, &scores, ui_font, scores_scale, [0.78, 0.90, 0.94], 0.96, 12);

        // Row 3: Active Galactic Economic Perk (G0-T0 telemetry).
        let perk = format!("G0-T0: {}", self.econ.active_perk_summary());
        let perk_rgb = if self.econ.republic_discount_active() {
            [0.34, 0.98, 0.68]
        } else {
            [0.66, 0.88, 0.96]
        };
        push_label(w, &mut out, bar_x + 10, bar_y + 46, bar_w - 20, 18, &perk, ui_font, scale_row, perk_rgb, 0.98, 9);

        // 2) DISCOVERED SPACE CONTRACT SECTOR BEACONS DIRECTLY OVER 3D_PlanetDisplay
        for &m in &self.discovered {
            let (bx, by) = self.beacon_screen_pos(w, m);
            let is_sel = self.selected_mission == Some(m);
            let is_hov = self.hovered_mission == Some(m);
            let cleared = (self.econ.cleared_mask & m.bit()) != 0;
            let base_rgb = m.faction_color_rgb();
            let frame_rgb = if is_sel {
                [1.0, 0.92, 0.45]
            } else if is_hov {
                [0.92, 0.98, 1.0]
            } else {
                base_rgb
            };
            let halo_a = if is_sel { 0.42 } else if is_hov { 0.34 } else { 0.22 };
            let r = if is_sel { 11 } else { 9 };

            // Translucent tactical diamond halo + corner targeting brackets + glowing orbital core.
            push_rect(&mut out, bx - r, by - r, r * 2, r * 2, base_rgb, halo_a);
            push_border(&mut out, bx - r, by - r, r * 2, r * 2, if is_sel { 2 } else { 1 }, frame_rgb, 0.95);
            // Crosshair pips extending out from the beacon.
            push_rect(&mut out, bx - r - 4, by - 1, 4, 2, frame_rgb, 0.90);
            push_rect(&mut out, bx + r, by - 1, 4, 2, frame_rgb, 0.90);
            push_rect(&mut out, bx - 1, by - r - 4, 2, 4, frame_rgb, 0.90);
            push_rect(&mut out, bx - 1, by + r, 2, 4, frame_rgb, 0.90);
            // Inner glowing core (emerald check pip if contract already cleared!).
            let core_rgb = if cleared { [0.24, 0.98, 0.56] } else { [1.0, 0.98, 0.90] };
            push_rect(&mut out, bx - 3, by - 3, 6, 6, core_rgb, 0.98);

            // Compact readable sector label pill right beneath the beacon.
            let lbl = if cleared {
                format!("* {}", m.short_map_label())
            } else {
                m.short_map_label().to_string()
            };
            let tw = w
                .host
                .font(ui_font)
                .map(|f| (f.width(lbl.as_bytes()) * scale_tag).ceil() as i32)
                .unwrap_or_else(|| ((lbl.len() as f32) * 7.0 * scale_tag).ceil() as i32);
            let pw = (tw + 12).clamp(70, 170);
            let ph = 16;
            let px = (bx - pw / 2).clamp(sx + 2, (sx + sw - pw - 2).max(sx + 2));
            let py = (by + r + 3).min(sy + sh - ph - 2);
            push_rect(&mut out, px, py, pw, ph, [0.02, 0.05, 0.09], if is_sel { 0.92 } else { 0.82 });
            push_border(&mut out, px, py, pw, ph, 1, frame_rgb, if is_sel || is_hov { 0.92 } else { 0.45 });
            push_label(w, &mut out, px, py + 2, pw, ph, &lbl, ui_font, scale_tag, frame_rgb, 1.0, 10);
        }

        // 3) SUBTLE BOTTOM HINT STRIP ANCHORED CLEANLY BELOW BTN_ACCEPT / BTN_BACK AT EVERY RESOLUTION
        let pe_top = w
            .rext(self.p.panel + tsl_gui::obj::panel::EXTENT)
            .map_or(0, |e| e.top);
        let btn_bottom = self
            .p
            .get("BTN_ACCEPT")
            .and_then(|c| w.rext(c + control::EXTENT).ok())
            .map(|e| pe_top + e.top + e.height)
            .unwrap_or(sy + sh + 216);
        let screen_h = w.ri32(tsl_gui::addr::SCREEN_HEIGHT).unwrap_or(600);
        let hint_h = 22;
        let hint_y = (btn_bottom + 4).min((screen_h - hint_h - 2).max(0));
        let hint = if self.discovered.is_empty() {
            "EXPLORE TELOS, NAR SHADDAA, ONDERON, DXUN & HOLONET TO UNLOCK SPACE CONTRACTS"
        } else {
            "CLICK SECTOR BEACON OR LB/RB TO TARGET SPACE CONTRACT  |  TRAVEL TO LAUNCH EBON HAWK"
        };
        push_rect(&mut out, bar_x, hint_y, bar_w, hint_h, [0.02, 0.05, 0.09], 0.86);
        push_border(&mut out, bar_x, hint_y, bar_w, hint_h, 1, [0.16, 0.56, 0.64], 0.62);
        push_label(w, &mut out, bar_x + 6, hint_y + 4, bar_w - 12, 18, hint, ui_font, scale_row, [0.72, 0.90, 0.94], 0.96, 10);

        out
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
        self.classic_vanilla_only = cx.runner.server.classic_vanilla_only;
        // Refresh discovered planetary Space Contracts and Galactic Economy telemetry.
        self.econ = phase_d::galactic_economy(cx.runner);
        self.discovered = if self.classic_vanilla_only {
            Vec::new()
        } else {
            StarfighterMission::ALL
                .into_iter()
                .filter(|&m| phase_d::is_mission_discovered(cx.runner, m))
                .collect()
        };
        self.selected_mission = None;
        self.hovered_mission = None;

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
        cx.log.push(format!(
            "galaxy: at planet {}, selected {}; available: {}; space contracts: {}/8 (Republic Stability {}%)",
            self.here,
            selected,
            listed.join(", "),
            self.discovered.len(),
            self.econ.republic_stability
        ));
        Ok(())
    }

    /// Draw: the selected planet's button active again (the two scene views are drawn
    /// with the panel: gui_scene.rs `frame`).
    fn update(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        self.econ = phase_d::galactic_economy(cx.runner);
        if self.selected_mission.is_none() {
            let selected = galaxy::selected_planet(cx.runner);
            self.set_active(w, selected, true)?;
        }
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
            gui_menu::EV_PREV_MENU => {
                if !self.discovered.is_empty() {
                    play(w, 1);
                    self.cycle_missions(w, cx, -1)?;
                    Ok(Act::Done)
                } else {
                    Ok(Act::Pass)
                }
            }
            gui_menu::EV_NEXT_MENU => {
                if !self.discovered.is_empty() {
                    play(w, 1);
                    self.cycle_missions(w, cx, 1)?;
                    Ok(Act::Done)
                } else {
                    Ok(Act::Pass)
                }
            }
            _ => Ok(Act::Pass),
        }
    }

    fn clicked(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, c: u32) -> Res<Act> {
        match self.p.tag(c).unwrap_or("") {
            "BTN_ACCEPT" => self.input(w, cx, 0x27),
            "BTN_BACK" => self.input(w, cx, 0x28),
            _ => {
                // : a planet's button that isn't the selected planet's (or returning from a Space Contract!).
                if let Some(planet) = self.rows.iter().position(|r| r.button == c && c != 0) {
                    let planet = planet as i32;
                    let selected = galaxy::selected_planet(cx.runner);
                    let switching_from_mission = self.selected_mission.is_some();
                    if switching_from_mission || selected == -1 || selected != planet {
                        if selected != -1 && selected != planet {
                            self.set_active(w, selected, false)?;
                        }
                        galaxy::select_planet(cx.runner, planet);
                        let now = galaxy::selected_planet(cx.runner);
                        self.set_active(w, now, true)?;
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
