//! The list box's input (keys and gamepad, the wheel and the arrows, page up and down, the left
//! button and a held scroll bar, dragging the thumb, the item under the mouse) and its drawing,
//! the scroll bar's drawing, and the slider's keys and left button.

use crate::addr;
use crate::fpu::ftol;
use crate::obj::{control, listbox, manager, scrollbar, slider};
use crate::world::{Mem, Res, Stop, World};

use super::a;
use super::controls::{
    F_LISTBOX_HIT_LOCAL, F_LISTBOX_LAST_LINE, F_LISTBOX_ORGANIZE, F_LISTBOX_PLACE_TEXT, F_LISTBOX_SELECT, F_LISTBOX_TEXT_MODE, F_NAV_HANDLE_INPUT,
    F_SCROLLBAR_SET_CUR, F_SLIDER_SET_CUR, i16_at, item, set_i16,
};
use super::core::{F_CAPTURE_MOUSE, F_CONTROL_HANDLE_INPUT, F_CONTROL_REMOVE_TOOLTIP, F_GET_SELECTABLE_PARENT, F_PANEL_LOCAL_MOUSE, F_PLAY_GUI_SOUND, F_RELEASE_MOUSE, F_RESET_TOOLTIP_TIMER};
use super::draw::F_BORDER_INNER;
use super::panel::{AUR_CLOSE_VIEWPORT, AUR_OPEN_VIEWPORT};

pub const F_SCROLLBAR_CAN_UP: u32 = 0x0041_c480;
pub const F_SCROLLBAR_CAN_DOWN: u32 = 0x0041_c4c0;
pub const F_SCROLLBAR_HIT: u32 = 0x0041_cb50;
pub const F_SLIDER_HIT_PART: u32 = 0x0041_b440;
/// on the object at, with the manager's last input event: what the game
/// does when a looping list's selection wraps around (outside the GUI's objects).
pub const F_WRAP_FEEDBACK: u32 = 0x0072_f970;
pub const WRAP_FEEDBACK_THIS: u32 = 0x00a1_b48c;

/// The list box's events: up and down (keys, d-pad), the wheel and the arrows, a page.
const EV_UP: [u32; 2] = [0x31, 0x3d];
const EV_DOWN: [u32; 2] = [0x32, 0x3e];
const EV_LINE_UP: [u32; 2] = [0x1f4, 0x1fb];
const EV_LINE_DOWN: [u32; 2] = [0x1f5, 0x1fc];
const EV_PAGE_UP: u32 = 0x1fd;
const EV_PAGE_DOWN: u32 = 0x1fe;
/// Clicked (HandleLMouseUp), pressed on an item (0x1f8), pressed while hovering it (0x1f9).
const EV_CLICKED: u32 = 0x27;
const EV_PRESSED: u32 = 0x1f8;
const EV_PRESSED_HOVER: u32 = 0x1f9;
/// More items than a list box can have (a count read from a stale object).
const MAX_ITEMS: i32 = 0x1_0000;

fn text_mode(w: &mut dyn World, this: u32) -> Res<bool> {
    Ok(w.tcall(F_LISTBOX_TEXT_MODE, this, &[])? != 0)
}

fn last_line(w: &mut dyn World, this: u32) -> Res<i32> {
    Ok(w.tcall(F_LISTBOX_LAST_LINE, this, &[])? as i32)
}

fn select(w: &mut dyn World, this: u32, index: i32, flag: u32) -> Res<()> {
    w.tcall(F_LISTBOX_SELECT, this, &[index as u32, flag])?;
    Ok(())
}

fn organize(w: &mut dyn World, this: u32) -> Res<()> {
    w.tcall(F_LISTBOX_ORGANIZE, this, &[])?;
    Ok(())
}

fn place_text(w: &mut dyn World, this: u32) -> Res<()> {
    w.tcall(F_LISTBOX_PLACE_TEXT, this, &[])?;
    Ok(())
}

fn count(w: &mut dyn World, this: u32) -> Res<i32> {
    w.ri32(this + listbox::ITEM_COUNT)
}

/// The top item moved by a line or a page: the selection no longer kept in view, the scroll
/// bar told, the items laid out again.
fn scrolled(w: &mut dyn World, this: u32) -> Res<()> {
    w.wbits(this + listbox::FLAGS, listbox::KEEP_SELECTED_SHOWN, 0)?;
    let top = i16_at(w, this + listbox::TOP)?;
    w.tcall(F_SCROLLBAR_SET_CUR, this + listbox::SCROLLBAR, &[top as u32])?;
    organize(w, this)
}

/// The panel's manager through its dispatch table (0 when it has none).
fn panel_manager(w: &mut dyn World, this: u32) -> Res<u32> {
    let parent = w.r32(this + control::PARENT)?;
    if parent == 0 || w.vcall(parent, 0x28, &[])? == 0 {
        return Ok(0);
    }
    let parent = w.r32(this + control::PARENT)?;
    let p = w.vcall(parent, 0x28, &[])?;
    w.r32(p + 0x1c)
}

/// A looping list wrapped around: with the manager's last event.
fn wrapped(w: &mut dyn World, this: u32) -> Res<()> {
    let m = panel_manager(w, this)?;
    if m != 0 {
        let event = w.r32(m + manager::LAST_EVENT)?;
        let target = w.r32(WRAP_FEEDBACK_THIS)?;
        w.tcall(F_WRAP_FEEDBACK, target, &[event])?;
    }
    Ok(())
}

/// Whether the manager has the left button down (its flags' bit 0).
fn button_held(w: &mut dyn World) -> Res<bool> {
    let m = w.r32(addr::MANAGER)?;
    Ok(w.r32(m + manager::FLAGS)? & 1 != 0)
}

/// The mouse in the parent panel's coordinates.
fn local_mouse(w: &mut dyn World, this: u32) -> Res<(i32, i32)> {
    let parent = w.r32(this + control::PARENT)?;
    let (px, py) = (w.scratch(4)?, w.scratch(4)?);
    w.tcall(F_PANEL_LOCAL_MOUSE, parent, &[px, py])?;
    Ok((w.ri32(px)?, w.ri32(py)?))
}

/// CSWGuiListBox::HandleInputEvent. Up and down move the selection
/// (wrapping in a looping list), or the top item without a selection, or the text line in a
/// list showing one long text; the wheel and the arrows move the top item (or the line) by
/// one, page up and down by the scroll bar's visible count (or the lines that fit). A move
/// plays the list's sound. The selected item then hears the event, and the control's own
/// handler runs.
pub fn listbox_handle_input(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (event, down) = (a(args, 0), a(args, 1));
    if down != 0 {
        let mut moved = false;
        if EV_LINE_UP.contains(&event) {
            if !text_mode(w, this)? {
                let top = i16_at(w, this + listbox::TOP)?;
                if 0 < top {
                    set_i16(w, this + listbox::TOP, top - 1)?;
                    scrolled(w, this)?;
                }
            } else {
                let line = i16_at(w, this + listbox::LINE)?;
                set_i16(w, this + listbox::LINE, if line - 1 < 1 { 1 } else { line - 1 })?;
                place_text(w, this)?;
            }
        } else if EV_UP.contains(&event) {
            if i16_at(w, this + listbox::SELECTED)? == -1 {
                if (w.r32(this + listbox::FLAGS)? >> 9) & 1 == 0 {
                    if count(w, this)? != 0 {
                        moved = true;
                        select(w, this, 0, 0)?;
                    }
                } else {
                    let top = i16_at(w, this + listbox::TOP)?;
                    moved = top != 0;
                    set_i16(w, this + listbox::TOP, if top == 1 || top - 1 < 0 { 0 } else { top - 1 })?;
                    organize(w, this)?;
                }
            } else if !text_mode(w, this)? {
                let selected = i16_at(w, this + listbox::SELECTED)?;
                if selected < 1 {
                    if (w.r32(this + listbox::FLAGS)? >> 6) & 1 != 0 {
                        moved = true;
                        let n = count(w, this)?;
                        select(w, this, n.wrapping_sub(1), 1)?;
                        wrapped(w, this)?;
                    }
                } else {
                    moved = true;
                    select(w, this, selected - 1, 1)?;
                }
            } else {
                let line = i16_at(w, this + listbox::LINE)?;
                moved = line != 1;
                set_i16(w, this + listbox::LINE, if line - 1 < 1 { 1 } else { line - 1 })?;
                place_text(w, this)?;
            }
        } else if EV_DOWN.contains(&event) {
            if i16_at(w, this + listbox::SELECTED)? == -1 {
                if (w.r32(this + listbox::FLAGS)? >> 9) & 1 == 0 {
                    if count(w, this)? != 0 {
                        moved = true;
                        select(w, this, 0, 1)?;
                    }
                } else {
                    // The last top that still fills the list.
                    let last_top = |w: &mut dyn World| -> Res<i32> {
                        let n = count(w, this)?;
                        let visible = i16_at(w, this + listbox::VISIBLE)?;
                        Ok(if n == visible || n.wrapping_sub(visible) < 0 { 0 } else { n.wrapping_sub(visible) })
                    };
                    let limit = last_top(w)?;
                    moved = i16_at(w, this + listbox::TOP)? != limit;
                    let limit = last_top(w)?;
                    let top = i16_at(w, this + listbox::TOP)?;
                    let new = if top + 1 < limit { top + 1 } else { last_top(w)? };
                    set_i16(w, this + listbox::TOP, new)?;
                    organize(w, this)?;
                }
            } else if !text_mode(w, this)? {
                let selected = i16_at(w, this + listbox::SELECTED)?;
                if selected < count(w, this)?.wrapping_sub(1) {
                    moved = true;
                    select(w, this, selected + 1, 1)?;
                } else if (w.r32(this + listbox::FLAGS)? >> 6) & 1 != 0 {
                    moved = true;
                    select(w, this, 0, 1)?;
                    wrapped(w, this)?;
                }
            } else {
                let line = i16_at(w, this + listbox::LINE)?;
                moved = line != last_line(w, this)?;
                let new = if last_line(w, this)? < line + 1 { last_line(w, this)? } else { line + 1 };
                set_i16(w, this + listbox::LINE, new)?;
                place_text(w, this)?;
            }
        } else if EV_LINE_DOWN.contains(&event) {
            if !text_mode(w, this)? {
                let top = i16_at(w, this + listbox::TOP)?;
                let max = w.ri32(this + listbox::SCROLLBAR + scrollbar::MAX)?;
                let bottom = i16_at(w, this + listbox::BOTTOM)?;
                let visible = i16_at(w, this + listbox::VISIBLE)?;
                if top < max.wrapping_sub(1) && bottom < max.wrapping_sub(1).wrapping_add(visible) {
                    set_i16(w, this + listbox::TOP, top + 1)?;
                    scrolled(w, this)?;
                }
            } else {
                let line = i16_at(w, this + listbox::LINE)?;
                let new = if last_line(w, this)? < line + 1 { last_line(w, this)? } else { line + 1 };
                set_i16(w, this + listbox::LINE, new)?;
                place_text(w, this)?;
            }
        } else if event == EV_PAGE_UP {
            if !text_mode(w, this)? {
                let top = i16_at(w, this + listbox::TOP)?;
                if 0 < top {
                    let page = w.ri32(this + listbox::SCROLLBAR + scrollbar::VISIBLE)? as i16 as i32;
                    set_i16(w, this + listbox::TOP, top - page)?;
                    let top = i16_at(w, this + listbox::TOP)?;
                    set_i16(w, this + listbox::TOP, if top < 0 { 0 } else { top })?;
                    scrolled(w, this)?;
                }
            } else {
                let lines = ftol(w.rf32(this + listbox::LINES)? as f64) as i16 as i32;
                let line = i16_at(w, this + listbox::LINE)?;
                set_i16(w, this + listbox::LINE, line - lines)?;
                let line = i16_at(w, this + listbox::LINE)?;
                set_i16(w, this + listbox::LINE, if line < 1 { 1 } else { line })?;
                place_text(w, this)?;
            }
        } else if event == EV_PAGE_DOWN {
            if !text_mode(w, this)? {
                let top = i16_at(w, this + listbox::TOP)?;
                let max = w.ri32(this + listbox::SCROLLBAR + scrollbar::MAX)?;
                let bottom = i16_at(w, this + listbox::BOTTOM)?;
                let visible = i16_at(w, this + listbox::VISIBLE)?;
                if top < max.wrapping_sub(1) && bottom < max.wrapping_sub(1).wrapping_add(visible) {
                    let page = w.ri32(this + listbox::SCROLLBAR + scrollbar::VISIBLE)?;
                    if max.wrapping_sub(1).wrapping_sub(bottom) < page {
                        let rest = max.wrapping_sub(1).wrapping_sub(bottom);
                        if rest != 0 && -1 < rest {
                            let max16 = max as i16 as i32;
                            set_i16(w, this + listbox::TOP, top + (max16 - 1 - bottom))?;
                        }
                    } else {
                        set_i16(w, this + listbox::TOP, top + page as i16 as i32)?;
                    }
                    let top = i16_at(w, this + listbox::TOP)?;
                    let max = w.ri32(this + listbox::SCROLLBAR + scrollbar::MAX)?;
                    set_i16(w, this + listbox::TOP, if max.wrapping_sub(1) < top { (max as i16 as i32) - 1 } else { top })?;
                    scrolled(w, this)?;
                }
            } else {
                let lines = ftol(w.rf32(this + listbox::LINES)? as f64) as i16 as i32;
                let line = i16_at(w, this + listbox::LINE)?;
                set_i16(w, this + listbox::LINE, line + lines)?;
                let line = i16_at(w, this + listbox::LINE)?;
                let new = if last_line(w, this)? < line { last_line(w, this)? } else { line };
                set_i16(w, this + listbox::LINE, new)?;
                place_text(w, this)?;
            }
        }
        if moved && w.r8(this + listbox::SOUND)? != 0xff {
            let m = panel_manager(w, this)?;
            if m != 0 {
                let sound = w.r8(this + listbox::SOUND)? as u32;
                w.tcall(F_PLAY_GUI_SOUND, m, &[sound])?;
            }
        }
    }
    let selected = i16_at(w, this + listbox::SELECTED)?;
    if selected != -1 {
        let it = item(w, this, selected)?;
        w.vcall(it, 0x3c, &[event, down])?;
    }
    w.tcall(F_CONTROL_HANDLE_INPUT, this, &[event, down])?;
    Ok(0)
}

/// CSWGuiListBox::Draw: the scroll bar if it's shown (its
/// arrows pulsing with the list boxes' arrow alpha if asked), the border, then in a viewport of
/// the item area (in the list's colour) every item at least partly in it (or wholly, with
/// CLIP_PARTIAL), or the one long text. While the left button holds an arrow or the track of
/// its scroll bar, the event repeats every 0.1 s.
pub fn listbox_draw(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let step = a(args, 0);
    let n = count(w, this)?;
    if !(0..=MAX_ITEMS).contains(&n) {
        return Err(Stop::Declined("list box item count out of range"));
    }
    let flags = w.r32(this + listbox::FLAGS)?;
    if (flags >> 5) & 1 != 0 {
        if (flags >> 11) & 1 != 0 {
            // The arrow image's alpha (scroll bar + DIR + 0x3c).
            let alpha = w.r32(addr::ARROW_ALPHA)?;
            w.w32(this + listbox::SCROLLBAR + scrollbar::DIR + 0x3c, alpha)?;
        }
        w.vcall(this + listbox::SCROLLBAR, 0x38, &[step])?;
    }
    w.vcall(this + listbox::BORDER, 0x0c, &[step])?;
    let inner = w.rext(this + listbox::INNER)?;
    let shown = w.ccall(
        AUR_OPEN_VIEWPORT,
        &[inner.left as u32, inner.top as u32, inner.width as u32, inner.height as u32, this + listbox::COLOR, 0, 1f32.to_bits()],
    )?;
    if shown != 0 {
        if !text_mode(w, this)? {
            for i in 0..n {
                let it = item(w, this, i)?;
                let top = w.ri32(it + 8)?;
                let it = item(w, this, i)?;
                let bottom = w.ri32(it + 8)?.wrapping_add(w.ri32(it + 0x10)?);
                let height = w.ri32(this + listbox::INNER_HEIGHT)?;
                let clip = (w.r32(this + listbox::FLAGS)? >> 10) & 1 != 0;
                if 0 < bottom && top <= height && (!clip || (bottom < height && -1 < top)) {
                    let it = item(w, this, i)?;
                    w.vcall(it, 0x38, &[step])?;
                }
            }
        } else {
            let first = item(w, this, 0)?;
            w.vcall(first, 0x38, &[step])?;
        }
        w.ccall(AUR_CLOSE_VIEWPORT, &[])?;
    }
    let m = w.r32(addr::MANAGER)?;
    if w.r32(m + manager::CAPTURE)? == this && w.r32(this + listbox::REPEAT_EVENT)? != 0 {
        let (x, y) = local_mouse(w, this)?;
        let part = w.tcall(F_SCROLLBAR_HIT, this + listbox::SCROLLBAR, &[x as u32, y as u32])?;
        if part == w.r32(this + listbox::BAR_PART)? {
            let timer = (w.rf32(this + listbox::REPEAT_TIMER)? as f64 - f32::from_bits(step) as f64) as f32;
            w.wf32(this + listbox::REPEAT_TIMER, timer)?;
            let mut repeats = 0;
            // `fcomp 0.0; test ah, 5; jp`: while below zero (NaN stops).
            while w.rf32(this + listbox::REPEAT_TIMER)? < 0.0 {
                repeats += 1;
                if repeats > 10_000 {
                    return Err(Stop::Declined("list box repeat without end"));
                }
                let timer = (w.rf32(this + listbox::REPEAT_TIMER)? as f64 + 0.10000000149011612) as f32;
                w.wf32(this + listbox::REPEAT_TIMER, timer)?;
                let event = w.r32(this + listbox::REPEAT_EVENT)?;
                w.vcall(this, 0x3c, &[event, 1])?;
            }
        }
    }
    Ok(0)
}

/// : the item under the mouse in an enabled list box: its tooltip (the old item's
/// removed, the timer restarted), and it becomes the selection unless items are picked with a
/// click.
pub fn listbox_hover(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    if (w.r32(this + control::FLAGS)? >> 3) & 1 == 0 {
        return Ok(0);
    }
    let index_at = w.scratch(4)?;
    let hit = w.tcall(F_LISTBOX_HIT_LOCAL, this, &[index_at])?;
    if hit != w.r32(this + listbox::TOOLTIP_ITEM)? {
        let old = w.r32(this + listbox::TOOLTIP_ITEM)?;
        if old != 0 {
            w.tcall(F_CONTROL_REMOVE_TOOLTIP, old, &[])?;
        }
        w.w32(this + listbox::TOOLTIP_ITEM, hit)?;
        if w.r32(this + listbox::TOOLTIP_ITEM)? != 0 {
            let m = w.r32(addr::MANAGER)?;
            w.tcall(F_RESET_TOOLTIP_TIMER, m, &[])?;
        }
    }
    if hit != 0 && w.vcall(hit, 0x6c, &[])? == 0 && w.r32(this + listbox::FLAGS)? & 1 == 0 {
        let first_ok = count(w, this)? < 1 || {
            let first = item(w, this, 0)?;
            w.vcall(first, 0x60, &[])? == 0
        };
        let index = w.ri32(index_at)?;
        if first_ok && i16_at(w, this + listbox::SELECTED)? != index {
            select(w, this, index, 1)?;
        }
    }
    Ok(0)
}

/// CSWGuiListBox::HandleLMouseDown: on an item of an enabled list, it's pressed
/// (0x1f9 first when it's the hover control under a held button), noted to be clicked on
/// release, or selected at once with SELECT_ON_LEFT_CLICK; on the scroll bar, its part: the
/// arrows and the track start their repeating events, the thumb notes where the drag starts.
/// Either way the list captures the mouse.
pub fn listbox_lmouse_down(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let index_at = w.scratch(4)?;
    let hit = w.tcall(F_LISTBOX_HIT_LOCAL, this, &[index_at])?;
    if hit == 0 {
        return Ok(0);
    }
    if w.vcall(hit, 0x6c, &[])? == 0 {
        if (w.r32(this + control::FLAGS)? >> 3) & 1 != 0 {
            let m = w.r32(addr::MANAGER)?;
            if w.r32(m + manager::HOVER)? != 0 {
                let hover = w.r32(m + manager::HOVER)?;
                let ours = hover == this || w.tcall(F_GET_SELECTABLE_PARENT, hover, &[])? == this;
                if ours && button_held(w)? {
                    w.vcall(this, 0x3c, &[EV_PRESSED_HOVER, 1])?;
                }
            }
            let index = w.ri32(index_at)?;
            let click_selects = w.r32(this + listbox::FLAGS)? & 1 != 0
                || (count(w, this)? >= 1 && {
                    let first = item(w, this, 0)?;
                    w.vcall(first, 0x60, &[])? != 0
                });
            if !click_selects {
                w.wi32(this + listbox::PRESSED, index)?;
            } else if i16_at(w, this + listbox::SELECTED)? != index {
                select(w, this, index, 1)?;
            }
            w.vcall(this, 0x3c, &[EV_PRESSED, 1])?;
        }
    } else {
        let (x, y) = local_mouse(w, this)?;
        let bar = w.vcall(hit, 0x6c, &[])?;
        let part = w.tcall(F_SCROLLBAR_HIT, bar, &[x as u32, y as u32])?;
        w.w32(this + listbox::BAR_PART, part)?;
        w.w32(this + listbox::REPEAT_EVENT, 0)?;
        w.wf32(this + listbox::REPEAT_TIMER, 0.5)?;
        let repeat = |w: &mut dyn World, event: u32| -> Res<()> {
            w.w32(this + listbox::REPEAT_EVENT, event)?;
            w.vcall(this, 0x3c, &[event, 1])?;
            Ok(())
        };
        match w.r32(this + listbox::BAR_PART)? {
            1 => repeat(w, 0x1fb)?,
            2 => repeat(w, 0x1fc)?,
            3 => {
                w.wi32(this + listbox::DRAG_X, x)?;
                w.wi32(this + listbox::DRAG_Y, y)?;
                let start = if !text_mode(w, this)? { w.ri32(this + listbox::SCROLLBAR + scrollbar::CUR)? } else { i16_at(w, this + listbox::LINE)? };
                w.wi32(this + listbox::DRAG_VALUE, start)?;
            }
            4 => repeat(w, EV_PAGE_UP)?,
            5 => repeat(w, EV_PAGE_DOWN)?,
            _ => {}
        }
    }
    let m = w.r32(addr::MANAGER)?;
    w.tcall(F_CAPTURE_MOUSE, m, &[this, 1])?;
    Ok(0)
}

/// CSWGuiListBox::HandleLMouseUp: the repeat stops; released on the item it was
/// pressed on, it's clicked (0x27); in a list that selects on a click, any item released on
/// under a held button is. The mouse is released.
pub fn listbox_lmouse_up(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    w.w32(this + listbox::REPEAT_EVENT, 0)?;
    let index_at = w.scratch(4)?;
    let hit = w.tcall(F_LISTBOX_HIT_LOCAL, this, &[index_at])?;
    if hit != 0 && (w.r32(this + control::FLAGS)? >> 3) & 1 != 0 {
        if w.ri32(this + listbox::PRESSED)? == -1 {
            let click_selects = w.r32(this + listbox::FLAGS)? & 1 != 0
                || (0 < count(w, this)? && {
                    let first = item(w, this, 0)?;
                    w.vcall(first, 0x60, &[])? != 0
                });
            if click_selects && button_held(w)? && w.vcall(hit, 0x6c, &[])? == 0 {
                w.vcall(this, 0x3c, &[EV_CLICKED, 1])?;
            }
        } else if w.ri32(this + listbox::PRESSED)? == w.ri32(index_at)? {
            w.vcall(this, 0x3c, &[EV_CLICKED, 1])?;
        }
    }
    w.wi32(this + listbox::PRESSED, -1)?;
    let m = w.r32(addr::MANAGER)?;
    w.tcall(F_RELEASE_MOUSE, m, &[this])?;
    w.w32(this + listbox::BAR_PART, 0)?;
    Ok(0)
}

/// CSWGuiListBox::HandleMouseCapturedMovement: dragging the thumb of a
/// vertical scroll bar under the left button moves the top item (or the text line) by the
/// drag's share of the thumb's travel, from where it started, rounded to the nearest. Returns 1.
pub fn listbox_drag(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let m = w.r32(addr::MANAGER)?;
    if w.r32(m + manager::CAPTURE_KIND)? & 1 == 0 || w.ri32(this + listbox::BAR_PART)? != 3 {
        return Ok(1);
    }
    let (_, y) = local_mouse(w, this)?;
    let bar = this + listbox::SCROLLBAR;
    if w.ri32(bar + 0x10)? <= w.ri32(bar + 0x0c)? {
        return Ok(1);
    }
    let dy = y.wrapping_sub(w.ri32(this + listbox::DRAG_Y)?);
    let thumb = w.rext(bar + scrollbar::THUMB + 4)?;
    let out = w.scratch(16)?;
    w.tcall(F_BORDER_INNER, bar + scrollbar::BORDER, &[out])?;
    let travel = w.ri32(out + 12)?.wrapping_sub(thumb.height);
    // fild dy; fidiv travel; fstp dword.
    let share = (dy as f64 / travel as f64) as f32;
    if !text_mode(w, this)? {
        let max = w.ri32(bar + scrollbar::MAX)?;
        let span = (max.wrapping_sub(1) as f64 * share as f64) as f32;
        let mut v = ftol((w.ri32(this + listbox::DRAG_VALUE)? as f64 + span as f64) + 0.5);
        if v < 0 {
            v = 0;
        }
        let max = w.ri32(bar + scrollbar::MAX)?;
        if max.wrapping_sub(1) < v {
            v = max.wrapping_sub(1);
        }
        w.wbits(this + listbox::FLAGS, listbox::KEEP_SELECTED_SHOWN, 0)?;
        set_i16(w, this + listbox::TOP, v)?;
        w.tcall(F_SCROLLBAR_SET_CUR, bar, &[v as u32])?;
        organize(w, this)?;
    } else {
        let lines = last_line(w, this)?.wrapping_sub(1);
        let span = (lines as f64 * share as f64) as f32;
        let v = ftol((w.ri32(this + listbox::DRAG_VALUE)? as f64 + span as f64) + 0.5);
        set_i16(w, this + listbox::LINE, v)?;
        let line = i16_at(w, this + listbox::LINE)?;
        set_i16(w, this + listbox::LINE, if line < 1 { 1 } else { line })?;
        let line = i16_at(w, this + listbox::LINE)?;
        let new = if last_line(w, this)? < line { last_line(w, this)? } else { line };
        set_i16(w, this + listbox::LINE, new)?;
        place_text(w, this)?;
        // AurPrintf("pos %d/%d, dY %d (%d-%d)", ...) follows in the game: a debug line, no state.
    }
    Ok(1)
}

/// CSWGuiScrollBar::Draw: the border and the thumb, and an arrow image at
/// both ends; in arrows-only mode, only the arrows it can scroll towards. The arrow at the
/// bottom (or right) end is the same image flipped.
pub fn scrollbar_draw(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let step = a(args, 0);
    let (up, down) = match w.r32(this + scrollbar::FLAGS)? & 1 {
        0 => {
            w.vcall(this + scrollbar::BORDER, 0x0c, &[step])?;
            w.vcall(this + scrollbar::THUMB, 0x0c, &[step])?;
            (1, 1)
        }
        _ => {
            let up = w.tcall(F_SCROLLBAR_CAN_UP, this, &[])?;
            (up, w.tcall(F_SCROLLBAR_CAN_DOWN, this, &[])?)
        }
    };
    let dir = this + scrollbar::DIR;
    let mut e = w.rext(dir + 4)?;
    let place = |w: &mut dyn World, e: crate::rect::Extent, flip: u32| -> Res<()> {
        w.wbits(dir + 0x4c, 0x3c, (flip & 0xf) << 2)?;
        let at = w.scratch(16)?;
        w.wext(at, e)?;
        w.vcall(dir, 0x04, &[at])?;
        w.vcall(dir, 0x0c, &[step])?;
        Ok(())
    };
    if up != 0 {
        if w.ri32(this + 0x10)? > w.ri32(this + 0x0c)? {
            e.top = w.ri32(this + 0x08)?;
        } else {
            e.left = w.ri32(this + 0x04)?;
        }
        place(w, e, 0)?;
    }
    if down != 0 {
        let flip = if w.ri32(this + 0x10)? > w.ri32(this + 0x0c)? {
            e.top = w.ri32(this + 0x08)?.wrapping_add(w.ri32(this + 0x10)?).wrapping_sub(e.height);
            4
        } else {
            e.left = w.ri32(this + 0x04)?.wrapping_add(w.ri32(this + 0x0c)?).wrapping_sub(e.width);
            8
        };
        place(w, e, flip)?;
    }
    Ok(0)
}

/// CSWGuiSlider::HandleInputEvent: the keys along its axis (and the
/// wheel) move its value by one, with its sound when it moved; then CSWGuiNavigable's handler.
pub fn slider_handle_input(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (event, down) = (a(args, 0), a(args, 1));
    if down != 0 {
        let vertical = w.ri32(this + 0x0c)? < w.ri32(this + 0x10)?;
        let (more, less): (&[u32], &[u32]) = if vertical { (&[0x3e, 0x32, 0x1f4], &[0x31, 0x3d, 0x1f5]) } else { (&[0x40, 0x30, 0x1f4], &[0x2f, 0x3f, 0x1f5]) };
        let mut moved = false;
        if more.contains(&event) {
            let cur = w.ri32(this + slider::CUR)?;
            moved = cur != w.ri32(this + slider::MAX)?;
            w.tcall(F_SLIDER_SET_CUR, this, &[cur.wrapping_add(1) as u32])?;
        } else if less.contains(&event) {
            let cur = w.ri32(this + slider::CUR)?;
            moved = cur != 0;
            w.tcall(F_SLIDER_SET_CUR, this, &[cur.wrapping_sub(1) as u32])?;
        }
        if moved && w.r32(this + control::PARENT)? != 0 {
            let mut m = 0;
            let parent = w.r32(this + control::PARENT)?;
            if w.vcall(parent, 0x28, &[])? == 0 {
                let parent = w.r32(this + control::PARENT)?;
                if w.vcall(parent, 0x2c, &[])? != 0 {
                    let parent = w.r32(this + control::PARENT)?;
                    let owner = w.vcall(parent, 0x2c, &[])?;
                    let up = w.r32(owner + control::PARENT)?;
                    let p = w.vcall(up, 0x28, &[])?;
                    m = w.r32(p + 0x1c)?;
                }
            } else {
                let parent = w.r32(this + control::PARENT)?;
                let p = w.vcall(parent, 0x28, &[])?;
                m = w.r32(p + 0x1c)?;
            }
            if m != 0 {
                let sound = w.r8(this + slider::SOUND)? as u32;
                w.tcall(F_PLAY_GUI_SOUND, m, &[sound])?;
            }
        }
    }
    w.tcall(F_NAV_HANDLE_INPUT, this, &[event, down])?;
    Ok(0)
}

/// CSWGuiSlider::HandleLMouseDown: the part under the mouse (before the thumb steps
/// down, after it up) and the mouse captured.
pub fn slider_lmouse_down(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let (x, y) = local_mouse(w, this)?;
    let part = w.tcall(F_SLIDER_HIT_PART, this, &[x as u32, y as u32])?;
    w.w32(this + slider::PART, part)?;
    match w.ri32(this + slider::PART)? {
        2 => {
            w.vcall(this, 0x3c, &[0x1f5, 1])?;
        }
        3 => {
            w.vcall(this, 0x3c, &[0x1f4, 1])?;
        }
        _ => {}
    }
    let m = w.r32(addr::MANAGER)?;
    w.tcall(F_CAPTURE_MOUSE, m, &[this, 1])?;
    Ok(0)
}
