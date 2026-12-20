//! The party buttons' tooltips and the tooltip panel's placement:
//! each one of the game's functions over the fields it reads, the text assembled exactly as the
//! `Format` call lays it out.
//!
//! - CSWGuiCharButton::DisplayToolTip and ::Draw: when the text is made and
//! handed to the manager
//! - CSWGuiToolTipPanel::PositionToolTip: where the panel sits.

/// The talk table strings the text names its lines with (GetSimpleString).
pub const STR_XP_NEEDED: u32 = 0x1ad29;
pub const STR_LEVEL: u32 = 0x7d9a;
pub const STR_FORCE: u32 = 0x424;
pub const STR_VITALITY: u32 = 0x425;

/// The slot object's numbers and names the text reads (the slot object is the of the
/// button).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CharTip {
    /// +0 and +4: the current and maximum vitality.
    pub vitality: (i32, i32),
    /// +8 and : the current and maximum Force.
    pub force: (i32, i32),
    pub level: i32,
    pub xp_needed: i32,
    pub first: String,
    pub last: String,
}

/// The four labels, as the talk table gives them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Labels {
    pub xp_needed: String,
    pub level: String,
    pub force: String,
    pub vitality: String,
}

/// UpdateToolTipText's string: "%s %s\n%s: %d/%d\n%s: %d/%d\n%s: %d\n%s: %d" (first name, last
/// name, Vitality, Force, Level, XP Needed to Level) when the maximum Force is not 0, else
/// "%s %s\n%s: %d/%d\n%s: %d\n%s: %d" without the Force line. Nothing when the button has no slot
/// object.
pub fn char_tooltip_text(tip: Option<&CharTip>, labels: &Labels) -> Option<String> {
    let t = tip?;
    let mut s = format!("{} {}\n{}: {}/{}", t.first, t.last, labels.vitality, t.vitality.0, t.vitality.1);
    if t.force.1 != 0 {
        s += &format!("\n{}: {}/{}", labels.force, t.force.0, t.force.1);
    }
    s += &format!("\n{}: {}\n{}: {}", labels.level, t.level, labels.xp_needed, t.xp_needed);
    Some(s)
}

/// The control's flag bits CSWGuiCharButton reads : bit 1 (tooltips on for it), bit 6 (its
/// tooltip is up).
pub const TIP_ENABLED: u32 = 1 << 1;
pub const TIP_UP: u32 = 1 << 6;

/// CSWGuiCharButton::DisplayToolTip: with bit 1 set, makes the text, hands it to the manager and
/// sets bit 6; the result is whether bit 1 was set. Returns (result, the text shown).
pub fn display_tool_tip(flags: &mut u32, tip: Option<&CharTip>, labels: &Labels) -> (bool, Option<String>) {
    if *flags & TIP_ENABLED == 0 {
        return (false, None);
    }
    let text = char_tooltip_text(tip, labels);
    *flags |= TIP_UP;
    (true, text)
}

pub fn redraw_tool_tip(flags: u32, tip: Option<&CharTip>, changed: &mut bool, labels: &Labels) -> Option<String> {
    if flags & TIP_UP == 0 || tip.is_none() || !*changed {
        return None;
    }
    let text = char_tooltip_text(tip, labels);
    *changed = false;
    text
}

/// PositionToolTip's offset of the panel from the mouse, and the margin of the text's ideal size.
pub const MOUSE_OFFSET: i32 = 15;
pub const TEXT_MARGIN: i32 = 8;
pub const SCREEN_MARGIN: i32 = 2;

pub fn position_tool_tip(text: Option<(i32, i32)>, mouse: (i32, i32), screen: (i32, i32)) -> Option<(i32, i32, i32, i32)> {
    let (iw, ih) = text?;
    let (w, h) = (iw + TEXT_MARGIN, ih + TEXT_MARGIN);
    let (mut x, mut y) = (mouse.0 + MOUSE_OFFSET, mouse.1 + MOUSE_OFFSET);
    if x + w >= screen.0 {
        x = screen.0 - w - SCREEN_MARGIN;
    }
    if y + h >= screen.1 {
        y = screen.1 - h - SCREEN_MARGIN;
    }
    Some((x, y, w, h))
}

pub fn ideal_size(prop_width: i32, scale: f32, font_height: i32, height_at: &mut dyn FnMut(i32) -> i32) -> (i32, i32) {
    let full = || tsl_gui::fpu::ftol(prop_width as f64 * scale as f64);
    let mut height = height_at(full());
    let mut width = full();
    let mut at = height_at(width);
    while height == at {
        width -= 10;
        if width < 1 {
            width = full();
            break;
        }
        at = height_at(width);
    }
    if font_height < 16 {
        height += 1;
    }
    (width + 10, height)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels() -> Labels {
        Labels { xp_needed: "XP Needed to Level".into(), level: "Level".into(), force: "Force".into(), vitality: "Vitality".into() }
    }

    fn tip(force: (i32, i32)) -> CharTip {
        CharTip { vitality: (45, 52), force, level: 7, xp_needed: 1250, first: "Atton".into(), last: "Rand".into() }
    }

    #[test]
    fn the_text_is_the_formats_lines() {
        // The talk table's 0x1ad29, 0x7d9a, 0x424 and 0x425 (dialog.tlk) are the labels.
        let with_force = char_tooltip_text(Some(&tip((20, 30))), &labels()).unwrap();
        assert_eq!(with_force, "Atton Rand\nVitality: 45/52\nForce: 20/30\nLevel: 7\nXP Needed to Level: 1250");
        // A member with no Force takes the shorter format.
        let without = char_tooltip_text(Some(&tip((0, 0))), &labels()).unwrap();
        assert_eq!(without, "Atton Rand\nVitality: 45/52\nLevel: 7\nXP Needed to Level: 1250");
        // The first name is followed by a space even when the last name is empty.
        let mut t = tip((0, 0));
        t.last.clear();
        assert!(char_tooltip_text(Some(&t), &labels()).unwrap().starts_with("Atton \nVitality"));
        assert_eq!(char_tooltip_text(None, &labels()), None);
    }

    #[test]
    fn the_tooltip_goes_up_once_and_follows_changes() {
        let t = tip((20, 30));
        let mut flags = 0;
        assert_eq!(display_tool_tip(&mut flags, Some(&t), &labels()), (false, None));
        assert_eq!(flags, 0);
        flags = TIP_ENABLED;
        let (shown, text) = display_tool_tip(&mut flags, Some(&t), &labels());
        assert!(shown && text.is_some());
        assert_eq!(flags, TIP_ENABLED | TIP_UP);
        // Draw changes the text only when the slot's numbers changed, and clears the flag.
        let mut changed = false;
        assert_eq!(redraw_tool_tip(flags, Some(&t), &mut changed, &labels()), None);
        changed = true;
        assert!(redraw_tool_tip(flags, Some(&t), &mut changed, &labels()).is_some());
        assert!(!changed);
        // Without the tooltip up, or without a slot object, nothing is made and the flag stays.
        changed = true;
        assert_eq!(redraw_tool_tip(TIP_ENABLED, Some(&t), &mut changed, &labels()), None);
        assert_eq!(redraw_tool_tip(flags, None, &mut changed, &labels()), None);
        assert!(changed);
    }

    #[test]
    fn the_panel_sits_below_the_mouse_and_stays_on_the_screen() {
        // 100 x 40 text: the extent is 108 x 48, 15 pixels from the mouse.
        assert_eq!(position_tool_tip(Some((100, 40)), (200, 100), (1280, 720)), Some((215, 115, 108, 48)));
        // Reaching the right edge (x + w >= width) moves it to width - w - 2.
        assert_eq!(position_tool_tip(Some((100, 40)), (1160, 100), (1280, 720)), Some((1280 - 108 - 2, 115, 108, 48)));
        // Exactly touching counts.
        assert_eq!(position_tool_tip(Some((100, 40)), (1280 - 108 - 15, 100), (1280, 720)).unwrap().0, 1280 - 108 - 2);
        // The bottom edge the same way.
        assert_eq!(position_tool_tip(Some((100, 40)), (200, 700), (1280, 720)), Some((215, 720 - 48 - 2, 108, 48)));
        assert_eq!(position_tool_tip(None, (0, 0), (1280, 720)), None);
    }

    #[test]
    fn the_ideal_size_narrows_until_the_height_changes() {
        // 300 characters of 6 pixels, 12-pixel lines: the height is 12 x ceil(1800 / width).
        let model = |w: i32| 12 * ((1800 + w - 1) / w);
        let mut calls = Vec::new();
        let (w, h) = ideal_size(200, 1.0, 14, &mut |w| {
            calls.push(w);
            model(w)
        });
        // 200 wide: 9 lines; 190 and 180 still 10 / 10? The first width whose height differs
        // from 200's (108) is 190 (10 lines = 120): the extent keeps the one before it, plus 10.
        assert_eq!(model(200), 108);
        assert_eq!((w, h), (200, 109), "{calls:?}");
        assert_eq!(&calls[..3], &[200, 200, 190]);
        // A string that never changes height ends at the width that reaches 0: the full width.
        assert_eq!(ideal_size(35, 1.0, 16, &mut |_| 12), (45, 12));
        // The GUI scale multiplies the width first, truncated.
        assert_eq!(ideal_size(100, 1.5, 16, &mut |_| 12), (160, 12));
    }
}
