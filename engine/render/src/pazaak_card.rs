//! - **Load**: CSWGuiButton::Load, then SetPulsingAlpha(1, 0, 1) on the **highlight** border's
//! parameters.
//! - **HandleInputEvent**: accept (0x27) goes to CSWGuiNavigable::HandleInputEvent, any other event
//! to CSWGuiButton::HandleInputEvent (the control's event table: the screen's handlers by AddEvent).

use tsl_gui::world::{Mem, Res, World};

use crate::pazaak_display::{self as pd, Mouse};

pub const F_LOAD: u32 = 0x0088_5fa0;
pub const F_DRAW: u32 = 0x0088_65a0;
pub const F_DRAW_DRAG_DROP: u32 = 0x0088_6600;
pub const F_HANDLE_INPUT: u32 = 0x0088_6790;
pub const F_HANDLE_LMOUSE_UP: u32 = 0x0088_68d0;
pub const F_GET_IS_SELECTABLE: u32 = 0x0088_5e90;

const F_BUTTON_LOAD: u32 = 0x0041_9f80;
const F_SET_PULSING_ALPHA: u32 = 0x0041_49f0;
const F_BUTTON_DRAW: u32 = 0x0041_a0a0;
const F_NAV_HANDLE_INPUT: u32 = 0x0041_87b0;
const F_BUTTON_HANDLE_INPUT: u32 = 0x0041_a110;
const F_CONTROL_LMOUSE_UP: u32 = 0x0041_9190;
const F_RELEASE_MOUSE: u32 = 0x0041_3460;

/// The card's parts.
const BORDER: u32 = tsl_gui::obj::button::BORDER;
const HILIGHT: u32 = tsl_gui::obj::button::HILIGHT;
const LABEL: u32 = 0x1d0;
const FLAGS: u32 = 0x48;
const ACTIVE: u32 = 1;
const V_SET_EXTENT: u32 = 4;
const V_BORDER_DRAW: u32 = 0xc;
const V_DRAW: u32 = 0x38;
const V_HANDLE_INPUT: u32 = 0x3c;
const V_FUNCTION6: u32 = 0x14;

/// The GUI manager's words DrawDragDrop and HandleLMouseUp read: the capture's kind, its control and the
/// card drawn at the mouse.
const M_CAPTURE_KIND: u32 = 0xc;
const M_CAPTURE: u32 = 0x10;
const M_DRAGGED: u32 = 0x54;

fn manager(w: &mut dyn World) -> Res<u32> {
    w.r32(tsl_gui::addr::MANAGER)
}

pub fn load(w: &mut dyn World, card: u32, args: &[u32]) -> Res<u32> {
    let a = |i: usize| args.get(i).copied().unwrap_or(0);
    w.tcall(F_BUTTON_LOAD, card, &[a(0), a(1)])?;
    w.tcall(F_SET_PULSING_ALPHA, card + HILIGHT + tsl_gui::obj::border::PARAMS, &[1, 0, 1])?;
    Ok(0)
}

/// Draw with the frame's alpha (its float bits).
pub fn draw(w: &mut dyn World, card: u32, alpha: u32) -> Res<u32> {
    if w.r32(card + FLAGS)? & ACTIVE == 0 {
        w.tcall(F_BUTTON_DRAW, card, &[alpha])?;
    } else {
        w.vcall(card + BORDER, V_BORDER_DRAW, &[alpha])?;
        w.vcall(card + HILIGHT, V_BORDER_DRAW, &[alpha])?;
    }
    Ok(0)
}

/// A control's SetExtent with an extent in scratch.
fn set_extent(w: &mut dyn World, at: u32, e: pd::Extent) -> Res<()> {
    let p = w.scratch(16)?;
    for (i, v) in e.iter().enumerate() {
        w.wi32(p + 4 * i as u32, *v)?;
    }
    w.vcall(at, V_SET_EXTENT, &[p])?;
    Ok(())
}

/// DrawDragDrop at the mouse (`x`, `y`).
pub fn draw_drag_drop(w: &mut dyn World, card: u32, x: i32, y: i32) -> Res<u32> {
    let m = manager(w)?;
    let mut mouse = Mouse { capture_kind: w.r32(m + M_CAPTURE_KIND)?, capture: w.r32(m + M_CAPTURE)?, dragged: w.r32(m + M_DRAGGED)?, ..Mouse::default() };
    let border = w.rext(card + BORDER + 4)?;
    let label = w.rext(card + LABEL + 4)?;
    let (b, l) = ([border.left, border.top, border.width, border.height], [label.left, label.top, label.width, label.height]);
    match pd::drag_extents(card, &mut mouse, b, l, x, y) {
        Some((at, shifted)) => {
            set_extent(w, card + BORDER, at)?;
            w.vcall(card + BORDER, V_BORDER_DRAW, &[0f32.to_bits()])?;
            set_extent(w, card + LABEL, shifted)?;
            w.vcall(card + LABEL, V_DRAW, &[0f32.to_bits()])?;
            set_extent(w, card + LABEL, l)?;
            set_extent(w, card + BORDER, b)?;
        }
        None => w.w32(m + M_DRAGGED, mouse.dragged)?,
    }
    Ok(0)
}

/// HandleInputEvent.
pub fn handle_input_event(w: &mut dyn World, card: u32, event: u32, down: u32) -> Res<u32> {
    let f = if event == 0x27 { F_NAV_HANDLE_INPUT } else { F_BUTTON_HANDLE_INPUT };
    w.tcall(f, card, &[event, down])?;
    Ok(0)
}

/// HandleLMouseUp.
pub fn handle_l_mouse_up(w: &mut dyn World, card: u32) -> Res<u32> {
    let m = manager(w)?;
    let mut mouse = Mouse { dragged: w.r32(m + M_DRAGGED)?, ..Mouse::default() };
    match pd::mouse_up(card, &mut mouse) {
        pd::Up::Drop => {
            w.w32(m + M_DRAGGED, mouse.dragged)?;
            w.vcall(card, V_HANDLE_INPUT, &[pd::EV_DROP, 1])?;
            let m = manager(w)?;
            w.tcall(F_RELEASE_MOUSE, m, &[card])?;
            w.vcall(card, V_FUNCTION6, &[])?;
        }
        pd::Up::Click => {
            w.tcall(F_CONTROL_LMOUSE_UP, card, &[])?;
        }
    }
    Ok(0)
}

/// GetIsSelectable: the enabled bit and the card's selectable word.
pub fn get_is_selectable(w: &mut dyn World, card: u32) -> Res<u32> {
    let enabled = (w.r32(card + FLAGS)? >> 3) & 1;
    Ok(enabled & w.r32(card + crate::pazaak_display::at::SELECTABLE)?)
}

/// The card's virtuals by their addresses, for a world that runs them as host functions (redemption MemWorld).
pub fn by_address(w: &mut dyn World, f: u32, this: u32, args: &[u32]) -> Option<Res<u32>> {
    let a = |i: usize| args.get(i).copied().unwrap_or(0);
    Some(match f {
        F_LOAD => load(w, this, args),
        F_DRAW => draw(w, this, a(0)),
        F_DRAW_DRAG_DROP => draw_drag_drop(w, this, a(0) as i32, a(1) as i32),
        F_HANDLE_INPUT => handle_input_event(w, this, a(0), a(1)),
        F_HANDLE_LMOUSE_UP => handle_l_mouse_up(w, this),
        F_GET_IS_SELECTABLE => get_is_selectable(w, this),
        _ => return None,
    })
}
