/// CSWGuiListBox's item count, visible rows and top row.
pub const LIST_COUNT: usize = 0x2b0;
pub const LIST_VISIBLE: usize = 0x2d4;
pub const LIST_TOP: usize = 0x2d8;

pub fn clamp_top(count: i32, visible: i16, row: i16) -> i16 {
    let difference = count.wrapping_sub(i32::from(visible));
    let last_page = if difference < 0 { 0 } else { difference };
    let row = i32::from(row);
    (if row < last_page { row } else { last_page }) as i16
}

/// The inventory screen's offsets writes: its flags word, and the in-game GUI's tab byte.
pub const FLAGS: usize = 0x24d0;
pub const TAB: usize = 0xfc1;
/// The flags' bits: keep the scroll and the selection at the next build (a use set it), the entry selected
/// can be used (BTN_USEITEM lit), build the list again at the next update.
pub const KEEP: u32 = 1;
pub const USABLE: u32 = 2;
pub const REBUILD: u32 = 4;

/// The colours' globals: the normal green and the highlight.
pub const NORMAL: u32 = 0x00a7_fe24;
pub const HIGHLIGHT: u32 = 0x00a7_fdac;

pub const FILTER_TEXT: [u32; 7] = [0x1978, 0x1b48, 0x1d18, 0x1ee8, 0x20b8, 0x2458, 0x2288];
/// The tags of those buttons, in the same order.
pub const FILTER_TAGS: [&str; 7] = ["BTN_ALL", "BTN_DATAPADS", "BTN_WEAPONS", "BTN_ARMOR", "BTN_USEABLE", "BTN_QUESTS", "BTN_MISC"];

/// The jump table at : which of `FILTER_TEXT` the tab highlights (tabs 1 to 5: none).
pub fn highlighted(tab: i32) -> Option<usize> {
    match tab {
        0 => Some(0),
        6..=11 => Some(tab as usize - 5),
        _ => None,
    }
}

/// What does outside the screen's flags.
pub trait FilterHost {
    /// CClientExoApp::GetInGameGui and the tab stored at its.
    fn set_tab(&mut self, tab: u8);
    /// CSWGuiTextParams::SetDefaultColor(colour) on the text params at `offset` in the screen.
    fn set_default_color(&mut self, offset: u32, colour: u32);
}

/// : the screen's flags after it (unchanged for a tab outside 0..11).
pub fn set_filter(host: &mut impl FilterHost, flags: u32, tab: i32) -> u32 {
    if !(0..0xc).contains(&tab) {
        return flags;
    }
    host.set_tab(tab as u8);
    for offset in FILTER_TEXT {
        host.set_default_color(offset, NORMAL);
    }
    if let Some(i) = highlighted(tab) {
        host.set_default_color(FILTER_TEXT[i], HIGHLIGHT);
    }
    flags | REBUILD
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Rec {
        tab: Option<u8>,
        calls: Vec<(u32, u32)>,
    }

    impl FilterHost for Rec {
        fn set_tab(&mut self, tab: u8) {
            self.tab = Some(tab);
        }
        fn set_default_color(&mut self, offset: u32, colour: u32) {
            self.calls.push((offset, colour));
        }
    }

    #[test]
    fn the_top_row_is_clamped_to_the_last_page() {
        assert_eq!(clamp_top(5, 8, 3), 0);
        assert_eq!(clamp_top(20, 8, 3), 3);
        assert_eq!(clamp_top(20, 8, 15), 12);
        assert_eq!(clamp_top(20, 8, -4), -4);
        assert_eq!(clamp_top(i32::MAX, -1, 7), 0);
        assert_eq!(clamp_top(0x1_0005, 0, 0x7fff), 0x7fff);
    }

    #[test]
    fn the_filter_tab_colours_its_button_and_asks_for_a_rebuild() {
        let mut r = Rec::default();
        assert_eq!(set_filter(&mut r, 0x10, 7), 0x14);
        assert_eq!(r.tab, Some(7));
        assert_eq!(r.calls.len(), 8);
        assert_eq!(r.calls[..7].iter().map(|c| c.0).collect::<Vec<_>>(), FILTER_TEXT);
        assert!(r.calls[..7].iter().all(|c| c.1 == NORMAL));
        assert_eq!(r.calls[7], (0x1d18, HIGHLIGHT));
        let mut r = Rec::default();
        assert_eq!(set_filter(&mut r, 0, 3), REBUILD);
        assert_eq!(r.calls.len(), 7);
        for tab in [-1, 12, 200] {
            let mut r = Rec::default();
            assert_eq!(set_filter(&mut r, 1, tab), 1);
            assert!(r.tab.is_none() && r.calls.is_empty());
        }
        assert_eq!(highlighted(10), Some(5));
        assert_eq!(FILTER_TEXT[5], 0x2458);
        assert_eq!(highlighted(11).map(|i| FILTER_TAGS[i]), Some("BTN_MISC"));
    }
}
