//! tsl-input's backend for the standalone engine: winit's keyboard and mouse (and a pad snapshot a gilrs
//! loop fills) as the device layer ([`InputOs`]) the standalone CExoInputInternal reads, and the adapter that
//! lets `event_table::set_event_descriptions`
//! build its events straight into a [`tsl_input::ExoInput`].
//!
//! The game's feel is kept: keys are the DirectInput codes the game's binding table holds
//! ([`tsl_input::bindings::CONTROL_CODES`]), a press is the data 0x80 and a release 0, the sequence numbers
//! count in the order winit delivered them. There is no remapping and there are no new defaults. The keys
//! a winit `KeyCode` has no DirectInput code for are dropped.
//!
//! - [`dik`]: winit's physical key to the DirectInput key code.
//! - [`WinitDevices`]: the keyboard's records, the mouse' movement and the pad's state, as the game's
//! DirectInput wrapper hands them out; the window code calls [`WinitDevices::key`], [`WinitDevices::mouse_motion`]
//! [`WinitDevices::wheel`] and [`WinitDevices::set_pad`]; the cursor requests the input layer makes (an image
//! a warp, show or hide) are left in `cursor_resource`, `warp_request` and `cursor_visible` for it to apply.
//! - [`PadSnapshot`]: a controller's sticks, triggers, buttons and hat in the units a gilrs loop has
//! (-1.. 1, button numbers of an Xbox-style pad), made into DirectInput's DIJOYSTATE2 (0.. 65535 axes
//! buttons 0 A, 1 B, 2 X, 3 Y, 4 LB, 5 RB, 6 Back, 7 Start, 8 left stick, 9 right stick, the hat in
//! hundredths of a degree) that the pad poll reads.
//! - [`ExoEvents`]: `event_table::Events` over an `ExoInput` (the client's calls into CExoInput:
//! AddEvent, SetEventRepeatable, EventExists, ClearAllInputEventDescriptions).
//! - [`PadSnapshot::from`] a gamepad.rs [`crate::gamepad::PadFrame`] (gilrs' `Pad`, or the fake one) and
//! [`pad_info`]: the pad as the wrapper's constructor reads it (its name, DirectInput's product GUID made of
//! the USB ids, DirectInput's default range 0.. 65535).
//! - [`ExoFeed`]: the input layer the standalone runs: an `ExoInput` described from keymap.2da and the ini's
//! [Keymapping] by SetEventDescriptions, fed winit's window events as the game's window procedure feeds
//! (the mouse's messages) and its DirectInput reads (the keyboard's records, the pad's state)
//! GetEvents once a frame for an input class. redemption --play runs it beside the viewer's own input
//! (`TSL_INPUT_TRACE=1` prints each event); `redemption --input STEPS` runs it headless over scripted key
//! mouse and pad states ([`run_script`]).
//!
//! The key names (`key_object_name`): the engine asks DirectInput's keyboard for DIPROP_KEYNAME of the DirectInput code
//! and turns the wide string into the code page's bytes. DirectInput
//! answers with the OS's localized name of the key; [`os_key_name`] asks Windows the same (inferred: GetKeyNameTextW
//! for the code's scan code, the extended flag for a code with bit 7, which is what DirectInput's keyboard reports; not
//! checked against DirectInput itself) and keeps the characters below 0x100 (Latin-1). Off Windows it answers None
//! ("N/A" on the screen). The game's own labels are override/custom.txt's strings
//! ([`WinitDevices::labels`]): asks them for Escape (8), Space (7) and Caps Lock (9).

use std::collections::{HashMap, VecDeque};

use tsl_input::devices::{DiError, InputOs, MouseState, PadInfo, PadState, RawRecord};
use tsl_input::window::{WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_RBUTTONUP};
use tsl_input::{EventRecord, ExoInput};
use winit::keyboard::KeyCode;

use crate::event_table::{Events, IniText, Keymap, set_event_descriptions};

/// winit's physical key to DirectInput's key code (DIK_*): the keys of a US keyboard, the keypad, the
/// function keys and the navigation block.
pub fn dik(code: KeyCode) -> Option<u32> {
    use KeyCode::*;
    Some(match code {
        Escape => 0x01,
        Digit1 => 0x02,
        Digit2 => 0x03,
        Digit3 => 0x04,
        Digit4 => 0x05,
        Digit5 => 0x06,
        Digit6 => 0x07,
        Digit7 => 0x08,
        Digit8 => 0x09,
        Digit9 => 0x0a,
        Digit0 => 0x0b,
        Minus => 0x0c,
        Equal => 0x0d,
        Backspace => 0x0e,
        Tab => 0x0f,
        KeyQ => 0x10,
        KeyW => 0x11,
        KeyE => 0x12,
        KeyR => 0x13,
        KeyT => 0x14,
        KeyY => 0x15,
        KeyU => 0x16,
        KeyI => 0x17,
        KeyO => 0x18,
        KeyP => 0x19,
        BracketLeft => 0x1a,
        BracketRight => 0x1b,
        Enter => 0x1c,
        ControlLeft => 0x1d,
        KeyA => 0x1e,
        KeyS => 0x1f,
        KeyD => 0x20,
        KeyF => 0x21,
        KeyG => 0x22,
        KeyH => 0x23,
        KeyJ => 0x24,
        KeyK => 0x25,
        KeyL => 0x26,
        Semicolon => 0x27,
        Quote => 0x28,
        Backquote => 0x29,
        ShiftLeft => 0x2a,
        Backslash => 0x2b,
        KeyZ => 0x2c,
        KeyX => 0x2d,
        KeyC => 0x2e,
        KeyV => 0x2f,
        KeyB => 0x30,
        KeyN => 0x31,
        KeyM => 0x32,
        Comma => 0x33,
        Period => 0x34,
        Slash => 0x35,
        ShiftRight => 0x36,
        NumpadMultiply => 0x37,
        AltLeft => 0x38,
        Space => 0x39,
        CapsLock => 0x3a,
        F1 => 0x3b,
        F2 => 0x3c,
        F3 => 0x3d,
        F4 => 0x3e,
        F5 => 0x3f,
        F6 => 0x40,
        F7 => 0x41,
        F8 => 0x42,
        F9 => 0x43,
        F10 => 0x44,
        NumLock => 0x45,
        ScrollLock => 0x46,
        Numpad7 => 0x47,
        Numpad8 => 0x48,
        Numpad9 => 0x49,
        NumpadSubtract => 0x4a,
        Numpad4 => 0x4b,
        Numpad5 => 0x4c,
        Numpad6 => 0x4d,
        NumpadAdd => 0x4e,
        Numpad1 => 0x4f,
        Numpad2 => 0x50,
        Numpad3 => 0x51,
        Numpad0 => 0x52,
        NumpadDecimal => 0x53,
        IntlBackslash => 0x56,
        F11 => 0x57,
        F12 => 0x58,
        F13 => 0x64,
        F14 => 0x65,
        F15 => 0x66,
        NumpadComma => 0xb3,
        NumpadEnter => 0x9c,
        ControlRight => 0x9d,
        NumpadDivide => 0xb5,
        PrintScreen => 0xb7,
        AltRight => 0xb8,
        Pause => 0xc5,
        Home => 0xc7,
        ArrowUp => 0xc8,
        PageUp => 0xc9,
        ArrowLeft => 0xcb,
        ArrowRight => 0xcd,
        End => 0xcf,
        ArrowDown => 0xd0,
        PageDown => 0xd1,
        Insert => 0xd2,
        Delete => 0xd3,
        SuperLeft => 0xdb,
        SuperRight => 0xdc,
        ContextMenu => 0xdd,
        _ => return None,
    })
}

/// A controller as a gilrs loop sees it, in the units the game's DirectInput reading is made from.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PadSnapshot {
    /// Left stick (x, y) in -1 ..= 1, y positive downwards as DirectInput's lY.
    pub left: (f32, f32),
    /// Right stick (x, y).
    pub right: (f32, f32),
    /// Left and right triggers in 0 ..= 1.
    pub triggers: (f32, f32),
    /// Button n (DirectInput's order, see the module notes) is bit n.
    pub buttons: u32,
    /// The hat in degrees clockwise from up (0, 45 .. 315), None centred.
    pub hat: Option<u16>,
}

impl PadSnapshot {
    /// A DIJOYSTATE2 as an Xbox-style pad reads through DirectInput, with its default axis range 0..= 65535 (the
    /// centre 32767): lX, lY the left stick, lRx, lRy the right stick, lZ the two triggers together (the left
    /// adds, the right subtracts), lRz and the sliders at rest in the centre (an axis resting off centre would
    /// steer the game).
    pub fn to_state(&self) -> PadState {
        let axis = |v: f32| ((v.clamp(-1.0, 1.0) + 1.0) * 0.5 * 65535.0).round() as i32;
        let mut state = PadState {
            axes: [axis(self.left.0), axis(self.left.1), axis(self.triggers.0.clamp(0.0, 1.0) - self.triggers.1.clamp(0.0, 1.0)), axis(self.right.0), axis(self.right.1), 32767, 32767, 32767],
            pov: [0xffff_ffff; 4],
            ..PadState::default()
        };
        if let Some(degrees) = self.hat {
            state.pov[0] = u32::from(degrees) * 100;
        }
        for n in 0..32 {
            if self.buttons & (1 << n) != 0 {
                state.buttons[n] = 0x80;
            }
        }
        state
    }
}

/// The keyboard, mouse and pad of the standalone window as the game's input layer reads them.
#[derive(Debug, Default)]
pub struct WinitDevices {
    /// The clock the records are stamped with (milliseconds); the window code sets it each frame.
    pub now: u32,
    sequence: u32,
    keys: VecDeque<RawRecord>,
    down: Vec<u32>,
    motion: (i32, i32, i32),
    /// The pad the window found (None: no pad).
    pub pad: Option<PadSnapshot>,
    /// The window has the focus.
    pub focused: bool,
    /// The cursor, in window coordinates.
    pub cursor: (i32, i32),
    /// The height of the display, for the y flip of SetMousePos.
    pub display_height: i32,
    /// The last cursor image the input layer asked for (a hardware cursor resource number).
    pub cursor_resource: Option<u16>,
    /// The warp the input layer asked for (client x, client y), to apply to the window.
    pub warp_request: Option<(i32, i32)>,
    /// ShowCursor's counter and so whether the cursor is visible.
    pub show_counter: i32,
    /// override/custom.txt as reads it (None: not read: the labels are not known).
    pub labels: Option<crate::gamepad_text::Strings>,
}

/// The OS's name of the key with the DirectInput code `dik` (what DIPROP_KEYNAME gives, inferred to be
/// GetKeyNameTextW of the scan code `dik & 0x7f` with the extended bit for `dik & 0x80`), as the code page's bytes:
/// UTF-16 to Latin-1, a character above 0xff as '?', at most 0x4f bytes. None when
/// Windows has no name (GetKeyNameTextW answers 0) or off Windows.
pub fn os_key_name(dik: u32) -> Option<Vec<u8>> {
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn GetKeyNameTextW(lparam: i32, buffer: *mut u16, size: i32) -> i32;
        }
        let lparam = key_name_lparam(dik);
        let mut buffer = [0u16; 0x104];
        // SAFETY: the buffer is 0x104 wide characters and its size is passed.
        let n = unsafe { GetKeyNameTextW(lparam, buffer.as_mut_ptr(), buffer.len() as i32) };
        if n <= 0 {
            return None;
        }
        Some(latin1_of(&buffer[..(n as usize).min(buffer.len())]))
    }
    #[cfg(not(windows))]
    {
        let _ = dik;
        None
    }
}

/// GetKeyNameTextW's lParam for a DirectInput code: the scan code (the code's low seven bits) in bits 16 .. 23, the
/// extended-key flag (bit 24) for a code with bit 7 (DirectInput's codes of the E0-prefixed keys).
pub fn key_name_lparam(dik: u32) -> i32 {
    ((dik & 0x7f) << 16 | (dik & 0x80) << 17) as i32
}

/// UTF-16 to the bytes the screen shows: the characters below 0x100 as themselves, the others '?', at most 0x4f.
pub fn latin1_of(wide: &[u16]) -> Vec<u8> {
    wide.iter().take_while(|&&c| c != 0).take(0x4f).map(|&c| if c < 0x100 { c as u8 } else { b'?' }).collect()
}

impl WinitDevices {
    pub fn new(display_height: i32) -> WinitDevices {
        WinitDevices { display_height, show_counter: 0, ..WinitDevices::default() }
    }

    /// A key went down or up (a repeat of a held key is ignored, as DirectInput does not repeat).
    pub fn key(&mut self, code: KeyCode, pressed: bool) {
        let Some(dik) = dik(code) else { return };
        let was_down = self.down.contains(&dik);
        if pressed == was_down {
            return;
        }
        if pressed {
            self.down.push(dik);
        } else {
            self.down.retain(|&d| d != dik);
        }
        self.sequence = self.sequence.wrapping_add(1);
        self.keys.push_back(RawRecord { control: dik, value: if pressed { 0x80 } else { 0 }, time: self.now, sequence: self.sequence, extra: 0 });
    }

    /// Relative mouse movement (winit's DeviceEvent::MouseMotion).
    pub fn mouse_motion(&mut self, dx: i32, dy: i32) {
        self.motion.0 += dx;
        self.motion.1 += dy;
    }

    /// The wheel (lZ: 120 a notch).
    pub fn wheel(&mut self, delta: i32) {
        self.motion.2 += delta;
    }

    /// The pad's state now (None when it is gone).
    pub fn set_pad(&mut self, pad: Option<PadSnapshot>) {
        self.pad = pad;
    }
}

impl InputOs for WinitDevices {
    fn now_ms(&mut self) -> u32 {
        self.now
    }
    fn read_keyboard(&mut self) -> Result<Vec<RawRecord>, DiError> {
        Ok(self.keys.drain(..).collect())
    }
    fn acquire_keyboard(&mut self) -> bool {
        true
    }
    fn unacquire_keyboard(&mut self) {}
    fn flush_keyboard(&mut self) {
        self.keys.clear();
    }
    fn key_object_name(&mut self, dik: u32) -> Option<Vec<u8>> {
        os_key_name(dik)
    }
    /// : custom.txt's string `id`.
    fn key_label(&mut self, id: u32) -> Option<Vec<u8>> {
        self.labels.as_ref().map(|s| s.text("english", id).to_vec())
    }
    fn read_mouse(&mut self) -> Result<MouseState, DiError> {
        let (x, y, z) = std::mem::take(&mut self.motion);
        Ok(MouseState { x, y, z, buttons: [0; 4] })
    }
    fn acquire_mouse(&mut self) -> bool {
        true
    }
    fn unacquire_mouse(&mut self) {}
    fn flush_mouse(&mut self) {
        self.motion = (0, 0, 0);
    }
    fn poll_pad(&mut self, dev: usize) -> Result<PadState, DiError> {
        match (dev, self.pad) {
            (0, Some(pad)) => Ok(pad.to_state()),
            _ => Err(DiError::Other(0x8007_0015)),
        }
    }
    fn acquire_pad(&mut self, _dev: usize) -> bool {
        self.pad.is_some()
    }
    fn unacquire_pad(&mut self, _dev: usize) {}
    fn set_cursor_resource(&mut self, id: u16) {
        self.cursor_resource = Some(id);
    }
    fn cursor_pos(&mut self) -> (i32, i32) {
        self.cursor
    }
    fn warp_cursor(&mut self, client_x: i32, client_y: i32) {
        self.warp_request = Some((client_x, client_y));
        self.cursor = (client_x, client_y);
    }
    fn show_cursor(&mut self, show: bool) -> i32 {
        self.show_counter += if show { 1 } else { -1 };
        self.show_counter
    }
    fn game_focused(&mut self) -> bool {
        self.focused
    }
    fn display_height(&mut self) -> i32 {
        self.display_height
    }
}

/// `event_table::Events` over an `ExoInput`: SetEventDescriptions' calls into CExoInput.
pub struct ExoEvents<'a>(pub &'a mut tsl_input::ExoInput);

impl Events for ExoEvents<'_> {
    fn clear_all(&mut self) {
        self.0.clear_all();
    }
    fn describe(&mut self, event: u32, kind: u32, device: u32, code: u32, code2: u32) {
        self.0.describe(event, kind, device as i32, code, code2);
    }
    fn add_event(&mut self, event: u32, class: u32) {
        self.0.add_event(event, class);
    }
    fn set_repeatable(&mut self, event: u32, wait: u32, rate: u32) {
        self.0.set_repeatable(event, wait, rate);
    }
    fn set_scale(&mut self, event: u32, magnitude: f32, exponent: f32) {
        self.0.set_scale(event, magnitude, exponent);
    }
    fn exists(&self, event: u32) -> bool {
        self.0.event_exists(event)
    }
}

// --- the pad, from gamepad.rs ----------------------------------------------------------------------------

impl From<&crate::gamepad::PadFrame> for PadSnapshot {
    /// gamepad.rs's frame (gilrs' units: the sticks with y up) as the snapshot (y down, as DirectInput counts lY
    /// and lRy); the buttons (0 A .. 9 the right stick's click), the triggers and the hat are numbered alike.
    fn from(f: &crate::gamepad::PadFrame) -> PadSnapshot {
        PadSnapshot { left: (f.left.0, -f.left.1), right: (f.right.0, -f.right.1), triggers: f.triggers, buttons: f.buttons, hat: f.hat }
    }
}

/// The pad as the wrapper's constructor reads it from DirectInput: the product name (the engine keeps
/// 259 bytes and a NUL), the product GUID DirectInput gives a HID device (Data1 the USB vendor id in its low word and
/// the product id in its high word, Data4 ending "PIDVID"; zero when the ids are unknown), and the first two axes'
/// range, DirectInput's default 0.. 65535 that [`PadSnapshot::to_state`] reads in. tells a
/// PlayStation pad by the name and a DualShock 4 by the GUID (tsl-input's controller.rs).
pub fn pad_info(name: &str, ids: Option<(u16, u16)>) -> PadInfo {
    let mut product_guid = [0u8; 16];
    if let Some((vendor, product)) = ids {
        product_guid[0..2].copy_from_slice(&vendor.to_le_bytes());
        product_guid[2..4].copy_from_slice(&product.to_le_bytes());
        product_guid[10..16].copy_from_slice(b"PIDVID");
    }
    PadInfo { product_name: name.bytes().take(259).collect(), product_guid, x_range: Some((0, 65535)), y_range: Some((0, 65535)) }
}

// --- the feed: the standalone's input layer ----------------------------------------------------------------

/// A window message's lparam for a position (x in the low word, y in the high one).
fn lparam(x: i32, y: i32) -> u32 {
    ((y as u32 & 0xffff) << 16) | (x as u32 & 0xffff)
}

/// The input layer of the standalone engine, as the client sets it up and feeds it: CExoInputInternal's
/// constructor with the pads found at the start, SetActive(1), SetEventDescriptions (event_table.rs) from keymap.2da
/// and the ini's [Keymapping], then the window's messages
/// the devices' reads (the keyboard's records and the pad's state, [`WinitDevices`]) and GetEvents once a frame
/// for an input class (0 playing, 2 a GUI, 3 a conversation...).
pub struct ExoFeed {
    pub input: ExoInput,
    pub devices: WinitDevices,
    /// keymap.2da's row label (and `name` column) of each event it names; an axis' A and B rows as one.
    labels: HashMap<u32, String>,
    /// Print each event GetEvents hands out (redemption: TSL_INPUT_TRACE=1).
    pub trace: bool,
    pub frames: u64,
    pub events: u64,
    pub menu_keys: u64,
    /// The cursor in the window, for the messages' lparam.
    cursor: (i32, i32),
    /// The constructor found a pad.
    has_pad: bool,
    started: std::time::Instant,
}

impl ExoFeed {
    /// The input object from `keymap` and the ini's text (read; what SetEventDescriptions writes back stays in
    /// memory), with `pads` as the constructor found them; `display_height` is, SetMousePos' y flip.
    pub fn new(keymap: &dyn Keymap, ini: &str, labels: HashMap<u32, String>, pads: &[PadInfo], display_height: i32) -> ExoFeed {
        let mut devices = WinitDevices::new(display_height);
        devices.focused = true;
        let has_pad = !pads.is_empty();
        if has_pad {
            devices.set_pad(Some(PadSnapshot::default()));
        }
        let mut input = ExoInput::new(pads, &mut devices);
        input.set_active(1, &mut devices);
        set_event_descriptions(&mut ExoEvents(&mut input), keymap, &mut IniText::new(ini), 0);
        ExoFeed { input, devices, labels, trace: false, frames: 0, events: 0, menu_keys: 0, cursor: (0, 0), has_pad, started: std::time::Instant::now() }
    }

    /// keymap.2da from the install (override, then chitin) and the install's swkotor2.ini, read only.
    pub fn from_install(game: &std::path::Path, pads: &[PadInfo], display_height: i32) -> Result<ExoFeed, String> {
        let mut res = tsl_resman::ResMan::new(game);
        let _ = res.add("HD0:CHITIN", tsl_resman::Kind::KeyFile, 0);
        let _ = res.add("OVERRIDE:", tsl_resman::Kind::Directory, 0);
        let kind = tsl_formats::ResType::from_extension("2da").ok_or("no 2da resource type")?;
        let bytes = res.read("keymap", kind).ok().flatten().ok_or("keymap.2da is not in the install")?;
        let c2da = tsl_world::c2da::C2da::load(&bytes).map_err(|e| format!("keymap.2da: {e:?}"))?;
        let table = tsl_formats::twoda::TwoDA::parse(&bytes).map_err(|e| format!("keymap.2da: {e:?}"))?;
        let ini = std::fs::read_to_string(game.join("swkotor2.ini")).unwrap_or_default();
        let mut feed = ExoFeed::new(&crate::event_table::C2daKeymap(&c2da), &ini, labels_of(&table), pads, display_height);
        let custom = res.read("custom", tsl_formats::ResType::from_extension("txt").ok_or("no txt resource type")?).ok().flatten();
        feed.devices.labels = Some(crate::gamepad_text::Strings::load(custom.as_deref(), crate::gamepad_text::CUSTOM_STRIDE));
        Ok(feed)
    }

    /// One line on what the feed holds: the events described, how many each class has, the pad.
    pub fn header(&self) -> String {
        let described = self.input.descs.iter().flatten().count();
        let classes: Vec<String> = self
            .input
            .classes
            .iter()
            .enumerate()
            .map(|(i, c)| format!("{} {}", crate::event_table::CLASSES[i].0, c.any.len() + c.by_device.iter().map(Vec::len).sum::<usize>()))
            .collect();
        let pad = match &self.input.wrapper {
            Some(w) if w.pad_count > 0 => format!("{} pad (ds4 {}, ps {})", w.pad_count, w.controller.ds4, w.controller.ps),
            _ => "no pad".to_string(),
        };
        format!("input: the standalone input layer (tsl-input) holds {described} events from keymap.2da and the fixed ones ({}), {pad}", classes.join(", "))
    }

    /// keymap.2da's name of an event, else what its description is.
    pub fn label(&self, event: u32) -> String {
        if let Some(l) = self.labels.get(&event) {
            return l.clone();
        }
        match self.input.desc(event) {
            Some(d) => format!("fixed: kind {} device {} control {:#x}", d.kind, d.device, d.control),
            None => "not described".to_string(),
        }
    }

    /// One event as the trace prints it.
    pub fn describe(&self, class: i32, r: &EventRecord) -> String {
        if r.synthetic {
            return format!("class {class} menu key {} = {}", r.event, r.value);
        }
        let stamp = if r.time != 0 || r.sequence != 0 { format!(" (t {} s {})", r.time, r.sequence) } else { String::new() };
        format!("class {class} event {} ({}) = {}{stamp}", r.event, self.label(r.event), r.value)
    }

    /// A winit window event as the game's window procedure and DirectInput would see it: a key to the keyboard's
    /// buffer, the cursor, the buttons and the wheel to as WM_MOUSEMOVE, WM_xBUTTONDOWN/UP and
    /// WM_MOUSEWHEEL, the focus to the cursor's idle count.
    pub fn window_event(&mut self, event: &winit::event::WindowEvent) {
        use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
        use winit::keyboard::PhysicalKey;
        match event {
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    self.key(code, event.state == ElementState::Pressed);
                }
            }
            WindowEvent::CursorMoved { position, .. } => self.mouse_move(position.x as i32, position.y as i32),
            WindowEvent::MouseInput { state, button, .. } => {
                let which = match button {
                    MouseButton::Left => 0,
                    MouseButton::Right => 1,
                    MouseButton::Middle => 2,
                    _ => return,
                };
                self.mouse_button(which, *state == ElementState::Pressed);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let distance = match delta {
                    MouseScrollDelta::LineDelta(_, y) => (y * 120.0) as i32,
                    MouseScrollDelta::PixelDelta(p) => p.y as i32,
                };
                self.wheel(distance);
            }
            WindowEvent::Resized(size) => {
                if size.height > 0 {
                    self.devices.display_height = size.height as i32;
                }
            }
            WindowEvent::Focused(gained) => {
                self.devices.focused = *gained;
                if !*gained {
                    self.devices.down.clear();
                }
            }
            _ => {}
        }
    }

    /// A key down or up (DirectInput's buffered record; a held key's repeats are none).
    pub fn key(&mut self, code: KeyCode, pressed: bool) {
        self.devices.key(code, pressed);
    }

    /// WM_MOUSEMOVE at the client position.
    pub fn mouse_move(&mut self, x: i32, y: i32) {
        self.cursor = (x, y);
        self.devices.cursor = (x, y);
        self.input.window_message(WM_MOUSEMOVE, 0, lparam(x, y));
    }

    /// A button (0 left, 1 right, 2 middle) down or up, at the cursor.
    pub fn mouse_button(&mut self, which: u8, pressed: bool) {
        let message = match (which, pressed) {
            (0, true) => WM_LBUTTONDOWN,
            (0, false) => WM_LBUTTONUP,
            (1, true) => WM_RBUTTONDOWN,
            (1, false) => WM_RBUTTONUP,
            (_, true) => WM_MBUTTONDOWN,
            (_, false) => WM_MBUTTONUP,
        };
        self.input.window_message(message, 0, lparam(self.cursor.0, self.cursor.1));
    }

    /// WM_MOUSEWHEEL: the distance (120 a notch) in wparam's high word. Windows puts the cursor's screen position in
    /// lparam; the feed has the client position (the window's place on the screen is not its to know).
    pub fn wheel(&mut self, distance: i32) {
        self.devices.wheel(distance);
        self.input.window_message(WM_MOUSEWHEEL, u32::from(distance as i16 as u16) << 16, lparam(self.cursor.0, self.cursor.1));
    }

    /// The mouse's relative movement.
    pub fn mouse_motion(&mut self, dx: i32, dy: i32) {
        self.devices.mouse_motion(dx, dy);
    }

    /// The pad's state this frame (None: gone). A pad plugged in after the start is not the layer's: the game's
    /// constructor enumerates its pads once.
    pub fn pad(&mut self, snapshot: Option<PadSnapshot>) {
        if self.has_pad {
            self.devices.set_pad(snapshot);
        }
    }

    /// GetEvents for `class`, at the feed's clock (milliseconds since it was made).
    pub fn frame(&mut self, class: i32) -> Vec<EventRecord> {
        self.frame_at(class, self.wall_ms())
    }

    /// The feed's wall clock, milliseconds since it was made (what [`ExoFeed::frame`] reads).
    pub fn wall_ms(&self) -> u32 {
        self.started.elapsed().as_millis() as u32
    }

    /// GetEvents for `class` at `now_ms`; the events counted, and printed with `trace`.
    pub fn frame_at(&mut self, class: i32, now_ms: u32) -> Vec<EventRecord> {
        self.devices.now = now_ms;
        let records = self.input.get_events(class, &mut self.devices);
        self.frames += 1;
        self.events += records.len() as u64;
        self.menu_keys += records.iter().filter(|r| r.synthetic).count() as u64;
        if self.trace {
            for r in &records {
                println!("input: {}", self.describe(class, r));
            }
        }
        records
    }

    /// PollInput of each axis of the class (kinds 3 and 4, and a scaled one) that reads other than 0, as the
    /// client polls them every frame (a kind 3 total gives the movement since the last poll).
    pub fn poll_axes(&mut self, class: i32) -> Vec<(u32, f32)> {
        let axes: Vec<u32> = (0..self.input.descs.len() as u32).filter(|&e| self.input.desc(e).is_some_and(|d| matches!(d.kind, 3 | 4) || d.is_detailed())).collect();
        axes.into_iter()
            .filter_map(|e| {
                let v = self.input.poll_input(e, class);
                (v != 0.0).then_some((e, v))
            })
            .collect()
    }

    /// The feed's counts.
    pub fn summary(&self) -> String {
        format!("input: {} frames through the standalone GetEvents, {} events ({} menu keys)", self.frames, self.events, self.menu_keys)
    }
}

/// keymap.2da's rows `ActionNNN` (and an axis' `ActionNNNA` / `ActionNNNB`) by event number, with the `name` column.
fn labels_of(table: &tsl_formats::twoda::TwoDA) -> HashMap<u32, String> {
    let mut out = HashMap::new();
    for (row, label) in table.row_labels.iter().enumerate() {
        let lower = label.to_ascii_lowercase();
        let Some(number) = lower.strip_prefix("action").map(|n| n.trim_end_matches(['a', 'b'])).and_then(|n| n.parse::<u32>().ok()) else { continue };
        let base = label.trim_end_matches(['a', 'b', 'A', 'B']);
        let name = table.get(row, "name").map(str::trim).filter(|n| !n.is_empty() && *n != "****");
        out.entry(number).or_insert_with(|| match name {
            Some(n) => format!("{base} {n}"),
            None => base.to_string(),
        });
    }
    out
}

// --- redemption --input: the feed over scripted key, mouse and pad states --------------------------------------

/// A frame of a script, in milliseconds (30 frames a second, as --drive's).
pub const SCRIPT_FRAME_MS: u32 = 33;

/// The script redemption --input runs when it is given none: a key held into its repeats and let go, the mouse moved
/// clicked and wheeled, an axis key; with a pad, its stick, a button and the hat.
pub const DEFAULT_STEPS: &str = "key=r,wait=700,up=r,mouse=640;360,click=left,wheel=1,key=a,key=d,up=a,up=d,tap=tab";
pub const DEFAULT_PAD_STEPS: &str = ",pad=1/0,pad=0/0,press=0,press=1,hat=0,hat=none,button=7,unbutton=7";

/// Something a step lets go of after its frame.
enum Release {
    Key(KeyCode),
    Mouse(u8),
    Button(u32),
}

/// winit's key for a name: letters, digits, f1 .. f12, and esc, space, enter, tab, shift, rshift, ctrl, rctrl, alt,
/// ralt, caps, backspace, left, right, up, down, home, end, pageup, pagedown, insert, delete, minus, equal.
pub fn key_named(name: &str) -> Option<KeyCode> {
    use KeyCode::*;
    const LETTERS: [KeyCode; 26] = [KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN, KeyO, KeyP, KeyQ, KeyR, KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ];
    const DIGITS: [KeyCode; 10] = [Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9];
    const F: [KeyCode; 12] = [F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12];
    let n = name.trim().to_ascii_lowercase();
    let b = n.as_bytes();
    if b.len() == 1 {
        return match b[0] {
            c @ b'a'..=b'z' => Some(LETTERS[usize::from(c - b'a')]),
            c @ b'0'..=b'9' => Some(DIGITS[usize::from(c - b'0')]),
            b'-' => Some(Minus),
            b'=' => Some(Equal),
            _ => None,
        };
    }
    if let Some(k) = n.strip_prefix('f').and_then(|d| d.parse::<usize>().ok()).filter(|k| (1..=12).contains(k)) {
        return Some(F[k - 1]);
    }
    Some(match n.as_str() {
        "esc" | "escape" => Escape,
        "space" => Space,
        "enter" | "return" => Enter,
        "tab" => Tab,
        "shift" => ShiftLeft,
        "rshift" => ShiftRight,
        "ctrl" => ControlLeft,
        "rctrl" => ControlRight,
        "alt" => AltLeft,
        "ralt" => AltRight,
        "caps" | "capslock" => CapsLock,
        "backspace" => Backspace,
        "left" => ArrowLeft,
        "right" => ArrowRight,
        "up" => ArrowUp,
        "down" => ArrowDown,
        "home" => Home,
        "end" => End,
        "pageup" => PageUp,
        "pagedown" => PageDown,
        "insert" => Insert,
        "delete" => Delete,
        "minus" => Minus,
        "equal" => Equal,
        _ => return None,
    })
}

fn number<T: std::str::FromStr>(step: &str, value: &str) -> Result<T, String> {
    value.trim().parse().map_err(|_| format!("--input: {step} wants a number, got {value:?}"))
}

/// Runs `steps` (comma-separated; inside one a `;` stands for a comma, as in --drive) over the feed, one frame of
/// SCRIPT_FRAME_MS after each step, starting with the input class `class`. The lines: each step, then each frame
/// that handed out events or whose axes PollInput reads other than 0.
///
/// Steps: key=NAME (down, held), up=NAME, tap=NAME (down for a frame, then up); mouse=X;Y, mdown=left|right|middle,
/// mup=.., click=.. (down for a frame, then up), wheel=N (notches); pad=LX/LY[/RX/RY] (the sticks, -1 .. 1, y up),
/// button=N, unbutton=N, press=N (down for a frame, then up), hat=DEGREES|none, trigger=L/R (0 .. 1); class=N
/// (the class GetEvents is asked for from the next frame; no frame of its own); wait=MS (frames until MS have
/// passed). The pad's steps need the feed made with a pad.
pub fn run_script(feed: &mut ExoFeed, steps: &str, mut class: i32) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut now = feed.input.last_tick;
    let mut frame_number = 0u32;
    let mut pad = crate::gamepad::PadFrame::default();
    for step in steps.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let (name, value) = step.split_once('=').unwrap_or((step, ""));
        let value = value.replace(';', ",");
        let key = || key_named(&value).ok_or_else(|| format!("--input: {name}: no key named {value:?}"));
        let button = || match value.as_str() {
            "left" => Ok(0u8),
            "right" => Ok(1),
            "middle" => Ok(2),
            other => Err(format!("--input: {name}: left, right or middle, got {other:?}")),
        };
        let pad_button = || number::<u32>(name, &value).and_then(|n| if n < 32 { Ok(n) } else { Err(format!("--input: {name}: buttons are 0 .. 31")) });
        let mut release = None;
        let mut frames = 1;
        let mut pad_changed = false;
        match name {
            "key" => feed.key(key()?, true),
            "up" => feed.key(key()?, false),
            "tap" => {
                let k = key()?;
                feed.key(k, true);
                release = Some(Release::Key(k));
            }
            "mouse" => {
                let (x, y) = value.split_once(',').ok_or("--input: mouse=X;Y")?;
                feed.mouse_move(number(name, x)?, number(name, y)?);
            }
            "mdown" => feed.mouse_button(button()?, true),
            "mup" => feed.mouse_button(button()?, false),
            "click" => {
                let b = button()?;
                feed.mouse_button(b, true);
                release = Some(Release::Mouse(b));
            }
            "wheel" => feed.wheel(number::<i32>(name, &value)? * 120),
            "pad" => {
                let v: Vec<f32> = value.split('/').map(|n| number(name, n)).collect::<Result<_, _>>()?;
                let at = |i: usize| v.get(i).copied().unwrap_or(0.0);
                pad.left = (at(0), at(1));
                pad.right = (at(2), at(3));
                pad_changed = true;
            }
            "button" => {
                pad.buttons |= 1 << pad_button()?;
                pad_changed = true;
            }
            "unbutton" => {
                pad.buttons &= !(1 << pad_button()?);
                pad_changed = true;
            }
            "press" => {
                let n = pad_button()?;
                pad.buttons |= 1 << n;
                release = Some(Release::Button(n));
                pad_changed = true;
            }
            "hat" => {
                pad.hat = if value.is_empty() || value == "none" { None } else { Some(number(name, &value)?) };
                pad_changed = true;
            }
            "trigger" => {
                let v: Vec<f32> = value.split('/').map(|n| number(name, n)).collect::<Result<_, _>>()?;
                pad.triggers = (v.first().copied().unwrap_or(0.0), v.get(1).copied().unwrap_or(0.0));
                pad_changed = true;
            }
            "class" => {
                class = number(name, &value)?;
                frames = 0;
            }
            "wait" => frames = number::<u32>(name, &value)?.div_ceil(SCRIPT_FRAME_MS).max(1),
            other => return Err(format!("--input: unknown step {other:?}")),
        }
        if pad_changed {
            if !feed.has_pad {
                return Err(format!("--input: {step}: the feed has no pad (give --pad NAME)"));
            }
            feed.pad(Some(PadSnapshot::from(&pad)));
        }
        out.push(format!("step {step}"));
        let mut run = |feed: &mut ExoFeed, out: &mut Vec<String>| {
            now = now.wrapping_add(SCRIPT_FRAME_MS);
            frame_number += 1;
            let records = feed.frame_at(class, now);
            let axes = feed.poll_axes(class);
            if !records.is_empty() || !axes.is_empty() {
                let events: Vec<String> = records.iter().map(|r| feed.describe(class, r)).collect();
                let polled: Vec<String> = axes.iter().map(|(e, v)| format!("{e} ({}) {v}", feed.label(*e))).collect();
                out.push(format!(
                    "  frame {frame_number} at {now} ms: {}{}",
                    if events.is_empty() { "no events".to_string() } else { events.join("; ") },
                    if polled.is_empty() { String::new() } else { format!(" | PollInput {}", polled.join("; ")) }
                ));
            }
        };
        for _ in 0..frames {
            run(feed, &mut out);
        }
        if let Some(r) = release {
            match r {
                Release::Key(k) => feed.key(k, false),
                Release::Mouse(b) => feed.mouse_button(b, false),
                Release::Button(n) => {
                    pad.buttons &= !(1 << n);
                    feed.pad(Some(PadSnapshot::from(&pad)));
                }
            }
            run(feed, &mut out);
        }
    }
    Ok(out)
}

/// redemption --input [STEPS] [--class N] [--pad NAME[:VVVV:PPPP]] [--game DIR]: the feed made from the install's
/// keymap.2da and swkotor2.ini (read only), the steps run headless and printed (the default script without STEPS)
/// --pad gives it a pad at the start with that product name and, in hex, its USB vendor and product ids.
pub fn run_cli(raw: &[String]) -> Result<(), String> {
    let mut steps: Option<String> = None;
    let mut class = 0;
    let mut pad: Option<PadInfo> = None;
    let mut game = std::env::var_os("TSL_GAME_DIR").map(std::path::PathBuf::from).or_else(crate::steam_install);
    let mut i = 0;
    while i < raw.len() {
        let next = raw.get(i + 1).cloned();
        match raw[i].as_str() {
            "--input" => {
                if let Some(s) = next.filter(|s| !s.starts_with("--")) {
                    steps = Some(s);
                    i += 1;
                }
            }
            "--class" => {
                class = number("--class", &next.ok_or("--class needs a number")?)?;
                i += 1;
            }
            "--pad" => {
                let spec = next.ok_or("--pad needs NAME[:VVVV:PPPP]")?;
                let parts: Vec<&str> = spec.rsplitn(3, ':').collect();
                let hex = |s: &str| u16::from_str_radix(s, 16).ok();
                pad = Some(match parts.as_slice() {
                    [product, vendor, name] if hex(product).is_some() && hex(vendor).is_some() => pad_info(name, hex(vendor).zip(hex(product))),
                    _ => pad_info(&spec, None),
                });
                i += 1;
            }
            "--game" => {
                game = Some(std::path::PathBuf::from(next.ok_or("--game needs a folder")?));
                i += 1;
            }
            other => return Err(format!("--input: unknown option {other}")),
        }
        i += 1;
    }
    let game = game.ok_or("KOTOR II not found in any Steam library; use --game DIR or TSL_GAME_DIR")?;
    let pads: Vec<PadInfo> = pad.into_iter().collect();
    let mut feed = ExoFeed::from_install(&game, &pads, 600)?;
    let steps = steps.unwrap_or_else(|| if pads.is_empty() { DEFAULT_STEPS.to_string() } else { format!("{DEFAULT_STEPS}{DEFAULT_PAD_STEPS}") });
    println!("{}", feed.header());
    for line in run_script(&mut feed, &steps, class)? {
        println!("{line}");
    }
    println!("{}", feed.summary());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_input::bindings::CONTROL_CODES;

    /// A keymap made by hand: rows by label, cells by column (event_table.rs' tests use the same shape).
    struct Rows(Vec<(&'static str, Vec<(&'static str, &'static str)>)>);

    impl Keymap for Rows {
        fn int(&self, row: &str, column: &str, out: &mut i32) -> bool {
            let Some((_, cells)) = self.0.iter().find(|(r, _)| r.eq_ignore_ascii_case(row)) else {
                *out = 0;
                return false;
            };
            match cells.iter().find(|(c, _)| c.eq_ignore_ascii_case(column)) {
                Some((_, v)) if !v.is_empty() => {
                    *out = v.parse().unwrap_or(0);
                    true
                }
                _ => {
                    *out = 0;
                    false
                }
            }
        }
        fn float(&self, row: &str, column: &str, out: &mut f32) -> bool {
            let mut v = 0;
            let found = self.int(row, column, &mut v);
            *out = v as f32;
            found
        }
    }

    fn build(rows: &dyn Keymap) -> (ExoInput, WinitDevices) {
        let mut os = WinitDevices::new(600);
        let mut input = ExoInput::new(&[], &mut os);
        input.set_active(1, &mut os);
        set_event_descriptions(&mut ExoEvents(&mut input), rows, &mut IniText::default(), 0);
        (input, os)
    }

    #[test]
    fn the_keys_agree_with_the_binding_table() {
        // The logical key numbers keymap.2da and input.rs' KEY_NAMES use, through the game's table, are the
        // DirectInput codes of the winit keys of the same name.
        for (logical, code) in [
            (31, KeyCode::Escape),
            (30, KeyCode::Tab),
            (51, KeyCode::KeyA),
            (54, KeyCode::KeyD),
            (55, KeyCode::KeyE),
            (67, KeyCode::KeyQ),
            (68, KeyCode::KeyR),
            (69, KeyCode::KeyS),
            (7, KeyCode::ArrowLeft),
            (8, KeyCode::ArrowRight),
            (9, KeyCode::ArrowUp),
            (10, KeyCode::ArrowDown),
            (39, KeyCode::F1),
            (44, KeyCode::F6),
            (6, KeyCode::Enter),
            (0x57, KeyCode::Space),
            (24, KeyCode::ShiftLeft),
            (28, KeyCode::ControlLeft),
        ] {
            assert_eq!(dik(code), Some(CONTROL_CODES[logical]), "logical {logical} / {code:?}");
        }
        assert_eq!(dik(KeyCode::IntlRo), None);
    }

    #[test]
    fn scripted_keys_reach_the_clients_events() {
        // Action239 on R in the main class, Action241 on Space (EventType 1: kind 0) repeating after 300 ms every 40,
        // Action280 an axis on A and D with a scale of 2 and an exponent of 1.
        let rows = Rows(vec![
            ("Action239", vec![("Language0", "68"), ("ICPC", "1")]),
            ("Action241", vec![("Language0", "87"), ("ICPC", "1"), ("EventType", "1")]),
            ("Action280A", vec![("Language0", "51"), ("ICPC", "1"), ("Scale", "1"), ("ScaleMag", "2"), ("ScaleExp", "1")]),
            ("Action280B", vec![("Language0", "54")]),
        ]);
        let (mut input, mut os) = build(&rows);
        for event in [239, 241, 280, 0x43, 0x41] {
            assert!(input.event_exists(event), "event {event} described");
        }
        os.now = 100;
        os.key(KeyCode::KeyR, true);
        os.key(KeyCode::KeyR, true); // a repeat: ignored
        let out = input.get_events(0, &mut os);
        assert_eq!(out.len(), 1);
        assert_eq!((out[0].event, out[0].value, out[0].time, out[0].sequence), (239, 0x80, 100, 1));
        os.now = 150;
        os.key(KeyCode::KeyR, false);
        let out = input.get_events(0, &mut os);
        assert_eq!((out[0].event, out[0].value), (239, 0));
        // The axis: A alone is -2
        // both are 0, D alone is +2.
        os.key(KeyCode::KeyA, true);
        input.get_events(0, &mut os);
        assert_eq!(input.poll_input(280, 0), -2.0);
        os.key(KeyCode::KeyD, true);
        input.get_events(0, &mut os);
        assert_eq!(input.poll_input(280, 0), 0.0, "both keys down: 1.0 - 1.0");
        os.key(KeyCode::KeyA, false);
        input.get_events(0, &mut os);
        assert_eq!(input.poll_input(280, 0), 2.0);
        // Keys no event wants are dropped silently, in the other classes too.
        os.key(KeyCode::KeyR, true);
        assert!(input.get_events(1, &mut os).is_empty());
    }

    #[test]
    fn the_mouse_and_the_pad_reach_their_events() {
        let rows = Rows(vec![]);
        let (mut input, mut os) = build(&rows);
        // The left button (event 0x43) and the position (0x41, 0x42) in the main class, from the window's messages.
        input.window_message(0x200, 0, (40 << 16) | 120);
        input.window_message(0x201, 1, (45 << 16) | 125);
        let out = input.get_events(0, &mut os);
        let got: Vec<_> = out.iter().map(|r| (r.event, r.value)).collect();
        assert_eq!(got, vec![(0x41, 125), (0x42, 45), (0x43, 1)]);
        // The left stick (event 8 is the axis on the pad's stick 110, the scale set): pushed to the right.
        os.set_pad(Some(PadSnapshot::default()));
        let infos = [tsl_input::devices::PadInfo {
            product_name: b"Controller".to_vec(),
            product_guid: [0; 16],
            x_range: Some((0, 65535)),
            y_range: Some((0, 65535)),
        }];
        let mut input = ExoInput::new(&infos, &mut os);
        input.set_active(1, &mut os);
        set_event_descriptions(&mut ExoEvents(&mut input), &rows, &mut IniText::default(), 0);
        input.get_events(0, &mut os);
        os.set_pad(Some(PadSnapshot { left: (1.0, 0.0), ..PadSnapshot::default() }));
        input.get_events(0, &mut os);
        // 65535 against the centre 32767 is 32768 past it: the share ((32768 - 8191.75) - 1) / (32767 - 8191.75) > 1 -> 1.
        assert_eq!(input.poll_input(8, 0), 1.0);
        os.set_pad(Some(PadSnapshot { left: (-0.5, 0.0), ..PadSnapshot::default() }));
        input.get_events(0, &mut os);
        let v = input.poll_input(8, 0);
        assert!(v < 0.0 && v > -1.0, "{v}");
        // The pad's A button is a menu key in the GUI classes: class 2 gets event 0x27's slot pair.
        os.set_pad(Some(PadSnapshot { buttons: 1, ..PadSnapshot::default() }));
        let out = input.get_events(2, &mut os);
        assert!(out.iter().any(|r| r.synthetic && r.event == 0x27 && r.value == 1), "{out:?}");
    }

    #[test]
    fn pad_snapshot_is_directinputs_state() {
        let s = PadSnapshot { left: (0.0, -1.0), right: (1.0, 0.5), triggers: (1.0, 0.0), buttons: 0b101, hat: Some(90) }.to_state();
        assert_eq!(s.axes, [32768, 0, 65535, 65535, 49151, 32767, 32767, 32767]);
        assert_eq!(s.pov, [9000, 0xffff_ffff, 0xffff_ffff, 0xffff_ffff]);
        assert_eq!((s.buttons[0], s.buttons[1], s.buttons[2]), (0x80, 0, 0x80));
        assert_eq!(PadSnapshot::default().to_state().pov, [0xffff_ffff; 4]);
    }

    #[test]
    fn the_install_s_events_are_described_whole() {
        // The whole keymap.2da through SetEventDescriptions into the input object: every enabled row's event exists
        // (skipped without the install).
        let game = std::path::Path::new(match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
        if !game.join("chitin.key").is_file() {
            eprintln!("skipped: no install");
            return;
        }
        let mut res = tsl_resman::ResMan::new(game);
        if res.add("HD0:CHITIN", tsl_resman::Kind::KeyFile, 0).is_err() {
            return;
        }
        let bytes = res.read("keymap", tsl_formats::ResType::from_extension("2da").unwrap()).ok().flatten().expect("keymap.2da");
        let c2da = tsl_world::c2da::C2da::load(&bytes).unwrap();
        let table = tsl_formats::twoda::TwoDA::parse(&bytes).unwrap();
        let mut os = WinitDevices::new(600);
        let mut input = ExoInput::new(&[], &mut os);
        input.set_active(1, &mut os);
        set_event_descriptions(&mut ExoEvents(&mut input), &crate::event_table::C2daKeymap(&c2da), &mut IniText::default(), 0);
        let mut checked = 0;
        for row in 0..table.rows() {
            let label = table.row_labels[row].to_ascii_lowercase();
            let Some(number) = label.strip_prefix("action").and_then(|n| n.trim_end_matches(['a', 'b']).parse::<u32>().ok()) else { continue };
            if table.get(row, "disabled") == Some("1") || label.ends_with('b') {
                continue;
            }
            let code = table.get(row, "language0").and_then(|v| v.trim().parse::<u32>().ok()).unwrap_or(0);
            if code == 0 {
                continue;
            }
            assert!(input.event_exists(number), "event {number} ({label}) is described");
            // ... and a press of its key reaches it, where it is in the main class and not shadowed by another event's key.
            if table.get(row, "icpc") == Some("1") && label.ends_with(char::is_numeric) {
                let dik = CONTROL_CODES[code as usize];
                assert_ne!(dik, 0, "{label}: logical key {code} has a DirectInput code");
                checked += 1;
            }
        }
        assert!(checked >= 30, "{checked}");
    }

    /// gamepad.rs counts the sticks' y up, DirectInput down: the snapshot flips them; buttons, hat and triggers carry over.
    #[test]
    fn a_pad_frame_is_directinputs_snapshot() {
        let frame = crate::gamepad::PadFrame { left: (0.5, 1.0), right: (-1.0, -0.5), triggers: (1.0, 0.0), buttons: 0b1001, hat: Some(270) };
        let snap = PadSnapshot::from(&frame);
        assert_eq!(snap, PadSnapshot { left: (0.5, -1.0), right: (-1.0, 0.5), triggers: (1.0, 0.0), buttons: 0b1001, hat: Some(270) });
        let state = snap.to_state();
        assert_eq!((state.axes[0], state.axes[1], state.axes[3], state.axes[4]), (49151, 0, 0, 49151), "stick up is lY 0");
        assert_eq!((state.buttons[0], state.buttons[3], state.pov[0]), (0x80, 0x80, 27000));
    }

    /// DirectInput's product GUID of a HID pad is its USB ids with "PIDVID": a DualShock 4's (054c:05c4) is the one
    /// compares (ds4 and ps); a name with "PS4" alone is ps; an Xbox pad neither.
    #[test]
    fn pad_info_is_what_the_constructor_reads() {
        let ds4 = pad_info("Wireless Controller", Some((0x054c, 0x05c4)));
        assert_eq!(ds4.product_guid, tsl_input::controller::DS4_GUID);
        assert_eq!((ds4.x_range, ds4.y_range), (Some((0, 65535)), Some((0, 65535))));
        let flags = |info: &PadInfo| tsl_input::controller::detect(&info.product_name, &info.product_guid);
        assert_eq!(flags(&ds4), tsl_input::controller::ControllerFlags { ds4: true, ps: true });
        assert_eq!(flags(&pad_info("PS4 Controller", None)), tsl_input::controller::ControllerFlags { ds4: false, ps: true });
        assert_eq!(flags(&pad_info("Xbox Wireless Controller", Some((0x045e, 0x0b13)))), tsl_input::controller::ControllerFlags::default());
        assert_eq!(pad_info(&"x".repeat(400), None).product_name.len(), 259);
        // The input object takes the last pad's flags (the constructor's loop).
        let mut os = WinitDevices::new(600);
        assert!(ExoInput::new(&[ds4], &mut os).is_playstation_pad());
    }

    fn feed(pad: bool) -> ExoFeed {
        let rows = Rows(vec![
            ("Action239", vec![("Language0", "68"), ("ICPC", "1"), ("Repeatable", "1"), ("RepeatWait", "300"), ("RepeatRate", "40")]),
            ("Action280A", vec![("Language0", "51"), ("ICPC", "1"), ("Scale", "1"), ("ScaleMag", "2"), ("ScaleExp", "1")]),
            ("Action280B", vec![("Language0", "54")]),
        ]);
        let labels = HashMap::from([(239, "Action239 DefaultAction".to_string()), (280, "Action280".to_string())]);
        let pads = if pad { vec![pad_info("Controller (Wolverine V3 Pro)", None)] } else { Vec::new() };
        ExoFeed::new(&rows, "", labels, &pads, 600)
    }

    /// The window's events reach the input object as the game's window procedure hands them to : the cursor
    /// a button at it, the wheel; the focus to the devices.
    #[test]
    fn the_feed_takes_the_windows_mouse() {
        use winit::event::{DeviceId, ElementState, MouseButton, MouseScrollDelta, WindowEvent};
        let mut f = feed(false);
        let device = DeviceId::dummy();
        f.window_event(&WindowEvent::CursorMoved { device_id: device, position: winit::dpi::PhysicalPosition::new(120.0, 40.0) });
        f.window_event(&WindowEvent::MouseInput { device_id: device, state: ElementState::Pressed, button: MouseButton::Left });
        f.window_event(&WindowEvent::MouseWheel { device_id: device, delta: MouseScrollDelta::LineDelta(0.0, 1.0), phase: winit::event::TouchPhase::Moved });
        f.window_event(&WindowEvent::Focused(false));
        assert!(!f.devices.focused);
        let got: Vec<(u32, i32)> = f.frame_at(0, 10).iter().map(|r| (r.event, r.value)).collect();
        // The button's message carries the position (x 0x41, y 0x42) before the button (0x43); the wheel (0x46) its distance.
        assert_eq!(got, [(0x41, 120), (0x42, 40), (0x43, 1), (0x41, 120), (0x42, 40), (0x46, 120)]);
        assert_eq!((f.frames, f.events, f.menu_keys), (1, 6, 0));
    }

    /// A script of key, mouse and pad states: R's press (with its time and sequence), its repeats after RepeatWait at
    /// RepeatRate, the A/D axis PollInput reads, the mouse's click, the pad's stick (PollInput of event 8, the axis on
    /// stick 110) and the A button's menu key in the play class and in the GUI class.
    #[test]
    fn scripted_states_reach_the_clients_events() {
        let mut f = feed(true);
        let lines = run_script(&mut f, "key=r,wait=400,up=r,key=a,up=a,mouse=100;50,click=left,pad=1/0,pad=0/0,press=0,class=2,press=0", 0).unwrap();
        let text = lines.join("\n");
        assert!(text.contains("frame 1 at 33 ms: class 0 event 239 (Action239 DefaultAction) = 128 (t 0 s 1)"), "{text}");
        // Held 300 ms, the repeat sends 0, then 128 every 40 ms.
        assert!(text.contains("class 0 event 239 (Action239 DefaultAction) = 0"), "{text}");
        assert!(text.contains("step key=a\n  frame") && text.contains("PollInput 280 (Action280) -2"), "{text}");
        assert!(text.contains("class 0 event 67 (fixed: kind 1 device 1 control 0x0) = 1"), "the left button (0x43): {text}");
        assert!(text.contains("PollInput 8 (fixed: kind 3 device 2 control 0x6e) 1"), "the stick: {text}");
        assert!(text.contains("class 0 menu key 39 = 1"), "A in the play class (0x27): {text}");
        assert!(text.contains("class 2 menu key 39 = 1"), "A in the GUI class: {text}");
        assert!(f.menu_keys >= 2 && f.events > 6);
        assert!(run_script(&mut feed(false), "press=0", 0).unwrap_err().contains("no pad"));
        assert!(run_script(&mut f, "key=nosuchkey", 0).unwrap_err().contains("no key named"));
        assert!(run_script(&mut f, "jump=1", 0).unwrap_err().contains("unknown step"));
    }

    #[test]
    fn keys_are_named_as_the_script_names_them() {
        assert_eq!(key_named("r"), Some(KeyCode::KeyR));
        assert_eq!(key_named("7"), Some(KeyCode::Digit7));
        assert_eq!(key_named("F12"), Some(KeyCode::F12));
        assert_eq!(key_named("esc"), Some(KeyCode::Escape));
        assert_eq!(key_named("shift"), Some(KeyCode::ShiftLeft));
        assert_eq!(key_named("left"), Some(KeyCode::ArrowLeft));
        assert_eq!(key_named("f13"), None);
        assert_eq!(key_named("??"), None);
        // Every named key has a DirectInput code.
        for name in ["a", "z", "0", "9", "f1", "space", "enter", "tab", "ctrl", "alt", "caps", "backspace", "home", "pagedown", "delete", "minus", "equal"] {
            assert!(dik(key_named(name).unwrap()).is_some(), "{name}");
        }
    }

    /// The default script (and its pad part) over the install's keymap.2da: every step runs and R reaches its
    /// event under keymap.2da's name (skipped without the install).
    #[test]
    fn the_default_script_runs_over_the_install() {
        let game = std::path::Path::new(match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
        if !game.join("chitin.key").is_file() {
            eprintln!("skipped: no install");
            return;
        }
        let mut f = ExoFeed::from_install(game, &[pad_info("Wireless Controller", Some((0x054c, 0x05c4)))], 600).unwrap();
        assert!(f.header().contains("1 pad (ds4 true, ps true)"), "{}", f.header());
        let lines = run_script(&mut f, &format!("{DEFAULT_STEPS}{DEFAULT_PAD_STEPS}"), 0).unwrap();
        let text = lines.join("\n");
        // keymap.2da's row labels are lower case in the install; R is DefaultAction, a DualShock 4's button 0 the X slot (41).
        assert!(text.contains("event 239 (action239 DefaultAction) = 128"), "{text}");
        assert!(text.contains("class 0 menu key 41 = 1"), "{text}");
        assert!(f.events > 0 && f.menu_keys > 0, "{}", f.summary());
    }
}

#[cfg(test)]
mod key_name_tests {
    use super::*;

    /// The scan code and the extended flag: Left Ctrl 0x1d, Right Ctrl 0x9d (E0 1D), Escape 1, the keypad's Enter 0x9c.
    #[test]
    fn the_lparam_is_the_scan_code_and_the_extended_bit() {
        assert_eq!(key_name_lparam(0x1d), 0x001d_0000);
        assert_eq!(key_name_lparam(0x9d), 0x011d_0000);
        assert_eq!(key_name_lparam(0x01), 0x0001_0000);
        assert_eq!(key_name_lparam(0x9c), 0x011c_0000);
    }

    /// The wide name as the screen's bytes: Latin-1 kept, anything above as '?', cut at the NUL and at 0x4f.
    #[test]
    fn the_name_is_latin1_up_to_0x4f() {
        assert_eq!(latin1_of(&[0x45, 0x73, 0x63]), b"Esc");
        assert_eq!(latin1_of(&[0xe9, 0x41, 0x3a9, 0, 0x42]), [0xe9, 0x41, b'?']);
        assert_eq!(latin1_of(&[0x41; 0x60]).len(), 0x4f);
    }

    /// The OS has a name for a letter key's scan code (which letter depends on the keyboard layout), none for code 0.
    #[cfg(windows)]
    #[test]
    fn windows_names_a_letter_key() {
        assert!(os_key_name(0x1e).is_some_and(|n| !n.is_empty()));
        let mut d = WinitDevices::new(600);
        assert_eq!(d.key_object_name(0x1e), os_key_name(0x1e));
        // Without custom.txt the game's labels are not known; with it, past its end the label is empty.
        assert_eq!(d.key_label(7), None);
        d.labels = Some(crate::gamepad_text::Strings::load(Some(b"a\nb\nc\n"), crate::gamepad_text::CUSTOM_STRIDE));
        assert_eq!(d.key_label(1), Some(b"b".to_vec()));
        assert_eq!(d.key_label(9), Some(Vec::new()));
    }
}
