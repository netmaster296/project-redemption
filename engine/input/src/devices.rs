//! The device layer under CExoInputInternal: the operating system's side as the [`InputOs`] trait
//! (what the game's DirectInput wrapper holds: the keyboard, the mouse and the pads, the
//! clock, the cursor), and the wrapper's logic over it, standalone function for function.
//!
//! - [`PadBank::poll`]: one pad's DIJOYSTATE2 against its last state, as the 0x14-byte
//! records GetEvents reads (control, value, 0, 0, 0): the 32 buttons (controls 0x30..), the four
//! hats (0x20.. 0x23, in degrees, -1 centred) and their four-button reading (900 + n, 0x38c + n
//! 0x388 + n, 0x390 + n), and the six axes (0x00, 0x04, 0x0c, 0x10, 0x18, 0x1c) as the distance from
//! the range's centre, zero inside a quarter of it. the game's quirks are kept (see the notes at
//! [`PadBank::poll`]).
//! - [`read_keyboard`] and [`read_mouse`]: the keyboard's buffered data (up
//! to 256 records) and the mouse' immediate state.
//! - CExoRawInputInternal::SetActive [`Wrapper::set_active`], /
//! [`Wrapper::begin_text_entry`] / [`Wrapper::end_text_entry`] (the keyboard let go of while an edit
//! box has the focus).

use crate::controller::ControllerFlags;

/// The result of a DirectInput call that did not succeed, as far as the engine tells them apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiError {
    /// DIERR_INPUTLOST, 0x8007001e.
    InputLost,
    /// DIERR_NOTACQUIRED, 0x8007000c.
    NotAcquired,
    /// Any other code.
    Other(u32),
}

/// A DIDEVICEOBJECTDATA reduced to what the engine reads, or a pad's record: the 0x14-byte records
/// GetEvents walks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RawRecord {
    pub control: u32,
    pub value: i32,
    pub time: u32,
    pub sequence: u32,
    pub extra: u32,
}

/// DIJOYSTATE2 (0x110 bytes) as the engine reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PadState {
    pub axes: [i32; 8],
    /// rgdwPOV, hundredths of a degree, low word 0xffff centred.
    pub pov: [u32; 4],
    /// rgbButtons, bit 7 down.
    pub buttons: [u8; 128],
}

impl Default for PadState {
    fn default() -> PadState {
        PadState { axes: [0; 8], pov: [0; 4], buttons: [0; 128] }
    }
}

/// DIMOUSESTATE as reads it: lX, lY, lZ and four button bytes (0x10 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MouseState {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub buttons: [u8; 4],
}

/// What the pad's constructor reads once per device: its DIDEVICEINSTANCE's product
/// name and GUID, and the ranges of its first two axes (DIPROP_RANGE: minimum and maximum).
#[derive(Clone, Debug)]
pub struct PadInfo {
    /// tszProductName (260 bytes; shorter is padded with NULs).
    pub product_name: Vec<u8>,
    /// guidProduct, 16 bytes as stored.
    pub product_guid: [u8; 16],
    /// DIPROPRANGE of the object at offset 0 (lX) and 4 (lY): (lMin, lMax); None when GetProperty failed
    pub x_range: Option<(i32, i32)>,
    pub y_range: Option<(i32, i32)>,
}

/// The operating system under the game's input layer.
pub trait InputOs {
    /// CExoTimers::GetHighResolutionTimer / 1000: milliseconds.
    fn now_ms(&mut self) -> u32;

    /// The keyboard's buffered data, GetDeviceData(0x14, buffer, 256 records, 0).
    fn read_keyboard(&mut self) -> Result<Vec<RawRecord>, DiError>;
    /// IDirectInputDevice8::Acquire / Unacquire on the keyboard (true when Acquire succeeded).
    fn acquire_keyboard(&mut self) -> bool;
    fn unacquire_keyboard(&mut self);
    /// Throw away what the keyboard has buffered.
    fn flush_keyboard(&mut self);
    /// The text shows for a key (GetObjectInfo by offset, converted to the code page), None when
    /// the call failed.
    fn key_object_name(&mut self, dik: u32) -> Option<Vec<u8>>;
    /// The game's own label for the keys it names:
    /// 8 Escape, 7 Space, 9 Caps Lock; None when it has none.
    fn key_label(&mut self, id: u32) -> Option<Vec<u8>>;

    /// The mouse' immediate state ( GetDeviceState(0x10)).
    fn read_mouse(&mut self) -> Result<MouseState, DiError>;
    fn acquire_mouse(&mut self) -> bool;
    fn unacquire_mouse(&mut self);
    fn flush_mouse(&mut self);

    /// Poll then GetDeviceState(0x110) on the pad `dev` (0 based).
    fn poll_pad(&mut self, dev: usize) -> Result<PadState, DiError>;
    fn acquire_pad(&mut self, dev: usize) -> bool;
    fn unacquire_pad(&mut self, dev: usize);

    /// LoadCursorA(instance, id) then SetCursor, destroying the cursor the call replaced.
    fn set_cursor_resource(&mut self, id: u16);
    /// GetCursorPos.
    fn cursor_pos(&mut self) -> (i32, i32);
    /// ClientToScreen on the game window, then SetCursorPos.
    fn warp_cursor(&mut self, client_x: i32, client_y: i32);
    /// ShowCursor(show): the display counter after the call.
    fn show_cursor(&mut self, show: bool) -> i32;
    /// : the game has the focus.
    fn game_focused(&mut self) -> bool;
    fn display_height(&mut self) -> i32;
}

/// The state the DirectInput wrapper object holds.
#[derive(Clone, Debug)]
pub struct Wrapper {
    /// +4: CExoRawInputInternal::SetActive' state (an int; 1 acquires).
    pub active: i32,
    /// +8: an edit box has the keyboard (the buffered data is left alone).
    pub text_entry: bool,
    /// : rumble paused (CExoInput::PauseRumble).
    pub rumble_paused: bool,
    /// : how many pads.
    pub pad_count: u32,
    pub controller: ControllerFlags,
}

impl Wrapper {
    /// The state after the constructor.
    pub fn new(pad_count: u32, controller: ControllerFlags) -> Wrapper {
        Wrapper { active: 0, text_entry: false, rumble_paused: false, pad_count, controller }
    }

    /// CExoRawInputInternal::SetActive: when the state changes, every device is acquired
    /// (state 1; the keyboard unless an edit box has it) or let go of, and a state other than 0 clears
    /// what the keyboard and mouse buffered meanwhile.
    pub fn set_active(&mut self, state: i32, os: &mut dyn InputOs) {
        if state == self.active {
            return;
        }
        if state == 1 {
            if !self.text_entry {
                os.acquire_keyboard();
            }
            os.acquire_mouse();
        } else {
            os.unacquire_keyboard();
            os.unacquire_mouse();
        }
        for dev in 0..self.pad_count as usize {
            if state == 1 {
                os.acquire_pad(dev);
            } else {
                os.unacquire_pad(dev);
            }
        }
        self.active = state;
        if self.active != 0 {
            os.flush_keyboard();
            os.flush_mouse();
        }
    }

    /// : the keyboard is let go of for an edit box.
    pub fn begin_text_entry(&mut self, os: &mut dyn InputOs) {
        self.text_entry = true;
        os.unacquire_keyboard();
    }

    /// : and taken back.
    pub fn end_text_entry(&mut self, os: &mut dyn InputOs) {
        self.text_entry = false;
        os.acquire_keyboard();
    }
}

/// : the keyboard's buffered records for one GetEvents. Empty when the wrapper is not
/// active or an edit box has the keyboard; an error DirectInput reports gives none (INPUTLOST and
/// NOTACQUIRED acquire the keyboard again for the next call).
pub fn read_keyboard(wrapper: &Wrapper, os: &mut dyn InputOs) -> Vec<RawRecord> {
    if wrapper.active == 0 || wrapper.text_entry {
        return Vec::new();
    }
    match os.read_keyboard() {
        Ok(mut records) => {
            records.truncate(0x100);
            records
        }
        Err(DiError::InputLost) | Err(DiError::NotAcquired) => {
            os.acquire_keyboard();
            Vec::new()
        }
        Err(DiError::Other(_)) => Vec::new(),
    }
}

/// : the mouse' immediate state; None when the wrapper is not active or the read failed.
/// After INPUTLOST or NOTACQUIRED the engine acquires the mouse again and, when that worked, answers 1
/// without reading (its caller's buffer, zeroed, stays): that is `Some(MouseState::default)`.
pub fn read_mouse(wrapper: &Wrapper, os: &mut dyn InputOs) -> Option<MouseState> {
    if wrapper.active == 0 {
        return None;
    }
    match os.read_mouse() {
        Ok(state) => Some(state),
        Err(DiError::InputLost) | Err(DiError::NotAcquired) => os.acquire_mouse().then(MouseState::default),
        Err(DiError::Other(_)) => None,
    }
}

/// One pad's record in the game's two tables: the state as
/// stored it (axes replaced by the processed values), the time, and the first two axes' ranges as the
/// constructor stored them (minimum, maximum - minimum).
#[derive(Clone, Debug, Default)]
pub struct PadRecord {
    pub state: PadState,
    pub time: u32,
    pub x: (i32, i32),
    pub y: (i32, i32),
}

/// The wrapper's pad tables.
#[derive(Clone, Debug, Default)]
pub struct PadBank {
    pub current: Vec<PadRecord>,
    pub previous: Vec<PadRecord>,
    /// : the last poll of the pad worked.
    pub connected: [bool; 10],
}

impl PadBank {
    /// The constructor's per-pad setup: zeroed tables, the time, and for the first two
    /// axes the range as (minimum, maximum - minimum). A pad whose GetProperty failed stops the setup
    /// there: it and every later pad keep a zero range.
    pub fn new(infos: &[PadInfo], now_ms: u32) -> PadBank {
        let mut bank = PadBank { current: Vec::new(), previous: Vec::new(), connected: [false; 10] };
        let mut stopped = false;
        for info in infos {
            let mut record = PadRecord { time: now_ms, ..PadRecord::default() };
            if !stopped {
                match (info.x_range, info.y_range) {
                    (Some((min_x, max_x)), Some((min_y, max_y))) => {
                        record.x = (min_x, max_x.wrapping_sub(min_x));
                        record.y = (min_y, max_y.wrapping_sub(min_y));
                    }
                    _ => stopped = true,
                }
            }
            bank.current.push(record.clone());
            bank.previous.push(record);
        }
        bank
    }

    /// for the pad `dev`: the records of the changes since the last poll. A failed poll
    /// (the pad is marked not connected) gives none; NOTACQUIRED and INPUTLOST acquire it for the next.
    ///
    /// the game's behaviour kept as it is:
    /// - an axis is the distance from the centre `trunc((span - min) * 0.5)` of its range (the stored
    /// span is maximum - minimum, so a range that starts below zero has a centre off by the minimum)
    /// rounded to f32, and zero within a quarter of that centre; it is sent when it is not zero or the
    /// last one was not zero; lX, lRx, slider 0 and lRz use the first axis' range, lY and lRy the second
    /// - a controller whose product GUID is the DualShock 4's (`ControllerFlags::ds4`) has lZ and lRz
    /// stand for lRx and lRy
    /// - the hat read as four buttons builds the new mask with the bit positions `n + k` and the old
    /// one with `4n + k`, so only the first hat's buttons are right (the others compare unlike bits).
    pub fn poll(&mut self, dev: usize, controller: ControllerFlags, os: &mut dyn InputOs) -> Vec<RawRecord> {
        let mut out = Vec::new();
        if dev >= self.current.len() || dev >= 10 {
            return out;
        }
        let state = match os.poll_pad(dev) {
            Ok(state) => state,
            Err(error) => {
                self.connected[dev] = false;
                if matches!(error, DiError::NotAcquired | DiError::InputLost) {
                    os.acquire_pad(dev);
                }
                return out;
            }
        };
        self.connected[dev] = true;
        let now = os.now_ms();
        let old = self.current[dev].clone();
        let mut new_state = state;
        let mut push = |control: u32, value: i32| {
            out.push(RawRecord { control, value, time: 0, sequence: 0, extra: 0 });
        };

        for i in 0..32usize {
            if (state.buttons[i] & 0x80) != (old.state.buttons[i] & 0x80) {
                push(0x30 + i as u32, i32::from(state.buttons[i] & 0x80 != 0));
            }
        }
        for i in 0..4usize {
            if state.pov[i] != old.state.pov[i] {
                let value = if state.pov[i] & 0xffff == 0xffff { -1 } else { (state.pov[i] / 100) as i32 };
                push(0x20 + i as u32, value);
            }
        }
        let (mut new_mask, mut old_mask) = (0u16, 0u16);
        for i in 0..4usize {
            if state.pov[i] == old.state.pov[i] {
                continue;
            }
            if state.pov[i] & 0xffff != 0xffff {
                let deg = state.pov[i] / 100;
                if matches!(deg, 0 | 0x2d | 0x13b) {
                    new_mask |= (1u32 << i) as u16;
                }
                if matches!(deg, 0x2d | 0x5a | 0x87) {
                    new_mask |= (1u32 << (i + 1)) as u16;
                }
                if matches!(deg, 0x87 | 0xb4 | 0xe1) {
                    new_mask |= (1u32 << (i + 2)) as u16;
                }
                if matches!(deg, 0xe1 | 0x10e | 0x13b) {
                    new_mask |= (1u32 << (i + 3)) as u16;
                }
            }
            if old.state.pov[i] & 0xffff != 0xffff {
                let deg = old.state.pov[i] / 100;
                if matches!(deg, 0 | 0x2d | 0x13b) {
                    old_mask |= (1u32 << (4 * i)) as u16;
                }
                if matches!(deg, 0x2d | 0x5a | 0x87) {
                    old_mask |= (1u32 << (4 * i + 1)) as u16;
                }
                if matches!(deg, 0x87 | 0xb4 | 0xe1) {
                    old_mask |= (1u32 << (4 * i + 2)) as u16;
                }
                if matches!(deg, 0xe1 | 0x10e | 0x13b) {
                    old_mask |= (1u32 << (4 * i + 3)) as u16;
                }
            }
        }
        // The four button controls of a hat: up 900 + n, right 0x38c + n, down 0x388 + n, left 0x390 + n.
        const HAT_BASE: [u32; 4] = [900, 0x38c, 0x388, 0x390];
        for i in 0..4usize {
            if state.pov[i] == old.state.pov[i] {
                continue;
            }
            for (k, base) in HAT_BASE.iter().enumerate() {
                let bit = (4 * i + k) as u32;
                let (n, o) = (u32::from(new_mask) & (1 << bit), u32::from(old_mask) & (1 << bit));
                if n != o {
                    push(base + i as u32, i32::from(n != 0));
                }
            }
        }

        let (x_range, y_range) = (old.x, old.y);
        let mut axis = |field: usize, control: u32, range: (i32, i32), new_state: &mut PadState| {
            let (value, sent) = axis_delta(new_state.axes[field], range, old.state.axes[field]);
            if let Some(sent) = sent {
                push(control, sent);
            }
            new_state.axes[field] = value;
        };
        axis(0, 0x00, x_range, &mut new_state);
        axis(1, 0x04, y_range, &mut new_state);
        if controller.ds4 {
            new_state.axes[3] = new_state.axes[2];
            new_state.axes[4] = new_state.axes[5];
        }
        axis(3, 0x0c, x_range, &mut new_state);
        axis(4, 0x10, y_range, &mut new_state);
        axis(6, 0x18, x_range, &mut new_state);
        axis(5, 0x1c, x_range, &mut new_state);

        self.previous[dev].state = old.state;
        self.current[dev].state = new_state;
        self.current[dev].time = now;
        out
    }

    /// : the previous poll's reading of a pad's axis for GetEvents' threshold test (1 for the
    /// keyboard and the mouse; 0 for the buttons, the hat and a control that is not an axis).
    pub fn previous_axis(&self, device: u32, control: u32) -> i32 {
        if device >= 10 {
            return 0;
        }
        if device < 2 {
            return 1;
        }
        if (0x30..0x50).contains(&control) || control == 0x20 {
            return 0;
        }
        let Some(record) = self.previous.get(device as usize - 2) else { return 0 };
        match control {
            0x00 => record.state.axes[0],
            0x04 => record.state.axes[1],
            0x18 => record.state.axes[6],
            0x1c => record.state.axes[5],
            0x0c => record.state.axes[3],
            0x10 => record.state.axes[4],
            _ => 0,
        }
    }
}

/// One axis block of : the raw reading, the range (minimum, span) and the value stored last
/// time, to the value to store and the value to send (None when nothing is sent).
pub fn axis_delta(raw: i32, range: (i32, i32), old: i32) -> (i32, Option<i32>) {
    let half = f64::from(range.1.wrapping_sub(range.0)) * 0.5;
    let centre = half as i32;
    // fild raw; fisub centre; fstp dword: the exact difference rounded to f32.
    let mut delta = (i64::from(raw) - i64::from(centre)) as f64 as f32;
    // fild centre; fmul qword (0.25): a double. The |delta| (a double from _fabs, stored as
    // f32) is compared with it.
    let threshold = f64::from(centre) * 0.25;
    if f64::from(f64::from(delta).abs() as f32) <= threshold {
        delta = 0.0;
    }
    let stored = delta as i32; // fistp with the control word set to truncate
    let sent = if delta != 0.0 || old != 0 { Some(stored) } else { None };
    (stored, sent)
}

/// : the control is a button for its device (true) rather than an axis. The keyboard's
/// controls all are; the mouse' are the buttons below 9 and offsets 0xc.. 0xf; a pad's are its buttons
/// (0x30.. 0x4f), the hats read as buttons (900.. 0x393) and the hat itself (0x20).
pub fn is_digital(device: u32, control: u32) -> bool {
    match device {
        0 => true,
        1 => (0xc..=0xf).contains(&control) || control < 9,
        _ => (0x30..=0x4f).contains(&control) || (900..=0x393).contains(&control) || control == 0x20,
    }
}

/// : the top of a pad axis' range (32767.0; 0 for the keyboard, the mouse and other controls).
pub fn axis_high(device: u32, control: u32) -> f32 {
    if device < 2 {
        return 0.0;
    }
    if matches!(control, 0 | 4 | 0x18 | 0x1c) { 32767.0 } else { 0.0 }
}

/// : where it starts counting (8191.75, a quarter of the range).
pub fn axis_low(device: u32, control: u32) -> f32 {
    if device < 2 {
        return 0.0;
    }
    if matches!(control, 0 | 4 | 0x18 | 0x1c) { 8191.75 } else { 0.0 }
}
