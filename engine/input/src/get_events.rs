//! In the game's order:
//! 1. The queue (internal field) is emptied. Without the wrapper, or for a class of 6 or more, the answer
//! is empty.
//! 2. The records of every device are gathered: the keyboard's buffered data (device 0) unless an edit
//! box has it (`text_flag`), then each pad's changes (devices 2 and up, [`PadBank::poll`]). The mouse
//! (device 1) has none; its messages come from the window (below).
//! 3. The records are walked in sequence order across the devices. For a device the walk looks at its next
//! record and searches the class' list for the device kind (0 keyboard, 1 mouse, 2 for every pad) for
//! the event whose control, through the binding table, is the record's control (or whose second one
//! is); records no event wants are skipped. The matched event takes the record by its kind:
//! kinds 0, 2 and 5 keep the value; kind 1 (a button) is sent as an event: for a button-like control
//! (a key, a pad button) its value, for a pad axis a step of -1, 0 or 1 when the sign of the reading
//! differs from the sign of the previous poll's; kind 3 adds the value to its running total; kind 4
//! stores it as the first or second control's reading. An event with a block timer running takes
//! nothing.
//! 4. The window's last mouse position (WM_MOUSEMOVE) is queued as the x and y events, then every queued
//! mouse message is matched on `control & 0xff` against the class' mouse list (device 1) and sent.
//! 5. The clock: the milliseconds since the last call count down every block timer (an expired one leaves the
//! list) and drive the repeats: a held key (value non-zero) sends a 0 after its delay and then alternates
//! 0 and its value at its rate; a changed value restarts and ends the walk of the list.
//! 6. The pad's buttons and hat make the menu keys: a table sets up to two event numbers per kind of class
//! (`MENU_KEYS`), sent as a press with the two static descriptions.
//!
//! The walk of step 3 is the game's, quirks included (see [`ExoInput::get_events`]).

use crate::controller::ControllerFlags;
use crate::core::{EventRecord, ExoInput};
use crate::desc::kind;
use crate::devices::{InputOs, RawRecord, is_digital, read_keyboard};

/// The event numbers the pad's buttons stand for, per slot of the game's `local_78[10]`: slot pairs
/// (class 0: 2, 3; class 1: 4, 5; classes 2 and 3: 0, 1; classes 4 and 5: 8, 9).
const CLASS_SLOT: [i32; 6] = [1, 2, 0, 0, 4, 4];

impl ExoInput {
    /// the game's GetEvents (see the module notes). `os` is the device layer; the records come back also in
    /// `self.queue`, their number in `self.events_out`.
    ///
    /// Quirks kept: the matched event is remembered per device (`nodes`) and the record taken is the next of
    /// the first device that still has one with the current sequence number, which is not always the device
    /// the match was found for (the engine then reads a stale or null list node: here the record is skipped
    /// its cursor advanced); a negative class is refused.
    pub fn get_events(&mut self, class: i32, os: &mut dyn InputOs) -> Vec<EventRecord> {
        self.queue.clear();
        let Some(wrapper) = self.wrapper.clone() else { return Vec::new() };
        if !(0..6).contains(&class) {
            return Vec::new();
        }
        let n = (self.device_count as usize).min(10);
        let mut recs: Vec<Vec<RawRecord>> = vec![Vec::new(); 10];
        if !self.text_flag {
            recs[0] = read_keyboard(&wrapper, os);
        }
        for (dev, records) in recs.iter_mut().enumerate().take(n).skip(2) {
            *records = self.bank.poll(dev - 2, wrapper.controller, os);
        }
        let mut cursor = [0usize; 10];
        let mut done = (0..n).all(|d| recs[d].is_empty());
        self.events_out = 0;
        let total: usize = (0..n).map(|d| recs[d].len()).sum();
        // aiStack_44: the list node found for each device's current record (an index into the device kind's list).
        let mut nodes: [Option<usize>; 10] = [None; 10];
        let mut current: i32 = -1;
        let mut sequence: u32 = 0;
        let controller = wrapper.controller;
        if total != 0 {
            while !done {
                let mut found = false;
                for d in 0..n {
                    let allowed = current == -1
                        || d as i32 == current
                        || recs[current as usize].len() <= cursor[current as usize];
                    if !allowed {
                        continue;
                    }
                    while !found && cursor[d] < recs[d].len() {
                        let rec = recs[d][cursor[d]];
                        nodes[d] = self.find_node(class as usize, d.min(2), rec.control);
                        if nodes[d].is_some() {
                            found = true;
                        } else {
                            cursor[d] += 1;
                        }
                    }
                }
                if found {
                    let mut picked = false;
                    let mut d = 0;
                    while !picked && d < n {
                        if cursor[d] < recs[d].len() {
                            let s = recs[d][cursor[d]].sequence;
                            if current == -1 || sequence == s {
                                sequence = s;
                                current = d as i32;
                                picked = true;
                            }
                        }
                        d += 1;
                    }
                    if !picked {
                        sequence = sequence.wrapping_add(1);
                        current = -1;
                    } else {
                        let dev = current as usize;
                        let rec = recs[dev][cursor[dev]];
                        if let Some(node) = nodes[dev] {
                            let list = &self.classes[class as usize].by_device[dev.min(2)];
                            if let Some(&event) = list.get(node) {
                                self.take_record(event, dev as u32, &rec, controller);
                            }
                        }
                        cursor[dev] += 1;
                    }
                }
                done = (0..n).all(|d| cursor[d] >= recs[d].len());
            }
        }

        // The mouse position since the last call, then the queued mouse messages.
        if wrapper.active != 0 {
            if self.pending_x != -1 {
                self.push_mouse_message(1, crate::bindings::MOUSE_X, self.pending_x);
            }
            if self.pending_y != -1 {
                self.push_mouse_message(1, crate::bindings::MOUSE_Y, self.pending_y);
            }
        }
        while let Some(message) = self.mouse_queue.pop_back() {
            let list = self.classes[class as usize].by_device[(message.device as usize).min(9)].clone();
            for event in list {
                let Some(desc) = self.desc(event) else { continue };
                if desc.control & 0xff == message.control {
                    let detailed = desc.is_detailed();
                    if detailed && let Some(d) = self.descs[event as usize].as_mut() {
                        d.accum = message.value;
                    }
                    self.queue.push(EventRecord { value: message.value, time: 0, sequence: 0, event, synthetic: false });
                    self.events_out += 1;
                    break;
                }
            }
        }
        self.pending_x = -1;
        self.pending_y = -1;

        let now = os.now_ms();
        let dt = now.wrapping_sub(self.last_tick);
        self.last_tick = now;

        // Block timers: count down, drop the ones that ran out.
        self.count_down_blocks(dt);

        // Repeats.
        let mut i = 0;
        while i < self.repeats.len() {
            let event = self.repeats[i].event;
            if self.is_event_in_class(event, class) {
                let value = self.desc(event).map(|d| d.value).unwrap_or(0);
                let r = &mut self.repeats[i];
                if value == 0 {
                    r.held = 0;
                    r.repeating = false;
                    r.value = 0;
                    r.sent = 0;
                } else if r.held == 0 && !r.repeating {
                    r.held = 1;
                    r.value = value;
                    r.sent = value;
                } else {
                    if r.value != value {
                        r.held = 1;
                        r.value = value;
                        r.sent = value;
                        r.repeating = false;
                        break;
                    }
                    r.held = r.held.wrapping_add(dt);
                    if !r.repeating {
                        if r.delay < r.held {
                            r.sent = 0;
                            self.queue.push(EventRecord { value: 0, time: 0, sequence: 0, event, synthetic: false });
                            self.events_out += 1;
                            r.repeating = true;
                            r.held = 0;
                        }
                    } else if r.rate < r.held {
                        let send = if r.sent == r.value {
                            r.sent = 0;
                            0
                        } else {
                            r.sent = r.value;
                            r.value
                        };
                        self.queue.push(EventRecord { value: send, time: 0, sequence: 0, event, synthetic: false });
                        self.events_out += 1;
                        r.held = 0;
                    }
                }
            }
            i += 1;
        }

        // The pad's buttons and hat as menu keys.
        let mut slots = [-1i32; 10];
        for dev_records in recs.iter().skip(2) {
            for rec in dev_records {
                let (control, value) = (rec.control, rec.value as u32);
                if !(0x30..=0x4f).contains(&control) {
                    if control == 0x20 {
                        match value {
                            0 => {
                                slots[0] = 0x31;
                                slots[2] = 0x31;
                            }
                            0x5a => {
                                slots[0] = 0x30;
                                slots[2] = 0x30;
                            }
                            0xb4 => {
                                slots[0] = 0x32;
                                slots[2] = 0x32;
                            }
                            0x10e => {
                                slots[0] = 0x2f;
                                slots[2] = 0x2f;
                            }
                            _ => {}
                        }
                    } else if control != 0xc && control != 0x10 && control == 8 {
                        slots[2] = 0xf2;
                    }
                } else if value != 0 {
                    let button = remap_button(control, controller);
                    menu_key(button, &mut slots);
                }
            }
        }
        let slot = CLASS_SLOT[class as usize];
        for bit in (0..2).rev() {
            let event = slots[(slot * 2 + bit) as usize];
            if event >= 0 {
                self.queue.push(EventRecord { value: 1, time: 0, sequence: 0, event: event as u32, synthetic: true });
                self.events_out += 1;
            }
        }
        self.queue.clone()
    }

    /// The search of GetEvents' walk: the first event of the class' list for the device kind whose control
    /// (through the binding table), or second control, is the record's. Its place in the list.
    fn find_node(&self, class: usize, kind_index: usize, control: u32) -> Option<usize> {
        let list = &self.classes[class].by_device[kind_index];
        for (i, &event) in list.iter().enumerate() {
            let desc = self.desc(event)?;
            if crate::bindings::code(desc.control) == Some(control) {
                return Some(i);
            }
            if desc.is_two_control() && crate::bindings::code(desc.control2) == Some(control) {
                return Some(i);
            }
        }
        None
    }

    /// : queue a mouse message (device, control, value) for the next GetEvents.
    pub fn push_mouse_message(&mut self, device: u32, control: u32, value: i32) {
        self.mouse_queue.push_front(crate::core::MouseMessage { value, device, control });
    }

    /// The matched record's effect on its event (the switch in step 3).
    fn take_record(&mut self, event: u32, dev: u32, rec: &RawRecord, _controller: ControllerFlags) {
        let Some(snapshot) = self.desc(event).cloned() else { return };
        if snapshot.blocked_ms != 0 {
            return;
        }
        match snapshot.kind {
            kind::BUTTON_0 | kind::BUTTON_2 | kind::BUTTON_5 => {
                self.descs[event as usize].as_mut().unwrap().value = rec.value;
            }
            kind::BUTTON => {
                if !is_digital(dev, rec.control) {
                    // return_false_4 is 0: any reading above or below zero counts.
                    let new = rec.value.signum();
                    let old = self.bank.previous_axis(dev, rec.control).signum();
                    if new != old {
                        self.descs[event as usize].as_mut().unwrap().value = new;
                        self.queue.push(EventRecord {
                            value: new,
                            time: rec.time as i32,
                            sequence: rec.sequence as i32,
                            event,
                            synthetic: false,
                        });
                        self.events_out += 1;
                    }
                } else {
                    self.descs[event as usize].as_mut().unwrap().value = rec.value;
                    self.queue.push(EventRecord {
                        value: rec.value,
                        time: rec.time as i32,
                        sequence: rec.sequence as i32,
                        event,
                        synthetic: false,
                    });
                    self.events_out += 1;
                }
            }
            kind::AXIS => {
                let d = self.descs[event as usize].as_mut().unwrap();
                d.accum = d.accum.wrapping_add(rec.value);
            }
            kind::TWO_CONTROL => {
                let first = crate::bindings::code(snapshot.control) == Some(rec.control);
                let d = self.descs[event as usize].as_mut().unwrap();
                if first {
                    d.accum = rec.value;
                } else {
                    d.value2 = rec.value;
                }
            }
            _ => {}
        }
    }
}

/// A DualShock 4's button numbers, put in the order the menu table is written for (the `ds4` flag of the
/// wrapper): 0x30 -> 0x32, 0x31 -> 0x30, 0x32 -> 0x31, 0x3a -> 0x38, 0x3b -> 0x39, 0x38 -> 0x36,
/// 0x39 -> 0x37, 0x36 and 0x37 -> 0x2f.
pub fn remap_button(button: u32, controller: ControllerFlags) -> u32 {
    if !controller.ds4 {
        return button;
    }
    match button {
        0x30 => 0x32,
        0x31 => 0x30,
        0x32 => 0x31,
        0x3a => 0x38,
        0x3b => 0x39,
        0x38 => 0x36,
        0x39 => 0x37,
        0x36 | 0x37 => 0x2f,
        other => other,
    }
}

/// The menu keys a pad button (0x30 .. 0x39, after the remap) sets in the slots.
pub fn menu_key(button: u32, slots: &mut [i32; 10]) {
    match button {
        0x30 => {
            slots[0] = 0x27;
            slots[3] = 0x27;
            slots[4] = 0xd9;
            slots[8] = 0x10;
        }
        0x31 => {
            slots[0] = 0x28;
            slots[2] = 0x28;
            slots[4] = 0x16;
            slots[8] = 0x11;
        }
        0x32 => {
            slots[0] = 0x29;
            slots[2] = 0x29;
            slots[8] = 0x4d;
        }
        0x33 => {
            slots[0] = 0x2a;
            slots[2] = 0x2a;
            slots[4] = 0xf0;
            slots[8] = 0x4e;
        }
        0x34 => {
            slots[0] = 0x35;
            slots[2] = 0xcc;
        }
        0x35 => {
            slots[0] = 0x36;
            slots[2] = 0xcd;
        }
        0x36 => {
            slots[0] = 0x2e;
            slots[2] = 0xb;
        }
        0x37 => {
            slots[0] = 0x2d;
            slots[2] = 0xe0;
            slots[4] = 0xfd;
        }
        0x38 => slots[2] = 0xf2,
        0x39 => {
            slots[2] = 1;
            slots[8] = 1;
        }
        _ => {}
    }
}
