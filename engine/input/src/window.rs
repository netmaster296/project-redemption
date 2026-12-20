//! WM_MOUSEMOVE only remembers the position (`pending_x`, `pending_y`: GetEvents queues it as the x and
//! y events once per frame). A button, wheel or double click message queues the position first (as the
//! x and y controls 3 and 4) and then the button (control 0 left, 1 right, 2 middle: value 1 down, 0 up
//! -1 double click) or the wheel (control 5, the wheel delta from the high word of wParam). A message
//! that follows the game's own cursor warp (`warp`, set by SetMousePos) is swallowed once: the warp
//! raises a WM_MOUSEMOVE the game made itself, and the first button message after it only clears the flag
//! (its button is still queued, its position is not). Positions are the low and high words of lParam
//! signed for everything but the middle button, whose messages read them unsigned.

use crate::bindings::{MOUSE_LEFT, MOUSE_MIDDLE, MOUSE_RIGHT, MOUSE_WHEEL, MOUSE_X, MOUSE_Y};
use crate::core::ExoInput;

pub const WM_MOUSEMOVE: u32 = 0x200;
pub const WM_LBUTTONDOWN: u32 = 0x201;
pub const WM_LBUTTONUP: u32 = 0x202;
pub const WM_LBUTTONDBLCLK: u32 = 0x203;
pub const WM_RBUTTONDOWN: u32 = 0x204;
pub const WM_RBUTTONUP: u32 = 0x205;
pub const WM_RBUTTONDBLCLK: u32 = 0x206;
pub const WM_MBUTTONDOWN: u32 = 0x207;
pub const WM_MBUTTONUP: u32 = 0x208;
pub const WM_MOUSEWHEEL: u32 = 0x20a;

/// The mouse device number.
const MOUSE_DEVICE: u32 = 1;

impl ExoInput {
    /// : true when the message was a mouse message the layer takes.
    pub fn window_message(&mut self, message: u32, wparam: u32, lparam: u32) -> bool {
        let (control, value, unsigned_position) = match message {
            WM_MOUSEMOVE => {
                if self.warp {
                    self.warp = false;
                    return true;
                }
                self.pending_x = i32::from(lparam as u16 as i16);
                self.pending_y = i32::from((lparam >> 16) as u16 as i16);
                return true;
            }
            WM_LBUTTONDOWN => (MOUSE_LEFT, 1, false),
            WM_LBUTTONUP => (MOUSE_LEFT, 0, false),
            WM_LBUTTONDBLCLK => (MOUSE_LEFT, -1, false),
            WM_RBUTTONDOWN => (MOUSE_RIGHT, 1, false),
            WM_RBUTTONUP => (MOUSE_RIGHT, 0, false),
            WM_RBUTTONDBLCLK => (MOUSE_RIGHT, -1, false),
            WM_MBUTTONDOWN => (MOUSE_MIDDLE, 1, true),
            WM_MBUTTONUP => (MOUSE_MIDDLE, 0, true),
            WM_MOUSEWHEEL => (MOUSE_WHEEL, i32::from((wparam >> 16) as u16 as i16), false),
            _ => return false,
        };
        if !self.warp {
            let (x, y) = if unsigned_position {
                ((lparam & 0xffff) as i32, (lparam >> 16) as i32)
            } else {
                (i32::from(lparam as u16 as i16), i32::from((lparam >> 16) as u16 as i16))
            };
            self.push_mouse_message(MOUSE_DEVICE, MOUSE_X, x);
            self.push_mouse_message(MOUSE_DEVICE, MOUSE_Y, y);
            self.pending_x = -1;
            self.pending_y = -1;
        } else {
            self.warp = false;
        }
        self.push_mouse_message(MOUSE_DEVICE, control, value);
        true
    }
}
