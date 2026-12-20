use crate::dialog_look::Talkers;
use crate::ingame_dialog_anim::DialogObjects;

/// The invalid object.
pub const INVALID: u32 = 0x7f00_0000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReplySlot {
    pub text: Vec<u8>,
    pub dwords_a: [u32; 7],
    /// : a word.
    pub word: u16,
    pub dwords_b: [u32; 2],
    /// : a byte.
    pub byte: u8,
    /// : three dwords (the fade colour).
    pub vector: [u32; 3],
    pub dwords_c: [u32; 2],
    pub participants: Vec<(u32, u16)>,
    pub participant_args: [u32; 3],
}

/// CGuiInGame's conversation state.
#[derive(Clone, Debug)]
pub struct InGameDialog {
    pub talkers: Talkers,
    pub anim_now: Vec<(u32, u16)>,
    pub anim_before: Vec<(u32, u16)>,
    pub non_dependent: Vec<(u32, String)>,
    pub replies: Vec<ReplySlot>,
    pub lock_orientation: Vec<u32>,
    pub lock_head: Vec<u32>,
    pub camera_ready: bool,
    pub camera_animation_on: bool,
    pub camera_model: bool,
    pub camera_animation: u16,
    pub camera_length: f32,
    pub fade_pending: bool,
    pub reading: u32,
    pub ambient: Option<String>,
    pub party_slots: [u32; 3],
    pub panel_3c: u32,
    pub panel_40: u32,
    /// : the computer conversation's panel.
    pub panel_44: u32,
    pub cameras: Vec<crate::dialog_orient::CameraSlot>,
    pub placed: crate::dialog_orient::PlacedCamera,
    /// : the close-up range (a float's bits).
    pub close_up_range: u32,
    pub wait_flags: u32,
    pub f18c: u32,
    /// : the video effect is held.
    pub effect_held: u32,
    pub manager: u32,
    pub panel_48: u32,
    pub panel_60: u32,
    pub panel_64: u32,
    pub panel_68: u32,
    /// : the panel CloseDialog asks the manager about before the leader is given back.
    pub panel_1c: u32,
    pub panel_4c: u32,
    pub camera_setup_arg: u32,
    pub owner: u32,
    /// : the line's voice; : the speaker whose lips wait for it; : the lip file.
    pub voice: u32,
    pub lip_object: u32,
    pub lip_resref: [u8; 16],
    pub panels_open: u32,
    pub dialog_open: u32,
    pub bark_pending: u32,
    pub bark_text: Vec<u8>,
    /// : the names of the objects the conversation leaves running, head first.
    pub ignore_names: Vec<Vec<u8>>,
    pub f30: u32,
    pub f34: u32,
    pub leader: u32,
    pub use_leader: u32,
    pub dialog_state: i32,
    pub animated_cut: u32,
    pub selection: [u32; 4],
    pub f14: u32,
    pub fb4: u32,
    pub text_pieces: [Vec<u8>; 8],
    pub camera_animation_pending: u32,
    pub camera_animation_start: u32,
    pub voice_speaker: u32,
}

impl Default for InGameDialog {
    fn default() -> InGameDialog {
        InGameDialog {
            talkers: Talkers::default(),
            anim_now: Vec::new(),
            anim_before: Vec::new(),
            non_dependent: Vec::new(),
            replies: Vec::new(),
            lock_orientation: Vec::new(),
            lock_head: Vec::new(),
            camera_ready: false,
            camera_animation_on: false,
            camera_model: false,
            camera_animation: 0,
            camera_length: 0.0,
            fade_pending: false,
            reading: 0,
            ambient: None,
            party_slots: [INVALID; 3],
            panel_3c: 0,
            panel_40: 0,
            panel_44: 0,
            cameras: Vec::new(),
            placed: crate::dialog_orient::PlacedCamera::default(),
            close_up_range: 0,
            wait_flags: 0,
            f18c: 0,
            effect_held: 0,
            manager: 0,
            panel_48: 0,
            panel_60: 0,
            panel_64: 0,
            panel_68: 0,
            panel_1c: 0,
            panel_4c: 0,
            camera_setup_arg: 0,
            owner: INVALID,
            voice: 0,
            lip_object: INVALID,
            lip_resref: [0; 16],
            panels_open: 0,
            dialog_open: 0,
            bark_pending: 0,
            bark_text: Vec::new(),
            ignore_names: Vec::new(),
            f30: 0,
            f34: 0,
            leader: INVALID,
            use_leader: 0,
            dialog_state: 0,
            animated_cut: 0,
            selection: [0; 4],
            f14: 0,
            fb4: 0,
            text_pieces: Default::default(),
            camera_animation_pending: 0,
            camera_animation_start: 0,
            voice_speaker: INVALID,
        }
    }
}

/// What the camera functions ask of the module and the camera code.
pub trait CameraHost {
    /// CClientExoApp::GetModule is not null.
    fn module(&mut self) -> bool;
    fn prepare_camera(&mut self, arg: u32);
    /// : loads the DLG's camera model.
    fn load_camera_model(&mut self, resref: &str);
    /// when its virtual method answers
    /// on what it answers.
    fn owner_camera_started(&mut self, owner: u32);
    /// (return value): the camera animation's length for the speaker
    /// `time` is the float's bits as the engine pushes them (fld / fstp).
    fn camera_animation_length(&mut self, animation: u16, time: u32, speaker: u32) -> f32;
}

/// What the ambient track needs of the sound system.
pub trait AmbientHost {
    /// Destroys the streaming source (no fade).
    fn destroy_ambient(&mut self);
    /// A streaming source of priority group 4 plays `resref` (Play(resref, 8, 0, 1, 0)).
    fn play_ambient(&mut self, resref: &str);
    /// CClientExoApp::FadeAndStopStreamingSoundSource(source, ms).
    fn fade_and_stop_ambient(&mut self, ms: u32);
}

impl InGameDialog {

    /// (`count` slots of the non-dependent objects' list): an empty count changes
    /// nothing and answers 0; else the old arrays are freed, the count set and the slots made (an
    /// id the caller sets, an empty CResRef), 1.
    pub fn alloc_non_dependent(&mut self, count: usize) -> bool {
        if count == 0 {
            return false;
        }
        self.non_dependent = vec![(0, String::new()); count];
        true
    }

    pub fn set_non_dependent(&mut self, slot: usize, id: u32, resref: &str) {
        if let Some(s) = self.non_dependent.get_mut(slot) {
            let mut end = resref.len().min(16);
            while !resref.is_char_boundary(end) {
                end -= 1;
            }
            *s = (id, resref[..end].to_ascii_lowercase());
        }
    }

    /// : frees the previous node's list.
    pub fn clear_anim_before(&mut self) {
        self.anim_before.clear();
    }

    /// : frees the current node's list.
    pub fn clear_anim_now(&mut self) {
        self.anim_now.clear();
    }

    /// : the current list becomes the previous (the old previous freed first).
    pub fn copy_now_to_before(&mut self) {
        self.anim_before = self.anim_now.clone();
    }

    /// (`count` slots for the new node's participants): the current list is copied to
    /// the previous and freed; an empty count stops there (answers 0), else the new arrays are
    /// made (1).
    pub fn alloc_anim_now(&mut self, count: usize) -> bool {
        self.copy_now_to_before();
        self.clear_anim_now();
        if count == 0 {
            return false;
        }
        self.anim_now = vec![(0, 0); count];
        true
    }

    /// : a slot of the current list; out of range does nothing.
    pub fn set_anim_now(&mut self, slot: usize, id: u32, animation: u16) {
        if let Some(s) = self.anim_now.get_mut(slot) {
            *s = (id, animation);
        }
    }


    /// : the list freed, then `count` empty slots (1 when every array was made).
    pub fn alloc_replies(&mut self, count: usize) -> bool {
        self.free_replies();
        self.replies = vec![ReplySlot::default(); count];
        true
    }

    pub fn set_reply(&mut self, slot: usize, mut reply: ReplySlot) {
        use crate::dialog_orient::fpu;
        if let Some(s) = self.replies.get_mut(slot) {
            reply.dwords_a[4] = fpu(reply.dwords_a[4]);
            reply.dwords_a[5] = fpu(reply.dwords_a[5]);
            reply.dwords_b[0] = fpu(reply.dwords_b[0]);
            reply.dwords_c = reply.dwords_c.map(fpu);
            *s = reply;
        }
    }

    /// : the arrays freed, the count 0.
    pub fn free_replies(&mut self) {
        self.replies.clear();
    }


    /// (SetLockOrientationInDialog's client half, `on` = the argument is 1): an
    /// object that resolves and is a client object goes on the head 's list unless it is
    /// there; any other argument takes the first entry that matches off.
    pub fn set_lock_orientation<W: DialogObjects>(&mut self, w: &W, id: u32, on: i32) {
        if on == 1 {
            if w.resolves(id) && w.is_client_object(id) && !self.lock_orientation.contains(&id) {
                self.lock_orientation.insert(0, id);
            }
        } else if let Some(i) = self.lock_orientation.iter().position(|&o| o == id) {
            self.lock_orientation.remove(i);
        }
    }

    /// (SetLockHeadFollowInDialog): the same on list; a creature put on it
    /// stops looking (CSWCCreature::LookAt(0x7f000000, 0)).
    pub fn set_lock_head_follow<W: DialogObjects>(&mut self, w: &mut W, id: u32, on: i32) {
        if on == 1 {
            if w.resolves(id) && w.is_client_object(id) && !self.lock_head.contains(&id) {
                self.lock_head.insert(0, id);
                if w.is_creature(id) {
                    w.look_at_nothing(id);
                }
            }
        } else if let Some(i) = self.lock_head.iter().position(|&o| o == id) {
            self.lock_head.remove(i);
        }
    }

    pub fn may_turn(&self, id: u32) -> bool {
        id != INVALID && !self.lock_orientation.contains(&id)
    }

    pub fn may_look(&self, id: u32) -> bool {
        id != INVALID && !self.lock_head.contains(&id)
    }


    pub fn is_camera_dialog(&self) -> bool {
        self.panel_3c != 0 && self.panel_3c == self.panel_40
    }

    pub fn ensure_camera(&mut self, host: &mut impl CameraHost) -> bool {
        if !self.camera_ready {
            if host.module() {
                host.prepare_camera(self.camera_setup_arg);
            }
            self.camera_ready = true;
        }
        self.camera_ready
    }

    /// : the DLG's camera model (`resref` valid) loaded once.
    pub fn load_camera_model(&mut self, resref: &str, host: &mut impl CameraHost) {
        if !resref.is_empty() && !self.camera_model && host.module() {
            host.load_camera_model(resref);
            self.camera_model = true;
        }
    }

    pub fn start_camera_animation(&mut self, animation: u16, time: u32, host: &mut impl CameraHost) -> bool {
        if self.camera_model && crate::ingame_dialog_anim::camera_animation_range(animation) && host.module() {
            self.camera_animation_on = true;
            self.camera_ready = false;
            self.camera_animation = animation;
            host.owner_camera_started(self.owner);
            self.camera_length = host.camera_animation_length(animation, crate::dialog_orient::fpu(time), self.talkers.speaker);
            return true;
        }
        false
    }


    /// CGuiInGame::LoadAmbientTrackForDialog: the old source destroyed; a valid resref starts a
    /// new one.
    pub fn load_ambient_track(&mut self, resref: &str, host: &mut impl AmbientHost) {
        if self.ambient.take().is_some() {
            host.destroy_ambient();
        }
        if !resref.is_empty() {
            host.play_ambient(resref);
            self.ambient = Some(resref.to_string());
        }
    }

    /// CGuiInGame::FadeAndStopDialogAmbientTrack: a playing track fades out over 500 ms and is
    /// destroyed.
    pub fn fade_and_stop_ambient(&mut self, host: &mut impl AmbientHost) {
        if self.ambient.take().is_some() {
            host.fade_and_stop_ambient(500);
            host.destroy_ambient();
        }
    }
}

/// The spaces takes off a reply's text after ParseStr, one at a time from the front
/// and then from the back; nothing is taken from an empty text (the row is stored as it is).
pub fn trim_reply(text: &[u8]) -> Vec<u8> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut t = text;
    while t.first() == Some(&b' ') {
        t = &t[1..];
    }
    while t.last() == Some(&b' ') {
        t = &t[..t.len() - 1];
    }
    t.to_vec()
}

#[cfg(test)]
#[path = "ingame_dialog_tests.rs"]
mod tests;
