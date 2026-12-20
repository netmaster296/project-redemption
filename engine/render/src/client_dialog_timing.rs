/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;

/// The app fields the timing reads and writes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DialogFields {
    pub can_send: u32,
    pub last_ms: i32,
    pub ready: u32,
    pub participants_ready: u32,
    pub flags_37c: u32,
    pub asked: i32,
    pub asked_byte: u8,
    pub flags_384: u32,
    pub rumble_paused: u32,
}

/// What the functions reach in the game.
pub trait DialogHost {
    /// `*!= 0`: the server exists.
    fn server_exists(&mut self) -> bool;
    /// CServerExoApp::GetPauseState(2): a player's pause is on.
    fn server_pause_state_player(&mut self) -> u32;
    fn gui_dialog_up(&mut self) -> u32;
    fn gui_f102c(&mut self) -> u32;
    /// CExoInput::PauseRumble / UnpauseRumble and.
    fn pause_rumble(&mut self);
    fn unpause_rumble(&mut self);
    fn audio_pause_stack(&mut self, a: u32, b: u32);
    /// The pause timer's snapshot time, 64 bits.
    fn pause_snapshot_time(&mut self) -> i64;
    /// : the server object for a server id, 0 for none; its dispatch table (the creature
    /// cast); CSWSCreature::SetActivity(1, 0, 1) and the call dispatch table (1, 0, 1).
    fn server_object(&mut self, id: u32) -> u32;
    fn as_creature(&mut self, object: u32) -> u32;
    fn set_activity(&mut self, creature: u32);
    fn client_object_owner(&mut self, server_id: u32) -> Option<u32>;
    /// The dialogue's participant count, and : the participant's id and
    /// whether it is the flagged kind.
    fn participant_count(&mut self, dialog: u32) -> i32;
    fn participant(&mut self, dialog: u32, i: i32) -> (u32, u32);
    fn client_object_owner_of_client_id(&mut self, id: u32) -> Option<u32>;
    fn begin_participants(&mut self, dialog: u32) -> Option<u32>;
}

/// GetPausedByCombat: the server's player pause, 0 without a server.
pub fn paused_by_combat<H: DialogHost + ?Sized>(h: &mut H) -> u32 {
    if h.server_exists() { h.server_pause_state_player() } else { 0 }
}

pub fn set_paused_by_combat<H: DialogHost + ?Sized>(h: &mut H, f: &mut DialogFields, pause: i32, byte: u8, forced: i32) {
    let dialog = h.gui_dialog_up();
    if !((dialog == 1 && pause == 0) || byte == 13 || dialog == 0 || forced == 1) {
        return;
    }
    let now = paused_by_combat(h) as i32;
    if (f.flags_37c >> 2) & 1 == 0 && now != pause {
        f.flags_37c |= 4;
        f.asked_byte = byte;
        f.asked = pause;
        if byte != 3 {
            if pause == 1 {
                h.pause_rumble();
                h.audio_pause_stack(2, 0);
                f.rumble_paused = 1;
            } else {
                h.unpause_rumble();
                h.audio_pause_stack(0, 0);
                f.rumble_paused = 0;
            }
        }
    }
}

/// SetCanSendDialog: the flag, and the pause timer's snapshot time in milliseconds
/// (`__alldiv(time, 1000)`, the low word).
pub fn set_can_send_dialog<H: DialogHost + ?Sized>(h: &mut H, f: &mut DialogFields, on: u32) {
    f.can_send = on;
    f.last_ms = (h.pause_snapshot_time() / 1000) as i32;
}

pub fn dialog_ready<H: DialogHost + ?Sized>(h: &mut H, f: &mut DialogFields, speaker: u32, listener: u32, dialog: u32) -> bool {
    for id in [listener, speaker] {
        let o = h.server_object(id);
        if o != 0 && h.as_creature(o) != 0 && h.gui_f102c() == 0 {
            let c = h.as_creature(o);
            h.set_activity(c);
        }
    }
    if paused_by_combat(h) != 0 || f.flags_384 & 1 != 0 {
        return false;
    }
    if f.ready != 0 {
        return true;
    }
    if f.can_send == 0 || f.last_ms == 0 {
        return false;
    }
    let now = (h.pause_snapshot_time() / 1000) as i32;
    if (now.wrapping_sub(f.last_ms) as u32) < 0x3e9 {
        return false;
    }
    f.last_ms = now.wrapping_sub(2000);
    for id in [speaker, listener] {
        if id != INVALID && h.client_object_owner(id).is_none() {
            return false;
        }
    }
    if f.participants_ready == 0 {
        for i in 0..h.participant_count(dialog) {
            let (id, flagged) = h.participant(dialog, i);
            if flagged == 0 && h.client_object_owner_of_client_id(id).is_none() {
                return false;
            }
        }
        let Some(ready) = h.begin_participants(dialog) else { return false };
        f.participants_ready = ready;
        if ready == 0 {
            return false;
        }
    }
    f.ready = 1;
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Host {
        server: bool,
        paused: u32,
        dialog_up: u32,
        f102c: u32,
        time_ms: i64,
        log: Vec<String>,
        missing_owner: Vec<u32>,
        participants: Vec<(u32, u32)>,
        begin_ok: Option<u32>,
    }

    impl DialogHost for Host {
        fn server_exists(&mut self) -> bool {
            self.server
        }
        fn server_pause_state_player(&mut self) -> u32 {
            self.paused
        }
        fn gui_dialog_up(&mut self) -> u32 {
            self.dialog_up
        }
        fn gui_f102c(&mut self) -> u32 {
            self.f102c
        }
        fn pause_rumble(&mut self) {
            self.log.push("pause rumble".into());
        }
        fn unpause_rumble(&mut self) {
            self.log.push("unpause rumble".into());
        }
        fn audio_pause_stack(&mut self, a: u32, b: u32) {
            self.log.push(format!("internal"));
        }
        fn pause_snapshot_time(&mut self) -> i64 {
            self.time_ms * 1000
        }
        fn server_object(&mut self, id: u32) -> u32 {
            if id == INVALID { 0 } else { id }
        }
        fn as_creature(&mut self, object: u32) -> u32 {
            object
        }
        fn set_activity(&mut self, creature: u32) {
            self.log.push(format!("activity {creature}"));
        }
        fn client_object_owner(&mut self, id: u32) -> Option<u32> {
            if self.missing_owner.contains(&id) { None } else { Some(1) }
        }
        fn participant_count(&mut self, _: u32) -> i32 {
            self.participants.len() as i32
        }
        fn participant(&mut self, _: u32, i: i32) -> (u32, u32) {
            self.participants[i as usize]
        }
        fn client_object_owner_of_client_id(&mut self, id: u32) -> Option<u32> {
            self.client_object_owner(id)
        }
        fn begin_participants(&mut self, _: u32) -> Option<u32> {
            self.log.push("begin participants".into());
            self.begin_ok
        }
    }

    /// : the server's player pause, or 0 with no server.
    #[test]
    fn paused_by_combat_asks_the_server() {
        let mut h = Host { paused: 1, ..Host::default() };
        assert_eq!(paused_by_combat(&mut h), 0);
        h.server = true;
        assert_eq!(paused_by_combat(&mut h), 1);
    }

    /// : the request is recorded when the GUI allows it and the server's answer differs; the
    /// rumble and the GUI follow unless the byte is 3.
    #[test]
    fn the_pause_request_is_recorded_once() {
        let mut h = Host { server: true, ..Host::default() };
        let mut f = DialogFields::default();
        set_paused_by_combat(&mut h, &mut f, 1, 8, 0);
        assert_eq!((f.flags_37c, f.asked, f.asked_byte, f.rumble_paused), (4, 1, 8, 1));
        assert_eq!(h.log, ["pause rumble", "internal"]);
        // A request waiting: the next is dropped.
        set_paused_by_combat(&mut h, &mut f, 0, 8, 0);
        assert_eq!((f.asked, f.rumble_paused), (1, 1));
        // The byte 3 records without the rumble and the GUI.
        let mut h = Host { server: true, ..Host::default() };
        let mut f = DialogFields::default();
        set_paused_by_combat(&mut h, &mut f, 1, 3, 0);
        assert_eq!((f.flags_37c, f.asked_byte), (4, 3));
        assert!(h.log.is_empty());
        // A conversation up lets only an unpause, the byte 13 or `forced` through.
        let mut h = Host { server: true, dialog_up: 1, ..Host::default() };
        let mut f = DialogFields::default();
        set_paused_by_combat(&mut h, &mut f, 1, 8, 0);
        assert_eq!(f.flags_37c, 0);
        set_paused_by_combat(&mut h, &mut f, 1, 13, 0);
        assert_eq!(f.flags_37c, 4);
        // The same answer as the server's: nothing to ask.
        let mut h = Host { server: true, paused: 1, ..Host::default() };
        let mut f = DialogFields::default();
        set_paused_by_combat(&mut h, &mut f, 1, 8, 0);
        assert_eq!(f.flags_37c, 0);
    }

    /// : the flag and the pause timer's snapshot in milliseconds.
    #[test]
    fn can_send_dialog_stamps_the_time() {
        let mut h = Host { time_ms: 12_345, ..Host::default() };
        let mut f = DialogFields::default();
        set_can_send_dialog(&mut h, &mut f, 1);
        assert_eq!((f.can_send, f.last_ms), (1, 12_345));
    }

    /// : a second must pass, both speakers must be present and the participants told.
    #[test]
    fn a_conversation_waits_a_second_and_needs_everyone() {
        let mut h = Host { time_ms: 5_000, begin_ok: Some(1), participants: vec![(4, 0), (5, 1)], ..Host::default() };
        let mut f = DialogFields { can_send: 1, last_ms: 4_500, ..DialogFields::default() };
        // 500 ms after: no.
        assert!(!dialog_ready(&mut h, &mut f, 10, 11, 12));
        assert_eq!(h.log, ["activity 11", "activity 10"]);
        assert_eq!(f.last_ms, 4_500);
        // 1001 ms after: past 0x3e8; the stamp goes back to now - 2000, then the participants.
        h.time_ms = 5_501;
        h.log.clear();
        f.participants_ready = 0;
        // The call leaves at 0 (nobody told yet): no, and the flag is what the call left.
        h.begin_ok = Some(0);
        assert!(!dialog_ready(&mut h, &mut f, 10, 11, 12));
        assert_eq!(f.last_ms, 5_501 - 2000);
        assert_eq!(h.log[2], "begin participants");
        // A missing creature or server object: no.
        h.begin_ok = None;
        h.time_ms = 9_000;
        f.last_ms = 5_501 - 2000;
        assert!(!dialog_ready(&mut h, &mut f, 10, 11, 12));
        // The call tells the participants: ready on the same pass.
        h.begin_ok = Some(1);
        h.time_ms = 12_000;
        f.last_ms = 5_501 - 2000;
        assert!(dialog_ready(&mut h, &mut f, 10, 11, 12));
        assert_eq!((f.ready, f.participants_ready), (1, 1));
        f.ready = 0;
        // With the participants told, the conversation is ready, and stays so.
        h.time_ms = 9_000;
        f.participants_ready = 1;
        assert!(dialog_ready(&mut h, &mut f, 10, 11, 12));
        assert_eq!(f.ready, 1);
        h.time_ms = 0;
        assert!(dialog_ready(&mut h, &mut f, 10, 11, 12));
        // A held conversation, or a player's pause, says no even when ready.
        f.flags_384 = 1;
        assert!(!dialog_ready(&mut h, &mut f, 10, 11, 12));
        f.flags_384 = 0;
        h.server = true;
        h.paused = 1;
        assert!(!dialog_ready(&mut h, &mut f, 10, 11, 12));
        // A speaker without a client object.
        let mut h = Host { time_ms: 9_000, missing_owner: vec![10], ..Host::default() };
        let mut f = DialogFields { can_send: 1, last_ms: 1, ..DialogFields::default() };
        assert!(!dialog_ready(&mut h, &mut f, 10, 11, 12));
        // OBJECT_INVALID needs no object.
        let mut h = Host { time_ms: 9_000, missing_owner: vec![INVALID], begin_ok: Some(1), ..Host::default() };
        let mut f = DialogFields { can_send: 1, last_ms: 1, participants_ready: 1, ..DialogFields::default() };
        assert!(dialog_ready(&mut h, &mut f, INVALID, 11, 12));
    }
}
