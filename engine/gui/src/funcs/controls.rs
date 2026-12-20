//! The control classes: constructors, SetExtent (the layout of their parts), Initialize, Load
//! from a .gui, the simple Draw dispatchers, and the pure logic of sliders, progress bars,
//! scroll bars and list boxes.

use crate::addr;
use crate::fpu::ftol;
use crate::obj::{border, button, control, editbox, edit_text, image, label, listbox, navigable, progress, scrollbar, slider, text};
use crate::rect::{self, Extent};
use crate::world::{BYTE, INT, Mem, Res, Stop, World};

use super::a;
use super::core::{F_CONTROL_LOAD, F_NAV_GET};
use super::draw::{
    F_BORDER_INNER, F_BORDER_SET_PULSING, F_IMAGE_EXTENT, F_IMAGE_PARAMS_CTOR, F_IMAGE_SET_IMAGE, F_TEXT_LINE_HEIGHT,
    F_TEXT_RESTORE_COLOR, F_TEXT_SET_COLOR,
};

pub const OBJECT_VTABLE: u32 = 0x0098_7410;
pub const CONTROL_VTABLE: u32 = 0x0098_77d4;
pub const NAVIGABLE_VTABLE: u32 = 0x0098_7734;
pub const LABEL_VTABLE: u32 = 0x0098_78bc;
pub const LABEL_HILIGHT_VTABLE: u32 = 0x0098_7e2c;
pub const BUTTON_VTABLE: u32 = 0x0098_7a1c;
pub const TOGGLE_VTABLE: u32 = 0x0098_796c;
pub const SLIDER_VTABLE: u32 = 0x0098_7aec;
pub const PROGRESS_VTABLE: u32 = 0x0098_7bb4;
pub const SCROLLBAR_VTABLE: u32 = 0x0098_7c74;
pub const LISTBOX_VTABLE: u32 = 0x0098_7d3c;
pub const EDITBOX_VTABLE: u32 = 0x0098_7f14;

// --- Constructors -------------------------------------------------------------------------------

/// CSWGuiControl::CSWGuiControl: empty lists and tooltip, no parent, ID -1, shown
/// and enabled, hover sound 1.
pub fn control_ctor(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    w.w32(this, OBJECT_VTABLE)?;
    w.write(this + 4, &[0u8; 16])?;
    w.w32(this, CONTROL_VTABLE)?;
    w.write(this + control::CHILDREN, &[0u8; 12])?;
    w.write(this + control::TOOLTIP_TEXT, &[0u8; 8])?;
    w.write(this + control::EVENTS, &[0u8; 12])?;
    w.w32(this + control::PARENT, 0)?;
    w.wbits(this + control::FLAGS, control::ACTIVE, 0)?;
    w.wbits(this + control::FLAGS, control::VISIBLE, control::VISIBLE)?;
    w.w32(this + control::CUSTOM, 0)?;
    w.w32(this + control::ID, u32::MAX)?;
    w.w8(this + control::CLICK_SOUND, 0)?;
    w.w8(this + control::HOVER_SOUND, 1)?;
    w.w32(this + control::PARENT_CONTROL, 0)?;
    w.wbits(this + control::FLAGS, 0x10, 0)?;
    w.wbits(this + control::FLAGS, control::ENABLED, control::ENABLED)?;
    w.wbits(this + control::FLAGS, control::MOUSE_TRANSPARENT, 0)?;
    w.w32(this + control::TOOLTIP_STRREF, 0)?;
    w.w32(this + control::TOOLTIP_KEY, 0)?;
    w.wbits(this + control::FLAGS, control::TOOLTIP_SHOWN, 0)?;
    Ok(this)
}

/// CSWGuiNavigable::CSWGuiNavigable: no targets, highlights itself.
pub fn navigable_ctor(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    w.tcall(F_CONTROL_CTOR, this, &[])?;
    w.w32(this, NAVIGABLE_VTABLE)?;
    w.write(this + navigable::MOVE, &[0u8; 16])?;
    w.wbits(this + control::FLAGS, control::HIGHLIGHTS, control::HIGHLIGHTS)?;
    Ok(this)
}

/// CSWGuiLabel::CSWGuiLabel: a border and a text; it doesn't highlight itself.
pub fn label_ctor(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    w.tcall(F_CONTROL_CTOR, this, &[])?;
    w.w32(this, LABEL_VTABLE)?;
    w.tcall(F_BORDER_CTOR, this + label::BORDER, &[])?;
    w.tcall(F_TEXT_CTOR, this + label::TEXT, &[])?;
    w.wbits(this + control::FLAGS, control::HIGHLIGHTS, 0)?;
    Ok(this)
}

/// CSWGuiLabelHilight's constructor (inlined in LoadProtoItem): a label with a highlight
/// border.
pub fn label_hilight_ctor(w: &mut dyn World, this: u32) -> Res<u32> {
    w.tcall(F_LABEL_CTOR, this, &[])?;
    w.w32(this, LABEL_HILIGHT_VTABLE)?;
    w.tcall(F_BORDER_CTOR, this + label::HILIGHT, &[])?;
    Ok(this)
}

/// CSWGuiButton::CSWGuiButton: border, highlight border, text.
pub fn button_ctor(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    w.tcall(F_NAVIGABLE_CTOR, this, &[])?;
    w.w32(this, BUTTON_VTABLE)?;
    w.tcall(F_BORDER_CTOR, this + button::BORDER, &[])?;
    w.tcall(F_BORDER_CTOR, this + button::HILIGHT, &[])?;
    w.tcall(F_TEXT_CTOR, this + button::TEXT, &[])?;
    Ok(this)
}

/// CSWGuiButtonToggle::CSWGuiButtonToggle: two more borders, toggled by event 0x27
/// click sound 3.
pub fn toggle_ctor(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    w.tcall(F_BUTTON_CTOR, this, &[])?;
    w.w32(this, TOGGLE_VTABLE)?;
    w.tcall(F_BORDER_CTOR, this + button::SELECTED, &[])?;
    w.tcall(F_BORDER_CTOR, this + button::HILIGHT_SELECTED, &[])?;
    w.wbits(this + button::TOGGLE_FLAGS, 1, 0)?;
    w.w32(this + button::TOGGLE_EVENT, 0x27)?;
    w.w8(this + control::CLICK_SOUND, 3)?;
    Ok(this)
}

/// CSWGuiSlider::CSWGuiSlider.
pub fn slider_ctor(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    w.tcall(F_NAVIGABLE_CTOR, this, &[])?;
    w.w32(this, SLIDER_VTABLE)?;
    w.tcall(F_BORDER_CTOR, this + slider::BORDER, &[])?;
    w.tcall(F_BORDER_CTOR, this + slider::HILIGHT, &[])?;
    w.tcall(F_IMAGE_CTOR, this + slider::THUMB, &[])?;
    w.w32(this + slider::MAX, 0)?;
    w.w32(this + slider::CUR, 0)?;
    // A byte: `mov byte ptr, 1` (the rest of the dword is what the heap held).
    w.w8(this + slider::SOUND, 1)?;
    Ok(this)
}

/// CSWGuiProgressBar::CSWGuiProgressBar: fills from the left.
pub fn progress_ctor(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    w.tcall(F_CONTROL_CTOR, this, &[])?;
    w.w32(this, PROGRESS_VTABLE)?;
    w.tcall(F_BORDER_CTOR, this + progress::BORDER, &[])?;
    w.tcall(F_BORDER_CTOR, this + progress::PROGRESS, &[])?;
    w.w32(this + progress::MAX, 0)?;
    w.w32(this + progress::CUR, 0)?;
    w.wbits(this + progress::FLAGS, 1, 1)?;
    w.wbits(this + control::FLAGS, control::HIGHLIGHTS, 0)?;
    Ok(this)
}

/// CSWGuiScrollBar::CSWGuiScrollBar.
pub fn scrollbar_ctor(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    w.tcall(F_CONTROL_CTOR, this, &[])?;
    w.w32(this, SCROLLBAR_VTABLE)?;
    w.tcall(F_BORDER_CTOR, this + scrollbar::BORDER, &[])?;
    w.tcall(F_IMAGE_CTOR, this + scrollbar::THUMB, &[])?;
    w.tcall(F_IMAGE_CTOR, this + scrollbar::DIR, &[])?;
    w.w32(this + scrollbar::MAX, 0)?;
    w.w32(this + scrollbar::CUR, 0)?;
    w.w32(this + scrollbar::VISIBLE, 0)?;
    w.wbits(this + scrollbar::FLAGS, 1, 0)?;
    Ok(this)
}

/// CSWGuiListBox::CSWGuiListBox.
pub fn listbox_ctor(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    w.tcall(F_NAVIGABLE_CTOR, this, &[])?;
    w.w32(this, LISTBOX_VTABLE)?;
    w.tcall(F_BORDER_CTOR, this + listbox::BORDER, &[])?;
    w.tcall(F_SCROLLBAR_CTOR, this + listbox::SCROLLBAR, &[])?;
    w.write(this + listbox::INNER, &[0u8; 16])?;
    w.write(this + listbox::ITEMS, &[0u8; 12])?;
    w.write(this + listbox::ITEM_EXTENTS, &[0u8; 12])?;
    w.write(this + listbox::COLOR, &[0u8; 12])?;
    w.w16(this + listbox::SELECTED, 0xffff)?;
    w.w16(this + listbox::LINE, 1)?;
    w.wf32(this + listbox::LINES, 1.0)?;
    let f = this + listbox::FLAGS;
    w.wbits(f, listbox::REMEASURE, listbox::REMEASURE)?;
    w.wbits(f, listbox::SCROLLBAR_LEFT, listbox::SCROLLBAR_LEFT)?;
    w.wbits(f, listbox::OWNS_ITEMS, listbox::OWNS_ITEMS)?;
    w.wbits(f, listbox::RESTORE_EXTENTS, 0)?;
    w.w8(this + listbox::PADDING, 0)?;
    w.w32(this + listbox::PROTO, 0)?;
    w.wbits(f, listbox::DRAW_SCROLLBAR, listbox::DRAW_SCROLLBAR)?;
    w.wbits(f, listbox::LOOPING, 0)?;
    w.wbits(f, listbox::UNEQUAL, 0)?;
    w.wbits(f, listbox::NO_SELECTION, 0)?;
    w.wbits(f, listbox::CLIP_PARTIAL, 0)?;
    w.wbits(f, listbox::PULSE_ARROWS, listbox::PULSE_ARROWS)?;
    w.w8(this + listbox::SOUND, 0xff)?;
    w.wbits(f, listbox::SELECT_ON_LEFT_CLICK, 0)?;
    w.wbits(f, listbox::KEEP_SELECTED_SHOWN, listbox::KEEP_SELECTED_SHOWN)?;
    w.w16(this + listbox::TOP, 0)?;
    w.w16(this + listbox::BOTTOM, 0)?;
    w.w32(this + listbox::PRESSED, u32::MAX)?;
    w.w32(this + listbox::REPEAT_EVENT, 0)?;
    w.w32(this + listbox::REPEAT_TIMER, 0)?;
    w.w32(this + listbox::DRAG_VALUE, 0)?;
    w.w32(this + listbox::TOOLTIP_ITEM, 0)?;
    Ok(this)
}

/// CSWGuiEditbox::CSWGuiEditbox.
pub fn editbox_ctor(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    w.tcall(F_NAVIGABLE_CTOR, this, &[])?;
    w.w32(this, EDITBOX_VTABLE)?;
    w.tcall(F_BORDER_CTOR, this + editbox::BORDER, &[])?;
    w.tcall(F_EDIT_TEXT_CTOR, this + editbox::TEXT, &[])?;
    w.wbits(this + control::FLAGS, control::HIGHLIGHTS, control::HIGHLIGHTS)?;
    Ok(this)
}

/// CSWGuiEditText::CSWGuiEditText: no length limit, no cursor, empty value.
pub fn edit_text_ctor(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    w.tcall(F_TEXT_CTOR, this, &[])?;
    w.w32(this, super::draw::EDIT_TEXT_VTABLE)?;
    w.write(this + edit_text::VALUE, &[0u8; 8])?;
    w.w16(this + edit_text::MAX_CHARS, 0xffff)?;
    w.wbits(this + edit_text::FLAGS, 1, 0)?;
    w.exo_set(this + edit_text::VALUE, Some(b""))?;
    Ok(this)
}

// --- SetExtent ------------------------------------------------------------------------------------

/// A border's inner extent (CSWGuiBorder::GetInnerExtent).
fn inner(w: &mut dyn World, border: u32) -> Res<Extent> {
    let out = w.scratch(16)?;
    w.tcall(F_BORDER_INNER, border, &[out])?;
    w.rext(out)
}

/// SetExtent on a part, with an extent.
fn set_part(w: &mut dyn World, part: u32, e: Extent) -> Res<()> {
    let at = w.scratch(16)?;
    w.wext(at, e)?;
    w.vcall(part, 0x04, &[at])?;
    Ok(())
}

/// CSWGuiLabel::SetExtent: the border gets the extent, the text the border's inside.
pub fn label_set_extent(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let e = w.rext(a(args, 0))?;
    w.wext(this + 4, e)?;
    w.vcall(this + label::BORDER, 0x04, &[this + 4])?;
    let i = inner(w, this + label::BORDER)?;
    set_part(w, this + label::TEXT, i)?;
    Ok(0)
}

/// CSWGuiLabelHilight's SetExtent: both borders get the extent; the text the
/// overlap of their insides.
pub fn label_hilight_set_extent(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let e = w.rext(a(args, 0))?;
    w.wext(this + 4, e)?;
    w.vcall(this + label::BORDER, 0x04, &[this + 4])?;
    w.vcall(this + label::HILIGHT, 0x04, &[this + 4])?;
    let h = inner(w, this + label::HILIGHT)?;
    let b = inner(w, this + label::BORDER)?;
    set_part(w, this + label::TEXT, rect::intersection(b, h))?;
    Ok(0)
}

/// CSWGuiButton::SetExtent: both borders get the extent passed; the text the
/// overlap of their insides.
pub fn button_set_extent(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let p = a(args, 0);
    let e = w.rext(p)?;
    w.wext(this + 4, e)?;
    w.vcall(this + button::BORDER, 0x04, &[p])?;
    w.vcall(this + button::HILIGHT, 0x04, &[p])?;
    let b = inner(w, this + button::BORDER)?;
    let h = inner(w, this + button::HILIGHT)?;
    set_part(w, this + button::TEXT, rect::intersection(h, b))?;
    Ok(0)
}

/// CSWGuiButtonToggle::SetExtent: all four borders and the text get the extent
/// passed (the game works out the borders' common inside too, and drops it).
pub fn toggle_set_extent(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let p = a(args, 0);
    let e = w.rext(p)?;
    w.wext(this + 4, e)?;
    for part in [button::BORDER, button::HILIGHT, button::SELECTED, button::HILIGHT_SELECTED] {
        w.vcall(this + part, 0x04, &[p])?;
    }
    // GetInnerExtent only asks the renderer for image sizes: nothing to repeat.
    w.vcall(this + button::TEXT, 0x04, &[p])?;
    Ok(0)
}

/// CSWGuiEditbox::SetExtent: as a label's.
pub fn editbox_set_extent(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let e = w.rext(a(args, 0))?;
    w.wext(this + 4, e)?;
    w.vcall(this + editbox::BORDER, 0x04, &[this + 4])?;
    let i = inner(w, this + editbox::BORDER)?;
    set_part(w, this + editbox::TEXT, i)?;
    Ok(0)
}

pub fn scene_view_set_extent(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let p = a(args, 0);
    w.vcall(this + 0x60, 0x04, &[p])?;
    let e = w.rext(p)?;
    w.wext(this + 4, e)?;
    Ok(0)
}

/// An image's own size (CSWGuiImage::GetImageExtent): (width, height).
fn image_size(w: &mut dyn World, img: u32) -> Res<(i32, i32)> {
    let out = w.scratch(16)?;
    w.tcall(F_IMAGE_EXTENT, img, &[out])?;
    let e = w.rext(out)?;
    Ok((e.width, e.height))
}

/// CSWGuiSlider::SetExtent: both borders get the extent; the thumb its own size
/// along the bar (clipped), placed by the value (vertical when taller than wide).
pub fn slider_set_extent(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let e = w.rext(a(args, 0))?;
    w.wext(this + 4, e)?;
    w.vcall(this + slider::BORDER, 0x04, &[this + 4])?;
    w.vcall(this + slider::HILIGHT, 0x04, &[this + 4])?;
    let (mut tw, mut th) = image_size(w, this + slider::THUMB)?;
    let (max, cur) = (w.ri32(this + slider::MAX)?, w.ri32(this + slider::CUR)?);
    let t;
    if max < 1 {
        let (w2, h2);
        if e.width < e.height {
            w2 = e.width;
            if e.height <= th {
                th = e.height;
            }
            h2 = th;
        } else {
            h2 = e.height;
            if e.width <= tw {
                tw = e.width;
            }
            w2 = tw;
        }
        t = Extent::new(e.left, e.top, w2, h2);
    } else if e.width < e.height {
        if th < e.height {
            t = Extent::new(e.left, (e.height - th).wrapping_mul(cur) / max + e.top, e.width, th);
        } else {
            t = Extent::new(e.left, 0, e.width, e.height);
        }
    } else if tw < e.width {
        t = Extent::new((e.width - tw).wrapping_mul(cur) / max + e.left, e.top, tw, e.height);
    } else {
        t = Extent::new(0, e.top, e.width, e.height);
    }
    set_part(w, this + slider::THUMB, t)?;
    Ok(0)
}

/// CSWGuiProgressBar::SetExtent: the border gets the extent; the bar its inside
/// cut to the value's share (vertical when taller than wide), from the left/bottom or the
/// other end.
pub fn progress_set_extent(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let e = w.rext(a(args, 0))?;
    w.wext(this + 4, e)?;
    w.vcall(this + progress::BORDER, 0x04, &[this + 4])?;
    let mut i = inner(w, this + progress::BORDER)?;
    let (max, cur) = (w.ri32(this + progress::MAX)?, w.ri32(this + progress::CUR)?);
    let from_start = w.r32(this + progress::FLAGS)? & 1 != 0;
    if max > 0 {
        if e.width < e.height {
            let fill = ftol(i.height as f64 * (cur as f64 / max as f64));
            if !from_start {
                i.top = i.height - fill + i.top;
            }
            i.height = fill;
        } else {
            let fill = ftol(i.width as f64 * (cur as f64 / max as f64));
            if !from_start {
                i.left = i.width - fill + i.left;
            }
            i.width = fill;
        }
    }
    set_part(w, this + progress::PROGRESS, i)?;
    Ok(0)
}

/// CSWGuiProgressBarReveal's SetExtent: the bar keeps the whole extent (offset back
/// by the hidden part) and the reveal rectangle is cut instead.
pub fn progress_reveal_set_extent(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let p = a(args, 0);
    let e = w.rext(p)?;
    w.wext(this + 4, e)?;
    let mut r = e;
    let (mut ox, mut oy) = (0i32, 0i32);
    w.vcall(this + progress::BORDER, 0x04, &[p])?;
    let (max, cur) = (w.ri32(this + progress::MAX)?, w.ri32(this + progress::CUR)?);
    let from_start = w.r32(this + progress::FLAGS)? & 1 != 0;
    if max > 0 {
        if e.width < e.height {
            let fill = ftol(r.height as f64 * (cur as f64 / max as f64));
            if !from_start {
                r.top = r.height - fill + r.top;
                oy -= r.height - fill;
            }
            r.height = fill;
        } else {
            let fill = ftol(r.width as f64 * (cur as f64 / max as f64));
            if !from_start {
                r.left = r.width - fill + r.left;
                ox -= r.width - fill;
            }
            r.width = fill;
        }
    }
    w.wext(this + progress::REVEAL, r)?;
    set_part(w, this + progress::PROGRESS, Extent::new(ox, oy, e.width, e.height))?;
    Ok(0)
}

/// CSWGuiScrollBar::SetExtent: the arrows at both ends (half the bar at most), the
/// border between, and the thumb inside the border sized by visible / (max + visible), at
/// least 4 pixels, placed by the value. Vertical when taller than wide.
pub fn scrollbar_set_extent(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let e = w.rext(a(args, 0))?;
    w.wext(this + 4, e)?;
    w.ccall(addr::AUR_MAKE_CURRENT, &[])?;
    let (mut aw, mut ah) = image_size(w, this + scrollbar::DIR)?;
    let (mut ax, mut ay) = (0i32, 0i32);
    let bar;
    if e.width < e.height {
        if e.height < ah * 2 {
            ah = e.height / 2;
        }
        if aw < e.width {
            ax = (e.width - aw) / 2 + e.left;
        } else {
            ax = e.left;
            aw = e.width;
        }
        set_part(w, this + scrollbar::DIR, Extent::new(ax, ay, aw, ah))?;
        bar = Extent::new(e.left, e.top + ah, e.width, e.height + ah * -2);
    } else {
        if e.width < aw * 2 {
            aw = e.width / 2;
        }
        if ah < e.height {
            ay = (e.height - ah) / 2 + e.top;
        } else {
            ay = e.top;
            ah = e.height;
        }
        set_part(w, this + scrollbar::DIR, Extent::new(ax, ay, aw, ah))?;
        bar = Extent::new(e.left + aw, e.top, e.width + aw * -2, e.height);
    }
    set_part(w, this + scrollbar::BORDER, bar)?;
    let i = inner(w, this + scrollbar::BORDER)?;
    let (max, cur, visible) = (w.ri32(this + scrollbar::MAX)?, w.ri32(this + scrollbar::CUR)?, w.ri32(this + scrollbar::VISIBLE)?);
    let thumb;
    if e.width < e.height {
        if max > 1 {
            let mut len = ftol((visible as f64 / max.wrapping_add(visible) as f64) * i.height as f64);
            if len <= 4 {
                len = 4;
            }
            let pos = (i.height - len).wrapping_mul(cur).checked_div(max - 1).ok_or(Stop::Declined("division by zero"))? + i.top;
            thumb = Extent::new(i.left, pos, i.width, len);
        } else {
            thumb = Extent::new(i.left, i.top, i.width, i.height);
        }
    } else if max != 0 {
        let mut len = ftol((visible as f64 / max.wrapping_add(visible) as f64) * i.width as f64);
        if len <= 4 {
            len = 4;
        }
        let pos = (i.width - len).wrapping_mul(cur).checked_div(max).ok_or(Stop::Declined("division by zero"))? + i.left;
        thumb = Extent::new(pos, i.top, len, i.height);
    } else {
        thumb = Extent::new(i.left, i.top, i.width, i.height);
    }
    set_part(w, this + scrollbar::THUMB, thumb)?;
    Ok(0)
}

/// CSWGuiListBox::SetExtent: the border gets the extent less the scroll bar's
/// width (on the left side or the right), the item area its inside; then the scroll bar, and
/// the items laid out again.
pub fn listbox_set_extent(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let e = w.rext(a(args, 0))?;
    w.wext(this + 4, e)?;
    let bar_w = w.ri32(this + listbox::SCROLLBAR + 0x0c)?;
    let mut b = Extent::new(e.left, e.top, e.width - bar_w, e.height);
    if w.r32(this + listbox::FLAGS)? & listbox::SCROLLBAR_LEFT != 0 {
        b.left += bar_w;
    }
    set_part(w, this + listbox::BORDER, b)?;
    let i = inner(w, this + listbox::BORDER)?;
    w.wext(this + listbox::INNER, i)?;
    w.tcall(F_LISTBOX_SET_BAR_EXTENT, this, &[bar_w as u32, 0])?;
    w.wbits(this + listbox::FLAGS, listbox::REMEASURE, listbox::REMEASURE)?;
    w.tcall(F_LISTBOX_ORGANIZE, this, &[])?;
    Ok(0)
}

/// CSWGuiListBox::SetScrollBarExtent: the scroll bar down one
/// side (as wide as asked, at most the list box), and the list box laid out again if asked.
pub fn listbox_set_bar_extent(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let e = w.rext(this + 4)?;
    if e.width == 0 {
        return Ok(0);
    }
    let width = if e.width < a(args, 0) as i32 { e.width } else { a(args, 0) as i32 };
    let left = if w.r32(this + listbox::FLAGS)? & listbox::SCROLLBAR_LEFT == 0 { e.left + e.width - width } else { e.left };
    set_part(w, this + listbox::SCROLLBAR, Extent::new(left, e.top, width, e.height))?;
    if a(args, 1) != 0 {
        w.vcall(this, 0x04, &[this + 4])?;
    }
    Ok(0)
}

/// CSWGuiListBox::SetScrollBarOnLeft.
pub fn listbox_bar_on_left(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let left = a(args, 0);
    if (w.r32(this + listbox::FLAGS)? >> 4) & 1 != left {
        w.wbits(this + listbox::FLAGS, listbox::SCROLLBAR_LEFT, (left & 1) << 4)?;
        let bar_w = w.r32(this + listbox::SCROLLBAR + 0x0c)?;
        w.tcall(F_LISTBOX_SET_BAR_EXTENT, this, &[bar_w, 1])?;
    }
    Ok(0)
}

// --- Initialize (screens building controls in code) -------------------------------------------------

/// CSWGuiLabel::Initialize (CSWGuiExtent *, CSWGuiTextParams *, CSWGuiBorderParams *
/// float alpha).
pub fn label_initialize(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let e = w.rext(a(args, 0))?;
    w.wext(this + 4, e)?;
    w.tcall(F_BORDER_INITIALIZE, this + label::BORDER, &[this + 4, a(args, 2)])?;
    let i = inner(w, this + label::BORDER)?;
    let at = w.scratch(16)?;
    w.wext(at, i)?;
    w.tcall(F_TEXT_INITIALIZE, this + label::TEXT, &[at, a(args, 1), a(args, 3)])?;
    Ok(0)
}

pub fn label_initialize_like(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let model = a(args, 1);
    w.vcall(this, 0x9c, &[a(args, 0), model + label::TEXT + text::PARAMS, model + label::BORDER + border::PARAMS, a(args, 2)])?;
    Ok(0)
}

/// CSWGuiButton::Initialize (CSWGuiExtent *, CSWGuiTextParams *, border params
/// highlight params).
pub fn button_initialize(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let e = w.rext(a(args, 0))?;
    w.wext(this + 4, e)?;
    w.tcall(F_BORDER_INITIALIZE, this + button::BORDER, &[this + 4, a(args, 2)])?;
    w.tcall(F_BORDER_INITIALIZE, this + button::HILIGHT, &[this + 4, a(args, 3)])?;
    let b = inner(w, this + button::BORDER)?;
    let h = inner(w, this + button::HILIGHT)?;
    let at = w.scratch(16)?;
    w.wext(at, rect::intersection(h, b))?;
    w.tcall(F_TEXT_INITIALIZE, this + button::TEXT, &[at, a(args, 1), 1f32.to_bits()])?;
    Ok(0)
}

/// CSWGuiButton::Initialize.
pub fn button_initialize_like(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let m = a(args, 1);
    w.vcall(this, 0x9c, &[a(args, 0), m + button::TEXT + text::PARAMS, m + button::BORDER + border::PARAMS, m + button::HILIGHT + border::PARAMS])?;
    Ok(0)
}

/// CSWGuiEditbox::Initialize.
pub fn editbox_initialize(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let e = w.rext(a(args, 0))?;
    w.wext(this + 4, e)?;
    w.tcall(F_BORDER_INITIALIZE, this + editbox::BORDER, &[this + 4, a(args, 2)])?;
    let i = inner(w, this + editbox::BORDER)?;
    let at = w.scratch(16)?;
    w.wext(at, i)?;
    w.tcall(F_TEXT_INITIALIZE, this + editbox::TEXT, &[at, a(args, 1), 1f32.to_bits()])?;
    Ok(0)
}

/// CSWGuiProgressBar::Initialize.
pub fn progress_initialize(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let e = w.rext(a(args, 0))?;
    w.wext(this + 4, e)?;
    w.tcall(F_BORDER_INITIALIZE, this + progress::BORDER, &[this + 4, a(args, 1)])?;
    w.tcall(F_BORDER_INITIALIZE, this + progress::PROGRESS, &[this + 4, a(args, 2)])?;
    w.vcall(this, 0x04, &[this + 4])?;
    Ok(0)
}

/// CSWGuiProgressBar::Initialize.
pub fn progress_initialize_like(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let m = a(args, 1);
    w.vcall(this, 0x9c, &[a(args, 0), m + progress::BORDER + border::PARAMS, m + progress::PROGRESS + border::PARAMS])?;
    Ok(0)
}

/// CSWGuiScrollBar::Initialize (CSWGuiExtent *, border params, CResRef *arrow
/// CResRef *thumb).
pub fn scrollbar_initialize(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let e = w.rext(a(args, 0))?;
    w.wext(this + 4, e)?;
    w.tcall(F_BORDER_INITIALIZE, this + scrollbar::BORDER, &[this + 4, a(args, 1)])?;
    let params = w.scratch(0x2c)?;
    let empty = w.scratch(16)?;
    let white = w.scratch(12)?;
    for i in 0..3 {
        w.wf32(white + 4 * i, 1.0)?;
    }
    w.tcall(F_IMAGE_PARAMS_CTOR, params, &[empty, 0, 0, 0, 0x12, 1f32.to_bits(), white])?;
    w.tcall(F_IMAGE_SET_IMAGE, params, &[a(args, 2), 0])?;
    w.tcall(F_IMAGE_INITIALIZE, this + scrollbar::DIR, &[this + 4, params])?;
    w.tcall(F_IMAGE_SET_IMAGE, params, &[a(args, 3), 0])?;
    w.tcall(F_IMAGE_INITIALIZE, this + scrollbar::THUMB, &[this + 4, params])?;
    w.vcall(this, 0x04, &[this + 4])?;
    Ok(0)
}

/// CSWGuiScrollBar::Initialize.
pub fn scrollbar_initialize_like(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let m = a(args, 1);
    w.vcall(this, 0x9c, &[a(args, 0), m + scrollbar::BORDER + border::PARAMS, m + scrollbar::DIR + image::PARAMS, m + scrollbar::THUMB + image::PARAMS])?;
    Ok(0)
}

/// CSWGuiSlider::Initialize (CSWGuiExtent *, border params, highlight params, CResRef
/// *thumb).
pub fn slider_initialize(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let e = w.rext(a(args, 0))?;
    w.wext(this + 4, e)?;
    w.tcall(F_BORDER_INITIALIZE, this + slider::BORDER, &[this + 4, a(args, 1)])?;
    w.tcall(F_BORDER_INITIALIZE, this + slider::HILIGHT, &[this + 4, a(args, 2)])?;
    let params = w.scratch(0x2c)?;
    let white = w.scratch(12)?;
    for i in 0..3 {
        w.wf32(white + 4 * i, 1.0)?;
    }
    w.tcall(F_IMAGE_PARAMS_CTOR, params, &[a(args, 3), 0, 0, 0, 0x12, 1f32.to_bits(), white])?;
    w.tcall(F_IMAGE_INITIALIZE, this + slider::THUMB, &[this + 4, params])?;
    w.vcall(this, 0x04, &[this + 4])?;
    Ok(0)
}

/// CSWGuiSlider::Initialize.
pub fn slider_initialize_like(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let m = a(args, 1);
    w.vcall(this, 0x9c, &[a(args, 0), m + slider::BORDER + border::PARAMS, m + slider::HILIGHT + border::PARAMS, m + slider::THUMB + image::PARAMS])?;
    Ok(0)
}

// --- Load ---------------------------------------------------------------------------------------------

/// The CExoString naming a part's struct, in scratch memory.
fn part_name(w: &mut dyn World, name: &[u8]) -> Res<u32> {
    let s = w.scratch(8)?;
    let text = super::draw::c_string(w, name)?;
    w.w32(s, text)?;
    w.w32(s + 4, name.len() as u32 + 1)?;
    Ok(s)
}

/// A part's Load (dispatch table of borders, images and texts: CResGFF *, CResStruct *
/// CExoString *name).
fn load_part(w: &mut dyn World, part: u32, gff: u32, sp: u32, name: &[u8]) -> Res<()> {
    let n = part_name(w, name)?;
    w.vcall(part, 0x10, &[gff, sp, n])?;
    Ok(())
}

/// CSWGuiLabel::Load: TEXT, BORDER, then CSWGuiControl::Load.
pub fn label_load(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (gff, sp) = (a(args, 0), a(args, 1));
    load_part(w, this + label::TEXT, gff, sp, b"TEXT")?;
    load_part(w, this + label::BORDER, gff, sp, b"BORDER")?;
    w.tcall(F_CONTROL_LOAD, this, &[gff, sp])?;
    Ok(0)
}

/// CSWGuiLabelHilight::Load: HILIGHT, then CSWGuiLabel::Load.
pub fn label_hilight_load(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (gff, sp) = (a(args, 0), a(args, 1));
    load_part(w, this + label::HILIGHT, gff, sp, b"HILIGHT")?;
    w.tcall(F_LABEL_LOAD, this, &[gff, sp])?;
    Ok(0)
}

/// CSWGuiButton::Load: BORDER, HILIGHT, TEXT, then CSWGuiNavigable::Load.
pub fn button_load(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (gff, sp) = (a(args, 0), a(args, 1));
    load_part(w, this + button::BORDER, gff, sp, b"BORDER")?;
    load_part(w, this + button::HILIGHT, gff, sp, b"HILIGHT")?;
    load_part(w, this + button::TEXT, gff, sp, b"TEXT")?;
    w.tcall(F_NAV_LOAD, this, &[gff, sp])?;
    Ok(0)
}

/// CSWGuiButtonToggle::Load: SELECTED, HILIGHTSELECTED, ISSELECTED (BYTE), then
/// CSWGuiButton::Load.
pub fn toggle_load(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (gff, sp) = (a(args, 0), a(args, 1));
    load_part(w, this + button::SELECTED, gff, sp, b"SELECTED")?;
    load_part(w, this + button::HILIGHT_SELECTED, gff, sp, b"HILIGHTSELECTED")?;
    let s = w.r32(sp)?;
    let selected = w.gff_scalar(gff, s, b"ISSELECTED", BYTE)?.unwrap_or(0);
    w.wbits(this + button::TOGGLE_FLAGS, 1, selected & 1)?;
    w.tcall(F_BUTTON_LOAD, this, &[gff, sp])?;
    Ok(0)
}

/// CSWGuiSlider::Load: BORDER, HILIGHT, THUMB, MAXVALUE, CURVALUE, then
/// CSWGuiNavigable::Load.
pub fn slider_load(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (gff, sp) = (a(args, 0), a(args, 1));
    load_part(w, this + slider::BORDER, gff, sp, b"BORDER")?;
    load_part(w, this + slider::HILIGHT, gff, sp, b"HILIGHT")?;
    load_part(w, this + slider::THUMB, gff, sp, b"THUMB")?;
    let s = w.r32(sp)?;
    let max = w.gff_scalar(gff, s, b"MAXVALUE", INT)?.unwrap_or(0);
    w.tcall(F_SLIDER_SET_MAX, this, &[max])?;
    let cur = w.gff_scalar(gff, s, b"CURVALUE", INT)?.unwrap_or(0);
    w.tcall(F_SLIDER_SET_CUR, this, &[cur])?;
    w.tcall(F_NAV_LOAD, this, &[gff, sp])?;
    Ok(0)
}

/// CSWGuiProgressBar::Load: BORDER, PROGRESS, MAXVALUE, CURVALUE, STARTFROMLEFT
/// (BYTE, default 1), then CSWGuiControl::Load.
pub fn progress_load(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (gff, sp) = (a(args, 0), a(args, 1));
    load_part(w, this + progress::BORDER, gff, sp, b"BORDER")?;
    load_part(w, this + progress::PROGRESS, gff, sp, b"PROGRESS")?;
    let s = w.r32(sp)?;
    let max = w.gff_scalar(gff, s, b"MAXVALUE", INT)?.unwrap_or(0);
    w.tcall(F_PROGRESS_SET_MAX, this, &[max])?;
    let cur = w.gff_scalar(gff, s, b"CURVALUE", INT)?.unwrap_or(0);
    w.tcall(F_PROGRESS_SET_CUR, this, &[cur])?;
    let left = w.gff_scalar(gff, s, b"STARTFROMLEFT", BYTE)?.unwrap_or(1) & 0xff;
    w.tcall(F_PROGRESS_SET_FROM_LEFT, this, &[left])?;
    w.tcall(F_CONTROL_LOAD, this, &[gff, sp])?;
    Ok(0)
}

/// CSWGuiScrollBar::Load: BORDER, DIR, THUMB, MAXVALUE, CURVALUE, VISIBLEVALUE
/// DRAWMODE (BYTE), then CSWGuiControl::Load.
pub fn scrollbar_load(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (gff, sp) = (a(args, 0), a(args, 1));
    load_part(w, this + scrollbar::BORDER, gff, sp, b"BORDER")?;
    load_part(w, this + scrollbar::DIR, gff, sp, b"DIR")?;
    load_part(w, this + scrollbar::THUMB, gff, sp, b"THUMB")?;
    let s = w.r32(sp)?;
    let max = w.gff_scalar(gff, s, b"MAXVALUE", INT)?.unwrap_or(0);
    w.tcall(F_SCROLLBAR_SET_MAX, this, &[max, 0])?;
    let cur = w.gff_scalar(gff, s, b"CURVALUE", INT)?.unwrap_or(0);
    w.tcall(F_SCROLLBAR_SET_CUR, this, &[cur])?;
    let visible = w.gff_scalar(gff, s, b"VISIBLEVALUE", INT)?.unwrap_or(0);
    w.tcall(F_SCROLLBAR_SET_VISIBLE, this, &[visible])?;
    let mode = w.gff_scalar(gff, s, b"DRAWMODE", BYTE)?.unwrap_or(0);
    w.wbits(this + scrollbar::FLAGS, 1, mode & 1)?;
    w.tcall(F_CONTROL_LOAD, this, &[gff, sp])?;
    Ok(0)
}

/// CSWGuiListBox::Load: BORDER, the SCROLLBAR control, LEFTSCROLLBAR (BYTE
/// default 1), PADDING, COLOR (default black), LOOPING; CSWGuiNavigable::Load; PROTOITEM.
pub fn listbox_load(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (gff, sp) = (a(args, 0), a(args, 1));
    load_part(w, this + listbox::BORDER, gff, sp, b"BORDER")?;
    let n = part_name(w, b"SCROLLBAR")?;
    w.tcall(F_CONTROL_LOAD_NAMED, this + listbox::SCROLLBAR, &[this, gff, sp, n])?;
    let s = w.r32(sp)?;
    let left = w.gff_scalar(gff, s, b"LEFTSCROLLBAR", BYTE)?.unwrap_or(1) & 0xff;
    w.tcall(F_LISTBOX_BAR_ON_LEFT, this, &[left])?;
    let padding = w.gff_scalar(gff, s, b"PADDING", INT)?.unwrap_or(0);
    w.tcall(F_LISTBOX_SET_PADDING, this, &[padding])?;
    let colour = w.gff_vector(gff, s, b"COLOR")?.unwrap_or([0; 3]);
    for (i, c) in colour.iter().enumerate() {
        w.w32(this + listbox::COLOR + 4 * i as u32, *c)?;
    }
    let looping = w.gff_scalar(gff, s, b"LOOPING", BYTE)?.unwrap_or(0);
    w.wbits(this + listbox::FLAGS, listbox::LOOPING, (looping & 1) << 6)?;
    w.tcall(F_NAV_LOAD, this, &[gff, sp])?;
    w.tcall(F_LISTBOX_LOAD_PROTO, this, &[gff, sp])?;
    Ok(0)
}

/// CSWGuiListBox::LoadProtoItem: PROTOITEM's CONTROLTYPE (4 label, 5 label with a
/// highlight, 6 button, 7 toggle, 8 slider) made and loaded from it.
pub fn listbox_load_proto(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (gff, sp) = (a(args, 0), a(args, 1));
    let s = w.r32(sp)?;
    let Some(p) = w.gff_struct(gff, s, b"PROTOITEM")? else { return Ok(0) };
    let kind = w.gff_scalar(gff, p, b"CONTROLTYPE", INT)?.unwrap_or(0);
    w.wbits(this + listbox::FLAGS, 0xf << listbox::PROTO_TYPE_SHIFT, (kind & 0xf) << listbox::PROTO_TYPE_SHIFT)?;
    let made = match (w.r32(this + listbox::FLAGS)? >> listbox::PROTO_TYPE_SHIFT) & 0xf {
        4 => Some((label::SIZE, F_LABEL_CTOR)),
        5 => Some((label::HILIGHT_SIZE, 0)),
        6 => Some((button::SIZE, F_BUTTON_CTOR)),
        7 => Some((button::TOGGLE_SIZE, F_TOGGLE_CTOR)),
        8 => Some((slider::SIZE, F_SLIDER_CTOR)),
        _ => None,
    };
    if let Some((size, ctor)) = made {
        let at = w.ccall(addr::OPERATOR_NEW, &[size])?;
        let proto = if at == 0 {
            0
        } else if ctor == 0 {
            label_hilight_ctor(w, at)?
        } else {
            w.tcall(ctor, at, &[])?
        };
        w.w32(this + listbox::PROTO, proto)?;
    }
    let proto = w.r32(this + listbox::PROTO)?;
    if proto != 0 {
        let n = part_name(w, b"PROTOITEM")?;
        w.tcall(F_CONTROL_LOAD_NAMED, proto, &[this, gff, sp, n])?;
    }
    Ok(0)
}

/// CSWGuiEditbox::Load: TEXT, BORDER, then CSWGuiControl::Load.
pub fn editbox_load(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (gff, sp) = (a(args, 0), a(args, 1));
    load_part(w, this + editbox::TEXT, gff, sp, b"TEXT")?;
    load_part(w, this + editbox::BORDER, gff, sp, b"BORDER")?;
    w.tcall(F_CONTROL_LOAD, this, &[gff, sp])?;
    Ok(0)
}

// --- State setters ----------------------------------------------------------------------------------

/// CSWGuiLabel::SetEnabled and CSWGuiEditbox::SetEnabled: the text
/// greys out or gets its colour back.
fn grey_text(w: &mut dyn World, this: u32, params: u32, enabled: u32) -> Res<u32> {
    w.tcall(F_CONTROL_SET_ENABLED, this, &[enabled])?;
    if enabled == 0 {
        w.tcall(F_TEXT_SET_COLOR, params, &[addr::DISABLED_COLOR])?;
    } else {
        w.tcall(F_TEXT_RESTORE_COLOR, params, &[])?;
    }
    Ok(0)
}

pub fn label_set_enabled(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    grey_text(w, this, this + label::TEXT + text::PARAMS, a(args, 0))
}

pub fn editbox_set_enabled(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    grey_text(w, this, this + editbox::TEXT + text::PARAMS, a(args, 0))
}

pub fn button_set_enabled(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let enabled = a(args, 0);
    w.tcall(F_CONTROL_SET_ENABLED, this, &[enabled])?;
    if enabled == 0 {
        w.tcall(F_TEXT_SET_COLOR, this + button::TEXT + text::PARAMS, &[addr::DISABLED_COLOR])?;
        w.vcall(this, 0x40, &[0])?;
    } else {
        w.tcall(F_TEXT_RESTORE_COLOR, this + button::TEXT + text::PARAMS, &[])?;
    }
    Ok(0)
}

fn highlight_text(w: &mut dyn World, this: u32, params: u32, on: u32) -> Res<u32> {
    w.wbits(this + control::FLAGS, control::ACTIVE, on)?;
    if on == 0 {
        w.wbits(params + text::P_FLAGS, 0x40, 0)?;
        w.tcall(F_TEXT_RESTORE_COLOR, params, &[])?;
    } else {
        w.wbits(params + text::P_FLAGS, 0x40, 0x40)?;
        w.tcall(F_TEXT_SET_COLOR, params, &[addr::HIGHLIGHT_COLOR])?;
    }
    Ok(0)
}

pub fn button_set_active(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    highlight_text(w, this, this + button::TEXT + text::PARAMS, a(args, 0))
}

pub fn label_hilight_set_active(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    highlight_text(w, this, this + label::TEXT + text::PARAMS, a(args, 0))
}

/// ReSetFont of labels, buttons and edit boxes: the text's font
/// name worked out again.
pub fn label_reset_font(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    w.tcall(F_TEXT_SET_FONT_RENAME, this + label::TEXT + text::PARAMS, &[])?;
    Ok(0)
}
pub fn button_reset_font(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    w.tcall(F_TEXT_SET_FONT_RENAME, this + button::TEXT + text::PARAMS, &[])?;
    Ok(0)
}
pub fn editbox_reset_font(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    w.tcall(F_TEXT_SET_FONT_RENAME, this + editbox::TEXT + text::PARAMS, &[])?;
    Ok(0)
}

pub fn listbox_reset_font(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let n = w.ri32(this + listbox::ITEM_COUNT)?;
    for i in 0..n.max(0) {
        let item = w.elem(this + listbox::ITEMS, i)?;
        w.vcall(item, 0x8c, &[])?;
    }
    let proto = w.r32(this + listbox::PROTO)?;
    if proto != 0 {
        w.vcall(proto, 0x8c, &[])?;
    }
    Ok(0)
}

/// CSWGuiButtonToggle::HandleInputEvent: its event flips the selection; then the
/// button's.
pub fn toggle_handle_input(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (event, down) = (a(args, 0), a(args, 1));
    if down != 0 && event == w.r32(this + button::TOGGLE_EVENT)? {
        let f = w.r32(this + button::TOGGLE_FLAGS)?;
        w.wbits(this + button::TOGGLE_FLAGS, 1, (f & 1 == 0) as u32)?;
    }
    w.tcall(F_BUTTON_HANDLE_INPUT, this, &[event, down])?;
    Ok(0)
}

/// CSWGuiButton::HandleInputEvent: a click (0x27) plays its click sound if its panel
/// (or its list box's panel) has an active control; then the navigable's.
pub fn button_handle_input(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (event, down) = (a(args, 0), a(args, 1));
    if down != 0 && event == 0x27 && panel_has_active(w, this)? {
        let manager = w.r32(addr::MANAGER)?;
        let sound = w.r8(this + control::CLICK_SOUND)? as u32;
        w.tcall(super::core::F_PLAY_GUI_SOUND, manager, &[sound])?;
    }
    w.tcall(F_NAV_HANDLE_INPUT, this, &[event, down])?;
    Ok(0)
}

/// Whether the panel holding a control (directly, or through its list box) has an active
/// control.
fn panel_has_active(w: &mut dyn World, this: u32) -> Res<bool> {
    let parent = w.r32(this + control::PARENT)?;
    if parent == 0 {
        return Ok(false);
    }
    let mut active = 0;
    if w.vcall(parent, 0x28, &[])? == 0 {
        if w.vcall(parent, 0x2c, &[])? != 0 {
            let list = w.vcall(parent, 0x2c, &[])?;
            let up = w.r32(list + control::PARENT)?;
            let panel = w.vcall(up, 0x28, &[])?;
            active = w.r32(panel + crate::obj::panel::ACTIVE)?;
        }
    } else {
        let panel = w.vcall(parent, 0x28, &[])?;
        active = w.r32(panel + crate::obj::panel::ACTIVE)?;
    }
    Ok(active != 0)
}

// --- Slider ---------------------------------------------------------------------------------------

/// CSWGuiSlider::SetMaxValue: a new, non-negative maximum, then the layout.
pub fn slider_set_max(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let v = a(args, 0) as i32;
    if w.ri32(this + slider::MAX)? != v && v >= 0 {
        w.wi32(this + slider::MAX, v)?;
        w.vcall(this, 0x04, &[this + 4])?;
    }
    Ok(0)
}

/// CSWGuiSlider::SetCurValue: clamped to 0..=max, then the layout.
pub fn slider_set_cur(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let mut v = a(args, 0) as i32;
    if v < 0 {
        v = 0;
    } else {
        let max = w.ri32(this + slider::MAX)?;
        if max < v {
            v = max;
        }
    }
    w.wi32(this + slider::CUR, v)?;
    w.vcall(this, 0x04, &[this + 4])?;
    Ok(0)
}

/// (x, y in the panel): which part of a slider a point is on: 1 the thumb, 2
/// the track before it, 3 after it, 0 none.
pub fn slider_hit_part(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (x, y) = (a(args, 0) as i32, a(args, 1) as i32);
    let t = w.rext(this + slider::THUMB + 4)?;
    let i = inner(w, this + slider::BORDER)?;
    let e = w.rext(this + 4)?;
    let part = if e.width < e.height {
        if !(y < t.top || t.top + t.height < y || x < t.left || t.left + t.width < x) {
            1
        } else if i.top < y && y < t.top && i.left < x && x < i.left + i.width {
            2
        } else if t.top + t.height < y && y < i.top + i.height && i.left < x && x < i.left + i.width {
            3
        } else {
            0
        }
    } else if !(x < t.left || t.left + t.width < x || y < t.top || t.top + t.height < y) {
        1
    } else if i.left < x && x < t.left && i.top < y && y < i.top + i.height {
        2
    } else if t.left + t.width < x && x < i.left + i.width && i.top < y && y < i.top + i.height {
        3
    } else {
        0
    };
    Ok(part)
}

/// CSWGuiSlider::HandleMouseCapturedMovement: while the left button
/// holds the thumb, the value follows the mouse along the bar.
pub fn slider_drag(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let manager = w.r32(addr::MANAGER)?;
    if w.r32(manager + crate::obj::manager::CAPTURE_KIND)? & 1 == 0 || w.ri32(this + slider::PART)? != 1 {
        return Ok(1);
    }
    let parent = w.r32(this + control::PARENT)?;
    let (px, py) = (w.scratch(4)?, w.scratch(4)?);
    w.tcall(super::core::F_PANEL_LOCAL_MOUSE, parent, &[px, py])?;
    let (x, y) = (w.ri32(px)?, w.ri32(py)?);
    let e = w.rext(this + 4)?;
    let max = w.ri32(this + slider::MAX)?;
    let v = if e.width < e.height {
        let d = y - e.top;
        if d < 0 {
            0
        } else if e.height < d {
            max
        } else {
            d.wrapping_mul(max).checked_div(e.height).ok_or(Stop::Declined("division by zero"))?
        }
    } else {
        let d = x - e.left;
        if d < 0 {
            0
        } else if e.width < d {
            max
        } else {
            d.wrapping_mul(max).checked_div(e.width).ok_or(Stop::Declined("division by zero"))?
        }
    };
    w.tcall(F_SLIDER_SET_CUR, this, &[v as u32])?;
    Ok(1)
}

// --- Progress bar --------------------------------------------------------------------------------

/// CSWGuiProgressBar::SetMaxValue.
pub fn progress_set_max(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let v = a(args, 0) as i32;
    if w.ri32(this + progress::MAX)? != v && v >= 0 {
        w.wi32(this + progress::MAX, v)?;
        w.vcall(this, 0x04, &[this + 4])?;
    }
    Ok(0)
}

/// CSWGuiProgressBar::SetCurValue: clamped; the layout only on a change.
pub fn progress_set_cur(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let mut v = a(args, 0) as i32;
    if v < 0 {
        v = 0;
    } else {
        let max = w.ri32(this + progress::MAX)?;
        if max < v {
            v = max;
        }
    }
    if w.ri32(this + progress::CUR)? != v {
        w.wi32(this + progress::CUR, v)?;
        w.vcall(this, 0x04, &[this + 4])?;
    }
    Ok(0)
}

/// CSWGuiProgressBar::SetStartFromLeft.
pub fn progress_set_from_left(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let v = a(args, 0);
    if w.r32(this + progress::FLAGS)? & 1 != v {
        w.wbits(this + progress::FLAGS, 1, v)?;
        w.vcall(this, 0x04, &[this + 4])?;
    }
    Ok(0)
}

// --- Scroll bar -----------------------------------------------------------------------------------

/// CSWGuiScrollBar::CanScrollUp.
pub fn scrollbar_can_up(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let (max, cur, visible) = (w.ri32(this + scrollbar::MAX)?, w.ri32(this + scrollbar::CUR)?, w.ri32(this + scrollbar::VISIBLE)?);
    Ok((visible < max && cur > 0) as u32)
}

/// CSWGuiScrollBar::CanScrollDown.
pub fn scrollbar_can_down(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let (max, cur, visible) = (w.ri32(this + scrollbar::MAX)?, w.ri32(this + scrollbar::CUR)?, w.ri32(this + scrollbar::VISIBLE)?);
    let mut end = max;
    if (w.r32(this + scrollbar::FLAGS)? >> 1) & 1 == 0 && visible < 2 && cur != max {
        end += 1;
    }
    Ok((visible < max && cur.wrapping_add(visible) < end) as u32)
}

/// CSWGuiScrollBar::setMaxValue: a new, non-negative
/// maximum, then the layout.
pub fn scrollbar_set_max(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let v = a(args, 0) as i32;
    if w.ri32(this + scrollbar::MAX)? != v && v >= 0 {
        w.wi32(this + scrollbar::MAX, v)?;
        w.wbits(this + scrollbar::FLAGS, 2, (a(args, 1) & 1) << 1)?;
        w.vcall(this, 0x04, &[this + 4])?;
    }
    Ok(0)
}

/// CSWGuiScrollBar::setCurValue: clamped, then the layout.
pub fn scrollbar_set_cur(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let mut v = a(args, 0) as i32;
    if v < 0 {
        v = 0;
    } else {
        let max = w.ri32(this + scrollbar::MAX)?;
        if max < v {
            v = max;
        }
    }
    w.wi32(this + scrollbar::CUR, v)?;
    w.vcall(this, 0x04, &[this + 4])?;
    Ok(0)
}

/// CSWGuiScrollBar::setVisibleValue: 1 for a negative value (or 0 with a maximum).
pub fn scrollbar_set_visible(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let v = a(args, 0) as i32;
    if w.ri32(this + scrollbar::VISIBLE)? != v {
        let max = w.ri32(this + scrollbar::MAX)?;
        let set = if v < 0 || (v == 0 && max != 0) { 1 } else { v };
        w.wi32(this + scrollbar::VISIBLE, set)?;
    }
    w.vcall(this, 0x04, &[this + 4])?;
    Ok(0)
}

/// CSWGuiScrollBar::HitCheckScrollbar: 1 the first arrow, 2 the
/// second, 3 the thumb, 4 the track before it, 5 after it, 0 none.
pub fn scrollbar_hit(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (x, y) = (a(args, 0) as i32, a(args, 1) as i32);
    let arrow = w.rext(this + scrollbar::DIR + 4)?;
    let e = w.rext(this + 4)?;
    let t = w.rext(this + scrollbar::THUMB + 4)?;
    let i = inner(w, this + scrollbar::BORDER)?;
    let (aw, ah) = (arrow.width, arrow.height);
    let part = if e.width < e.height {
        if !(y < t.top || t.top + t.height < y || x < t.left || t.left + t.width < x) {
            3
        } else if e.top < y && y <= e.top + ah && e.left < x && x < e.left + e.width {
            1
        } else if !(y < e.top + e.height - ah || e.top + e.height <= y || x <= e.left || e.left + e.width <= x) {
            2
        } else if e.top + ah < y && y < t.top && i.left < x && x < i.left + i.width {
            4
        } else if t.top + t.height < y && y < e.top + e.height - ah && i.left < x && x < i.left + i.width {
            5
        } else {
            0
        }
    } else if e.left < x && x <= e.left + e.width + aw && e.top < y && y < e.top + e.height {
        1
    } else if !(x < e.left + e.width - aw || e.left + e.width <= x || y <= e.top || e.top + e.height <= y) {
        2
    } else if !(x < t.left || t.left + t.width < x || y < t.top || t.top + t.height < y) {
        3
    } else if e.left + aw < x && x < t.left && i.top < y && y < i.top + i.height {
        4
    } else if t.left + t.width < x && x < e.left + e.width - aw && i.top < y && y < i.top + i.height {
        5
    } else {
        0
    };
    Ok(part)
}

// --- List box -------------------------------------------------------------------------------------

/// The list box's i16 fields.
pub(crate) fn i16_at(w: &mut dyn World, at: u32) -> Res<i32> {
    Ok(w.ri16(at)? as i32)
}

pub(crate) fn set_i16(w: &mut dyn World, at: u32, v: i32) -> Res<()> {
    w.w16(at, v as u16)
}

pub(crate) fn item(w: &mut dyn World, this: u32, i: i32) -> Res<u32> {
    let data = w.r32(this + listbox::ITEMS)?;
    w.r32(data.wrapping_add((i as u32).wrapping_mul(4)))
}

/// The scroll bar's setters, by address.
fn bar(w: &mut dyn World, this: u32, f: u32, args: &[u32]) -> Res<()> {
    w.tcall(f, this + listbox::SCROLLBAR, args)?;
    Ok(())
}

/// : one item taller than the item area (a long text scrolled by lines).
pub fn listbox_text_mode(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let h = w.ri32(this + listbox::INNER_HEIGHT)?;
    let padding = w.r8(this + listbox::PADDING)? as i32;
    let tall = h < padding.wrapping_add(w.ri32(this + listbox::ITEM_HEIGHT)?);
    let n = w.ri32(this + listbox::ITEM_COUNT)?;
    Ok((tall && n > 0 && w.r32(this + listbox::FLAGS)? & listbox::UNEQUAL == 0) as u32)
}

/// : the last text line that can be at the top (1 without an item area).
pub fn listbox_last_line(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let h = w.ri32(this + listbox::INNER_HEIGHT)?;
    if h == 0 {
        return Ok(1);
    }
    let item_h = w.ri32(this + listbox::ITEM_HEIGHT)?;
    let lines = w.rf32(this + listbox::LINES)? as f64;
    let a1 = ftol(item_h as f64 * lines / h as f64 + 0.9998999834060669);
    let a2 = ftol(lines);
    Ok(a1.wrapping_sub(a2).wrapping_add(1) as u32)
}

/// : places the one tall text item for the current line, and the scroll bar.
pub fn listbox_place_text(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let item_h = w.ri32(this + listbox::ITEM_HEIGHT)?;
    let padding = w.r8(this + listbox::PADDING)? as i32;
    let width = w.ri32(this + listbox::INNER_WIDTH)? - padding * 2;
    let last = w.tcall(F_LISTBOX_LAST_LINE, this, &[])? as i32;
    let line = i16_at(w, this + listbox::LINE)?;
    let inner_h = w.ri32(this + listbox::INNER_HEIGHT)?;
    let lines = w.rf32(this + listbox::LINES)? as f64;
    let top;
    if line == last {
        top = inner_h - item_h - padding;
        bar(w, this, F_SCROLLBAR_SET_CUR, &[item_h as u32])?;
    } else {
        top = ftol(((line - 1).wrapping_mul(inner_h.wrapping_neg())) as f64 / lines) + padding;
        if line == 1 {
            bar(w, this, F_SCROLLBAR_SET_CUR, &[0])?;
        } else {
            let share = ((line - 1) as f64 / (last - 1) as f64) as f32;
            let v = ftol((item_h - inner_h) as f64 * share as f64);
            bar(w, this, F_SCROLLBAR_SET_CUR, &[v as u32])?;
        }
    }
    let first = item(w, this, 0)?;
    set_part(w, first, Extent::new(padding, top, width, item_h))?;
    Ok(0)
}

/// CSWGuiListBox::OrganizeControls: lays the items out one under another, equal
/// height (the tallest item's, measured again when flagged), scrolled to the top item, the
/// leftover pixels shared out among the visible ones; or hands over to the text mode or
/// OrganizeUnequal.
pub fn listbox_organize(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let n = w.ri32(this + listbox::ITEM_COUNT)?;
    let flags = w.r32(this + listbox::FLAGS)?;
    if n == 0 {
        if flags & listbox::REMEASURE != 0 {
            bar(w, this, F_SCROLLBAR_SET_MAX, &[1, 0])?;
            bar(w, this, F_SCROLLBAR_SET_CUR, &[1])?;
            bar(w, this, F_SCROLLBAR_SET_VISIBLE, &[1])?;
            w.wbits(this + listbox::FLAGS, listbox::REMEASURE, 0)?;
        }
        return Ok(0);
    }
    if flags & listbox::UNEQUAL != 0 {
        w.tcall(F_LISTBOX_ORGANIZE_UNEQUAL, this, &[])?;
        return Ok(0);
    }
    let padding = w.r8(this + listbox::PADDING)? as i32;
    let mut step = padding.wrapping_add(w.ri32(this + listbox::ITEM_HEIGHT)?);
    let no_selection = (w.r32(this + listbox::FLAGS)? >> 9) & 1;
    if flags & listbox::REMEASURE != 0 {
        w.w32(this + listbox::ITEM_HEIGHT, 0)?;
        for i in 0..n {
            let it = item(w, this, i)?;
            let saved = w.r32(this + listbox::ITEM_EXTENTS)?.wrapping_add((i as u32).wrapping_mul(16));
            w.vcall(it, 0x04, &[saved])?;
            let h = w.vcall(it, 0x34, &[])? as i32;
            if w.ri32(this + listbox::ITEM_HEIGHT)? < h {
                w.wi32(this + listbox::ITEM_HEIGHT, h)?;
            }
        }
        set_i16(w, this + listbox::TOP, 0)?;
        let item_h = w.ri32(this + listbox::ITEM_HEIGHT)?;
        if item_h == 0 {
            bar(w, this, F_SCROLLBAR_SET_MAX, &[1, 0])?;
            bar(w, this, F_SCROLLBAR_SET_CUR, &[1])?;
            bar(w, this, F_SCROLLBAR_SET_VISIBLE, &[1])?;
            return Ok(0);
        }
        step = padding.wrapping_add(item_h);
        let inner_h = w.ri32(this + listbox::INNER_HEIGHT)?;
        set_i16(w, this + listbox::VISIBLE, inner_h.checked_div(step).ok_or(Stop::Declined("division by zero"))?)?;
        let visible = i16_at(w, this + listbox::VISIBLE)?;
        if visible == 0 {
            bar(w, this, F_SCROLLBAR_SET_MAX, &[(item_h - inner_h + 1) as u32, no_selection])?;
            bar(w, this, F_SCROLLBAR_SET_VISIBLE, &[inner_h as u32])?;
        } else if no_selection == 0 {
            let positions = (n - visible + 1).max(1);
            bar(w, this, F_SCROLLBAR_SET_MAX, &[positions as u32, no_selection])?;
            bar(w, this, F_SCROLLBAR_SET_VISIBLE, &[visible.min(n) as u32])?;
        } else {
            let positions = (n - visible + 1).max(1);
            bar(w, this, F_SCROLLBAR_SET_MAX, &[positions as u32, no_selection])?;
            bar(w, this, F_SCROLLBAR_SET_VISIBLE, &[1])?;
        }
        if w.tcall(F_LISTBOX_TEXT_MODE, this, &[])? != 0 {
            let first = item(w, this, 0)?;
            let lbl = w.vcall(first, 0x50, &[])?;
            if lbl != 0 {
                let h = w.tcall(F_TEXT_LINE_HEIGHT, lbl + label::TEXT, &[])? as i32;
                if h != 0 {
                    let inner_h = w.ri32(this + listbox::INNER_HEIGHT)?;
                    w.wf32(this + listbox::LINES, (inner_h as f64 / h as f64) as f32)?;
                }
            }
        }
        w.wbits(this + listbox::FLAGS, listbox::REMEASURE, 0)?;
    }
    if w.tcall(F_LISTBOX_TEXT_MODE, this, &[])? != 0 {
        w.tcall(F_LISTBOX_PLACE_TEXT, this, &[])?;
        return Ok(0);
    }
    let selected = i16_at(w, this + listbox::SELECTED)?;
    let mut top = i16_at(w, this + listbox::TOP)?;
    let visible = i16_at(w, this + listbox::VISIBLE)?;
    if w.r32(this + listbox::FLAGS)? & listbox::KEEP_SELECTED_SHOWN != 0 && selected != -1 && (selected < top || top + visible <= selected) {
        top = if selected < top { selected } else { (selected - visible + 1).max(0) };
        set_i16(w, this + listbox::TOP, top)?;
        top = i16_at(w, this + listbox::TOP)?;
    }
    bar(w, this, F_SCROLLBAR_SET_CUR, &[top as u32])?;
    let inner_h = w.ri32(this + listbox::INNER_HEIGHT)?;
    let mut spare = inner_h - padding - visible.wrapping_mul(step);
    let extra = spare.checked_div(visible).ok_or(Stop::Declined("division by zero"))?;
    spare -= visible.wrapping_mul(extra);
    let item_h = w.ri32(this + listbox::ITEM_HEIGHT)?;
    let width = w.ri32(this + listbox::INNER_WIDTH)? - padding * 2;
    let mut y = top.wrapping_mul(step.wrapping_neg()).wrapping_add(padding);
    for i in 0..top {
        let it = item(w, this, i)?;
        set_part(w, it, Extent::new(padding, y, width, item_h))?;
        y = y.wrapping_add(step);
    }
    let end = if top + visible < n { top + visible } else { n };
    let shown_h = item_h.wrapping_add(extra);
    for i in top..end {
        let at_y = y;
        let mut h = shown_h;
        if spare != 0 {
            y += 1;
            h = shown_h + 1;
            spare -= 1;
        }
        let it = item(w, this, i)?;
        set_part(w, it, Extent::new(padding, at_y, width, h))?;
        y = padding.wrapping_add(shown_h).wrapping_add(y);
    }
    for i in (top + visible)..n {
        let it = item(w, this, i)?;
        set_part(w, it, Extent::new(padding, y, width, item_h))?;
        y = y.wrapping_add(step);
    }
    Ok(0)
}

/// CSWGuiListBox::OrganizeUnequal: items of their own heights, laid out from the
/// top item down (or from the bottom one up), the shown range found again.
pub fn listbox_organize_unequal(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let n = w.ri32(this + listbox::ITEM_COUNT)?;
    let padding = w.r8(this + listbox::PADDING)? as i32;
    if w.r32(this + listbox::FLAGS)? & listbox::REMEASURE != 0 {
        if n == 1 {
            let first = item(w, this, 0)?;
            let h = w.vcall(first, 0x34, &[])?;
            w.w32(this + listbox::ITEM_HEIGHT, h)?;
        } else {
            w.w32(this + listbox::ITEM_HEIGHT, 0)?;
            for i in 0..n - 1 {
                let it = item(w, this, i)?;
                let h = w.vcall(it, 0x34, &[])? as i32;
                if w.ri32(this + listbox::ITEM_HEIGHT)? < h {
                    w.wi32(this + listbox::ITEM_HEIGHT, h)?;
                }
            }
        }
        set_i16(w, this + listbox::TOP, 0)?;
        set_i16(w, this + listbox::BOTTOM, -1)?;
        w.wbits(this + listbox::FLAGS, listbox::FROM_TOP, listbox::FROM_TOP)?;
        if w.r32(this + listbox::ITEM_HEIGHT)? == 0 {
            return Ok(0);
        }
        w.wbits(this + listbox::FLAGS, listbox::REMEASURE, 0)?;
    }
    let selected = i16_at(w, this + listbox::SELECTED)?;
    if w.r32(this + listbox::FLAGS)? & listbox::KEEP_SELECTED_SHOWN != 0 && selected != -1 {
        let top = i16_at(w, this + listbox::TOP)?;
        if top == -1 || top <= selected {
            let bottom = i16_at(w, this + listbox::BOTTOM)?;
            if bottom != -1 && bottom < selected {
                set_i16(w, this + listbox::TOP, -1)?;
                set_i16(w, this + listbox::BOTTOM, selected)?;
                w.wbits(this + listbox::FLAGS, listbox::FROM_TOP, 0)?;
            }
        } else {
            set_i16(w, this + listbox::TOP, selected)?;
            set_i16(w, this + listbox::BOTTOM, -1)?;
            w.wbits(this + listbox::FLAGS, listbox::FROM_TOP, listbox::FROM_TOP)?;
        }
    }
    let width = w.ri32(this + listbox::INNER_WIDTH)? - padding * 2;
    let from_top = w.r32(this + listbox::FLAGS)? & listbox::FROM_TOP != 0;
    let anchor;
    let mut y;
    if from_top {
        anchor = i16_at(w, this + listbox::TOP)?;
        y = padding;
    } else {
        anchor = i16_at(w, this + listbox::BOTTOM)?;
        let it = item(w, this, anchor)?;
        let h = w.ri32(it + 0x10)?;
        y = w.ri32(this + listbox::INNER_HEIGHT)? - (h + padding);
    }
    let it = item(w, this, anchor)?;
    let h = w.ri32(it + 0x10)?;
    set_part(w, it, Extent::new(padding, y, width, h))?;
    let mut i = anchor - 1;
    while i >= 0 {
        let it = item(w, this, i)?;
        let h = w.ri32(it + 0x10)?;
        y -= padding + h;
        set_part(w, it, Extent::new(padding, y, width, h))?;
        i -= 1;
    }
    let it = item(w, this, anchor)?;
    let mut y = w.ri32(it + 8)? + w.ri32(it + 0x10)? + padding;
    let mut i = anchor + 1;
    while i < n {
        let it = item(w, this, i)?;
        let h = w.ri32(it + 0x10)?;
        let at = y;
        y = padding + h + y;
        set_part(w, it, Extent::new(padding, at, width, h))?;
        i += 1;
    }
    let inner_h = w.ri32(this + listbox::INNER_HEIGHT)?;
    if !from_top {
        let bottom = i16_at(w, this + listbox::BOTTOM)?;
        let mut k = bottom - 1;
        let mut found = None;
        while k >= 0 {
            let it = item(w, this, k)?;
            if w.ri32(it + 8)? < 0 {
                found = Some(k);
                break;
            }
            k -= 1;
        }
        if let Some(k) = found {
            set_i16(w, this + listbox::TOP, k + 1)?;
        }
        if i16_at(w, this + listbox::TOP)? == -1 {
            set_i16(w, this + listbox::TOP, 0)?;
        }
        w.wbits(this + listbox::FLAGS, listbox::FROM_TOP, listbox::FROM_TOP)?;
    } else {
        let top = i16_at(w, this + listbox::TOP)?;
        let mut k = top + 1;
        let mut all = true;
        while k < n {
            let it = item(w, this, k)?;
            if inner_h < w.ri32(it + 8)? + w.ri32(it + 0x10)? {
                set_i16(w, this + listbox::BOTTOM, k - 1)?;
                all = false;
                break;
            }
            k += 1;
        }
        if i16_at(w, this + listbox::BOTTOM)? == -1 || all {
            set_i16(w, this + listbox::BOTTOM, n - 1)?;
        }
    }
    let (top, bottom) = (i16_at(w, this + listbox::TOP)?, i16_at(w, this + listbox::BOTTOM)?);
    set_i16(w, this + listbox::VISIBLE, bottom - top + 1)?;
    let visible = i16_at(w, this + listbox::VISIBLE)?;
    let no_selection = (w.r32(this + listbox::FLAGS)? >> 9) & 1;
    bar(w, this, F_SCROLLBAR_SET_MAX, &[(n - visible + 1).max(1) as u32, no_selection])?;
    bar(w, this, F_SCROLLBAR_SET_VISIBLE, &[(bottom - top + 1) as u32])?;
    bar(w, this, F_SCROLLBAR_SET_CUR, &[top as u32])?;
    Ok(0)
}

/// (padding): taken if the current padding fits in half the item area each way
/// then the items are measured again.
pub fn listbox_set_padding(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let padding = w.r8(this + listbox::PADDING)? as i32;
    if padding <= w.ri32(this + listbox::INNER_WIDTH)? / 2 && padding <= w.ri32(this + listbox::INNER_HEIGHT)? / 2 {
        w.w8(this + listbox::PADDING, a(args, 0) as u8)?;
        w.wbits(this + listbox::FLAGS, listbox::REMEASURE, listbox::REMEASURE)?;
        w.tcall(F_LISTBOX_ORGANIZE, this, &[])?;
    }
    Ok(0)
}

/// CSWGuiListBox::SetSelectedControl: the old one unhighlighted
/// (event 1), the new one highlighted (event 0, its hover sound); -1 for an index out of range.
pub fn listbox_select(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (index, sound) = (a(args, 0) as i32, a(args, 1));
    let old = i16_at(w, this + listbox::SELECTED)?;
    if old != -1 {
        let it = item(w, this, old)?;
        w.vcall(it, 0x3c, &[1, 1])?;
    }
    if index < 0 || w.ri32(this + listbox::ITEM_COUNT)? <= index {
        set_i16(w, this + listbox::SELECTED, -1)?;
    } else {
        set_i16(w, this + listbox::SELECTED, index)?;
        let sel = i16_at(w, this + listbox::SELECTED)?;
        let it = item(w, this, sel)?;
        w.vcall(it, 0x3c, &[0, 1])?;
        if sound != 0 {
            let sel = i16_at(w, this + listbox::SELECTED)?;
            let it = item(w, this, sel)?;
            let s = w.r8(it + control::HOVER_SOUND)? as u32;
            let manager = w.r32(addr::MANAGER)?;
            w.tcall(super::core::F_PLAY_GUI_SOUND, manager, &[s])?;
        }
    }
    w.wbits(this + listbox::FLAGS, listbox::KEEP_SELECTED_SHOWN, listbox::KEEP_SELECTED_SHOWN)?;
    w.tcall(F_LISTBOX_ORGANIZE, this, &[])?;
    let top = i16_at(w, this + listbox::TOP)?;
    bar(w, this, F_SCROLLBAR_SET_CUR, &[top as u32])?;
    Ok(0)
}

pub fn listbox_select_control(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let i = w.tcall(super::core::F_LIST_INDEX_OF, this + listbox::ITEMS, &[a(args, 0)])?;
    w.tcall(F_LISTBOX_SELECT, this, &[i, a(args, 1)])?;
    Ok(0)
}

/// CSWGuiListBox::SetActive: highlighted, it selects its first item (if nothing is
/// selected and it selects at all), else lays out again.
pub fn listbox_set_active(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    w.wbits(this + control::FLAGS, control::ACTIVE, a(args, 0))?;
    if w.r32(this + control::FLAGS)? & control::ACTIVE != 0 {
        if i16_at(w, this + listbox::SELECTED)? == -1 && w.r32(this + listbox::FLAGS)? & listbox::NO_SELECTION == 0 {
            w.tcall(F_LISTBOX_SELECT, this, &[0, 0])?;
        } else {
            w.tcall(F_LISTBOX_ORGANIZE, this, &[])?;
        }
    }
    Ok(0)
}

/// : the items let go. Owned ones are deleted
/// others get back the extents they came with (when RESTORE_EXTENTS) and lose their parent.
/// The game first asks the tooltip item's dispatch table (a getter) whether to forget it, but
/// forgets it either way: the question is skipped.
pub fn listbox_clear(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    if w.r32(this + listbox::FLAGS)? & listbox::OWNS_ITEMS != 0 {
        let mut i = 0;
        while i < w.ri32(this + listbox::ITEM_COUNT)? {
            let at = w.r32(this + listbox::ITEMS)? + 4 * i as u32;
            let item = w.r32(at)?;
            if item != 0 {
                w.vcall(item, 0, &[1])?;
            }
            let at = w.r32(this + listbox::ITEMS)? + 4 * i as u32;
            w.w32(at, 0)?;
            i += 1;
        }
    } else {
        let mut i = 0;
        while i < w.ri32(this + listbox::ITEM_COUNT)? {
            if w.r32(this + listbox::FLAGS)? & listbox::RESTORE_EXTENTS != 0 {
                let item = w.elem(this + listbox::ITEMS, i)?;
                let e = w.r32(this + listbox::ITEM_EXTENTS)? + 16 * i as u32;
                w.vcall(item, 0x04, &[e])?;
            }
            let item = w.elem(this + listbox::ITEMS, i)?;
            w.w32(item + control::PARENT, 0)?;
            i += 1;
        }
    }
    w.w32(this + listbox::TOOLTIP_ITEM, 0)?;
    w.w32(this + listbox::ITEM_COUNT, 0)?;
    w.w32(this + listbox::ITEM_EXTENTS + 4, 0)?;
    w.w16(this + listbox::SELECTED, 0xffff)?;
    w.w16(this + listbox::LINE, 1)?;
    Ok(0)
}

/// One item added by SetItems: unless already there, its parent becomes the list box, its ID
/// the next index, and its extent is kept.
fn listbox_add_item(w: &mut dyn World, this: u32, item: u32, next: &mut u32) -> Res<()> {
    if w.tcall(super::core::F_LIST_INDEX_OF, this + listbox::ITEMS, &[item])? as i32 != -1 {
        return Ok(());
    }
    w.w32(item + control::PARENT, this)?;
    w.w32(item + control::ID, *next)?;
    *next += 1;
    w.tcall(addr::PTR_LIST_ADD, this + listbox::ITEMS, &[item])?;
    let e: [u32; 4] = [w.r32(item + 4)?, w.r32(item + 8)?, w.r32(item + 0xc)?, w.r32(item + 0x10)?];
    w.tcall(F_EXTENT_LIST_ADD, this + listbox::ITEM_EXTENTS, &e)?;
    Ok(())
}

/// The flags SetItems takes, then the layout from scratch.
fn listbox_items_done(w: &mut dyn World, this: u32, unequal: u32) -> Res<()> {
    w.wbits(this + listbox::FLAGS, listbox::UNEQUAL, (unequal & 1) << 8)?;
    w.wbits(this + listbox::FLAGS, listbox::REMEASURE, listbox::REMEASURE)?;
    w.tcall(F_LISTBOX_ORGANIZE, this, &[])?;
    Ok(())
}

/// (CExoArrayList<CSWGuiControl*> *, owns, restore extents, unequal): the items
/// replaced by the list's (nulls skipped), laid out.
pub fn listbox_set_items(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let list = a(args, 0);
    let n = w.ri32(list + 4)?;
    w.tcall(F_LISTBOX_CLEAR, this, &[])?;
    w.wbits(this + listbox::FLAGS, listbox::OWNS_ITEMS, (a(args, 1) & 1) << 1)?;
    w.wbits(this + listbox::FLAGS, listbox::RESTORE_EXTENTS, (a(args, 2) & 1) << 2)?;
    let mut next = 0;
    for i in 0..n.max(0) {
        let item = w.elem(list, i)?;
        if item != 0 {
            listbox_add_item(w, this, item, &mut next)?;
        }
    }
    listbox_items_done(w, this, a(args, 3))?;
    Ok(0)
}

/// (CSWGuiControl **, count, owns, restore extents, unequal): likewise from an
/// array (no null check).
pub fn listbox_set_items_array(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (array, n) = (a(args, 0), a(args, 1) as i32);
    w.tcall(F_LISTBOX_CLEAR, this, &[])?;
    w.wbits(this + listbox::FLAGS, listbox::OWNS_ITEMS, (a(args, 2) & 1) << 1)?;
    w.wbits(this + listbox::FLAGS, listbox::RESTORE_EXTENTS, (a(args, 3) & 1) << 2)?;
    let mut next = 0;
    for i in 0..n.max(0) {
        let item = w.r32(array + 4 * i as u32)?;
        listbox_add_item(w, this, item, &mut next)?;
    }
    listbox_items_done(w, this, a(args, 4))?;
    Ok(0)
}

/// CSWGuiListBox::SetSelectOnLeftClick.
pub fn listbox_set_select_on_click(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    w.wbits(this + listbox::FLAGS, 1, a(args, 0))?;
    Ok(0)
}

/// CSWGuiListBox::GetControl.
pub fn listbox_get_control(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let i = a(args, 0) as i32;
    if i < 0 || w.ri32(this + listbox::ITEM_COUNT)? <= i { Ok(0) } else { item(w, this, i) }
}

/// CSWGuiListBox::GetSelectedControl.
pub fn listbox_get_selected(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let sel = i16_at(w, this + listbox::SELECTED)?;
    w.tcall(F_LISTBOX_GET_CONTROL, this, &[sel as u32])
}

/// CSWGuiListBox::HitCheckMouseLocal: the scroll bar (index -1) or the
/// item under the mouse (its index), with the mouse's position in the item area kept at
/// null for neither.
pub fn listbox_hit_local(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let parent = w.r32(this + control::PARENT)?;
    let (px, py) = (w.scratch(4)?, w.scratch(4)?);
    w.tcall(super::core::F_PANEL_LOCAL_MOUSE, parent, &[px, py])?;
    let (x, y) = (w.ri32(px)?, w.ri32(py)?);
    let sb = w.rext(this + listbox::SCROLLBAR + 4)?;
    let index_out = a(args, 0);
    if !(x < sb.left || sb.left + sb.width < x || y < sb.top || sb.top + sb.height < y) {
        if index_out != 0 {
            w.wi32(index_out, -1)?;
        }
        return Ok(this + listbox::SCROLLBAR);
    }
    let lx = x - w.ri32(this + listbox::INNER)?;
    let ly = y - w.ri32(this + listbox::INNER + 4)?;
    w.wi32(this + listbox::LOCAL_X, lx)?;
    w.wi32(this + listbox::LOCAL_Y, ly)?;
    let n = w.ri32(this + listbox::ITEM_COUNT)?;
    for i in 0..n.max(0) {
        let it = item(w, this, i)?;
        let hit = w.vcall(it, 0x44, &[lx as u32, ly as u32])?;
        if hit != 0 {
            if index_out != 0 {
                w.wi32(index_out, i)?;
            }
            return Ok(hit);
        }
    }
    Ok(0)
}

pub fn listbox_is_selectable(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    if w.r32(this + control::FLAGS)? & control::ENABLED == 0 {
        return Ok(0);
    }
    if w.vcall(this, 0x4c, &[])? == 0 {
        return Ok(0);
    }
    let hit = w.tcall(F_LISTBOX_HIT_LOCAL, this, &[0])?;
    if hit != 0 && w.vcall(hit, 0x80, &[])? != 0 {
        return Ok(1);
    }
    Ok(0)
}

// --- Simple draw dispatchers ------------------------------------------------------------------------

pub fn label_draw(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    w.vcall(this + label::BORDER, 0x0c, &[a(args, 0)])?;
    w.vcall(this + label::TEXT, 0x0c, &[a(args, 0)])?;
    Ok(0)
}

/// CSWGuiLabelHilight's Draw: the highlight border instead while highlighted.
pub fn label_hilight_draw(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let part = if w.r32(this + control::FLAGS)? & control::ACTIVE == 0 { label::BORDER } else { label::HILIGHT };
    w.vcall(this + part, 0x0c, &[a(args, 0)])?;
    w.vcall(this + label::TEXT, 0x0c, &[a(args, 0)])?;
    Ok(0)
}

/// CSWGuiButton::Draw.
pub fn button_draw(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let part = if w.r32(this + control::FLAGS)? & control::ACTIVE == 0 { button::BORDER } else { button::HILIGHT };
    w.vcall(this + part, 0x0c, &[a(args, 0)])?;
    w.vcall(this + button::TEXT, 0x0c, &[a(args, 0)])?;
    Ok(0)
}

/// CSWGuiButtonToggle::Draw: the selected borders while selected.
pub fn toggle_draw(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let active = w.r32(this + control::FLAGS)? & control::ACTIVE != 0;
    let selected = w.r32(this + button::TOGGLE_FLAGS)? & 1 != 0;
    let part = match (selected, active) {
        (false, false) => button::BORDER,
        (false, true) => button::HILIGHT,
        (true, false) => button::SELECTED,
        (true, true) => button::HILIGHT_SELECTED,
    };
    w.vcall(this + part, 0x0c, &[a(args, 0)])?;
    w.vcall(this + button::TEXT, 0x0c, &[a(args, 0)])?;
    Ok(0)
}

/// CSWGuiSlider::Draw.
pub fn slider_draw(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let part = if w.r32(this + control::FLAGS)? & control::ACTIVE == 0 { slider::BORDER } else { slider::HILIGHT };
    w.vcall(this + part, 0x0c, &[a(args, 0)])?;
    w.vcall(this + slider::THUMB, 0x0c, &[a(args, 0)])?;
    Ok(0)
}

/// CSWGuiProgressBar::Draw.
pub fn progress_draw(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    w.vcall(this + progress::BORDER, 0x0c, &[a(args, 0)])?;
    w.vcall(this + progress::PROGRESS, 0x0c, &[a(args, 0)])?;
    Ok(0)
}

/// CSWGuiEditbox::Draw.
pub fn editbox_draw(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    w.vcall(this + editbox::BORDER, 0x0c, &[a(args, 0)])?;
    w.vcall(this + editbox::TEXT, 0x0c, &[a(args, 0)])?;
    Ok(0)
}

pub const F_CONTROL_CTOR: u32 = 0x0041_8990;
pub const F_NAVIGABLE_CTOR: u32 = 0x0041_8570;
pub const F_LABEL_CTOR: u32 = 0x0041_9740;
pub const F_BUTTON_CTOR: u32 = 0x0041_a510;
pub const F_TOGGLE_CTOR: u32 = 0x0041_a330;
pub const F_SLIDER_CTOR: u32 = 0x0041_ab60;
pub const F_SCROLLBAR_CTOR: u32 = 0x0041_bfd0;
pub const F_EDIT_TEXT_CTOR: u32 = 0x0041_7a30;
pub const F_BORDER_CTOR: u32 = 0x0041_4a50;
pub const F_IMAGE_CTOR: u32 = 0x0041_6290;
pub const F_TEXT_CTOR: u32 = 0x0041_71a0;
pub const F_BORDER_INITIALIZE: u32 = 0x0041_4c20;
pub const F_IMAGE_INITIALIZE: u32 = 0x0041_63d0;
pub const F_TEXT_INITIALIZE: u32 = 0x0041_7340;
pub const F_LABEL_LOAD: u32 = 0x0041_98d0;
pub const F_BUTTON_LOAD: u32 = 0x0041_9f80;
pub const F_NAV_LOAD: u32 = 0x0041_88e0;
pub const F_NAV_HANDLE_INPUT: u32 = 0x0041_87b0;
pub const F_BUTTON_HANDLE_INPUT: u32 = 0x0041_a110;
pub const F_CONTROL_LOAD_NAMED: u32 = 0x0041_8da0;
pub const F_CONTROL_SET_ENABLED: u32 = 0x0041_93f0;
pub const F_TEXT_SET_FONT_RENAME: u32 = 0x0041_6e10;
pub const F_SLIDER_SET_MAX: u32 = 0x0041_b190;
pub const F_SLIDER_SET_CUR: u32 = 0x0041_b1d0;
pub const F_PROGRESS_SET_MAX: u32 = 0x0041_bcb0;
pub const F_PROGRESS_SET_CUR: u32 = 0x0041_bcf0;
pub const F_PROGRESS_SET_FROM_LEFT: u32 = 0x0041_bd50;
pub const F_SCROLLBAR_SET_MAX: u32 = 0x0041_c760;
pub const F_SCROLLBAR_SET_CUR: u32 = 0x0041_c7c0;
pub const F_SCROLLBAR_SET_VISIBLE: u32 = 0x0041_c810;
pub const F_LISTBOX_SET_BAR_EXTENT: u32 = 0x0041_d810;
pub const F_LISTBOX_BAR_ON_LEFT: u32 = 0x0041_d8e0;
pub const F_LISTBOX_SET_PADDING: u32 = 0x0041_e9d0;
pub const F_LISTBOX_LOAD_PROTO: u32 = 0x0042_0180;
pub const F_LISTBOX_ORGANIZE: u32 = 0x0041_ea50;
pub const F_LISTBOX_CLEAR: u32 = 0x0041_d290;
pub const F_EXTENT_LIST_ADD: u32 = 0x0042_1720;
pub const F_LISTBOX_ORGANIZE_UNEQUAL: u32 = 0x0041_f170;
pub const F_LISTBOX_TEXT_MODE: u32 = 0x0041_e790;
pub const F_LISTBOX_LAST_LINE: u32 = 0x0041_e800;
pub const F_LISTBOX_PLACE_TEXT: u32 = 0x0041_f7f0;
pub const F_LISTBOX_SELECT: u32 = 0x0041_e870;
pub const F_LISTBOX_GET_CONTROL: u32 = 0x0041_ff70;
pub const F_LISTBOX_HIT_LOCAL: u32 = 0x0042_0690;
// Kept referenced: the navigable getter (used by StopLoadFromLayout's resolution).
#[allow(dead_code)]
const _NAV_GET: u32 = F_NAV_GET;
#[allow(dead_code)]
const _BORDER_PULSING: u32 = F_BORDER_SET_PULSING;
