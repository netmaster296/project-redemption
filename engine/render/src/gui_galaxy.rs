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
use tsl_gui::obj::{border, button, control, label, text as gui_text};
use tsl_gui::world::{Mem, Res};
use tsl_nwscript::commands::INVALID;
use tsl_sim::disturbances::{
    self, GalaxyEchoState, MAL_STATE_DOMINION_DARK, MAL_STATE_MERCY_LIGHT,
    MAL_STATE_UNDIVIDED_WITNESS, PLANET_MALACHOR_V,
};
use tsl_sim::galaxy;
use tsl_sim::phase_d::{self, GalacticEconomy, StarfighterMission};

use crate::echo_map::{EchoMapOverlay, EchoNode, ResonanceOverlayState, polarity_rgb};
use crate::gui::ResHost;
use crate::gui_menu::{self, Act, Ctx, Message, Panel, Screen};
use crate::menu_data::Tables;

/// Custom Galaxy Map input event toggling Force Sight Echo mode ON/OFF (`F` key or clickable pill).
pub const EV_FORCE_SIGHT_TOGGLE: u32 = 0x1e0;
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
    /// True only once G0-T0 / Galactic Economy telemetry has actually unlocked in the campaign.
    econ_unlocked: bool,
    /// True when the Flexible Boarding Umbilical modification (`PR_SPC_UMBILICAL`) is installed.
    umbilical_installed: bool,
    /// When true (`--no-redeemed` / unpackaged strict Classic Vanilla mode), suppresses
    /// expansion Galactic Economy telemetry strip & Space Contract beacons.
    classic_vanilla_only: bool,
    /// True while the Exile possesses Force Sight (`spells.2da` row 176 / `PR_FORCE_SIGHT`).
    force_sight_owned: bool,
    /// User-toggleable Force Sight view switch (`F` key or clickable top-left pill on the map).
    force_sight_active: bool,
    /// True once Force Sight + Kreia's 2nd Ebon Hawk sensing lesson (`000_Kreia_Sight >= 2`) + Level 20 unlock Malachor V's Echo.
    malachor_unlocked: bool,
    /// Optional planet requested by `open_galaxy(planet)` (allows opening directly on Malachor V with Force Sight).
    requested_planet: Option<i32>,
    /// Local selection override when Force Sight focuses Malachor V before vanilla unlocks it.
    selected_override: Option<i32>,
    /// Cached galactic Echo telemetry computed when the map opens with Force Sight.
    echo_state: Option<GalaxyEchoState>,
    /// Live Force Sight Resonance Cascades snapshot from `tsl_sim::resonance_cascades`.
    resonance_state: ResonanceOverlayState,
    /// Set when Accept triggers the Malachor V Force Echo flashback + interactive bridge cutscene.
    malachor_echo_requested: bool,
    /// Vanilla `BTN_ACCEPT` text captured on construction so non-Echo selections restore it cleanly.
    default_accept_text: Vec<u8>,
    /// Vanilla `LBL_PLANETNAME` color captured on construction so non-Echo mode restores it cleanly.
    default_name_color: [f32; 3],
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
        let default_accept_text = p
            .get("BTN_ACCEPT")
            .map(|c| gui_menu::text_of(w, tsl_gui::snapshot::Class::Button, c).into_bytes())
            .filter(|b| !b.is_empty())
            .unwrap_or_else(|| b"Travel".to_vec());
        let default_name_color = p
            .get("LBL_PLANETNAME")
            .and_then(|c| {
                let base = c + label::TEXT + gui_text::COLOR;
                Some([w.rf32(base).ok()?, w.rf32(base + 4).ok()?, w.rf32(base + 8).ok()?])
            })
            .unwrap_or([0.102, 0.698, 0.549]);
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
            econ_unlocked: false,
            umbilical_installed: false,
            classic_vanilla_only: false,
            force_sight_owned: false,
            force_sight_active: true,
            malachor_unlocked: false,
            requested_planet: None,
            selected_override: None,
            echo_state: None,
            resonance_state: ResonanceOverlayState::default(),
            malachor_echo_requested: false,
            default_accept_text,
            default_name_color,
        })
    }

    /// Remembers the planet passed to `open_galaxy` so Force Sight can focus Malachor V on open.
    pub fn request_initial_planet(&mut self, planet: i32) {
        self.requested_planet = Some(planet);
    }

    /// Consumes a pending launch of the Malachor V Force Echo flashback + interactive bridge event.
    pub fn take_malachor_echo_event(&mut self) -> bool {
        std::mem::take(&mut self.malachor_echo_requested)
    }

    /// True while Force Sight is both owned by the Exile AND toggled ON on the Galaxy Map.
    pub fn force_sight_on(&self) -> bool {
        self.force_sight_owned && self.force_sight_active
    }

    /// Returns `true` if GUI coordinates `(mx, my)` lie inside the top-left clickable Force Sight
    /// toggle pill on `3D_PlanetDisplay`.
    pub fn hit_force_sight_pill(&self, w: &mut MemWorld<ResHost>, mx: i32, my: i32) -> bool {
        if !self.force_sight_owned {
            return false;
        }
        let Some(display_label) = self.p.get("3D_PlanetDisplay") else { return false };
        let (Ok(p_ext), Ok(disp)) = (
            w.rext(self.p.panel + tsl_gui::obj::panel::EXTENT),
            w.rext(display_label + control::EXTENT),
        ) else {
            return false;
        };
        let (px, py, pw, ph) = if self.force_sight_active {
            crate::echo_map::FORCE_SIGHT_PILL_ON
        } else {
            crate::echo_map::FORCE_SIGHT_PILL_OFF
        };
        let x0 = p_ext.left + disp.left + px - 2;
        let y0 = p_ext.top + disp.top + py - 2;
        mx >= x0 && mx <= x0 + pw + 4 && my >= y0 && my <= y0 + ph + 4
    }

    /// Toggles Force Sight Echo mode ON/OFF live on the Galaxy Map without closing the screen.
    pub fn toggle_force_sight(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<bool> {
        if !self.force_sight_owned {
            return Ok(false);
        }
        self.force_sight_active = !self.force_sight_active;
        let active = self.force_sight_on();
        play(w, 0);

        // Update Malachor V button visibility (visible in Force Sight if unlocked, else vanilla only).
        let mal_btn = self.button(PLANET_MALACHOR_V);
        if mal_btn != 0 {
            let vis = (galaxy::planet_available(cx.runner, PLANET_MALACHOR_V) & 1 != 0)
                || (active && self.malachor_unlocked);
            crate::gui_dialog::flag(w, mal_btn, control::VISIBLE, vis)?;
        }

        // If toggled OFF while focused on a Force-Sight-only Malachor V, cleanly switch back to a
        // vanilla available planet so the player never stays highlighted on a hidden node.
        let prev = self.effective_selected(cx.runner);
        if !active && self.selected_override.is_some() {
            self.set_active(w, prev, false)?;
            self.selected_override = None;
            let cur_sel = galaxy::selected_planet(cx.runner);
            if cur_sel == -1 || galaxy::planet_available(cx.runner, cur_sel) == 0 {
                if self.here >= 0 && galaxy::planet_available(cx.runner, self.here) != 0 {
                    galaxy::select_planet(cx.runner, self.here);
                } else {
                    for i in 0..16 {
                        if galaxy::planet_available(cx.runner, i) != 0 {
                            galaxy::select_planet(cx.runner, i);
                            break;
                        }
                    }
                }
            }
        }

        let selected = self.effective_selected(cx.runner);
        self.set_active(w, selected, true)?;
        let overlay = self.build_echo_overlay(w, selected);
        crate::gui_scene::set_galaxy_echo(w, overlay);
        self.shown = -1;
        self.display(w, cx, selected)?;
        cx.log.push(format!(
            "galaxy: Force Sight mode {}",
            if active { "ON" } else { "OFF" }
        ));
        Ok(true)
    }

    fn effective_selected(&self, runner: &mut tsl_sim::script::Runner) -> i32 {
        self.selected_override.unwrap_or_else(|| galaxy::selected_planet(runner))
    }

    fn is_available(&self, runner: &mut tsl_sim::script::Runner, planet: i32) -> bool {
        galaxy::planet_available(runner, planet) != 0
            || (self.force_sight_on() && self.malachor_unlocked && planet == PLANET_MALACHOR_V)
    }

    fn select_planet(&mut self, runner: &mut tsl_sim::script::Runner, planet: i32) {
        if self.force_sight_on()
            && self.malachor_unlocked
            && planet == PLANET_MALACHOR_V
            && galaxy::planet_available(runner, planet) == 0
        {
            self.selected_override = Some(planet);
        } else {
            self.selected_override = None;
            galaxy::select_planet(runner, planet);
        }
    }

    fn is_malachor_echo_target(&self, runner: &mut tsl_sim::script::Runner, planet: i32) -> bool {
        if !self.force_sight_on() || !self.malachor_unlocked || planet != PLANET_MALACHOR_V {
            return false;
        }
        let vanilla_travelable = galaxy::planet_available(runner, planet) != 0 && galaxy::planet_selectable(runner, planet) != 0;
        let resolved = self.echo_state.as_ref().is_some_and(|s| s.malachor_state != 0);
        // Before endgame unlocks Malachor V (or before the Force Echo is resolved), Accept opens the Force Echo event.
        !vanilla_travelable || !resolved
    }

    fn build_echo_overlay(&self, w: &mut MemWorld<ResHost>, selected: i32) -> Option<EchoMapOverlay> {
        let has_resonance = !self.classic_vanilla_only && self.resonance_state.has_any_nodes();
        if !self.force_sight_owned && !has_resonance {
            return None;
        }
        let state = self.echo_state.clone().unwrap_or_else(|| GalaxyEchoState {
            origin_planet: PLANET_MALACHOR_V,
            origin_year_bby: 3960,
            origin_magnitude: 0.0,
            malachor_state: 0,
            malachor_polarity: tsl_sim::disturbances::EchoPolarity::DissonantVoid,
            peragus_state: 0,
            disturbances_resolved: 0,
            completed_worlds: 0,
            origins: Vec::new(),
            planets: Vec::new(),
        });
        let display_label = self.p.get("3D_PlanetDisplay")?;
        let disp = w.rext(display_label + control::EXTENT).ok()?;
        if disp.width <= 0 || disp.height <= 0 {
            return None;
        }
        let mut nodes = Vec::new();
        for echo in &state.planets {
            let btn = self.button(echo.planet);
            let (u, v) = if btn != 0
                && let Ok(be) = w.rext(btn + control::EXTENT)
            {
                let cx = be.left as f32 + be.width as f32 * 0.5;
                let cy = be.top as f32 + be.height as f32 * 0.5;
                (
                    ((cx - disp.left as f32) / disp.width as f32).clamp(0.02, 0.98),
                    ((cy - disp.top as f32) / disp.height as f32).clamp(0.02, 0.98),
                )
            } else if echo.planet == PLANET_MALACHOR_V {
                (0.2707, 0.2710)
            } else {
                continue;
            };
            nodes.push(EchoNode {
                planet: echo.planet,
                u,
                v,
                intensity: echo.intensity,
                polarity: echo.polarity,
                interactive: echo.interactive_echo,
                flashpoint: echo.flashpoint,
                interference_sources: echo.interference_sources,
            });
        }
        // Populate retail planet button anchors even in pre-Force-Sight Dormant mode so Dormant rings
        // lock pixel-exactly onto each world inside `3D_PlanetDisplay`.
        if nodes.is_empty() && has_resonance {
            for (planet_idx, row) in self.rows.iter().enumerate() {
                if row.button == 0 {
                    continue;
                }
                if let Ok(be) = w.rext(row.button + control::EXTENT) {
                    let cx = be.left as f32 + be.width as f32 * 0.5;
                    let cy = be.top as f32 + be.height as f32 * 0.5;
                    nodes.push(EchoNode {
                        planet: planet_idx as i32,
                        u: ((cx - disp.left as f32) / disp.width as f32).clamp(0.02, 0.98),
                        v: ((cy - disp.top as f32) / disp.height as f32).clamp(0.02, 0.98),
                        intensity: 0.0,
                        polarity: tsl_sim::disturbances::EchoPolarity::DissonantVoid,
                        interactive: false,
                        flashpoint: false,
                        interference_sources: 0,
                    });
                }
            }
        }
        Some(EchoMapOverlay {
            label: display_label,
            active: self.force_sight_owned && self.force_sight_active,
            force_sight_owned: self.force_sight_owned,
            state,
            selected_planet: selected,
            nodes,
            resonance: self.resonance_state.clone(),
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

    #[cfg(test)]
    #[allow(dead_code)]
    pub fn umbilical_installed(&self) -> bool {
        self.umbilical_installed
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

    /// True once G0-T0's Galactic Economy telemetry strip is unlocked for this save.
    #[allow(dead_code)]
    pub fn econ_unlocked(&self) -> bool {
        self.econ_unlocked
    }

    /// Selects a discovered Space Combat sidequest contract directly on the Galaxy Map.
    pub fn select_mission(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, mission: StarfighterMission) -> Res<()> {
        if !self.discovered.contains(&mission) {
            return Ok(());
        }
        let selected_planet = self.effective_selected(cx.runner);
        if selected_planet != -1 {
            self.set_active(w, selected_planet, false)?;
        }
        self.selected_override = None;
        self.selected_mission = Some(mission);
        self.shown = -1;
        self.econ = phase_d::galactic_economy(cx.runner);
        self.econ_unlocked = !self.classic_vanilla_only && phase_d::is_galactic_economy_unlocked(cx.runner);
        self.umbilical_installed = tsl_render::space_quests::has_umbilical_installed(cx.runner);
        let cleared = (self.econ.cleared_mask & mission.bit()) != 0;
        let spec = tsl_render::space_quests::mission_quest_spec(mission);
        let title = if cleared {
            format!("[CLEARED CONTRACT] {}", mission.short_map_label())
        } else {
            format!("[SPACE CONTRACT] {}", mission.short_map_label())
        };
        let desc = format_space_contract_desc_with_econ(
            spec,
            self.umbilical_installed,
            &self.econ,
            tsl_render::space_quests::mission_ending_code(cx.runner, mission),
            self.econ_unlocked,
        );
        gui_menu::set_color(w, &self.p, "LBL_PLANETNAME", self.default_name_color)?;
        gui_menu::set_text(w, &self.p, "BTN_ACCEPT", &self.default_accept_text)?;
        gui_menu::set_text(w, &self.p, "LBL_PLANETNAME", title.as_bytes())?;
        gui_menu::set_text(w, &self.p, "LBL_DESC", desc.as_bytes())?;
        if self.force_sight_owned || (!self.classic_vanilla_only && self.resonance_state.has_any_nodes()) {
            let overlay = self.build_echo_overlay(w, -1);
            crate::gui_scene::set_galaxy_echo(w, overlay);
        }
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
        cx.log.push(format!(
            "galaxy: space contract {:?}: {} (origin: {} {}, umbilical: {})",
            mission,
            mission.display_name(),
            spec.questgiver_name,
            spec.module_code,
            if self.umbilical_installed { "ARMED" } else { "UNINSTALLED" }
        ));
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
        if self.force_sight_on() {
            let base_name = String::from_utf8_lossy(&name).into_owned();
            let base_desc = String::from_utf8_lossy(&description).into_owned();
            let mal_state = self.echo_state.as_ref().map_or(0, |s| s.malachor_state);
            if let Some(echo) = self.echo_state.as_ref().and_then(|s| s.planet(planet)).cloned() {
                let name_line = if planet == PLANET_MALACHOR_V {
                    match mal_state {
                        MAL_STATE_MERCY_LIGHT => format!("{base_name} [HARMONIZED {:.1}]", echo.intensity),
                        MAL_STATE_DOMINION_DARK => format!("{base_name} [DEEPENED WOUND {:.1}]", echo.intensity),
                        MAL_STATE_UNDIVIDED_WITNESS => format!("{base_name} [UNDIVIDED {:.1}]", echo.intensity),
                        _ => format!("{base_name} [FLASHPOINT - RIFT-ZERO {:.1}]", echo.intensity),
                    }
                } else if echo.story_completed {
                    format!("{base_name} [STORY ECHO {:.1}]", echo.intensity)
                } else if echo.flashpoint {
                    format!("{base_name} [FLASHPOINT {:.1}]", echo.intensity)
                } else {
                    format!("{base_name} [ECHO {:.1}]", echo.intensity)
                };
                name = name_line.into_bytes();

                let desc_line = if planet == PLANET_MALACHOR_V {
                    match mal_state {
                        MAL_STATE_MERCY_LIGHT => format!(
                            "FORCE SIGHT: Harmonized (Mag {:.1}, Origin 10.0)\nThe Mass Shadow's agony has quieted across\nthe Outer Rim. Select REPLAY FORCE ECHO to\nreturn to the command ship memory.",
                            echo.intensity
                        ),
                        MAL_STATE_DOMINION_DARK => format!(
                            "FORCE SIGHT: Deepened Wound (Mag {:.1}, Origin 11.5)\nDark-Side resonance surges across intersecting\necho waves. Select REPLAY FORCE ECHO to\nreturn to the command ship memory.",
                            echo.intensity
                        ),
                        MAL_STATE_UNDIVIDED_WITNESS => format!(
                            "FORCE SIGHT: Undivided Witness (Mag {:.1})\nYou faced Malachor without surrendering to\nmercy or triumph. Select REPLAY FORCE ECHO\nto return to the command ship memory.",
                            echo.intensity
                        ),
                        _ => {
                            let other_origins: Vec<&str> = self
                                .echo_state
                                .as_ref()
                                .map(|s| {
                                    s.origins
                                        .iter()
                                        .filter(|o| o.planet != PLANET_MALACHOR_V)
                                        .map(|o| o.label)
                                        .collect()
                                })
                                .unwrap_or_default();
                            if other_origins.is_empty() {
                                format!(
                                    "FORCE SIGHT: Rift-Zero Flashpoint (Mag {:.1})\nEpicenter of the Mass Shadow wake, radiating\noutward across the Outer Rim.\nSelect ENTER FORCE ECHO to relive the battle.",
                                    echo.intensity
                                )
                            } else {
                                format!(
                                    "FORCE SIGHT: Rift-Zero Flashpoint (Mag {:.1})\nEpicenter of the Mass Shadow wake, resonating\nwith {}.\nSelect ENTER FORCE ECHO to relive the battle.",
                                    echo.intensity,
                                    other_origins.join(", ")
                                )
                            }
                        }
                    }
                } else if echo.story_completed {
                    let prefix = format!(
                        "{} (Mag {:.1})\n{}",
                        echo.status_tag, echo.intensity, echo.echo_summary
                    );
                    if base_desc.trim().is_empty() {
                        prefix
                    } else {
                        format!("{prefix}\n\n{}", base_desc.trim_end())
                    }
                } else if echo.flashpoint {
                    let prefix = format!(
                        "DISTURBANCE FLASHPOINT ({} Echoes Intersecting, Mag {:.1})\n{}",
                        echo.interference_sources, echo.intensity, echo.echo_summary
                    );
                    if base_desc.trim().is_empty() {
                        prefix
                    } else {
                        format!("{prefix}\n\n{}", base_desc.trim_end())
                    }
                } else if base_desc.trim().is_empty() {
                    format!("Force Echo (Mag {:.1}): {}", echo.intensity, echo.echo_summary)
                } else {
                    format!("{}\nForce Echo (Mag {:.1}): {}", base_desc.trim_end(), echo.intensity, echo.echo_summary)
                };
                description = desc_line.into_bytes();

                let rgb = polarity_rgb(echo.polarity);
                let bright = [
                    (rgb[0] * 0.72 + 0.28).min(1.0),
                    (rgb[1] * 0.72 + 0.28).min(1.0),
                    (rgb[2] * 0.72 + 0.28).min(1.0),
                ];
                gui_menu::set_color(w, &self.p, "LBL_PLANETNAME", bright)?;
            } else {
                gui_menu::set_color(w, &self.p, "LBL_PLANETNAME", self.default_name_color)?;
            }
            if self.is_malachor_echo_target(cx.runner, planet) {
                let btn = if mal_state == 0 { b"ENTER FORCE ECHO".as_slice() } else { b"REPLAY FORCE ECHO".as_slice() };
                gui_menu::set_text(w, &self.p, "BTN_ACCEPT", btn)?;
            } else {
                gui_menu::set_text(w, &self.p, "BTN_ACCEPT", &self.default_accept_text)?;
            }
            let overlay = self.build_echo_overlay(w, planet);
            crate::gui_scene::set_galaxy_echo(w, overlay);
        } else {
            gui_menu::set_color(w, &self.p, "LBL_PLANETNAME", self.default_name_color)?;
            gui_menu::set_text(w, &self.p, "BTN_ACCEPT", &self.default_accept_text)?;
            if self.force_sight_owned || (!self.classic_vanilla_only && self.resonance_state.has_any_nodes()) {
                let overlay = self.build_echo_overlay(w, planet);
                crate::gui_scene::set_galaxy_echo(w, overlay);
            }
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
        // 0..15 planet cycling (including Force Sight's unlocked Malachor V Echo node).
        if self.discovered.is_empty() {
            let selected = self.effective_selected(cx.runner);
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
                if self.is_available(cx.runner, c) {
                    self.select_planet(cx.runner, c);
                    break;
                }
            }
            let now = self.effective_selected(cx.runner);
            self.set_active(w, now, true)?;
            return self.display(w, cx, now);
        }

        // Unified cycle: available retail planets (plus Force Sight Malachor V) followed by discovered Space Contracts!
        let avail_planets: Vec<i32> = (0..16)
            .filter(|&i| self.is_available(cx.runner, i))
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
            let sel = self.effective_selected(cx.runner);
            avail_planets.iter().position(|&p| p == sel).unwrap_or(0)
        };
        let next_idx = (cur_idx as i32 + step).rem_euclid(total as i32) as usize;
        if next_idx < avail_planets.len() {
            let old = self.effective_selected(cx.runner);
            if old != -1 {
                self.set_active(w, old, false)?;
            }
            let p = avail_planets[next_idx];
            self.select_planet(cx.runner, p);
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
        if let Some(mission) = self.selected_mission.filter(|m| self.discovered.contains(m)) {
            crate::gui_scene::set_galaxy_echo(w, None);
            let umbilical = tsl_render::space_quests::has_umbilical_installed(cx.runner);
            let force_sight = disturbances::has_force_sight(cx.runner);
            tsl_render::space_quests::set_arcade_rpg_context(umbilical, force_sight);
            let spec = tsl_render::space_quests::mission_quest_spec(mission);
            let available_npcs = cx
                .runner
                .server
                .party
                .table
                .as_ref()
                .map_or(0, |t| t.npcs.iter().filter(|a| a.available).count());
            if !self.classic_vanilla_only && spec.supports_boarding && umbilical && available_npcs >= 2 {
                let exit_script = format!(
                    "{}{}",
                    crate::gui_party::SPACE_BOARDING_PARTY_PREFIX,
                    crate::gui_party::space_mission_cli_slug(mission)
                );
                cx.runner
                    .server
                    .client_party_selections
                    .push(tsl_sim::galaxy::PartySelectionOpen {
                        exit_script,
                        forced: [-1, -1],
                        can_cancel: true,
                    });
                cx.log.push(format!(
                    "galaxy: opening vanilla Party Selection (partyselect_p) for boarding sortie {:?} ({})",
                    mission,
                    mission.display_name()
                ));
                return Ok(Act::Close);
            }
            if !self.classic_vanilla_only {
                let active_pair = crate::gui_party::selected_boarding_pair_from_runner(cx.runner);
                tsl_render::space_quests::set_arcade_preselected_party(active_pair);
            }
            phase_d::launch_space_mission_from_galaxy(cx.runner, mission);
            cx.log.push(format!("galaxy: launching space sidequest {:?} ({})", mission, mission.display_name()));
            return Ok(Act::Close);
        }
        let selected = self.effective_selected(cx.runner);
        if self.is_malachor_echo_target(cx.runner, selected) {
            self.malachor_echo_requested = true;
            crate::gui_scene::set_galaxy_echo(w, None);
            cx.log.push("galaxy: entering Malachor V Force Echo event (Bink32 flashback + bridge cutscene)".into());
            return Ok(Act::Close);
        }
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
    /// 1. Top **Galactic Economy & G0-T0 Republic Stabilization Telemetry Strip** (only once G0-T0 / economy is unlocked)
    /// 2. Interactive faction-coded **Discovered Space Contract Sector Beacons** over the starfield
    /// 3. Compact bottom **Navigation & Space Contract Hint Bar** (only once economy or at least one contract is unlocked)
    pub fn overlay_draws(&self, w: &mut MemWorld<ResHost>) -> Vec<Draw> {
        if self.classic_vanilla_only || (!self.econ_unlocked && self.discovered.is_empty()) {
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

        let bar_x = sx - 2;
        let bar_w = sw + 4;

        // 1) TOP GALACTIC ECONOMY, G0-T0 REPUBLIC STABILIZATION & UMBILICAL TELEMETRY STRIP
        // Strictly hidden until G0-T0 is recruited / introduces the Galactic Economy so early
        // post-Peragus & Telos saves remain 100% spoiler-free vanilla Galaxy Maps!
        if self.econ_unlocked {
            let bar_h = 84;
            let bar_y = (sy - bar_h - 4).max(4);
            let dom = self.econ.dominant_faction();
            let dom_rgb = dom.rgb();
            let cyan = [0.18, 0.78, 0.86];
            push_rect(&mut out, bar_x, bar_y, bar_w, bar_h, [0.02, 0.05, 0.09], 0.90);
            push_border(&mut out, bar_x, bar_y, bar_w, bar_h, 1, cyan, 0.84);
            // Glowing accent strip along top edge in dominant faction color.
            push_rect(&mut out, bar_x + 1, bar_y + 1, bar_w - 2, 2, dom_rgb, 0.88);

            let hdr_left = format!("GALACTIC ECONOMY // DOMINANT: {}", dom.short_label());
            push_label(w, &mut out, bar_x + 10, bar_y + 5, bar_w - 220, 20, &hdr_left, ui_font, scale_hdr, dom_rgb, 1.0, 9);

            let contracts_txt = format!("CONTRACTS: {}/9", self.discovered.len());
            let contracts_rgb = if self.discovered.is_empty() { [0.62, 0.72, 0.78] } else { [0.98, 0.84, 0.34] };
            push_label(w, &mut out, bar_x + bar_w - 210, bar_y + 5, 200, 20, &contracts_txt, ui_font, scale_hdr, contracts_rgb, 1.0, 12);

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
            push_label(w, &mut out, bar_x + 10, bar_y + 24, stab_lbl_w, 18, "REP STABILITY:", ui_font, scale_row, [0.80, 0.92, 0.96], 1.0, 9);
            let meter_x = bar_x + 10 + (152.0 * scale_row).round() as i32;
            let meter_y = bar_y + 26;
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
            push_label(w, &mut out, stab_x, bar_y + 24, stab_box_w, 18, &stab_val, ui_font, scale_row, stab_rgb, 1.0, 9);

            let scores = format!(
                "REP {} | EXC {} | HUT {} | MND {}",
                self.econ.republic, self.econ.exchange, self.econ.hutt, self.econ.mandalorian
            );
            let scores_scale = if compact_row { (scale_row * 0.88).max(0.52) } else { scale_row };
            let scores_left = (stab_x + stab_box_w + 4).max(bar_x + bar_w - 310);
            let scores_w = (bar_x + bar_w - 8 - scores_left).max(120);
            push_label(w, &mut out, scores_left, bar_y + 24, scores_w, 18, &scores, ui_font, scores_scale, [0.78, 0.90, 0.94], 0.96, 12);

            // Row 3: Active Galactic Economic Perk (G0-T0 telemetry).
            let perk = format!("G0-T0: {}", self.econ.active_perk_summary());
            let perk_rgb = if self.econ.republic_discount_active() {
                [0.34, 0.98, 0.68]
            } else {
                [0.66, 0.88, 0.96]
            };
            push_label(w, &mut out, bar_x + 10, bar_y + 43, bar_w - 20, 18, &perk, ui_font, scale_row, perk_rgb, 0.98, 9);

            // Row 4: Flexible Boarding Umbilical Readiness Badge (`PR_SPC_UMBILICAL`).
            let (umb_text, umb_rgb) = tsl_render::space_quests::umbilical_badge(self.umbilical_installed);
            let badge_y = bar_y + 62;
            push_rect(&mut out, bar_x + 8, badge_y, bar_w - 16, 17, [0.04, 0.07, 0.12], 0.92);
            push_border(&mut out, bar_x + 8, badge_y, bar_w - 16, 17, 1, umb_rgb, 0.78);
            push_rect(&mut out, bar_x + 12, badge_y + 5, 6, 7, umb_rgb, 0.98);
            let umb_scale = if compact_row { (scale_row * 0.88).max(0.52) } else { scale_row };
            push_label(w, &mut out, bar_x + 22, badge_y + 2, bar_w - 34, 16, umb_text, ui_font, umb_scale, umb_rgb, 1.0, 9);
        }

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
            // Boarding-capable contract indicator pip when Flexible Boarding Umbilical is armed.
            if tsl_render::space_quests::mission_quest_spec(m).supports_boarding && self.umbilical_installed {
                push_rect(&mut out, bx + r - 3, by - r - 2, 5, 5, [0.68, 0.44, 1.00], 0.98);
            }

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
        self.malachor_echo_requested = false;
        self.force_sight_owned = tsl_sim::resonance_cascades::has_active_force_sight(cx.runner);
        self.malachor_unlocked = self.force_sight_owned && disturbances::has_malachor_echo_unlocked(cx.runner);
        self.resonance_state = if self.classic_vanilla_only {
            ResonanceOverlayState::default()
        } else {
            ResonanceOverlayState::from_runner(cx.runner)
        };
        let requested = self.requested_planet.take();
        if self.force_sight_owned && requested == Some(PLANET_MALACHOR_V) && self.malachor_unlocked {
            self.force_sight_active = true;
        }
        if self.force_sight_owned {
            disturbances::register_malachor_dialogue(cx.runner);
            self.echo_state = Some(disturbances::galaxy_echo_state(cx.runner));
        } else {
            self.echo_state = None;
            if self.classic_vanilla_only || !self.resonance_state.has_any_nodes() {
                crate::gui_scene::set_galaxy_echo(w, None);
            }
        }
        self.selected_override = None;

        // Refresh discovered planetary Space Contracts, Umbilical status, and Galactic Economy telemetry.
        self.econ = phase_d::galactic_economy(cx.runner);
        self.econ_unlocked = !self.classic_vanilla_only && phase_d::is_galactic_economy_unlocked(cx.runner);
        self.umbilical_installed = tsl_render::space_quests::has_umbilical_installed(cx.runner);
        self.discovered = if self.classic_vanilla_only {
            Vec::new()
        } else {
            phase_d::discovered_missions(cx.runner)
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
        let vanilla_selected = galaxy::selected_planet(cx.runner);
        self.here = vanilla_selected;
        self.shown = -1;
        if self.force_sight_on()
            && self.malachor_unlocked
            && requested == Some(PLANET_MALACHOR_V)
            && galaxy::planet_available(cx.runner, PLANET_MALACHOR_V) == 0
        {
            self.selected_override = Some(PLANET_MALACHOR_V);
        }
        let mut selected = self.effective_selected(cx.runner);
        if selected == -1 {
            for i in 0..16 {
                if galaxy::planet_available(cx.runner, i) != 0 && galaxy::planet_selectable(cx.runner, i) != 0 {
                    galaxy::select_planet(cx.runner, i);
                    break;
                }
            }
            selected = self.effective_selected(cx.runner);
            if selected == -1 && self.force_sight_on() && self.malachor_unlocked {
                self.selected_override = Some(PLANET_MALACHOR_V);
                selected = PLANET_MALACHOR_V;
            }
        }
        self.set_active(w, selected, true)?;
        // Install Echo overlay BEFORE show_model registers 3D_PlanetDisplay so frame 0 renders with Force Sight / Dormant rings.
        if self.force_sight_owned || (!self.classic_vanilla_only && self.resonance_state.has_any_nodes()) {
            let overlay = self.build_echo_overlay(w, selected);
            crate::gui_scene::set_galaxy_echo(w, overlay);
        }
        self.display(w, cx, selected)?;
        for i in 0..16 {
            let b = self.button(i);
            if b != 0 {
                let vis = (galaxy::planet_available(cx.runner, i) & 1 != 0)
                    || (self.force_sight_on() && self.malachor_unlocked && i == PLANET_MALACHOR_V);
                crate::gui_dialog::flag(w, b, control::VISIBLE, vis)?;
            }
        }
        // The star field behind the buttons: AddModel("galaxy"), PlayAnimation("default", 1.0, 0
        // 0) and the camera on its camerahook, drawn every frame.
        if !cx.tables.views_off {
            crate::gui_scene::show_model(w, &self.p, "3D_PlanetDisplay", GALAXY_MODEL, Some(&crate::gui_scene::Play::Loop("default".into())))?;
        }
        let mut listed = Vec::new();
        for i in 0..16 {
            if self.is_available(cx.runner, i) {
                let suffix = if self.is_malachor_echo_target(cx.runner, i) {
                    " (Force Echo)"
                } else if galaxy::planet_selectable(cx.runner, i) != 0 {
                    ""
                } else {
                    " (locked)"
                };
                listed.push(format!("{i} {}{suffix}", self.rows[i as usize].guitag.trim_start_matches("LBL_Planet_")));
            }
        }
        if self.force_sight_on() {
            cx.log.push(format!(
                "galaxy: FORCE SIGHT ECHO MAP active; at planet {}, selected {}; available: {}; space contracts: {}/9 (Republic Stability {}%, umbilical: {})",
                self.here,
                selected,
                listed.join(", "),
                self.discovered.len(),
                self.econ.republic_stability,
                if self.umbilical_installed { "ARMED" } else { "UNINSTALLED" }
            ));
        } else {
            cx.log.push(format!(
                "galaxy: at planet {}, selected {}; available: {}; space contracts: {}/9 (Republic Stability {}%, umbilical: {})",
                self.here,
                selected,
                listed.join(", "),
                self.discovered.len(),
                self.econ.republic_stability,
                if self.umbilical_installed { "ARMED" } else { "UNINSTALLED" }
            ));
        }
        Ok(())
    }

    /// Draw: the selected planet's button active again (the two scene views are drawn
    /// with the panel: gui_scene.rs `frame`).
    fn update(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        self.econ = phase_d::galactic_economy(cx.runner);
        self.econ_unlocked = !self.classic_vanilla_only && phase_d::is_galactic_economy_unlocked(cx.runner);
        self.umbilical_installed = tsl_render::space_quests::has_umbilical_installed(cx.runner);
        self.discovered = if self.classic_vanilla_only {
            Vec::new()
        } else {
            phase_d::discovered_missions(cx.runner)
        };
        if let Some(m) = self.selected_mission
            && !self.discovered.contains(&m)
        {
            self.selected_mission = None;
        }
        if let Some(m) = self.hovered_mission
            && !self.discovered.contains(&m)
        {
            self.hovered_mission = None;
        }
        if self.selected_mission.is_none() {
            let selected = self.effective_selected(cx.runner);
            self.set_active(w, selected, true)?;
        }
        Ok(())
    }

    /// HandleInputEvent.
    fn input(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, event: u32) -> Res<Act> {
        match event {
            EV_FORCE_SIGHT_TOGGLE => {
                self.toggle_force_sight(w, cx)?;
                Ok(Act::Done)
            }
            0x27 | 0x2d => {
                play(w, 0);
                self.accept(w, cx)
            }
            0x28 | 0x2e | 0xdf => {
                play(w, 0);
                crate::gui_scene::set_galaxy_echo(w, None);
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
                    let selected = self.effective_selected(cx.runner);
                    let switching_from_mission = self.selected_mission.is_some();
                    if switching_from_mission || selected == -1 || selected != planet {
                        if selected != -1 && selected != planet {
                            self.set_active(w, selected, false)?;
                        }
                        self.select_planet(cx.runner, planet);
                        let now = self.effective_selected(cx.runner);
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

/// Formats the full Galaxy Map `LBL_DESC` tactical briefing for a Space Contract, combining exact
/// questgiver/planet origin, unique space objective, Flexible Boarding Umbilical readiness, and
/// live G0-T0 Republic Stabilization / Galactic Economy superiority telemetry (pure 7-bit ASCII).
pub fn format_space_contract_desc(
    spec: &tsl_render::space_quests::MissionQuestSpec,
    umbilical_installed: bool,
    econ: &GalacticEconomy,
    ending_code: u8,
) -> String {
    format_space_contract_desc_with_econ(spec, umbilical_installed, econ, ending_code, true)
}

/// Formats `LBL_DESC` for a discovered Space Contract, withholding G0-T0 Galactic Economy telemetry
/// until G0-T0 has actually been recruited / introduced (`econ_unlocked == true`).
pub fn format_space_contract_desc_with_econ(
    spec: &tsl_render::space_quests::MissionQuestSpec,
    umbilical_installed: bool,
    econ: &GalacticEconomy,
    ending_code: u8,
    econ_unlocked: bool,
) -> String {
    let ending_tag = match ending_code {
        1 => " [RESOLVED: LIGHT]",
        2 => " [RESOLVED: NEUTRAL/UNDIVIDED]",
        3 => " [RESOLVED: DARK]",
        4 => " [RESOLVED: LAWGIVER]",
        _ => "",
    };
    let tooltip = spec.full_galaxy_tooltip(umbilical_installed, econ);
    if econ_unlocked {
        format!(
            "{tooltip}\n\n[G0-T0 TELEMETRY] Dominant: {} | {} | Ending: {}{} | Press TRAVEL to deploy Ebon Hawk.",
            econ.dominant_faction().short_label(),
            econ.active_perk_summary(),
            spec.ending_scene_title,
            ending_tag,
        )
    } else {
        format!(
            "{tooltip}\n\n[EBON HAWK SORTIE] Ending: {}{} | Press TRAVEL to deploy Ebon Hawk.",
            spec.ending_scene_title,
            ending_tag,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn galaxy_space_contracts_cover_all_nine_missions_with_origin_objective_umbilical_and_g0t0() {
        let econ = GalacticEconomy {
            republic_stability: 72,
            republic: 68,
            exchange: 24,
            hutt: 20,
            mandalorian: 42,
            discovered_mask: 0x01ff,
            cleared_mask: 0x0002,
            goto_tier: 1,
        };
        assert_eq!(StarfighterMission::ALL.len(), 9);
        for &m in &StarfighterMission::ALL {
            let spec = tsl_render::space_quests::mission_quest_spec(m);
            let armed = format_space_contract_desc(spec, true, &econ, 0);
            let unarmed = format_space_contract_desc(spec, false, &econ, 4);
            assert!(armed.is_ascii() && unarmed.is_ascii(), "{:?} desc must stay ASCII", m);
            assert!(armed.contains("ORIGIN:") && armed.contains(spec.module_code), "{armed}");
            assert!(armed.contains("OBJECTIVE:") && armed.contains(spec.unique_objective_title), "{armed}");
            assert!(armed.contains("[G0-T0 TELEMETRY]"), "{armed}");
            assert!(armed.contains("REPUBLIC"), "{armed}");
            assert!(unarmed.contains("[RESOLVED: LAWGIVER]"), "{unarmed}");
            if spec.supports_boarding {
                assert!(armed.contains("UMBILICAL: ARMED - COCKPIT BREACH READY"), "{armed}");
                assert!(unarmed.contains("UMBILICAL: UNINSTALLED"), "{unarmed}");
            }
        }
        let (armed_lbl, armed_col) = tsl_render::space_quests::umbilical_badge(true);
        let (unarmed_lbl, unarmed_col) = tsl_render::space_quests::umbilical_badge(false);
        assert!(armed_lbl.contains("ARMED"));
        assert!(unarmed_lbl.contains("UNINSTALLED"));
        assert_ne!(armed_col, unarmed_col);
    }
}
