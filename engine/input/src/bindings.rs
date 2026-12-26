//! The logical-control table CExoInputInternal's constructor fills: internal field, 134
//! dwords (0x86; IsControlUsed refuses a control of 0x86 or more), indexed by the controls the
//! event descriptions name (keymap.2da's `language0` values and the fixed events SetEventDescriptions
//! describes), holding the device's own code for it. GetEvents compares a device record's
//! control with `table[description.control]`.
//!
//! - 0.. 2 the mouse buttons (DIMOUSESTATE2 offsets 0xc.. 0xe), 3 and 4 the mouse's x and y
//! (offsets 0 and 4), 5 the wheel (offset 8)
//! - 6.. 0x6d the keyboard: DirectInput key codes (DIK_*), 6 Enter (0x1c), 7 left arrow (0xcb)..
//! - 0x6e.. 0x7e the pad: 0x6e and 0x6f the left stick's axes (DIJOYSTATE2 offsets 0 and 4), the
//! others the other axes, the POV hat (0x20) and the buttons
//! - the last four: the hat read as four buttons (0x384 up, 0x38c right, 0x388 down, 0x390 left plus
//! the hat number, see [`crate::devices`]).
//!
//! Read from the game's constructor with its stores applied in program order: the constructor stores
//! the pad buttons 0x30 and 0x31 to indices 0x74 and 0x75 first and 0xc and 0x10 to the same two
//! slots later, so the later stores stand (`bindings_match_the_constructor` pins the two). Indices
//! 0x83.. 0x85 are never stored: the game's block is uninitialised there, 0 here.

/// The number of entries (IsControlUsed's bound).
pub const CONTROLS: usize = 0x86;

/// `table[index]` for the logical control `index` (0 for the three the constructor never stores).
pub const CONTROL_CODES: [u32; CONTROLS] = [
    0xc, 0xd, 0xe, 0x0, 0x4, 0x8, 0x1c, 0xcb,
    0xcd, 0xc8, 0xd0, 0x4f, 0x50, 0x51, 0x4b, 0x4c,
    0x4d, 0x47, 0x48, 0x49, 0x52, 0x53, 0x4a, 0x4e,
    0x2a, 0x36, 0x38, 0xb8, 0x1d, 0x9d, 0xf, 0x1,
    0xc7, 0xcf, 0xc9, 0xd1, 0xd2, 0xd3, 0xb7, 0x3b,
    0x3c, 0x3d, 0x3e, 0x3f, 0x40, 0x41, 0x42, 0x43,
    0x44, 0x57, 0x58, 0x1e, 0x30, 0x2e, 0x20, 0x12,
    0x21, 0x22, 0x23, 0x17, 0x24, 0x25, 0x26, 0x32,
    0x31, 0x18, 0x19, 0x10, 0x13, 0x1f, 0x14, 0x16,
    0x2f, 0x11, 0x2d, 0x15, 0x2c, 0x2, 0x3, 0x4,
    0x5, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0x39,
    0x9c, 0x3a, 0xc5, 0x64, 0x65, 0x66, 0xc, 0xd,
    0xe, 0x1a, 0x1b, 0x27, 0x28, 0x29, 0x2b, 0x33,
    0x34, 0x35, 0x37, 0xb3, 0xb5, 0x56, 0x0, 0x4,
    0x20, 0x18, 0x1c, 0x20, 0xc, 0x10, 0x32, 0x33,
    0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x384,
    0x38c, 0x388, 0x390, 0x0, 0x0, 0x0,
];

/// The mouse's logical controls (the window messages' own: pushes them, GetEvents
/// matches them without the table).
pub const MOUSE_LEFT: u32 = 0;
pub const MOUSE_RIGHT: u32 = 1;
pub const MOUSE_MIDDLE: u32 = 2;
pub const MOUSE_X: u32 = 3;
pub const MOUSE_Y: u32 = 4;
pub const MOUSE_WHEEL: u32 = 5;
/// The first and last keyboard control ScaledValue divides by 128 (the key record's 0x80).
pub const KEY_FIRST: u32 = 6;
pub const KEY_LAST: u32 = 0x6d;
/// The left stick's logical controls.
pub const PAD_AXIS_X: u32 = 0x6e;
pub const PAD_AXIS_Y: u32 = 0x6f;
/// ScaledValue's last branch (0x71 ..= 0x73) is taken for every control left over.
pub const PAD_SCALED_FIRST: u32 = 0x71;
pub const PAD_SCALED_LAST: u32 = 0x73;

/// The device code of the logical control (None past the table, as IsControlUsed refuses).
pub fn code(control: u32) -> Option<u32> {
    CONTROL_CODES.get(control as usize).copied()
}
