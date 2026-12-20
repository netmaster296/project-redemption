//! CSWGuiManager's input dispatch: the left and right buttons going down and up (to the
//! control under the mouse, or to the one holding the capture), the wheel (to a list box, or as
//! the arrows' events), the keyboard's characters (to the focused edit box) and HandleInputEvent
//! (the input events to the front panels or the top modal one, the direction keys' repeat
//! delay, the panels marked for removal). Each mirrors the game's offset for offset.

use crate::obj::{manager, panel};
use crate::world::{Mem, Res, World};

use super::a;
use super::core::{F_LIST_INDEX_OF, F_REMOVE_TOOLTIP};
use super::manager::{F_DISABLE_TOOLTIP, F_LISTBOX_HOVER, F_MANAGER_HIT, F_MANAGER_REMOVE_PANEL};
use super::panel::F_MANAGER_RECHECK_HOVER;

pub const F_GET_INPUT_CLASS: u32 = 0x0073_ff00;
pub const F_LOW_RES_TIMER: u32 = 0x0073_6200;
pub const EXO_BASE: u32 = 0x00a1_b488;
/// The resource manager: its bits 1 and 0 ask for the main menu's and the
/// character generation's RIM to be let go (CExoResMan::RemoveResourceImageFile).
pub const RESMAN: u32 = 0x00a1_b490;
pub const F_REMOVE_RESOURCE_IMAGE: u32 = 0x0071_16d0;
/// CExoArrayList<T*>'s constructor (capacity), SetSize, Allocate and Free (outside the GUI).
pub const F_PTR_LIST_CTOR: u32 = 0x0084_a640;
pub const F_PTR_LIST_SET_SIZE: u32 = 0x0084_0ef0;
pub const F_PTR_LIST_ALLOCATE: u32 = 0x0084_a680;
pub const F_PTR_LIST_FREE: u32 = 0x0064_ddb0;

/// The wheel's events (up, down) and the hovered press.
const EV_WHEEL_UP: u32 = 0x1f4;
const EV_PRESSED_HOVER: u32 = 0x1f9;
const MAINMENU_RIM: &[u8] = b"RIMS:MAINMENU";
const CHARGEN_RIM: &[u8] = b"RIMS:CHARGEN";

fn tooltip_up(w: &mut dyn World, m: u32) -> Res<bool> {
    Ok((w.r32(m + manager::FLAGS)? >> 3) & 1 != 0)
}

fn input_class(w: &mut dyn World) -> Res<u32> {
    let apps = w.r32(crate::addr::APP_MANAGER)?;
    let app = w.r32(apps + 4)?;
    w.tcall(F_GET_INPUT_CLASS, app, &[])
}

/// (the left button down: the button's state, bit 0): noted; the tooltip goes
/// with the left button captured, nothing (0). In the GUI's input class every panel from the
/// front gets the hovered press (0x1f9); then the hover re-checked, tooltips held off, and the
/// control under the mouse its HandleLMouseDown (1), or 0 with none.
pub fn manager_lmouse_down(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    w.wbits(this + manager::FLAGS, 1, a(args, 0) & 1)?;
    if tooltip_up(w, this)? {
        w.tcall(F_REMOVE_TOOLTIP, this, &[])?;
    }
    if w.r32(this + manager::CAPTURE)? != 0 && w.r32(this + manager::CAPTURE_KIND)? == 1 {
        return Ok(0);
    }
    if input_class(w)? == 3 {
        let n = w.ri32(this + manager::PANELS + 4)?;
        let mut i = n - 1;
        while i >= 0 {
            let p = w.elem(this + manager::PANELS, i)?;
            w.vcall(p, 0x3c, &[EV_PRESSED_HOVER, 1])?;
            i -= 1;
        }
    }
    w.tcall(F_MANAGER_RECHECK_HOVER, this, &[])?;
    w.tcall(F_DISABLE_TOOLTIP, this, &[1])?;
    if w.r32(this + manager::HOVER)? == 0 {
        return Ok(0);
    }
    let hover = w.r32(this + manager::HOVER)?;
    w.vcall(hover, 0x18, &[])?;
    Ok(1)
}

/// (the left button up): the control holding the left button's capture its
/// HandleLMouseUp (1); the button noted up either way.
pub fn manager_lmouse_up(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let mut r = 0;
    if w.r32(this + manager::CAPTURE)? != 0 {
        if w.r32(this + manager::CAPTURE_KIND)? == 1 {
            let c = w.r32(this + manager::CAPTURE)?;
            w.vcall(c, 0x1c, &[])?;
            r = 1;
        } else {
            r = 0;
        }
    }
    w.wbits(this + manager::FLAGS, 1, 0)?;
    Ok(r)
}

/// (the right button down): the tooltip goes; with any capture, nothing (0)
/// otherwise the hover re-checked, tooltips held off, and the control under the mouse its
/// HandleRMouseDown (1), or 0 with none.
pub fn manager_rmouse_down(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    if tooltip_up(w, this)? {
        w.tcall(F_REMOVE_TOOLTIP, this, &[])?;
    }
    if w.r32(this + manager::CAPTURE)? != 0 {
        return Ok(0);
    }
    w.tcall(F_MANAGER_RECHECK_HOVER, this, &[])?;
    w.tcall(F_DISABLE_TOOLTIP, this, &[1])?;
    if w.r32(this + manager::HOVER)? == 0 {
        return Ok(0);
    }
    let hover = w.r32(this + manager::HOVER)?;
    w.vcall(hover, 0x84, &[])?;
    Ok(1)
}

/// (the right button up): the control holding the right button's capture its
/// HandleRMouseUp (1).
pub fn manager_rmouse_up(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let mut r = 0;
    if w.r32(this + manager::CAPTURE)? != 0 {
        if w.r32(this + manager::CAPTURE_KIND)? == 4 {
            let c = w.r32(this + manager::CAPTURE)?;
            w.vcall(c, 0x24, &[])?;
            r = 1;
        } else {
            r = 0;
        }
    }
    Ok(r)
}

/// (the wheel: its delta, 120 a notch): the tooltip goes; the control under the
/// mouse becomes the hover control. A list box scrolls a line a notch (0x1f4 up
/// 0x1f5 down), tooltips back on if they were held off, and its item under the mouse found
/// again; another control, or its selectable parent, that takes the wheel gets
/// one event (0x1f4 up, 0x1f5 down). 1 when anything was under the mouse.
pub fn manager_wheel(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let mut delta = a(args, 0) as i32;
    if tooltip_up(w, this)? {
        w.tcall(F_REMOVE_TOOLTIP, this, &[])?;
    }
    let y = w.r32(this + manager::MOUSE_Y)?;
    let x = w.r32(this + manager::MOUSE_X)?;
    let out = w.scratch(8)?;
    w.w32(out, 0)?;
    w.w32(out + 4, 0)?;
    w.tcall(F_MANAGER_HIT, this, &[x, y, out, out + 4, 0])?;
    let mut c = w.r32(out + 4)?;
    if c != w.r32(this + manager::HOVER)? {
        w.w32(this + manager::HOVER, c)?;
    }
    if c == 0 {
        return Ok(0);
    }
    if w.vcall(c, 0x70, &[])? != 0 {
        if delta > 0 {
            while delta > 0 {
                let lb = w.vcall(c, 0x70, &[])?;
                w.vcall(lb, 0x3c, &[EV_WHEEL_UP, 1])?;
                delta -= 0x78;
            }
            if w.r32(this + manager::TOOLTIP_DISABLED)? == 1 {
                w.tcall(F_DISABLE_TOOLTIP, this, &[0])?;
            }
            let lb = w.vcall(c, 0x70, &[])?;
            w.tcall(F_LISTBOX_HOVER, lb, &[])?;
        } else if delta < 0 {
            while delta < 0 {
                let lb = w.vcall(c, 0x70, &[])?;
                w.vcall(lb, 0x3c, &[EV_WHEEL_UP + 1, 1])?;
                delta += 0x78;
            }
            if w.r32(this + manager::TOOLTIP_DISABLED)? == 1 {
                w.tcall(F_DISABLE_TOOLTIP, this, &[0])?;
            }
            let lb = w.vcall(c, 0x70, &[])?;
            w.tcall(F_LISTBOX_HOVER, lb, &[])?;
        }
        return Ok(1);
    }
    if w.vcall(c, 0x80, &[])? == 0 {
        c = w.tcall(super::core::F_GET_SELECTABLE_PARENT, c, &[])?;
    }
    if c != 0 && w.vcall(c, 0x58, &[])? != 0 && delta != 0 {
        let event = EV_WHEEL_UP + u32::from(delta <= 0);
        w.vcall(c, 0x3c, &[event, 1])?;
    }
    Ok(1)
}

/// (a character typed): to the focused edit box's HandleKeyPress, with no modal
/// panel (1); with one, only when the edit box is the top modal panel's active control (and
/// then 0 all the same).
pub fn manager_key_press(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    if w.r32(this + manager::MODAL + 4)? != 0 {
        let n = w.r32(this + manager::MODAL + 4)?;
        let data = w.r32(this + manager::MODAL)?;
        let top = w.r32(data.wrapping_add(n.wrapping_mul(4)).wrapping_sub(4))?;
        let active = w.vcall(top, 0x44, &[])?;
        if active == w.r32(this + manager::EDIT_FOCUS)? {
            let e = w.r32(this + manager::EDIT_FOCUS)?;
            w.vcall(e, 0x9c, &[a(args, 0)])?;
        }
        return Ok(0);
    }
    if w.r32(this + manager::EDIT_FOCUS)? != 0 {
        let e = w.r32(this + manager::EDIT_FOCUS)?;
        w.vcall(e, 0x9c, &[a(args, 0)])?;
        return Ok(1);
    }
    Ok(0)
}

/// The panels marked for removal, from the back: removed (and deleted, marked 2), their pinned
/// bit and marks cleared (marked 1).
pub fn remove_marked(w: &mut dyn World, this: u32) -> Res<()> {
    let mut i = w.ri32(this + manager::PANELS + 4)? - 1;
    while i >= 0 {
        let p = w.elem(this + manager::PANELS, i)?;
        let mark = (w.r32(p + panel::FLAGS)? >> panel::REMOVE_SHIFT) & 3;
        if mark == 2 {
            w.tcall(F_MANAGER_REMOVE_PANEL, this, &[p])?;
            if p != 0 {
                w.vcall(p, 0x00, &[1])?;
            }
        } else if mark != 0 {
            w.wbits(p + panel::FLAGS, panel::PINNED, 0)?;
            w.wbits(p + panel::FLAGS, 3 << panel::REMOVE_SHIFT, 0)?;
            w.tcall(F_MANAGER_REMOVE_PANEL, this, &[p])?;
        }
        i -= 1;
    }
    Ok(())
}

/// The direction keys' repeat: a key across the last one's axis within 150 ms is dropped.
/// `own` are the bytes of the other axis (true: the event stops here).
fn direction_held(w: &mut dyn World, this: u32, event: u32, now: u32, low: u8, high: u8) -> Res<bool> {
    let last = w.r8(this + manager::LAST_DIRECTION)?;
    if last == 0 {
        w.w8(this + manager::LAST_DIRECTION, event as u8)?;
    } else if last > low && last <= high {
        if now.wrapping_sub(w.r32(this + manager::LAST_KEY_TIME)?) < 0x96 {
            return Ok(true);
        }
        w.w8(this + manager::LAST_DIRECTION, event as u8)?;
    }
    w.w32(this + manager::LAST_KEY_TIME, now)?;
    Ok(false)
}

/// (CSWGuiManager::HandleInputEvent: event, value): the event noted; an axis with a
/// value (0x33, 0x34, 0x37, 0x38) becomes its direction's event (+1 or -1) with value 1; a left
/// or right after an up or down (or the other way round) within 150 ms is dropped; the
/// gamepad's B and Esc (0xb4, 0xdf) become cancel (0x28) when pressed, A and Enter (0xb5
/// 0xbb) accept (0x27), 0xb6-0xb9 the arrows' events; then to the top modal panel, or to every
/// panel (front to back, a panel removed meanwhile skipped); then the panels marked for removal
/// go, and the main menu's and the character generation's RIMs when they're asked to.
pub fn manager_handle_input(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let mut event = a(args, 0);
    let mut value = a(args, 1) as i32;
    w.w32(this + manager::LAST_EVENT, event)?;
    if value != 0 {
        let axis = match event {
            0x33 => Some((0x3e, 0x3d)),
            0x34 => Some((0x40, 0x3f)),
            0x37 => Some((0x3a, 0x39)),
            0x38 => Some((0x3c, 0x3b)),
            _ => None,
        };
        if let Some((plus, minus)) = axis {
            if value == 1 {
                event = plus;
            } else if value == -1 {
                event = minus;
            }
        }
        value = 1;
    }
    if value != 0 {
        let base = w.r32(EXO_BASE)?;
        let timers = w.r32(base + 4)?;
        let now = w.tcall(F_LOW_RES_TIMER, timers, &[])?;
        // Left and right are dropped soon after an up or down, up and down soon after a left
        // or right.
        let other_axis = match event {
            0x2f | 0x30 => Some((0x30, 0x32)),
            0x31 | 0x32 => Some((0x2e, 0x30)),
            _ => None,
        };
        if let Some((low, high)) = other_axis
            && direction_held(w, this, event, now, low, high)?
        {
            return Ok(0);
        }
    }
    match event {
        0xb4 | 0xdf => {
            if value != 0 {
                event = 0x28;
            }
        }
        0xb5 | 0xbb => event = 0x27,
        0xb6 => event = 0x3d,
        0xb7 => event = 0x3e,
        0xb8 => event = 0x3f,
        0xb9 => event = 0x40,
        _ => {}
    }
    if w.r32(this + manager::MODAL + 4)? != 0 {
        let n = w.r32(this + manager::MODAL + 4)?;
        let data = w.r32(this + manager::MODAL)?;
        let top = w.r32(data.wrapping_add(n.wrapping_mul(4)).wrapping_sub(4))?;
        w.vcall(top, 0x3c, &[event, value as u32])?;
    } else {
        // A copy of the panel list (a panel may go while the events run).
        let copy = w.scratch(12)?;
        w.tcall(F_PTR_LIST_CTOR, copy, &[0])?;
        let n = w.r32(this + manager::PANELS + 4)?;
        w.tcall(F_PTR_LIST_SET_SIZE, copy, &[n])?;
        let mut i = 0i32;
        while i < w.ri32(this + manager::PANELS + 4)? {
            let data = w.r32(this + manager::PANELS)?;
            let p = w.r32(data.wrapping_add(i as u32 * 4))?;
            let to = w.r32(copy)?;
            w.w32(to.wrapping_add(i as u32 * 4), p)?;
            i += 1;
        }
        let mut i = 0i32;
        while i < w.ri32(copy + 4)? {
            let data = w.r32(copy)?;
            let p = w.r32(data.wrapping_add(i as u32 * 4))?;
            if w.tcall(F_LIST_INDEX_OF, this + manager::PANELS, &[p])? as i32 != -1 {
                let data = w.r32(copy)?;
                let p = w.r32(data.wrapping_add(i as u32 * 4))?;
                w.vcall(p, 0x3c, &[event, value as u32])?;
            }
            i += 1;
        }
        w.tcall(F_PTR_LIST_FREE, copy, &[])?;
    }
    remove_marked(w, this)?;
    for (bit, rim) in [(2u8, MAINMENU_RIM), (1, CHARGEN_RIM)] {
        let resman = w.r32(RESMAN)?;
        if w.r8(resman + 0x34)? & bit != 0 {
            let name = w.scratch(8)?;
            w.exo_init(name, rim)?;
            let resman = w.r32(RESMAN)?;
            w.tcall(F_REMOVE_RESOURCE_IMAGE, resman, &[name])?;
            w.exo_drop(name)?;
            let resman = w.r32(RESMAN)?;
            let b = w.r8(resman + 0x34)? & !bit;
            w.w8(resman + 0x34, b)?;
        }
    }
    Ok(0)
}

// --- CExoArrayList<T*> (outside the GUI's code; modelled for the twin and the standalone world) ----

/// CExoArrayList::CExoArrayList.
pub fn ptr_list_ctor(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    w.w32(this + 4, 0)?;
    w.w32(this + 8, 0)?;
    w.w32(this, 0)?;
    if a(args, 0) != 0 {
        w.tcall(F_PTR_LIST_ALLOCATE, this, &[a(args, 0)])?;
    }
    Ok(this)
}

/// (Allocate: capacity): a new block, the entries copied, the old one deleted.
pub fn ptr_list_allocate(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let old = w.r32(this)?;
    let old_size = w.r32(this + 8)?.wrapping_mul(4);
    w.w32(this + 8, a(args, 0))?;
    let cap = w.r32(this + 8)?;
    // mul; seto; neg; or: an overflowing size is -1.
    let size = cap.saturating_mul(4);
    let new = w.ccall(crate::addr::OPERATOR_NEW, &[size])?;
    w.w32(this, new)?;
    let mut i = 0i32;
    while i < w.ri32(this + 4)? {
        let data = w.r32(this)?;
        let v = w.r32(old.wrapping_add(i as u32 * 4))?;
        w.w32(data.wrapping_add(i as u32 * 4), v)?;
        i += 1;
    }
    if old != 0 {
        w.freed(old, old_size);
        w.ccall(crate::addr::OPERATOR_DELETE, &[old])?;
    }
    Ok(0)
}

/// (SetSize: count): 0 frees the block; otherwise Allocate(count); the count set.
pub fn ptr_list_set_size(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let n = a(args, 0);
    if n == 0 {
        if w.r32(this)? != 0 {
            let old = w.r32(this)?;
            let size = w.r32(this + 8)?.wrapping_mul(4);
            w.freed(old, size);
            w.ccall(crate::addr::OPERATOR_DELETE, &[old])?;
            w.w32(this, 0)?;
            w.w32(this + 8, 0)?;
        }
    } else {
        w.tcall(F_PTR_LIST_ALLOCATE, this, &[n])?;
    }
    w.w32(this + 4, n)?;
    Ok(0)
}

/// Free: the block deleted, the data pointer cleared.
pub fn ptr_list_free(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let data = w.r32(this)?;
    let size = w.r32(this + 8)?.wrapping_mul(4);
    w.freed(data, size);
    w.ccall(crate::addr::OPERATOR_DELETE, &[data])?;
    w.w32(this, 0)?;
    Ok(0)
}
