//! The extent helpers, CSWGuiControl's and CSWGuiNavigable's own functions, and the lookups
//! of CSWGuiPanel and CSWGuiManager.

use crate::addr;
use crate::obj::{control, manager, navigable, panel};
use crate::rect::{self, Extent};
use crate::world::{INT, Mem, Res, Stop, World};

use super::a;

/// : reads the struct's EXTENT
/// struct, LEFT, TOP, WIDTH and HEIGHT (INT, default 0), if it has one.
pub fn extent_load(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (gff, s) = (a(args, 0), w.r32(a(args, 1))?);
    if let Some(e) = w.gff_struct(gff, s, b"EXTENT")? {
        for (i, label) in [&b"LEFT"[..], b"TOP", b"WIDTH", b"HEIGHT"].into_iter().enumerate() {
            let v = w.gff_scalar(gff, e, label, INT)?.unwrap_or(0);
            w.w32(this + 4 * i as u32, v)?;
        }
    }
    Ok(0)
}

pub fn intersection(w: &mut dyn World, _: u32, args: &[u32]) -> Res<u32> {
    let (out, x, y) = (a(args, 0), a(args, 1), a(args, 2));
    let e = rect::intersection(w.rext(x)?, w.rext(y)?);
    w.wext(out, e)?;
    Ok(out)
}

pub fn union(w: &mut dyn World, _: u32, args: &[u32]) -> Res<u32> {
    let (out, x, y) = (a(args, 0), a(args, 1), a(args, 2));
    let e = rect::union(w.rext(x)?, w.rext(y)?);
    w.wext(out, e)?;
    Ok(out)
}

// --- CSWGuiControl ------------------------------------------------------------------------------

/// CSWGuiControl::SetActive: flags bit 0.
pub fn control_set_active(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    w.wbits(this + control::FLAGS, 1, a(args, 0))?;
    Ok(0)
}

pub fn set_rect(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let e = w.rext(a(args, 0))?;
    w.wext(this + 4, e)?;
    Ok(0)
}

pub fn get_height(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    w.r32(this + 0x10)
}

/// CSWGuiControl::HitCheckMouse: itself if shown
/// not transparent to the mouse, and (x, y) is inside or on its edge.
pub fn control_hit(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let flags = w.r32(this + control::FLAGS)?;
    let e = w.rext(this + control::EXTENT)?;
    let (x, y) = (a(args, 0) as i32, a(args, 1) as i32);
    let hit = flags & control::VISIBLE != 0 && flags & control::MOUSE_TRANSPARENT == 0 && e.contains_inclusive(x, y);
    Ok(if hit { this } else { 0 })
}

/// CSWGuiControl::Load: the extent (then SetExtent), ID
/// and the parent control (Obj_ParentID, looked up in the panel holding it).
pub fn control_load(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (gff, sp) = (a(args, 0), a(args, 1));
    w.tcall(F_EXTENT_LOAD, this + 4, &[gff, sp])?;
    w.vcall(this, 0x04, &[this + 4])?;
    let s = w.r32(sp)?;
    let id = w.gff_scalar(gff, s, b"ID", INT)?.unwrap_or(u32::MAX);
    w.w32(this + control::ID, id)?;
    let parent_id = w.gff_scalar(gff, s, b"Obj_ParentID", INT)?.unwrap_or(u32::MAX);
    if parent_id != u32::MAX {
        let parent = w.r32(this + control::PARENT)?;
        let panel = w.vcall(parent, 0x28, &[])?;
        if panel != 0 {
            let c = w.tcall(F_PANEL_GET_CONTROL, panel, &[parent_id])?;
            w.w32(this + control::PARENT_CONTROL, c)?;
            w.tcall(F_ADD_CHILD_CONTROL, c, &[this])?;
        }
    }
    Ok(0)
}

/// CSWGuiControl::Load: sets the
/// parent, then loads from the named sub-struct, if there is one.
pub fn control_load_named(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (parent, gff, sp, name) = (a(args, 0), a(args, 1), a(args, 2), a(args, 3));
    w.w32(this + control::PARENT, parent)?;
    let label = w.exo_get(name)?;
    let s = w.r32(sp)?;
    if let Some(sub) = w.gff_struct(gff, s, &label)? {
        let cell = w.scratch(4)?;
        w.w32(cell, sub)?;
        w.vcall(this, 0x48, &[gff, cell])?;
    }
    Ok(0)
}

/// (parent, CResGFF *, CResList *, CExoString *tag): loads from the first
/// element of the list whose TAG is `tag` (CExoString ==: exact, empty equals null).
pub fn control_load_tagged(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (parent, gff, list_at, tag_at) = (a(args, 0), a(args, 1), a(args, 2), a(args, 3));
    w.w32(this + control::PARENT, parent)?;
    let list: [u8; 20] = w.rbytes(list_at)?;
    let count = w.gff_list_count(gff, &list)? as i32;
    let tag = w.exo_get(tag_at)?;
    for i in 0..count.max(0) {
        // GetListElement's out-parameter keeps its last value when it fails.
        let Some(element) = w.gff_list_element(gff, &list, i as u32)? else {
            return Err(Stop::Declined("list element the game would read uninitialized"));
        };
        let found = w.gff_string(gff, element, b"TAG")?.unwrap_or_default();
        if found == tag {
            let cell = w.scratch(4)?;
            w.w32(cell, element)?;
            w.vcall(this, 0x48, &[gff, cell])?;
            return Ok(0);
        }
    }
    Ok(0)
}

/// CSWGuiControl::AddEvent: replaces the event's handler
/// removes it (null handler), or adds one.
pub fn control_add_event(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (event, target, handler) = (a(args, 0), a(args, 1), a(args, 2));
    let count = w.ri32(this + control::EVENTS + 4)?;
    for i in 0..count.max(0) {
        let entry = w.r32(this + control::EVENTS)?.wrapping_add(i as u32 * 12);
        if w.r32(entry + 8)? == event {
            if handler != 0 {
                w.w32(entry, target)?;
                w.w32(entry + 4, handler)?;
            } else {
                w.tcall(addr::EVENT_LIST_DELETE_AT, this + control::EVENTS, &[i as u32])?;
            }
            return Ok(0);
        }
    }
    if handler != 0 {
        w.tcall(addr::EVENT_LIST_ADD, this + control::EVENTS, &[target, handler, event])?;
    }
    Ok(0)
}

/// (event, CSWGuiObject **target, handler *): the event's handler.
pub fn control_get_event(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (event, target_out, handler_out) = (a(args, 0), a(args, 1), a(args, 2));
    let count = w.ri32(this + control::EVENTS + 4)?;
    for i in 0..count.max(0) {
        let entry = w.r32(this + control::EVENTS)?.wrapping_add(i as u32 * 12);
        if w.r32(entry + 8)? == event {
            if target_out != 0 {
                let t = w.r32(entry)?;
                w.w32(target_out, t)?;
            }
            if handler_out != 0 {
                let h = w.r32(entry + 4)?;
                w.w32(handler_out, h)?;
            }
            return Ok(1);
        }
    }
    if target_out != 0 {
        w.w32(target_out, 0)?;
    }
    if handler_out != 0 {
        w.w32(handler_out, 0)?;
    }
    Ok(0)
}

/// CSWGuiControl::HandleInputEvent: events 0 and 1 highlight and
/// unhighlight; then the event's handler ( on its target
/// with the control) if it has one.
pub fn control_handle_input(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (event, down) = (a(args, 0), a(args, 1));
    if down != 0 {
        if event == 0 {
            w.vcall(this, 0x40, &[1])?;
        } else if event == 1 && w.r32(this + control::FLAGS)? & control::ACTIVE != 0 {
            w.vcall(this, 0x40, &[0])?;
        }
    }
    let count = w.ri32(this + control::EVENTS + 4)?;
    for i in 0..count.max(0) {
        let entry = w.r32(this + control::EVENTS)?.wrapping_add(i as u32 * 12);
        if w.r32(entry + 8)? == event && w.r32(entry + 4)? != 0 {
            w.w32(this + control::LAST_EVENT, event)?;
            w.w32(this + control::LAST_EVENT_ARG, down)?;
            let (target, handler) = (w.r32(entry)?, w.r32(entry + 4)?);
            w.tcall(handler, target, &[this])?;
            return Ok(0);
        }
    }
    Ok(0)
}

/// CSWGuiControl::HandleFocusChange: on focus, tells the panel holding it
/// first playing sound 1 unless it was already
/// highlighted.
pub fn control_focus_change(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    if a(args, 0) == 0 {
        return Ok(0);
    }
    let parent = w.r32(this + control::PARENT)?;
    if parent == 0 {
        return Ok(0);
    }
    let panel = w.vcall(parent, 0x28, &[])?;
    if panel == 0 {
        return Ok(0);
    }
    if w.r32(this + control::FLAGS)? & control::ACTIVE == 0 {
        let manager = w.r32(addr::MANAGER)?;
        w.tcall(F_PLAY_GUI_SOUND, manager, &[1])?;
    }
    w.vcall(panel, 0x08, &[this, 0])?;
    Ok(0)
}

/// CSWGuiControl::HandleMouseOver: restarts the tooltip timer, or takes down
/// the control's tooltip when the mouse leaves.
pub fn control_mouse_over(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    if a(args, 0) != 0 {
        let manager = w.r32(addr::MANAGER)?;
        w.tcall(F_RESET_TOOLTIP_TIMER, manager, &[])?;
    } else if w.r32(this + control::FLAGS)? & control::TOOLTIP_SHOWN != 0 {
        w.tcall(F_CONTROL_REMOVE_TOOLTIP, this, &[])?;
    }
    Ok(0)
}

/// CSWGuiControl::GetIsSelectable: enabled (and, in a list box, the list box is
/// enabled) and navigable.
pub fn control_is_selectable(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let parent = w.r32(this + control::PARENT)?;
    if parent != 0 && w.vcall(parent, 0x2c, &[])? != 0 {
        let list = w.vcall(parent, 0x2c, &[])?;
        if w.r32(list + control::FLAGS)? & control::ENABLED == 0 {
            return Ok(0);
        }
        return Ok((w.vcall(this, 0x4c, &[])? != 0) as u32);
    }
    if w.r32(this + control::FLAGS)? & control::ENABLED == 0 {
        return Ok(0);
    }
    Ok((w.vcall(this, 0x4c, &[])? != 0) as u32)
}

fn mouse_down(w: &mut dyn World, this: u32, parent_slot: u32, kind: u32) -> Res<u32> {
    if w.vcall(this, 0x80, &[])? == 0 {
        let p = w.tcall(F_GET_SELECTABLE_PARENT, this, &[])?;
        if p != 0 {
            w.vcall(p, parent_slot, &[])?;
            return Ok(0);
        }
    }
    let manager = w.r32(addr::MANAGER)?;
    w.tcall(F_CAPTURE_MOUSE, manager, &[this, kind])?;
    Ok(0)
}

pub fn control_lmouse_down(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    mouse_down(w, this, 0x18, 1)
}

pub fn control_rmouse_down(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    mouse_down(w, this, 0x84, 4)
}

/// CSWGuiControl::HandleLMouseUp: if the mouse is still on it (or on a control it
/// is the selectable parent of): event 0x1f9 while the left button is down, and the click (0x27)
/// if enabled. Then releases the mouse and tells itself.
pub fn control_lmouse_up(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let manager = w.r32(addr::MANAGER)?;
    if on_it(w, this, manager)? {
        if w.r32(manager + manager::FLAGS)? & 1 != 0 {
            w.vcall(this, 0x3c, &[0x1f9, 1])?;
        }
        if w.r32(this + control::FLAGS)? & control::ENABLED != 0 {
            w.vcall(this, 0x3c, &[0x27, 1])?;
        }
    }
    w.tcall(F_RELEASE_MOUSE, manager, &[this])?;
    w.vcall(this, 0x14, &[])?;
    Ok(0)
}

/// CSWGuiControl::HandleRMouseUp: likewise with event 0x44.
pub fn control_rmouse_up(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let manager = w.r32(addr::MANAGER)?;
    if on_it(w, this, manager)? && w.r32(this + control::FLAGS)? & control::ENABLED != 0 {
        w.vcall(this, 0x3c, &[0x44, 1])?;
    }
    w.tcall(F_RELEASE_MOUSE, manager, &[this])?;
    w.vcall(this, 0x14, &[])?;
    Ok(0)
}

/// Whether the manager's hovered control is `this` or has it as its selectable parent.
fn on_it(w: &mut dyn World, this: u32, manager: u32) -> Res<bool> {
    let hover = w.r32(manager + manager::HOVER)?;
    if hover == 0 {
        return Ok(false);
    }
    if hover == this {
        return Ok(true);
    }
    Ok(w.tcall(F_GET_SELECTABLE_PARENT, hover, &[])? == this)
}

/// CSWGuiControl::AddChildControl.
pub fn control_add_child(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    w.tcall(addr::PTR_LIST_ADD, this + control::CHILDREN, &[a(args, 0)])?;
    Ok(0)
}

/// CSWGuiControl::GetIsChild.
pub fn control_is_child(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let count = w.ri32(this + control::CHILDREN + 4)?;
    let data = w.r32(this + control::CHILDREN)?;
    for i in 0..count.max(0) {
        if w.r32(data.wrapping_add(4 * i as u32))? == a(args, 0) {
            return Ok(1);
        }
    }
    Ok(0)
}

pub fn control_selectable_parent(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let mut c = this;
    for _ in 0..10_000 {
        c = w.r32(c + control::PARENT_CONTROL)?;
        if c == 0 {
            return Ok(0);
        }
        if w.vcall(c, 0x80, &[])? != 0 {
            return Ok(c);
        }
    }
    Err(Stop::Declined("parent control cycle"))
}

/// CSWGuiControl::SetEnabled: flags bit 3.
pub fn control_set_enabled(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    w.wbits(this + control::FLAGS, control::ENABLED, (a(args, 0) & 1) << 3)?;
    Ok(0)
}

pub fn control_remove_tooltip(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let manager = w.r32(addr::MANAGER)?;
    w.tcall(F_REMOVE_TOOLTIP, manager, &[])?;
    w.wbits(this + control::FLAGS, control::TOOLTIP_SHOWN, 0)?;
    Ok(0)
}

// --- CSWGuiNavigable ------------------------------------------------------------------------------

/// (direction 0-3 up/left/down/right, target): sets a navigation target.
pub fn nav_set(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let i = a(args, 0) as i32;
    if (0..4).contains(&i) {
        w.w32(this + navigable::MOVE + 4 * i as u32, a(args, 1))?;
    }
    Ok(0)
}

/// (direction): a navigation target (0 for a bad direction).
pub fn nav_get(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let i = a(args, 0) as i32;
    if (0..4).contains(&i) { w.r32(this + navigable::MOVE + 4 * i as u32) } else { Ok(0) }
}

/// CSWGuiNavigable::HandleMouseOver: highlights itself (event 0, with sound
/// 1) unless it already is, or unhighlights (event 1); then CSWGuiControl's.
pub fn nav_mouse_over(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let over = a(args, 0);
    if over == 0 {
        w.vcall(this, 0x3c, &[1, 1])?;
    } else if w.r32(this + control::FLAGS)? & control::ACTIVE == 0 {
        w.vcall(this, 0x3c, &[0, 1])?;
        let manager = w.r32(addr::MANAGER)?;
        w.tcall(F_PLAY_GUI_SOUND, manager, &[1])?;
    }
    w.tcall(F_CONTROL_MOUSE_OVER, this, &[over])?;
    Ok(0)
}

/// The navigation target slot (0 up, 1 left, 2 down, 3 right) for a direction event.
pub fn nav_direction(event: u32) -> Option<u32> {
    match event {
        0x2f | 0x3f => Some(1),
        0x30 | 0x40 => Some(3),
        0x31 | 0x3d => Some(0),
        0x32 | 0x3e => Some(2),
        _ => None,
    }
}

/// CSWGuiNavigable::HandleInputEvent: a direction moves to the next
/// enabled control that way (skipping disabled ones), made the panel's active control
/// then CSWGuiControl's.
pub fn nav_handle_input(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (event, down) = (a(args, 0), a(args, 1));
    if down != 0 {
        let mut c = this;
        let mut steps = 0;
        loop {
            if c == 0 || w.vcall(c, 0x4c, &[])? == 0 {
                break;
            }
            let moves = w.vcall(c, 0x4c, &[])? + navigable::MOVE;
            if let Some(k) = nav_direction(event) {
                c = w.r32(moves + 4 * k)?;
            }
            if c == 0 || w.r32(c + control::FLAGS)? & control::ENABLED != 0 || c == this {
                break;
            }
            steps += 1;
            if steps > 10_000 {
                return Err(Stop::Declined("navigation cycle"));
            }
        }
        let parent = w.r32(this + control::PARENT)?;
        if c != 0 && parent != 0 && c != this {
            w.vcall(parent, 0x08, &[c, 1])?;
        }
    }
    w.tcall(F_CONTROL_HANDLE_INPUT, this, &[event, down])?;
    Ok(0)
}

/// CSWGuiNavigable::Load: MOVETO's LEFT, RIGHT, UP, DOWN (INT, default 0), then
/// CSWGuiControl::Load.
pub fn nav_load(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (gff, sp) = (a(args, 0), a(args, 1));
    let s = w.r32(sp)?;
    if let Some(m) = w.gff_struct(gff, s, b"MOVETO")? {
        for (label, at) in [(&b"LEFT"[..], navigable::LEFT), (b"RIGHT", navigable::RIGHT), (b"UP", navigable::UP), (b"DOWN", navigable::DOWN)] {
            let v = w.gff_scalar(gff, m, label, INT)?.unwrap_or(0);
            w.w32(this + at, v)?;
        }
    }
    w.tcall(F_CONTROL_LOAD, this, &[gff, sp])?;
    Ok(0)
}

// --- CSWGuiPanel's lookups ------------------------------------------------------------------------

pub fn panel_active(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    w.r32(this + panel::ACTIVE)
}

pub fn panel_button_a(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    w.vcall(this, 0x3c, &[0x27, 1])?;
    Ok(0)
}
pub fn panel_button_b(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    w.vcall(this, 0x3c, &[0x28, 1])?;
    Ok(0)
}
pub fn panel_button_x(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    w.vcall(this, 0x3c, &[0x29, 1])?;
    Ok(0)
}
pub fn panel_button_y(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    w.vcall(this, 0x3c, &[0x2a, 1])?;
    Ok(0)
}
pub fn panel_button_black(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    w.vcall(this, 0x3c, &[0x2b, 1])?;
    Ok(0)
}

/// CSWGuiPanel::HandleInputEvent: to the active control.
pub fn panel_handle_input(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let active = w.r32(this + panel::ACTIVE)?;
    if active != 0 {
        w.vcall(active, 0x3c, &[a(args, 0), a(args, 1)])?;
    }
    Ok(0)
}

/// GetExtentAccountingForPanelOffset's adjustment, on an extent: a panel that isn't
/// full screen is moved right by half of (GUI width - 640) with CENTER_X, down by half of
/// (GUI height - 480) with CENTER_Y.
pub fn panel_offset(e: Extent, flags: u32, gui_width: i16, gui_height: i16) -> Extent {
    let mut e = e;
    if flags & panel::FULL_SCREEN == 0 {
        if flags & panel::CENTER_X != 0 {
            e.left = (i32::from(gui_width) - 640) / 2 + e.left;
        }
        if flags & panel::CENTER_Y != 0 {
            e.top = (i32::from(gui_height) - 480) / 2 + e.top;
        }
    }
    e
}

/// CSWGuiPanel::GetExtentAccountingForPanelOffset.
pub fn panel_offset_extent(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let e = w.rext(this + panel::EXTENT)?;
    let flags = w.r32(this + panel::FLAGS)?;
    let out = a(args, 0);
    w.wext(out, e)?;
    if flags & panel::FULL_SCREEN == 0 && flags & (panel::CENTER_X | panel::CENTER_Y) != 0 {
        let m = w.r32(this + panel::MANAGER)?;
        let (gw, gh) = (w.ri16(m + manager::WIDTH)?, w.ri16(m + manager::HEIGHT)?);
        // The game reads the manager only for the offsets it applies.
        let o = panel_offset(e, flags, gw, gh);
        if flags & panel::CENTER_X != 0 {
            w.wi32(out, o.left)?;
        }
        if flags & panel::CENTER_Y != 0 {
            w.wi32(out + 4, o.top)?;
        }
    }
    Ok(0)
}

/// The legacy shift of mouse positions for panels not yet SCALED: half of (window - 640x480).
fn legacy_shift(w: &mut dyn World) -> Res<(i32, i32)> {
    let (sw, sh) = (w.ri32(addr::SCREEN_WIDTH)?, w.ri32(addr::SCREEN_HEIGHT)?);
    Ok((sw.wrapping_sub(640) / 2, sh.wrapping_sub(480) / 2))
}

/// The panel's extent for mouse tests, and the mouse position adjusted for it.
fn panel_space(w: &mut dyn World, this: u32, x: i32, y: i32) -> Res<(Extent, i32, i32)> {
    let mut e = w.rext(this + panel::EXTENT)?;
    let (mut x, mut y) = (x, y);
    if w.r32(this + panel::FLAGS)? & panel::SCALED == 0 {
        let (dx, dy) = legacy_shift(w)?;
        x = x.wrapping_sub(dx);
        y = y.wrapping_sub(dy);
    } else {
        let cell = w.scratch(16)?;
        w.tcall(F_PANEL_OFFSET_EXTENT, this, &[cell])?;
        e = w.rext(cell)?;
    }
    Ok((e, x, y))
}

/// CSWGuiPanel's HitCheckMouse: if the point is on
/// the panel, the frontmost control (last in the list first) whose HitCheckMouse (dispatch table
/// in the panel's coordinates) answers.
pub fn panel_hit(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    if w.r32(this + panel::FLAGS)? & panel::VISIBLE == 0 {
        return Ok(0);
    }
    let (e, x, y) = panel_space(w, this, a(args, 0) as i32, a(args, 1) as i32)?;
    if !e.contains_inclusive(x, y) {
        return Ok(0);
    }
    let (lx, ly) = (x.wrapping_sub(e.left), y.wrapping_sub(e.top));
    let count = w.ri32(this + panel::CONTROL_COUNT)?;
    let mut i = count.wrapping_sub(1);
    while i >= 0 {
        let c = w.elem(this + panel::CONTROLS, i)?;
        if c != 0 {
            let hit = w.vcall(c, 0x44, &[lx as u32, ly as u32])?;
            if hit != 0 {
                return Ok(hit);
            }
        }
        i -= 1;
    }
    Ok(0)
}

/// CSWGuiPanel::GetLocalMouseCoords: the manager's mouse position
/// in the panel's coordinates.
pub fn panel_local_mouse(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let manager = w.r32(addr::MANAGER)?;
    let (mx, my) = (w.ri32(manager + manager::MOUSE_X)?, w.ri32(manager + manager::MOUSE_Y)?);
    let (px, py) = (a(args, 0), a(args, 1));
    w.wi32(px, mx)?;
    w.wi32(py, my)?;
    let (e, x, y) = panel_space(w, this, mx, my)?;
    w.wi32(px, x.wrapping_sub(e.left))?;
    w.wi32(py, y.wrapping_sub(e.top))?;
    Ok(0)
}

/// CSWGuiPanel::GetControl: the control at an index below the count (the
/// game doesn't check for negatives).
pub fn panel_get_control(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let i = a(args, 0) as i32;
    if i < w.ri32(this + panel::CONTROL_COUNT)? {
        let data = w.r32(this + panel::CONTROLS)?;
        w.r32(data.wrapping_add((i as u32).wrapping_mul(4)))
    } else {
        Ok(0)
    }
}

/// CSWGuiPanel::AddControl: appended unless already there; its parent
/// becomes the panel.
pub fn panel_add_control(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let c = a(args, 0);
    if w.tcall(F_LIST_INDEX_OF, this + panel::CONTROLS, &[c])? as i32 == -1 {
        w.w32(c + control::PARENT, this)?;
        w.tcall(addr::PTR_LIST_ADD, this + panel::CONTROLS, &[c])?;
    }
    Ok(0)
}

/// (control): moves a control to the end of the list (drawn last, hit first).
pub fn panel_control_to_front(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let c = a(args, 0);
    let i = w.tcall(F_LIST_INDEX_OF, this + panel::CONTROLS, &[c])?;
    if i as i32 != -1 {
        w.tcall(addr::PTR_LIST_DEL_INDEX, this + panel::CONTROLS, &[i])?;
        w.tcall(addr::PTR_LIST_ADD, this + panel::CONTROLS, &[c])?;
    }
    Ok(0)
}

/// (control): moves a control to the front of the list (drawn first).
pub fn panel_control_to_back(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let c = a(args, 0);
    let i = w.tcall(F_LIST_INDEX_OF, this + panel::CONTROLS, &[c])?;
    if i as i32 != -1 {
        w.tcall(addr::PTR_LIST_DEL_INDEX, this + panel::CONTROLS, &[i])?;
        w.tcall(F_LIST_INSERT, this + panel::CONTROLS, &[c, 0])?;
    }
    Ok(0)
}

/// CSWGuiPanel::SetVisible: flags bit 2, then the manager decides again
/// what to draw.
pub fn panel_set_visible(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    w.wbits(this + panel::FLAGS, panel::VISIBLE, (a(args, 0) & 1) << 2)?;
    let m = w.r32(this + panel::MANAGER)?;
    if m != 0 {
        w.tcall(F_DETERMINE_NEED_TO_DRAW, m, &[])?;
    }
    Ok(0)
}

pub fn panel_reset_fonts(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    if w.r32(this + panel::FONTS)? != 0 {
        let count = w.ri32(this + panel::CONTROL_COUNT)?;
        for i in 0..count.max(0) {
            let c = w.elem(this + panel::CONTROLS, i)?;
            if c != 0 {
                w.vcall(c, 0x8c, &[])?;
            }
        }
    }
    Ok(0)
}

/// (StopLoadFromLayout's): turns every navigable control's MOVETO IDs into the
/// panel's controls (null for an ID out of range).
pub fn panel_resolve_moves(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let count = w.ri32(this + panel::CONTROL_COUNT)?;
    for i in 0..count.max(0) {
        let c = w.elem(this + panel::CONTROLS, i)?;
        if c != 0 && w.vcall(c, 0x4c, &[])? != 0 {
            for k in 0..4u32 {
                let id = w.tcall(F_NAV_GET, c, &[k])? as i32;
                let target = if id < 0 || count <= id { 0 } else { w.elem(this + panel::CONTROLS, id)? };
                w.tcall(F_NAV_SET, c, &[k, target])?;
            }
        }
    }
    Ok(0)
}

// --- CExoArrayList helpers in the GUI's range ------------------------------------------------------

/// CExoArrayList<int>::indexOf: -1 if absent.
pub fn list_index_of(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let count = w.ri32(this + 4)?;
    let data = w.r32(this)?;
    for i in 0..count.max(0) {
        if w.r32(data.wrapping_add(4 * i as u32))? == a(args, 0) {
            return Ok(i as u32);
        }
    }
    Ok(u32::MAX)
}

/// CExoArrayList<pointer>::Insert: Add, then shift up to `index`.
pub fn list_insert(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (value, index) = (a(args, 0), a(args, 1) as i32);
    let mut i = w.ri32(this + 4)?;
    w.tcall(addr::PTR_LIST_ADD, this, &[value])?;
    let data = w.r32(this)?;
    while index < i {
        let prev = w.r32(data.wrapping_add(4 * (i - 1) as u32))?;
        w.w32(data.wrapping_add(4 * i as u32), prev)?;
        i -= 1;
    }
    w.w32(data.wrapping_add((index as u32).wrapping_mul(4)), value)?;
    Ok(0)
}

/// (left, top, width, height): CExoArrayList<CSWGuiExtent>::Add.
pub fn extent_list_add(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (count, capacity) = (w.ri32(this + 4)?, w.ri32(this + 8)?);
    if count == capacity {
        let grown = if capacity == 0 { 0x10 } else { capacity << 1 };
        w.tcall(F_EXTENT_LIST_ALLOCATE, this, &[grown as u32])?;
    }
    let count = w.ri32(this + 4)?;
    let at = w.r32(this)?.wrapping_add(count as u32 * 16);
    for i in 0..4 {
        w.w32(at + 4 * i, a(args, i as usize))?;
    }
    w.wi32(this + 4, count + 1)?;
    Ok(0)
}

// --- CSWGuiManager's lookups ------------------------------------------------------------------------

/// CSWGuiManager::GetPosInModalStack: -1 if absent.
pub fn manager_modal_pos(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let count = w.ri32(this + manager::MODAL + 4)?;
    for i in 0..count.max(0) {
        if w.elem(this + manager::MODAL, i)? == a(args, 0) {
            return Ok(i as u32);
        }
    }
    Ok(u32::MAX)
}

/// CSWGuiManager::GetPosInPanelList: -1 if absent (null entries never
/// match).
pub fn manager_panel_pos(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let count = w.ri32(this + manager::PANELS + 4)?;
    for i in 0..count.max(0) {
        let p = w.elem(this + manager::PANELS, i)?;
        if p != 0 && p == a(args, 0) {
            return Ok(i as u32);
        }
    }
    Ok(u32::MAX)
}

pub fn manager_has_panel(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    Ok((w.tcall(F_MANAGER_PANEL_POS, this, &[a(args, 0)])? as i32 != -1) as u32)
}

/// CSWGuiManager::HitCheckMouse (x, y, CSWGuiPanel **panel, CSWGuiControl
/// **control, unused): with a modal panel up, only the top one; otherwise every
/// panel, front (last) to back. Returns the control.
pub fn manager_hit(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (x, y, panel_out, control_out) = (a(args, 0), a(args, 1), a(args, 2), a(args, 3));
    let modal = w.ri32(this + manager::MODAL + 4)?;
    if modal == 0 {
        let count = w.ri32(this + manager::PANELS + 4)?;
        let mut i = count.wrapping_sub(1);
        while i >= 0 {
            let p = w.elem(this + manager::PANELS, i)?;
            if p == 0 || w.r32(p + panel::FLAGS)? & panel::VISIBLE == 0 {
                i -= 1;
                continue;
            }
            let hit = w.vcall(p, 0x40, &[x, y])?;
            if hit != 0 {
                if panel_out != 0 {
                    let p = w.elem(this + manager::PANELS, i)?;
                    w.w32(panel_out, p)?;
                }
                if control_out != 0 {
                    w.w32(control_out, hit)?;
                }
                return Ok(1);
            }
            i -= 1;
        }
        if panel_out != 0 {
            w.w32(panel_out, 0)?;
        }
        if control_out != 0 {
            w.w32(control_out, 0)?;
        }
        return Ok(0);
    }
    let top_at = w.r32(this + manager::MODAL)?.wrapping_add(4 * (modal - 1) as u32);
    let top = w.r32(top_at)?;
    let hit = w.vcall(top, 0x40, &[x, y])?;
    if panel_out != 0 {
        let v = if hit == 0 { 0 } else { w.r32(top_at)? };
        w.w32(panel_out, v)?;
    }
    if control_out != 0 {
        w.w32(control_out, hit)?;
    }
    Ok(hit)
}

/// (panel): whether `panel` is the frontmost panel not marked for removal (the
/// modal stack first).
pub fn manager_is_front(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    for (list, count_at) in [(manager::MODAL, manager::MODAL + 4), (manager::PANELS, manager::PANELS + 4)] {
        let mut i = w.ri32(this + count_at)?.wrapping_sub(1);
        while i >= 0 {
            let p = w.elem(this + list, i)?;
            if (w.r32(p + panel::FLAGS)? >> panel::REMOVE_SHIFT) & 3 == 0 {
                return Ok((p == a(args, 0)) as u32);
            }
            i -= 1;
        }
    }
    Ok(0)
}

/// CSWGuiManager::PlayGuiSound: plays guisounds.2da's sound, if loaded.
pub fn manager_play_sound(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let i = a(args, 0) as u8 as i8 as i32;
    if i != -1 && i < w.r8(this + manager::SOUND_COUNT)? as i8 as i32 {
        let sounds = w.r32(this + manager::SOUNDS)?;
        if sounds != 0 {
            let s = w.r32(sounds.wrapping_add((i as u32).wrapping_mul(4)))?;
            if s != 0 {
                w.tcall(addr::SOUND_PLAY, s, &[])?;
            }
        }
    }
    Ok(0)
}

/// CSWGuiManager::CaptureMouse: the previous captor is told it lost
/// the mouse.
pub fn manager_capture(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let old = w.r32(this + manager::CAPTURE)?;
    if old != 0 {
        w.vcall(old, 0x14, &[])?;
    }
    w.w32(this + manager::CAPTURE, a(args, 0))?;
    w.w32(this + manager::CAPTURE_KIND, a(args, 1))?;
    Ok(0)
}

/// CSWGuiManager::ReleaseMouse: if it has the mouse, it's released and
/// told so; the capture kind is cleared either way.
pub fn manager_release(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let c = a(args, 0);
    if c != 0 && w.r32(this + manager::CAPTURE)? == c {
        w.w32(this + manager::CAPTURE, 0)?;
        w.vcall(c, 0x14, &[])?;
    }
    w.w32(this + manager::CAPTURE_KIND, 0)?;
    Ok(0)
}

pub fn safe_margin(w: &mut dyn World, _: u32, args: &[u32]) -> Res<u32> {
    w.w32(a(args, 0), 0x30)?;
    w.w32(a(args, 1), 0x24)?;
    Ok(0)
}

/// CSWGuiManager::StoreCurrentMousePosition.
pub fn manager_store_mouse(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let (x, y) = (w.r32(this + manager::MOUSE_X)?, w.r32(this + manager::MOUSE_Y)?);
    w.w32(this + manager::STORED_X, x)?;
    w.w32(this + manager::STORED_Y, y)?;
    Ok(0)
}

// The functions these call, by address.
pub const F_EXTENT_LOAD: u32 = 0x0040_e2c0;
pub const F_PANEL_GET_CONTROL: u32 = 0x0040_fea0;
pub const F_ADD_CHILD_CONTROL: u32 = 0x0041_9330;
pub const F_PLAY_GUI_SOUND: u32 = 0x0041_22a0;
pub const F_RESET_TOOLTIP_TIMER: u32 = 0x0041_3f90;
pub const F_REMOVE_TOOLTIP: u32 = 0x0041_3f00;
pub const F_CONTROL_REMOVE_TOOLTIP: u32 = 0x0041_9710;
pub const F_GET_SELECTABLE_PARENT: u32 = 0x0041_93a0;
pub const F_CAPTURE_MOUSE: u32 = 0x0041_3420;
pub const F_RELEASE_MOUSE: u32 = 0x0041_3460;
pub const F_CONTROL_MOUSE_OVER: u32 = 0x0041_9060;
pub const F_CONTROL_HANDLE_INPUT: u32 = 0x0041_8c50;
pub const F_CONTROL_LOAD: u32 = 0x0041_8f20;
pub const F_PANEL_OFFSET_EXTENT: u32 = 0x0041_0020;
pub const F_LIST_INDEX_OF: u32 = 0x0041_42e0;
pub const F_LIST_INSERT: u32 = 0x0041_4280;
pub const F_DETERMINE_NEED_TO_DRAW: u32 = 0x0041_1170;
pub const F_NAV_GET: u32 = 0x0041_8720;
pub const F_NAV_SET: u32 = 0x0041_86f0;
pub const F_MANAGER_PANEL_POS: u32 = 0x0041_0890;
pub const F_EXTENT_LIST_ALLOCATE: u32 = 0x0042_17a0;
pub const F_PANEL_LOCAL_MOUSE: u32 = 0x0040_fed0;

// --- CExoArrayList operations the twin models (the game's, outside the GUI's code) ---------------

/// (CExoArrayList<T*>::Add): grown to double (16 at first) when full.
pub fn ptr_list_add(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    grow_if_full(w, this, 4)?;
    let n = w.r32(this + 4)?;
    let data = w.r32(this)?;
    w.w32(data.wrapping_add(n.wrapping_mul(4)), a(args, 0))?;
    w.w32(this + 4, n.wrapping_add(1))?;
    Ok(0)
}

/// A full list's Allocate(double): a new block (operator new), the entries copied, the old one
/// deleted.
fn grow_if_full(w: &mut dyn World, this: u32, size: u32) -> Res<()> {
    let (n, cap) = (w.r32(this + 4)?, w.r32(this + 8)?);
    if n != cap {
        return Ok(());
    }
    let grown = if cap == 0 { 0x10 } else { cap << 1 };
    allocate(w, this, grown, size, false)
}

/// `constructed`: the elements are constructed in the new block first (CSWGuiExtent's
/// constructor zeroes all four ints; pointers have none, and their new block keeps what the
/// heap held beyond the count).
fn allocate(w: &mut dyn World, this: u32, grown: u32, size: u32, constructed: bool) -> Res<()> {
    let old = w.r32(this)?;
    let old_size = w.r32(this + 8)?.wrapping_mul(size);
    let new = w.ccall(addr::OPERATOR_NEW, &[grown.wrapping_mul(size)])?;
    if constructed && new != 0 {
        w.write(new, &vec![0u8; grown.wrapping_mul(size) as usize])?;
    }
    let n = w.ri32(this + 4)?;
    let mut i = 0;
    while i < n {
        let mut b = vec![0u8; size as usize];
        w.read(old.wrapping_add(i as u32 * size), &mut b)?;
        w.write(new.wrapping_add(i as u32 * size), &b)?;
        i += 1;
    }
    if old != 0 {
        w.freed(old, old_size);
        w.ccall(addr::OPERATOR_DELETE, &[old])?;
    }
    w.w32(this, new)?;
    w.w32(this + 8, grown)?;
    Ok(())
}

pub fn ptr_list_del_index(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let mut i = a(args, 0) as i32;
    let n = w.ri32(this + 4)? - 1;
    w.wi32(this + 4, n)?;
    let data = w.r32(this)?;
    while i < n {
        let next = w.r32(data.wrapping_add((i as u32 + 1) * 4))?;
        w.w32(data.wrapping_add(i as u32 * 4), next)?;
        i += 1;
    }
    Ok(0)
}

/// (CExoArrayList<CSWGuiControlEvent>::Add, the 12 bytes by value).
pub fn event_list_add(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    grow_if_full(w, this, 12)?;
    let n = w.r32(this + 4)?;
    let at = w.r32(this)?.wrapping_add(n.wrapping_mul(12));
    for k in 0..3 {
        w.w32(at + 4 * k, a(args, k as usize))?;
    }
    w.w32(this + 4, n.wrapping_add(1))?;
    Ok(0)
}

/// CExoArrayList<Vector>::deleteAt.
pub fn event_list_delete_at(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let mut i = a(args, 0) as i32;
    let n = w.ri32(this + 4)? - 1;
    w.wi32(this + 4, n)?;
    let data = w.r32(this)?;
    while i < n {
        let mut b = [0u8; 12];
        w.read(data.wrapping_add((i as u32 + 1) * 12), &mut b)?;
        w.write(data.wrapping_add(i as u32 * 12), &b)?;
        i += 1;
    }
    Ok(0)
}

/// CExoArrayList<CSWGuiExtent>::Allocate.
pub fn extent_list_allocate(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    allocate(w, this, a(args, 0), 16, true)?;
    Ok(0)
}
