//! The game computes on the x87 at 53-bit precision: f64 arithmetic is the same, and every
//! value the game stores as a float is rounded to f32 where it does.

use crate::flow::{At, Call, Field, Host, NodeAt, Nodes, Wait};
use crate::model::INVALID_OBJECT;

/// fistp with the rounding control set to truncate (the game's `_ftol`): toward zero; out of
/// range or NaN, the integer indefinite.
pub fn ftol(x: f64) -> i64 {
    if x.is_nan() || x >= 9.223_372_036_854_776e18 || x < -9.223_372_036_854_776e18 { i64::MIN } else { x.trunc() as i64 }
}

/// reading time for a text (after its tokens are parsed): leading and trailing
/// spaces trimmed, then `len * 0.11 + 1.0` seconds (the f32 0.11 widened; the sum stored as a
/// float); 0 for nothing left.
pub fn reading_seconds(text: &[u8]) -> f32 {
    let mut t = text;
    while let [b' ', rest @ ..] = t {
        t = rest;
    }
    while let [rest @ .., b' '] = t {
        t = rest;
    }
    if t.is_empty() {
        return 0.0;
    }
    (t.len() as i32 as f64 * 0.11f32 as f64 + 1.0) as f32
}

pub fn set_delay(h: &mut dyn Host, seconds: f32) {
    let now = h.world_time();
    h.set(Field::DelayStart, now.0);
    h.set(Field::DelayStartMs, now.1);
    // fild qword 1000; fmul dword seconds; fistp (truncating).
    let ms = ftol(1000.0 * seconds as f64) as u32;
    let start = (h.get(Field::DelayStart), h.get(Field::DelayStartMs));
    if let Some(end) = h.add_times(start, (0, ms)) {
        h.set(Field::DelayEnd, end.0);
        h.set(Field::DelayEndMs, end.1);
    }
}

/// (this the step's dialogue): the delay before the next line, set on `obj`
/// and returned. Without players and for a node that leads on, the talk table's
/// sound length for its text, or 0.15 * 0.75 s a character when that is under 0.15 s; at least
/// 0.01 s outside an animated cut for an entry; then at least `minimum` whole seconds.
pub fn text_delay(h: &mut dyn Host, obj: u32, text: NodeAt, minimum: u32, has_links: bool, from_reply: bool) -> f32 {
    let mut seconds = 0.0f32;
    if h.players().is_empty() && has_links {
        let language = h.get(Field::Language) as u8;
        let (length, chars) = h.text_voice(text, language);
        seconds = length;
        if (seconds as f64) < 0.15f32 as f64 {
            seconds = (chars as i32 as f64 * 0.15f32 as f64 * 0.75) as f32;
        }
    }
    if !h.animated_cut() && !from_reply && (seconds as f64) < 0.01f32 as f64 {
        seconds = 0.01;
    }
    if (ftol(seconds as f64) as u32) < minimum {
        seconds = minimum as f32;
    }
    h.call(Call::SetDelay { obj, seconds: seconds.to_bits() }, At::None);
    seconds
}

/// A step's `Call::Delay`, as every host runs it: the
/// minimum the caller passed (None: the node text's reading time, cut toward
/// zero), the node, whether it leads on and whether it is a reply.
pub fn delay_call(h: &mut dyn Host, d: &dyn Nodes, obj: u32, at: &At) -> f32 {
    let (n, minimum, has_links, from_reply) = match *at {
        At::Delay { reply, minimum, has_links } => (NodeAt::Reply(reply), minimum, has_links, true),
        At::EntryDelay { entry, minimum } => (NodeAt::Entry(entry), minimum, d.link_count(NodeAt::Entry(entry)) != 0, false),
        _ => return 0.0,
    };
    let minimum = match minimum {
        Some(m) => m,
        None => {
            let language = h.get(Field::Language) as u8;
            ftol(h.reading_time(n, language) as f64) as u32
        }
    };
    text_delay(h, obj, n, minimum, has_links, from_reply)
}

/// CSWSObject::IsDialogDelay: whether the next line has to wait. The client first
/// then the wait flags' sound, animation, camera and fade; a
/// skip (Skippable dialogue, the line not NodeUnskippable) cuts the sound and ends the delay a
/// millisecond from now; else the deadline.
pub fn is_dialog_delay(h: &mut dyn Host, d: &dyn Nodes) -> u32 {
    let obj = h.object_id();
    let pc = if h.players().is_empty() { INVALID_OBJECT } else { h.get(Field::PcSpeaker) };
    if h.call(Call::ClientReady { obj, pc }, At::None).value == 0 {
        return 1;
    }
    let mut waiting = 0u32;
    let flags = h.get(Field::WaitFlags);
    let now = h.world_time();
    if flags & 2 != 0 {
        waiting |= h.call(Call::SoundPlaying { obj }, At::None).value;
    }
    if flags & 4 != 0 {
        waiting |= h.client_waits(Wait::Animation);
    }
    if flags & 1 != 0 {
        waiting |= h.client_waits(Wait::Camera);
    }
    if flags & 8 != 0 {
        waiting |= h.client_waits(Wait::Fade);
    }
    if h.get(Field::Skip) != 0 && d.skippable() != 0 && h.get(Field::Unskippable) == 0 {
        h.call(Call::StopSound { obj }, At::None);
        if let Some(end) = h.add_times(now, (0, 1)) {
            h.set(Field::DelayEnd, end.0);
            h.set(Field::DelayEndMs, end.1);
        }
        return 0;
    }
    if waiting != 0 {
        return 1;
    }
    let end = (h.get(Field::DelayEnd), h.get(Field::DelayEndMs));
    (h.compare_times(now, end) == -1) as u32
}

/// What IsDialogDelay found, part by part (`is_dialog_delay_why`): the answer each call it made
/// gave (None: not asked), so a line that never ends can say which part holds it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DelayWhy {
    /// The answer: 1 waits.
    pub waits: u32,
    /// ClientReady; 0 holds the line before anything else is looked at.
    pub ready: u32,
    /// The owner's wait flags: 2 sound, 4 animation, 1 camera, 8 fade.
    pub flags: u32,
    pub sound: Option<u32>,
    pub animation: Option<u32>,
    pub camera: Option<u32>,
    pub fade: Option<u32>,
    /// A skip ended the delay.
    pub skipped: bool,
    pub skip: u32,
    pub skippable: u32,
    pub unskippable: u32,
    /// The world time and the delay's end (day, ms); `before_end`: now is before the end.
    pub now: (u32, u32),
    pub end: (u32, u32),
    pub before_end: bool,
}

impl DelayWhy {
    /// The part that holds the line, for a log line.
    pub fn holding(&self) -> &'static str {
        if self.waits == 0 {
            "nothing"
        } else if self.ready == 0 {
            "ClientReady (the client: paused by combat, auto-paused, or a speaker not there)"
        } else if self.sound == Some(1) {
            "the voice-over (IsSoundPlayingInDialog)"
        } else if self.animation.is_some_and(|w| w != 0) {
            "the participants' animations"
        } else if self.camera.is_some_and(|w| w != 0) {
            "the camera's animation"
        } else if self.fade.is_some_and(|w| w != 0) {
            "the fade"
        } else if self.before_end {
            "the delay's end"
        } else {
            "unknown"
        }
    }
}

/// `is_dialog_delay` with each part's answer kept: the same calls, in the same order, and the
/// same answer (`delay_why_is_is_dialog_delay` pins it).
pub fn is_dialog_delay_why(h: &mut dyn Host, d: &dyn Nodes) -> DelayWhy {
    let mut why = DelayWhy::default();
    let obj = h.object_id();
    let pc = if h.players().is_empty() { INVALID_OBJECT } else { h.get(Field::PcSpeaker) };
    why.ready = h.call(Call::ClientReady { obj, pc }, At::None).value;
    if why.ready == 0 {
        why.waits = 1;
        return why;
    }
    let mut waiting = 0u32;
    let flags = h.get(Field::WaitFlags);
    why.flags = flags;
    let now = h.world_time();
    why.now = now;
    if flags & 2 != 0 {
        let w = h.call(Call::SoundPlaying { obj }, At::None).value;
        why.sound = Some(w);
        waiting |= w;
    }
    if flags & 4 != 0 {
        let w = h.client_waits(Wait::Animation);
        why.animation = Some(w);
        waiting |= w;
    }
    if flags & 1 != 0 {
        let w = h.client_waits(Wait::Camera);
        why.camera = Some(w);
        waiting |= w;
    }
    if flags & 8 != 0 {
        let w = h.client_waits(Wait::Fade);
        why.fade = Some(w);
        waiting |= w;
    }
    why.skip = h.get(Field::Skip);
    if why.skip != 0 {
        why.skippable = d.skippable();
        if why.skippable != 0 {
            why.unskippable = h.get(Field::Unskippable);
        }
    }
    if why.skip != 0 && why.skippable != 0 && why.unskippable == 0 {
        h.call(Call::StopSound { obj }, At::None);
        if let Some(end) = h.add_times(now, (0, 1)) {
            h.set(Field::DelayEnd, end.0);
            h.set(Field::DelayEndMs, end.1);
        }
        why.skipped = true;
        return why;
    }
    if waiting != 0 {
        why.waits = 1;
        return why;
    }
    let end = (h.get(Field::DelayEnd), h.get(Field::DelayEndMs));
    why.end = end;
    why.before_end = h.compare_times(now, end) == -1;
    why.waits = why.before_end as u32;
    why
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reading_time_trims_and_counts() {
        assert_eq!(reading_seconds(b""), 0.0);
        assert_eq!(reading_seconds(b"   "), 0.0);
        // 10 characters: 10 * 0.10999999940395355 + 1.0 = 2.0999999940395355, as a float.
        assert_eq!(reading_seconds(b"  0123456789 ").to_bits(), (2.0999999940395355f64 as f32).to_bits());
        assert_eq!(ftol(reading_seconds(b"0123456789") as f64), 2);
    }

    /// IsDialogDelay's world, every answer set by the test; the calls made, in order.
    #[derive(Clone, Default)]
    struct Clock {
        ready: u32,
        flags: u32,
        sound: u32,
        animation: u32,
        camera: u32,
        fade: u32,
        skip: u32,
        unskippable: u32,
        players: bool,
        now: (u32, u32),
        end: (u32, u32),
        calls: Vec<String>,
    }

    impl Host for Clock {
        fn get(&mut self, f: Field) -> u32 {
            self.calls.push(format!("get {f:?}"));
            match f {
                Field::WaitFlags => self.flags,
                Field::Skip => self.skip,
                Field::Unskippable => self.unskippable,
                Field::DelayEnd => self.end.0,
                Field::DelayEndMs => self.end.1,
                Field::PcSpeaker => 0x7fff_fff3,
                _ => 0,
            }
        }
        fn set(&mut self, f: Field, v: u32) {
            self.calls.push(format!("set {f:?} {v}"));
        }
        fn players(&mut self) -> Vec<crate::flow::Player> {
            if self.players { vec![crate::flow::Player { player: 1, object: 0x7fff_fff3, language: 0 }] } else { Vec::new() }
        }
        fn clear_players(&mut self) {}
        fn set_params(&mut self, _: crate::flow::Params) {}
        fn object_id(&mut self) -> u32 {
            4
        }
        fn object_tag(&mut self) -> Option<Vec<u8>> {
            Some(b"tienn".to_vec())
        }
        fn is_creature(&mut self) -> bool {
            true
        }
        fn object_class(&mut self, _: u32) -> crate::flow::Class {
            crate::flow::Class::Creature
        }
        fn as_object(&mut self, id: u32) -> Option<u32> {
            Some(id)
        }
        fn area_objects(&mut self, _: u32) -> Option<Vec<u32>> {
            None
        }
        fn player_creature(&mut self) -> u32 {
            0x7fff_fff3
        }
        fn client_id(&mut self, id: u32) -> u32 {
            id
        }
        fn animated_cut(&mut self) -> bool {
            false
        }
        fn node_text(&mut self, _: NodeAt, _: u8) -> Vec<u8> {
            Vec::new()
        }
        fn call(&mut self, c: Call, _: At) -> crate::flow::Ret {
            let v = match c {
                Call::ClientReady { .. } => self.ready,
                Call::SoundPlaying { .. } => self.sound,
                _ => 0,
            };
            self.calls.push(format!("{c:?}"));
            crate::flow::Ret::of(v)
        }
        fn world_time(&mut self) -> (u32, u32) {
            self.calls.push("world_time".into());
            self.now
        }
        fn add_times(&mut self, a: (u32, u32), b: (u32, u32)) -> Option<(u32, u32)> {
            self.calls.push(format!("add_times {a:?} {b:?}"));
            Some((a.0, a.1 + b.1))
        }
        fn compare_times(&mut self, a: (u32, u32), b: (u32, u32)) -> i32 {
            self.calls.push(format!("compare_times {a:?} {b:?}"));
            a.cmp(&b) as i32
        }
        fn client_waits(&mut self, what: Wait) -> u32 {
            self.calls.push(format!("client_waits {what:?}"));
            match what {
                Wait::Animation => self.animation,
                Wait::Camera => self.camera,
                Wait::Fade => self.fade,
            }
        }
    }

    /// A one-entry dialogue whose Skippable is `skippable`.
    fn dialogue(skippable: u32) -> crate::model::Dlg {
        use tsl_formats::ResRef;
        use tsl_formats::gff::{Field as F, Gff, Struct, Value};
        let f = |label: &str, value: Value| F { label: label.into(), value };
        let entry = Struct { id: 0, fields: vec![f("Speaker", Value::String(String::new())), f("RepliesList", Value::List(vec![]))] };
        let start = Struct { id: 0, fields: vec![f("Index", Value::Dword(0)), f("Active", Value::ResRef(ResRef::new("")))] };
        let root = Struct {
            id: u32::MAX,
            fields: vec![
                f("Skippable", Value::Byte(skippable as u8)),
                f("EntryList", Value::List(vec![entry])),
                f("ReplyList", Value::List(vec![])),
                f("StartingList", Value::List(vec![start])),
            ],
        };
        let bytes = Gff { file_type: "DLG ".into(), root }.write();
        let view = tsl_world::gff::File::new(&bytes).expect("a GFF header");
        crate::model::Dlg::load(&view, &crate::model::res_from_text(b"t"), true, &mut crate::model::NoAlienVoice)
    }

    /// The diagnosis is IsDialogDelay itself: over every combination of what the client and
    /// the line answer, the same calls in the same order, the same writes and the same answer;
    /// and `holding` names the part a stuck line waits on.
    #[test]
    fn delay_why_is_is_dialog_delay() {
        let mut combos = 0;
        for skippable in [0, 1] {
            let d = dialogue(skippable);
            assert_eq!(d.skippable, skippable);
            for bits in 0u32..1 << 11 {
                let b = |i: u32| (bits >> i) & 1;
                let base = Clock {
                    ready: b(0),
                    flags: (b(1) << 1) | (b(2) << 2) | b(3) | (b(4) << 3),
                    sound: b(5),
                    animation: b(6),
                    camera: b(7),
                    fade: b(8),
                    skip: b(9),
                    unskippable: b(10),
                    players: bits % 3 == 0,
                    now: (10, 500),
                    end: if bits % 5 == 0 { (10, 400) } else { (10, 900) },
                    calls: Vec::new(),
                };
                let (mut plain, mut why_host) = (base.clone(), base.clone());
                let answer = is_dialog_delay(&mut plain, &d);
                let why = is_dialog_delay_why(&mut why_host, &d);
                assert_eq!(why.waits, answer, "{bits:#b} skippable {skippable}");
                assert_eq!(why_host.calls, plain.calls, "{bits:#b} skippable {skippable}");
                let holding = why.holding();
                assert_eq!(answer == 0, holding == "nothing", "{bits:#b}: {holding}");
                combos += 1;
            }
        }
        assert_eq!(combos, 4096);
        // Tienn Tubb's second line (tienn.dlg entry 32: the Sullustan voice-over, so LoadDialog's
        // wait flags 2) held in the two ways the client can hold it; a skip gets past the
        // voice-over but not past ClientReady, which IsDialogDelay asks first.
        let d = dialogue(1);
        let line = Clock { ready: 1, flags: 2, sound: 1, now: (10, 500), end: (10, 400), players: true, ..Clock::default() };
        let why = is_dialog_delay_why(&mut line.clone(), &d);
        assert_eq!((why.waits, why.holding()), (1, "the voice-over (IsSoundPlayingInDialog)"));
        let why = is_dialog_delay_why(&mut Clock { skip: 1, ..line.clone() }, &d);
        assert!(why.skipped && why.waits == 0);
        let paused = Clock { ready: 0, ..line.clone() };
        let why = is_dialog_delay_why(&mut paused.clone(), &d);
        assert!(why.holding().starts_with("ClientReady"));
        let why = is_dialog_delay_why(&mut Clock { skip: 1, ..paused }, &d);
        assert!(!why.skipped && why.waits == 1, "a skip can't pass ClientReady");
    }

    #[test]
    fn ftol_truncates() {
        assert_eq!(ftol(2.99), 2);
        assert_eq!(ftol(-2.99), -2);
        assert_eq!(ftol(f64::NAN), i64::MIN);
        assert_eq!(ftol(1e300), i64::MIN);
    }
}
