//! Windows' double click for the GUI's left button. The game's window class ("KotOR2", style 0xb: CS_DBLCLKS) makes
//! Windows send a second press as WM_LBUTTONDBLCLK when it comes within the double-click time of the first and inside
//! the double-click rectangle centred on it (GetDoubleClickTime, SM_CXDOUBLECLK and SM_CYDOUBLECLK); CExoInput queues
//! that as the left button's value -1 and hands the GUI manager's 1. winit reports plain
//! presses, so the GUI keeps its last press (gui_mouse.rs `mouse_button`) and asks the same of this rule: Windows'
//! defaults in a headless run, the system's settings in a window. The press after a double click starts a new pair
//! as Windows does. Which edge pixels of the rectangle count is Windows' own rule and is not known here: this takes
//! half the rectangle's size on each side, both ends inclusive.

/// What makes a double click: the time in ms and the rectangle's width and height in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rule {
    pub time_ms: u32,
    pub width: i32,
    pub height: i32,
}

/// Windows' defaults: 500 ms and a 4 x 4 pixel rectangle.
pub const DEFAULT: Rule = Rule { time_ms: 500, width: 4, height: 4 };

/// A second press `elapsed_ms` after the first and (dx, dy) from it.
pub fn is_double(elapsed_ms: u128, dx: i32, dy: i32, rule: Rule) -> bool {
    elapsed_ms <= rule.time_ms as u128 && dx.abs() <= rule.width / 2 && dy.abs() <= rule.height / 2
}

/// The system's settings (GetDoubleClickTime, GetSystemMetrics SM_CXDOUBLECLK 36 and SM_CYDOUBLECLK 37); Windows'
/// defaults elsewhere.
pub fn system_rule() -> Rule {
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn GetDoubleClickTime() -> u32;
            fn GetSystemMetrics(index: i32) -> i32;
        }
        // SAFETY: plain queries of the system's settings, no pointers.
        unsafe { Rule { time_ms: GetDoubleClickTime(), width: GetSystemMetrics(36), height: GetSystemMetrics(37) } }
    }
    #[cfg(not(windows))]
    {
        DEFAULT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// In time and in place is a double click; late or moved too far is not.
    #[test]
    fn a_second_press_in_time_and_place_is_a_double_click() {
        assert!(is_double(0, 0, 0, DEFAULT) && is_double(500, 2, -2, DEFAULT));
        assert!(!is_double(501, 0, 0, DEFAULT), "too late");
        assert!(!is_double(100, 3, 0, DEFAULT) && !is_double(100, 0, -3, DEFAULT), "3 away of the 2 allowed");
        let system = system_rule();
        assert!(system.time_ms > 0 && system.width > 0 && system.height > 0, "{system:?}");
    }
}
