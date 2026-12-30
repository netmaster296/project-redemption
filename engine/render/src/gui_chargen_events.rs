use super::*;

use tsl_render::chargen_events::{self as ev, Effect, On, fun};


/// The game event a key stands for on the standalone screens (keymap.2da's GUI events as the manager hands them over).
pub fn key_event(key: winit::keyboard::KeyCode) -> Option<u32> {
    use winit::keyboard::KeyCode::*;
    Some(match key {
        Enter | NumpadEnter => 0x27,
        Backspace | Escape => 0x28,
        ArrowLeft => 0x2f,
        ArrowRight => 0x30,
        ArrowUp => 0x31,
        ArrowDown => 0x32,
        Tab => 0x2a,
        _ => return None,
    })
}

/// Visual top-to-bottom order of `ABILITY_ROWS` (`[STR, DEX, CON, WIS, INT, CHA]`) as laid out in
/// retail `abchrgen_p.gui`, where `INT` (`TOP = 297`) sits visually ABOVE `WIS` (`TOP = 338`).
const ABILITY_VISUAL_ORDER: [usize; 6] = [0, 1, 2, 4, 3, 5];

fn step_ability_row(current: usize, down: bool) -> usize {
    let pos = ABILITY_VISUAL_ORDER.iter().position(|&r| r == current).unwrap_or(0) as i32;
    let next = (pos + if down { 1 } else { -1 }).rem_euclid(ABILITY_VISUAL_ORDER.len() as i32) as usize;
    ABILITY_VISUAL_ORDER[next]
}

impl Chargen {
    /// The screens whose virtual method is standalone: the new game's class selection, the step panels, the portrait, the
    /// attributes and the skills (not the level up's own copies of those two), the level up's two panels, and the two
    /// chart screens (the feats screen, CSWGuiFeatsCharGen, in both; the level up's powers screen: flow_screens.rs).
    pub fn uses_panel_flow(&self, front: Kind) -> bool {
        match front {
            Kind::ClassSel | Kind::QuickOrCustom | Kind::Quick | Kind::Custom | Kind::Portrait | Kind::LevelUpMain | Kind::LevelUpPanel => true,
            Kind::Feats | Kind::Powers => true,
            Kind::Abilities | Kind::Skills => self.levelup.is_none(),
            _ => false,
        }
    }

    /// An input event on the front screen: its handler's list applied. False when the front screen's handler is not one of
    /// the standalone ones (the caller keeps the key's older path).
    pub fn event(&mut self, w: &mut MemWorld<ResHost>, event: u32, value: u32) -> Res<bool> {
        let Some(front) = self.front() else { return Ok(false) };
        if front == Kind::SkillInfo {
            if value != 0 && matches!(event, 0x27 | 0x2d) && crate::gui_skillinfo::SkillInfo::closes(0x27) {
                self.skill_info_done(w)?;
            }
            return Ok(true);
        }
        if front == Kind::Message {
            if value != 0 {
                match event {
                    0x27 | 0x2d => self.message_key(w, winit::keyboard::KeyCode::Enter)?,
                    0x28 | 0x2e => self.message_key(w, winit::keyboard::KeyCode::Escape)?,
                    _ => {}
                }
            }
            return Ok(true);
        }
        // Level-up's Attributes & Skills screens accept full controller/keyboard events directly!
        if self.levelup.is_some() && matches!(front, Kind::Abilities | Kind::Skills) {
            if value != 0 {
                match (front, event) {
                    (Kind::Abilities, 0x27 | 0x2d) => self.press(w, Kind::Abilities, "BTN_ACCEPT")?,
                    (Kind::Abilities, 0x28 | 0x2e) => self.press(w, Kind::Abilities, "BTN_BACK")?,
                    (Kind::Abilities, 0x29 | 0x2a) => self.press(w, Kind::Abilities, "BTN_RECOMMENDED")?,
                    (Kind::Abilities, 0x2f | 0x30) => {
                        let up = event == 0x30;
                        let row = self.ability_row;
                        if let Some(p) = self.lu_mut().point_buy.as_mut() {
                            if up { p.raise(row); } else { p.lower(row); }
                        }
                        self.lu_show_abilities(w)?;
                    }
                    (Kind::Abilities, 0x31 | 0x32) => {
                        self.ability_row = step_ability_row(self.ability_row, event == 0x32);
                        self.lu_show_abilities(w)?;
                    }
                    (Kind::Skills, 0x27 | 0x2d) => self.press(w, Kind::Skills, "BTN_ACCEPT")?,
                    (Kind::Skills, 0x28 | 0x2e) => self.press(w, Kind::Skills, "BTN_BACK")?,
                    (Kind::Skills, 0x29 | 0x2a) => self.press(w, Kind::Skills, "BTN_RECOMMENDED")?,
                    (Kind::Skills, 0x2f | 0x30) => self.skill_step(w, self.skill_row, event == 0x30)?,
                    (Kind::Skills, 0x31 | 0x32) => {
                        self.skill_row = (self.skill_row as i32 + if event == 0x32 { 1 } else { -1 }).rem_euclid(8) as usize;
                        self.show_skills(w)?;
                    }
                    _ => {}
                }
            }
            return Ok(true);
        }
        if !self.uses_panel_flow(front) {
            return Ok(false);
        }
        if matches!(front, Kind::Feats | Kind::Powers) {
            self.chart_event(w, front, event, value)?;
            return Ok(true);
        }
        let mut step = self.step as i32;
        let effects = match front {
            Kind::ClassSel => ev::class_selection(event, value),
            Kind::Abilities => ev::abilities(event, value, self.point_buy.as_ref().map_or(0, |p| p.points), 0),
            Kind::Skills => ev::skills(event, value),
            Kind::Custom => ev::custom_panel(event, value, &mut step),
            Kind::Quick => ev::quick_panel(event, value, &mut step),
            Kind::QuickOrCustom => ev::quick_or_custom(event, value),
            Kind::Portrait => ev::portrait(event, value),
            Kind::LevelUpMain => ev::levelup_main(event, value),
            _ => ev::levelup_panel(event, value),
        };
        self.apply(w, front, effects)?;
        Ok(true)
    }

    /// The effects of a handler, one after the other.
    pub(super) fn apply(&mut self, w: &mut MemWorld<ResHost>, front: Kind, effects: Vec<Effect>) -> Res<()> {
        for effect in effects {
            match effect {
                Effect::Sound(n) => {
                    let m = w.manager;
                    w.tcall(fun::PLAY_GUI_SOUND, m, &[n])?;
                    w.reset_scratch();
                }
                Effect::Call { function, on, args } => self.call(w, front, function, on, &args)?,
                // The description list's scroll events: the lists of these
                // screens are the description boxes, which the viewer shows whole.
                Effect::Virtual { on: On::Member(_), slot: 0x3c, args } => self.say(format!("event {:#x} to the description list (virtual method of the list): the box shows it whole", args[0])),
                Effect::Virtual { on: On::Member(0x18a8), slot: 0x88, args } => {
                    if let Some(s) = self.screen(Kind::LevelUpPanel) {
                        Edit { w }.enabled(s, "BTN_BACK", args[0] != 0)?;
                    }
                }
                Effect::Virtual { on, slot, args } => self.say(format!("virtual {slot:#x} on {on:?} with {args:?}: not modelled")),
                // The level up's step panel with cancel not allowed: the back button hidden from
                // the framework's enabled state, grey, and the cancel button's visible bit cleared.
                Effect::Flags { at, clear: 2, set: 0, .. } if at == 0x1a78 + 0x48 => {
                    if let Some(s) = self.screen(Kind::LevelUpPanel) {
                        Edit { w }.visible(s, "BTN_CANCEL", false)?;
                    }
                }
                // The portrait screen's fidget timer.
                Effect::Store { at: 0x1ce8, value } => self.portrait_timer = f32::from_bits(value),
                Effect::CleanDirectory(alias) => {
                    self.say(format!("CleanDirectory {alias}: nothing held (the viewer's stashes are the play session's)"));
                    self.cleaned.push(alias.to_string());
                }
                // RemoveFile of the last game's folders (the main menu's tail): nothing held here.
                Effect::CallWith { function: fun::REMOVE_FILE, args, .. } => {
                    if let Some(tsl_render::chargen_events::With::Text(t)) = args.first() {
                        self.say(format!("RemoveFile {}: nothing held", String::from_utf8_lossy(t)));
                    }
                }
                Effect::Flags { .. } | Effect::Store { .. } | Effect::Copy { .. } | Effect::Rand | Effect::CallWith { .. } | Effect::VirtualWith { .. } => {}
            }
        }
        Ok(())
    }

    /// One call of a handler's list on the screen it came from.
    fn call(&mut self, w: &mut MemWorld<ResHost>, front: Kind, function: u32, _on: On, args: &[u32]) -> Res<()> {
        match function {
            fun::PANEL_INPUT => return self.panel_input(w, front, args[0], args[1]),
            fun::CLASS_BACK => self.class_back(w)?,
            fun::ABILITIES_ACCEPT => self.abilities_accept(w)?,
            fun::ABILITIES_BACK => self.abilities_back(w)?,
            fun::ABILITIES_RECOMMENDED => self.abilities_recommended(w)?,
            fun::ABILITIES_MINUS => self.ability_step(w, self.ability_row, false)?,
            fun::ABILITIES_PLUS => self.ability_step(w, self.ability_row, true)?,
            fun::SKILLS_ACCEPT => self.skills_accept(w)?,
            fun::SKILLS_BACK => self.skills_back(w)?,
            fun::SKILLS_RECOMMENDED => self.skills_recommended(w)?,
            fun::SKILLS_MINUS => self.skill_step(w, self.skill_row, false)?,
            fun::SKILLS_PLUS => self.skill_step(w, self.skill_row, true)?,
            // The step list for the step the handler just lowered the counter to.
            fun::CUSTOM_STEPS | fun::QUICK_STEPS => self.show_steps(w, args[0] as usize)?,
            fun::CUSTOM_FIRST_BACK | fun::QUICK_FIRST_BACK => {
                self.clear_stats(w)?;
                self.switch(w, Mode::QuickOrCustom)?;
            }
            // Back to step 1 and step 2.
            fun::CUSTOM_UNDO_ATTRIBUTES => self.clear_stats(w)?,
            fun::CUSTOM_UNDO_LISTS => {
                if let Some(c) = self.character.as_mut() {
                    c.stats.clear_feats();
                }
            }
            fun::CUSTOM_CANCEL | fun::QUICK_CANCEL => self.panel_cancel(w)?,
            fun::QORC_BACK => self.main_back(w)?,
            fun::PORTRAIT_ACCEPT => self.portrait_accept(w)?,
            fun::PORTRAIT_BACK => self.portrait_back(w)?,
            fun::PORTRAIT_PREVIOUS => self.portrait_step(w, -1)?,
            fun::PORTRAIT_NEXT => self.portrait_step(w, 1)?,
            fun::LEVELUP_STEP if args[0] == 1 => self.lu_back(w)?,
            fun::LEVELUP_STEP => self.lu_show_steps(w)?,
            fun::LEVELUP_CLOSE => self.lu_close(w)?,
            fun::PANEL_ADDED => {}
            // The sub panel the main panel adds and the step panel the level up's main panel adds.
            fun::ADD_PANEL if front == Kind::MainCg => self.quick_or_custom(w)?,
            fun::ADD_PANEL => self.lu_panel(w)?,
            fun::LEVELUP_ALLOW_CANCEL => self.cancel_allowed = args[0] != 0,
            fun::QUICK_CHARACTER => {
                let t = &self.tables;
                if let Some(c) = self.character.as_mut() {
                    c.quick(t);
                }
            }
            fun::MAIN_NUMBERS => self.show_stats(w)?,
            // The head of : the step list drawn.
            fun::SET_COLOR => {
                if let Some(s) = self.screen(Kind::LevelUpPanel) {
                    Edit { w }.color(s, "BTN_BACK", tsl_render::gui_colours::GREY)?;
                }
            }
            fun::CLIENT_SOUND => {
                self.say(format!("tutorial {:#x} asked for", args[0]));
                self.tutorials.push(args[0]);
            }
            fun::SET_REPEAT => self.repeats.push((args[0], args[1])),
            // The main menu's constructor tail (the menu the class selection's Back makes again): the sound system's
            // pause request 0.
            fun::PAUSE_REQUEST => {
                crate::ui_audio::with(|a| a.pause_request(args[0] as i32, args[1] != 0));
                self.say(format!("audio pause stack ({}, {}): the pause the last game left is popped", args[0], args[1]));
            }
            fun::HIDE_LOAD_SCREEN => self.say(format!("HideLoadScreen({}, {}, {}): the viewer shows no load screen over its menus", args[0], args[1], args[2])),
            other => self.say(format!("call {other:#x}: not modelled")),
        }
        Ok(())
    }

    /// CSWGuiFeatsCharGen::virtual method and CSWGuiPowersLevelUp::virtual method, flow_screens.rs
    /// `chart_input` over the screen's chart: what it calls, in its order (the sounds, the screen's accept, back
    /// recommended, pick and show, the description list's scroll, the panel's own HandleInputEvent).
    fn chart_event(&mut self, w: &mut MemWorld<ResHost>, front: Kind, event: u32, value: u32) -> Res<()> {
        use tsl_render::flow_screens::{self as screens, fun as f};
        let powers = front == Kind::Powers;
        let (layout, screen) = if powers { (screens::POWERS, screens::POWERS_SCREEN) } else { (screens::FEATS, screens::FEATS_SCREEN) };
        let list = self.screen(front).and_then(|s| s.get(if powers { "LB_POWERS" } else { "LB_FEATS" })).unwrap_or(0);
        let then = if powers {
            let Some(mut p) = self.levelup.as_ref().and_then(|l| l.powers.clone()) else { return Ok(()) };
            let then = {
                let mut h = super::flow::Handlers::new(w, layout.chart, &mut p.flow, list, layout.list);
                screens::chart_input(&mut h, screen, event, value);
                h.then
            };
            if let Some(l) = self.levelup.as_mut() {
                l.powers = Some(p);
            }
            then
        } else {
            let mut h = super::flow::Handlers::new(w, layout.chart, &mut self.feat_flow, list, layout.list);
            screens::chart_input(&mut h, screen, event, value);
            h.then
        };
        for (function, args) in then {
            let a = |i: usize| args.get(i).copied().unwrap_or(0);
            match function {
                f::PLAY_GUI_SOUND => {
                    let m = w.manager;
                    w.tcall(fun::PLAY_GUI_SOUND, m, &[a(0)])?;
                    w.reset_scratch();
                }
                f::FEATS_ACCEPT => self.feats_accept(w)?,
                f::FEATS_BACK => self.feats_back(w)?,
                f::FEATS_RECOMMENDED => self.feats_recommended(w)?,
                f::FEATS_TOGGLE => self.feat_toggle_of(w, a(0) as u16)?,
                f::FEATS_SHOW => {
                    if let Some(p) = self.feats.as_mut() {
                        p.selected = a(0) as u16;
                    }
                    self.show_feat(w)?;
                }
                f::POWERS_ACCEPT => self.lu_powers_press(w, None, "ACCEPT_BTN")?,
                f::POWERS_BACK => self.lu_powers_press(w, None, "BACK_BTN")?,
                f::POWERS_RECOMMENDED => self.lu_powers_press(w, None, "RECOMMENDED_BTN")?,
                f::POWERS_TOGGLE => {
                    if let Some(p) = self.levelup.as_mut().and_then(|l| l.powers.as_mut()) {
                        p.selected = a(0) as i32;
                    }
                    self.lu_powers_press(w, None, "SELECT_BTN")?;
                }
                f::POWERS_SHOW => {
                    if let Some(p) = self.levelup.as_mut().and_then(|l| l.powers.as_mut()) {
                        p.selected = a(0) as i32;
                    }
                    self.lu_refresh_powers(w)?;
                }
                super::flow::VTABLE_3C => self.say(format!("event {:#x} to the description list (virtual method of the list): the box shows it whole", a(0))),
                f::PANEL_INPUT => self.chart_panel_input(w, front, a(0), a(1))?,
                other => self.say(format!("call {other:#x}: not modelled")),
            }
        }
        Ok(())
    }

    /// CSWGuiPanel::HandleInputEvent on a chart screen: the event goes to the active control, the chart's list, which
    /// takes the rows' keys (0x31, 0x32, 0x3d, 0x3e) for its selection: it follows the chart's row.
    fn chart_panel_input(&mut self, w: &mut MemWorld<ResHost>, front: Kind, event: u32, value: u32) -> Res<()> {
        if value == 0 || !matches!(event, 0x31 | 0x32 | 0x3d | 0x3e) {
            return Ok(());
        }
        let (list, item) = match front {
            Kind::Powers => {
                let p = self.levelup.as_ref().and_then(|l| l.powers.as_ref());
                (self.screen(front).and_then(|s| s.get("LB_POWERS")), p.and_then(|p| p.flow.items.get(p.flow.chart.row as usize).copied()))
            }
            _ => (self.screen(front).and_then(|s| s.get("LB_FEATS")), self.feat_flow.items.get(self.feat_flow.chart.row as usize).copied()),
        };
        if let (Some(lb), Some(item)) = (list, item) {
            w.tcall(super::F_LB_SELECT_CONTROL, lb, &[item, 0])?;
            w.reset_scratch();
        }
        Ok(())
    }

    /// The OnPanelAdded of the screens whose lists are standalone.
    pub(super) fn on_added(&mut self, w: &mut MemWorld<ResHost>, kind: Kind) -> Res<()> {
        let effects = match kind {
            Kind::ClassSel => ev::class_selection_added(),
            Kind::Skills if self.levelup.is_none() => ev::skills_added(),
            Kind::Abilities if self.levelup.is_none() => ev::abilities_added(),
            // rand from the screen's own stream (the class selection's portraits and the names draw from it too).
            Kind::Portrait => {
                let r = self.rand.rand();
                ev::portrait_added(r)
            }
            _ => return Ok(()),
        };
        self.apply(w, kind, effects)
    }

    /// CSWGuiMainCharGen::virtual method, before the panel's Draw (which `gui::frame` does with every panel): the
    /// idle's pause cycle of the creature in the main panel's view, while the 3D views are on and the panel was drawn.
    pub(super) fn main_panel_frame(&mut self, w: &mut MemWorld<ResHost>, dt: f32) -> Res<()> {
        let Some(s) = self.screen(Kind::MainCg) else { return Ok(()) };
        let (panel, label) = (s.panel, s.get("MODEL_LBL"));
        let drawn = w.r32(panel + tsl_gui::obj::panel::FLAGS)? & tsl_gui::obj::panel::DRAWN != 0;
        let steps = ev::main_panel_frame(self.character.is_some(), self.views_on, drawn, false, true);
        for step in steps {
            if step == ev::Frame::PauseCycle
                && let Some(label) = label
            {
                let before = self.cg;
                if crate::gui_scene::pause_cycle(w, label, &mut self.cg, &mut self.rand, dt) && self.cg.due != before.due {
                    self.say(format!("the main panel's creature fidgets (CGPauseCycle: next in {} ms)", self.cg.due));
                }
            }
        }
        Ok(())
    }

    /// The portrait step's button: before the portrait screen is added, the main panel's
    /// creature plays "pause2" (1.0, 0, 0) on its body and head.
    pub(super) fn portrait_pose(&mut self, w: &mut MemWorld<ResHost>) {
        let label = self.screen(Kind::MainCg).and_then(|s| s.get("MODEL_LBL"));
        if let Some(label) = label
            && crate::gui_scene::play_pose(w, label, ev::PORTRAIT_POSE.0)
        {
            self.say("the main panel's creature plays pause2".to_string());
        }
    }

    /// : the level up's main and step panels down, the character sheet's view given its head
    /// again.
    fn lu_close(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        for k in [Kind::LevelUpPanel, Kind::LevelUpMain] {
            self.remove(w, k)?;
        }
        if let Some(l) = self.levelup.as_mut() {
            l.over = true;
        }
        self.say("levelup: closed".into());
        Ok(())
    }

    /// CSWGuiPanel::HandleInputEvent: the event goes to the panel's active control. Of what that does here: the
    /// press of the class selection's hovered button and the step panels' current step button (accept), the class
    /// highlight's neighbour (left, right), the attribute and skill rows the arrows walk (up, down).
    fn panel_input(&mut self, w: &mut MemWorld<ResHost>, front: Kind, event: u32, value: u32) -> Res<()> {
        if value == 0 {
            return Ok(());
        }
        match (front, event) {
            (Kind::ClassSel, 0x27) => {
                let i = self.class_hover.unwrap_or(0);
                self.choose_class(w, i)
            }
            (Kind::ClassSel, 0x2f | 0x30) => {
                let i = self.class_hover.unwrap_or(0) as i32 + if event == 0x30 { 1 } else { -1 };
                self.class_highlight(w, i.rem_euclid(6) as usize)
            }
            (Kind::Quick | Kind::Custom, 0x27) => {
                let n = self.step;
                self.step_clicked(w, n)
            }
            (Kind::LevelUpPanel, 0x27) => {
                let n = self.lu().l.step;
                if n >= 0 {
                    self.lu_step_clicked(w, n as usize)?;
                }
                Ok(())
            }
            (Kind::QuickOrCustom, 0x27) => self.press(w, Kind::QuickOrCustom, "QUICK_CHAR_BTN"),
            (Kind::Abilities, 0x31 | 0x32) => {
                self.ability_row = step_ability_row(self.ability_row, event == 0x32);
                self.show_abilities(w)
            }
            (Kind::Skills, 0x31 | 0x32) => {
                self.skill_row = (self.skill_row as i32 + if event == 0x32 { 1 } else { -1 }).rem_euclid(8) as usize;
                self.show_skills(w)
            }
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::Gui;

    fn world() -> Option<MemWorld<ResHost>> {
        let game = tsl_render::steam_install()?;
        Gui::world(&game, None, 1280, 720).ok()
    }

    /// CSWGuiClassSelection::virtual method: 0x28 sounds 0 then (the main menu again); the shoulder buttons 0x35
    /// and 0x36 call the handler again as 0x2f and 0x30 and the panel's active control moves; a release does nothing.
    #[test]
    fn the_class_selection_takes_the_games_events() {
        let Some(mut w) = world() else { return };
        w.load_gui_sounds(&[true, true]).expect("sounds");
        let mut c = Chargen::new(&mut w, 3).expect("the new game");
        c.views_on = false;
        c.press_tag(&mut w, "BTN_NEWGAME").unwrap();
        assert_eq!(c.front(), Some(Kind::ClassSel));
        assert_eq!(c.class_hover, Some(0));
        w.take_gui_sounds();
        // The right button moves the highlight one on, the left one back (wrapping); a release moves nothing.
        assert!(c.event(&mut w, 0x30, 1).unwrap());
        assert_eq!(c.class_hover, Some(1));
        c.event(&mut w, 0x30, 0).unwrap();
        assert_eq!(c.class_hover, Some(1));
        c.event(&mut w, 0x36, 1).unwrap();
        assert_eq!(c.class_hover, Some(2));
        c.event(&mut w, 0x35, 1).unwrap();
        c.event(&mut w, 0x2f, 1).unwrap();
        c.event(&mut w, 0x2f, 1).unwrap();
        assert_eq!(c.class_hover, Some(5), "wrapped round");
        assert!(w.take_gui_sounds().is_empty(), "the moves make no sound of their own");
        // 0x2d is not one of its events; 0x28 sounds 0 and goes back to the main menu.
        c.event(&mut w, 0x2d, 1).unwrap();
        assert_eq!(c.front(), Some(Kind::ClassSel));
        assert!(w.take_gui_sounds().is_empty());
        c.event(&mut w, 0x28, 1).unwrap();
        assert_eq!(c.front(), Some(Kind::MainMenu));
        assert_eq!(w.take_gui_sounds(), vec![0]);
        // OnPanelAdded of the class selection emptied GAMEINPROGRESS: and set the repeats of 0x28 and 0x2e.
        // The menu's constructor tail at the start, the class
        // selection's, and the new menu's tail after its Back.
        let (g, cu, re) = ("GAMEINPROGRESS:", "CURRENTGAME:", "REBOOTDATA:");
        assert_eq!(c.cleaned, [g, cu, re, g, g, cu, re]);
        assert_eq!(c.repeats, [(0x28, 500), (0x2e, 500)]);
    }

    #[test]
    fn the_custom_panel_and_the_portrait_take_the_games_events() {
        let Some(mut w) = world() else { return };
        w.load_gui_sounds(&[true, true]).expect("sounds");
        let mut c = Chargen::new(&mut w, 3).expect("the new game");
        c.views_on = false;
        for tag in ["BTN_NEWGAME", "BTN_SEL3", "CUST_CHAR_BTN"] {
            c.press_tag(&mut w, tag).unwrap();
        }
        assert_eq!((c.front(), c.step), (Some(Kind::Custom), 0));
        // Accept on the custom panel is the panel's own handler: the current step's button.
        c.event(&mut w, 0x27, 1).unwrap();
        assert_eq!(c.front(), Some(Kind::Portrait));
        w.take_gui_sounds();
        let at = c.portrait_at;
        c.event(&mut w, 0x30, 1).unwrap();
        assert_eq!(c.portrait_at, (at + 1) % c.portraits.len());
        c.event(&mut w, 0x2f, 1).unwrap();
        assert_eq!(c.portrait_at, at);
        assert_eq!(w.take_gui_sounds(), vec![1, 1], "the arrows' sound 1");
        // The head's fidget timer: rand % 300 / 100 + 1 seconds.
        assert!((1.0..4.0).contains(&c.portrait_timer), "{}", c.portrait_timer);
        c.event(&mut w, 0x27, 1).unwrap();
        assert_eq!((c.front(), c.step), (Some(Kind::Custom), 1));
        assert_eq!(w.take_gui_sounds(), vec![0]);
        // The cancel key past the first step asks (0x1ad27) and the box is modal.
        c.event(&mut w, 0x29, 1).unwrap();
        assert_eq!(c.front(), Some(Kind::Message));
        assert!(c.said.last().unwrap().contains("0x1ad27"));
        c.press_tag(&mut w, "BTN_CANCEL").unwrap();
        assert_eq!((c.front(), c.step), (Some(Kind::Custom), 1));
        // 0x2d only sounds; a release of 0x28 does nothing; 0x2e lowers the step.
        w.take_gui_sounds();
        c.event(&mut w, 0x2d, 1).unwrap();
        c.event(&mut w, 0x28, 0).unwrap();
        assert_eq!((c.step, w.take_gui_sounds()), (1, vec![0]));
        c.event(&mut w, 0x2e, 1).unwrap();
        assert_eq!((c.front(), c.step), (Some(Kind::Custom), 0));
        // At the first step 0x28 is : the main panel's sub panel is the choice again.
        c.event(&mut w, 0x28, 1).unwrap();
        assert_eq!(c.front(), Some(Kind::QuickOrCustom));
    }

    /// CSWGuiAbilitiesCharGen::virtual method and CSWGuiSkillsCharGen's: 0x30 and 0x40 are the plus
    /// button's with sound 1, 0x2f and 0x3f the minus, 0x2a plays 0 and recommends (the attributes: unless
    /// the free flag is set and no points are left), the accept 0x27 plays 0; the arrows 0x31 and 0x32 walk the rows.
    #[test]
    fn the_attributes_and_skills_take_the_games_events() {
        let Some(mut w) = world() else { return };
        w.load_gui_sounds(&[true, true]).expect("sounds");
        let mut c = Chargen::new(&mut w, 3).expect("the new game");
        c.views_on = false;
        for tag in ["BTN_NEWGAME", "BTN_SEL3", "CUST_CHAR_BTN", "BTN_STEPNAME1", "BTN_ACCEPT", "BTN_STEPNAME2"] {
            c.press_tag(&mut w, tag).unwrap();
        }
        assert_eq!(c.front(), Some(Kind::Abilities));
        w.take_gui_sounds();
        let points = |c: &Chargen| c.point_buy.as_ref().unwrap().points;
        let (row, before) = (c.ability_row, points(&c));
        c.event(&mut w, 0x30, 1).unwrap();
        assert!(points(&c) < before, "plus spends points");
        c.event(&mut w, 0x3f, 1).unwrap();
        assert_eq!(points(&c), before, "0x3f is minus again");
        c.event(&mut w, 0x40, 1).unwrap();
        c.event(&mut w, 0x2f, 1).unwrap();
        assert_eq!(w.take_gui_sounds(), vec![1, 1, 1, 1]);
        c.event(&mut w, 0x32, 1).unwrap();
        assert_eq!(c.ability_row, (row + 1) % 6);
        c.event(&mut w, 0x31, 1).unwrap();
        c.event(&mut w, 0x31, 1).unwrap();
        assert_eq!(c.ability_row, (row + 5) % 6);
        // 0x2a: sound 0, then the class's recommendation: no points left.
        c.event(&mut w, 0x2a, 1).unwrap();
        assert_eq!(points(&c), 0);
        assert_eq!(w.take_gui_sounds(), vec![0]);
        // 0x39 and 0x3a scroll the description list; nothing else moves.
        let p = c.point_buy.clone().unwrap().values;
        c.event(&mut w, 0x39, 1).unwrap();
        c.event(&mut w, 0x3a, 1).unwrap();
        assert_eq!(c.point_buy.as_ref().unwrap().values, p);
        // The accept with no points left goes on to the next step: sound 0, the screen gone, the step done.
        c.event(&mut w, 0x27, 1).unwrap();
        assert_eq!((c.front(), c.step), (Some(Kind::Custom), 2));
        assert_eq!(w.take_gui_sounds(), vec![0]);
        assert_eq!(c.tutorials, [0x10]);
        c.event(&mut w, 0x27, 1).unwrap();
        assert_eq!(c.front(), Some(Kind::Skills));
        assert_eq!(c.tutorials, [0x10, 0x11]);
        w.take_gui_sounds();
        c.event(&mut w, 0x2a, 1).unwrap();
        assert_eq!(c.character.as_ref().unwrap().stats.skill_points, 0, "recommended spends them");
        assert_eq!(w.take_gui_sounds(), vec![0]);
        c.event(&mut w, 0x28, 1).unwrap();
        assert_eq!(c.front(), Some(Kind::Custom));
    }

    /// The winit keys on the standalone screens are the game's events, handled once: Escape and Backspace are 0x28.
    #[test]
    fn the_keys_become_events() {
        use winit::keyboard::KeyCode::*;
        assert_eq!([Enter, NumpadEnter, Backspace, Escape, ArrowLeft, ArrowRight, ArrowUp, ArrowDown, Tab].map(key_event), [Some(0x27), Some(0x27), Some(0x28), Some(0x28), Some(0x2f), Some(0x30), Some(0x31), Some(0x32), Some(0x2a)]);
        assert_eq!(key_event(KeyA), None);
        let Some(mut w) = world() else { return };
        let mut c = Chargen::new(&mut w, 3).expect("the new game");
        c.views_on = false;
        c.press_tag(&mut w, "BTN_NEWGAME").unwrap();
        c.key(&mut w, ArrowRight).unwrap();
        assert_eq!(c.class_hover, Some(1));
        c.key(&mut w, Escape).unwrap();
        assert_eq!(c.front(), Some(Kind::MainMenu));
    }

    /// Round 5 regression test (#124): Controller/keyboard Up/Down on Attributes (`abchrgen_p.gui`)
    /// must step strictly in visual top-to-bottom screen order (`STR -> DEX -> CON -> INT -> WIS -> CHA`)
    /// so `INT` (drawn above `WIS`) is NEVER skipped over during CharGen or companion Level-Up!
    #[test]
    fn attributes_down_and_up_follow_abchrgen_visual_y_order_through_int() {
        // Pure visual-order check (runs even without retail install):
        let mut cur = 0usize;
        let mut visited_down = vec![cur];
        for _ in 0..5 {
            cur = step_ability_row(cur, true);
            visited_down.push(cur);
        }
        assert_eq!(visited_down, vec![0, 1, 2, 4, 3, 5], "Down must traverse STR->DEX->CON->INT->WIS->CHA");
        assert_eq!(step_ability_row(5, true), 0, "Down wraps CHA -> STR");
        let mut visited_up = vec![5usize];
        cur = 5;
        for _ in 0..5 {
            cur = step_ability_row(cur, false);
            visited_up.push(cur);
        }
        assert_eq!(visited_up, vec![5, 3, 4, 2, 1, 0], "Up must traverse CHA->WIS->INT->CON->DEX->STR");

        // Verify against REAL retail `abchrgen_p.gui` TOP coordinates!
        let Some(mut w) = world() else { return };
        w.load_gui_sounds(&[true, true]).expect("sounds");
        let mut c = Chargen::new(&mut w, 3).expect("chargen");
        c.views_on = false;
        for tag in ["BTN_NEWGAME", "BTN_SEL3", "CUST_CHAR_BTN", "BTN_STEPNAME1", "BTN_ACCEPT", "BTN_STEPNAME2"] {
            c.press_tag(&mut w, tag).unwrap();
        }
        assert_eq!(c.front(), Some(Kind::Abilities));
        let top_of = |w: &mut MemWorld<ResHost>, c: &Chargen, row: usize| -> i32 {
            let s = c.screen(Kind::Abilities).expect("Abilities screen");
            let tag = format!("{}_POINTS_BTN", ABILITY_ROWS[row]);
            let ctrl = s
                .controls
                .iter()
                .find(|(n, _, _)| n == &tag)
                .map(|&(_, _, c)| c)
                .unwrap_or_else(|| panic!("missing {tag}"));
            w.ri32(ctrl + 8).unwrap()
        };
        let mut rows = vec![c.ability_row];
        let mut tops = vec![top_of(&mut w, &c, c.ability_row)];
        for _ in 0..5 {
            c.event(&mut w, 0x32, 1).unwrap();
            rows.push(c.ability_row);
            tops.push(top_of(&mut w, &c, c.ability_row));
        }
        assert_eq!(rows, vec![0, 1, 2, 4, 3, 5], "live Down events must hit INT (4) between CON (2) and WIS (3)");
        for pair in tops.windows(2) {
            assert!(pair[1] > pair[0], "each Down press must strictly increase screen Y: tops={tops:?}");
        }
        // Pressing Up from CHA must revisit WIS -> INT -> CON -> DEX -> STR with strictly decreasing screen Y!
        for expected in [3, 4, 2, 1, 0] {
            let prev_y = top_of(&mut w, &c, c.ability_row);
            c.event(&mut w, 0x31, 1).unwrap();
            assert_eq!(c.ability_row, expected);
            assert!(top_of(&mut w, &c, c.ability_row) < prev_y);
        }
    }
}
