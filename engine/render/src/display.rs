//! The display modes the Resolution screen lists (CSWGuiOptionsResolution's constructor
//! ): EnumDisplaySettingsA's modes for the desktop, filtered the way the constructor
//! filters them.
//!
//! `modes` asks Windows (as the engine does, `EnumDisplaySettingsA(NULL, i, &devmode)` for
//! i = 0, 1,... until it fails) and `desktop` is (the desktop window's
//! rectangle); `listed` is the constructor's loop over them and is pure, so tests give it a
//! list of modes. Off Windows there are no modes and the screen is empty.

/// One EnumDisplaySettingsA mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mode {
    pub width: u32,
    pub height: u32,
    pub bits: u32,
    /// dmDisplayFrequency: 0 and 1 mean "the hardware default".
    pub frequency: u32,
}

/// One button of the Resolution list: the mode's index, its text and
/// whether it is the current mode (the one the list selects).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub index: u32,
    pub text: String,
    pub current: bool,
}

/// : the mode fits the desktop.
fn fits(width: u32, height: u32, desktop: (u32, u32)) -> bool {
    desktop.0 >= width && desktop.1 >= height
}

/// : at least 1024 x 720.
fn big_enough(width: u32, height: u32) -> bool {
    width >= 0x400 && height >= 0x2d0
}

/// The constructor's loop over EnumDisplaySettings' modes in order:
/// 32 bit modes that fit the desktop and are at least 1024 x 720 (or are the desktop's own size)
/// a mode with a refresh rate (not 0 or 1) needs 60 Hz or more under 2000 pixels wide and 30 Hz or
/// more from 2000 on, and reads "W x H @ F Hz"; a mode without one reads "W x H"; a text the list
/// already has is dropped. `current` is (width, height, refresh) of / a8 / ac.
pub fn listed(modes: &[Mode], desktop: (u32, u32), current: (u32, u32, u32)) -> Vec<Listed> {
    let mut out: Vec<Listed> = Vec::new();
    for (index, m) in modes.iter().enumerate() {
        let wanted = m.bits == 32 && fits(m.width, m.height, desktop) && (big_enough(m.width, m.height) || (m.width, m.height) == desktop);
        if !wanted {
            continue;
        }
        let with_rate = m.frequency != 0 && m.frequency != 1;
        if with_rate && !((m.frequency > 0x3b && m.width < 2000) || (m.width > 1999 && m.frequency > 0x1d)) {
            continue;
        }
        let text = if with_rate { format!("{} x {} @ {} Hz", m.width, m.height, m.frequency) } else { format!("{} x {}", m.width, m.height) };
        if out.iter().any(|l| l.text == text) {
            continue;
        }
        let is_current = if with_rate { m.frequency == current.2 && m.width == current.0 && m.height == current.1 } else { m.width == current.0 && m.height == current.1 };
        out.push(Listed { index: index as u32, text, current: is_current });
    }
    out
}

#[cfg(windows)]
mod win {
    use super::Mode;

    /// DEVMODEA, 0x9c bytes; only the fields the engine reads are named.
    #[repr(C)]
    struct DevMode {
        name: [u8; 32],
        spec_version: u16,
        driver_version: u16,
        size: u16,
        driver_extra: u16,
        fields: u32,
        position: [i32; 4],
        color: u16,
        duplex: u16,
        y_resolution: u16,
        tt_option: u16,
        collate: u16,
        form_name: [u8; 32],
        log_pixels: u16,
        bits_per_pel: u32,
        pels_width: u32,
        pels_height: u32,
        display_flags: u32,
        display_frequency: u32,
        rest: [u32; 8],
    }

    #[repr(C)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn EnumDisplaySettingsA(device: *const u8, mode: u32, dev_mode: *mut DevMode) -> i32;
        fn GetDesktopWindow() -> isize;
        fn GetWindowRect(window: isize, rect: *mut Rect) -> i32;
    }

    pub fn modes() -> Vec<Mode> {
        let mut out = Vec::new();
        for i in 0..4096 {
            // SAFETY: DevMode is plain old data of DEVMODEA's size, dmSize says so.
            let mut d: DevMode = unsafe { std::mem::zeroed() };
            d.size = std::mem::size_of::<DevMode>() as u16;
            // SAFETY: a valid pointer to a zeroed DEVMODEA with its size set, a null device name.
            if unsafe { EnumDisplaySettingsA(std::ptr::null(), i, &mut d) } == 0 {
                break;
            }
            out.push(Mode { width: d.pels_width, height: d.pels_height, bits: d.bits_per_pel, frequency: d.display_frequency });
        }
        out
    }

    pub fn desktop() -> Option<(u32, u32)> {
        let mut r = Rect { left: 0, top: 0, right: 0, bottom: 0 };
        // SAFETY: GetWindowRect fills the rectangle for the desktop window handle.
        let ok = unsafe { GetWindowRect(GetDesktopWindow(), &mut r) };
        (ok != 0).then_some((r.right.max(0) as u32, r.bottom.max(0) as u32))
    }

    #[cfg(test)]
    pub fn devmode_size() -> usize {
        std::mem::size_of::<DevMode>()
    }
}

/// EnumDisplaySettingsA(NULL, 0..) until it fails.
pub fn modes() -> Vec<Mode> {
    #[cfg(windows)]
    {
        win::modes()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

/// : the desktop window's width and height.
pub fn desktop() -> Option<(u32, u32)> {
    #[cfg(windows)]
    {
        win::desktop()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(width: u32, height: u32, bits: u32, frequency: u32) -> Mode {
        Mode { width, height, bits, frequency }
    }

    /// The constructor's filter, case by case from branches.
    #[test]
    fn the_resolution_list_is_filtered_as_the_constructor_does() {
        let desktop = (2560, 1440);
        let modes = [
            m(800, 600, 32, 60),   // under 1024 x 720 and not the desktop: out
            m(1024, 768, 16, 60),  // not 32 bit: out
            m(1280, 720, 32, 59),  // under 60 Hz: out
            m(1280, 720, 32, 60),  // in
            m(1280, 720, 32, 120), // in, a different text
            m(1280, 720, 32, 60),  // the same text again: dropped
            m(1920, 1080, 32, 0),  // no rate: "W x H"
            m(1920, 1080, 32, 1),  // the same text as above: dropped
            m(2560, 1440, 32, 30), // 2000 or wider: 30 Hz is enough
            m(2560, 1440, 32, 29), // 29 is not
            m(3840, 2160, 32, 60), // bigger than the desktop: out
            m(640, 480, 32, 0),    // small, no rate: out
        ];
        let l = listed(&modes, desktop, (1280, 720, 120));
        let texts: Vec<_> = l.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(texts, ["1280 x 720 @ 60 Hz", "1280 x 720 @ 120 Hz", "1920 x 1080", "2560 x 1440 @ 30 Hz"]);
        assert_eq!(l.iter().map(|l| l.index).collect::<Vec<_>>(), [3, 4, 6, 8]);
        // The current mode (with a rate) must match the rate too.
        assert_eq!(l.iter().map(|l| l.current).collect::<Vec<_>>(), [false, true, false, false]);
    }

    #[test]
    fn the_desktops_own_size_is_listed_even_when_small() {
        let l = listed(&[m(800, 600, 32, 60), m(800, 600, 32, 0)], (800, 600), (800, 600, 0));
        // 800 x 600 @ 60 Hz is the desktop's own size, so it passes the size test, and 60 Hz the rate test.
        assert_eq!(l.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["800 x 600 @ 60 Hz", "800 x 600"]);
        // A mode without a rate is current when the size matches; one with a rate needs its rate.
        assert_eq!(l.iter().map(|l| l.current).collect::<Vec<_>>(), [false, true]);
    }


    #[cfg(windows)]
    #[test]
    fn devmode_is_the_windows_struct() {
        assert_eq!(win::devmode_size(), 0x9c);
    }
}
