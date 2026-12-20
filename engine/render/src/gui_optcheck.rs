//! CSWGuiOptionsCheckbox (the options screens' check boxes): CSWGuiButtonToggle with three overrides, made
//! here as the engine makes them:
//!
//! - `set_extent`: the box art is 25 x 25 at the control's left, centred in its
//! height (+2), in the four borders (normal, highlight, selected, highlight selected); the text takes the
//! rest from 30 pixels in.
//! - `draw`: the text's colour follows the control's state before the toggle draws:
//! highlight colour (and the text flag bit 6) while it is highlighted, the GUI grey while it is disabled
//! the normal colour (bit 6 cleared) otherwise.
//! - `load`: the toggle's load, then the four border colours set to the normal and
//! highlight colours.

use tsl_gui::mem::MemWorld;
use tsl_gui::obj::{button, control};
use tsl_gui::world::{Mem, Res, World};

use crate::gui::ResHost;
use crate::gui_menu::{self, GREY, HIGHLIGHT, NORMAL};

pub const SET_EXTENT: u32 = 0x007d_c180;
pub const DRAW: u32 = 0x007d_c2a0;
pub const LOAD: u32 = 0x007d_c360;

/// The four borders' colours (a CSWGuiBorderParams colour at the border + 0x28): the button's normal
/// (0x70) and highlight (0xe8), the selected one (0x1d8) and the highlight selected (0x250).
const NORMAL_BORDERS: [u32; 2] = [button::BORDER, button::SELECTED];
const HIGHLIGHT_BORDERS: [u32; 2] = [button::HILIGHT, button::HILIGHT_SELECTED];
const BORDER_COLOR: u32 = tsl_gui::obj::border::COLOR;
/// The text parameters' flags word (bit 6 set while highlighted).
const TEXT_FLAGS: u32 = 0x38;
/// The box art's size and the text's offset.
const BOX: i32 = 0x19;
const TEXT_OFFSET: i32 = 0x1e;

fn toggle_slot(slot: usize) -> u32 {
    tsl_gui::vtables::VTABLES.iter().find(|v| v.0 == tsl_gui::funcs::controls::TOGGLE_VTABLE).and_then(|v| v.1.get(slot).copied()).unwrap_or(0x0045_58a0)
}

/// The rectangles virtual method gives the art and the text for a control's extent (x, y, w, h).
pub fn rects(extent: [i32; 4]) -> ([i32; 4], [i32; 4]) {
    // (height - 25) / 2 truncates toward zero (a C int division).
    let y = extent[1] + 2 + (extent[3] - BOX) / 2;
    ([extent[0], y, BOX, BOX], [extent[0] + TEXT_OFFSET, extent[1], extent[2] - TEXT_OFFSET, extent[3]])
}

fn set_extent(w: &mut MemWorld<ResHost>, this: u32, args: &[u32]) -> Res<u32> {
    let at = args.first().copied().unwrap_or(0);
    let e = gui_menu::extent_of(w, at)?;
    let (art, text) = rects(e);
    let a = gui_menu::put_extent(w, art)?;
    for border in [button::BORDER, button::HILIGHT, button::HILIGHT_SELECTED, button::SELECTED] {
        w.vcall(this + border, gui_menu::V_SET_EXTENT, &[a])?;
    }
    let t = gui_menu::put_extent(w, text)?;
    w.vcall(this + button::TEXT, gui_menu::V_SET_EXTENT, &[t])?;
    for (i, v) in e.iter().enumerate() {
        w.wi32(this + control::EXTENT + 4 * i as u32, *v)?;
    }
    Ok(0)
}

/// The colour the text takes for the control's flags: (colour, the text flag's bit 6 if it is touched).
pub fn text_state(flags: u32) -> ([f32; 3], Option<bool>) {
    if flags & control::ACTIVE != 0 {
        (HIGHLIGHT, Some(true))
    } else if flags & control::ENABLED == 0 {
        (GREY, None)
    } else {
        (NORMAL, Some(false))
    }
}

fn draw(w: &mut MemWorld<ResHost>, this: u32, args: &[u32]) -> Res<u32> {
    let alpha = args.first().copied().unwrap_or(1f32.to_bits());
    let flags = w.r32(this + control::FLAGS)?;
    let params = gui_menu::text_params(tsl_gui::snapshot::Class::Toggle, this);
    let (colour, bit) = text_state(flags);
    gui_menu::set_color_at(w, params, colour)?;
    if let Some(on) = bit {
        w.wbits(params + TEXT_FLAGS, 0x40, u32::from(on) << 6)?;
    }
    w.tcall(toggle_slot(14), this, &[alpha])?;
    Ok(0)
}

/// Sets the four border colours of an options check box to NORMAL / HIGHLIGHT.
pub fn apply_border_colors(w: &mut MemWorld<ResHost>, this: u32) -> Res<()> {
    for (borders, colour) in [(NORMAL_BORDERS, NORMAL), (HIGHLIGHT_BORDERS, HIGHLIGHT)] {
        for border in borders {
            for (i, c) in colour.iter().enumerate() {
                w.wf32(this + border + BORDER_COLOR + 4 * i as u32, *c)?;
            }
        }
    }
    Ok(())
}

fn load(w: &mut MemWorld<ResHost>, this: u32, args: &[u32]) -> Res<u32> {
    w.tcall(toggle_slot(18), this, args)?;
    apply_border_colors(w, this)?;
    Ok(0)
}

/// The class's dispatch table: CSWGuiButtonToggle's with the three overrides (slots 1, 14 and 18).
pub fn vtable(w: &mut MemWorld<ResHost>) -> Res<u32> {
    w.extra.insert(SET_EXTENT, set_extent);
    w.extra.insert(DRAW, draw);
    w.extra.insert(LOAD, load);
    let slots = tsl_gui::vtables::VTABLES.iter().find(|v| v.0 == tsl_gui::funcs::controls::TOGGLE_VTABLE).map(|v| v.1).unwrap_or(&[]);
    let n = slots.len().max(42) as u32;
    let vt = w.ccall(tsl_gui::addr::OPERATOR_NEW, &[4 * n])?;
    for i in 0..n {
        let f = match i {
            1 => SET_EXTENT,
            14 => DRAW,
            18 => LOAD,
            _ => slots.get(i as usize).copied().unwrap_or(0x0045_58a0),
        };
        w.w32(vt + 4 * i, f)?;
    }
    Ok(vt)
}

/// The control made as the class.
pub fn install(w: &mut MemWorld<ResHost>, control: u32) -> Res<()> {
    let vt = vtable(w)?;
    w.w32(control, vt)
}

/// CSWGuiText::GetIdealWidthAndHeight, on a button's text.
const TEXT_IDEAL_SIZE: u32 = 0x0041_7910;

/// The width gives a button: its own, or the text's ideal width plus three times its height
/// whichever is wider.
pub fn fitted_width(width: i32, height: i32, ideal_width: i32) -> i32 {
    if ideal_width + height * 3 < width { width } else { ideal_width + height * 3 }
}

/// (the options screens' constructors call it on BTN_DEFAULT after the layout is loaded): the
/// button's extent with its width fitted to its text, through its SetExtent.
pub fn fit_default(w: &mut MemWorld<ResHost>, button: u32) -> Res<()> {
    let e = gui_menu::extent_of(w, button + control::EXTENT)?;
    let out = w.scratch(16)?;
    w.tcall(TEXT_IDEAL_SIZE, button + button::TEXT, &[out])?;
    let ideal = w.ri32(out + 8)?;
    let fitted = [e[0], e[1], fitted_width(e[2], e[3], ideal), e[3]];
    let at = gui_menu::put_extent(w, fitted)?;
    w.vcall(button, gui_menu::V_SET_EXTENT, &[at])?;
    w.reset_scratch();
    Ok(())
}

/// `gui_menu::build` for a screen whose check boxes are this class (every toggle the layout has).
pub fn build(w: &mut MemWorld<ResHost>, gui: &str, loads: &[(&str, u32)]) -> Res<gui_menu::Panel> {
    gui_menu::build_hooked(w, gui, loads, &|_, c| c, &mut |w, _, class, c| if class == tsl_gui::snapshot::Class::Toggle { install(w, c) } else { Ok(()) })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// : the art is 25 x 25 at the left, 2 + (height - 25) / 2 below the top; the text starts 30 in.
    #[test]
    fn the_box_and_the_text_are_placed_as_vfunction2_does() {
        assert_eq!(rects([10, 100, 300, 25]), ([10, 102, 25, 25], [40, 100, 270, 25]));
        assert_eq!(rects([0, 0, 200, 40]), ([0, 9, 25, 25], [30, 0, 170, 40]));
        // A control shorter than the art: (h - 25) / 2 truncates toward zero.
        assert_eq!(rects([0, 0, 200, 20]).0[1], 2 + (-5 / 2));
    }

    /// A built Graphics screen: its check boxes have this class's dispatch table, the layout's load ran the
    /// overrides (the borders' colours, the art's 25 x 25 box).
    #[test]
    fn the_graphics_screens_check_boxes_are_the_options_class() {
        use tsl_gui::obj::border;
        let Some(game) = tsl_render::steam_install() else { return };
        let mut w = crate::gui::Gui::world(&game, None, 1280, 720).expect("the GUI's world");
        let p = build(&mut w, "optgraphics_p", &[("CB_SHADOWS", 1), ("CB_GRASS", 1)]).unwrap();
        for tag in ["CB_SHADOWS", "CB_GRASS"] {
            let c = p.get(tag).expect(tag);
            let vt = w.r32(c).unwrap();
            assert_ne!(vt, tsl_gui::funcs::controls::TOGGLE_VTABLE);
            assert_eq!([w.r32(vt + 4).unwrap(), w.r32(vt + 56).unwrap(), w.r32(vt + 72).unwrap()], [SET_EXTENT, DRAW, LOAD]);
            let colour = |w: &mut MemWorld<ResHost>, at: u32| [0, 4, 8].map(|i| w.rf32(c + at + border::COLOR + i).unwrap());
            for b in NORMAL_BORDERS {
                assert_eq!(colour(&mut w, b), NORMAL, "{tag} border {b:#x}");
            }
            for b in HIGHLIGHT_BORDERS {
                assert_eq!(colour(&mut w, b), HIGHLIGHT, "{tag} border {b:#x}");
            }
            // The art's rectangle: 25 x 25, inside the control's height.
            let e = [0, 4, 8, 12].map(|i| w.ri32(c + button::BORDER + border::EXTENT + i).unwrap());
            assert_eq!((e[2], e[3]), (25, 25), "{tag}");
        }
    }

    /// : highlighted first (bit 0), then disabled (bit 3 clear), then the normal colour.
    /// The Default button of a built Graphics screen is as fits it.
    #[test]
    fn the_default_button_gets_its_fitted_width() {
        let Some(game) = tsl_render::steam_install() else { return };
        let mut w = crate::gui::Gui::world(&game, None, 1280, 720).expect("the GUI's world");
        let p = gui_menu::build(&mut w, "optgraphics_p", &[("BTN_DEFAULT", 1)]).unwrap();
        let c = p.get("BTN_DEFAULT").unwrap();
        let before = gui_menu::extent_of(&mut w, c + control::EXTENT).unwrap();
        let out = w.scratch(16).unwrap();
        w.tcall(TEXT_IDEAL_SIZE, c + button::TEXT, &[out]).unwrap();
        let ideal = w.ri32(out + 8).unwrap();
        w.reset_scratch();
        assert!(ideal > 0, "the button has its text");
        fit_default(&mut w, c).unwrap();
        let after = gui_menu::extent_of(&mut w, c + control::EXTENT).unwrap();
        assert_eq!(after, [before[0], before[1], fitted_width(before[2], before[3], ideal), before[3]]);
    }

    /// : `max(width, ideal + 3 * height)`.
    #[test]
    fn the_default_button_is_as_wide_as_its_text_needs() {
        assert_eq!(fitted_width(100, 20, 30), 100);
        assert_eq!(fitted_width(100, 20, 41), 101);
        assert_eq!(fitted_width(100, 20, 40), 100);
        assert_eq!(fitted_width(0, 25, 60), 135);
    }

    #[test]
    fn the_text_colour_follows_the_controls_flags() {
        assert_eq!(text_state(0x0b), (HIGHLIGHT, Some(true)));
        assert_eq!(text_state(0x03), (HIGHLIGHT, Some(true)));
        assert_eq!(text_state(0x02), (GREY, None));
        assert_eq!(text_state(0x0a), (NORMAL, Some(false)));
        assert_eq!(text_state(0x00), (GREY, None));
    }

    /// The colours are the static initializers' values, read
    /// off the game's immediate operands.
    #[test]
    fn the_colours_are_the_start_ups_globals() {
        let bits = |c: [f32; 3]| c.map(f32::to_bits);
        assert_eq!(bits(GREY), [0x3ecc_cccd, 0x3ecc_cccd, 0x3e99_999a]);
        assert_eq!(bits(HIGHLIGHT), [0x3f33_3333, 0x3f33_3333, 0x3f19_999a]);
        assert_eq!(bits(NORMAL), [0x3dcc_cccd, 0x3f33_3333, 0x3f0c_cccd]);
    }
}
