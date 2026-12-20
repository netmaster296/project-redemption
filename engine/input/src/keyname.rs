use crate::bindings::CONTROL_CODES;
use crate::core::ExoInput;
use crate::devices::{InputOs, read_keyboard};

/// : the name of the key with the DirectInput code `dik`. The device is asked for the object's
/// name first; then Escape (code 1), Space (0x39) and Caps Lock (0x3a) take the game's own labels (strings
/// 8, 7 and 9 of ) when it has them; otherwise the device's name, or "N/A" when it had none.
pub fn key_name(dik: u32, os: &mut dyn InputOs) -> Vec<u8> {
    let object = os.key_object_name(dik);
    key_name_from(dik, object, |id| os.key_label(id))
}

/// after its GetProperty: `object` is what the device answered (None: it failed), `label` asks the game's
/// label for Escape, Space and Caps Lock only, after the device was asked.
pub fn key_name_from(dik: u32, object: Option<Vec<u8>>, label: impl FnOnce(u32) -> Option<Vec<u8>>) -> Vec<u8> {
    let label = match dik {
        1 => label(8),
        0x39 => label(7),
        0x3a => label(9),
        _ => None,
    };
    match label {
        Some(label) => label,
        None => object.unwrap_or_else(|| b"N/A".to_vec()),
    }
}

impl ExoInput {
    /// : the name of the key control `control` is bound to.
    pub fn key_name_of_control(&self, control: u32, os: &mut dyn InputOs) -> Vec<u8> {
        key_name(CONTROL_CODES.get(control as usize).copied().unwrap_or(0), os)
    }

    /// : the control of the keyboard group (6.. 0x6d) pressed since the last read, 0 when none
    /// it reads the keyboard's buffered data itself, which is only left alone while `text_flag` is set (the
    /// options screen sets it), so without the flag, or without the wrapper, the answer is 0.
    /// A key whose record has the press bit (bit 7 of the data's low byte) counts; the last in the buffer
    /// wins, and a key bound to several controls gives the first of them.
    pub fn pressed_control(&self, os: &mut dyn InputOs) -> u32 {
        let Some(wrapper) = self.wrapper.as_ref() else { return 0 };
        if !self.text_flag {
            return 0;
        }
        let mut result = 0;
        for rec in read_keyboard(wrapper, os) {
            if (rec.value as u32 & 0xff) >> 7 != 0
                && let Some(control) = (6..0x6e).find(|&control| rec.control == CONTROL_CODES[control])
            {
                result = control as u32;
            }
        }
        result
    }
}
