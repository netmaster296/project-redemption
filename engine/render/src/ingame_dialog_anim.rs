//! - **CanPlayDialogAnimations**: [`can_play_dialog_animations`].

use crate::ingame_dialog::{INVALID, InGameDialog};
use tsl_formats::twoda::TwoDA;

/// The pause every conversation animation hands back to (CSWCObject animation 10000).
pub const PAUSE: u16 = 10000;
/// The pause of a listener who plays dialogue animations (0x272e; 0x27ab injured) and of a
/// speaker (0x2736; 0x27aa).
pub const LISTENER_PAUSE: u16 = 0x272e;
pub const LISTENER_PAUSE_INJURED: u16 = 0x27ab;
pub const SPEAKER_PAUSE: u16 = 0x2736;
pub const SPEAKER_PAUSE_INJURED: u16 = 0x27aa;

/// : an entry's camera animation (1000 to 0x6bf).
pub fn camera_animation_range(id: u16) -> bool {
    (1000..=0x6bf).contains(&id)
}

/// : the looping part of that range (0x578 to 0x6bf).
pub fn camera_animation_loops(id: u16) -> bool {
    (0x578..=0x6bf).contains(&id)
}

/// : the fire-and-forget part (1000 to 0x52f).
pub fn fire_and_forget_range(id: u16) -> bool {
    (1000..=0x52f).contains(&id)
}

fn cell(t: &TwoDA, row: usize, column: &str) -> Option<i32> {
    use tsl_world::crt::{atol, scan_int};
    let v = t.get(row, column)?.as_bytes();
    if !t.is_text() {
        return Some(scan_int(v, false).unwrap_or(0));
    }
    if v.len() > 2 && v[0] == b'0' && matches!(v[1], b'x' | b'X') { scan_int(v, true) } else { Some(atol(v)) }
}

/// animations.2da's Looping / Dialog / FireForget and DialogAnimations.2da's Dialog / FireForget /
/// Looping / Overlay by row, with the second table's row count.
#[derive(Clone, Debug, Default)]
pub struct DialogAnimTables {
    /// animations.2da: Looping, Dialog, FireForget.
    animations: Vec<[Option<i32>; 3]>,
    /// DialogAnimations.2da: Dialog, FireForget, Looping, Overlay.
    dialog: Vec<[Option<i32>; 4]>,
}

impl DialogAnimTables {
    pub fn new(animations: &TwoDA, dialog_animations: Option<&TwoDA>) -> DialogAnimTables {
        DialogAnimTables {
            animations: (0..animations.rows()).map(|r| [cell(animations, r, "looping"), cell(animations, r, "dialog"), cell(animations, r, "fireforget")]).collect(),
            dialog: dialog_animations.map_or_else(Vec::new, |t| (0..t.rows()).map(|r| [cell(t, r, "dialog"), cell(t, r, "fireforget"), cell(t, r, "looping"), cell(t, r, "overlay")]).collect()),
        }
    }

    /// `*(*(*(g_pRules + 0x130) + 0xf0) + 0x24)`: DialogAnimations.2da's rows.
    pub fn dialog_rows(&self) -> usize {
        self.dialog.len()
    }

    /// The row of DialogAnimations.2da a number names (`param_1 + 0xd8f0` as a short), when it
    /// is in 10000 .. 10000 + rows.
    fn dialog_row(&self, id: u16) -> Option<usize> {
        if id < 10000 || (self.dialog.len() as i32 + 10000) <= i32::from(id) { None } else { Some((id - 10000) as usize) }
    }

    fn plain(&self, id: u16, column: usize) -> Option<i32> {
        self.animations.get(id as usize).and_then(|r| r[column])
    }

    /// CGuiInGame::IsLoopingDialogAnimation.
    pub fn is_looping(&self, id: u16) -> bool {
        if let Some(row) = self.dialog_row(id) {
            let r = &self.dialog[row];
            return matches!((r[2], r[0]), (Some(a), Some(b)) if a != 0 && b != 0);
        }
        match (self.plain(id, 0), self.plain(id, 1)) {
            (Some(looping), Some(dialog)) if looping != 0 && dialog != 0 => true,
            _ => camera_animation_loops(id),
        }
    }

    /// CGuiInGame::IsFireForgetDialogAnimation.
    pub fn is_fire_and_forget(&self, id: u16) -> bool {
        if let Some(row) = self.dialog_row(id) {
            let r = &self.dialog[row];
            return matches!((r[1], r[0]), (Some(a), Some(b)) if a != 0 && b != 0);
        }
        match (self.plain(id, 2), self.plain(id, 1)) {
            (Some(ff), Some(dialog)) if ff != 0 && dialog != 0 => true,
            _ => fire_and_forget_range(id),
        }
    }

    /// CGuiInGame::IsOverlayDialogAnimation: only DialogAnimations.2da's rows.
    pub fn is_overlay(&self, id: u16) -> bool {
        let Some(row) = self.dialog_row(id) else { return false };
        let r = &self.dialog[row];
        matches!((r[3], r[0]), (Some(a), Some(b)) if a != 0 && b != 0)
    }
}

/// What CGuiInGame::CanPlayDialogAnimations finds behind a client object id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerObject {
    /// (the server object of ClientToServerObjectId) is null.
    Missing,
    /// An object that is not a creature.
    NotCreature,
    /// A creature: CSWSCreature::IsDebilitated(0), its virtual method, whether
    /// (dword 0x46b) is set and its virtual method(0) (a short).
    Creature { debilitated: bool, vf94: bool, f11ac: bool, vf9c: i16 },
}

/// CanPlayDialogAnimations: the invalid object plays; a missing server object does not; an
/// object that isn't a creature does; a creature does not when debilitated, when its
/// virtual method answers yes, or when is set and virtual method(0) is below 1.
pub fn can_play_dialog_animations(id: u32, server: impl FnOnce(u32) -> ServerObject) -> bool {
    if id == INVALID {
        return true;
    }
    match server(id) {
        ServerObject::Missing => false,
        ServerObject::NotCreature => true,
        ServerObject::Creature { debilitated, vf94, f11ac, vf9c } => {
            if debilitated || vf94 {
                return false;
            }
            let blocked = if f11ac { vf9c < 1 } else { false };
            !blocked
        }
    }
}

pub trait DialogObjects {
    /// is not null.
    fn resolves(&self, id: u32) -> bool;
    /// The game object's virtual method is not null (a CSWCObject).
    fn is_client_object(&self, id: u32) -> bool;
    /// virtual method is not null (a creature).
    fn is_creature(&self, id: u32) -> bool;
    /// virtual method is not null (a placeable).
    fn is_placeable(&self, id: u32) -> bool;
    /// virtual method (not identified) answers yes.
    fn vf14(&self, id: u32) -> bool;
    /// CanPlayDialogAnimations of the creature's client id (+4).
    fn can_play(&self, id: u32) -> bool;
    /// CSWCCreature::IsInjured.
    fn is_injured(&self, id: u32) -> bool;
    /// CSWCObject::GetCurrentAnimation.
    fn current_animation(&self, id: u32) -> u16;
    /// virtual method(animation, 0, keep): CSWCObject::SetAnimation.
    fn set_animation(&mut self, id: u32, animation: u16, keep: bool);
    /// virtual method(animation, 0): the fire-and-forget queue.
    fn add_fire_and_forget(&mut self, id: u32, animation: u16);
    /// CSWCObject::AbortFireForgetAnimation(0).
    fn abort_fire_and_forget(&mut self, id: u32);
    /// CSWCObject::RemoveAllFireForgetAnimations.
    fn remove_all_fire_and_forget(&mut self, id: u32);
    /// CSWCCreature::AnimateFireAndForget.
    fn animate_fire_and_forget(&mut self, id: u32);
    /// CSWCCreature::LookAt(0x7f000000, 0).
    fn look_at_nothing(&mut self, id: u32);
    /// The object's (`piVar[0x15]`) set to 0.
    fn clear_field_54(&mut self, id: u32);
    /// The anim base's virtual method (CSWCAnimBase virtual function #28) with its flag.
    fn anim_base_flag(&mut self, id: u32, on: bool);
    /// The placeable's server placeable animation (`GetServerPlaceable-> & 0xffff`)
    /// None where it has none.
    fn placeable_animation(&self, id: u32) -> Option<u16>;
    /// CSWParty::GetCharacter(index): the client id of the party's character (+4).
    fn party_character(&self, index: usize) -> Option<u32>;
}

/// Non-standing script-assigned looping poses (meditating, worship, sleeping, seated in a chair)
/// that passive mid-dialog talker resets/pauses (without an explicit `AnimList` entry) must not
/// yank back to standing `PAUSE` / `listen`.
fn is_script_loop_pose(anim: u16) -> bool {
    matches!(anim, 0x2730 | 0x2731 | 0x2799 | 0x28b2 | 0x28b3 | 0x28b8..=0x28bc)
}

/// Block 1 of ResetTalkAnimations: a talker handed back to its pause. For an object that is
/// not a creature the pause is set unless the object's virtual method answers yes; a creature
/// must be able to play dialogue animations. The anim base flag is cleared in both.
fn reset_talker<W: DialogObjects>(w: &mut W, id: u32, preserve_pose: bool) {
    if !w.resolves(id) || !w.is_client_object(id) {
        return;
    }
    if !w.is_creature(id) {
        if w.current_animation(id) != PAUSE && !w.vf14(id) {
            w.set_animation(id, PAUSE, true);
        }
        w.anim_base_flag(id, false);
    } else if w.can_play(id) {
        let cur = w.current_animation(id);
        if cur != PAUSE && !(preserve_pose && is_script_loop_pose(cur)) {
            w.set_animation(id, PAUSE, true);
        }
        w.anim_base_flag(id, false);
    }
}

/// Block 2 of SetDialogAnimations: a talker nobody animated this node plays its pause (the
/// listener 0x272e / injured 0x27ab, the speaker 0x2736 / 0x27aa).
fn pause_talker<W: DialogObjects>(w: &mut W, id: u32, healthy: u16, injured: u16) {
    if !w.resolves(id) || !w.is_client_object(id) || !w.is_creature(id) || !w.can_play(id) {
        return;
    }
    if is_script_loop_pose(w.current_animation(id)) {
        return;
    }
    w.anim_base_flag(id, true);
    if w.current_animation(id) != PAUSE {
        w.abort_fire_and_forget(id);
        w.set_animation(id, PAUSE, true);
    }
    let animation = if w.is_injured(id) { injured } else { healthy };
    w.set_animation(id, animation, false);
}

/// The body ResetDialogAnimations and SetDialogAnimations' first loop share: an object that has
/// no animation any more is put back (a creature to its pause, a placeable to its own).
fn put_back<W: DialogObjects>(w: &mut W, id: u32) {
    if w.is_creature(id) && w.can_play(id) {
        w.clear_field_54(id);
        if w.current_animation(id) != PAUSE {
            w.set_animation(id, PAUSE, true);
        }
        w.anim_base_flag(id, false);
    }
    if w.is_placeable(id)
        && let Some(own) = w.placeable_animation(id)
    {
        w.clear_field_54(id);
        w.set_animation(id, own, false);
        w.anim_base_flag(id, false);
    }
}

impl InGameDialog {
    /// CGuiInGame::ResetDialogAnimations: every object of the previous node's list
    /// is put back.
    pub fn reset_dialog_animations<W: DialogObjects>(&self, w: &mut W) {
        for &(id, _) in &self.anim_before {
            if w.resolves(id) {
                put_back(w, id);
            }
        }
    }

    /// CGuiInGame::ResetTalkAnimations: the speaker before and the listener
    /// before go back to their pauses.
    pub fn reset_talk_animations<W: DialogObjects>(&self, w: &mut W) {
        reset_talker(w, self.talkers.speaker_before, false);
        reset_talker(w, self.talkers.listener_before, false);
    }

    pub fn dialog_animations_ready(&self, mut animation_dialog: impl FnMut(u32) -> Option<bool>) -> bool {
        for &(id, _) in &self.anim_now {
            if animation_dialog(id) == Some(false) {
                return false;
            }
        }
        true
    }

    pub fn reset_non_dependent<W: DialogObjects>(&mut self, w: &mut W, mut reset: impl FnMut(&mut W, u32, u16)) {
        let ids: Vec<u32> = self.non_dependent.iter().map(|s| s.0).collect();
        for id in ids {
            if !w.resolves(id) || !w.is_client_object(id) {
                continue;
            }
            let mut animation = PAUSE;
            if w.is_placeable(id) {
                animation = w.placeable_animation(id).unwrap_or(PAUSE);
            }
            reset(w, id, animation);
            if w.is_creature(id) {
                w.set_animation(id, animation, false);
            }
            if w.is_placeable(id) {
                w.set_animation(id, animation, false);
            }
        }
        self.non_dependent.clear();
    }

    /// CGuiInGame::SetDialogAnimations: the node's animations (the current list)
    /// against the previous node's.
    ///
    /// 1. The three party characters of the last call lose the anim base flag.
    /// 2. Each object of the previous list that the current list no longer holds is put back
    /// the speaker before and the listener before, when the previous list did not hold them
    /// go to their pauses.
    /// 3. Each object of the current list whose animation changed (or that is new) plays it: a
    /// creature that can play it (looping: held, looks at nothing, the pause first, then the
    /// animation; fire-and-forget: queued, and for 1000..=0x52f the queue is cleared and
    /// AnimateFireAndForget runs), then a placeable the same way.
    /// 4. The listener and the speaker, when the current list did not hold them, play their
    /// pauses.
    /// 5. The party's three characters get the flag and are remembered.
    pub fn set_dialog_animations<W: DialogObjects>(&mut self, w: &mut W, t: &DialogAnimTables) {
        for slot in &mut self.party_slots {
            let id = *slot;
            if w.resolves(id) && w.is_creature(id) {
                w.anim_base_flag(id, false);
                *slot = INVALID;
            }
        }
        let (speaker, listener) = (self.talkers.speaker, self.talkers.listener);
        let (speaker_before, listener_before) = (self.talkers.speaker_before, self.talkers.listener_before);
        let mut listener_before_seen = false;
        let mut speaker_before_seen = false;
        for &(id, _) in &self.anim_before {
            if !w.resolves(id) {
                continue;
            }
            let still = self.anim_now.iter().any(|s| s.0 == id);
            if id == listener_before {
                listener_before_seen = true;
            }
            if id == speaker_before {
                speaker_before_seen = true;
            }
            if !still {
                put_back(w, id);
            }
        }
        if !listener_before_seen {
            reset_talker(w, listener_before, true);
        }
        if !speaker_before_seen {
            reset_talker(w, speaker_before, true);
        }
        let mut listener_seen = false;
        let mut speaker_seen = false;
        let now = self.anim_now.clone();
        for &(id, animation) in &now {
            if !w.resolves(id) {
                continue;
            }
            let before = self.anim_before.iter().find(|s| s.0 == id).map(|s| s.1);
            if id == listener {
                listener_seen = true;
            }
            if id == speaker {
                speaker_seen = true;
            }
            if before.is_some_and(|b| b == animation) {
                continue;
            }
            if w.is_creature(id) && w.can_play(id) {
                if t.is_looping(animation) {
                    w.clear_field_54(id);
                    w.anim_base_flag(id, true);
                    w.look_at_nothing(id);
                    if w.current_animation(id) != PAUSE {
                        if t.is_overlay(animation) {
                            w.abort_fire_and_forget(id);
                        }
                        w.set_animation(id, PAUSE, true);
                    }
                    w.set_animation(id, animation, false);
                }
                if t.is_fire_and_forget(animation) {
                    w.clear_field_54(id);
                    w.anim_base_flag(id, true);
                    w.look_at_nothing(id);
                    if w.current_animation(id) != PAUSE {
                        w.set_animation(id, PAUSE, true);
                    }
                    if !fire_and_forget_range(animation) {
                        w.add_fire_and_forget(id, animation);
                    } else {
                        w.abort_fire_and_forget(id);
                        w.remove_all_fire_and_forget(id);
                        w.add_fire_and_forget(id, animation);
                        w.animate_fire_and_forget(id);
                    }
                }
            }
            if w.is_placeable(id) {
                if t.is_looping(animation) {
                    w.clear_field_54(id);
                    w.anim_base_flag(id, true);
                    if w.current_animation(id) != PAUSE {
                        w.set_animation(id, PAUSE, false);
                    }
                    w.set_animation(id, animation, false);
                }
                if t.is_fire_and_forget(animation) {
                    w.clear_field_54(id);
                    w.anim_base_flag(id, true);
                    if w.current_animation(id) != PAUSE {
                        w.set_animation(id, PAUSE, false);
                    }
                    if !fire_and_forget_range(animation) {
                        w.add_fire_and_forget(id, animation);
                    } else {
                        w.abort_fire_and_forget(id);
                        w.remove_all_fire_and_forget(id);
                        w.add_fire_and_forget(id, animation);
                    }
                }
            }
        }
        if !listener_seen {
            pause_talker(w, listener, LISTENER_PAUSE, LISTENER_PAUSE_INJURED);
        }
        if !speaker_seen {
            pause_talker(w, speaker, SPEAKER_PAUSE, SPEAKER_PAUSE_INJURED);
        }
        for i in 0..3 {
            match w.party_character(i) {
                None => self.party_slots[i] = INVALID,
                Some(id) => {
                    w.anim_base_flag(id, true);
                    self.party_slots[i] = id;
                }
            }
        }
    }

    pub fn close_dialog<W: DialogObjects>(&mut self, w: &mut W, reset: impl FnMut(&mut W, u32, u16)) {
        for id in [self.talkers.speaker, self.talkers.listener] {
            if w.resolves(id) && w.is_creature(id) {
                w.look_at_nothing(id);
            }
        }
        self.talkers.speaker_before = self.talkers.speaker;
        self.talkers.speaker = INVALID;
        self.talkers.listener_before = self.talkers.listener;
        self.talkers.listener = INVALID;
        self.reset_dialog_animations(w);
        self.reset_talk_animations(w);
        self.panel_3c = self.panel_40;
        self.reset_non_dependent(w, reset);
        self.free_replies();
        self.clear_anim_now();
        self.clear_anim_before();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct FakeObjects {
        cur: HashMap<u32, u16>,
    }

    impl DialogObjects for FakeObjects {
        fn resolves(&self, id: u32) -> bool {
            self.cur.contains_key(&id)
        }
        fn is_client_object(&self, id: u32) -> bool {
            self.cur.contains_key(&id)
        }
        fn is_creature(&self, _: u32) -> bool {
            true
        }
        fn is_placeable(&self, _: u32) -> bool {
            false
        }
        fn vf14(&self, _: u32) -> bool {
            false
        }
        fn can_play(&self, _: u32) -> bool {
            true
        }
        fn is_injured(&self, _: u32) -> bool {
            false
        }
        fn current_animation(&self, id: u32) -> u16 {
            *self.cur.get(&id).unwrap_or(&0)
        }
        fn set_animation(&mut self, id: u32, animation: u16, _keep: bool) {
            self.cur.insert(id, animation);
        }
        fn add_fire_and_forget(&mut self, _: u32, _: u16) {}
        fn abort_fire_and_forget(&mut self, _: u32) {}
        fn remove_all_fire_and_forget(&mut self, _: u32) {}
        fn animate_fire_and_forget(&mut self, _: u32) {}
        fn clear_field_54(&mut self, _: u32) {}
        fn anim_base_flag(&mut self, _: u32, _: bool) {}
        fn look_at_nothing(&mut self, _: u32) {}
        fn placeable_animation(&self, _: u32) -> Option<u16> {
            None
        }
        fn party_character(&self, _: usize) -> Option<u32> {
            None
        }
    }

    #[test]
    fn script_meditate_pose_preserved_mid_dialog_and_reset_on_close() {
        let mut dlg = InGameDialog::default();
        let pc = 0x10;
        let kreia = 0x20;
        let grenn_ph = 0x30;
        let mut objs = FakeObjects { cur: HashMap::from([(pc, 0x28b2), (kreia, PAUSE), (grenn_ph, PAUSE)]) };
        let table = DialogAnimTables::default();

        // E1: listener = PC (meditating 0x28b2), no AnimList -> pause_talker must preserve 0x28b2.
        dlg.talkers.speaker = grenn_ph;
        dlg.talkers.listener = pc;
        dlg.set_dialog_animations(&mut objs, &table);
        assert_eq!(objs.cur[&pc], 0x28b2, "E1 pause_talker must not stand up meditating PC");

        // E2: listener_before = PC, speaker = Kreia -> reset_talker mid-dialog must preserve 0x28b2.
        dlg.talkers.speaker_before = grenn_ph;
        dlg.talkers.listener_before = pc;
        dlg.talkers.speaker = kreia;
        dlg.talkers.listener = grenn_ph;
        dlg.set_dialog_animations(&mut objs, &table);
        assert_eq!(objs.cur[&pc], 0x28b2, "E2 reset_talker must not stand up meditating PC");

        // CloseDialog: reset_talk_animations resets listener_before/speaker_before back to standing PAUSE.
        dlg.talkers.listener = pc;
        dlg.close_dialog(&mut objs, |_, _, _| {});
        assert_eq!(objs.cur[&pc], PAUSE, "CloseDialog should stand up talker when conversation ends");
    }
}
