//! - **** (CloseDialog's): [`InGameDialog::reset_non_dependent_objects`].

use crate::dialog_flow::{CloseHost, EntryHost, LipHost, NonDependentHost};
use crate::dialog_look::INVALID;
use crate::dialog_orient::{LineCamera, PlacedCamera, fpu};
use crate::ingame_dialog::{InGameDialog, ReplySlot};

/// The animation hands a creature and a placeable without a server placeable (the
/// pause, 10000).
pub const RESET_ANIMATION: u16 = 10000;
/// The node flags two virtual method calls pass (the node cleared, then named).
pub const NODE_CLEARED: u32 = 0;
pub const NODE_NAMED: u32 = 2;
/// The text cuts an entry's text at and the most pieces it keeps.
pub const PIECE_MARK: &[u8; 2] = b"##";
pub const MAX_PIECES: usize = 8;
/// The voice's priority group and the two Play kinds tries (Play(resref, kind, 1, 0, 0)).
pub const VOICE_PRIORITY: u32 = 9;
pub const VOICE_KINDS: [u32; 2] = [8, 4];

/// HandleDialogSelection's and UpdateDialog's calls past the other hosts.
pub trait SelectionHost: EntryHost + CloseHost {
    /// CSWGuiDialog::GetReplyIndex(row) on the conversation panel.
    fn reply_index(&mut self, panel: u32, row: i32) -> i32;
    /// CServerExoApp::GetClientObjectByObjectId(id) and the record's +4, read unchecked by the engine
    /// (None: it answered null).
    fn player_record_id(&mut self, player: u32) -> Option<u32>;
    fn reply_fade(&mut self, hold: u32, delay: u32, length: u32, colour: [u32; 3]);
    /// The server object's virtual method (its CSWSObject, None for none).
    fn server_vf10(&mut self, s: Self::Server) -> Option<Self::Server>;
    fn reply_dialog(&mut self, s: Self::Server, player: u32, reply: i32, end: u32, value: u32, flag: u32);
    /// The conversation panel's.
    fn panel_68(&mut self, panel: u32) -> u32;
    /// CClientExoApp::GetModule, then its camera object's virtual method
    /// 0x44(start): whether there was one.
    fn module_camera_start(&mut self, start: u32) -> bool;
}

pub trait ResetHost: NonDependentHost {
    /// The node's virtual method(name, 1.0, flag, 0.0) (None: the null pointer) and 0x24.
    fn node_set(&mut self, node: Self::Obj, name: Option<&[u8]>, flag: u32);
    fn node_vf24(&mut self, node: Self::Obj);
    /// The client object's virtual method: its CSWCPlaceable.
    fn placeable(&mut self, o: Self::Obj) -> Option<Self::Obj>;
    /// CSWCPlaceable::GetServerPlaceable, its (None without one).
    fn server_placeable_animation(&mut self, p: Self::Obj) -> Option<u32>;
    /// GetProperty0x68 on the object, its virtual method(&name, animation): the animation's name.
    fn animation_name(&mut self, o: Self::Obj, animation: u16) -> Vec<u8>;
    /// virtual method(animation, 0, 0) on the creature or the placeable.
    fn play_animation(&mut self, o: Self::Obj, animation: u16);
    /// allocator on the list's two arrays where they are, each then null.
    fn free_non_dependent_arrays(&mut self);
}

/// calls (the line's CExoStreamingSoundSource) past UpdateDialogLipSync's.
pub trait VoiceHost: LipHost {
    /// The old voice: CExoStreamingSoundSource::Stop(0), its destructor and operator delete.
    fn destroy_voice(&mut self, source: u32);
    /// operator new(4) and CExoStreamingSoundSource(1) (0 when new answered null).
    fn new_voice(&mut self) -> u32;
    /// SetPriorityGroup(group).
    fn voice_priority(&mut self, source: u32, group: u32);
    /// Play(resref, kind, 1, 0, 0): whether it plays.
    fn play_voice(&mut self, source: u32, resref: &[u8; 16], kind: u32) -> bool;
    /// (a debug switch), and what it does about a voice that won't play
    fn voice_debug(&mut self) -> bool;
    fn voice_missing(&mut self, resref: &[u8; 16]);
}

impl InGameDialog {
    pub fn update_dialog<H: SelectionHost>(&mut self, host: &mut H) {
        if self.dialog_state == 0 {
            return;
        }
        if self.camera_animation_pending == 1 && host.module_camera_start(fpu(self.camera_animation_start)) {
            self.camera_animation_pending = 0;
        }
        if self.selection[2] == 0 || self.replies.is_empty() {
            return;
        }
        let row = self.selection[0] as i32;
        let Some(slot) = usize::try_from(row).ok().and_then(|r| self.replies.get(r)).cloned() else { return };
        let speaker = if slot.dwords_a[1] != INVALID { slot.dwords_a[1] } else { self.talkers.speaker };
        let mut first = self.talkers.first_player;
        let ready = |host: &mut H, id: u32| host.object(id).and_then(|o| host.client_object(o)).is_some();
        let auto_continue = self.selection[3] == 0;
        if !ready(host, first) {
            if auto_continue {
                let fallback = crate::dialog_flow::player_client_id(host);
                if ready(host, fallback) {
                    first = fallback;
                }
            }
            if !ready(host, first) {
                return;
            }
        }
        if !ready(host, speaker) && !auto_continue {
            return;
        }
        for &(id, _) in &slot.participants {
            if !ready(host, id) {
                return;
            }
        }
        host.append_to_dialog_buffer(&slot.text, first);
        if self.selection[3] == 0 {
            self.handle_dialog_selection(host, row, self.selection[1]);
            return;
        }
        let reply = if row < 0 { -1 } else { host.reply_index(self.panel_3c, row) };
        let end = u32::from(row == -3);
        let (record, server) = self.reply_parties(host);
        if self.animated_cut == 0 {
            host.alloc_anim_now(self, slot.participants.len());
            for (i, &(id, animation)) in slot.participants.iter().enumerate() {
                host.set_anim_now(self, i, id, animation);
            }
            host.set_dialog_animations(self);
        }
        self.reply_to_server(host, server, record, reply, end, 1);
        self.selection[2] = 0;
    }

    /// The player's record (GetPlayerCreatureId, GetClientObjectByObjectId) and the server object of
    /// the conversation panel's, in the game's order.
    fn reply_parties<H: SelectionHost>(&mut self, host: &mut H) -> (Option<u32>, Option<H::Server>) {
        let player = host.player_creature_id();
        let record = host.player_record_id(player);
        let id = host.panel_275c(self.panel_3c);
        let server = host.client_to_server(id);
        (record, host.server_object(server))
    }

    /// The server told of the reply: its object's virtual method, the panel's and the record's
    /// +4 read, then ReplyDialog on what virtual method answers again.
    fn reply_to_server<H: SelectionHost>(&mut self, host: &mut H, server: Option<H::Server>, record: Option<u32>, reply: i32, end: u32, flag: u32) {
        let Some(s) = server else { return };
        if host.server_vf10(s).is_none() {
            return;
        }
        let value = host.panel_68(self.panel_3c);
        // the engine reads the record's +4 unchecked: a null record declines.
        let Some(player) = record else { return };
        if let Some(o) = host.server_vf10(s) {
            host.reply_dialog(o, player, reply, end, value, flag);
        }
    }

    pub fn handle_dialog_selection<H: SelectionHost>(&mut self, host: &mut H, row: i32, flag: u32) {
        self.selection[2] = 0;
        if row == -2 {
            self.close(host);
            return;
        }
        // Any other row outside the list reads outside the arrays in the engine.
        let Some(slot) = usize::try_from(row).ok().and_then(|r| self.replies.get(r)).cloned() else { return };
        let reply = host.reply_index(self.panel_3c, row);
        let end = u32::from(row == -3);
        let (record, server) = self.reply_parties(host);
        host.panel_vf80(self.panel_3c, &slot.text);
        if flag != 0 {
            host.alloc_anim_now(self, slot.participants.len());
        }
        for (i, &(id, animation)) in slot.participants.iter().enumerate() {
            host.set_anim_now(self, i, id, animation);
        }
        if slot.byte != 0 {
            let hold = u32::from(!matches!(slot.byte, 1 | 4));
            host.reply_fade(hold, fpu(slot.dwords_c[0]), fpu(slot.dwords_c[1]), slot.vector);
        }
        if flag != 0 {
            self.selection_camera(host, &slot);
        }
        if end != 0 {
            self.close(host);
        }
        self.reply_to_server(host, server, record, reply, end, 0);
    }

    /// HandleDialogSelection's part with its flag: the locks released, the talkers, the animations
    /// and the row's camera.
    fn selection_camera<H: SelectionHost>(&mut self, host: &mut H, slot: &ReplySlot) {
        self.release_orientation_locks(host);
        self.talkers.chosen(slot.dwords_a[1]);
        host.set_dialog_animations(self);
        let a = slot.dwords_a;
        if self.is_camera_dialog() {
            if !self.start_camera_animation(slot.word, fpu(slot.dwords_b[0]), host) {
                if !self.camera_ready {
                    self.ensure_camera(host);
                }
                let line = LineCamera { angle: a[2] as i32, camera_id: a[3] as i32, camera_height: fpu(a[4]), target_height: fpu(a[5]), wait: a[6], effect: slot.dwords_b[1] as i32 };
                self.looks(host, line);
            }
        } else if a[2] as i32 == crate::dialog_flow::PLACED_ANGLE {
            if !self.camera_ready {
                self.ensure_camera(host);
            }
            self.entry_placed_camera(host, a[3] as i32, a[6], slot.dwords_b[1] as i32);
            host.dialog_camera();
            host.dialog_camera_behaviour();
        }
    }

    pub fn reset_non_dependent_objects<H: ResetHost>(&mut self, host: &mut H) {
        let ids: Vec<u32> = self.non_dependent.iter().map(|s| s.0).collect();
        for id in ids {
            let Some(o) = host.object(id) else { continue };
            let Some(c) = host.client_object(o) else { continue };
            // Each node asked and cleared before the next is asked.
            let mut nodes = [None; 2];
            for (slot, which) in nodes.iter_mut().zip([0xff, 0xfe]) {
                *slot = host.node(c, which);
                if let Some(node) = *slot {
                    host.node_set(node, None, NODE_CLEARED);
                    host.node_vf24(node);
                }
            }
            // The name stays empty (and the animation unset) for an object that is neither.
            let mut name = Vec::new();
            let mut animation = RESET_ANIMATION;
            if host.creature(c).is_some() {
                name = host.animation_name(c, RESET_ANIMATION);
            }
            if let Some(p) = host.placeable(c) {
                if let Some(a) = host.server_placeable_animation(p) {
                    animation = a as u16;
                }
                name = host.animation_name(p, animation);
            }
            for node in nodes.into_iter().flatten() {
                host.node_set(node, Some(&name), NODE_NAMED);
            }
            // virtual method on the client object itself for a creature, on the CSWCPlaceable.
            if host.creature(c).is_some() {
                host.play_animation(c, animation);
            }
            if let Some(p) = host.placeable(c) {
                host.play_animation(p, animation);
            }
        }
        host.free_non_dependent_arrays();
        self.non_dependent.clear();
    }

    pub fn dialog_text(&mut self, text: &[u8]) -> Vec<u8> {
        // The CExoString's text, up to its first NUL.
        let text = &text[..text.iter().position(|&b| b == 0).unwrap_or(text.len())];
        let left = self.f30 as i32;
        if left > 0 {
            let Some(piece) = self.piece(self.f34 as i32 - left) else { return Vec::new() };
            self.f30 = (left - 1) as u32;
            return piece;
        }
        if !text.windows(2).any(|w| w == PIECE_MARK) {
            return text.to_vec();
        }
        let (count, held) = cut_pieces(text, &mut self.text_pieces);
        self.f34 = count as u32;
        if !held {
            return text.to_vec();
        }
        self.f30 = self.f34;
        let Some(piece) = self.piece(0) else { return Vec::new() };
        self.f30 = (count as i32 - 1) as u32;
        piece
    }

    fn piece(&self, slot: i32) -> Option<Vec<u8>> {
        usize::try_from(slot).ok().and_then(|s| self.text_pieces.get(s)).cloned()
    }

    pub fn script_camera<H: EntryHost>(&mut self, host: &mut H, camera_id: i32, effect: i32) {
        if self.dialog_state == 0 {
            return;
        }
        if self.panel_3c == self.panel_44 {
            if !self.camera_ready {
                self.ensure_camera(host);
            }
            self.entry_placed_camera(host, camera_id, self.wait_flags, effect);
            host.dialog_camera();
            host.dialog_camera_behaviour();
            return;
        }
        if !host.dialog_camera() || !self.cameras.iter().any(|c| c.id == camera_id) {
            return;
        }
        let (position, orientation, fov, f10c) = self.camera_slot_view(camera_id);
        let position = position.map(f32::to_bits);
        host.place_camera(crate::dialog_flow::PLACED_ANGLE, position, orientation.map(f32::to_bits), fov);
        self.placed = PlacedCamera { on: 1, position, f10c };
        let effect = if effect == -1 { -2 } else { effect };
        if effect != -2 {
            host.video_effect(effect);
        }
    }

    pub fn start_voice<H: VoiceHost>(&mut self, host: &mut H, lips: u32, resref: &[u8; 16]) -> bool {
        let Some(o) = host.object(self.talkers.speaker) else { return false };
        let Some(c) = host.client_object(o) else { return false };
        if resref[0] != 0 {
            if self.voice != 0 {
                host.destroy_voice(self.voice);
            }
            self.voice = host.new_voice();
            host.voice_priority(self.voice, VOICE_PRIORITY);
            let mut played = false;
            for kind in VOICE_KINDS {
                if host.play_voice(self.voice, resref, kind) {
                    played = true;
                    break;
                }
                if host.voice_debug() {
                    host.voice_missing(resref);
                }
            }
            if !played {
                host.start_lips(c, resref);
                return false;
            }
            self.lip_object = lips;
            self.lip_resref = resref.map(|b| b.to_ascii_lowercase());
        }
        self.voice_speaker = host.id(c);
        true
    }
}

/// cut of a text holding `##` into `pieces` (CExoString operator= on each slot in
/// turn): the text is walked from its start; at a `##`, or at the last character, a piece ends: the
/// last one takes the rest, any other the text before the mark less its last character (the space
/// before `##`), and the walk goes on three characters after the mark's start (past the space after
/// it); a piece starting with `##` (but for a lone last character), a ninth piece, and a mark that
/// ends the text stop the cut (the last as it holds, the others failing). Answers the pieces made and
/// whether the cut holds.
pub fn cut_pieces(text: &[u8], pieces: &mut [Vec<u8>; 8]) -> (usize, bool) {
    // the engine copies the CExoString's text up to its first NUL.
    let text = &text[..text.iter().position(|&b| b == 0).unwrap_or(text.len())];
    let at = |p: usize| text.get(p).copied().unwrap_or(0);
    let mut count = 0usize;
    let mut start = 0usize;
    let mut i = 0usize;
    while at(start + i) != 0 {
        let mark = at(start + i) == b'#' && at(start + i + 1) == b'#';
        let last = at(start + i + 1) == 0;
        if !(mark || last) {
            i += 1;
            continue;
        }
        if i == 0 && at(start + 1) != 0 {
            return (count, false);
        }
        let n = if last { i + 1 } else { i - 1 };
        let piece = text[start..start + n].to_vec();
        if count == MAX_PIECES {
            return (count, false);
        }
        pieces[count] = piece;
        count += 1;
        if last {
            i += 1;
        } else if at(start + i + 2) == 0 {
            break;
        } else {
            start += i + 3;
            i = 0;
        }
    }
    (count, true)
}

#[cfg(test)]
#[path = "dialog_update_tests.rs"]
mod tests;
