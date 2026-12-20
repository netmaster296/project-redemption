use crate::ingame_object::{Class, Manager};

/// The eight screens' classes, by index: what UpdateCreatedInGameGUI makes with the manager
/// . `FactoryHost::keep_screens` is : the screens are kept built and their panels taken
/// out of the manager by hand; when it is 0 UpdateCreatedInGameGUI destroys a screen the menu leaves.
pub const SCREEN_CLASSES: [Class; 8] = [Class::Equip, Class::Inventory, Class::Character, Class::Abilities, Class::PartySelection, Class::Journal, Class::Map, Class::Options];

/// The invalid object (the owner `k_pend_screenchg` runs on).
pub const INVALID: u32 = 0x7f00_0000;

/// The layers `AddPanel` takes (its second argument).
pub mod layer {
    /// The pause panel and the modal screens' first layer.
    pub const BASE: u32 = 1;
    /// A menu screen.
    pub const SCREEN: u32 = 2;
    /// The galaxy map's dialogue-like panels.
    pub const OVER: u32 = 3;
    /// The HUD and its companions.
    pub const HUD: u32 = 4;
}

/// What the object asks of the GUI manager, the client app, the server and the script VM. The panels' own memory
/// is read and written through [`GuiHost::read32`] and [`GuiHost::write32`] where the engine does it inline.
pub trait GuiHost: crate::ingame_object::FactoryHost {
    /// `CMFCVisualManagerBitmapCache::IsCached(manager, panel)`: the panel is in the manager's list.
    fn is_cached(&mut self, panel: u32) -> bool;
    /// `CSWGuiManager::AddPanel(panel, layer, 1)`.
    fn add_panel(&mut self, panel: u32, layer: u32);
    /// `CSWGuiManager::RemovePanel(panel)`.
    fn remove_panel(&mut self, panel: u32);
    /// `CSWGuiManager::SendPanelToBack(panel)`.
    fn send_panel_to_back(&mut self, panel: u32);
    /// `CSWGuiManager::PopModalPanel`.
    fn pop_modal_panel(&mut self);
    /// `CSWGuiPanel::setToDestroy_(panel)`: the panel's flags marked for the manager's next sweep.
    fn set_to_destroy(&mut self, panel: u32);
    /// `CSWGuiManager::PlayGuiSound(id)`.
    fn play_gui_sound(&mut self, id: u32);
    /// The panel's dispatch table (HandleInputEvent) called with `(event, 1)`.
    fn panel_input(&mut self, panel: u32, event: u32);
    /// `CClientExoApp::SetInputClass(class, 1)`.
    fn set_input_class(&mut self, class: u32);
    /// `CClientExoApp::GetPausedByCombat`.
    fn paused_by_combat(&mut self) -> bool;
    /// `CClientExoApp::SetPausedByCombat(on, 0, flag)`.
    fn set_paused_by_combat(&mut self, on: bool, flag: u32);
    /// `CClientExoApp::GetMiniGame != 0`.
    fn mini_game(&mut self) -> bool;
    /// `CSWCMessage::SendPlayerToServerInput_TogglePauseRequest`.
    fn toggle_pause_request(&mut self);
    /// (`CClientExoAppInternal::IndicateObject`).
    fn indicate_object(&mut self);
    /// : the input-state wrapper the screens call with 4 on opening and 0 on closing.
    fn input_state(&mut self, a: u32);
    /// The script VM's run of `name` on `object`.
    fn run_script(&mut self, name: &str, object: u32);
    /// The script VM exists, which `k_pend_screenchg` is guarded by.
    fn have_vm(&mut self) -> bool;
    /// : the menu's pending selection cleared.
    fn clear_menu_selection(&mut self);
    fn bark_pause(&mut self, bubble: u32);
    /// on the bark bubble: its sound resumed and its panel put back on layer 4.
    fn bark_resume(&mut self, bubble: u32);
    /// `CSWGuiBarkBubble::SetBark(object, text, resref, flag)` on the bubble.
    fn set_bark(&mut self, object: u32, text: &[u8], resref: &str, flag: u32);
    /// `CSWGuiInGameMenu::SetActiveControlID(screen, flag)`.
    fn set_active_control(&mut self, screen: i32, flag: u32);
    /// The player's creature can level up (`CSWSCreatureStats::CanLevelUp`); None: no player creature.
    fn can_level_up(&mut self) -> Option<bool>;
    /// (the HUD's implants refresh) when the HUD panel exists, run by [`InGameGui::hide_sw_in_game_gui`].
    fn hud_refresh(&mut self);
    /// `CSWGuiTimingPanel`'s : the timing panel's kind set (the 0x30 message's byte).
    fn timing_kind(&mut self, kind: u8);
    /// The manager's (a modal panel is up), which refuses to hide the menu over.
    fn modal_up(&mut self) -> bool;
    /// on the party table, which the galaxy map's opening calls before its panel is added.
    fn galaxy_party_table(&mut self, arg: u32);
    /// (the timing panel is suppressed).
    fn suppress_timing(&mut self) -> bool;
    /// A dword (a float's bits) of a panel's or another object's memory, and a byte.
    fn read32(&mut self, at: u32) -> u32;
    fn read8(&mut self, at: u32) -> u8;
    /// A dword written into a panel's memory where the engine writes it inline.
    fn write32(&mut self, at: u32, value: u32);
    /// `CSWGuiCreateItemSubMenu::LoadItems(arg)` on the panel.
    fn load_items(&mut self, panel: u32, arg: u32);
    /// on the panel (after the item sub-menu's hide).
    fn item_menu_closed(&mut self, panel: u32);
    fn character_blocked(&mut self) -> bool;
    /// on the character screen.
    fn character_setup(&mut self, panel: u32, arg: u32);
    /// The party table's (`CServerExoApp::GetPartyTable`).
    fn party_table_118(&mut self) -> i32;
    /// The player creature's area's (GetPlayerCreatureId, GetCreatureByGameObjectID, CSWSObject::GetArea):
    /// None without a creature or an area.
    fn player_area_2dc(&mut self) -> Option<u32>;
    /// `CExoString::operator=(CExoString const &)` at `at` (a panel's string) with the text.
    fn assign_string(&mut self, at: u32, text: &[u8]);
    /// on the party selection.
    fn party_selection_setup(&mut self, panel: u32, a: u32, b: u32);
    /// `CClientExoApp::GetSWParty`'s count (its first dword), None without a party.
    fn sw_party_count(&mut self) -> Option<i32>;
    /// `CClientExoApp::GetPlayerCreature` and `CSWCCreature::GetServerCreature`: the server creature or 0.
    fn player_server_creature(&mut self) -> u32;
    fn server_area_2f8(&mut self) -> Option<u32>;
    /// `CClientExoApp::GetAreaNotReadyToDisplay`.
    fn area_not_ready(&mut self) -> bool;
    /// The creature's virtual method and virtual method(0) (a short).
    fn creature_vf94(&mut self, creature: u32) -> u32;
    fn creature_vf9c(&mut self, creature: u32) -> i16;
    /// on the solo-mode query.
    fn solo_query_setup(&mut self, panel: u32, arg: u32);
    /// `CServerExoApp::GetItemByGameObjectID(id) != 0`.
    fn item_exists(&mut self, id: u32) -> bool;
    /// on the demo screen (the CResRef made from the CExoString's text).
    fn demo_movie(&mut self, panel: u32, resref: &[u8]);
    /// `CSWGuiInGameAreaTransition::SetTransitionObject(id, &position)` on the prompt.
    fn set_transition_object(&mut self, panel: u32, id: u32, position: [f32; 3]);
    /// `CClientExoApp::GetClientOptions`'s (the option bits).
    fn option_bits(&mut self) -> u32;
    fn tutorial_wanted(&mut self, panel: u32, id: u8) -> u32;
    fn tutorial_shown(&mut self, panel: u32, id: u8) -> u32;
    /// on the tutorial box.
    fn tutorial_setup(&mut self, panel: u32, a: u32, b: u32, c: u32);
    /// `CClientExoApp::GetPlayerCreature` (0: none).
    fn player_creature(&mut self) -> u32;
    /// `CClientExoApp::GetModule`'s (the camera object; None without a module).
    fn module_camera(&mut self) -> Option<u32>;
    /// The camera object's virtual method (its position) and 0x24 (its orientation, w x y z).
    fn camera_position(&mut self, camera: u32) -> [f32; 3];
    fn camera_orientation(&mut self, camera: u32) -> [f32; 4];
    fn input_ready(&mut self) -> bool;
    fn input_active(&mut self) -> u32;
    fn input_set_active(&mut self, on: u32);
    fn input_clear_events(&mut self);
    /// and its +8 (the server app) not 0.
    fn server_app_up(&mut self) -> bool;
    /// operator new(size).
    fn alloc(&mut self, size: u32) -> u32;
    fn hud_populate(&mut self, hud: u32);
    fn hud_initialize_map(&mut self, hud: u32);
    fn hud_combat_message(&mut self, hud: u32, message: u32);
    fn hud_flash(&mut self, hud: u32, on: u8);
    fn hud_sync_a(&mut self, hud: u32, a: u32, b: u32);
    fn hud_sync_c(&mut self, hud: u32, a: u32, b: u32, c: u32, d: f32);
    fn hud_sync_b(&mut self, hud: u32);
    fn hud_sync_d(&mut self, hud: u32, a: u32);
    /// on the in-game menu.
    fn menu_sync_state(&mut self, menu: u32, a: u32);
    fn message_array_call(&mut self, function: u32, on: u32, array: u32, count: u32);
    fn screen_refresh(&mut self, function: u32, panel: u32);
    /// `GetSWGuiManager`'s `IsCached(panel)`.
    fn app_cached(&mut self, panel: u32) -> bool;
    /// `CSWGuiManager::AddPanel(panel, layer, 1)` on `GetSWGuiManager`'s answer.
    fn app_add_panel(&mut self, panel: u32, layer: u32);
    /// The panel's dispatch table.
    fn panel_vf84(&mut self, panel: u32);
}

/// One placeable camera.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlaceableCamera {
    pub id: u32,
    pub position: [u32; 3],
    pub orientation: [u32; 4],
    pub rest: [u32; 4],
}

/// How many placeable cameras the object takes (InitializePlaceableCameras: below 0x47).
pub const MAX_CAMERAS: i32 = 0x47;

/// CGuiInGame (the parts this file holds).
#[derive(Clone, Debug)]
pub struct InGameGui {
    pub compass: u32,
    pub created: bool,
    pub menu: u32,
    pub screens: [u32; 8],
    pub screen: i32,
    pub open: bool,
    pub status: i32,
    pub manager: u32,
    pub dialog_panel: u32,
    pub cinematic: u32,
    pub computer: u32,
    pub blackened: u32,
    pub bark: u32,
    pub p50: u32,
    pub p58: u32,
    pub p5c: u32,
    pub p70: u32,
    pub p74: u32,
    pub popups: [u32; 5],
    pub letterbox: [u32; 3],
    pub fade: u32,
    pub messages: u32,
    pub store: u32,
    pub timing: u32,
    pub galaxy_map: u32,
    pub p88: u32,
    pub p8c: u32,
    pub p90: u32,
    pub hud: u32,
    pub area_transition: u32,
    pub death: u32,
    pub skill_info: u32,
    pub pause_panel: u32,
    pub summary: u32,
    pub demo: u32,
    pub summary_pending: u32,
    pub dialog_state: u32,
    pub unpauseable: i32,
    pub input_held: u32,
    pub paused_before: bool,
    pub message_arrays: [u32; 3],
    pub message_counts: [u32; 3],
    pub f12c: u32,
    pub talkers: [u32; 2],
    pub camera_flags: [u32; 2],
    pub timing_on: u32,
    pub timing_shown: bool,
    pub tutorial_seen: [u8; 0x21],
    pub camera_animation_pending: u32,
    pub camera_animation_start: u32,
    pub input_before: u32,
    pub transition_position: [f32; 3],
    pub transition_object: u32,
    /// : SetFadeUntilScript.
    pub fade_until_script: bool,
    /// : the camera count; the cameras are in `cameras`.
    pub camera_count: i32,
    pub cameras: Vec<PlaceableCamera>,
}

impl Default for InGameGui {
    /// Every handle 0 and the object built (`created`), for the tests; the standalone's object comes from
    /// [`InGameGui::constructed`] (the constructor's values).
    fn default() -> InGameGui {
        InGameGui {
            compass: 1,
            created: true,
            menu: 0,
            screens: [0; 8],
            screen: 0,
            open: false,
            status: 0,
            manager: 0,
            dialog_panel: 0,
            cinematic: 0,
            computer: 0,
            blackened: 0,
            bark: 0,
            p50: 0,
            p58: 0,
            p5c: 0,
            p70: 0,
            p74: 0,
            popups: [0; 5],
            letterbox: [0; 3],
            fade: 0,
            messages: 0,
            store: 0,
            timing: 0,
            galaxy_map: 0,
            p88: 0,
            p8c: 0,
            p90: 0,
            hud: 0,
            area_transition: 0,
            death: 0,
            skill_info: 0,
            pause_panel: 0,
            summary: 0,
            demo: 0,
            summary_pending: 0,
            dialog_state: 0,
            unpauseable: 0,
            input_held: 0,
            paused_before: false,
            message_arrays: [0; 3],
            message_counts: [0; 3],
            f12c: 0,
            talkers: [INVALID; 2],
            camera_flags: [0; 2],
            timing_on: 0,
            timing_shown: false,
            tutorial_seen: [0; 0x21],
            camera_animation_pending: 0,
            camera_animation_start: 0,
            input_before: 0,
            transition_position: [0.0; 3],
            transition_object: INVALID,
            fade_until_script: false,
            camera_count: 0,
            cameras: vec![PlaceableCamera::default(); MAX_CAMERAS as usize],
        }
    }
}

impl InGameGui {
    /// The menu screen's panel the offsets + 4 * screen name.
    fn screen_panel(&self) -> u32 {
        self.screens.get(self.screen as usize).copied().unwrap_or(0)
    }

    /// CGuiInGame::SetSWGuiStatus. `status` is the request: 1 sets the HUD status unless the menu is over
    /// a paused game (3), 2 sets the menu status, 3 the paused one unless the menu status holds, 4 the HUD status
    /// unless the menu holds it. A request outside 1..=4 does nothing at all. The HUD and the timing panel
    /// go up with status 1 and the HUD comes down with the others; `destroy_timing` (the game's second
    /// argument) also marks the timing panel for destruction.
    pub fn set_sw_gui_status(&mut self, host: &mut dyn GuiHost, status: i32, destroy_timing: bool) {
        match status {
            1 => {
                if self.status != 3 {
                    self.status = 1;
                }
            }
            2 => self.status = 2,
            3 => {
                if self.status != 2 {
                    self.status = 3;
                }
            }
            4 => {
                if self.status != 2 {
                    self.status = 1;
                }
            }
            _ => return,
        }
        if !self.created {
            return;
        }
        if self.status == 1 {
            if !host.is_cached(self.hud) {
                host.add_panel(self.hud, layer::HUD);
                host.send_panel_to_back(self.hud);
            }
            if self.timing_shown && self.timing != 0 && !host.is_cached(self.timing) {
                host.add_panel(self.timing, layer::HUD);
                host.send_panel_to_back(self.timing);
            }
        } else {
            if host.is_cached(self.hud) {
                host.remove_panel(self.hud);
            }
            if destroy_timing && host.is_cached(self.timing) {
                host.set_to_destroy(self.timing);
            }
        }
    }

    /// The `k_pend_screenchg` script the screen changes run, when the VM is there.
    fn pend_screen_change(&self, host: &mut dyn GuiHost) {
        if host.have_vm() {
            host.run_script("k_pend_screenchg", INVALID);
        }
    }

    /// UpdateCreatedInGameGUI: unless the screens are
    /// kept built (`keep_screens`), and the two differ, the dropped screen's panel is marked for destruction inline
    /// and forgotten, and the made one is built if there is
    /// none. Both may be -1: nothing dropped, and for the made one the engine reads - 4 (the menu, +8) and
    /// were it 0, would store an uninitialised local there (its switch has no case for -1); the factory always
    /// makes the menu, so the game never sees that, and nothing is made here.
    pub fn update_created(&mut self, host: &mut dyn GuiHost, drop: i32, make: i32) {
        if host.keep_screens() || drop == make {
            return;
        }
        if drop != -1 && self.screens.get(drop as usize).is_some_and(|p| *p != 0) {
            mark_destroyed(host, self.screens[drop as usize]);
            self.screens[drop as usize] = 0;
        }
        if let Some(slot) = self.screens.get_mut(make as usize)
            && *slot == 0
        {
            *slot = host.new_panel(SCREEN_CLASSES[make as usize], Manager::Held(self.manager));
        }
    }

    /// CGuiInGame::ShowSWInGameGui: returns whether the menu is up
    /// . The app and the manager must be there. The order is the game's: the menu's selection cleared
    /// the indicator reset, status 3, the `k_sup_guiopen` script, the screen (the asked one
    /// when it is 0..=7, else the character screen's level-up case: screen 2 when the player can level up, else the
    /// last one), the screens made, the menu and the screen added, the menu's active control, the open flag, the
    /// pause request (unless the timing flag holds the pause already), the bark bubble paused, `k_pend_screenchg`
    /// and the sound.
    pub fn show_sw_in_game_gui(&mut self, host: &mut dyn GuiHost, which: i32) -> bool {
        if !self.created {
            return self.open;
        }
        host.clear_menu_selection();
        host.input_state(4);
        host.indicate_object();
        self.set_sw_gui_status(host, 3, true);
        host.run_script("k_sup_guiopen", 0);
        if !(0..=7).contains(&which) {
            if host.can_level_up() == Some(true) {
                self.screen = 2;
            }
        } else {
            self.screen = which;
        }
        self.update_created(host, -1, self.screen);
        host.add_panel(self.menu, 0);
        let panel = self.screen_panel();
        host.add_panel(panel, layer::SCREEN);
        host.send_panel_to_back(panel);
        host.set_active_control(self.screen, 0);
        self.open = true;
        if self.timing_on == 0 {
            host.toggle_pause_request();
        }
        self.pause_bark(host);
        self.pend_screen_change(host);
        host.play_gui_sound(4);
        self.open
    }

    /// (hide the menu; `keep_timing` is its argument): false when the object is not built or a modal
    /// panel is up. The order: the HUD refresh when the in-game GUI's
    /// HUD exists, status 4, the menu and (unless the screens are kept) the screen removed, the open flag cleared
    /// UpdateCreatedInGameGUI(screen, -1), then the pause request, or with the timing flag held and no
    /// `keep_timing` and the timing panel suppressed off, the timing panel put back; the timing panel marked for
    /// destruction when `keep_timing`; the bark bubble resumed, sound 5,.
    pub fn hide_sw_in_game_gui(&mut self, host: &mut dyn GuiHost, keep_timing: bool) -> bool {
        if !self.created {
            return false;
        }
        if self.hud != 0 {
            host.hud_refresh();
        }
        if host.modal_up() {
            return false;
        }
        self.set_sw_gui_status(host, 4, true);
        host.remove_panel(self.menu);
        if host.keep_screens() {
            host.remove_panel(self.screen_panel());
        }
        self.open = false;
        let screen = self.screen;
        self.update_created(host, screen, -1);
        if self.timing_on == 0 {
            host.toggle_pause_request();
        } else if !keep_timing && !host.suppress_timing() && !host.is_cached(self.timing) {
            host.add_panel(self.timing, layer::HUD);
            host.send_panel_to_back(self.timing);
        }
        if keep_timing && host.is_cached(self.timing) {
            host.set_to_destroy(self.timing);
        }
        self.resume_bark(host);
        host.play_gui_sound(5);
        host.input_state(0);
        true
    }

    pub fn next_screen(&mut self, host: &mut dyn GuiHost) {
        if !self.created {
            return;
        }
        if host.keep_screens() && self.open {
            host.remove_panel(self.screen_panel());
        }
        let old = self.screen;
        self.screen += 1;
        if self.screen > 7 {
            self.screen = 0;
        }
        let make = if self.open { self.screen } else { -1 };
        self.update_created(host, old, make);
        self.show_new_screen(host);
    }

    /// (the previous screen; wraps from 0 to 7).
    pub fn previous_screen(&mut self, host: &mut dyn GuiHost) {
        if !self.created {
            return;
        }
        if host.keep_screens() && self.open {
            host.remove_panel(self.screen_panel());
        }
        let old = self.screen;
        self.screen -= 1;
        if self.screen < 0 {
            self.screen = 7;
        }
        let make = if self.open { self.screen } else { -1 };
        self.update_created(host, old, make);
        self.show_new_screen(host);
    }

    /// (the screen `to`): only when it is 0..=7, not the one up and the object built. The old panel
    /// is removed first and UpdateCreatedInGameGUI runs before the index changes.
    pub fn switch_screen(&mut self, host: &mut dyn GuiHost, to: i32) {
        if !(0..8).contains(&to) || to == self.screen || !self.created {
            return;
        }
        if host.keep_screens() && self.open {
            host.remove_panel(self.screen_panel());
        }
        let make = if self.open { to } else { -1 };
        let old = self.screen;
        self.update_created(host, old, make);
        self.screen = to;
        self.show_new_screen(host);
    }

    /// The tail the three share when the menu is up: the new screen added on layer 2, sent to back, its tab
    /// activated with flag 1, and `k_pend_screenchg` when the VM is there.
    fn show_new_screen(&mut self, host: &mut dyn GuiHost) {
        if self.open {
            let panel = self.screen_panel();
            host.add_panel(panel, layer::SCREEN);
            host.send_panel_to_back(panel);
            host.set_active_control(self.screen, 1);
            self.pend_screen_change(host);
        }
    }

    /// CGuiInGame::ShowBarkBubble: the bubble set and added on layer 4 when the object is built.
    pub fn show_bark_bubble(&mut self, host: &mut dyn GuiHost, object: u32, text: &[u8], resref: &str, flag: u32) {
        if self.created {
            host.set_bark(object, text, resref, flag);
            host.add_panel(self.bark, layer::HUD);
        }
    }

    /// (a modal screen that pauses): the pause panel added on layer 1 if it exists and, with the
    /// app up, GetPausedByCombat kept and SetPausedByCombat(1, 0, 1) if the game was not paused.
    pub fn pause_for_modal(&mut self, host: &mut dyn GuiHost, app_up: bool) {
        if self.pause_panel != 0 {
            host.add_panel(self.pause_panel, layer::BASE);
        }
        if app_up {
            self.paused_before = host.paused_by_combat();
            if !self.paused_before {
                host.set_paused_by_combat(true, 1);
            }
        }
    }

    pub fn show_p58(&mut self, host: &mut dyn GuiHost) {
        if self.created {
            host.add_panel(self.p58, layer::BASE);
            host.set_input_class(2);
        }
    }

    fn hide_modal(&mut self, host: &mut dyn GuiHost, panel: u32) -> bool {
        if !self.created || !host.is_cached(panel) {
            return false;
        }
        host.pop_modal_panel();
        host.remove_panel(panel);
        let class = if host.mini_game() { 1 } else { 0 };
        host.set_input_class(class);
        true
    }

    pub fn hide_p58(&mut self, host: &mut dyn GuiHost) {
        let p = self.p58;
        self.hide_modal(host, p);
    }

    /// : its items loaded
    /// (`CSWGuiCreateItemSubMenu::LoadItems(arg)`), the panel added on layer 1, input class 2.
    pub fn show_p5c(&mut self, host: &mut dyn GuiHost, arg: u32) {
        if self.created {
            host.load_items(self.p5c, arg);
            host.add_panel(self.p5c, layer::BASE);
            host.set_input_class(2);
        }
    }

    pub fn hide_p5c(&mut self, host: &mut dyn GuiHost) -> bool {
        let p = self.p5c;
        let ran = self.hide_modal(host, p);
        if ran {
            host.item_menu_closed(p);
        }
        ran
    }

    pub fn hide_p70(&mut self, host: &mut dyn GuiHost) {
        let p = self.p70;
        self.hide_modal(host, p);
    }

    pub fn hide_p74(&mut self, host: &mut dyn GuiHost) {
        let p = self.p74;
        self.hide_modal(host, p);
    }

    /// : when it is in the manager the modal is popped and it is removed
    /// the input class is 2 if the panel's is 1, else 0 (`mode` is that field).
    pub fn hide_p50(&mut self, host: &mut dyn GuiHost, mode: u32) {
        if !self.created || !host.is_cached(self.p50) {
            return;
        }
        host.pop_modal_panel();
        host.remove_panel(self.p50);
        host.set_input_class(if mode == 1 { 2 } else { 0 });
    }

    pub fn remove_gui_popups(&mut self, host: &mut dyn GuiHost) {
        for i in [2usize, 4, 1, 0, 3] {
            let p = self.popups[i];
            if host.is_cached(p) {
                host.panel_input(p, 0x28);
            }
        }
    }

    pub fn set_timing(&mut self, host: &mut dyn GuiHost, on: u32, kind: u8) {
        if !self.created {
            return;
        }
        if on == 0 {
            if self.timing != 0 && host.is_cached(self.timing) {
                host.set_to_destroy(self.timing);
            }
            self.timing_shown = false;
        } else {
            let shows = matches!(kind, 1 | 4 | 5 | 7 | 8 | 9 | 10 | 11);
            if shows {
                if self.timing != 0 {
                    host.timing_kind(kind);
                }
                if self.status == 1 || host.mini_game() {
                    if self.timing != 0 && !host.is_cached(self.timing) && !host.suppress_timing() {
                        host.add_panel(self.timing, layer::HUD);
                    }
                } else if self.timing != 0 && host.is_cached(self.timing) {
                    host.set_to_destroy(self.timing);
                }
            }
            self.timing_shown = shows;
        }
        self.timing_on = on;
    }

    /// CGuiInGame::SetGlobalUnpauseableState: 1 counts up, anything else down to 0.
    pub fn set_global_unpauseable_state(&mut self, on: i32) {
        if on == 1 {
            self.unpauseable += 1;
        } else if self.unpauseable != 0 {
            self.unpauseable -= 1;
        }
    }

    /// CGuiInGame::InitializePlaceableCameras: the count is kept when it is below 0x47.
    pub fn initialize_placeable_cameras(&mut self, count: i32) -> bool {
        if count < MAX_CAMERAS {
            self.camera_count = count;
        }
        count < MAX_CAMERAS
    }

    pub fn set_placeable_camera(&mut self, index: i32, cam: PlaceableCamera) {
        if index < self.camera_count && (0..MAX_CAMERAS).contains(&index) {
            let rest = cam.rest.map(|w| quiet(f32::from_bits(w)).to_bits());
            self.cameras[index as usize] = PlaceableCamera { rest, ..cam };
        }
    }

    /// CGuiInGame::GetPlaceableCamera: none when the count is below the index (the engine compares count <
    /// index, so an index equal to the count answers the address just past the last camera: here the slot, which
    /// the area never asks for).
    pub fn placeable_camera(&self, index: i32) -> Option<&PlaceableCamera> {
        if self.camera_count < index || !(0..MAX_CAMERAS).contains(&index) {
            None
        } else {
            self.cameras.get(index as usize)
        }
    }

    pub fn show_galaxy_map(&mut self, host: &mut dyn GuiHost, arg: u32) {
        if !self.created || self.open || self.dialog_state != 0 {
            return;
        }
        if !host.paused_by_combat() {
            host.set_paused_by_combat(true, 0);
        }
        host.indicate_object();
        host.input_state(4);
        self.set_sw_gui_status(host, 3, true);
        host.set_bark(INVALID, b"", "", 0);
        host.set_input_class(2);
        if self.galaxy_map == 0 {
            self.galaxy_map = host.new_panel(Class::GalaxyMap, Manager::Held(self.manager));
        }
        host.galaxy_party_table(arg);
        host.add_panel(self.galaxy_map, layer::SCREEN);
        host.play_gui_sound(4);
    }

    /// CGuiInGame::HideGalaxyMapGui: the pause standalone, status 4, input class 0, the panel removed and
    /// unless the screens are kept, deleted and forgotten; sound 5
    /// and.
    pub fn hide_galaxy_map(&mut self, host: &mut dyn GuiHost) -> Option<u32> {
        if !self.created {
            return None;
        }
        if host.paused_by_combat() {
            host.set_paused_by_combat(false, 0);
        }
        self.set_sw_gui_status(host, 4, true);
        host.set_input_class(0);
        host.remove_panel(self.galaxy_map);
        let mut freed = None;
        if !host.keep_screens() {
            if self.galaxy_map != 0 {
                host.delete_panel(self.galaxy_map);
                freed = Some(self.galaxy_map);
            }
            self.galaxy_map = 0;
        }
        host.play_gui_sound(5);
        host.input_state(0);
        freed
    }
}

/// vector_magnitude's answer under which UpdateAreaTransitionGUI leaves the prompt alone (the double at :
/// 1e-4 as a float).
pub const TRANSITION_STILL: f64 = 9.999_999_747_378_752e-5;
pub const FADE_SHOWING: f64 = 0.009_999_999_776_482_582;
/// three callees (each on its argument with an array and its count).
pub const MESSAGE_ARRAY_CALLS: [u32; 3] = [0x0075_8e30, 0x0075_92f0, 0x0075_9820];
pub const ABILITIES_REFRESH: u32 = 0x008a_5f30;
pub const INVENTORY_REFRESH: u32 = 0x008a_7ba0;

/// The panel flags the engine writes inline to mark a panel for the manager's sweep (0x80 cleared, then the
/// 0x300 bits set to 0x200), as and the other closers do.
pub fn mark_destroyed(host: &mut dyn GuiHost, panel: u32) {
    let flags = host.read32(panel + 0x48) & 0xffff_ff7f;
    host.write32(panel + 0x48, flags);
    let flags = host.read32(panel + 0x48) & 0xffff_fcff | 0x200;
    host.write32(panel + 0x48, flags);
}

/// A float copied through the x87 (`fld`/`fstp`): a signalling NaN comes out quiet.
pub fn quiet(v: f32) -> f32 {
    if v.is_nan() { f32::from_bits(v.to_bits() | 0x0040_0000) } else { v }
}

impl InGameGui {
    /// The pause request the modal screens send unless the 0x30 message holds the pause.
    fn request_pause(&self, host: &mut dyn GuiHost) {
        if self.timing_on == 0 {
            host.toggle_pause_request();
        }
    }

    /// CSWGuiBarkBubble::Pause: the bubble's sound paused.
    pub fn pause_bark(&self, host: &mut dyn GuiHost) {
        host.bark_pause(self.bark);
    }

    pub fn resume_bark(&self, host: &mut dyn GuiHost) {
        host.bark_resume(self.bark);
    }

    pub fn show_character(&mut self, host: &mut dyn GuiHost, level_up: u32) -> u32 {
        if !self.created || self.f12c == 0 {
            return 0;
        }
        if level_up == 0 {
            if host.character_blocked() {
                return 0;
            }
        } else {
            self.request_pause(host);
            host.input_state(4);
        }
        if self.screens[2] == 0 {
            self.screens[2] = host.new_panel(Class::Character, Manager::Held(self.manager));
        }
        host.character_setup(self.screens[2], level_up);
        host.set_input_class(2);
        1
    }

    pub fn show_party_selection(&mut self, host: &mut dyn GuiHost, script: &[u8], forced: u32, a: u32, b: u32, extra: u32) {
        if !self.created || host.party_table_118() != -1 {
            return;
        }
        let Some(flag) = host.player_area_2dc() else { return };
        if flag != 0 && forced == 0 {
            return;
        }
        if host.is_cached(self.screens[4]) {
            return;
        }
        if forced != 0 {
            self.request_pause(host);
            host.play_gui_sound(4);
            host.input_state(4);
        }
        if self.screens[4] == 0 {
            self.screens[4] = host.new_panel(Class::PartySelection, Manager::Held(self.manager));
        }
        let p = self.screens[4];
        host.assign_string(p + 0x7c, script);
        host.write32(p + 0x74, forced);
        host.party_selection_setup(p, a, b);
        host.write32(p + 0x78, extra);
        host.write32(p + 0x68, 0);
        host.add_panel(p, layer::OVER);
        host.set_input_class(2);
    }

    pub fn show_solo_query(&mut self, host: &mut dyn GuiHost, arg: u32) {
        if !self.created || self.manager == 0 || self.popups[1] == 0 {
            return;
        }
        let mut shows = host.sw_party_count().is_some_and(|n| 1 < n);
        let creature = host.player_server_creature();
        let area = host.server_area_2f8();
        let settled = self.dialog_state == 0 && area.is_none_or(|f| f == 0) && !host.area_not_ready();
        let refused = if !settled {
            true
        } else if creature == 0 {
            false
        } else if host.creature_vf94(creature) != 0 {
            true
        } else {
            host.read32(creature + 0x11ac) != 0 && host.creature_vf9c(creature) < 1
        };
        if refused {
            shows = false;
        }
        if shows {
            self.request_pause(host);
            host.solo_query_setup(self.popups[1], arg);
            if !host.is_cached(self.popups[1]) {
                host.add_panel(self.popups[1], layer::BASE);
            }
            host.set_input_class(2);
        } else {
            host.play_gui_sound(2);
        }
    }

    /// (the solo-mode query down): when it is in the manager, the pause standalone unless the 0x30
    /// message holds it (SetPausedByCombat(0, 0, 0)), the modal popped, the panel's setToDestroy_(0), input
    /// class 0.
    pub fn hide_solo_query(&mut self, host: &mut dyn GuiHost) {
        if !host.is_cached(self.popups[1]) {
            return;
        }
        if self.timing_on == 0 {
            host.set_paused_by_combat(false, 0);
        }
        host.pop_modal_panel();
        host.set_to_destroy(self.popups[1]);
        host.set_input_class(0);
    }

    /// The opening two made-on-demand screens share:, the pause
    /// request, the panel made and added on layer 3.
    fn open_on_demand(&mut self, host: &mut dyn GuiHost, class: Class) -> u32 {
        host.input_state(4);
        self.request_pause(host);
        let p = host.new_panel(class, Manager::Held(self.manager));
        host.add_panel(p, layer::OVER);
        p
    }

    /// : object built, a manager, none up yet.
    pub fn show_medical(&mut self, host: &mut dyn GuiHost, arg: u32) {
        if !self.created || self.manager == 0 || self.p8c != 0 {
            return;
        }
        host.input_state(4);
        self.request_pause(host);
        self.p8c = host.new_panel(Class::MedicalItem(arg), Manager::Held(self.manager));
        host.add_panel(self.p8c, layer::OVER);
        host.set_input_class(2);
    }

    fn close_on_demand(&self, host: &mut dyn GuiHost, panel: u32) -> bool {
        if !self.created || self.manager == 0 || panel == 0 {
            return false;
        }
        self.request_pause(host);
        host.set_input_class(0);
        host.input_state(0);
        mark_destroyed(host, panel);
        true
    }

    pub fn hide_p88(&mut self, host: &mut dyn GuiHost) {
        if self.close_on_demand(host, self.p88) {
            self.p88 = 0;
        }
    }

    pub fn hide_medical(&mut self, host: &mut dyn GuiHost) {
        if self.close_on_demand(host, self.p8c) {
            self.p8c = 0;
        }
    }

    /// : object built, a manager, none up, and the item found
    /// (GetItemByGameObjectID) unless `id` is the invalid object.
    pub fn show_p90(&mut self, host: &mut dyn GuiHost, id: u32) {
        if !self.created || self.manager == 0 || self.p90 != 0 {
            return;
        }
        if id != INVALID && !host.item_exists(id) {
            return;
        }
        self.p90 = self.open_on_demand(host, Class::Panel90);
        host.set_input_class(2);
    }

    pub fn hide_p90(&mut self, host: &mut dyn GuiHost) {
        if self.close_on_demand(host, self.p90) {
            self.p90 = 0;
        }
    }

    /// (the demo screen up: `movie` the CExoString passed by value, which the function
    /// destroys whatever it does, and the four constructor arguments): object built, a manager, none up; the
    /// opening, the screen's with the movie's resref (lower case, 16 characters at most), input
    /// class 2.
    pub fn show_demo(&mut self, host: &mut dyn GuiHost, movie: &[u8], args: [u32; 4]) {
        if !self.created || self.manager == 0 || self.demo != 0 {
            return;
        }
        self.demo = self.open_on_demand(host, Class::DemoScreen(args));
        let resref: Vec<u8> = movie.iter().take_while(|c| **c != 0).take(16).map(u8::to_ascii_lowercase).collect();
        host.demo_movie(self.demo, &resref);
        host.set_input_class(2);
    }

    pub fn hide_demo(&mut self, host: &mut dyn GuiHost) {
        if self.close_on_demand(host, self.demo) {
            self.demo = 0;
        }
    }

    /// its flags marked inline, the slot forgotten.
    pub fn remove_death_display(&mut self, host: &mut dyn GuiHost, remove: bool) {
        if self.death == 0 {
            return;
        }
        if remove && host.is_cached(self.death) {
            host.remove_panel(self.death);
        }
        mark_destroyed(host, self.death);
        self.death = 0;
    }

    /// CGuiInGame::GetAreaTranstionPosition: where the prompt hangs and
    /// for which object.
    pub fn set_area_transition_position(&mut self, object: u32, position: [f32; 3]) {
        self.transition_position = position;
        self.transition_object = object;
    }

    pub fn update_area_transition(&mut self, host: &mut dyn GuiHost) {
        if !self.created || self.manager == 0 || self.area_transition == 0 {
            return;
        }
        let area = host.server_area_2f8();
        let Some(flag) = area.filter(|_| self.status == 1) else {
            self.hide_area_transition(host);
            return;
        };
        let p = self.area_transition;
        let shown = [host.read32(p + 0x440), host.read32(p + 0x444), host.read32(p + 0x448)].map(f32::from_bits);
        let object = host.read32(p + 0x44c);
        if object == self.transition_object {
            let d = crate::aur_math::sub(shown, self.transition_position);
            if f64::from(crate::aur_math::magnitude(d)) < TRANSITION_STILL {
                return;
            }
        }
        if self.transition_object == INVALID {
            self.hide_area_transition(host);
        } else if flag == 0 {
            host.set_transition_object(p, self.transition_object, self.transition_position);
            if !host.is_cached(p) {
                host.add_panel(p, layer::HUD);
                host.send_panel_to_back(p);
            }
        } else if host.is_cached(p) {
            host.send_panel_to_back(p);
        }
    }

    /// (the prompt taken down): in an area whose is set, only sent to back if it is in the
    /// manager; else, with the object built, a manager and the prompt, SetTransitionObject(invalid, 0 0 0) and the
    /// prompt removed if it is in the manager.
    pub fn hide_area_transition(&mut self, host: &mut dyn GuiHost) {
        if host.server_area_2f8().is_some_and(|f| f != 0) {
            if host.is_cached(self.area_transition) {
                host.send_panel_to_back(self.area_transition);
            }
            return;
        }
        if !self.created || self.manager == 0 || self.area_transition == 0 {
            return;
        }
        host.set_transition_object(self.area_transition, INVALID, [0.0; 3]);
        if host.is_cached(self.area_transition) {
            host.remove_panel(self.area_transition);
        }
    }

    /// : the bark bubble's bottom when it is in the manager.
    pub fn bark_bottom(&self, host: &mut dyn GuiHost) -> Option<i32> {
        if self.bark == 0 || !host.is_cached(self.bark) {
            return None;
        }
        Some(host.read32(self.bark + 8).wrapping_add(host.read32(self.bark + 0x10)) as i32)
    }

    pub fn transition_prompt_position(&self, host: &mut dyn GuiHost) -> [u32; 3] {
        if self.area_transition == 0 {
            return [0; 3];
        }
        let p = self.area_transition;
        [host.read32(p + 0x440), host.read32(p + 0x444), host.read32(p + 0x448)]
    }

    /// : the tutorial row's seen bit (the masked byte, not 0/1).
    pub fn tutorial_seen(&self, id: u8) -> u32 {
        u32::from(self.tutorial_seen[usize::from(id >> 3)] & (1 << (id & 7)))
    }

    /// : the row's seen bit set or cleared.
    pub fn set_tutorial_seen(&mut self, id: u8, on: bool) {
        let byte = &mut self.tutorial_seen[usize::from(id >> 3)];
        if on {
            *byte |= 1 << (id & 7);
        } else {
            *byte &= !(1 << (id & 7));
        }
    }

    /// : every seen bit cleared.
    pub fn clear_tutorial_seen(&mut self) {
        self.tutorial_seen = [0; 0x21];
    }

    /// : 1 when the tutorial option (bit 1 of the option bits) is on, the row not seen, no conversation
    /// and the tutorial box's answers.
    pub fn tutorial_due(&self, host: &mut dyn GuiHost, id: u8) -> u32 {
        let on = host.option_bits() >> 1 & 1 != 0;
        u32::from(on && self.tutorial_seen(id) == 0 && self.dialog_state == 0 && host.tutorial_wanted(self.popups[4], id) != 0)
    }

    pub fn tutorial_showing(&self, host: &mut dyn GuiHost, id: u8) -> u32 {
        if self.popups[4] == 0 { 0 } else { host.tutorial_shown(self.popups[4], id) }
    }

    /// (a tutorial pop-up for row `id`): with the option on and the row not seen, the row marked
    /// seen, the box set up and added on layer 1 to the app's manager unless it is in
    /// it; 1. Otherwise 0.
    pub fn show_tutorial(&mut self, host: &mut dyn GuiHost, id: u8, a: u32, b: u32, c: u32) -> u32 {
        if host.option_bits() >> 1 & 1 == 0 || self.tutorial_seen(id) != 0 {
            return 0;
        }
        self.set_tutorial_seen(id, true);
        let p = self.popups[4];
        host.tutorial_setup(p, a, b, c);
        if !host.app_cached(p) {
            host.app_add_panel(p, layer::BASE);
        }
        1
    }

    pub fn listener_position(&self, host: &mut dyn GuiHost, ahead: bool) -> [f32; 3] {
        let creature = host.player_creature();
        let mut at = [0.0f32; 3];
        if creature != 0 {
            at = [host.read32(creature + 0x1e4), host.read32(creature + 0x1e8), host.read32(creature + 0x1ec)].map(f32::from_bits);
        }
        if (self.camera_flags[0] != 0 || self.camera_flags[1] != 0)
            && let Some(camera) = host.module_camera()
        {
            host.player_creature();
            if camera != 0 {
                let mut p = host.camera_position(camera);
                if ahead {
                    let q = host.camera_orientation(camera);
                    let z = crate::behaviors::zdir(q);
                    let back = tsl_world::object::normalize([-z[0], -z[1], -z[2]]);
                    p = crate::aur_math::add(p, crate::aur_math::scale(5.0, back));
                }
                at = p;
            }
        }
        at
    }

    pub fn hold_input(&mut self, host: &mut dyn GuiHost) {
        if !host.input_ready() || self.unpauseable != 0 || self.input_held != 0 {
            return;
        }
        self.input_before = host.input_active();
        host.input_set_active(1);
        let up = host.server_app_up();
        self.pause_for_modal(host, up);
        self.input_held = 1;
    }

    /// (the hold let go): the hold cleared, the input's events cleared, its active flag back (1 if it
    /// was 1, else 0), and with the server app up and the game not paused before, SetPausedByCombat(0, 0, 1).
    pub fn release_input(&mut self, host: &mut dyn GuiHost) {
        self.input_held = 0;
        host.input_clear_events();
        host.input_set_active(u32::from(self.input_before == 1));
        if host.server_app_up() && !self.paused_before {
            host.set_paused_by_combat(false, 1);
        }
    }

    /// (the status summary's ten dwords): onto the summary's when it exists, else kept in a
    /// block of 0x28 (made the first time) for the factory.
    pub fn set_summary_values(&mut self, host: &mut dyn GuiHost, values: &[u32; 10]) {
        let at = if self.summary == 0 {
            if self.summary_pending == 0 {
                self.summary_pending = host.alloc(0x28);
            }
            self.summary_pending
        } else {
            self.summary + 0x68
        };
        for (i, v) in values.iter().enumerate() {
            host.write32(at + 4 * i as u32, *v);
        }
    }

    /// : the summary's set when there is a summary and `value` is not negative.
    pub fn set_summary_7c(&mut self, host: &mut dyn GuiHost, value: i32) {
        if self.summary != 0 && -1 < value {
            host.write32(self.summary + 0x7c, value as u32);
        }
    }

    pub fn hud_flash(&self, host: &mut dyn GuiHost, on: u8) {
        if self.hud != 0 {
            host.hud_flash(self.hud, on);
        }
    }

    /// CGuiInGame::RePopulateMainInterface.
    pub fn repopulate_main_interface(&self, host: &mut dyn GuiHost) {
        if self.hud != 0 {
            host.hud_populate(self.hud);
        }
    }

    /// CGuiInGame::InitializeMap.
    pub fn initialize_map(&self, host: &mut dyn GuiHost) {
        if self.hud != 0 {
            host.hud_initialize_map(self.hud);
        }
    }

    /// CGuiInGame::SetCombatMessage.
    pub fn set_combat_message(&self, host: &mut dyn GuiHost, message: u32) {
        if self.hud != 0 {
            host.hud_combat_message(self.hud, message);
        }
    }

    pub fn set_f12c(&mut self, value: u32) {
        if self.f12c != value {
            self.f12c = value;
        }
    }

    pub fn is_talker(&self, id: u32) -> u32 {
        u32::from(self.talkers[0] == id || self.talkers[1] == id)
    }

    /// : with `on` not 0, its three message calls with the arrays and their counts.
    pub fn hand_message_arrays(&self, host: &mut dyn GuiHost, on: u32) {
        if on != 0 {
            for ((function, array), count) in MESSAGE_ARRAY_CALLS.iter().zip(self.message_arrays).zip(self.message_counts) {
                host.message_array_call(*function, on, array, count);
            }
        }
    }

    pub fn hud_sync_a(&self, host: &mut dyn GuiHost, a: u32, b: u32) {
        if self.hud != 0 {
            host.hud_sync_a(self.hud, a, b);
        }
    }

    /// : the screen at `index` (0 past the eighth).
    pub fn screen_at(&self, index: u8) -> u32 {
        if index < 8 { self.screens[usize::from(index)] } else { 0 }
    }

    /// : the main interface's when there is one (the float `d` passed through
    /// the x87 as the engine copies it: a signalling NaN arrives quiet).
    pub fn hud_sync_c(&self, host: &mut dyn GuiHost, a: u32, b: u32, c: u32, d: f32) {
        if self.hud != 0 {
            host.hud_sync_c(self.hud, a, b, c, quiet(d));
        }
    }

    pub fn hud_sync_b(&self, host: &mut dyn GuiHost) {
        host.hud_sync_b(self.hud);
    }

    pub fn hud_sync_d(&self, host: &mut dyn GuiHost, a: u32) {
        host.hud_sync_d(self.hud, a);
    }

    pub fn hud_byte_a900(&self, host: &mut dyn GuiHost) -> u8 {
        if self.hud == 0 { 0 } else { host.read8(self.hud + 0xa900) }
    }

    /// : the conversation panel's virtual method when it is the cinematic one.
    pub fn dialog_panel_vf84(&self, host: &mut dyn GuiHost) {
        if self.dialog_panel == self.cinematic {
            host.panel_vf84(self.dialog_panel);
        }
    }

    /// : with the option bit 3 on and no mini-game, the main interface's bit 1, or 1 without
    /// a main interface; 0 otherwise.
    pub fn hud_option_59b4(&self, host: &mut dyn GuiHost) -> u32 {
        if host.option_bits() >> 3 & 1 == 0 || host.mini_game() {
            return 0;
        }
        if self.hud == 0 { 1 } else { host.read32(self.hud + 0x59b4) >> 1 & 1 }
    }

    pub fn set_camera_animation_pending(&mut self, start: u32) {
        self.camera_animation_pending = 1;
        self.camera_animation_start = start;
    }

    pub fn menu_sync_state(&self, host: &mut dyn GuiHost, a: u32) {
        host.menu_sync_state(self.menu, a);
    }

    pub fn refresh_screen(&self, host: &mut dyn GuiHost, index: usize) {
        let p = self.screens[index];
        if p != 0 && host.app_cached(p) {
            host.screen_refresh(if index == 3 { ABILITIES_REFRESH } else { INVENTORY_REFRESH }, p);
        }
    }

    pub fn set_menu_3dcc(&self, host: &mut dyn GuiHost, value: u32) {
        if self.menu != 0 {
            host.write32(self.menu + 0x3dcc, u32::from(value == 0));
        }
    }

    pub fn set_menu_3dd0(&self, host: &mut dyn GuiHost, value: u32) {
        if self.menu != 0 {
            host.write32(self.menu + 0x3dd0, value);
        }
    }

    pub fn menu_3dd0(&self, host: &mut dyn GuiHost) -> u32 {
        if self.menu == 0 { u32::MAX } else { host.read32(self.menu + 0x3dd0) }
    }

    /// : 1 when the fade panel is in the manager and its (a float) is not below 0.01 (a NaN is).
    pub fn fade_showing(&self, host: &mut dyn GuiHost) -> u32 {
        if self.fade == 0 || !host.is_cached(self.fade) {
            return 0;
        }
        let v = f32::from_bits(host.read32(self.fade + 0x50));
        u32::from(!v.is_nan() && f64::from(v) >= FADE_SHOWING)
    }
}

#[cfg(test)]
#[path = "ingame_gui_tests.rs"]
mod tests;
