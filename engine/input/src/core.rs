//! CExoInputInternal, its state and the functions that only touch
//! it: the event descriptions and their classes, AddEvent and the lookups, the repeat and block lists
//! ScaledValue and PollInput, the mouse messages, the cursor and the recorded events' text. The
//! device-state to event translation (GetEvents) is in `get_events.rs`; the game's CExoInput (the object
//! the game holds, `+4` pointing at this one) only forwards, and `facade.rs` lists the forwarders.
//!
//! the game's linked lists keep the order they are filled in: `AddHead` is `insert(0)`, `AddTail` a
//! push, iteration starts at the head.

use std::collections::VecDeque;

use crate::bindings;
use crate::controller::ControllerFlags;
use crate::desc::{ANY_DEVICE, EventDesc, kind};
use crate::devices::{InputOs, PadBank, PadInfo, Wrapper};

/// One of the six input classes (ICPC 0, ICMiniGame 1, ICPCGUI 2, ICDialog 3, ICFreeLook 4, ICMovie 5).
#[derive(Clone, Debug, Default)]
pub struct Class {
    /// +8 (a CExoString): the constructor names every class "Unnamed Input Class".
    pub name: Vec<u8>,
    /// : the events described for any device (device -1).
    pub any: Vec<u32>,
    pub by_device: [Vec<u32>; 10],
    /// / : one bit per event number (32 to a word); it grows when asked about.
    pub bits: Vec<u32>,
}

/// An entry of the repeat list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repeat {
    pub event: u32,
    /// +4: milliseconds before the first repeat.
    pub delay: u32,
    /// +8: milliseconds between repeats.
    pub rate: u32,
    /// : milliseconds the key has been held (0 while it is up).
    pub held: u32,
    /// : the value being repeated.
    pub value: i32,
    /// : the value sent last.
    pub sent: i32,
    /// : the first delay is over.
    pub repeating: bool,
}

/// One entry of the queue GetEvents fills.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EventRecord {
    /// +0: the value (a key's 0x80 or 0, 1 and 0 of a button the pad made, an axis' step).
    pub value: i32,
    /// +4 and +8: the device record's time and sequence number (0 for the mouse and the synthetic ones).
    pub time: i32,
    pub sequence: i32,
    /// : the description (its event number is what the client reads at internal field).
    pub event: u32,
    /// The description is one of the two static ones GetEvents fills for the pad's menu keys
    /// not an entry of the table.
    pub synthetic: bool,
}

/// A mouse message the window handler queued.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MouseMessage {
    pub value: i32,
    pub device: u32,
    pub control: u32,
}

/// The cursor's visibility bookkeeping.
#[derive(Clone, Copy, Debug)]
pub struct CursorState {
    /// : the game wants the cursor shown (HideMouse / ShowMouse).
    pub wanted: bool,
    /// : the cursor is shown now.
    pub shown: bool,
    /// : how long the cursor has stayed where it is (the update's seconds argument added up).
    pub idle: f32,
    /// / ec: where it was.
    pub last: (i32, i32),
    /// : the position has not been read yet.
    pub first: bool,
}

impl Default for CursorState {
    fn default() -> CursorState {
        CursorState { wanted: true, shown: true, idle: 0.0, last: (0, 0), first: true }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct StickLatch {
    pub captured: bool,
    pub moved: bool,
    pub x: f32,
    pub y: f32,
}

/// CExoInputInternal.
#[derive(Debug)]
pub struct ExoInput {
    pub classes: [Class; 6],
    pub descs: Vec<Option<EventDesc>>,
    pub blocked: Vec<u32>,
    pub repeats: Vec<Repeat>,
    pub last_tick: u32,
    /// The wrapper object, None when DirectInput did not start.
    pub wrapper: Option<Wrapper>,
    pub bank: PadBank,
    pub queue: Vec<EventRecord>,
    pub events_out: i32,
    pub active: i32,
    pub device_count: u32,
    pub mouse_queue: VecDeque<MouseMessage>,
    pub mouse_mode: bool,
    pub pending_x: i32,
    pub pending_y: i32,
    pub warp: bool,
    pub cursor_shown: i32,
    pub cursor_next: u32,
    pub mouse_dx: f32,
    pub mouse_dy: f32,
    pub text_flag: bool,
    pub cursor_flag: bool,
    /// +4: an edit box is being typed in ( sets it, clears it; CExoInput's
    /// reads it).
    pub text_entry: bool,
    pub cursor: CursorState,
    pub latches: [StickLatch; 10],
}

/// WriteEventToFile would write through a null file or read past the queue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecordingFault;

/// "Unnamed Input Class".
pub const CLASS_NAME: &[u8] = b"Unnamed Input Class";

impl ExoInput {
    /// The constructor when DirectInput did not start (the wrapper is deleted): the table and the
    /// classes stay as the member constructors left them, GetEvents answers nothing.
    pub fn without_devices() -> ExoInput {
        ExoInput {
            classes: Default::default(),
            descs: Vec::new(),
            blocked: Vec::new(),
            repeats: Vec::new(),
            last_tick: 0,
            wrapper: None,
            bank: PadBank::default(),
            queue: Vec::new(),
            events_out: 0,
            active: 0,
            device_count: 10,
            mouse_queue: VecDeque::new(),
            mouse_mode: false,
            pending_x: -1,
            pending_y: -1,
            warp: false,
            cursor_shown: -1,
            cursor_next: 0,
            mouse_dx: 0.0,
            mouse_dy: 0.0,
            text_flag: false,
            cursor_flag: false,
            text_entry: false,
            cursor: CursorState::default(),
            latches: [StickLatch::default(); 10],
        }
    }

    /// The constructor with DirectInput running: the wrapper ( part that is
    /// logic: the pad count, the per-pad tables and the controller flags of the last pad), the device
    /// count (pads + 2, 10 above 8 pads), a table of one empty entry, the six classes named, the clock.
    pub fn new(pads: &[PadInfo], os: &mut dyn InputOs) -> ExoInput {
        let now = os.now_ms();
        let pad_count = pads.len() as u32;
        let flags = crate::controller::flags_after_loop(
            &pads.iter().map(|p| Some(crate::controller::detect(&p.product_name, &p.product_guid))).collect::<Vec<_>>(),
        );
        let mut input = ExoInput::without_devices();
        input.wrapper = Some(Wrapper::new(pad_count, flags));
        input.bank = PadBank::new(pads, now);
        input.device_count = if pad_count > 8 { 10 } else { pad_count + 2 };
        input.descs = vec![None];
        for class in &mut input.classes {
            class.name = CLASS_NAME.to_vec();
        }
        input.last_tick = now;
        input.active = 0;
        input
    }

    /// The controller flags of the wrapper (all clear without one).
    pub fn controller(&self) -> ControllerFlags {
        self.wrapper.as_ref().map(|w| w.controller).unwrap_or_default()
    }

    /// The description of an event, if any.
    pub fn desc(&self, event: u32) -> Option<&EventDesc> {
        self.descs.get(event as usize).and_then(|d| d.as_ref())
    }

    fn grow_table(&mut self, event: u32) {
        // : `if (count <= event) { SetCount(event * 2 + 1); zero the new entries }`.
        let count = self.descs.len();
        if count <= event as usize {
            self.descs.resize(event as usize * 2 + 1, None);
        }
    }

    pub fn describe(&mut self, event: u32, kind: u32, device: i32, control: u32, control2: u32) -> bool {
        // the game's compare is signed, so -1 (any device) passes; a device below -1 would index before the
        // lists in AddEvent and is refused here.
        if !(-1..10).contains(&device) {
            return false;
        }
        self.grow_table(event);
        if self.descs[event as usize].is_some() {
            return false;
        }
        let desc = match kind {
            0 | 1 | 2 | 5 => Some(EventDesc::plain(event, kind, device, control)),
            3 => Some(EventDesc::detailed(event, kind, device, control)),
            4 => Some(EventDesc::two_control(event, kind, device, control, control2)),
            _ => None,
        };
        self.descs[event as usize] = desc;
        true
    }

    /// CExoInputInternal::IsEventInClass: the class' bit set is grown with zeros to
    /// `(event / 32) * 2 + 1` words when it is too short.
    pub fn is_event_in_class(&mut self, event: u32, class: i32) -> bool {
        if !(0..6).contains(&class) {
            return false;
        }
        let word = (event / 32) as usize;
        let bits = &mut self.classes[class as usize].bits;
        if bits.len() <= word {
            bits.resize(word * 2 + 1, 0);
        }
        bits[word] & (1u32 << (event & 31)) != 0
    }

    /// CExoInputInternal::GetEvent: the event's description for a class (-1 any); None when it
    /// is not in that class or has none.
    pub fn get_event(&mut self, event: u32, class: i32) -> Option<u32> {
        if (0..6).contains(&class) {
            if self.is_event_in_class(event, class) { self.desc(event).map(|_| event) } else { None }
        } else if class == -1 && (event as usize) < self.descs.len() {
            self.desc(event).map(|_| event)
        } else {
            None
        }
    }

    /// CExoInputInternal::IsControlUsed: the event of the class and device that already uses
    /// the control (as its own, or its second), searching the device's list from its head.
    pub fn is_control_used(&self, control: u32, device: i32, class: i32) -> Option<u32> {
        if !(0..6).contains(&class) || !(0..10).contains(&device) || control >= bindings::CONTROLS as u32 {
            return None;
        }
        for &event in &self.classes[class as usize].by_device[device as usize] {
            let desc = self.desc(event)?;
            if desc.control == control {
                return Some(event);
            }
            if desc.is_two_control() && desc.control2 == control {
                return Some(event);
            }
        }
        None
    }

    pub fn add_event(&mut self, event: u32, class: u32) -> bool {
        if class >= 6 {
            return false;
        }
        let Some(desc) = self.desc(event).cloned() else { return false };
        if self.is_event_in_class(event, class as i32) {
            return false;
        }
        if desc.control != 0x86 && self.is_control_used(desc.control, desc.device, class as i32).is_some() {
            return false;
        }
        if desc.is_two_control() && desc.control2 != 0x86 && self.is_control_used(desc.control2, desc.device, class as i32).is_some() {
            return false;
        }
        if let Some(d) = self.descs[event as usize].as_mut() {
            d.added += 1;
        }
        let c = &mut self.classes[class as usize];
        if desc.device == ANY_DEVICE {
            c.any.insert(0, event);
        } else {
            c.by_device[desc.device as usize].insert(0, event);
            c.bits[(event / 32) as usize] |= 1u32 << (event & 31);
        }
        true
    }

    /// : take an event's description out. It looks up the first class the event is in
    /// removes the head of the device's list there (not the event's own node: the game's search compares
    /// the node with the event number as the argument was overwritten, so the first node is always
    /// taken) and clears the whole 32-event word of the class' bit set
    /// then frees the description. The class found, -1 when the event had no description or was in none.
    pub fn remove_event(&mut self, event: u32) -> i32 {
        let Some(desc) = self.descs.get(event as usize).and_then(|d| d.clone()) else { return -1 };
        self.descs[event as usize] = None;
        let mut found = -1;
        for class in 0..6 {
            if self.is_event_in_class(event, class) {
                found = class;
                break;
            }
        }
        if found == -1 {
            return -1;
        }
        let class = &mut self.classes[found as usize];
        let list = if desc.device == ANY_DEVICE { &mut class.any } else { &mut class.by_device[desc.device as usize] };
        if list.is_empty() {
            return -1;
        }
        // The search `while (node && event == 0) next` walks to the end for event 0 (nothing found, -1);
        // with any other number the head stands.
        if event == 0 {
            return -1;
        }
        list.remove(0);
        class.bits[(event / 32) as usize] = 0;
        found
    }

    pub fn set_scale(&mut self, event: u32, scale: f32, power: f32) -> bool {
        let Some(old) = self.desc(event).cloned() else { return false };
        if old.is_detailed() {
            let d = self.descs[event as usize].as_mut().expect("checked");
            d.scale = scale;
            d.power = power;
            d.has_scale = true;
            return true;
        }
        match old.kind {
            0 | 2 | 5 => {
                let mut copy = old.copy_base();
                copy.variant = crate::desc::Variant::Detailed;
                copy.scale = scale;
                copy.power = power;
                copy.has_scale = true;
                let class = self.remove_event(event);
                self.descs[event as usize] = Some(copy);
                self.add_event(event, class as u32);
                true
            }
            _ => false,
        }
    }

    pub fn set_repeatable(&mut self, event: u32, delay: u32, rate: u32) -> bool {
        let Some(desc) = self.desc(event) else { return false };
        if desc.kind != kind::BUTTON {
            return false;
        }
        for r in &mut self.repeats {
            if r.event == event {
                r.delay = delay;
                r.rate = rate;
                return true;
            }
        }
        self.repeats.insert(0, Repeat { event, delay, rate, held: 0, value: 0, sent: 0, repeating: false });
        true
    }

    pub fn clear_repeat(&mut self, event: u32) {
        let Some(desc) = self.desc(event) else { return };
        if desc.kind != kind::BUTTON {
            return;
        }
        for r in &mut self.repeats {
            if r.event == event {
                r.held = 0;
                r.repeating = false;
                r.value = 0;
                r.sent = 0;
                return;
            }
        }
    }

    pub fn block_event(&mut self, event: u32, ms: u32) {
        let Some(desc) = self.descs.get_mut(event as usize).and_then(|d| d.as_mut()) else { return };
        desc.blocked_ms = ms;
        let number = desc.event;
        for i in 0..self.blocked.len() {
            let other = self.blocked[i];
            if self.desc(other).map(|d| d.event) == Some(number) {
                if ms != 0 {
                    return;
                }
                self.blocked.remove(i);
                return;
            }
        }
        self.blocked.push(event);
    }

    /// GetEvents' countdown of the blocked list: `dt` whole milliseconds (the
    /// difference of the timer's readings) come off every listed event's block time; a time greater
    /// than them is lowered by them, any other is set to 0 and the event taken off
    /// the list.
    pub fn count_down_blocks(&mut self, dt: u32) {
        let mut i = 0;
        while i < self.blocked.len() {
            let id = self.blocked[i];
            let Some(desc) = self.descs.get_mut(id as usize).and_then(|d| d.as_mut()) else {
                i += 1;
                continue;
            };
            if dt < desc.blocked_ms {
                desc.blocked_ms -= dt;
                i += 1;
            } else {
                desc.blocked_ms = 0;
                self.blocked.remove(i);
            }
        }
    }

    /// CExoInput::EventExists.
    pub fn event_exists(&self, event: u32) -> bool {
        (event as usize) < self.descs.len() && self.descs[event as usize].is_some()
    }

    /// CExoInputInternal::ClearAllInputEventDescriptions: the per-device lists of every class
    /// (for the devices there are; the "any" lists stay), the class bit sets zeroed (their length kept)
    /// and the table emptied (its entries not freed).
    pub fn clear_all(&mut self) {
        let devices = self.device_count as usize;
        for class in &mut self.classes {
            for list in class.by_device.iter_mut().take(devices) {
                list.clear();
            }
            class.bits.fill(0);
        }
        self.descs.clear();
    }

    /// - controls 6.. 0x57 (the keys, a key record's 0x80): divided by 128
    /// - controls 3 and 4 (the mouse position): divided by 100 and held to -1.. 1
    /// - every other control with a value: the distance above the range's start, as a share of the range
    /// `((|v| - low) - 1) / (high - low)` held to 1 and given the value's sign (a pad's stick).
    ///
    /// Arithmetic as the x87 does it with the CRT's 53-bit precision: the f32 stores are rounded, the
    /// divisions and differences in double.
    pub fn scaled_value(&self, desc: &EventDesc, control: u32, raw: i32) -> f32 {
        let value = raw as f32;
        if !desc.is_detailed() || !desc.has_scale {
            return value;
        }
        if (bindings::KEY_FIRST..=bindings::KEY_LAST).contains(&control) {
            return (f64::from(value) / 128.0) as f32;
        }
        if control == bindings::MOUSE_X || control == bindings::MOUSE_Y {
            let t = f64::from(value) / 100.0;
            return if t <= 1.0 {
                if -1.0 <= t { t as f32 } else { -1.0 }
            } else {
                1.0
            };
        }
        if raw == 0 {
            return value;
        }
        let code = bindings::code(control).unwrap_or(0);
        let device = desc.device as u32;
        let high = crate::devices::axis_high(device, code);
        let low = crate::devices::axis_low(device, code);
        let magnitude = f64::from(value).abs() as f32;
        let numerator = (f64::from(magnitude) - f64::from(low)) - 1.0;
        let span = (f64::from(high) - f64::from(low)) as f32;
        let ratio = numerator / f64::from(span);
        let share = if ratio > 1.0 { 1.0 } else { ratio as f32 };
        let sign: f32 = if raw < 0 { -1.0 } else { 1.0 };
        share * sign
    }

    pub fn poll_input(&mut self, event: u32, class: i32) -> f32 {
        if !(0..6).contains(&class) {
            return 0.0;
        }
        if !self.is_event_in_class(event, class) {
            return 0.0;
        }
        let Some(desc) = self.get_event(event, class).and_then(|e| self.desc(e).cloned()) else { return 0.0 };
        let mut value: f32 = 0.0;
        match desc.kind {
            0 | 2 | 5 => value = self.scaled_value(&desc, desc.control, desc.value),
            1 => return 0.0,
            3 => {
                let step = self.scaled_value(&desc, desc.control, desc.accum.wrapping_sub(desc.value));
                value = step + 0.0;
                if let Some(d) = self.descs[event as usize].as_mut() {
                    d.value = desc.accum;
                }
            }
            4 => {
                let first = self.scaled_value(&desc, desc.control, desc.accum);
                let second = self.scaled_value(&desc, desc.control2, desc.value2);
                value = (f64::from(first) - f64::from(second)) as f32;
            }
            _ => {}
        }
        if desc.is_detailed() {
            let powered = f64::from(value).powf(f64::from(desc.power)) as f32;
            if value >= 0.0 || value.is_nan() {
                value = powered;
            } else {
                value = powered;
                if value > 0.0 {
                    value = -value;
                }
            }
            value *= desc.scale;
        }
        value
    }

    pub fn write_event_line(&self, tick: i32, index: i32, has_file: bool) -> Result<Option<String>, RecordingFault> {
        let in_queue = index >= 0 && index < self.events_out;
        if !has_file && in_queue {
            return Ok(None);
        }
        if !in_queue {
            return Err(RecordingFault);
        }
        let record = self.queue.get(index as usize).ok_or(RecordingFault)?;
        Ok(Some(format!("{} {} {} {}\n", tick, 'I', record.event, record.value)))
    }

    /// CExoInputInternal::SetMouseMode: the mouse mode (1 is the free-look mouse that hides the
    /// cursor); a change refreshes the cursor. True always.
    pub fn set_mouse_mode(&mut self, mode: bool, os: &mut dyn InputOs) -> bool {
        if mode != self.mouse_mode {
            self.mouse_mode = mode;
            if mode {
                self.cursor.wanted = false;
            }
            self.refresh_mouse_cursor(false, os);
        }
        true
    }

    /// CExoInputInternal::RefreshMouseCursor: put the cursor image up again.
    pub fn refresh_mouse_cursor(&mut self, flag: bool, os: &mut dyn InputOs) {
        let mut id = self.cursor_shown;
        self.cursor_shown = -1;
        if id == -1 {
            id = 1;
        }
        self.set_mouse_cursor(id as u32, self.cursor_next, flag, os);
    }

    pub fn set_mouse_cursor(&mut self, id: u32, _next: u32, flag: bool, os: &mut dyn InputOs) -> u32 {
        self.cursor_flag = flag;
        let mut resource = id;
        if flag {
            // local_8 = id & 0x80000001; if negative, ((local_8 - 1) | 0xfffffffe) + 1; local_8 += id.
            let mut v = id & 0x8000_0001;
            if (v as i32) < 0 {
                v = (v.wrapping_sub(1) | 0xffff_fffe).wrapping_add(1);
            }
            resource = v.wrapping_add(id);
        }
        if self.cursor_shown as u32 != resource {
            self.cursor_shown = id as i32;
            if !self.mouse_mode {
                os.set_cursor_resource((resource & 0xffff) as u16);
            }
        }
        resource
    }

    pub fn hide_mouse(&mut self) {
        self.cursor.wanted = false;
    }
    pub fn show_mouse(&mut self) {
        self.cursor.wanted = true;
    }

    /// : the cursor is shown.
    pub fn mouse_shown(&self) -> bool {
        self.cursor.shown
    }

    /// (per frame, `seconds` the frame's argument as a float): hide the cursor after it has
    /// stayed still while the game has the focus for 400 (of the same unit), show it at once when it moves
    /// or the game wants it; ShowCursor is called until its counter crosses zero.
    pub fn update_cursor(&mut self, seconds: f32, os: &mut dyn InputOs) {
        let position = os.cursor_pos();
        if self.cursor.first {
            self.cursor.last = os.cursor_pos();
            self.cursor.first = false;
        }
        if position == self.cursor.last && os.game_focused() {
            self.cursor.idle += seconds;
        } else {
            self.cursor.idle = 0.0;
        }
        self.cursor.last = position;
        let show = self.cursor.wanted && self.cursor.idle < 400.0;
        if self.cursor.shown != show {
            self.cursor.shown = show;
            if !show {
                while os.show_cursor(false) >= 0 {}
            } else {
                while os.show_cursor(true) < 0 {}
            }
        }
    }

    pub fn set_mouse_pos(&mut self, x: i32, y: i32, keep: bool, os: &mut dyn InputOs) {
        let height = os.display_height();
        os.warp_cursor(x, (height - 1) - y);
        if !keep {
            self.warp = true;
        }
        for i in 0..self.queue.len() {
            let record = self.queue[i];
            if record.synthetic {
                continue;
            }
            if let Some(d) = self.descs.get_mut(record.event as usize).and_then(|d| d.as_mut()) {
                if d.control == bindings::MOUSE_X && d.is_detailed() {
                    d.value = x;
                }
                if d.control == bindings::MOUSE_Y && d.is_detailed() {
                    d.value = y;
                }
            }
        }
    }

    /// : the mouse' relative movement of the last [`ExoInput::read_mouse_delta`].
    pub fn mouse_delta(&self) -> (f32, f32) {
        (self.mouse_dx, self.mouse_dy)
    }

    /// : read the mouse' relative movement and keep it as -1.. 1 (the negated movement over
    /// the sensitivity divisor, 100.0 at ); both zero when the read failed.
    pub fn read_mouse_delta(&mut self, divisor: f32, os: &mut dyn InputOs) {
        let state = self.wrapper.as_ref().and_then(|w| crate::devices::read_mouse(w, os));
        match state {
            Some(state) => {
                self.mouse_dx = mouse_axis(state.x, divisor);
                self.mouse_dy = mouse_axis(state.y, divisor);
            }
            None => {
                self.mouse_dx = 0.0;
                self.mouse_dy = 0.0;
            }
        }
    }

    /// : the sum of every connected
    /// pad's stick, each axis held to -1.. 1, with 6553 (a fifth of the range) as the dead zone and 32768
    /// the scale. `which == 1` reads lRx / lRy and ignores a pad until it has moved from the reading it
    /// first showed (a trigger that rests off centre); any other value reads lX / lY.
    pub fn stick(&mut self, which: i32) -> (f32, f32) {
        let (mut sum_x, mut sum_y) = (0.0f32, 0.0f32);
        let pads = self.wrapper.as_ref().map(|w| (w.pad_count & 0xff) as usize).unwrap_or(0);
        for i in 0..pads.min(10) {
            if !self.bank.connected[i] {
                continue;
            }
            let Some(record) = self.bank.current.get(i) else { continue };
            let (raw_x, raw_y) = if which == 1 {
                (record.state.axes[3], record.state.axes[4])
            } else {
                (record.state.axes[0], record.state.axes[1])
            };
            if which == 1 {
                let latch = &mut self.latches[i];
                if !latch.captured {
                    latch.x = raw_x as f32;
                    latch.y = raw_y as f32;
                    latch.captured = true;
                }
                if !latch.moved {
                    if f64::from(latch.x) == f64::from(raw_x) && f64::from(latch.y) == f64::from(raw_y) {
                        continue;
                    }
                    latch.moved = true;
                }
            }
            let x = stick_axis(raw_x);
            let y = stick_axis(raw_y);
            sum_x = clamp_unit(sum_x + x);
            sum_y = clamp_unit(sum_y + y);
        }
        (sum_x, sum_y)
    }

    /// : the pad is a PlayStation controller (the HUD's glyphs).
    pub fn is_playstation_pad(&self) -> bool {
        self.wrapper.as_ref().map(|w| w.controller.ps).unwrap_or(false)
    }

    /// : the wrapper's pad count (as a byte; 0 without one is not read by the engine: it
    /// dereferences the wrapper).
    pub fn pad_count(&self) -> u8 {
        self.wrapper.as_ref().map(|w| w.pad_count as u8).unwrap_or(0)
    }

    /// : while set, GetEvents leaves the keyboard's buffered data alone.
    pub fn set_text_flag(&mut self, on: bool) {
        self.text_flag = on;
    }

    pub fn cursor_flag(&self) -> bool {
        self.cursor_flag
    }

    pub fn set_active(&mut self, state: i32, os: &mut dyn InputOs) {
        self.active = state;
        if let Some(w) = self.wrapper.as_mut() {
            w.set_active(state, os);
        }
    }

    /// / : an edit box takes the keyboard / gives it back. With the wrapper the
    /// keyboard is let go of / acquired; the flag at +4 is set by the first, and by the second only with the
    /// wrapper.
    pub fn begin_text_entry(&mut self, os: &mut dyn InputOs) {
        if let Some(w) = self.wrapper.as_mut() {
            w.begin_text_entry(os);
        }
        self.text_entry = true;
    }
    pub fn end_text_entry(&mut self, os: &mut dyn InputOs) {
        match self.wrapper.as_mut() {
            Some(w) => {
                w.end_text_entry(os);
                self.text_entry = false;
            }
            None => self.text_entry = true,
        }
    }

    /// (CExoInput's accessor of +4): an edit box is being typed in.
    pub fn in_text_entry(&self) -> bool {
        self.text_entry
    }

    pub fn wrapper_active(&self) -> i32 {
        self.wrapper.as_ref().map(|w| w.active).unwrap_or(0)
    }

    pub fn rumble_state(&self) -> u32 {
        0
    }
    pub fn rumble(&mut self, _pad: i32, _strength: f32, _seconds: f32) {}

    pub fn pause_rumble(&mut self) {
        if let Some(w) = self.wrapper.as_mut() {
            w.rumble_paused = true;
        }
    }
    pub fn unpause_rumble(&mut self) {
        if let Some(w) = self.wrapper.as_mut() {
            w.rumble_paused = false;
        }
    }

    /// CExoInputInternal's (CExoInput::ClearEvents): forget what the devices showed: flush the
    /// mouse' and the keyboard's buffers, zero every description's value (and totals), put every repeat
    /// entry back to waiting and drop the queued mouse messages. Nothing happens without the wrapper.
    pub fn clear_events(&mut self, os: &mut dyn InputOs) {
        if self.wrapper.is_none() {
            return;
        }
        os.flush_mouse();
        os.flush_keyboard();
        for desc in self.descs.iter_mut().flatten() {
            match desc.kind {
                0 | 1 | 2 | 5 => desc.value = 0,
                3 => {
                    desc.accum = 0;
                    desc.value = 0;
                }
                4 => {
                    desc.accum = 0;
                    desc.value2 = 0;
                    desc.value = 0;
                }
                _ => {}
            }
        }
        for r in &mut self.repeats {
            r.held = 0;
            r.repeating = false;
        }
        while let Some(message) = self.mouse_queue.pop_back() {
            let _ = message;
        }
    }
}

/// One axis of : `-v * 1.0 / divisor` held to -1.. 1, as the game's x87 does it (f32 negated
/// value times 1.0 in double, divided by the f32 divisor as a double).
pub fn mouse_axis(v: i32, divisor: f32) -> f32 {
    let q = (f64::from((-(i64::from(v))) as f32) * 1.0) / f64::from(divisor);
    if q <= 1.0 {
        if -1.0 <= q { q as f32 } else { -1.0 }
    } else {
        1.0
    }
}

/// reading of one stick axis: beyond +-6553 the value over 32768, else 0.
pub fn stick_axis(raw: i32) -> f32 {
    let v = raw as f32;
    if 6553.0 < f64::from(v) || f64::from(v) < -6553.0 { (f64::from(v) / 32768.0) as f32 } else { 0.0 }
}

fn clamp_unit(v: f32) -> f32 {
    let upper = if v <= 1.0 { v } else { 1.0 };
    if -1.0 <= upper { upper } else { -1.0 }
}
