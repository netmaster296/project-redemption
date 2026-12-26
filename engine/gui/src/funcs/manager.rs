//! CSWGuiManager: the panel list and the modal stack, what gets drawn, per-frame updates,
//! resizing, tooltip timing, and the pulsing alphas.

use crate::addr;
use crate::fpu::ftol;
use crate::obj::{control, manager, panel};
use crate::world::{Mem, Res, World};

use super::a;
use super::core::{F_LIST_INDEX_OF, F_LIST_INSERT, F_MANAGER_PANEL_POS, F_PLAY_GUI_SOUND};

fn entry(w: &mut dyn World, list: u32, i: i32) -> Res<u32> {
    let data = w.r32(list)?;
    w.r32(data.wrapping_add((i as u32).wrapping_mul(4)))
}

fn removal(flags: u32) -> u32 {
    (flags >> panel::REMOVE_SHIFT) & 3
}

/// CSWGuiManager::AddPanel (panel, flags (1 modal, 2 full screen), with sound): a new
/// panel goes on top (counted if full screen), onto the modal stack if asked, and hears it was
/// added; one already up that was marked for removal is kept instead.
pub fn manager_add_panel(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (p, flags, sound) = (a(args, 0), a(args, 1), a(args, 2));
    if p == 0 {
        return Ok(0);
    }
    if sound != 0 {
        let s = w.r8(p + panel::SOUND)? as u32;
        w.tcall(F_PLAY_GUI_SOUND, this, &[s])?;
    }
    if w.tcall(F_MANAGER_PANEL_POS, this, &[p])? as i32 == -1 {
        w.wbits(p + panel::FLAGS, panel::FULL_SCREEN, ((flags & 2 != 0) as u32) << 3)?;
        if w.r32(p + panel::FLAGS)? & panel::FULL_SCREEN != 0 {
            let n = w.r8(this + manager::FULL_SCREEN_COUNT)?;
            w.w8(this + manager::FULL_SCREEN_COUNT, n.wrapping_add(1))?;
        }
        w.tcall(addr::PTR_LIST_ADD, this + manager::PANELS, &[p])?;
        if flags & 1 != 0 {
            w.tcall(F_MANAGER_PUSH_MODAL, this, &[p])?;
        }
        w.vcall(p, 0x48, &[])?;
        w.tcall(F_DETERMINE_NEED_TO_DRAW, this, &[])?;
    } else if removal(w.r32(p + panel::FLAGS)?) != 0 {
        w.wbits(p + panel::FLAGS, panel::PINNED, 0)?;
        w.wbits(p + panel::FLAGS, 0x300, 0)?;
        if flags & 1 != 0 {
            w.tcall(F_MANAGER_PUSH_MODAL, this, &[p])?;
        }
        w.vcall(p, 0x48, &[])?;
        w.tcall(F_DETERMINE_NEED_TO_DRAW, this, &[])?;
    }
    Ok(0)
}

/// CSWGuiManager::RemovePanel: off the modal stack (popped if on top) and
/// the list, told so; the hover is cleared and the mouse re-checked.
pub fn manager_remove_panel(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let p = a(args, 0);
    if p == 0 || w.tcall(F_MANAGER_PANEL_POS, this, &[p])? as i32 == -1 {
        return Ok(0);
    }
    let m = w.tcall(F_MANAGER_MODAL_POS, this, &[p])? as i32;
    if m != -1 {
        if m == w.ri32(this + manager::MODAL + 4)? - 1 {
            w.tcall(F_MANAGER_POP_MODAL, this, &[])?;
        } else {
            w.tcall(addr::PTR_LIST_DEL_INDEX, this + manager::MODAL, &[m as u32])?;
        }
    }
    w.vcall(p, 0x4c, &[])?;
    let i = w.tcall(F_MANAGER_PANEL_POS, this, &[p])? as i32;
    if i == -1 {
        return Ok(0);
    }
    w.tcall(addr::PTR_LIST_DEL_INDEX, this + manager::PANELS, &[i as u32])?;
    if w.r32(p + panel::FLAGS)? & panel::FULL_SCREEN != 0 {
        let n = w.r8(this + manager::FULL_SCREEN_COUNT)?;
        w.w8(this + manager::FULL_SCREEN_COUNT, n.wrapping_sub(1))?;
    }
    w.tcall(F_DETERMINE_NEED_TO_DRAW, this, &[])?;
    w.w32(this + manager::HOVER, 0)?;
    let (x, y) = (w.r32(this + manager::MOUSE_X)?, w.r32(this + manager::MOUSE_Y)?);
    w.tcall(F_HANDLE_MOUSE_MOVE, this, &[x, y])?;
    w.w32(this + manager::CAPTURE, 0)?;
    Ok(1)
}

/// CSWGuiManager::SendPanelToBack: unless modal, to the bottom of the list.
pub fn manager_to_back(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let p = a(args, 0);
    if w.tcall(F_LIST_INDEX_OF, this + manager::MODAL, &[p])? as i32 != -1 {
        return Ok(0);
    }
    let i = w.tcall(F_LIST_INDEX_OF, this + manager::PANELS, &[p])?;
    if i as i32 != -1 {
        w.tcall(addr::PTR_LIST_DEL_INDEX, this + manager::PANELS, &[i])?;
        w.tcall(F_LIST_INSERT, this + manager::PANELS, &[p, 0])?;
    }
    w.tcall(F_DETERMINE_NEED_TO_DRAW, this, &[])?;
    Ok(0)
}

/// (panel): onto the modal stack (added to the list first if needed); the hover
/// control unhighlighted and the edit box loses focus. 0 if it already was modal.
pub fn manager_push_modal(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let p = a(args, 0);
    if p == 0 {
        return Ok(0);
    }
    let hover = w.r32(this + manager::HOVER)?;
    if hover != 0 {
        w.vcall(hover, 0x0c, &[0])?;
    }
    if w.tcall(F_MANAGER_PANEL_POS, this, &[p])? as i32 == -1 {
        w.tcall(F_MANAGER_ADD_PANEL, this, &[p, 0, 1])?;
    }
    if w.tcall(F_MANAGER_MODAL_POS, this, &[p])? as i32 != -1 {
        return Ok(0);
    }
    let focus = w.r32(this + manager::EDIT_FOCUS)?;
    if focus != 0 {
        w.vcall(focus, 0x7c, &[0])?;
    }
    w.tcall(addr::PTR_LIST_ADD, this + manager::MODAL, &[p])?;
    Ok(1)
}

/// CSWGuiManager::PopModalPanel: the top one off the stack (returned); the new top's
/// active control gets focus.
pub fn manager_pop_modal(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let n = w.ri32(this + manager::MODAL + 4)?;
    if n == 0 {
        return Ok(0);
    }
    let top = entry(w, this + manager::MODAL, n - 1)?;
    w.tcall(addr::PTR_LIST_DEL_INDEX, this + manager::MODAL, &[(n - 1) as u32])?;
    w.tcall(F_DETERMINE_NEED_TO_DRAW, this, &[])?;
    let n = w.ri32(this + manager::MODAL + 4)?;
    if n > 0 {
        let next = entry(w, this + manager::MODAL, n - 1)?;
        if w.vcall(next, 0x44, &[])? != 0 {
            let next = entry(w, this + manager::MODAL, n - 1)?;
            let active = w.vcall(next, 0x44, &[])?;
            w.vcall(active, 0x7c, &[1])?;
        }
    }
    Ok(top)
}

/// The resolution name virtual method starts from: by the window's height.
pub fn resolution_name(height: i32) -> &'static [u8] {
    if height >= 0x4b0 {
        b"1600x1200"
    } else if height >= 0x400 {
        b"1280x1024"
    } else if height >= 0x3c0 {
        b"1280x960"
    } else if height > 0x2ff {
        b"1024x768"
    } else {
        b"800x600"
    }
}

/// CSWGuiPanel::virtual method: the resolution name plus the panel's
/// suffix.
pub fn panel_resolution(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let h = w.ri32(addr::SCREEN_HEIGHT)?;
    let mut name = resolution_name(h).to_vec();
    let i = w.r8(this + panel::SUFFIX)? as u32;
    let suffix = w.exo_get(0x00a1_b9f8 + i * 8)?;
    name.extend_from_slice(&suffix);
    let out = a(args, 0);
    w.exo_init(out, &name)?;
    Ok(out)
}

/// CSWGuiManager::DetermineNeedToDraw: from the front, visible panels are drawn
/// until a full-screen one; the rest aren't.
pub fn manager_determine_draw(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let mut covered = false;
    for (list, modal_only) in [(manager::MODAL, true), (manager::PANELS, false)] {
        let mut i = w.ri32(this + list + 4)? - 1;
        while i >= 0 {
            let p = entry(w, this + list, i)?;
            let visible = p != 0 && w.r32(p + panel::FLAGS)? & panel::VISIBLE != 0;
            let eligible = visible && (modal_only || w.tcall(F_MANAGER_MODAL_POS, this, &[p])? as i32 == -1);
            if eligible {
                if !covered {
                    w.wbits(p + panel::FLAGS, panel::DRAWN, panel::DRAWN)?;
                    if w.r32(p + panel::FLAGS)? & panel::FULL_SCREEN != 0 {
                        covered = true;
                        let tmp = w.scratch(8)?;
                        w.vcall(p, 0x68, &[tmp])?;
                        let name = w.exo_get(tmp)?;
                        w.exo_set(this + 0x74, Some(&name))?;
                        w.exo_drop(tmp)?;
                    }
                } else {
                    w.wbits(p + panel::FLAGS, panel::DRAWN, 0)?;
                }
            }
            i -= 1;
        }
    }
    Ok(0)
}

/// The panels marked for removal go (deleted when marked 2), back to front (Update's and the
/// draw loop's, chrome.rs).
pub(super) fn sweep(w: &mut dyn World, this: u32, skip_pinned: bool) -> Res<()> {
    let mut i = w.ri32(this + manager::PANELS + 4)? - 1;
    while i >= 0 {
        let p = entry(w, this + manager::PANELS, i)?;
        let flags = w.r32(p + panel::FLAGS)?;
        if !(skip_pinned && flags & panel::PINNED != 0) {
            match removal(flags) {
                2 => {
                    w.tcall(F_MANAGER_REMOVE_PANEL, this, &[p])?;
                    if p != 0 {
                        w.vcall(p, 0x00, &[1])?;
                    }
                }
                0 => {}
                _ => {
                    w.wbits(p + panel::FLAGS, panel::PINNED, 0)?;
                    w.wbits(p + panel::FLAGS, 0x300, 0)?;
                    w.tcall(F_MANAGER_REMOVE_PANEL, this, &[p])?;
                }
            }
        }
        i -= 1;
    }
    Ok(())
}

/// CSWGuiManager::Update: every visible panel not on the modal stack, then
/// every visible modal one, updates
/// then the panels marked for removal go (pinned ones stay).
pub fn manager_update(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let dt = a(args, 0);
    for (list, check_modal) in [(manager::PANELS, true), (manager::MODAL, false)] {
        let mut n = w.ri32(this + list + 4)?;
        let mut i = 0;
        while i < n {
            let p = entry(w, this + list, i)?;
            if p == 0 {
                w.tcall(addr::PTR_LIST_DEL_INDEX, this + list, &[i as u32])?;
                n -= 1;
            } else {
                if w.r32(p + panel::FLAGS)? & panel::VISIBLE != 0 && (!check_modal || w.tcall(F_MANAGER_MODAL_POS, this, &[p])? as i32 == -1) {
                    w.vcall(p, 0x38, &[dt])?;
                }
                i += 1;
            }
        }
    }
    sweep(w, this, true)?;
    Ok(0)
}

/// CSWGuiManager::SetSize: on a change the fonts are redone and the
/// safe-region panel is deleted.
pub fn manager_set_size(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (width, height) = (a(args, 0) as i32, a(args, 1) as i32);
    if w.ri16(this + manager::WIDTH)? as i32 != width || w.ri16(this + manager::HEIGHT)? as i32 != height {
        w.w16(this + manager::WIDTH, width as u16)?;
        w.w16(this + manager::HEIGHT, height as u16)?;
        w.tcall(F_UPDATE_ALL_FONTS, this, &[])?;
        let safe = w.r32(this + 0x7c)?;
        if safe != 0 {
            w.vcall(safe, 0x00, &[1])?;
            w.w32(this + 0x7c, 0)?;
            w.tcall(F_DETERMINE_NEED_TO_DRAW, this, &[])?;
        }
    }
    Ok(0)
}

/// : every panel hidden.
pub fn manager_hide_all(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let mut i = 0;
    while i < w.ri32(this + manager::PANELS + 4)? {
        let p = entry(w, this + manager::PANELS, i)?;
        w.tcall(F_PANEL_SET_VISIBLE, p, &[0])?;
        i += 1;
    }
    Ok(0)
}

/// One panel and its controls scaled for a screen resize to `(width, height)`.
/// Full-screen panels stretch to `(width, height)`; popups/modals scale proportionally by the
/// manager's screen scale ratio instead of exploding off-screen.
fn stretch_panel(w: &mut dyn World, p: u32, old_w: i32, old_h: i32, width: i32, height: i32) -> Res<()> {
    if p == 0 || width <= 0 || height <= 0 {
        return Ok(());
    }
    let e = w.rext(p + 4)?;
    if e.width <= 0 || e.height <= 0 {
        return Ok(());
    }
    let is_fullscreen = (w.r32(p + panel::FLAGS)? & panel::FULL_SCREEN) != 0
        || (e.left == 0 && e.top == 0 && old_w > 0 && old_h > 0 && e.width == old_w && e.height == old_h);
    let (sx, sy) = if is_fullscreen || old_w <= 0 || old_h <= 0 {
        ((width as f64 / e.width as f64) as f32, (height as f64 / e.height as f64) as f32)
    } else {
        ((width as f64 / old_w as f64) as f32, (height as f64 / old_h as f64) as f32)
    };
    let scale = |e: crate::rect::Extent| {
        crate::rect::Extent::new(
            ftol(e.left as f64 * sx as f64),
            ftol(e.top as f64 * sy as f64),
            ftol(e.width as f64 * sx as f64),
            ftol(e.height as f64 * sy as f64),
        )
    };
    let new_panel = scale(e);
    let at = w.scratch(16)?;
    w.wext(at, new_panel)?;
    w.vcall(p, 0x04, &[at])?;
    let b = w.r32(p + panel::BORDER)?;
    let border_ext = crate::rect::Extent::new(0, 0, new_panel.width, new_panel.height);
    w.wext(at, border_ext)?;
    w.vcall(b, 0x04, &[at])?;
    let mut i = 0;
    while i < w.ri32(p + panel::CONTROL_COUNT)? {
        let c = w.tcall(super::core::F_PANEL_GET_CONTROL, p, &[i as u32])?;
        if c != 0 {
            let c = w.tcall(super::core::F_PANEL_GET_CONTROL, p, &[i as u32])?;
            if w.vcall(c, 0x30, &[])? != 0 {
                let c = w.tcall(super::core::F_PANEL_GET_CONTROL, p, &[i as u32])?;
                let ctrl = w.vcall(c, 0x30, &[])?;
                let ce = w.rext(ctrl + 4)?;
                let at = w.scratch(16)?;
                w.wext(at, scale(ce))?;
                let c = w.tcall(super::core::F_PANEL_GET_CONTROL, p, &[i as u32])?;
                w.vcall(c, 0x04, &[at])?;
            }
        }
        i += 1;
    }
    Ok(())
}

/// (width, height): every panel (list, modal stack, and the in-game GUI's eight)
/// and its controls scaled cleanly without double-stretching modal panels.
pub fn manager_stretch_all(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (width, height) = (a(args, 0) as i32, a(args, 1) as i32);
    let old_w = i32::from(w.ri16(this + manager::WIDTH)?);
    let old_h = i32::from(w.ri16(this + manager::HEIGHT)?);
    let mut seen: Vec<u32> = Vec::new();
    for list in [manager::PANELS, manager::MODAL] {
        let mut i = 0;
        while i < w.ri32(this + list + 4)? {
            let p = entry(w, this + list, i)?;
            if p != 0 && !seen.contains(&p) {
                seen.push(p);
                stretch_panel(w, p, old_w, old_h, width, height)?;
            }
            i += 1;
        }
    }
    let app = addr::client_app(w)?;
    let gui = w.tcall(GET_IN_GAME_GUI, app, &[])?;
    if gui != 0 {
        let gui = w.tcall(GET_IN_GAME_GUI, app, &[])?;
        for k in 0..8 {
            let p = w.r32(gui + 0xc + 4 * k)?;
            if p != 0 && !seen.contains(&p) {
                seen.push(p);
                stretch_panel(w, p, old_w, old_h, width, height)?;
            }
        }
    }
    Ok(0)
}

/// CSWGuiManager::RemoveToolTip: tooltip off, timer reset, its owner panel undrawn.
pub fn manager_remove_tooltip(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    w.wbits(this + manager::FLAGS, 8, 0)?;
    w.tcall(F_RESET_TOOLTIP_TIMER, this, &[])?;
    let owner = w.r32(this + manager::TOOLTIP_OWNER)?;
    if owner != 0 {
        w.wbits(owner + panel::FLAGS, panel::DRAWN, 0)?;
        w.w32(this + manager::TOOLTIP_OWNER, 0)?;
    }
    Ok(0)
}

/// Whether the client option for tooltips is on.
fn tooltips_on(w: &mut dyn World) -> Res<bool> {
    let app = addr::client_app(w)?;
    let options = w.tcall(GET_CLIENT_OPTIONS, app, &[])?;
    Ok((w.r32(options + 0x1c)? >> 10) & 1 != 0)
}

/// CSWGuiManager::ResetToolTipTimer.
pub fn manager_reset_tooltip_timer(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    if w.r32(this + manager::TOOLTIP_DISABLED)? == 0 && tooltips_on(w)? {
        w.w32(this + manager::TOOLTIP_TIMER, 0)?;
    }
    Ok(0)
}

/// CSWGuiManager::SetTemporarilyDisableToolTip: holds tooltips off (timer
/// -1) until the mouse leaves the control (or list box item) it's on.
pub fn manager_disable_tooltip(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let disable = a(args, 0);
    if disable == 0 {
        w.tcall(F_RESET_TOOLTIP_TIMER, this, &[])?;
        w.w32(this + manager::TOOLTIP_CONTROL, 0)?;
    } else {
        w.wf32(this + manager::TOOLTIP_TIMER, -1.0)?;
        let hover = w.r32(this + manager::HOVER)?;
        if hover == 0 {
            w.w32(this + manager::TOOLTIP_CONTROL, 0)?;
        } else if w.vcall(hover, 0x70, &[])? == 0 {
            w.w32(this + manager::TOOLTIP_CONTROL, hover)?;
        } else {
            let hover = w.r32(this + manager::HOVER)?;
            let list = w.vcall(hover, 0x70, &[])?;
            let hit = w.tcall(super::controls::F_LISTBOX_HIT_LOCAL, list, &[0])?;
            w.w32(this + manager::TOOLTIP_CONTROL, hit)?;
        }
    }
    w.w32(this + manager::TOOLTIP_DISABLED, disable)?;
    Ok(0)
}

/// : the mouse checked again (HitCheckMouse); a different control under it
/// unhighlights the old one; the tooltip flag drops when the hover changed since
/// the last check.
pub fn manager_recheck_hover(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let (x, y) = (w.r32(this + manager::MOUSE_X)?, w.r32(this + manager::MOUSE_Y)?);
    let (pp, cp) = (w.scratch(4)?, w.scratch(4)?);
    w.tcall(F_MANAGER_HIT, this, &[x, y, pp, cp, 0])?;
    let c = w.r32(cp)?;
    let hover = w.r32(this + manager::HOVER)?;
    if c != hover {
        if hover != 0 {
            w.vcall(hover, 0x0c, &[0])?;
        }
        w.w32(this + manager::HOVER, c)?;
    }
    if w.r32(this + manager::HOVER)? != w.r32(this + manager::LAST_HOVER)? {
        w.wbits(this + manager::FLAGS, 1, 0)?;
    }
    w.w32(this + manager::LAST_HOVER, c)?;
    Ok(0)
}

/// CSWGuiManager::CaptureMouse's partner for the wheel and buttons lives in the game (input
/// dispatch); these are the pulsing alphas the borders, images and texts use.
///
/// (float dt): the pulse between 1 and 0.4 over 0.75 s, each way.
pub fn pulse(w: &mut dyn World, _: u32, args: &[u32]) -> Res<u32> {
    step_pulse(w, f32::from_bits(a(args, 0)), addr::PULSE_TIMER, addr::PULSE_UP, false, 0.4, addr::PULSE_ALPHA)
}

/// (float dt): the list boxes' arrow pulse, between 1 and 0.2.
pub fn arrow_pulse(w: &mut dyn World, _: u32, args: &[u32]) -> Res<u32> {
    step_pulse(w, f32::from_bits(a(args, 0)), addr::ARROW_TIMER, addr::ARROW_UP, true, 0.2, addr::ARROW_ALPHA)
}

fn step_pulse(w: &mut dyn World, dt: f32, timer_at: u32, up_at: u32, byte_flag: bool, low: f32, alpha_at: u32) -> Res<u32> {
    let mut t = (w.rf32(timer_at)? as f64 - dt as f64) as f32;
    w.wf32(timer_at, t)?;
    if t <= 0.0 {
        if byte_flag {
            let up = w.r8(up_at)?;
            w.w8(up_at, (up == 0) as u8)?;
        } else {
            let up = w.r32(up_at)?;
            w.w32(up_at, (up == 0) as u32)?;
        }
        t = 0.75;
        w.wf32(timer_at, t)?;
    }
    let up = if byte_flag { w.r8(up_at)? as u32 } else { w.r32(up_at)? };
    let (from, to) = if up == 0 { (low, 1.0f32) } else { (1.0f32, low) };
    let share = (0.75 - t as f64) / 0.75;
    let alpha = (share * (from as f64 - to as f64) + to as f64) as f32;
    w.wf32(alpha_at, alpha)?;
    Ok(0)
}

/// CSWGuiManager::UpdateAllFonts: every panel with a manager resets its fonts
/// the tooltip panel too, and the in-game GUI's.
pub fn manager_update_fonts(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let mut i = 0;
    while i < w.ri32(this + manager::PANELS + 4)? {
        let p = entry(w, this + manager::PANELS, i)?;
        if w.r32(p + panel::MANAGER)? != 0 {
            w.vcall(p, 0x6c, &[])?;
        }
        i += 1;
    }
    let tip = w.r32(this + manager::TOOLTIP_PANEL)?;
    if tip != 0 {
        w.vcall(tip, 0x6c, &[])?;
    }
    let app = addr::client_app(w)?;
    if w.tcall(GET_IN_GAME_GUI, app, &[])? != 0 {
        let gui = w.tcall(GET_IN_GAME_GUI, app, &[])?;
        w.tcall(IN_GAME_GUI_RESET_FONTS, gui, &[])?;
    }
    Ok(0)
}

/// Kept for the map in : the control flag the manager's hover logic tests.
pub const HOVER_HIGHLIGHTS: u32 = control::HIGHLIGHTS;

pub const F_MANAGER_PUSH_MODAL: u32 = 0x0041_0900;
pub const F_MANAGER_POP_MODAL: u32 = 0x0041_09c0;
pub const F_MANAGER_MODAL_POS: u32 = 0x0041_0830;
pub const F_MANAGER_ADD_PANEL: u32 = 0x0041_0530;
pub const F_MANAGER_REMOVE_PANEL: u32 = 0x0041_0670;
pub const F_MANAGER_HIT: u32 = 0x0041_1030;
pub const F_DETERMINE_NEED_TO_DRAW: u32 = 0x0041_1170;
pub const F_HANDLE_MOUSE_MOVE: u32 = 0x0041_2c00;
pub const F_UPDATE_ALL_FONTS: u32 = 0x0041_3dd0;
pub const F_RESET_TOOLTIP_TIMER: u32 = 0x0041_3f90;
pub const F_PANEL_SET_VISIBLE: u32 = 0x0040_fe60;
/// CClientExoApp::GetInGameGui and GetClientOptions.
pub const GET_IN_GAME_GUI: u32 = 0x0073_f750;
pub const GET_CLIENT_OPTIONS: u32 = 0x0072_fb00;
/// (the in-game GUI's own font reset).
pub const IN_GAME_GUI_RESET_FONTS: u32 = 0x007d_1c90;

/// SetTemporarilyDisableToolTip, GetIsChild, (a list box's item under the mouse).
pub const F_DISABLE_TOOLTIP: u32 = 0x0041_3fe0;
pub const F_IS_CHILD: u32 = 0x0041_9350;
pub const F_LISTBOX_HOVER: u32 = 0x0042_0590;

/// Both "takes the highlight on its own" (control::HIGHLIGHTS) and enabled.
fn highlights_enabled(flags: u32) -> bool {
    (flags >> 2) & 1 != 0 && (flags >> 3) & 1 != 0
}

/// CSWGuiManager::HandleMouseMove: the mouse is noted (and the 3D cursor
/// model moved, x and the GUI height minus y in hundredths); a control holding the capture
/// takes the move first; otherwise what's under the mouse becomes the hover control: the
/// tooltip goes when it changes, the new control and its parents are highlighted (dispatch table
/// with 1, or the panel's active control handed over through ), the old one and its
/// selectable parent lose theirs, and a list box under the mouse tracks its item.
pub fn manager_mouse_move(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (x, y) = (a(args, 0), a(args, 1));
    w.w32(this + manager::MOUSE_X, x)?;
    w.w32(this + manager::MOUSE_Y, y)?;
    if w.r32(this + manager::MOUSE_MODEL)? != 0 {
        let height = i32::from(w.ri16(this + manager::HEIGHT)?);
        // fild; fmul qword (0.01f widened: 0.009999999776482582); fstp dword.
        let mx = (f64::from(w.ri32(this + manager::MOUSE_X)?) * f64::from(0.01f32)) as f32;
        let my = (f64::from(height.wrapping_sub(w.ri32(this + manager::MOUSE_Y)?)) * f64::from(0.01f32)) as f32;
        let out = w.scratch(12)?;
        let model = w.r32(this + manager::MOUSE_MODEL)?;
        w.vcall(model, 0x5c, &[out, mx.to_bits(), my.to_bits(), 0])?;
    }
    if w.r32(this + manager::CAPTURE)? != 0 {
        let c = w.r32(this + manager::CAPTURE)?;
        if w.vcall(c, 0x10, &[x, y])? != 0 {
            return Ok(0);
        }
    }
    let (panel_at, control_at) = (w.scratch(4)?, w.scratch(4)?);
    w.tcall(F_MANAGER_HIT, this, &[x, y, panel_at, control_at, 0])?;
    let (hit_panel, hit) = (w.r32(panel_at)?, w.r32(control_at)?);
    if hit != w.r32(this + manager::HOVER)? {
        if (w.r32(this + manager::FLAGS)? >> 3) & 1 != 0 {
            w.tcall(super::core::F_REMOVE_TOOLTIP, this, &[])?;
        }
        w.tcall(F_DISABLE_TOOLTIP, this, &[0])?;
    }
    let parent_of = |w: &mut dyn World, c: u32| w.tcall(super::core::F_GET_SELECTABLE_PARENT, c, &[]);
    if hit == 0 {
        let hover = w.r32(this + manager::HOVER)?;
        if hover != 0 {
            let flags = w.r32(hover + control::FLAGS)?;
            if flags & 1 != 0 && (flags >> 2) & 1 == 0 {
                w.vcall(hover, 0x0c, &[0])?;
                let hover = w.r32(this + manager::HOVER)?;
                let p = parent_of(w, hover)?;
                if p != 0 {
                    w.vcall(p, 0x0c, &[0])?;
                }
            } else {
                let hover = w.r32(this + manager::HOVER)?;
                let p = parent_of(w, hover)?;
                if p != 0 && w.r32(p + control::FLAGS)? & 1 != 0 {
                    let hover = w.r32(this + manager::HOVER)?;
                    if (w.r32(hover + control::FLAGS)? >> 2) & 1 == 0 {
                        w.vcall(p, 0x0c, &[0])?;
                    }
                }
            }
            w.w32(this + manager::HOVER, 0)?;
        }
        w.tcall(F_DISABLE_TOOLTIP, this, &[0])?;
        return Ok(0);
    }
    if w.r32(this + manager::TOOLTIP_DISABLED)? == 1 && w.vcall(hit, 0x70, &[])? == 0 && hit != w.r32(this + manager::TOOLTIP_CONTROL)? {
        w.tcall(F_DISABLE_TOOLTIP, this, &[0])?;
    }
    let old = w.r32(this + manager::HOVER)?;
    w.w32(this + manager::HOVER, hit)?;
    let hover = w.r32(this + manager::HOVER)?;
    if hover == 0 {
        return Ok(0);
    }
    if w.vcall(hover, 0x60, &[])? == 0 {
        let hover = w.r32(this + manager::HOVER)?;
        if w.vcall(hover, 0x78, &[])? == 0 {
            let active = w.vcall(hit_panel, 0x44, &[])?;
            let hover = w.r32(this + manager::HOVER)?;
            if hover != active {
                let selectable = w.vcall(hover, 0x80, &[])? != 0;
                let hover = w.r32(this + manager::HOVER)?;
                if selectable && highlights_enabled(w.r32(hover + control::FLAGS)?) {
                    if w.vcall(hit_panel, 0x44, &[])? != 0 {
                        let active = w.vcall(hit_panel, 0x44, &[])?;
                        w.vcall(active, 0x7c, &[0])?;
                    }
                    let hover = w.r32(this + manager::HOVER)?;
                    w.vcall(hover, 0x7c, &[1])?;
                } else {
                    let hover = w.r32(this + manager::HOVER)?;
                    let p = parent_of(w, hover)?;
                    if p != 0 && w.vcall(p, 0x60, &[])? == 0 && w.vcall(p, 0x78, &[])? == 0 {
                        let pf = w.r32(p + control::FLAGS)?;
                        if highlights_enabled(pf) {
                            if p != w.vcall(hit_panel, 0x44, &[])? {
                                w.vcall(p, 0x7c, &[1])?;
                            }
                        } else {
                            let pf = w.r32(p + control::FLAGS)?;
                            if (pf >> 2) & 1 == 0 && (pf >> 3) & 1 != 0 {
                                w.vcall(p, 0x0c, &[1])?;
                            }
                        }
                    }
                }
            }
        }
    }
    let mut highlighted = false;
    if old != w.r32(this + manager::HOVER)? {
        let hover = w.r32(this + manager::HOVER)?;
        if w.vcall(hover, 0x80, &[])? != 0 {
            let hover = w.r32(this + manager::HOVER)?;
            w.vcall(hover, 0x0c, &[1])?;
            let hover = w.r32(this + manager::HOVER)?;
            if highlights_enabled(w.r32(hover + control::FLAGS)?) {
                highlighted = true;
            }
        }
        let mut c = w.r32(this + manager::HOVER)?;
        loop {
            c = w.r32(c + control::PARENT_CONTROL)?;
            if c == 0 {
                break;
            }
            if c != old && w.vcall(c, 0x80, &[])? != 0 {
                w.vcall(c, 0x0c, &[1])?;
                if highlights_enabled(w.r32(c + control::FLAGS)?) {
                    highlighted = true;
                }
            }
        }
        if highlighted {
            if old != 0 && w.r32(old + control::PARENT_CONTROL)? == 0 {
                let hover = w.r32(this + manager::HOVER)?;
                if w.tcall(F_IS_CHILD, old, &[hover])? == 0 {
                    w.vcall(old, 0x0c, &[0])?;
                }
            }
            if old != 0 && parent_of(w, old)? != 0 {
                w.vcall(old, 0x0c, &[0])?;
            }
        } else if old != 0 {
            let of = w.r32(old + control::FLAGS)?;
            let p = if of & 1 != 0 && (of >> 2) & 1 == 0 {
                w.vcall(old, 0x0c, &[0])?;
                let p = parent_of(w, old)?;
                (p != 0).then_some(p)
            } else {
                let p = parent_of(w, old)?;
                let pf = if p == 0 { 0 } else { w.r32(p + control::FLAGS)? };
                (p != 0 && pf & 1 != 0 && (pf >> 2) & 1 == 0).then_some(p)
            };
            if let Some(p) = p
                && p != w.r32(this + manager::HOVER)?
            {
                let hover = w.r32(this + manager::HOVER)?;
                if p != parent_of(w, hover)? {
                    w.vcall(p, 0x0c, &[0])?;
                }
            }
        }
    }
    let list = w.vcall(hit, 0x70, &[])?;
    if list != 0 {
        if w.r32(this + manager::TOOLTIP_DISABLED)? == 1 && w.tcall(super::controls::F_LISTBOX_HIT_LOCAL, list, &[0])? != w.r32(this + manager::TOOLTIP_CONTROL)? {
            w.tcall(F_DISABLE_TOOLTIP, this, &[0])?;
        }
        w.tcall(F_LISTBOX_HOVER, list, &[])?;
    }
    Ok(0)
}
