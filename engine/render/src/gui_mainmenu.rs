/// The scene's room, the model's animation and the camera node.
pub const SCENE_ROOM: &str = "gui3D_room";
pub const SCENE_ANIMATION: &str = "default";
pub const SCENE_CAMERA_HOOK: &str = "camerahook";
/// The field of view the camera is set to.
pub const SCENE_FOV: f32 = 22.726;
/// The client option that picks the model:.
pub const CREATURE_OPTION: u8 = 4;

/// The model of the 3D scene for the client option.
pub fn scene_model(option: u8) -> &'static str {
    match option {
        0 => "mainmenu01",
        1 => "mainmenu02",
        2 => "mainmenu03",
        3 => "mainmenu04",
        4 => "mainmenu05",
        _ => "mainmenu01",
    }
}

pub fn mods_text(enabled: bool) -> &'static str {
    if enabled { "Disable Mods Folder" } else { "Enable Mods Folder" }
}

/// (the button's flags' bit 0 set): the flag flips (`1 - (flag!= 0)`), the client's
/// mods refresh runs, the text follows and is set. Returns the new
/// flag and whether the handler acted.
pub fn toggle_mods(enabled: bool, button_flag: bool) -> (bool, bool) {
    if !button_flag {
        return (enabled, false);
    }
    (!enabled, true)
}

/// G_PC_LEVEL and G_PC_Align_Val as sets them when G_PC_LEVEL was not set.
pub const DEFAULT_PC_LEVEL: i32 = 12;
pub const DEFAULT_PC_ALIGN: i32 = 70;
/// The player id the load message goes to (0xfffffffd: all).
pub const ALL_PLAYERS: u32 = 0xffff_fffd;

/// The message sends ("%c%s.%s %s" with 's', "Module", "Load" and the module name).
pub fn module_load_message(module: &str) -> String {
    format!("{}{}.{} {}", 's', "Module", "Load", module)
}

/// CSWGuiMainMenu : 1 the menu, 2 the module list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mode(pub u32);

/// What the Back events do, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// PlayGuiSound(0).
    ClickSound,
    /// The buttons shown again, the module list hidden, the active control back on the buttons.
    ShowButtons,
}

impl Mode {
    /// : the list opens (when the panel's removal state is not 2 and the control exists).
    pub fn open_list(&mut self, panel_removed: bool, list_exists: bool) -> bool {
        // The panel's flag bits 8-9 are 2 (a removal in progress): nothing.
        if panel_removed || !list_exists {
            return false;
        }
        self.0 = 2;
        true
    }

    /// virtual method's events: 0x2d the click sound; 0x28 and 0x2e, in mode 2, the buttons again and
    /// mode 1. Nothing without a press. The panel's own handler follows in every case.
    pub fn input(&mut self, event: u32, pressed: bool) -> Vec<Effect> {
        if !pressed {
            return Vec::new();
        }
        match event {
            0x2d => vec![Effect::ClickSound],
            0x28 | 0x2e if self.0 == 2 => {
                self.0 = 1;
                vec![Effect::ShowButtons]
            }
            _ => Vec::new(),
        }
    }
}

/// Music waits for neither the gate nor the removal state: only the press.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gate {
    pub frames: i32,
    pub ready: bool,
    pub leaving: bool,
    pub removing: bool,
    pub cached: u32,
}

/// What the gated handlers do, in their order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GateEffect {
    /// CExoResMan::CacheResource of a sound group (type 0x270d; the standalone engine reads sounds when it plays them).
    Cache(&'static str),
    /// Load Game: CSWGuiSaveLoad for loading (0x1e44 bytes) made and AddPanel(2, 1).
    AddSaveLoad,
    /// Load Game, when the save and load panel stays up (its removal state is not 2): the menu's flags (bit 7 cleared
    /// bits 8-9 = 2, the menu being taken down) and.
    MenuTakenDown,
    MenuMusicFade,
    /// Movies: CSWGuiTitleMovies (0xce4 bytes) made and AddPanel(3, 1).
    AddTitleMovies,
    /// Exit in the module list mode: the menu's own input 0x2e (back) on a press.
    Back,
    /// Exit:, the quit request.
    Quit,
}

/// The HD0 sound groups Draw caches, one a frame.
pub const HD0_GROUPS: [&str; 3] = ["HD0:combat", "HD0:footsteps", "HD0:weapons"];

impl Gate {
    /// virtual method after CSWGuiPanel::Draw: the counter up to 5, then the flag set and, while the static
    /// count is below 3, one sound group cached.
    pub fn draw(&mut self) -> Option<GateEffect> {
        if self.frames < 5 {
            self.frames += 1;
            return None;
        }
        self.ready = true;
        let group = HD0_GROUPS.get(self.cached as usize).copied();
        if self.cached < 3 {
            self.cached += 1;
        }
        group.map(GateEffect::Cache)
    }

    /// The test New Game and Options make before anything: not being removed, and ready.
    pub fn open(&self) -> bool {
        !self.removing && self.ready
    }

    /// BTN_LOADGAME. `stays_up`: the save and load
    /// panel's removal state is not 2 after AddPanel.
    pub fn load_game(&mut self, pressed: bool, stays_up: bool) -> Vec<GateEffect> {
        if !self.open() {
            return Vec::new();
        }
        let mut out = vec![GateEffect::Cache("HD0:effects")];
        if pressed {
            self.leaving = true;
            out.push(GateEffect::AddSaveLoad);
            if stays_up {
                self.removing = true;
                out.push(GateEffect::MenuTakenDown);
            }
        }
        out
    }

    /// BTN_MOVIES.
    pub fn movies(&mut self, pressed: bool) -> Vec<GateEffect> {
        if !self.open() || !pressed {
            return Vec::new();
        }
        self.leaving = true;
        vec![GateEffect::MenuMusicFade, GateEffect::AddTitleMovies]
    }

    /// BTN_EXIT: ready, then in the module list mode the back input, else the quit request.
    /// It does not test the removal state.
    pub fn exit(&self, mode: Mode) -> Option<GateEffect> {
        if !self.ready {
            return None;
        }
        Some(if mode.0 == 2 { GateEffect::Back } else { GateEffect::Quit })
    }

    /// How many Draws the gate still needs before the buttons answer.
    pub fn draws_to_open(&self) -> usize {
        if self.ready { 0 } else { (6 - self.frames.clamp(0, 5)) as usize }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// : five Draws count, the sixth sets; from then one HD0 group a Draw (the static's 0, 1, 2), then
    /// none.
    #[test]
    fn the_buttons_wait_for_the_sixth_draw() {
        let mut g = Gate::default();
        assert_eq!(g.draws_to_open(), 6);
        for n in 1..=5 {
            assert_eq!(g.draw(), None);
            assert_eq!((g.frames, g.ready), (n, false));
        }
        assert_eq!(g.draws_to_open(), 1);
        assert!(!g.open() && g.exit(Mode(1)).is_none());
        assert!(g.load_game(true, true).is_empty() && g.movies(true).is_empty());
        assert_eq!(g.draw(), Some(GateEffect::Cache("HD0:combat")));
        assert!(g.ready && g.open() && g.draws_to_open() == 0);
        assert_eq!(g.draw(), Some(GateEffect::Cache("HD0:footsteps")));
        assert_eq!(g.draw(), Some(GateEffect::Cache("HD0:weapons")));
        assert_eq!(g.draw(), None);
        assert_eq!((g.frames, g.cached), (5, 3));
    }

    /// : the effects cache on any event once open; on the press the leave flag, the save and load screen
    /// and, when it stays up, the menu taken down (after which nothing more answers).
    #[test]
    fn load_game_caches_then_adds_the_save_screen_and_takes_the_menu_down() {
        let mut g = Gate { ready: true, ..Gate::default() };
        assert_eq!(g.load_game(false, true), [GateEffect::Cache("HD0:effects")]);
        assert!(!g.leaving);
        let mut h = g.clone();
        assert_eq!(h.load_game(true, false), [GateEffect::Cache("HD0:effects"), GateEffect::AddSaveLoad]);
        assert!(h.leaving && !h.removing);
        assert_eq!(g.load_game(true, true), [GateEffect::Cache("HD0:effects"), GateEffect::AddSaveLoad, GateEffect::MenuTakenDown]);
        assert!(g.leaving && g.removing);
        assert!(g.load_game(true, true).is_empty() && g.movies(true).is_empty() && !g.open());
    }

    /// : on the press, once open: the menu music faded, the leave flag, the Movies screen at layer 3.
    #[test]
    fn movies_fades_the_music_and_adds_its_screen() {
        let mut g = Gate { ready: true, ..Gate::default() };
        assert!(g.movies(false).is_empty() && !g.leaving);
        assert_eq!(g.movies(true), [GateEffect::MenuMusicFade, GateEffect::AddTitleMovies]);
        assert!(g.leaving);
    }

    /// : ready, then mode 2's back or the quit; the removal state is not tested.
    #[test]
    fn exit_backs_out_of_the_module_list_or_quits() {
        let g = Gate { ready: true, removing: true, ..Gate::default() };
        assert_eq!(g.exit(Mode(1)), Some(GateEffect::Quit));
        assert_eq!(g.exit(Mode(2)), Some(GateEffect::Back));
        assert_eq!(Gate::default().exit(Mode(1)), None);
    }

    /// switch on the option byte.
    #[test]
    fn the_scene_model_follows_the_option() {
        let names: Vec<&str> = (0..=5).map(scene_model).collect();
        assert_eq!(names, ["mainmenu01", "mainmenu02", "mainmenu03", "mainmenu04", "mainmenu05", "mainmenu01"]);
        assert_eq!(scene_model(255), "mainmenu01");
        assert_eq!(scene_model(CREATURE_OPTION), "mainmenu05");
        assert_eq!(SCENE_FOV.to_bits(), f32::from_bits(0x41b5ced9).to_bits());
    }

    /// two texts.
    #[test]
    fn the_mods_button_text() {
        assert_eq!(mods_text(false), "Enable Mods Folder");
        assert_eq!(mods_text(true), "Disable Mods Folder");
    }

    /// : it acts only when the button's flag bit 0 is set; the flag flips.
    #[test]
    fn the_mods_toggle_flips_on_the_flag() {
        assert_eq!(toggle_mods(false, true), (true, true));
        assert_eq!(toggle_mods(true, true), (false, true));
        assert_eq!(toggle_mods(true, false), (true, false));
    }

    /// : "%c%s.%s %s", and the defaults of the two globals.
    #[test]
    fn the_module_load_message() {
        assert_eq!(module_load_message("101PER"), "sModule.Load 101PER");
        assert_eq!((DEFAULT_PC_LEVEL, DEFAULT_PC_ALIGN, ALL_PLAYERS), (12, 70, u32::MAX - 2));
    }

    #[test]
    fn the_module_list_mode_and_its_back_events() {
        let mut m = Mode(1);
        assert!(!m.open_list(true, true) && !m.open_list(false, false));
        assert_eq!(m, Mode(1));
        assert!(m.open_list(false, true));
        assert_eq!(m, Mode(2));
        assert!(m.input(0x28, false).is_empty());
        assert_eq!(m.input(0x2d, true), [Effect::ClickSound]);
        assert_eq!(m, Mode(2));
        assert_eq!(m.input(0x2e, true), [Effect::ShowButtons]);
        assert_eq!(m, Mode(1));
        // In mode 1 the back events do nothing here.
        assert!(m.input(0x28, true).is_empty());
    }
}
