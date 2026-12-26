//! The pattern is the project's core architecture: the logic over a trait, offset for
//! offset and step by step with the engine; the operating system under it is [`devices::InputOs`] (the
//! keyboard, the mouse, the pads, the clock, the cursor) and, for the IME, [`ime::Imm`]. The standalone
//! engine's winit (and gilrs) backend implements them (tsl-render's `exo_backend.rs`); the game's own
//! DirectInput calls are glue (the COM plumbing winit and gilrs replace) and are listed, with their sizes
//! in [`standalone::GLUE`].
//!
//! - [`bindings`]: the logical-control table CExoInputInternal's constructor fills.
//! - [`desc`]: the three event description classes.
//! - [`core`]: [`core::ExoInput`], the object's state and the functions that only touch it.
//! - [`get_events`]: GetEvents (devices' state to the client's events).
//! - [`devices`]: the wrapper's logic (the pad poll, the keyboard and mouse reads, SetActive).
//! - [`window`]: the window's mouse messages.
//! - [`controller`]: the pad's kind by name and GUID.
//! - [`ime`], [`keyname`]: the IME text and the key names.
//! - [`standalone`]: the functions held, for tools/progress.py.

pub mod bindings;
pub mod controller;
pub mod core;
pub mod desc;
pub mod devices;
pub mod get_events;
pub mod keyname;
pub mod window;

pub use crate::core::{EventRecord, ExoInput};
pub use crate::devices::InputOs;

#[cfg(test)]
mod tests {
    use crate::bindings::{CONTROL_CODES, KEY_FIRST, KEY_LAST};
    use crate::controller::{ControllerFlags, DS4_GUID, detect};
    use crate::core::ExoInput;
    use crate::desc::{ANY_DEVICE, EventDesc, kind};
    use crate::devices::{DiError, InputOs, MouseState, PadBank, PadInfo, PadState, RawRecord, axis_delta, axis_high, axis_low};
    use crate::window::WM_MBUTTONDOWN;

    #[derive(Default)]
    struct MockOs {
        now: u32,
        keys: Vec<RawRecord>,
        pad: Option<PadState>,
        cursor_loads: Vec<u16>,
        show_calls: u32,
        constant_show: Option<i32>,
        show_counter: i32,
        focused: bool,
    }

    impl InputOs for MockOs {
        fn now_ms(&mut self) -> u32 { self.now }
        fn read_keyboard(&mut self) -> Result<Vec<RawRecord>, DiError> { Ok(std::mem::take(&mut self.keys)) }
        fn acquire_keyboard(&mut self) -> bool { true }
        fn unacquire_keyboard(&mut self) {}
        fn flush_keyboard(&mut self) { self.keys.clear(); }
        fn key_object_name(&mut self, _: u32) -> Option<Vec<u8>> { None }
        fn key_label(&mut self, _: u32) -> Option<Vec<u8>> { None }
        fn read_mouse(&mut self) -> Result<MouseState, DiError> { Ok(MouseState::default()) }
        fn acquire_mouse(&mut self) -> bool { true }
        fn unacquire_mouse(&mut self) {}
        fn flush_mouse(&mut self) {}
        fn poll_pad(&mut self, dev: usize) -> Result<PadState, DiError> {
            match (dev, self.pad) {
                (0, Some(s)) => Ok(s),
                _ => Err(DiError::Other(1)),
            }
        }
        fn acquire_pad(&mut self, _: usize) -> bool { self.pad.is_some() }
        fn unacquire_pad(&mut self, _: usize) {}
        fn set_cursor_resource(&mut self, id: u16) { self.cursor_loads.push(id); }
        fn cursor_pos(&mut self) -> (i32, i32) { (0, 0) }
        fn warp_cursor(&mut self, _: i32, _: i32) {}
        fn show_cursor(&mut self, show: bool) -> i32 {
            self.show_calls += 1;
            if let Some(c) = self.constant_show {
                return c;
            }
            self.show_counter += if show { 1 } else { -1 };
            self.show_counter
        }
        fn game_focused(&mut self) -> bool { self.focused }
        fn display_height(&mut self) -> i32 { 720 }
    }

    fn pidvid(vid: u16, pid: u16) -> [u8; 16] {
        let mut g = [0u8; 16];
        g[0..2].copy_from_slice(&vid.to_le_bytes());
        g[2..4].copy_from_slice(&pid.to_le_bytes());
        g[10..16].copy_from_slice(b"PIDVID");
        g
    }

    #[test]
    fn remove_event_and_set_scale_preserve_siblings_and_multi_class() {
        let mut os = MockOs::default();
        let mut inp = ExoInput::new(&[], &mut os);
        assert!(inp.describe(1, kind::BUTTON_0, 0, 51, 0x86));
        assert!(inp.describe(2, kind::BUTTON_0, 0, 52, 0x86));
        assert!(inp.describe(3, kind::BUTTON_0, 0, 53, 0x86));
        assert!(inp.add_event(1, 0));
        assert!(inp.add_event(1, 2));
        assert!(inp.add_event(2, 0));
        assert!(inp.add_event(2, 2));
        assert!(inp.add_event(3, 0));

        // set_scale upgrades plain event in place without breaking siblings or class 2 membership.
        assert!(inp.set_scale(2, 2.0, 1.5));
        assert!(inp.is_event_in_class(1, 0));
        assert!(inp.is_event_in_class(1, 2));
        assert!(inp.is_event_in_class(2, 0));
        assert!(inp.is_event_in_class(2, 2));
        assert!(inp.is_event_in_class(3, 0));

        // remove_event(2) deletes ONLY event 2 from both classes and preserves sibling bits 1 and 3.
        assert_eq!(inp.remove_event(2), 0);
        assert!(!inp.is_event_in_class(2, 0));
        assert!(!inp.is_event_in_class(2, 2));
        assert!(inp.is_event_in_class(1, 0));
        assert!(inp.is_event_in_class(1, 2));
        assert!(inp.is_event_in_class(3, 0));
        assert_eq!(inp.classes[0].by_device[0], vec![3, 1]);
        assert_eq!(inp.classes[2].by_device[0], vec![1]);

        // Event 0 can be described, added, and removed cleanly.
        assert!(inp.describe(0, kind::BUTTON, 0, 54, 0x86));
        assert!(inp.add_event(0, 0));
        assert_eq!(inp.remove_event(0), 0);
        assert!(!inp.event_exists(0));
    }

    #[test]
    fn poll_input_and_scaled_value_avoid_nan_and_deadzone_sign_flip() {
        let mut os = MockOs::default();
        let mut inp = ExoInput::new(&[], &mut os);
        // Two-button keyboard axis with fractional ScaleExp (1.5) pushed negative.
        assert!(inp.describe(280, kind::TWO_CONTROL, 0, 51, 54)); // A, D
        assert!(inp.add_event(280, 0));
        assert!(inp.set_scale(280, 1.0, 1.5));
        inp.descs[280].as_mut().unwrap().accum = 0;
        inp.descs[280].as_mut().unwrap().value2 = 0x80;
        let v = inp.poll_input(280, 0);
        assert!(v.is_finite() && (v + 1.0).abs() < 1e-6, "negative fractional power must not NaN: {v}");

        // Keyboard codes 0x58..=0x6d (e.g. NumpadEnter=0x58, Minus=0x5e, IntlBackslash=0x6d) scale by 1/128.
        let mut d = EventDesc::detailed(10, kind::BUTTON_0, 0, 0x5e);
        d.has_scale = true;
        assert_eq!(inp.scaled_value(&d, 0x5e, 0x80), 1.0);
        assert_eq!(inp.scaled_value(&d, KEY_LAST, 0x80), 1.0);
        assert_eq!(KEY_FIRST, 6);
        assert_eq!(KEY_LAST, 0x6d);

        // Pad right-stick (0x0c/0x10) has full analog range and deadzone boundary never flips sign.
        assert_eq!(axis_high(2, 0x0c), 32767.0);
        assert_eq!(axis_low(2, 0x0c), 8191.75);
        assert_eq!(axis_high(2, 0x10), 32767.0);
        assert_eq!(axis_low(2, 0x10), 8191.75);
        let mut pad_d = EventDesc::detailed(11, kind::AXIS, 2, 116); // control 116 -> code 0x0c
        pad_d.has_scale = true;
        let just_past_dz = inp.scaled_value(&pad_d, 116, 8192);
        assert!(just_past_dz >= 0.0 && just_past_dz.is_finite(), "deadzone edge flipped sign: {just_past_dz}");
        let neg_dz = inp.scaled_value(&pad_d, 116, -8192);
        assert!(neg_dz <= 0.0 && neg_dz.is_finite(), "negative deadzone edge flipped sign: {neg_dz}");

        // Digital button with span == 0 returns finite +/-1 instead of NaN.
        let mut btn_d = EventDesc::detailed(12, kind::BUTTON_0, 2, 118); // button 0x32
        btn_d.has_scale = true;
        assert_eq!(inp.scaled_value(&btn_d, 118, 1), 1.0);
    }

    #[test]
    fn pad_bank_handles_signed_ranges_all_pov_hats_and_simultaneous_keyboard_input() {
        // Signed axis range (-32768, 32767): centre is 0, deadzone 8191.75, full deflections exact.
        assert_eq!(axis_delta(0, (-32768, 32767), 0), (0, None));
        assert_eq!(axis_delta(5000, (-32768, 32767), 0), (0, None));
        assert_eq!(axis_delta(32767, (-32768, 32767), 0), (32767, Some(32767)));
        assert_eq!(axis_delta(-32768, (-32768, 32767), 0), (-32768, Some(-32768)));
        // Unsigned axis range (0, 65535): centre is 32767.
        assert_eq!(axis_delta(32767, (0, 65535), 0), (0, None));
        assert_eq!(axis_delta(65535, (0, 65535), 0), (32768, Some(32768)));

        // Hat 1 (second POV hat): up (0 deg) emits control 900 + 1 = 901 without corrupting hat 0.
        let info = PadInfo {
            product_name: b"DualSense Wireless Controller".to_vec(),
            product_guid: pidvid(0x054c, 0x0ce6),
            x_range: Some((-32768, 32767)),
            y_range: Some((-32768, 32767)),
        };
        let mut bank = PadBank::new(&[info.clone()], 0);
        let mut os = MockOs {
            pad: Some(PadState { pov: [0xffff_ffff, 0, 0xffff_ffff, 0xffff_ffff], ..PadState::default() }),
            ..MockOs::default()
        };
        let recs = bank.poll(0, ControllerFlags::default(), &mut os);
        assert!(recs.iter().any(|r| r.control == 901 && r.value == 1), "hat 1 up missing: {recs:?}");
        assert!(!recs.iter().any(|r| r.control == 900), "hat 1 corrupted hat 0: {recs:?}");
        assert!(recs.iter().all(|r| r.sequence > 0), "pad records should have monotonic sequences: {recs:?}");

        // Simultaneous keyboard + pad events in one get_events call must deliver BOTH.
        let mut os = MockOs::default();
        let mut inp = ExoInput::new(&[info], &mut os);
        inp.set_active(1, &mut os);
        assert!(inp.describe(200, kind::BUTTON, 0, 68, 0x86)); // R (DIK 0x13)
        assert!(inp.add_event(200, 0));
        assert!(inp.describe(201, kind::BUTTON, 2, 118, 0x86)); // pad button 0x32
        assert!(inp.add_event(201, 0));
        os.keys.push(RawRecord { control: CONTROL_CODES[68], value: 0x80, time: 10, sequence: 5, extra: 0 });
        let mut ps = PadState { pov: [0xffff_ffff; 4], ..PadState::default() };
        ps.buttons[2] = 0x80; // control 0x32
        os.pad = Some(ps);
        let out = inp.get_events(0, &mut os);
        assert!(out.iter().any(|e| e.event == 200 && e.value == 0x80), "keyboard missing: {out:?}");
        assert!(out.iter().any(|e| e.event == 201 && e.value == 1), "pad dropped during simultaneous keyboard input: {out:?}");
    }

    #[test]
    fn unbound_keyboard_control_zero_does_not_alias_dik_minus() {
        let mut os = MockOs::default();
        let mut inp = ExoInput::new(&[], &mut os);
        inp.set_active(1, &mut os);
        // Unbound keyboard action stored with control = 0 (whose CONTROL_CODES[0] == 0x0c == DIK_MINUS).
        assert!(inp.describe(210, kind::BUTTON, 0, 0, 0x86));
        assert!(inp.add_event(210, 0));
        os.keys.push(RawRecord { control: 0x0c, value: 0x80, time: 1, sequence: 1, extra: 0 });
        let out = inp.get_events(0, &mut os);
        assert!(out.is_empty(), "unbound Action=0 must not fire on DIK_MINUS: {out:?}");
    }

    #[test]
    fn lifecycle_clear_all_cursor_text_entry_repeats_middle_mouse_and_ps5() {
        // DualSense, DualSense Edge, DS4 v2 detected as PlayStation; Xbox remains non-PS.
        assert_eq!(detect(b"Wireless Controller", &DS4_GUID), ControllerFlags { ds4: true, ps: true });
        assert_eq!(detect(b"Wireless Controller", &pidvid(0x054c, 0x0ce6)), ControllerFlags { ds4: false, ps: true });
        assert_eq!(detect(b"Wireless Controller", &pidvid(0x054c, 0x0df2)), ControllerFlags { ds4: false, ps: true });
        assert_eq!(detect(b"Wireless Controller", &pidvid(0x054c, 0x09cc)), ControllerFlags { ds4: false, ps: true });
        assert_eq!(detect(b"DualSense Edge", &[0; 16]), ControllerFlags { ds4: false, ps: true });
        assert_eq!(detect(b"Xbox Wireless Controller", &pidvid(0x045e, 0x0b13)), ControllerFlags::default());

        // end_text_entry clears text_entry even when wrapper is None.
        let mut os = MockOs::default();
        let mut no_dev = ExoInput::without_devices();
        no_dev.begin_text_entry(&mut os);
        assert!(no_dev.in_text_entry());
        no_dev.end_text_entry(&mut os);
        assert!(!no_dev.in_text_entry());

        // update_cursor terminates cleanly even when InputOs::show_cursor returns a constant.
        let mut const_os = MockOs { constant_show: Some(0), focused: true, ..MockOs::default() };
        no_dev.hide_mouse();
        no_dev.update_cursor(0.016, &mut const_os);
        assert!(const_os.show_calls <= 64);

        // set_mouse_cursor does not redundantly reload on odd id with flag == true.
        let mut os = MockOs::default();
        let mut inp = ExoInput::new(&[], &mut os);
        inp.set_mouse_cursor(1, 0, true, &mut os);
        inp.set_mouse_cursor(1, 0, true, &mut os);
        assert_eq!(os.cursor_loads, vec![2]);

        // Repeat loop does not starve subsequent repeatable events when an earlier event changes value.
        inp.set_active(1, &mut os);
        assert!(inp.describe(30, kind::BUTTON, 0, 51, 0x86));
        assert!(inp.describe(31, kind::BUTTON, 0, 54, 0x86));
        assert!(inp.add_event(30, 0));
        assert!(inp.add_event(31, 0));
        assert!(inp.set_repeatable(30, 100, 50));
        assert!(inp.set_repeatable(31, 100, 50));
        // Both start held.
        inp.descs[30].as_mut().unwrap().value = 0x80;
        inp.descs[31].as_mut().unwrap().value = 0x80;
        os.now = 10;
        inp.get_events(0, &mut os);
        // Event 31 (inserted at index 0 of repeats) changes value; event 30 (at index 1) must still repeat!
        inp.descs[31].as_mut().unwrap().value = 0x40;
        os.now = 200;
        let out = inp.get_events(0, &mut os);
        assert!(out.iter().any(|e| e.event == 30), "earlier changed repeat starved sibling event 30: {out:?}");

        // Middle-mouse decodes negative multi-monitor coordinates signed.
        let lparam = ((-12i16 as u16) as u32) | (((-34i16 as u16) as u32) << 16);
        assert!(inp.window_message(WM_MBUTTONDOWN, 0, lparam));
        let msgs: Vec<_> = inp.mouse_queue.iter().copied().collect();
        assert!(msgs.iter().any(|m| m.control == crate::bindings::MOUSE_X && m.value == -12));
        assert!(msgs.iter().any(|m| m.control == crate::bindings::MOUSE_Y && m.value == -34));

        // clear_all wipes class.any, blocked, repeats, mouse_queue, and queue.
        assert!(inp.describe(40, kind::BUTTON, ANY_DEVICE, 51, 0x86));
        assert!(inp.add_event(40, 0));
        inp.block_event(30, 500);
        inp.clear_all();
        assert!(inp.classes[0].any.is_empty());
        assert!(inp.blocked.is_empty());
        assert!(inp.repeats.is_empty());
        assert!(inp.mouse_queue.is_empty());
        assert!(inp.queue.is_empty());
        assert_eq!(inp.events_out, 0);
    }
}
