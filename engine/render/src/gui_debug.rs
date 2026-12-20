//! **The switch.** the engine never opens these menus (debug_menus.rs says how that was found), so the standalone's way in
//! is its own: `--debug-menus` on redemption, `TSL_DEBUG_MENUS=1` in the environment, or `DebugMenus=1` under
//! `[Game Options]` of the ini the viewer reads (`--ini`, else the install's swkotor2.ini, read only). Without the switch
//! none of the screens exists: `--gui debugitems` is as unknown as any other name, the main menu keeps BTN_WARP and the
//! module list hidden, and no text of this module is ever shown to a player.
//!
//! **Log lines.** `debugmenu: opened NAME (N entries)`, `debugmenu: hide NAME`, `debugmenu: LoadItems(BASE): N blueprints`
//! `debugmenu: gui sound 1`, `debugmenu: CreatureAcquireItem(player, "RESOURCE")`, `debugmenu: AddKnownSpell(class slot, spell)`
//! `debugmenu: AddFeat(ID)`, `debugmenu: SetSkillRank(skill, rank)`, `debugmenu: warp "MODULE"`, `debugmenu: closed`.
//! The main menu's list prints `mainmenu: developer module list: N modules` and, on a pick, one `mainmenu: warp step...`
//! line per call of and `the start: redemption MODULE --play --scripts`.

use std::collections::HashSet;
use std::path::Path;

use tsl_gui::mem::MemWorld;
use tsl_gui::obj::{control, listbox};
use tsl_gui::snapshot::Class;
use tsl_gui::world::{Mem, Res, World};

use tsl_render::debug_menus::{self as dm, DebugWorld, Effect, Panel as DPanel, Rules, Uti};
use crate::gui::{Controls, ResHost};
use crate::gui_menu::{self, Panel, Rows};

/// The panel's layer (AddPanel(x, 1, 1)).
const LAYER: u32 = 1;
const F_CENTER_PANEL: u32 = 0x0040_ea00;
/// CSWGuiControl::AddEvent and (event, target out, handler out), the pair the button factories'
/// registrations and the clicks' routing go through.
const F_ADD_EVENT: u32 = 0x0041_8af0;
const F_GET_EVENT: u32 = 0x0041_8bb0;

/// A menu's handler as the framework would call it: nothing. The screens keep their callbacks in Rust (debug_menus.rs) and run them from
/// `Screen::clicked`, after looking the handler up on the button; the registered address only has to be callable when the framework's own
/// HandleInputEvent reaches it.
fn handler_stand_in(_: &mut MemWorld<ResHost>, _: u32, _: &[u32]) -> Res<u32> {
    Ok(0)
}

/// The events a factory registers on each button it made, in its order ( and : 0x27 then 0x2d; the
/// Load Module menu's: 0x2d then 0x27), with the panel as the target and the row's callback as the handler (`dm::handler`).
fn register_events(w: &mut MemWorld<ResHost>, rows: &Rows, count: usize, panel: u32, which: DPanel, mode: Option<dm::Mode>) -> Res<()> {
    let factory = if which == DPanel::LoadModule { dm::Factory::LoadModule } else { dm::Factory::Items };
    for (i, &c) in rows.rows[..count].iter().enumerate() {
        let handler = dm::handler(which, mode, i);
        w.extra.insert(handler, handler_stand_in);
        for event in factory.events() {
            w.tcall(F_ADD_EVENT, c, &[event, panel, handler])?;
        }
    }
    Ok(())
}

/// The handler registered on a control for an event, None when it has none: what the framework would run for it.
fn registered(w: &mut MemWorld<ResHost>, control: u32, event: u32) -> Res<Option<u32>> {
    let at = w.scratch(8)?;
    let found = w.tcall(F_GET_EVENT, control, &[event, at, at + 4])?;
    let handler = w.r32(at + 4)?;
    w.reset_scratch();
    Ok((found != 0 && handler != 0).then_some(handler))
}

/// The switch: the flag, `TSL_DEBUG_MENUS=1`, or `[Game Options] DebugMenus` of the ini text, non-zero.
pub fn switch_on(flag: bool, ini: &str) -> bool {
    flag || std::env::var("TSL_DEBUG_MENUS").is_ok_and(|v| v == "1") || crate::movie_ini::value(ini, "Game Options", "DebugMenus").is_some_and(|v| crate::movie_ini::atoi(v) != 0)
}

/// `--gui` names of the debug screens, and where each starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    CreateItem,
    /// The item sub menu loaded for this base item.
    Sub(i32),
    LoadModule,
    /// The powers, feats and skills menu on its main list or one of the others.
    Pfs(dm::Mode),
}

/// The debug screen a `--gui` name asks for.
pub fn screen_named(name: &str) -> Option<Start> {
    let (head, rest) = match name.split_once(':') {
        Some((h, r)) => (h, Some(r)),
        None => (name, None),
    };
    match head {
        "debugitems" => Some(Start::CreateItem),
        "debugsub" => Some(Start::Sub(rest.and_then(|r| r.parse().ok()).unwrap_or(0))),
        "debugmodules" => Some(Start::LoadModule),
        "debugpfs" => Some(Start::Pfs(match rest {
            Some("powers") => dm::Mode::Powers,
            Some("skills") => dm::Mode::Skills,
            Some("feats") => dm::Mode::Feats,
            _ => dm::Mode::Main,
        })),
        _ => None,
    }
}

/// The server's side of the callbacks, as the viewer has it: a creature of one class at level 1 that knows what the
/// menus gave it, every call printed.
#[derive(Default)]
pub struct LogWorld {
    pub log: Vec<String>,
    pub feats: HashSet<u16>,
    pub spells: HashSet<i32>,
    /// The module a menu warped to.
    pub warped: Option<String>,
}

impl DebugWorld for LogWorld {
    fn player_exists(&mut self) -> bool {
        true
    }
    fn class_count(&mut self) -> u8 {
        1
    }
    fn level(&mut self) -> u8 {
        1
    }
    fn can_cast(&mut self, spell: i32) -> bool {
        self.spells.contains(&spell)
    }
    fn add_known_spell(&mut self, class_slot: u8, spell: i32) {
        self.spells.insert(spell);
        self.log.push(format!("debugmenu: AddKnownSpell(class slot {class_slot}, spell {spell})"));
    }
    fn has_feat(&mut self, feat: u16) -> bool {
        self.feats.contains(&feat)
    }
    fn add_feat(&mut self, feat: u16) {
        self.feats.insert(feat);
        self.log.push(format!("debugmenu: AddFeat({feat})"));
    }
    fn set_skill_rank(&mut self, skill: u8, rank: u8) {
        self.log.push(format!("debugmenu: SetSkillRank(skill {skill}, rank {rank})"));
    }
    fn acquire_item(&mut self, resref: &str) {
        self.log.push(format!("debugmenu: CreatureAcquireItem(player, \"{resref}\")"));
    }
    fn warp(&mut self, module: &str) {
        self.log.push(format!("debugmenu: warp \"{module}\""));
        self.warped = Some(module.to_string());
    }
}

fn resolve_dir(game: &Path, dir: &str) -> Option<std::path::PathBuf> {
    // The names carry the game's own backslashes, which a Windows path takes as they are.
    if let Some(rest) = dir.strip_prefix("HD0:") {
        return Some(game.join(rest));
    }
    if dir == dm::MODULES_ALIAS {
        return Some(game.join("modules"));
    }
    dir.strip_prefix("FULLPATH:").map(std::path::PathBuf::from)
}

/// The names of the files in each module search directory (`dm::module_dirs`).
pub fn module_places_for(game: &Path, places: &dm::Places) -> Vec<Vec<String>> {
    let list = |dir: std::path::PathBuf| -> Vec<String> {
        std::fs::read_dir(dir)
            .map(|d| d.flatten().filter(|e| e.file_type().is_ok_and(|t| !t.is_dir())).map(|e| e.file_name().to_string_lossy().into_owned()).collect())
            .unwrap_or_default()
    };
    dm::module_dirs(&places.names()).iter().map(|dir| resolve_dir(game, dir).map(list).unwrap_or_default()).collect()
}

/// The standalone's places: the install's `localized\english\modules` and `modules`.
pub fn module_places(game: &Path) -> Vec<Vec<String>> {
    module_places_for(game, &dm::Places::default())
}

/// What is on screen.
struct Open {
    which: DPanel,
    p: Panel,
    list: u32,
    rows: Rows,
    count: usize,
}

/// The screen: the four menus' state, the panel up, the log.
pub struct Screen {
    rules: Rules,
    create: dm::CreateItemMenu,
    sub: dm::CreateItemSubMenu,
    modules: dm::LoadModuleMenu,
    pfs: dm::PowersFeatsSkillsMenu,
    utis: Option<Vec<(String, Uti)>>,
    world: LogWorld,
    open: Option<Open>,
    pub log: Vec<String>,
    pub closed: bool,
    /// A module the Load Module menu warped to.
    pub module_start: Option<String>,
}

fn talk(w: &MemWorld<ResHost>, strref: i32) -> String {
    w.host.talk_text(strref as u32)
}

fn name_of(which: DPanel) -> &'static str {
    match which {
        DPanel::CreateItem => "CreateItemMenu",
        DPanel::CreateItemSub => "CreateItemSubMenu",
        DPanel::LoadModule => "LoadModuleDebugMenu",
        DPanel::PowersFeatsSkills => "PowersFeatsSkillsDebugMenu",
    }
}

impl Screen {
    /// The four menus built (their constructors' lists) over the install's tables, and the screen `start` opened.
    pub fn build(w: &mut MemWorld<ResHost>, game: &Path, start: Start) -> Res<Screen> {
        let rules = Rules::load(|name| w.host.res.read(name, "2da").ok().flatten());
        let text = |s: i32| talk(w, s);
        let create = dm::CreateItemMenu::new(&rules, &text);
        let modules = dm::LoadModuleMenu::new(&module_places(game));
        let mut s = Screen {
            rules,
            create,
            sub: dm::CreateItemSubMenu::default(),
            modules,
            pfs: dm::PowersFeatsSkillsMenu::default(),
            utis: None,
            world: LogWorld::default(),
            open: None,
            log: Vec::new(),
            closed: false,
            module_start: None,
        };
        match start {
            Start::CreateItem => s.show(w, DPanel::CreateItem)?,
            Start::Sub(base) => {
                s.apply(w, vec![Effect::LoadItems(base), Effect::Show(DPanel::CreateItemSub)])?;
            }
            Start::LoadModule => s.show(w, DPanel::LoadModule)?,
            Start::Pfs(mode) => {
                let text = |s: i32| talk(w, s);
                match mode {
                    dm::Mode::Main => {}
                    dm::Mode::Powers => s.pfs.powers(&s.rules, &text),
                    dm::Mode::Skills => s.pfs.skills(&s.rules, &text),
                    dm::Mode::Feats => s.pfs.feats(&s.rules, &text),
                }
                s.show(w, DPanel::PowersFeatsSkills)?;
            }
        }
        Ok(s)
    }

    pub fn panels(&self) -> Vec<u32> {
        self.open.iter().map(|o| o.p.panel).collect()
    }

    pub fn controls(&self) -> Controls {
        let Some(o) = &self.open else { return Vec::new() };
        let mut c = o.p.controls.clone();
        c.extend(o.rows.rows[..o.count].iter().enumerate().map(|(i, &r)| (format!("ROW{i}"), Class::Button, r)));
        c
    }

    /// The mode of the powers, feats and skills menu when `which` is it.
    fn pfs_mode(&self, which: DPanel) -> Option<dm::Mode> {
        (which == DPanel::PowersFeatsSkills).then_some(self.pfs.mode)
    }

    /// The texts of the panel's buttons.
    fn entries(&self, which: DPanel) -> Vec<String> {
        match which {
            DPanel::CreateItem => self.create.entries.clone(),
            DPanel::CreateItemSub => self.sub.entries(),
            DPanel::LoadModule => self.modules.entries.clone(),
            DPanel::PowersFeatsSkills => self.pfs.entries.iter().map(|e| e.0.clone()).collect(),
        }
    }

    /// The panel made, filled, centred and added.
    fn show(&mut self, w: &mut MemWorld<ResHost>, which: DPanel) -> Res<()> {
        if self.open.is_some() {
            self.hide(w, which)?;
        }
        let loads = [(dm::LIST_TAG, 1), (dm::BUILD_TAG, 1)];
        let p = gui_menu::build(w, dm::GUI, &loads)?;
        let list = p.get(dm::LIST_TAG).unwrap_or(0);
        gui_menu::set_text(w, &p, dm::BUILD_TAG, dm::build_text().as_bytes())?;
        w.wbits(list + listbox::FLAGS, listbox::LOOPING, listbox::LOOPING)?;
        let texts: Vec<String> = self.entries(which);
        let bytes: Vec<Vec<u8>> = texts.iter().map(|t| t.clone().into_bytes()).collect();
        let mut rows = Rows::new(w, list, Class::Button, 0);
        rows.set(w, &bytes)?;
        register_events(w, &rows, bytes.len(), p.panel, which, self.pfs_mode(which))?;
        if !bytes.is_empty() {
            gui_menu::select(w, list, 0)?;
        }
        w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, p.panel, &[list, 0])?;
        w.tcall(F_CENTER_PANEL, p.panel, &[])?;
        let m = w.manager;
        w.tcall(gui_menu::F_ADD_PANEL, m, &[p.panel, LAYER, 1])?;
        w.reset_scratch();
        self.log.push(format!("debugmenu: opened {} ({} entries)", name_of(which), texts.len()));
        self.open = Some(Open { which, p, list, rows, count: texts.len() });
        Ok(())
    }

    /// The panel taken down (PopModalPanel, RemovePanel).
    fn hide(&mut self, w: &mut MemWorld<ResHost>, which: DPanel) -> Res<()> {
        if let Some(o) = self.open.take_if(|o| o.which == which) {
            let m = w.manager;
            w.tcall(gui_menu::F_REMOVE_PANEL, m, &[o.p.panel])?;
            w.reset_scratch();
            self.log.push(format!("debugmenu: hide {}", name_of(which)));
        }
        Ok(())
    }

    /// The blueprints, read once: every UTI the resource manager lists, in CExoResMan::GetResOfType's order (as `LoadItems`
    /// asks it with type 0x7e9). The manager is the screen's own: it holds a loaded module's resources when it was opened with one (the
    /// standalone opens these screens with no module, and not in `--play`, so a module's own items are not among them).
    fn utis(&mut self, w: &mut MemWorld<ResHost>) -> &[(String, Uti)] {
        if self.utis.is_none() {
            let names = tsl_formats::ResType::from_extension("uti").map(|t| w.host.res.resman.res_of_type(t)).unwrap_or_default();
            let all: Vec<(String, Uti)> = names.into_iter().filter_map(|n| w.host.res.read(&n, "uti").ok().flatten().and_then(|b| dm::read_uti(&b)).map(|u| (n, u))).collect();
            self.log.push(format!("debugmenu: {} UTI blueprints read", all.len()));
            self.utis = Some(all);
        }
        self.utis.as_deref().unwrap_or(&[])
    }

    /// What a menu asked of the in-game GUI, in order; the screen closes when nothing is left on it.
    fn apply(&mut self, w: &mut MemWorld<ResHost>, effects: Vec<Effect>) -> Res<()> {
        for e in effects {
            match e {
                Effect::Sound(n) => self.log.push(format!("debugmenu: gui sound {n}")),
                Effect::Hide(p) => self.hide(w, p)?,
                Effect::Show(p) => self.show(w, p)?,
                Effect::LoadItems(base) => {
                    self.utis(w);
                    let utis = self.utis.take().unwrap_or_default();
                    let tlk = |s: u32| Some(w.host.talk_text(s));
                    self.sub.load(base, &utis, &tlk);
                    self.utis = Some(utis);
                    self.log.push(format!("debugmenu: LoadItems({base}): {} blueprints", self.sub.resources.len()));
                }
                Effect::PowersFeatsSkillsMain => {
                    self.pfs.main();
                    self.refill(w, DPanel::PowersFeatsSkills)?;
                }
            }
        }
        self.after(w)
    }

    /// The list of the panel up refilled in place (CreateMainPowersFeatsSkillsMenu rebuilds its list).
    fn refill(&mut self, w: &mut MemWorld<ResHost>, which: DPanel) -> Res<()> {
        let texts = self.entries(which);
        let Some(o) = self.open.as_mut().filter(|o| o.which == which) else { return Ok(()) };
        let bytes: Vec<Vec<u8>> = texts.iter().map(|t| t.clone().into_bytes()).collect();
        o.rows.set(w, &bytes)?;
        register_events(w, &o.rows, bytes.len(), o.p.panel, which, Some(self.pfs.mode))?;
        o.count = bytes.len();
        self.log.push(format!("debugmenu: list rebuilt in place ({} entries)", bytes.len()));
        if !bytes.is_empty() {
            gui_menu::select(w, o.list, 0)?;
        }
        Ok(())
    }

    /// The world's lines and a warp, and the close.
    fn after(&mut self, _w: &mut MemWorld<ResHost>) -> Res<()> {
        self.log.append(&mut self.world.log);
        if let Some(m) = self.world.warped.take() {
            self.log.push(format!("the start: redemption {m} --play --scripts"));
            self.module_start = Some(m);
        }
        if self.open.is_none() && !self.closed {
            self.closed = true;
            self.log.push("debugmenu: closed".to_string());
        }
        Ok(())
    }

    /// The row a control is: the list itself answers with its selected row.
    fn row_of(&self, w: &mut MemWorld<ResHost>, c: u32) -> Res<Option<usize>> {
        let Some(o) = &self.open else { return Ok(None) };
        let c = if c == o.list { gui_menu::selected(w, o.list)?.map_or(c, |(_, row)| row) } else { c };
        Ok(o.rows.index_of(c).filter(|&i| i < o.count))
    }

    /// A button pressed (its 0x27 event with the press set).
    fn press(&mut self, w: &mut MemWorld<ResHost>, id: usize) -> Res<()> {
        let Some(which) = self.open.as_ref().map(|o| o.which) else { return Ok(()) };
        let fx = match which {
            DPanel::CreateItem => self.create.press(id, true),
            DPanel::CreateItemSub => self.sub.press(id, true, &mut self.world),
            DPanel::LoadModule => self.modules.press(id, true, &mut self.world),
            DPanel::PowersFeatsSkills => {
                let text = |s: i32| talk(w, s);
                let fx = self.pfs.press(id, true, &self.rules, &text, &mut self.world);
                // The lists open in place (the buttons' callbacks rebuild the list: no panel effect to apply).
                if fx.is_empty() {
                    self.refill(w, DPanel::PowersFeatsSkills)?;
                }
                fx
            }
        };
        self.apply(w, fx)
    }

    /// A control released: the row's 0x27 handler is looked up on the button (what AddEvent registered when the factory made it), and a
    /// button with none does nothing; the handler's address is the menu's callback of that row, which `press` runs.
    pub fn clicked(&mut self, w: &mut MemWorld<ResHost>, c: u32) -> Res<()> {
        let Some(id) = self.row_of(w, c)? else { return Ok(()) };
        self.activate(w, id)
    }

    /// Row `id` activated (a click, or Enter on the selected row): through its button's registered handler.
    fn activate(&mut self, w: &mut MemWorld<ResHost>, id: usize) -> Res<()> {
        let Some(button) = self.open.as_ref().and_then(|o| o.rows.rows.get(id).copied()) else { return Ok(()) };
        let (which, mode) = match self.open.as_ref() {
            Some(o) => (o.which, self.pfs_mode(o.which)),
            None => return Ok(()),
        };
        match registered(w, button, dm::EVENT_CLICK)? {
            Some(handler) if handler == dm::handler(which, mode, id) => self.press(w, id),
            other => {
                self.log.push(format!("debugmenu: row {id} has no handler for the click ({other:x?})"));
                Ok(())
            }
        }
    }

    /// An input event: Enter presses the selected row; the rest is the menu's virtual method and then the panel's own
    /// handling (the list box moves).
    pub fn event(&mut self, w: &mut MemWorld<ResHost>, event: u32) -> Res<()> {
        let Some((which, panel, list)) = self.open.as_ref().map(|o| (o.which, o.p.panel, o.list)) else { return Ok(()) };
        if event == gui_menu::EV_ACCEPT {
            if let Some((i, _)) = gui_menu::selected(w, list)? {
                self.activate(w, i)?;
            }
            return Ok(());
        }
        let fx = match which {
            DPanel::CreateItem => self.create.input(event, true, true),
            DPanel::CreateItemSub => self.sub.input(event, true, true),
            DPanel::LoadModule => self.modules.input(event, true, true),
            DPanel::PowersFeatsSkills => self.pfs.input(event, true, true),
        };
        self.apply(w, fx)?;
        if self.open.as_ref().is_some_and(|o| o.p.panel == panel) {
            w.tcall(gui_menu::F_PANEL_HANDLE_INPUT, panel, &[event, 1])?;
            w.reset_scratch();
        }
        Ok(())
    }

    pub fn frame(&mut self, _w: &mut MemWorld<ResHost>) -> Res<()> {
        Ok(())
    }
}

// --- the main menu's developer module list --------------------------------------------------------------------

/// The main menu's LB_MODULES as the developer warp opens it: one button per module name.
pub struct DevModules {
    pub list: u32,
    rows: Rows,
    pub names: Vec<String>,
    /// The controls hid (to show again on Back).
    pub hidden: Vec<u32>,
}

impl DevModules {
    /// The list filled and shown, the buttons hidden.
    pub fn open(w: &mut MemWorld<ResHost>, game: &Path, list: u32, hide: &[u32], panel: u32) -> Res<DevModules> {
        let names = dm::LoadModuleMenu::new(&module_places(game)).entries;
        let bytes: Vec<Vec<u8>> = names.iter().map(|t| t.clone().into_bytes()).collect();
        let mut rows = Rows::new(w, list, Class::Button, 0);
        rows.set(w, &bytes)?;
        // inline button: AddEvent 0x27 then 0x2d, the main menu as the target and the handler.
        w.extra.insert(dm::MAIN_MENU_HANDLER, handler_stand_in);
        for &c in &rows.rows[..bytes.len()] {
            for event in dm::Factory::MainMenu.events() {
                w.tcall(F_ADD_EVENT, c, &[event, panel, dm::MAIN_MENU_HANDLER])?;
            }
        }
        gui_menu::select(w, list, 0)?;
        gui_dialog_flag(w, list, true)?;
        for &c in hide {
            gui_dialog_flag(w, c, false)?;
        }
        Ok(DevModules { list, rows, names, hidden: hide.to_vec() })
    }

    /// Whether row `row`'s button has registered for the click (0x27): the press runs only through that registration.
    pub fn picked(&self, w: &mut MemWorld<ResHost>, row: usize) -> Res<bool> {
        let Some(&button) = self.rows.rows.get(row).filter(|_| row < self.names.len()) else { return Ok(false) };
        Ok(registered(w, button, dm::EVENT_CLICK)? == Some(dm::MAIN_MENU_HANDLER))
    }

    /// The Back events (0x28, 0x2e in mode 2): the list hidden, the buttons shown again.
    pub fn close(&self, w: &mut MemWorld<ResHost>) -> Res<()> {
        gui_dialog_flag(w, self.list, false)?;
        for &c in &self.hidden {
            gui_dialog_flag(w, c, true)?;
        }
        Ok(())
    }

    /// The controls of the rows, by tag.
    pub fn controls(&self) -> Controls {
        self.rows.rows[..self.names.len()].iter().enumerate().map(|(i, &r)| (format!("ROW{i}"), Class::Button, r)).collect()
    }
}

fn gui_dialog_flag(w: &mut MemWorld<ResHost>, c: u32, on: bool) -> Res<()> {
    w.wbits(c + control::FLAGS, control::VISIBLE, if on { control::VISIBLE } else { 0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The names of the screens, the switch and the ini key.
    #[test]
    fn the_screens_and_the_switch() {
        assert_eq!(screen_named("debugitems"), Some(Start::CreateItem));
        assert_eq!(screen_named("debugsub:5"), Some(Start::Sub(5)));
        assert_eq!(screen_named("debugsub"), Some(Start::Sub(0)));
        assert_eq!(screen_named("debugmodules"), Some(Start::LoadModule));
        assert_eq!(screen_named("debugpfs:feats"), Some(Start::Pfs(dm::Mode::Feats)));
        assert_eq!(screen_named("debugpfs"), Some(Start::Pfs(dm::Mode::Main)));
        assert_eq!(screen_named("mainmenu"), None);
        assert!(switch_on(true, ""));
        assert!(switch_on(false, "[Game Options]\nDebugMenus=1\n"));
        assert!(!switch_on(false, "[Game Options]\nDebugMenus=0\n"));
        assert!(!switch_on(false, "[Game Options]\nEnableCheats=1\n"));
        assert!(!switch_on(false, ""));
    }

    /// The viewer's creature: every call a line, the known spells and feats kept (so a prerequisite is added once).
    #[test]
    fn the_log_world_prints_each_call() {
        let mut w = LogWorld::default();
        w.acquire_item("g_w_blstrpstl001");
        w.add_feat(3);
        w.add_known_spell(0, 7);
        w.set_skill_rank(2, 4);
        w.warp("danm13");
        assert!(w.has_feat(3) && !w.has_feat(4) && w.can_cast(7) && !w.can_cast(8));
        assert_eq!(w.warped.as_deref(), Some("danm13"));
        assert_eq!(w.log.len(), 5);
        assert_eq!(w.log[0], "debugmenu: CreatureAcquireItem(player, \"g_w_blstrpstl001\")");
    }
}
