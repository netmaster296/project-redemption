//! The controls' remaining dispatch table slots: the edit box's keys, focus and left button, the radio
//! button's hover and click (the save and load entries', the party selection's, the item
//! entries'), the toggle's and the highlighted label's initializers, the reveal progress bar's
//! drawing, the list box's two initializers and its scroll bar placement, and a text's
//! ideal size (GetIdealWidthAndHeight). Each mirrors the game's offset for offset.

use crate::addr;
use crate::obj::{button, control, editbox, label, listbox, progress};
use crate::world::{Mem, Res, World};

use super::a;
use super::aurstring;
use super::controls::{F_BORDER_INITIALIZE, F_LISTBOX_SET_PADDING, F_SCROLLBAR_SET_MAX, F_TEXT_INITIALIZE};
use super::core::{F_CAPTURE_MOUSE, F_CONTROL_MOUSE_OVER, F_GET_SELECTABLE_PARENT, F_RELEASE_MOUSE};
use super::draw::F_BORDER_INNER;
use super::panel::{AUR_CLOSE_VIEWPORT, AUR_OPEN_VIEWPORT};

pub const F_TEXT_INPUT_ON: u32 = 0x0072_fac0;
pub const F_TEXT_INPUT_OFF: u32 = 0x0072_fae0;
pub const INPUT_THIS: u32 = 0x00a1_b48c;
/// The two bytes HandleKeyPress passes AddNewChar (the character and a NUL).
pub const KEY_CHAR: u32 = 0x00a1_ba4c;
/// Vector (-1, -1, -1): a viewport with no fill.
pub const NO_FILL: u32 = 0x00a1_ba3c;

const F_INTERSECTION: u32 = 0x0040_e360;
const F_EDIT_REMOVE_LAST: u32 = 0x0041_7b30;
const F_EDIT_ADD_CHAR: u32 = 0x0041_7c80;
const F_EDIT_SET_CURSOR: u32 = 0x0041_7e80;
const F_CONTROL_FOCUS_CHANGE: u32 = 0x0041_8fe0;

/// The input events these send.
const EV_CLICKED: u32 = 0x27;
const EV_CANCEL: u32 = 0x28;
const EV_PRESSED_HOVER: u32 = 0x1f9;

// --- CSWGuiEditbox ------------------------------------------------------------------------------

/// CSWGuiEditbox::HandleFocusChange: text entry on with the focus (the manager's
/// edit box this one, the cursor shown), off without it (only clearing `EDIT_FOCUS` if this
/// edit box still owns focus); then CSWGuiControl's.
pub fn editbox_focus_change(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let on = a(args, 0);
    if on != 0 {
        let input = w.r32(INPUT_THIS)?;
        w.tcall(F_TEXT_INPUT_ON, input, &[])?;
        let m = w.r32(addr::MANAGER)?;
        w.w32(m + crate::obj::manager::EDIT_FOCUS, this)?;
        w.tcall(F_EDIT_SET_CURSOR, this + editbox::TEXT, &[1])?;
    } else {
        let m = w.r32(addr::MANAGER)?;
        if w.r32(m + crate::obj::manager::EDIT_FOCUS)? == this {
            let input = w.r32(INPUT_THIS)?;
            w.tcall(F_TEXT_INPUT_OFF, input, &[])?;
            w.w32(m + crate::obj::manager::EDIT_FOCUS, 0)?;
        }
        w.tcall(F_EDIT_SET_CURSOR, this + editbox::TEXT, &[0])?;
    }
    w.tcall(F_CONTROL_FOCUS_CHANGE, this, &[on])?;
    Ok(0)
}

/// The panel's (or list box's) accept or cancel: its dispatch table (the panel itself), then its
/// HandleInputEvent(event, 1).
fn send_to_parent(w: &mut dyn World, this: u32, event: u32) -> Res<()> {
    if w.r32(this + control::PARENT)? == 0 {
        return Ok(());
    }
    let parent = w.r32(this + control::PARENT)?;
    let p = w.vcall(parent, 0x28, &[])?;
    if p != 0 {
        w.vcall(p, 0x3c, &[event, 1])?;
    }
    Ok(())
}

fn key_to_cp1252(key: u32) -> Option<u8> {
    match key {
        0x2f | 0x5c => None,
        0x20..=0x7e | 0x80..=0xff => Some(key as u8),
        0x20ac => Some(0x80),
        0x201a => Some(0x82),
        0x0192 => Some(0x83),
        0x201e => Some(0x84),
        0x2026 => Some(0x85),
        0x2020 => Some(0x86),
        0x2021 => Some(0x87),
        0x02c6 => Some(0x88),
        0x2030 => Some(0x89),
        0x0160 => Some(0x8a),
        0x2039 => Some(0x8b),
        0x0152 => Some(0x8c),
        0x017d => Some(0x8e),
        0x2018 => Some(0x91),
        0x2019 => Some(0x92),
        0x201c => Some(0x93),
        0x201d => Some(0x94),
        0x2022 => Some(0x95),
        0x2013 => Some(0x96),
        0x2014 => Some(0x97),
        0x02dc => Some(0x98),
        0x2122 => Some(0x99),
        0x0161 => Some(0x9a),
        0x203a => Some(0x9b),
        0x0153 => Some(0x9c),
        0x017e => Some(0x9e),
        0x0178 => Some(0x9f),
        _ => None,
    }
}

/// CSWGuiEditbox::HandleKeyPress: backspace and delete take the last
/// character off; Enter and Return send the panel 0x27, Esc 0x28; the arrow codes 0x1c-0x1f are
/// the edit box's own events 0x2f, 0x31, 0x30, 0x32; any printable Windows-1252 character
/// (including '_', excluding '/' and '\') is added.
pub fn editbox_key_press(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let key = a(args, 0) as i32;
    match key {
        8 | 0x7f => {
            w.tcall(F_EDIT_REMOVE_LAST, this + editbox::TEXT, &[])?;
        }
        10 | 0xd => send_to_parent(w, this, EV_CLICKED)?,
        0x1b => send_to_parent(w, this, EV_CANCEL)?,
        0x1c => {
            w.vcall(this, 0x3c, &[0x2f, 1])?;
        }
        0x1d => {
            w.vcall(this, 0x3c, &[0x31, 1])?;
        }
        0x1e => {
            w.vcall(this, 0x3c, &[0x30, 1])?;
        }
        0x1f => {
            w.vcall(this, 0x3c, &[0x32, 1])?;
        }
        _ => {
            if key >= 0x20
                && let Some(b) = key_to_cp1252(key as u32)
            {
                w.w8(KEY_CHAR, b)?;
                w.w8(KEY_CHAR + 1, 0)?;
                w.tcall(F_EDIT_ADD_CHAR, this + editbox::TEXT, &[KEY_CHAR])?;
            }
        }
    }
    Ok(0)
}

/// : HandleFocusChange(1) through the dispatch table.
pub fn editbox_take_focus(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    w.vcall(this, 0x7c, &[1])?;
    Ok(0)
}

/// CSWGuiEditbox::GetIsSelectable: while enabled.
pub fn editbox_is_selectable(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    Ok(u32::from((w.r32(this + control::FLAGS)? >> 3) & 1 != 0))
}

pub fn editbox_lmouse_down(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    if (w.r32(this + control::FLAGS)? >> 3) & 1 == 0 {
        return Ok(0);
    }
    if (w.r32(this + control::FLAGS)? >> 3) & 1 != 0 {
        w.vcall(this, 0x3c, &[0, 1])?;
    }
    w.vcall(this, 0x7c, &[1])?;
    let m = w.r32(addr::MANAGER)?;
    w.tcall(F_CAPTURE_MOUSE, m, &[this, 1])?;
    Ok(0)
}

pub fn editbox_lmouse_up(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let m = w.r32(addr::MANAGER)?;
    w.tcall(F_RELEASE_MOUSE, m, &[this])?;
    w.vcall(this, 0x14, &[])?;
    Ok(0)
}

// --- CSWGuiRadioButton ----------------------------------------------------------------------------

/// CSWGuiRadioButton::virtual method: CSWGuiControl's, not the
/// navigable's (no highlight handed over).
pub fn radio_mouse_over(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    w.tcall(F_CONTROL_MOUSE_OVER, this, &[a(args, 0)])?;
    Ok(0)
}

/// CSWGuiRadioButton::HandleLMouseUp: released over itself (or a child of it) with
/// the left button still noted down, clicked (0x27) and the hovered press (0x1f9); then the
/// mouse released and dispatch table.
pub fn radio_lmouse_up(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let m = w.r32(addr::MANAGER)?;
    if w.r32(m + crate::obj::manager::HOVER)? != 0 {
        let hover = w.r32(m + crate::obj::manager::HOVER)?;
        let over = if hover == this {
            true
        } else {
            let hover = w.r32(m + crate::obj::manager::HOVER)?;
            w.tcall(F_GET_SELECTABLE_PARENT, hover, &[])? == this
        };
        if over && w.r32(m + crate::obj::manager::FLAGS)? & 1 != 0 {
            w.vcall(this, 0x3c, &[EV_CLICKED, 1])?;
            w.vcall(this, 0x3c, &[EV_PRESSED_HOVER, 1])?;
        }
    }
    let m = w.r32(addr::MANAGER)?;
    w.tcall(F_RELEASE_MOUSE, m, &[this])?;
    w.vcall(this, 0x14, &[])?;
    Ok(0)
}

// --- Initializers --------------------------------------------------------------------------------

/// CSWGuiExtent::Intersection(out, a, b) through the World, into scratch memory.
fn intersect(w: &mut dyn World, x: u32, y: u32) -> Res<u32> {
    let out = w.scratch(16)?;
    w.ccall(F_INTERSECTION, &[out, x, y])
}

fn inner_at(w: &mut dyn World, border: u32) -> Res<u32> {
    let out = w.scratch(16)?;
    w.tcall(F_BORDER_INNER, border, &[out])
}

/// CSWGuiButtonToggle::Initialize (CSWGuiExtent *, text params, border, highlight
/// selected and highlighted-selected border params): the four borders over the extent, the
/// text inside all four.
pub fn toggle_initialize(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let e = w.rext(a(args, 0))?;
    w.wext(this + 4, e)?;
    w.tcall(F_BORDER_INITIALIZE, this + button::BORDER, &[this + 4, a(args, 2)])?;
    w.tcall(F_BORDER_INITIALIZE, this + button::HILIGHT, &[this + 4, a(args, 3)])?;
    w.tcall(F_BORDER_INITIALIZE, this + button::SELECTED, &[this + 4, a(args, 4)])?;
    w.tcall(F_BORDER_INITIALIZE, this + button::HILIGHT_SELECTED, &[this + 4, a(args, 5)])?;
    let b = inner_at(w, this + button::BORDER)?;
    let h = inner_at(w, this + button::HILIGHT)?;
    let s = inner_at(w, this + button::SELECTED)?;
    let hs = inner_at(w, this + button::HILIGHT_SELECTED)?;
    let selected = intersect(w, s, hs)?;
    let plain = intersect(w, b, h)?;
    let at = intersect(w, plain, selected)?;
    w.tcall(F_TEXT_INITIALIZE, this + button::TEXT, &[at, a(args, 1), 1f32.to_bits()])?;
    Ok(0)
}

pub fn toggle_initialize_like(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let m = a(args, 1);
    w.vcall(this, 0xa4, &[a(args, 0), m + 0x178, m + 0x84, m + 0xfc, m + 0x1ec, m + 0x264])?;
    Ok(0)
}

/// CSWGuiLabelHilight::virtual method (CSWGuiExtent *, text params, border, highlight
/// params): both borders over the extent, the text inside both.
pub fn label_hilight_initialize(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let e = w.rext(a(args, 0))?;
    w.wext(this + 4, e)?;
    w.tcall(F_BORDER_INITIALIZE, this + label::BORDER, &[this + 4, a(args, 2)])?;
    w.tcall(F_BORDER_INITIALIZE, this + label::HILIGHT, &[this + 4, a(args, 3)])?;
    let h = inner_at(w, this + label::HILIGHT)?;
    let b = inner_at(w, this + label::BORDER)?;
    let at = w.scratch(16)?;
    w.ccall(F_INTERSECTION, &[at, b, h])?;
    w.tcall(F_TEXT_INITIALIZE, this + label::TEXT, &[at, a(args, 1), 1f32.to_bits()])?;
    Ok(0)
}

pub fn label_hilight_initialize_like(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let m = a(args, 1);
    w.vcall(this, 0xa4, &[a(args, 0), m + 0xf0, m + 0x74, m + 0x15c])?;
    Ok(0)
}

/// CSWGuiListBox::Initialize: the border
/// over the extent less the scroll bar's width (on its side), the item area its inside, then
/// the padding.
pub fn listbox_initialize(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let e = w.rext(a(args, 0))?;
    w.wext(this + 4, e)?;
    let mut e = w.rext(this + 4)?;
    let bar = w.rext(this + listbox::SCROLLBAR + 4)?;
    if (w.r32(this + listbox::FLAGS)? >> 4) & 1 != 0 {
        e.left += bar.width;
    }
    e.width -= bar.width;
    let at = w.scratch(16)?;
    w.wext(at, e)?;
    w.tcall(F_BORDER_INITIALIZE, this + listbox::BORDER, &[at, a(args, 1)])?;
    let i = inner_at(w, this + listbox::BORDER)?;
    let i = w.rext(i)?;
    w.wext(this + listbox::INNER, i)?;
    w.tcall(F_LISTBOX_SET_PADDING, this, &[a(args, 2)])?;
    Ok(0)
}

/// CSWGuiListBox::Initialize: like the model
/// (its border, its padding), and the scroll bar like the model's.
pub fn listbox_initialize_like(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let m = a(args, 1);
    let padding = w.r8(m + listbox::PADDING)? as u32;
    w.vcall(this, 0x9c, &[a(args, 0), m + listbox::BORDER + 0x14, padding])?;
    let model_bar = m + listbox::SCROLLBAR;
    w.vcall(this + listbox::SCROLLBAR, 0x98, &[model_bar + 4, model_bar])?;
    Ok(0)
}

pub fn listbox_place_scrollbar(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let bar = a(args, 0);
    w.wbits(this + listbox::FLAGS, listbox::SCROLLBAR_LEFT, (a(args, 4) & 1) << 4)?;
    if w.ri32(bar + 8)? > w.ri32(this + 0xc)? {
        let width = w.r32(this + 0xc)?;
        w.w32(bar + 8, width)?;
    }
    let top = w.r32(this + 8)?;
    w.w32(bar + 4, top)?;
    let height = w.r32(this + 0x10)?;
    w.w32(bar + 0xc, height)?;
    if (w.r32(this + listbox::FLAGS)? >> 4) & 1 != 0 {
        let left = w.r32(this + 4)?;
        w.w32(bar, left)?;
    } else {
        let left = w.ri32(this + 4)?.wrapping_add(w.ri32(this + 0xc)?).wrapping_sub(w.ri32(bar + 8)?);
        w.wi32(bar, left)?;
    }
    w.vcall(this + listbox::SCROLLBAR, 0x9c, &[bar, a(args, 1), a(args, 2), a(args, 3)])?;
    let visible = |w: &mut dyn World| -> Res<i32> {
        let v = w.r16(this + listbox::VISIBLE)? as i16 as i32;
        Ok(if v < 1 { 1 } else { v })
    };
    let v = visible(w)?;
    let count = w.ri32(this + listbox::ITEM_COUNT)?;
    let max = if count.wrapping_sub(v).wrapping_add(1) < 2 {
        1
    } else {
        let v = visible(w)?;
        let count = w.ri32(this + listbox::ITEM_COUNT)?;
        count.wrapping_sub(v).wrapping_add(1)
    };
    let flag = (w.r32(this + listbox::FLAGS)? >> 9) & 1;
    w.tcall(F_SCROLLBAR_SET_MAX, this + listbox::SCROLLBAR, &[max as u32, flag])?;
    w.vcall(this, 0x04, &[this + 4])?;
    Ok(0)
}

// --- CSWGuiProgressBarReveal ----------------------------------------------------------------------

/// CSWGuiProgressBarReveal::virtual method: the border, then the bar
/// inside a viewport of the revealed part (no fill).
pub fn reveal_draw(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let alpha = a(args, 0);
    w.vcall(this + progress::BORDER, 0x0c, &[alpha])?;
    let r = progress::REVEAL;
    let (x, y, wd, h) = (w.r32(this + r)?, w.r32(this + r + 4)?, w.r32(this + r + 8)?, w.r32(this + r + 0xc)?);
    if w.ccall(AUR_OPEN_VIEWPORT, &[x, y, wd, h, NO_FILL, 0, 1f32.to_bits()])? != 0 {
        w.vcall(this + progress::PROGRESS, 0x0c, &[alpha])?;
        w.ccall(AUR_CLOSE_VIEWPORT, &[])?;
    }
    Ok(0)
}

// --- CSWGuiText -----------------------------------------------------------------------------------

/// CSWGuiText::GetIdealWidthAndHeight: the narrowest width (in
/// steps of 10 down from the text's maximum, times the font scale) that keeps the text as few
/// lines as at the maximum, plus 10; the height at the maximum (one more under a 16-pixel
/// font). Returns `out` (0, 0, width, height).
pub fn text_ideal_size(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let scale = aurstring::font_scale(w)?;
    let most = |w: &mut dyn World| -> Res<i32> { Ok(crate::fpu::ftol(w.ri32(this + crate::obj::text::MAX_LENGTH)? as f64 * scale as f64)) };
    let first = most(w)?;
    let s = w.r32(this + crate::obj::text::GUI_STRING)?;
    let height = w.vcall(s, crate::addr::gui_string::IDEAL_HEIGHT, &[first as u32])?;
    let mut width = most(w)?;
    let s = w.r32(this + crate::obj::text::GUI_STRING)?;
    let mut h = w.vcall(s, crate::addr::gui_string::IDEAL_HEIGHT, &[width as u32])?;
    while height == h {
        width = width.wrapping_sub(10);
        if width <= 0 {
            width = most(w)?;
            break;
        }
        let s = w.r32(this + crate::obj::text::GUI_STRING)?;
        h = w.vcall(s, crate::addr::gui_string::IDEAL_HEIGHT, &[width as u32])?;
    }
    let width = width.wrapping_add(10);
    let s = w.r32(this + crate::obj::text::GUI_STRING)?;
    let font = w.vcall(s, crate::addr::gui_string::FONT_HEIGHT, &[])? as i32;
    let height = if font < 0x10 { height.wrapping_add(1) } else { height };
    let out = a(args, 0);
    w.w32(out, 0)?;
    w.w32(out + 4, 0)?;
    w.wi32(out + 8, width)?;
    w.w32(out + 0xc, height)?;
    Ok(out)
}
