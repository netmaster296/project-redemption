//! The client's session messages as it applies them, over a [`SessionHost`], in the game's order:
//!
//! - the module message's time of day, pause (minor 11
//! [`apply_pause`]) and pause release
//! - the sound object messages
//! - the party message.

use super::read::ClientReader;

pub const LOAD_BAR: u32 = 0x0081_08f0;
pub const TIME_OF_DAY: u32 = 0x0082_ca90;
pub const PAUSE: u32 = 0x0082_ca00;
pub const UNPAUSE: u32 = 0x0082_ca30;
pub const SOUND_START: u32 = 0x0081_1630;
pub const SOUND_STOP: u32 = 0x0081_16a0;
pub const SOUND_POSITION: u32 = 0x0081_1710;
pub const PARTY: u32 = 0x0081_2200;

/// The AddFeedbackMessage kinds the load bar's messages raise (with an empty text).
pub const FEEDBACK_LOAD_START: u32 = 0xe1;
pub const FEEDBACK_LOAD_END: u32 = 0xe2;

/// The writes and calls a handler makes.
#[derive(Clone, Debug, PartialEq)]
pub enum SessionStep {
    Pause(u32),
    /// SendPlayerToServerMessage(2, 0xf, 0, 0).
    PauseReply,
    Internal240(u32),
    Internal264(u32),
    /// A dword of the load state object at the app manager's.
    LoadState { index: u32, value: u32 },
    /// CClientExoApp::AddFeedbackMessage(kind, 0, "").
    Feedback(u32),
    /// CSWCModule:: on the module.
    TimeOfDay { phase: u8, value: u32 },
    /// A dword stored in the module at `offset`.
    ModuleField { offset: u32, value: u32 },
    SoundStart(u32),
    SoundStop(u32),
    SoundPosition(u32, [u32; 3]),
}

/// What the handlers ask of the client.
pub trait SessionHost {
    /// The app manager's +8 (the server app) is set: this copy hosts.
    fn has_server(&mut self) -> bool;
    /// The client app internal's (nonzero while a module is loading from the server's side).
    fn internal_188(&mut self) -> u32;
    /// The client app internal's.
    fn internal_240(&mut self) -> u32;
    /// CClientExoApp::GetModule is not null.
    fn has_module(&mut self) -> bool;
    /// CClientExoApp::GetSoundObjectByGameObjectID found the id.
    fn has_sound_object(&mut self, id: u32) -> bool;
    /// Apply a step.
    fn step(&mut self, step: SessionStep);
}

pub fn apply_load_bar(minor: u8, bytes: &[u8], host: &mut impl SessionHost) -> (bool, u32) {
    let mut r = ClientReader::new(bytes);
    let done = |r: &ClientReader, answer: bool| (answer, r.position());
    match minor {
        1 => {
            let kind = r.dword();
            if r.overflowed() || r.underflowed() {
                return done(&r, false);
            }
            if host.internal_188() != 0 && kind == 2 {
                host.step(SessionStep::Internal240(1));
                return done(&r, true);
            }
            if !host.has_server() {
                if kind == 2 {
                    host.step(SessionStep::Feedback(FEEDBACK_LOAD_START));
                }
                for (index, value) in [(0, 1), (1, kind), (4, 1), (0xe, 0), (2, 0), (3, 0)] {
                    host.step(SessionStep::LoadState { index, value });
                }
            }
            done(&r, true)
        }
        2 => {
            let (first, second) = (r.dword(), r.dword());
            if r.overflowed() || r.underflowed() {
                return done(&r, false);
            }
            if host.internal_240() == 1 {
                return done(&r, true);
            }
            if !host.has_server() {
                host.step(SessionStep::LoadState { index: 2, value: first });
                if second != u32::MAX {
                    host.step(SessionStep::LoadState { index: 3, value: second });
                }
            }
            done(&r, true)
        }
        3 => {
            let (kind, second) = (r.dword(), r.dword());
            if r.overflowed() || r.underflowed() {
                return done(&r, false);
            }
            if host.internal_240() == 1 {
                host.step(SessionStep::Internal240(0));
                return done(&r, true);
            }
            host.step(SessionStep::Internal264(second));
            if !host.has_server() {
                if kind == 2 {
                    host.step(SessionStep::Feedback(FEEDBACK_LOAD_END));
                }
                host.step(SessionStep::LoadState { index: 5, value: 1 });
            }
            done(&r, true)
        }
        _ => done(&r, false),
    }
}

pub fn apply_time_of_day(bytes: &[u8], host: &mut impl SessionHost) -> (bool, u32) {
    let mut r = ClientReader::new(bytes);
    let flags = r.byte();
    let (mut phase, mut value) = (0u8, 0u32);
    if flags & 1 != 0 {
        phase = r.byte();
        if phase == 3 || phase == 4 {
            value = r.dword();
        }
    }
    let (mut b0, mut ac, mut a8, mut a4) = (0u32, 0u32, 0u32, 0u32);
    if flags & 2 != 0 {
        b0 = u32::from(r.byte());
    }
    if flags & 4 != 0 {
        ac = u32::from(r.byte());
    }
    if flags & 8 != 0 {
        a8 = u32::from(r.byte());
    }
    if flags & 0x10 != 0 {
        a4 = r.dword();
    }
    let used = r.position();
    if r.overflowed() {
        return (false, used);
    }
    if !host.has_module() {
        return (true, used);
    }
    if flags & 1 != 0 {
        host.step(SessionStep::TimeOfDay { phase, value });
    }
    for (bit, offset, v) in [(2u8, 0xb0u32, b0), (4, 0xac, ac), (8, 0xa8, a8), (0x10, 0xa4, a4)] {
        if flags & bit != 0 {
            host.step(SessionStep::ModuleField { offset, value: v });
        }
    }
    (true, used)
}

/// (module minor 11): the pause flag set to 1; reads nothing; answers 1.
pub fn apply_pause(host: &mut impl SessionHost) -> (bool, u32) {
    host.step(SessionStep::Pause(1));
    (true, 0)
}

/// (module minor 12): a BOOL, the pause flag cleared; a read past the end or bytes left over answer 0, else the
/// reply (2/0xf) is sent when the BOOL was 1 and the answer is 1.
pub fn apply_unpause(bytes: &[u8], host: &mut impl SessionHost) -> (bool, u32) {
    let mut r = ClientReader::new(bytes);
    let resume = r.boolean();
    host.step(SessionStep::Pause(0));
    let used = r.position();
    if r.overflowed() || r.underflowed() {
        return (false, used);
    }
    if resume == 1 {
        host.step(SessionStep::PauseReply);
    }
    (true, used)
}

pub fn apply_sound(minor: u8, bytes: &[u8], host: &mut impl SessionHost) -> (bool, u32) {
    let mut r = ClientReader::new(bytes);
    if !matches!(minor, 2 | 3 | 5) {
        return (false, 0);
    }
    let id = r.client_object();
    let position = if minor == 5 { Some([r.float_bits(), r.float_bits(), r.float_bits()]) } else { None };
    let used = r.position();
    if r.overflowed() || r.underflowed() {
        return (false, used);
    }
    if host.has_sound_object(id) {
        host.step(match (minor, position) {
            (2, _) => SessionStep::SoundStart(id),
            (3, _) => SessionStep::SoundStop(id),
            (_, p) => SessionStep::SoundPosition(id, p.unwrap_or([0; 3])),
        });
    }
    (true, used)
}

/// `HandleServerToPlayerParty(minor)`: the game's checks first (no earlier overflow); minors 1, 3 and 4 read an INT
/// count and that many ids (minors 1 and 3 ask each id's object for AsCreature, which changes nothing), minor 9 reads one id
/// all answer 1 whatever they read (the dispatcher tests the end); other minors read nothing and answer 0. The ids of
/// a count the frame cannot hold are read until the position is past the end and then counted: each read still moves
/// the position by 4.
pub fn apply_party(minor: u8, bytes: &[u8]) -> (bool, u32) {
    let mut r = ClientReader::new(bytes);
    match minor {
        1 | 3 | 4 => {
            let count = r.dword() as i32;
            let mut extra: u64 = 0;
            for read in 0..count.max(0) {
                if r.overflowed() {
                    extra = (count - read) as u64 * 4;
                    break;
                }
                r.client_object();
            }
            (true, (u64::from(r.position()) + extra).min(u64::from(u32::MAX)) as u32)
        }
        9 => {
            r.client_object();
            (true, r.position())
        }
        _ => (false, 0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::consume::{Consumed, consumed};

    #[derive(Default)]
    struct Host {
        server: bool,
        internal_188: u32,
        internal_240: u32,
        module: bool,
        sounds: Vec<u32>,
        steps: Vec<SessionStep>,
    }

    impl SessionHost for Host {
        fn has_server(&mut self) -> bool {
            self.server
        }
        fn internal_188(&mut self) -> u32 {
            self.internal_188
        }
        fn internal_240(&mut self) -> u32 {
            self.internal_240
        }
        fn has_module(&mut self) -> bool {
            self.module
        }
        fn has_sound_object(&mut self, id: u32) -> bool {
            self.sounds.contains(&id)
        }
        fn step(&mut self, step: SessionStep) {
            self.steps.push(step);
        }
    }

    fn dwords(v: &[u32]) -> Vec<u8> {
        v.iter().flat_map(|d| d.to_le_bytes()).collect()
    }

    #[test]
    fn the_load_bar_resets_the_state_for_a_client_without_a_server() {
        let mut h = Host::default();
        assert_eq!(apply_load_bar(1, &dwords(&[2]), &mut h), (true, 4));
        assert_eq!(h.steps[0], SessionStep::Feedback(0xe1));
        assert_eq!(h.steps[1..].len(), 6);
        assert_eq!(h.steps[2], SessionStep::LoadState { index: 1, value: 2 });
        // A server: the load state is left alone; with kind 2 only sets.
        let mut h = Host { server: true, ..Host::default() };
        assert_eq!(apply_load_bar(1, &dwords(&[2]), &mut h), (true, 4));
        assert!(h.steps.is_empty());
        let mut h = Host { internal_188: 1, ..Host::default() };
        apply_load_bar(1, &dwords(&[2]), &mut h);
        assert_eq!(h.steps, [SessionStep::Internal240(1)]);
        // Extra bytes, or too few, answer 0 and apply nothing.
        let mut h = Host::default();
        assert_eq!(apply_load_bar(1, &dwords(&[2, 3]), &mut h), (false, 4));
        assert_eq!(apply_load_bar(1, &[1, 2], &mut h), (false, 4));
        assert_eq!(apply_load_bar(4, &[], &mut h), (false, 0));
        assert!(h.steps.is_empty());
    }

    #[test]
    fn the_load_bars_progress_keeps_the_end_for_the_last_minor() {
        let mut h = Host::default();
        apply_load_bar(2, &dwords(&[7, u32::MAX]), &mut h);
        assert_eq!(h.steps, [SessionStep::LoadState { index: 2, value: 7 }]);
        let mut h = Host { internal_240: 1, ..Host::default() };
        apply_load_bar(2, &dwords(&[7, 9]), &mut h);
        assert!(h.steps.is_empty());
        apply_load_bar(3, &dwords(&[2, 9]), &mut h);
        assert_eq!(h.steps, [SessionStep::Internal240(0)]);
        let mut h = Host::default();
        apply_load_bar(3, &dwords(&[2, 9]), &mut h);
        assert_eq!(h.steps, [SessionStep::Internal264(9), SessionStep::Feedback(0xe2), SessionStep::LoadState { index: 5, value: 1 }]);
    }

    #[test]
    fn the_time_of_day_reads_everything_then_applies_to_the_module() {
        // Flags 0x1f: phase 3 (with its DWORD), three BYTEs and a DWORD.
        let mut body = vec![0x1f, 3];
        body.extend(dwords(&[0x1234]));
        body.extend([5, 6, 7]);
        body.extend(dwords(&[0x99]));
        let mut h = Host { module: true, ..Host::default() };
        assert_eq!(apply_time_of_day(&body, &mut h), (true, body.len() as u32));
        assert_eq!(
            h.steps,
            [
                SessionStep::TimeOfDay { phase: 3, value: 0x1234 },
                SessionStep::ModuleField { offset: 0xb0, value: 5 },
                SessionStep::ModuleField { offset: 0xac, value: 6 },
                SessionStep::ModuleField { offset: 0xa8, value: 7 },
                SessionStep::ModuleField { offset: 0xa4, value: 0x99 },
            ]
        );
        // Phase 1 has no DWORD; no module: nothing applied, answer 1; short: answer 0.
        let mut h = Host::default();
        assert_eq!(apply_time_of_day(&[1, 1], &mut h), (true, 2));
        assert!(h.steps.is_empty());
        assert!(!apply_time_of_day(&[0x10, 1], &mut h).0);
        h.module = true;
        assert_eq!(apply_time_of_day(&[1, 1], &mut h), (true, 2));
        assert_eq!(h.steps, [SessionStep::TimeOfDay { phase: 1, value: 0 }]);
    }

    #[test]
    fn pause_and_its_release() {
        let mut h = Host::default();
        assert_eq!(apply_pause(&mut h), (true, 0));
        assert_eq!(h.steps, [SessionStep::Pause(1)]);
        h.steps.clear();
        // The BOOL is four bytes on the wire (the first is tested).
        assert_eq!(apply_unpause(&[1, 0, 0, 0], &mut h), (true, 4));
        assert_eq!(h.steps, [SessionStep::Pause(0), SessionStep::PauseReply]);
        h.steps.clear();
        assert_eq!(apply_unpause(&[0, 0, 0, 0], &mut h), (true, 4));
        assert_eq!(h.steps, [SessionStep::Pause(0)]);
        h.steps.clear();
        // Left over: the flag is cleared (before the checks) but nothing is sent.
        assert_eq!(apply_unpause(&[1, 0, 0, 0, 9], &mut h), (false, 4));
        assert_eq!(h.steps, [SessionStep::Pause(0)]);
    }

    #[test]
    fn the_sound_object_messages_need_the_object() {
        let mut h = Host { sounds: vec![0x7f00_0010], ..Host::default() };
        assert_eq!(apply_sound(2, &dwords(&[0x7f00_0010]), &mut h), (true, 4));
        assert_eq!(apply_sound(3, &dwords(&[0x7f00_0011]), &mut h), (true, 4));
        let mut body = dwords(&[0x7f00_0010]);
        body.extend(dwords(&[1.0f32.to_bits(), 2.0f32.to_bits(), 3.0f32.to_bits()]));
        assert_eq!(apply_sound(5, &body, &mut h), (true, 16));
        assert_eq!(h.steps, [SessionStep::SoundStart(0x7f00_0010), SessionStep::SoundPosition(0x7f00_0010, [1.0f32.to_bits(), 2.0f32.to_bits(), 3.0f32.to_bits()])]);
        assert_eq!(apply_sound(2, &[1, 2, 3], &mut h), (false, 4));
        assert_eq!(apply_sound(4, &dwords(&[1]), &mut h), (false, 0));
    }

    /// `consume` reads what these read, over frames of random bodies.
    #[test]
    fn the_readers_agree_with_consume() {
        let mut seed = 0x1234_5679u32;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed
        };
        let mut agreed = 0;
        for _ in 0..4000 {
            let len = (next() % 40) as usize;
            let body: Vec<u8> = (0..len).map(|_| next() as u8).collect();
            let mut h = Host { module: true, ..Host::default() };
            let cases: [(u8, u8, (bool, u32)); 8] = [
                (3, 3, apply_time_of_day(&body, &mut h)),
                (3, 12, apply_unpause(&body, &mut h)),
                (0x17, 2, apply_sound(2, &body, &mut h)),
                (0x17, 5, apply_sound(5, &body, &mut h)),
                (0xe, 1, apply_party(1, &body)),
                (0xe, 4, apply_party(4, &body)),
                (0xe, 9, apply_party(9, &body)),
                (0x2c, 2, apply_load_bar(2, &body, &mut h)),
            ];
            for (major, minor, (_, used)) in cases {
                let mut frame = vec![b'P', major, minor];
                frame.extend(&body);
                match consumed(&frame) {
                    // consume stops at a read past the end; the handlers go on and count it.
                    Consumed::Bytes(n) => {
                        agreed += 1;
                        assert_eq!(n, used, "major {major:#x} minor {minor} body {body:02x?}");
                    }
                    Consumed::Short | Consumed::NotDecoded(_) | Consumed::BytesOrAll(_) => {}
                }
            }
        }
        assert!(agreed > 5000, "only {agreed} frames compared");
    }
}
