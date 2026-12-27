//! - **CGuiInGame::CloseDialog**: [`InGameDialog::close`].

use crate::dialog_look::INVALID;
use crate::dialog_orient::{LookHost, PlacedCamera, fpu};
use crate::dialog_panels::PanelHost;
use crate::ingame_dialog::{AmbientHost, CameraHost, InGameDialog, ReplySlot, trim_reply};

pub const PLACED_ANGLE: i32 = 6;
/// CSWGuiPanel bits CloseDialog sets on the computer panel when is 0: bit 7
/// and 0x200 in bits 8-9.
pub const PANEL_CLOSED_BITS: (u32, u32) = (0x80, 0x200);
/// The video effects for which hands the cinematic panel 0.
pub const NO_PANEL_EFFECTS: [i32; 2] = [-2, 10];

/// The conversation panels' virtual calls (CSWGuiDialog and its kinds; the text arguments are
/// CExoStrings in the engine).
pub trait PanelCalls {
    /// virtual method.
    fn panel_vf74(&mut self, panel: u32);
    /// virtual method(value).
    fn panel_vf7c(&mut self, panel: u32, value: u32);
    /// virtual method(&text): the line's text.
    fn panel_vf80(&mut self, panel: u32, text: &[u8]);
    /// : the bar panels are not in the manager.
    fn bars_off(&mut self) -> bool;
}

/// CClientExoApp's input calls the conversation makes.
pub trait InputHost {
    /// CClientExoApp::SetInputClass(class, flag).
    fn set_input_class(&mut self, class: u32, flag: u32);
    /// CClientExoApp::ResetDriveAcceleration.
    fn reset_drive_acceleration(&mut self);
}

/// calls past PanelHost's and LookHost's.
pub trait PlacedHost: PanelHost + LookHost + PanelCalls {
    fn cinematic_panel_flag(&mut self, panel: u32, flag: u32);
    /// The conversation panel's.
    fn panel_275c(&mut self, panel: u32) -> u32;
}

/// calls past PanelHost's.
pub trait OpenHost: PanelHost + PanelCalls + InputHost {
    /// CClientExoAppInternal::HideMouse(flags).
    fn hide_mouse(&mut self, flags: u32);
    fn panel_4c_on(&mut self, panel: u32, on: u32);
    fn bar_setup(&mut self, which: u32, panel: u32);
    /// CGuiInGame::SetSWGuiStatus(status, flag).
    fn set_gui_status(&mut self, status: u32, flag: u32);
}

pub const BAR_SETUPS: [u32; 3] = [0x008b_af10, 0x008b_aca0, 0x008b_ada0];

/// UpdateDialogLipSync's calls past LookHost's.
pub trait LipHost: LookHost {
    /// CExoStreamingSoundSource::IsPlaying on the voice.
    fn voice_playing(&mut self, source: u32) -> bool;
    /// The client object's virtual method(&resref): its lips follow the file.
    fn start_lips(&mut self, o: Self::Obj, resref: &[u8; 16]);
}

/// CloseDialog's calls past PanelHost's and LookHost's, in its order. The lists it frees are
/// InGameDialog's own: each is a method here whose default is the Rust's lift of that callee, so
/// a host can stand one in.
/// The client party's calls.
pub trait PartyHost {
    /// CClientExoApp::GetSWParty, its count (the CSWParty's first dword).
    fn party_count(&mut self) -> i32;
    /// GetSWParty, then CSWParty::GetCharacter(0): the character's client id (+4), None without one.
    fn first_character(&mut self) -> Option<u32>;
    /// CClientExoApp::ChangeCharacter(which, flag).
    fn change_character(&mut self, which: i32, flag: u32);
}

pub trait CloseHost: PanelHost + LookHost + InputHost + PanelCalls + PartyHost {
    /// CGuiInGame::ClearDialogNonDependantList.
    fn clear_ignore_names(&mut self, gui: &mut InGameDialog) {
        gui.clear_dialog_non_dependant_list();
    }
    /// CGuiInGame::ResetDialogAnimations and ResetTalkAnimations (ingame_dialog_anim.rs; the
    /// objects are the host's).
    fn reset_dialog_animations(&mut self, gui: &InGameDialog);
    fn reset_talk_animations(&mut self, gui: &InGameDialog);
    /// : panels are destroyed (setToDestroy) rather than flagged.
    fn destroy_panels(&mut self) -> bool;
    /// A panel's flags, read and written.
    fn panel_flags(&mut self, panel: u32) -> u32;
    fn set_panel_flags(&mut self, panel: u32, flags: u32);
    /// CSWGuiPanel::setToDestroy(flag).
    fn set_to_destroy(&mut self, panel: u32, flag: u32);
    /// A panel's (written before its SetPanelAlpha).
    fn set_panel_8c(&mut self, panel: u32, value: u32);
    /// on the conversation panel.
    fn panel_closed(&mut self, panel: u32);
    /// : the non-dependent objects back to their pauses, the list freed.
    fn reset_non_dependent(&mut self, gui: &mut InGameDialog);
    fn free_anim_now(&mut self, gui: &mut InGameDialog) {
        gui.clear_anim_now();
    }
    fn free_anim_before(&mut self, gui: &mut InGameDialog) {
        gui.clear_anim_before();
    }
    /// CClientExoApp::GetInputClass, GetMiniGame.
    fn input_class(&mut self) -> i32;
    fn mini_game(&mut self) -> bool;
    fn audio_pause_stack(&mut self);
    /// CGuiInGame::ShowBarkBubble(id, &text, &resref (empty), 0).
    fn show_bark_bubble(&mut self, id: u32, text: &[u8], flag: u32);
    /// CExoString::operator=("") on.
    fn clear_bark_text(&mut self);
    /// on CClientExoApp.
    fn client_dialog_notify(&mut self, id: u32);
}

/// The talk table's player set-up before a text is parsed (HandleDialogReplyChosen
/// ): the player creature's client object as the talk table's speaker and its gender.
pub trait TlkHost: LookHost {
    /// CServerExoApp::GetPlayerCreatureId.
    fn player_creature_id(&mut self) -> u32;
    /// CServerExoApp::GetClientObjectByObjectId(id): its.
    fn client_object_by_id(&mut self, id: u32) -> u32;
    /// CClientExoAppInternal::ServerToClientObjectId.
    fn server_to_client(&mut self, id: u32) -> u32;
    fn set_tlk_object(&mut self, o: Option<Self::Obj>);
    fn object_gender(&mut self) -> u8;
    fn set_tlk_gender(&mut self, gender: u8);
    fn clear_tlk_bit0(&mut self);
    /// CTlkTable::ParseStr(&text) on the talk table: the tokens replaced in place.
    fn parse_str(&mut self, text: &mut Vec<u8>);
}

/// The player creature's client id: GetPlayerCreatureId, GetClientObjectByObjectId's
/// ServerToClientObjectId.
pub fn player_client_id<H: TlkHost>(host: &mut H) -> u32 {
    let player = host.player_creature_id();
    let server = host.client_object_by_id(player);
    host.server_to_client(server)
}

/// The player creature's client object set as the talk table's speaker, its gender read.
pub fn player_tlk<H: TlkHost>(host: &mut H) {
    let id = player_client_id(host);
    let o = host.object(id);
    host.set_tlk_object(o);
    let gender = host.object_gender();
    host.set_tlk_gender(gender);
    host.clear_tlk_bit0();
}

/// calls past the hosts of the functions it calls.
pub trait EntryHost: OpenHost + PlacedHost + CameraHost + TlkHost {
    fn alloc_anim_now(&mut self, gui: &mut InGameDialog, count: usize) {
        gui.alloc_anim_now(count);
    }
    fn set_anim_now(&mut self, gui: &mut InGameDialog, slot: usize, id: u32, animation: u16) {
        gui.set_anim_now(slot, id, animation);
    }
    /// : the entry's text as the conversation shows it
    /// ([`InGameDialog::dialog_text`]).
    fn dialog_text(&mut self, gui: &mut InGameDialog, text: &[u8]) -> Vec<u8> {
        gui.dialog_text(text)
    }
    /// CGuiInGame::AppendToDialogBuffer(&text, speaker).
    fn append_to_dialog_buffer(&mut self, text: &[u8], speaker: u32);
    /// CClientExoApp::GetClientOptions' bit 2.
    fn options_no_reading(&mut self) -> bool;
    fn forced_reading(&mut self) -> bool;
    /// CGuiInGame::SetDialogAnimations (ingame_dialog_anim.rs; the objects are the host's).
    fn set_dialog_animations(&mut self, gui: &mut InGameDialog);
    /// : the node's fade.
    fn node_fade(&mut self, hold: u32, a: u32, b: u32, c: u32);
    /// on what the module camera's virtual method(0x106d) answered (null too).
    fn dialog_camera_behaviour(&mut self);
}

pub trait ReplyHost: TlkHost + PanelHost + PanelCalls + PartyHost + CameraHost {
    fn alloc_replies(&mut self, gui: &mut InGameDialog, count: usize) {
        gui.alloc_replies(count);
    }
    fn set_reply(&mut self, gui: &mut InGameDialog, slot: usize, row: ReplySlot) {
        gui.set_reply(slot, row);
    }
    /// The conversation panel's virtual method: the
    /// rows shown.
    fn show_replies(&mut self, panel: u32, rows: &[ReplySlot], arg: u32, flag: u32);
    /// The panel's.
    fn set_panel_68(&mut self, panel: u32, value: u32);
    /// The panel's virtual method(a, b).
    fn panel_vf08(&mut self, panel: u32, a: u32, b: u32);
    /// CGuiInGame::UpdateDialog.
    fn update_dialog(&mut self, gui: &mut InGameDialog);
    /// CClientExoApp::GetCreatureByGameObjectID(id): it is there and its is set.
    fn creature_3bc(&mut self, id: u32) -> bool;
}

pub trait NonDependentHost: LookHost + CameraHost + AmbientHost {
    fn alloc_non_dependent(&mut self, gui: &mut InGameDialog, count: usize) {
        gui.alloc_non_dependent(count);
    }
    fn set_non_dependent(&mut self, gui: &mut InGameDialog, slot: usize, id: u32, resref: &str) {
        gui.set_non_dependent(slot, id, resref);
    }
    /// The client object's virtual method(which, 0): its node 0xff or 0xfe.
    fn node(&mut self, o: Self::Obj, which: u32) -> Option<Self::Obj>;
    /// The node's virtual method(name).
    fn node_name(&mut self, node: Self::Obj, name: &[u8]);
}

#[derive(Clone, Debug, Default)]
pub struct ReplyArrival {
    pub rows: Vec<ReplySlot>,
    pub second: u32,
    pub value: u32,
}

#[derive(Clone, Debug, Default)]
pub struct EntryArrival {
    /// The second argument: virtual method value.
    pub value: u32,
    /// The third, fourth and fifth: the speaker, the listener (INVALID for none), the
    /// conversation's player.
    pub speaker: u32,
    pub listener: u32,
    pub player: u32,
    /// The seventh: the entry's text (a CExoString).
    pub text: Vec<u8>,
    /// The eighth to tenth: the participants and their animations.
    pub participants: Vec<(u32, u16)>,
    /// The eleventh to fifteenth and the eighteenth: the camera angle, the camera id, the camera
    /// and target heights, the wait flags, the video effect.
    pub line: crate::dialog_orient::LineCamera,
    /// The sixteenth and seventeenth: the entry's camera animation and its start (a float's bits).
    pub camera_animation: u16,
    pub camera_time: u32,
    /// The nineteenth (a byte): the fade type (0 none); the twentieth to the twenty-second its
    /// arguments.
    pub fade_type: u8,
    pub fade_args: [u32; 3],
    /// The twenty-third: the reading value of a camera dialog.
    pub reading: u32,
}


impl InGameDialog {
    /// (module comment): an entry's placed camera (`camera_id`, `wait`, `effect`).
    pub fn entry_placed_camera<H: PlacedHost>(&mut self, host: &mut H, camera_id: i32, wait: u32, effect: i32) {
        if self.cameras.is_empty() {
            return;
        }
        host.cinematic_panel_flag(self.panel_48, u32::from(!NO_PANEL_EFFECTS.contains(&effect)));
        host.remove_panel(self.manager, self.panel_3c);
        host.add_panel(self.manager, self.panel_48, 0, 1);
        let value = host.panel_275c(self.panel_3c);
        host.panel_vf7c(self.panel_48, value);
        if host.dialog_camera() {
            let (position, orientation, fov, f10c) = self.camera_slot_view(camera_id);
            let position = position.map(f32::to_bits);
            host.place_camera(PLACED_ANGLE, position, orientation.map(f32::to_bits), fpu(fov));
            self.placed = PlacedCamera { on: 1, position, f10c };
            let effect = if effect == -1 && self.effect_held != 0 {
                -1
            } else if effect == -1 {
                0
            } else {
                effect
            };
            if effect == -2 {
                LookHost::disable_video_effect(host);
            } else if effect >= 0 {
                host.video_effect(effect);
            }
        }
        self.wait_flags = wait;
    }

    pub fn close<H: CloseHost>(&mut self, host: &mut H) -> u32 {
        if self.dialog_open == 0 {
            return 0;
        }
        LookHost::disable_video_effect(host);
        host.clear_ignore_names(self);
        self.use_leader = 0;
        if self.leader != INVALID {
            if !host.panel_present(self.manager, self.panel_1c) {
                let mut i = 0;
                while i < host.party_count() {
                    if let Some(id) = host.first_character()
                        && host.client_to_server(id) == self.leader
                    {
                        break;
                    }
                    host.change_character(-2, 0);
                    i += 1;
                }
            }
            self.leader = INVALID;
        }
        for id in [self.talkers.speaker, self.talkers.listener] {
            // the engine asks virtual method twice (the test, then the creature it calls LookAt on).
            if let Some(o) = host.object(id)
                && let Some(c) = host.creature(o)
            {
                host.look_at(c, INVALID, 0.0);
            }
        }
        self.talkers.speaker_before = self.talkers.speaker;
        self.talkers.speaker = INVALID;
        self.talkers.listener_before = self.talkers.listener;
        self.talkers.listener = INVALID;
        host.reset_dialog_animations(self);
        host.reset_talk_animations(self);
        self.panels_open = 0;
        self.set_global_dialog_state(host, 0);
        if self.panel_3c == self.panel_44 {
            if !host.destroy_panels() {
                let (seven, high) = PANEL_CLOSED_BITS;
                let flags = host.panel_flags(self.panel_3c);
                host.set_panel_flags(self.panel_3c, (flags & !0x80) | seven);
                let flags = host.panel_flags(self.panel_3c);
                host.set_panel_flags(self.panel_3c, (flags & !0x300) | high);
            } else {
                host.set_to_destroy(self.panel_3c, 1);
            }
            self.panel_44 = 0;
        } else {
            host.remove_panel(self.manager, self.panel_3c);
        }
        host.remove_panel(self.manager, self.panel_48);
        self.fb4 = 0;
        if self.panel_3c == self.panel_40 {
            let bars = [self.panel_60, self.panel_64, self.panel_68];
            if !host.bars_off() {
                for panel in bars {
                    host.remove_panel(self.manager, panel);
                }
            }
            for panel in bars {
                host.set_panel_8c(panel, 0);
                host.reset_panel_alpha(panel);
            }
        }
        host.panel_closed(self.panel_3c);
        self.panel_3c = self.panel_40;
        self.restore_camera(host);
        host.reset_non_dependent(self);
        self.free_replies();
        host.free_reply_arrays();
        host.free_anim_now(self);
        host.free_anim_before(self);
        self.f30 = 0;
        self.f34 = 0;
        if host.input_class() == 3 {
            let class = if host.mini_game() { 1 } else { 0 };
            host.set_input_class(class, 1);
            host.audio_pause_stack();
        }
        host.reset_drive_acceleration();
        if self.bark_pending != 0 {
            host.show_bark_bubble(INVALID, &self.bark_text, 0);
            self.bark_pending = 0;
            host.clear_bark_text();
            self.bark_text.clear();
        }
        host.client_dialog_notify(INVALID);
        self.panels_open
    }

    pub fn open_panels<H: OpenHost>(&mut self, host: &mut H, text: &[u8], value: u32) {
        if self.replies.len() <= 1 {
            host.hide_mouse(0x10);
        }
        if self.panels_open != 0 {
            host.panel_vf74(self.panel_3c);
        } else {
            self.panels_open = 1;
            host.set_input_class(3, 1);
            host.reset_drive_acceleration();
            host.panel_4c_on(self.panel_4c, 1);
        }
        host.panel_vf7c(self.panel_3c, value);
        if !host.panel_present(self.manager, self.panel_3c) {
            let mut layer = 0;
            if self.panel_3c == self.panel_40 {
                if !host.bars_off() {
                    for (which, panel) in BAR_SETUPS.into_iter().zip([self.panel_68, self.panel_60, self.panel_64]) {
                        host.bar_setup(which, panel);
                        host.add_panel(self.manager, panel, 0, 1);
                    }
                }
            } else if self.panel_3c == self.panel_44 {
                layer = 2;
            }
            host.add_panel(self.manager, self.panel_3c, layer, 1);
            host.set_gui_status(3, 1);
        }
        host.panel_vf80(self.panel_3c, text);
    }

    pub fn update_dialog_lip_sync<H: LipHost>(&mut self, host: &mut H) {
        if self.lip_object == INVALID || self.voice == 0 || !host.voice_playing(self.voice) {
            return;
        }
        let Some(o) = host.object(self.lip_object) else { return };
        let Some(c) = host.client_object(o) else { return };
        host.start_lips(c, &self.lip_resref);
        self.lip_resref = [0; 16];
        self.lip_object = INVALID;
    }

    /// CGuiInGame::ClearDialogNonDependantList: every name freed, from the head.
    pub fn clear_dialog_non_dependant_list(&mut self) {
        self.ignore_names.clear();
    }

    pub fn is_ignored(&self, name: &[u8]) -> bool {
        !name.is_empty() && self.ignore_names.iter().any(|n| n.eq_ignore_ascii_case(name))
    }

    pub fn add_ignore_name(&mut self, name: &[u8]) {
        if name.is_empty() || self.is_ignored(name) {
            return;
        }
        self.ignore_names.insert(0, name.to_vec());
    }
}

impl InGameDialog {
    /// : the speaker's and then the listener's orientation lock released
    /// (CSWCCreature::SetLockOrientationToObject(0x7f000000, 0)), for those that are creatures.
    pub fn release_orientation_locks<H: LookHost>(&self, host: &mut H) {
        for id in [self.talkers.speaker, self.talkers.listener] {
            // virtual method twice, as with the looks.
            if let Some(o) = host.object(id)
                && let Some(c) = host.creature(o)
            {
                host.lock_orientation(c, INVALID, 0);
            }
        }
    }

    pub fn entry_arrives<H: EntryHost>(&mut self, host: &mut H, e: &EntryArrival) -> u32 {
        host.in_game_gui();
        if self.fade_pending {
            self.fade_pending = false;
            host.start_global_fade(1, 0.0, 1.0, [0.0; 3]);
        }
        host.alloc_anim_now(self, e.participants.len());
        for (i, &(id, animation)) in e.participants.iter().enumerate() {
            host.set_anim_now(self, i, id, animation);
        }
        let mut text = e.text.clone();
        player_tlk(host);
        host.parse_str(&mut text);
        let text = host.dialog_text(self, &text);
        host.append_to_dialog_buffer(&text, e.speaker);
        self.reset_line(host, true);
        if !host.options_no_reading() {
            if host.forced_reading() {
                self.reading = 1;
            } else if self.animated_cut == 0 {
                self.reading = if self.is_camera_dialog() { e.reading } else { 1 };
            }
        }
        self.open_panels(host, &text, e.value);
        self.release_orientation_locks(host);
        self.talkers.entry(e.speaker, e.listener, e.player);
        host.set_dialog_animations(self);
        if e.fade_type != 0 {
            let hold = u32::from(!matches!(e.fade_type, 1 | 4));
            host.node_fade(hold, fpu(e.fade_args[1]), fpu(e.fade_args[2]), e.fade_args[0]);
        }
        if !self.is_camera_dialog() {
            if e.line.angle == PLACED_ANGLE {
                if !self.camera_ready {
                    self.ensure_camera(host);
                }
                self.entry_placed_camera(host, e.line.camera_id, e.line.wait, e.line.effect);
                host.dialog_camera();
                host.dialog_camera_behaviour();
            } else if e.line.effect >= 0 {
                self.effect(host, e.line.effect);
            }
        } else if !self.start_camera_animation(e.camera_animation, e.camera_time, host) {
            if !self.camera_ready {
                self.ensure_camera(host);
            }
            let line = crate::dialog_orient::LineCamera { camera_height: fpu(e.line.camera_height), target_height: fpu(e.line.target_height), ..e.line };
            self.looks(host, line);
        } else {
            // Animated-camera dialog entries (e.g. Kreia's Force-listening lessons in 301nar
            // `kreiatch.dlg` / `miratch.dlg`) skip `looks()` but still carry `CamVidEffect`
            // (row 3 Clairvoyance / row 6 ClairvoyanceFull) that must remain active on screen.
            self.effect(host, e.line.effect);
        }
        1
    }

    pub fn handle_dialog_reply_chosen<H: TlkHost>(&mut self, host: &mut H, text: &[u8]) -> u32 {
        if !text.is_empty() {
            let mut copy = text.to_vec();
            player_tlk(host);
            host.parse_str(&mut copy);
        }
        1
    }

    pub fn reply_list<H: ReplyHost>(&mut self, host: &mut H, arg: u32, value: u32) {
        let count = self.replies.len();
        let live_count = count.saturating_sub(arg as usize);
        let first_empty = self.replies.first().is_none_or(|r| r.text.iter().all(|b| b.is_ascii_whitespace()));
        if count > 1 || (count != 0 && !first_empty) {
            host.show_mouse(0xffff);
        }
        if self.panel_3c == 0 {
            return;
        }
        let player = player_client_id(host);
        if (count == 1 || live_count == 1) && first_empty {
            host.show_replies(self.panel_3c, &self.replies, arg, 0);
            host.set_panel_68(self.panel_3c, value);
            host.panel_vf80(self.panel_3c, &self.replies[0].text);
            self.queue_selection(0, 0, 0);
            host.update_dialog(self);
            host.panel_vf08(self.panel_3c, 0, 0);
            return;
        }
        host.show_replies(self.panel_3c, &self.replies, arg, 1);
        host.set_panel_68(self.panel_3c, value);
        self.release_orientation_locks(host);
        let busy = host.creature_3bc(player);
        let leader = host.first_character();
        let speaker = if busy && self.use_leader == 0 { player } else { leader.unwrap_or(player) };
        self.talkers.replies(speaker);
        if self.is_camera_dialog() {
            if !self.camera_ready {
                self.ensure_camera(host);
            }
            if let Some(r) = self.replies.first() {
                let line = crate::dialog_orient::LineCamera {
                    angle: r.dwords_a[2] as i32,
                    camera_id: r.dwords_a[3] as i32,
                    camera_height: fpu(r.dwords_a[4]),
                    target_height: fpu(r.dwords_a[5]),
                    wait: r.dwords_a[6],
                    effect: r.dwords_b[1] as i32,
                };
                self.looks(host, line);
            }
        }
    }

    pub fn reply_list_arrives<H: ReplyHost>(&mut self, host: &mut H, e: &ReplyArrival) -> u32 {
        if !e.rows.is_empty() {
            host.alloc_replies(self, e.rows.len());
            for (i, row) in e.rows.iter().enumerate() {
                let mut text = row.text.clone();
                if !text.is_empty() {
                    player_tlk(host);
                    host.parse_str(&mut text);
                    text = trim_reply(&text);
                }
                let mut row = ReplySlot { text, ..row.clone() };
                row.dwords_a[4] = fpu(row.dwords_a[4]);
                row.dwords_a[5] = fpu(row.dwords_a[5]);
                row.dwords_b[0] = fpu(row.dwords_b[0]);
                row.dwords_c = row.dwords_c.map(fpu);
                host.set_reply(self, i, row);
            }
        }
        self.reset_line(host, false);
        self.reply_list(host, e.second, e.value);
        1
    }

    pub fn name_non_dependent_nodes<H: NonDependentHost>(&self, host: &mut H) -> bool {
        for (id, resref) in &self.non_dependent {
            let Some(o) = host.object(*id) else { continue };
            let Some(c) = host.client_object(o) else { continue };
            let name = &resref.as_bytes()[..resref.len().min(16)];
            let name = &name[..name.iter().position(|&b| b == 0).unwrap_or(name.len())];
            if name.is_empty() {
                continue;
            }
            let Some(node) = host.node(c, 0xff) else { return false };
            host.node_name(node, name);
            if let Some(node) = host.node(c, 0xfe) {
                host.node_name(node, name);
            }
        }
        true
    }

    pub fn non_dependent_arrive<H: NonDependentHost>(&mut self, host: &mut H, objects: &[(u32, String)], camera_resref: &str, ambient_resref: &str) -> bool {
        host.alloc_non_dependent(self, objects.len());
        for (i, (id, resref)) in objects.iter().enumerate() {
            host.set_non_dependent(self, i, *id, resref);
        }
        let named = self.name_non_dependent_nodes(host);
        if named {
            self.load_camera_model(camera_resref, host);
            self.load_ambient_track(ambient_resref, host);
        }
        named
    }
}
