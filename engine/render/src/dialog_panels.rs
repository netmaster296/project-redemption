use crate::dialog_look::INVALID;
use crate::ingame_dialog::InGameDialog;

pub const NO_CAMERA_ANIMATION: u16 = 0x2772;
/// The two input events / hold off and for
/// how long (750 ms).
pub const HELD_EVENTS: [u32; 2] = [0x43, 0xb5];
pub const HELD_MS: u32 = 0x2ee;
/// CSWGuiDialogComputer's size.
pub const COMPUTER_PANEL_SIZE: u32 = 0x45c0;

/// The calls these functions make out of CGuiInGame, one method per call.
pub trait PanelHost {
    fn panel_vf84(&mut self, panel: u32);
    fn panel_present(&mut self, manager: u32, panel: u32) -> bool;
    fn remove_panel(&mut self, manager: u32, panel: u32);
    fn add_panel(&mut self, manager: u32, panel: u32, layer: u32, flag: u32);
    /// CClientExoApp::DisableVideoEffect.
    fn disable_video_effect(&mut self);
    /// CSWGuiPanel::SetPanelAlpha: the panel opaque again.
    fn reset_panel_alpha(&mut self, panel: u32);
    /// : the reply list's arrays freed (the state's own `free_replies` alongside).
    fn free_reply_arrays(&mut self);
    fn hold_input(&mut self, event: u32, ms: u32);
    /// operator new(0x45c0) and CSWGuiDialogComputer::CSWGuiDialogComputer(manager): the panel.
    fn new_computer_panel(&mut self, manager: u32) -> u32;
    /// on the computer panel.
    fn computer_panel_setup(&mut self, panel: u32, flag: u8);
    /// CClientExoApp::GetModule and CSWCModule::RestoreCamera.
    fn restore_camera(&mut self);
    /// : a conversation is up (the state is 1).
    fn set_in_conversation(&mut self, on: bool);
    /// CServerExoApp::SetIgnoreConversationStartRange.
    fn ignore_conversation_start_range(&mut self, on: u32);
    /// CClientExoApp::GetInGameGui, then CGuiInGame::SetGlobalUnpauseableState.
    fn set_global_unpauseable(&mut self, on: u32);
    /// CGuiInGame::StartGlobalFade(kind, delay, length, &colour).
    fn start_global_fade(&mut self, kind: u32, delay: f32, length: f32, colour: [f32; 3]);
    /// CClientExoAppInternal::ShowMouse(flags).
    fn show_mouse(&mut self, flags: u32);
}

impl InGameDialog {
    pub fn queue_selection(&mut self, row: u32, flag: u32, third: u32) {
        self.selection = [row, flag, 1, third];
    }

    pub fn dialog_panel_refresh<H: PanelHost>(&mut self, host: &mut H) {
        if self.panel_64 != 0 {
            self.fb4 = 1;
            host.panel_vf84(self.panel_3c);
        }
    }

    pub fn restore_dialog_panel<H: PanelHost>(&mut self, host: &mut H) {
        if host.panel_present(self.manager, self.panel_48) {
            host.remove_panel(self.manager, self.panel_48);
            host.add_panel(self.manager, self.panel_3c, 2, 1);
            if self.effect_held == 0 {
                host.disable_video_effect();
            }
        }
    }

    pub fn reset_line<H: PanelHost>(&mut self, host: &mut H, free: bool) {
        self.placed = crate::dialog_orient::PlacedCamera::default();
        host.reset_panel_alpha(self.panel_68);
        if free {
            self.free_replies();
            host.free_reply_arrays();
        }
        if !self.is_camera_dialog() {
            self.restore_dialog_panel(host);
        }
        self.camera_length = 0.0;
        for event in HELD_EVENTS {
            host.hold_input(event, HELD_MS);
        }
    }

    pub fn set_conversation_type<H: PanelHost>(&mut self, host: &mut H, kind: i32, flag: u8) {
        if kind == 1 {
            if self.panel_44 == 0 {
                self.panel_44 = host.new_computer_panel(self.manager);
            }
            self.panel_3c = self.panel_44;
            host.computer_panel_setup(self.panel_44, flag);
        } else {
            self.panel_3c = self.panel_40;
        }
    }

    pub fn restore_camera<H: PanelHost>(&mut self, host: &mut H) {
        host.restore_camera();
        self.camera_animation_on = false;
        self.camera_length = 0.0;
        self.camera_ready = false;
        self.camera_model = false;
        self.camera_animation = NO_CAMERA_ANIMATION;
        self.f14 = 0;
        self.talkers.first_player = INVALID;
        self.talkers.speaker = INVALID;
        self.talkers.listener = INVALID;
        self.talkers.speaker_before = INVALID;
        self.talkers.listener_before = INVALID;
    }

    pub fn set_global_dialog_state<H: PanelHost>(&mut self, host: &mut H, state: i32) {
        self.dialog_state = state;
        host.set_in_conversation(state == 1);
        if state == 0 {
            self.animated_cut = 0;
            host.ignore_conversation_start_range(0);
            host.set_global_unpauseable(0);
            if self.fade_pending {
                self.fade_pending = false;
                host.start_global_fade(1, 0.0, 1.0, [0.0; 3]);
            }
            host.show_mouse(0x10);
        }
    }
}
