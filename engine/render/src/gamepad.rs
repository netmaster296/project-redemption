//! The standalone engine's controller: a [`Pad`] trait (a real pad through gilrs, MIT/Apache-2.0, or the
//! scripted [`FakePad`] tests and headless runs use), its state as a frame ([`PadFrame`]), the changes between two
//! frames as the game's pad poll records them ([`diff`]) and the menu keys the game's `GetEvents`
//! makes of them ([`menu_events`]).
//!
//! The pad's axes drive the player as the keys do: the left stick the drive (x right, y forward), the right stick
//! the camera's turn and tilt ([`drive_input`], [`look_input`]).

/// DirectInput button numbers of an Xbox-style pad, as the game's controls 0x30 + n.
pub mod button {
    pub const A: u32 = 0;
    pub const B: u32 = 1;
    pub const X: u32 = 2;
    pub const Y: u32 = 3;
    pub const LEFT_SHOULDER: u32 = 4;
    pub const RIGHT_SHOULDER: u32 = 5;
    pub const BACK: u32 = 6;
    pub const START: u32 = 7;
    pub const LEFT_STICK: u32 = 8;
    pub const RIGHT_STICK: u32 = 9;
}

/// A controller at one moment.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PadFrame {
    /// The left stick, x right and y up, -1 .. 1.
    pub left: (f32, f32),
    pub right: (f32, f32),
    /// The triggers, 0 .. 1.
    pub triggers: (f32, f32),
    /// Bit n: button n is down (see [`button`]).
    pub buttons: u32,
    /// The hat in degrees (0 up, 90 right, 180 down, 270 left), None centred.
    pub hat: Option<u16>,
}

impl PadFrame {
    pub fn pressed(&self, button: u32) -> bool {
        self.buttons >> button & 1 != 0
    }
}

/// What the engine asks of a controller.
pub trait Pad {
    /// The product name.
    fn name(&self) -> String;
    /// The pad's state now; None when no pad is connected.
    fn poll(&mut self) -> Option<PadFrame>;
    /// ExoInput::rumble: the two motors, 0.. 1, for a number of
    /// milliseconds. A pad with no motors does nothing.
    fn rumble(&mut self, left: f32, right: f32, milliseconds: u32);
    /// The USB vendor and product ids, when the backend knows them: DirectInput's product GUID is made of
    /// them.
    fn ids(&self) -> Option<(u16, u16)> {
        None
    }
}

/// name test: the lower-cased product name contains a PlayStation/DualShock/DualSense identifier.
pub fn is_playstation(product_name: &str) -> bool {
    let name = product_name.to_ascii_lowercase();
    ["ps3", "ps4", "ps5", "playstation", "dualsense", "dualshock"].iter().any(|n| name.contains(n))
}

/// A pad that plays back frames and remembers what it was told to rumble.
#[derive(Debug, Default)]
pub struct FakePad {
    pub name: String,
    pub frames: std::collections::VecDeque<Option<PadFrame>>,
    /// The state after the script runs out.
    pub last: Option<PadFrame>,
    /// Every rumble call: (left, right, milliseconds).
    pub rumbled: Vec<(f32, f32, u32)>,
    /// The USB vendor and product ids it reports (None: unknown).
    pub ids: Option<(u16, u16)>,
}

impl FakePad {
    pub fn new(name: &str) -> FakePad {
        FakePad { name: name.into(), ..FakePad::default() }
    }

    /// A pad that holds one state for ever.
    pub fn holding(frame: PadFrame) -> FakePad {
        FakePad { name: "Fake pad".into(), last: Some(frame), ..FakePad::default() }
    }

    pub fn push(&mut self, frame: PadFrame) {
        self.frames.push_back(Some(frame));
    }
}

impl Pad for FakePad {
    fn name(&self) -> String {
        self.name.clone()
    }
    fn poll(&mut self) -> Option<PadFrame> {
        match self.frames.pop_front() {
            Some(frame) => {
                self.last = frame;
                frame
            }
            None => self.last,
        }
    }
    fn rumble(&mut self, left: f32, right: f32, milliseconds: u32) {
        self.rumbled.push((left, right, milliseconds));
    }

    fn ids(&self) -> Option<(u16, u16)> {
        self.ids
    }
}

/// One change of the pad's state as the poll records it (the 0x14-byte records' control and value).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Record {
    /// 0x30 + n for button n; 0x20 for the first hat.
    pub control: u32,
    /// A button 1 down and 0 up; the hat its degrees, or -1 centred.
    pub value: i32,
}

/// The buttons that changed and the hat if it did, in the order the game's poll lists them: the hat, then the buttons
/// by number.
pub fn diff(before: &PadFrame, now: &PadFrame) -> Vec<Record> {
    let mut out = Vec::new();
    if before.hat != now.hat {
        out.push(Record { control: 0x20, value: now.hat.map_or(-1, i32::from) });
    }
    for n in 0..32 {
        let (was, is) = (before.pressed(n), now.pressed(n));
        if was != is {
            out.push(Record { control: 0x30 + n, value: i32::from(is) });
        }
    }
    out
}

/// The input classes GetEvents is asked about (CClientExoApp::SetInputClass's).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// ICPC, 0: playing.
    Play = 0,
    /// ICMiniGame, 1.
    MiniGame = 1,
    /// ICPCGUI, 2.
    Gui = 2,
    /// ICDialog, 3.
    Dialog = 3,
    /// ICFreeLook, 4.
    FreeLook = 4,
    /// ICMovie, 5.
    Movie = 5,
}

/// GetEvents' `local_78` for one control: the ten slots, two per class group (the GUI and dialog classes use 0, 1; play 2,
/// 3; the minigame 4, 5; the free look and movie 8, 9), -1 for none.
fn slots(control: u32, value: i32) -> [i32; 10] {
    let mut s = [-1i32; 10];
    match control {
        0x30 => {
            s[0] = 0x27;
            s[3] = 0x27;
            s[4] = 0xd9;
            s[8] = 0x10;
        }
        0x31 => {
            s[0] = 0x28;
            s[2] = 0x28;
            s[4] = 0x16;
            s[8] = 0x11;
        }
        0x32 => {
            s[0] = 0x29;
            s[2] = 0x29;
            s[8] = 0x4d;
        }
        0x33 => {
            s[0] = 0x2a;
            s[2] = 0x2a;
            s[4] = 0xf0;
            s[8] = 0x4e;
        }
        0x34 => {
            s[0] = 0x35;
            s[2] = 0xcc;
        }
        0x35 => {
            s[0] = 0x36;
            s[2] = 0xcd;
        }
        0x36 => {
            s[0] = 0x2e;
            s[2] = 0xb;
        }
        0x37 => {
            s[0] = 0x2d;
            s[2] = 0xe0;
            s[4] = 0xfd;
        }
        0x38 => s[2] = 0xf2,
        0x39 => {
            s[2] = 1;
            s[8] = 1;
        }
        0x20 => {
            let e = match value {
                0 => 0x31,
                90 => 0x30,
                180 => 0x32,
                270 => 0x2f,
                _ => -1,
            };
            s[0] = e;
            s[2] = e;
        }
        _ => {}
    }
    s
}

/// With a DualShock 4 GetEvents first renumbers the buttons: 0x30 -> 0x32, 0x31 -> 0x30
/// 0x32 -> 0x31, 0x3a -> 0x38, 0x3b -> 0x39, 0x38 -> 0x36, 0x39 -> 0x37 and 0x36, 0x37 -> 0x2f (the options and share
/// buttons, which are no menu key then).
fn ds4_control(control: u32) -> u32 {
    match control {
        0x30 => 0x32,
        0x31 => 0x30,
        0x32 => 0x31,
        0x3a => 0x38,
        0x3b => 0x39,
        0x38 => 0x36,
        0x39 => 0x37,
        0x36 | 0x37 => 0x2f,
        c => c,
    }
}

/// The events GetEvents makes of a frame's records for an input class: for each record of a pressed button (controls
/// 0x30 .. 0x4f with a value other than 0) or of the hat (0x20), the class group's two slots are filled, and after all
/// records the second slot's event is sent, then the first's (a later record overwrites an earlier one's slot). A release
/// makes none. `ds4` is the DualShock 4 flag.
pub fn menu_events(class: Class, records: &[Record], ds4: bool) -> Vec<u32> {
    let mut picked = [-1i32; 10];
    for r in records {
        let pad_button = (0x30..=0x4f).contains(&r.control);
        if pad_button && r.value != 0 {
            let control = if ds4 { ds4_control(r.control) } else { r.control };
            let s = slots(control, r.value);
            for (slot, e) in s.iter().enumerate() {
                if 0 <= *e {
                    picked[slot] = *e;
                }
            }
        } else if r.control == 0x20 {
            let s = slots(0x20, r.value);
            for (slot, e) in s.iter().enumerate() {
                if 0 <= *e {
                    picked[slot] = *e;
                }
            }
        }
    }
    let group = match class {
        Class::Play => 1,
        Class::MiniGame => 2,
        Class::Gui | Class::Dialog => 0,
        Class::FreeLook | Class::Movie => 4,
    };
    [1usize, 0].iter().filter_map(|&k| u32::try_from(picked[group * 2 + k]).ok()).collect()
}

/// Within this much of the centre an axis reads zero (the poll's quarter of the range).
pub const DEAD_ZONE: f32 = 0.25;

fn axis(v: f32) -> f32 {
    if v.abs() < DEAD_ZONE { 0.0 } else { v.clamp(-1.0, 1.0) }
}

/// The left stick as the keys' drive input (x right, y forward), each axis dead within a quarter.
pub fn drive_input(frame: &PadFrame) -> (f32, f32) {
    (axis(frame.left.0), axis(frame.left.1))
}

/// The right stick as the camera's turn and tilt rates (-1 .. 1; x right, y up).
pub fn look_input(frame: &PadFrame) -> (f32, f32) {
    (axis(frame.right.0), axis(frame.right.1))
}

// --- gilrs -----------------------------------------------------------------------------------------

#[cfg(feature = "pad")]
pub use real::GilrsPad;

#[cfg(feature = "pad")]
mod real {
    use super::{Pad, PadFrame, button};
    use gilrs::ff::{BaseEffect, BaseEffectType, Effect, EffectBuilder, Replay, Ticks};
    use gilrs::{Axis, Button, GamepadId, Gilrs};

    /// The first connected controller through gilrs (XInput / Windows.Gaming.Input on Windows).
    pub struct GilrsPad {
        gilrs: Gilrs,
        id: Option<GamepadId>,
        effect: Option<(Effect, (u16, u16), std::time::Instant)>,
    }

    impl GilrsPad {
        /// None when gilrs cannot start (no input system).
        pub fn new() -> Option<GilrsPad> {
            let gilrs = Gilrs::new().ok()?;
            let id = gilrs.gamepads().find(|(_, g)| g.is_connected()).map(|(id, _)| id);
            Some(GilrsPad { gilrs, id, effect: None })
        }
    }

    /// gilrs' button for each of ours.
    const BUTTONS: [(u32, Button); 10] = [
        (button::A, Button::South),
        (button::B, Button::East),
        (button::X, Button::West),
        (button::Y, Button::North),
        (button::LEFT_SHOULDER, Button::LeftTrigger),
        (button::RIGHT_SHOULDER, Button::RightTrigger),
        (button::BACK, Button::Select),
        (button::START, Button::Start),
        (button::LEFT_STICK, Button::LeftThumb),
        (button::RIGHT_STICK, Button::RightThumb),
    ];

    impl Pad for GilrsPad {
        fn name(&self) -> String {
            self.id.and_then(|id| self.gilrs.connected_gamepad(id)).map(|g| g.name().to_string()).unwrap_or_default()
        }

        fn ids(&self) -> Option<(u16, u16)> {
            let pad = self.gilrs.connected_gamepad(self.id?)?;
            Some((pad.vendor_id()?, pad.product_id()?))
        }

        fn poll(&mut self) -> Option<PadFrame> {
            // Drain the events: they keep gilrs' state current and tell of a pad plugged in or out.
            // Also auto-focus whichever connected controller actually receives button/stick activity
            // so ghost HID/vJoy/peripheral slot-0 devices on Windows never swallow the player's pad!
            while let Some(event) = self.gilrs.next_event() {
                match event.event {
                    gilrs::EventType::Connected if self.id.is_none() => self.id = Some(event.id),
                    gilrs::EventType::Disconnected if self.id == Some(event.id) => {
                        self.id = None;
                        self.effect = None;
                    }
                    gilrs::EventType::ButtonPressed(_, _) => {
                        if self.id != Some(event.id)
                            && self.gilrs.connected_gamepad(event.id).is_some()
                        {
                            self.id = Some(event.id);
                            self.effect = None;
                        }
                    }
                    gilrs::EventType::AxisChanged(_, val, _) if val.abs() > 0.35 => {
                        if self.id != Some(event.id)
                            && self.gilrs.connected_gamepad(event.id).is_some()
                        {
                            self.id = Some(event.id);
                            self.effect = None;
                        }
                    }
                    _ => {}
                }
            }
            if self.id.is_none() || self.id.is_some_and(|id| self.gilrs.connected_gamepad(id).is_none()) {
                self.id = self.gilrs.gamepads().find(|(_, g)| g.is_connected()).map(|(id, _)| id);
            }
            let pad = self.gilrs.connected_gamepad(self.id?)?;
            let mut frame = PadFrame::default();
            for (n, b) in BUTTONS {
                if pad.is_pressed(b) {
                    frame.buttons |= 1 << n;
                }
            }
            let (up, right, down, left) = (pad.is_pressed(Button::DPadUp), pad.is_pressed(Button::DPadRight), pad.is_pressed(Button::DPadDown), pad.is_pressed(Button::DPadLeft));
            frame.hat = match (up, right, down, left) {
                (true, false, _, false) => Some(0),
                (true, true, _, _) => Some(45),
                (false, true, false, _) => Some(90),
                (_, true, true, _) => Some(135),
                (_, false, true, false) => Some(180),
                (_, false, true, true) => Some(225),
                (false, _, false, true) => Some(270),
                (true, _, _, true) => Some(315),
                _ => None,
            };
            let a = |axis: Axis| pad.value(axis);
            frame.left = (a(Axis::LeftStickX), a(Axis::LeftStickY));
            frame.right = (a(Axis::RightStickX), a(Axis::RightStickY));
            // Combine analog ButtonData, trigger Axis, and digital pressed state so Xbox, DualSense,
            // DualShock, Switch Pro, and DirectInput triggers all report smooth 0..1 deflection!
            let trigger = |button: Button, axis: Axis| {
                let bval = pad.button_data(button).map_or(0.0, |d| d.value()).clamp(0.0, 1.0);
                let aval = pad.value(axis).clamp(0.0, 1.0);
                let dval = if pad.is_pressed(button) { 1.0 } else { 0.0 };
                bval.max(aval).max(if bval < 0.01 && aval < 0.01 { dval } else { 0.0 })
            };
            frame.triggers = (trigger(Button::LeftTrigger2, Axis::LeftZ), trigger(Button::RightTrigger2, Axis::RightZ));
            Some(frame)
        }

        fn rumble(&mut self, left: f32, right: f32, milliseconds: u32) {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let magnitude = |v: f32| (v.clamp(0.0, 1.0) * f32::from(u16::MAX)) as u16;
                let want = (magnitude(left), magnitude(right));
                let now = std::time::Instant::now();
                if let Some((_, has, expires_at)) = &self.effect
                    && *has == want
                    && now < *expires_at
                {
                    return;
                }
                // A new strength or expired pulse replaces the effect (dropping the old one stops it).
                self.effect = None;
                let Some(id) = self.id else { return };
                if want == (0, 0) || milliseconds == 0 {
                    return;
                }
                let play_for = Ticks::from_ms(milliseconds);
                let replay = Replay { play_for, with_delay: Ticks::from_ms(0), ..Default::default() };
                let built = EffectBuilder::new()
                    .add_effect(BaseEffect { kind: BaseEffectType::Strong { magnitude: want.0 }, scheduling: replay, ..Default::default() })
                    .add_effect(BaseEffect { kind: BaseEffectType::Weak { magnitude: want.1 }, scheduling: replay, ..Default::default() })
                    .gamepads(&[id])
                    .finish(&mut self.gilrs);
                if let Ok(effect) = built
                    && effect.play().is_ok()
                {
                    let expires_at = now + std::time::Duration::from_millis(u64::from(milliseconds));
                    self.effect = Some((effect, want, expires_at));
                }
            }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(buttons: u32, hat: Option<u16>) -> PadFrame {
        PadFrame { buttons, hat, ..PadFrame::default() }
    }

    /// names.
    #[test]
    fn a_playstation_pad_is_known_by_its_name() {
        assert!(is_playstation("PS4 Controller"));
        assert!(is_playstation("Sony PLAYSTATION(R)3 Controller"));
        assert!(is_playstation("USB ps3 pad"));
        assert!(!is_playstation("Wolverine V3 Pro"));
        assert!(!is_playstation("Xbox 360 Controller"));
    }

    /// The poll's records: a press is value 1 on control 0x30 + n, a release 0, the hat its degrees or -1.
    #[test]
    fn the_diff_lists_the_changes_hat_first() {
        let up = frame(0, None);
        let both = frame(0b101, Some(90));
        assert_eq!(
            diff(&up, &both),
            vec![Record { control: 0x20, value: 90 }, Record { control: 0x30, value: 1 }, Record { control: 0x32, value: 1 }]
        );
        assert_eq!(diff(&both, &up), vec![Record { control: 0x20, value: -1 }, Record { control: 0x30, value: 0 }, Record { control: 0x32, value: 0 }]);
        assert!(diff(&both, &both).is_empty());
    }

    /// : A is event 0x27 in play (slot 3) and in the GUI (slot 0), 0xd9 in the minigame, 0x10 in the free
    /// look; B 0x28; X 0x29; Y 0x2a; the shoulders Q / E (0xcc, 0xcd) in play and 0x35 / 0x36 in the GUI; Back is Esc (0xb)
    /// in play and 0x2e in the GUI; Start pauses (0xe0) in play, 0xfd in the minigame, 0x2d in the GUI.
    #[test]
    fn the_buttons_make_the_menu_events_of_their_class() {
        let press = |n: u32| vec![Record { control: 0x30 + n, value: 1 }];
        let ev = |class, n, ds4| menu_events(class, &press(n), ds4);
        assert_eq!(ev(Class::Play, 0, false), [0x27]);
        assert_eq!(ev(Class::Gui, 0, false), [0x27]);
        assert_eq!(ev(Class::Dialog, 0, false), [0x27]);
        assert_eq!(ev(Class::MiniGame, 0, false), [0xd9]);
        assert_eq!(ev(Class::FreeLook, 0, false), [0x10]);
        assert_eq!(ev(Class::Movie, 0, false), [0x10]);
        assert_eq!(ev(Class::Play, 1, false), [0x28]);
        assert_eq!(ev(Class::Play, 2, false), [0x29]);
        assert_eq!(ev(Class::Play, 3, false), [0x2a]);
        assert_eq!(ev(Class::Play, 4, false), [0xcc]);
        assert_eq!(ev(Class::Play, 5, false), [0xcd]);
        assert_eq!(ev(Class::Gui, 4, false), [0x35]);
        assert_eq!(ev(Class::Gui, 5, false), [0x36]);
        assert_eq!(ev(Class::Play, 6, false), [0xb]);
        assert_eq!(ev(Class::Gui, 6, false), [0x2e]);
        assert_eq!(ev(Class::Play, 7, false), [0xe0]);
        assert_eq!(ev(Class::MiniGame, 7, false), [0xfd]);
        assert_eq!(ev(Class::Gui, 7, false), [0x2d]);
        assert_eq!(ev(Class::Play, 8, false), [0xf2]);
        assert_eq!(ev(Class::Play, 9, false), [1]);
        assert_eq!(ev(Class::FreeLook, 9, false), [1]);
        assert_eq!(ev(Class::Gui, 8, false), Vec::<u32>::new(), "the left stick's click is no GUI key");
        assert_eq!(ev(Class::Gui, 12, false), Vec::<u32>::new());
    }

    /// A release makes no event; the hat's four directions are 0x31, 0x30, 0x32, 0x2f in the play and GUI classes, and its
    /// diagonals and centre none.
    #[test]
    fn a_release_is_silent_and_the_hat_has_four_directions() {
        assert!(menu_events(Class::Play, &[Record { control: 0x30, value: 0 }], false).is_empty());
        let hat = |v: i32| menu_events(Class::Play, &[Record { control: 0x20, value: v }], false);
        assert_eq!([hat(0), hat(90), hat(180), hat(270)], [vec![0x31], vec![0x30], vec![0x32], vec![0x2f]]);
        assert!(hat(45).is_empty() && hat(-1).is_empty());
        assert_eq!(menu_events(Class::Gui, &[Record { control: 0x20, value: 0 }], false), [0x31]);
        assert!(menu_events(Class::MiniGame, &[Record { control: 0x20, value: 0 }], false).is_empty());
        // A later record overwrites an earlier one's slot: B then A in the same frame leaves A in play's second slot and B in the first.
        assert_eq!(menu_events(Class::Play, &[Record { control: 0x31, value: 1 }, Record { control: 0x30, value: 1 }], false), [0x27, 0x28]);
    }

    /// : with the DualShock 4 flag button 0 is read as 2 (X's event), 1 as 0 (A's), 2 as 1 (B's), 6 and 7
    /// as the dead 0x2f, 8 as 6 (Back).
    #[test]
    fn a_dualshock_renumbers_the_buttons() {
        let press = |n: u32| vec![Record { control: 0x30 + n, value: 1 }];
        assert_eq!(menu_events(Class::Play, &press(0), true), [0x29]);
        assert_eq!(menu_events(Class::Play, &press(1), true), [0x27]);
        assert_eq!(menu_events(Class::Play, &press(2), true), [0x28]);
        assert_eq!(menu_events(Class::Play, &press(6), true), Vec::<u32>::new());
        assert_eq!(menu_events(Class::Play, &press(8), true), [0xb]);
        assert_eq!(menu_events(Class::Play, &press(9), true), [0xe0]);
        assert_eq!(menu_events(Class::Play, &press(10), true), [0xf2]);
        assert_eq!(menu_events(Class::Play, &press(11), true), [1]);
    }

    #[test]
    fn the_sticks_are_dead_within_a_quarter() {
        let f = PadFrame { left: (0.2, -0.24), right: (0.5, -1.0), ..PadFrame::default() };
        assert_eq!(drive_input(&f), (0.0, 0.0));
        assert_eq!(look_input(&f), (0.5, -1.0));
        let f = PadFrame { left: (0.25, 1.5), ..PadFrame::default() };
        assert_eq!(drive_input(&f), (0.25, 1.0));
    }

    #[test]
    fn the_fake_pad_plays_its_script_and_then_holds_the_last_state() {
        let mut pad = FakePad::new("Fake");
        pad.push(frame(1, None));
        pad.frames.push_back(None);
        pad.push(frame(2, Some(0)));
        assert_eq!(pad.poll().map(|f| f.buttons), Some(1));
        assert_eq!(pad.poll(), None, "unplugged");
        assert_eq!(pad.poll().map(|f| f.hat), Some(Some(0)));
        assert_eq!(pad.poll().map(|f| f.buttons), Some(2), "held");
        pad.rumble(0.5, 0.25, 100);
        assert_eq!(pad.rumbled, [(0.5, 0.25, 100)]);
        assert_eq!(FakePad::holding(frame(4, None)).poll().map(|f| f.buttons), Some(4));
    }
}
