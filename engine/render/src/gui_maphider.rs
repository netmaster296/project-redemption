//! Every x87 step is the game's: fild products truncated by, the scale's fmul qword 20.0
//! fdiv qword 2.0 and the float stores.

use tsl_gui::addr;
use tsl_gui::fpu::ftol;
use tsl_gui::funcs::aurstring::font_scale;
use tsl_gui::funcs::draw::{c_string, resref_of};
use tsl_gui::world::{Mem, Res, World};

use crate::gui_colours;
use crate::minimap::AreaMap;

/// CSWGuiMapHider's dispatch table and size.
pub const VTABLE: u32 = 0x009a_68b4;
pub const SIZE: u32 = 0x258;

/// Its fields past CSWGuiControl's 0x60 bytes.
pub mod hider {
    /// The renderer image `blackdot` (CAurGUIImage *).
    pub const BLACKDOT: u32 = 0x60;
    /// CSWGuiImage * `mm_barrow`, the leader's arrow.
    pub const ARROW: u32 = 0x64;
    /// CSWGuiImage * `lbl_mapcircle`, the other members.
    pub const CIRCLE: u32 = 0x68;
    /// CSWGuiButton (0x1d0): the current note's.
    pub const BUTTON: u32 = 0x6c;
    /// CExoArrayList<CSWGuiButton *>: the other notes' buttons.
    pub const POOL: u32 = 0x23c;
    pub const POOL_COUNT: u32 = 0x240;
    /// CExoLinkedList of the notes' ids (a pointer to its internal: head, tail, count).
    pub const NOTES: u32 = 0x248;
    /// The current note's list position.
    pub const CURRENT: u32 = 0x24c;
    /// Set by the map screen's OnPanelAdded: Draw draws.
    pub const ON: u32 = 0x254;
}

/// The framework's functions the two call.
const F_CONTROL_CTOR: u32 = 0x0041_8990;
const F_BUTTON_CTOR: u32 = 0x0041_a510;
const F_PTR_LIST_CTOR: u32 = 0x0084_a640;
const F_PTR_LIST_ADD: u32 = 0x0083_ea60;
const F_IMAGE_CTOR: u32 = 0x0041_6290;
const F_IMAGE_INITIALIZE: u32 = 0x0041_63d0;
const F_IMAGE_PARAMS_CTOR: u32 = 0x0041_5ea0;
const F_TEXT_PARAMS_CTOR: u32 = 0x0041_6960;
const F_BORDER_PARAMS_CTOR: u32 = 0x0041_43d0;
const F_ADD_EVENT: u32 = 0x0041_8af0;
pub const F_AUR_OPEN_VIEWPORT: u32 = 0x0047_9460;
pub const F_AUR_CLOSE_VIEWPORT: u32 = 0x0047_99c0;
pub const F_AUR_FLUSH: u32 = 0x0047_ea60;
const F_GET_SW_GUI_MANAGER: u32 = 0x0073_fea0;
/// The pool buttons' event 0x27 handler.
pub const F_NOTE_CLICKED: u32 = 0x0089_5260;
/// CSWGuiButton's Initialize slot, SetExtent's and Draw's; CSWGuiImage's Draw.
const V_BUTTON_INITIALIZE: u32 = 0x9c;
const V_SET_EXTENT: u32 = 0x04;
const V_DRAW: u32 = 0x38;
const V_IMAGE_DRAW: u32 = 0x0c;
/// The renderer image's buffered draw (CAurGUIImage slot 0x20).
const V_DRAW_BUFFERED: u32 = 0x20;
/// The pool button's size.
const BUTTON_SIZE: u32 = 0x1d0;
/// CSWGuiImage's.
const IMAGE_SIZE: u32 = 0x54;
pub const REFERENCE_WIDTH: u32 = 0x009f_4390;
pub const REFERENCE_HEIGHT: u32 = 0x009f_4394;
pub const FLUSH_ARG: u32 = 0x009f_5f60;
pub const MAP_FLAG: u32 = 0x00a1_143c;
pub const COVER_FLAG: u32 = 0x00a1_1438;

pub const CURRENT_NOTE: f64 = 20.0;
pub const NOTE: f64 = 14.0;
pub const MEMBER: f64 = 16.0;
pub const ARROW: f64 = 32.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Waypoint {
    pub position: [f32; 3],
    pub enabled: bool,
}

/// One entry of the hider's note list: the id, and the waypoint and AsWaypoint find for it
/// (None: no object, or not a waypoint).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ListNote {
    pub id: u32,
    pub waypoint: Option<Waypoint>,
}

/// What Draw reads outside the GUI.
#[derive(Clone, Copy, Debug)]
pub struct Frame<'a> {
    /// The module's CSWSAreaMap.
    pub map: Option<&'a AreaMap>,
    /// The list from its head.
    pub notes: &'a [ListNote],
    /// The index in `notes` of the position holds (None: 0 or no entry).
    pub current: Option<usize>,
    /// GetSWParty's first byte.
    pub party: Option<u8>,
    /// The adapter's: slot 0x20's rectangle in pixels (MemWorld) rather than the game's fractions.
    pub cover_in_pixels: bool,
}

fn scratch_floats(w: &mut dyn World, v: [f32; 3]) -> Res<u32> {
    let at = w.scratch(12)?;
    for (i, c) in v.iter().enumerate() {
        w.wf32(at + 4 * i as u32, *c)?;
    }
    Ok(at)
}

fn scratch_ints(w: &mut dyn World, v: [i32; 4]) -> Res<u32> {
    let at = w.scratch(16)?;
    for (i, c) in v.iter().enumerate() {
        w.wi32(at + 4 * i as u32, *c)?;
    }
    Ok(at)
}

fn resref(w: &mut dyn World, name: &[u8]) -> Res<u32> {
    let at = w.scratch(16)?;
    w.write(at, &resref_of(name))?;
    Ok(at)
}

fn write_colour(w: &mut dyn World, at: u32, c: [f32; 3]) -> Res<()> {
    for (i, v) in c.iter().enumerate() {
        w.wf32(at + 4 * i as u32, *v)?;
    }
    Ok(())
}

/// `new CSWGuiImage` (0x54 bytes, its constructor unless the allocation failed).
fn new_image(w: &mut dyn World) -> Res<u32> {
    let at = w.ccall(addr::OPERATOR_NEW, &[IMAGE_SIZE])?;
    if at == 0 { Ok(0) } else { w.tcall(F_IMAGE_CTOR, at, &[]) }
}

/// The note buttons' Initialize (the constructor's for its own button, Draw's for a pool button): an
/// extent of `size` square at 0, 0, a fresh text parameter block, and two borders whose fill is
/// `whitetarget` (style 2, dimension 0, alpha 1, white), the second built first in the argument list.
fn initialize_note_button(w: &mut dyn World, button: u32, size: i32) -> Res<()> {
    let fill1 = resref(w, b"whitetarget")?;
    let fill2 = resref(w, b"whitetarget")?;
    let text = w.scratch(0x60)?;
    w.tcall(F_TEXT_PARAMS_CTOR, text, &[])?;
    let white1 = scratch_floats(w, [1.0; 3])?;
    let white2 = scratch_floats(w, [1.0; 3])?;
    let extent = scratch_ints(w, [0, 0, size, size])?;
    let one = 1f32.to_bits();
    // CResRef twice for the corner and the edge (empty), then the parameters.
    let (edge1, corner1) = (resref(w, b"")?, resref(w, b"")?);
    let border1 = w.scratch(0x60)?;
    w.tcall(F_BORDER_PARAMS_CTOR, border1, &[corner1, edge1, fill1, 2, 0, one, white1, 0, 0])?;
    let (edge2, corner2) = (resref(w, b"")?, resref(w, b"")?);
    let border2 = w.scratch(0x60)?;
    w.tcall(F_BORDER_PARAMS_CTOR, border2, &[corner2, edge2, fill2, 2, 0, one, white2, 0, 0])?;
    w.vcall(button, V_BUTTON_INITIALIZE, &[extent, text, border2, border1])?;
    // The text parameters' CExoString destroyed.
    w.exo_drop(text)?;
    Ok(())
}

/// CSWGuiMapHider::CSWGuiMapHider on `this` (SIZE bytes).
pub fn construct(w: &mut dyn World, this: u32) -> Res<u32> {
    w.tcall(F_CONTROL_CTOR, this, &[])?;
    w.w32(this, VTABLE)?;
    w.tcall(F_BUTTON_CTOR, this + hider::BUTTON, &[])?;
    w.tcall(F_PTR_LIST_CTOR, this + hider::POOL, &[0])?;
    let internal = w.ccall(addr::OPERATOR_NEW, &[0xc])?;
    if internal != 0 {
        w.w32(internal + 4, 0)?;
        w.w32(internal, 0)?;
        w.w32(internal + 8, 0)?;
    }
    w.w32(this + hider::NOTES, internal)?;
    // : the (empty) list emptied, the current position 0.
    w.w32(this + hider::CURRENT, 0)?;
    w.w32(this + hider::ON, 0)?;
    let name = c_string(w, b"blackdot")?;
    let dot = w.ccall(addr::NEW_GUI_IMAGE, &[name])?;
    w.w32(this + hider::BLACKDOT, dot)?;
    let arrow = new_image(w)?;
    w.w32(this + hider::ARROW, arrow)?;
    let circle = new_image(w)?;
    w.w32(this + hider::CIRCLE, circle)?;
    let one = 1f32.to_bits();
    if w.r32(this + hider::ARROW)? != 0 {
        let scale = font_scale(w)?;
        let name = resref(w, b"mm_barrow")?;
        let white = scratch_floats(w, [1.0; 3])?;
        let side = ftol(scale as f64 * ARROW);
        let extent = scratch_ints(w, [0, 0, side, side])?;
        let params = w.scratch(0x30)?;
        w.tcall(F_IMAGE_PARAMS_CTOR, params, &[name, 0, 0, 0f32.to_bits(), 0x12, one, white])?;
        let arrow = w.r32(this + hider::ARROW)?;
        w.tcall(F_IMAGE_INITIALIZE, arrow, &[extent, params])?;
        // The image's flags: bit 0, pulsing.
        let arrow = w.r32(this + hider::ARROW)?;
        w.wbits(arrow + 0x4c, 1, 1)?;
    }
    if w.r32(this + hider::CIRCLE)? != 0 {
        let name = resref(w, b"lbl_mapcircle")?;
        let white = scratch_floats(w, [1.0; 3])?;
        let extent = scratch_ints(w, [0, 0, 0x10, 0x10])?;
        let params = w.scratch(0x30)?;
        w.tcall(F_IMAGE_PARAMS_CTOR, params, &[name, 0, 0, 0f32.to_bits(), 0x12, one, white])?;
        let circle = w.r32(this + hider::CIRCLE)?;
        w.tcall(F_IMAGE_INITIALIZE, circle, &[extent, params])?;
        let circle = w.r32(this + hider::CIRCLE)?;
        write_colour(w, circle + 0x40, gui_colours::AMBER)?;
    }
    initialize_note_button(w, this + hider::BUTTON, 0x14)?;
    write_colour(w, this + 0x104, gui_colours::ORANGE)?;
    write_colour(w, this + 0x17c, gui_colours::ORANGE)?;
    Ok(this)
}

/// The quad of an image `size` wide centred on a scaled pixel, as the game's four FUN_0091c860s make it.
pub fn quad(at: (i32, i32), scale: f32, size: f64) -> [i32; 4] {
    let half = scale as f64 * size / 2.0;
    [ftol(at.0 as f64 - half), ftol(at.1 as f64 - half), ftol(scale as f64 * size), ftol(scale as f64 * size)]
}

/// A map pixel times the ratios (`fild; fmul dword; ftol`).
pub fn scaled(pixel: (i32, i32), ratio: (f32, f32)) -> (i32, i32) {
    (ftol(pixel.0 as f64 * ratio.0 as f64), ftol(pixel.1 as f64 * ratio.1 as f64))
}

/// The manager's size over the reference, each stored as a float; 1.0, 1.0
/// without a manager.
fn ratios(w: &mut dyn World) -> Res<(f32, f32)> {
    let apps = w.r32(addr::APP_MANAGER)?;
    let app = w.r32(apps + 4)?;
    let m = w.tcall(F_GET_SW_GUI_MANAGER, app, &[])?;
    if m == 0 {
        return Ok((1.0, 1.0));
    }
    let (mw, mh) = (w.ri16(m + 0x6c)? as f64, w.ri16(m + 0x6e)? as f64);
    let (rw, rh) = (w.r32(REFERENCE_WIDTH)? as f64, w.r32(REFERENCE_HEIGHT)? as f64);
    Ok(((mw / rw) as f32, (mh / rh) as f32))
}

/// The cover's slot 0x20 rectangles, in the order drawn, as the engine passes them: x, y, w, h (the
/// hider's fractions, floats).
pub fn cover(map: &AreaMap, ratio: (f32, f32), size: (i32, i32)) -> Vec<[f32; 4]> {
    let mut out = Vec::new();
    let Some((bits, (words, res_x, res_y))) = map.map_data() else { return out };
    let cw = (ratio.0 as f64 * 588.0 / res_x as f64) as f32;
    let ch = (ratio.1 as f64 * 294.0 / res_y as f64) as f32;
    let (qw, qh) = ((cw as f64 * 4.0) as f32, (ch as f64 * 4.0) as f32);
    let cells = res_x.wrapping_add(1).wrapping_mul(res_y.wrapping_add(1));
    let (mut x, mut y) = (0.0f32, 0.0f32);
    let mut n = 0i32;
    while n < cells {
        let bit = n % 32;
        let word = n / 32;
        if word > words as i32 {
            break;
        }
        let set = bits.get(word as usize).is_some_and(|v| v & (1u32 << (bit as u32 & 31)) != 0);
        if !set {
            out.push([
                ((x as f64 - qw as f64 * 0.5) / size.0 as f64) as f32,
                ((y as f64 - qh as f64 * 0.5) / size.1 as f64) as f32,
                (qw as f64 / size.0 as f64) as f32,
                (qh as f64 / size.1 as f64) as f32,
            ]);
        }
        if (n + 1) % res_x.wrapping_add(1) == 0 {
            x = 0.0;
            y = (y as f64 + ch as f64) as f32;
        } else {
            x = (x as f64 + cw as f64) as f32;
        }
        n += 1;
    }
    out
}

/// CSWGuiMapHider::Draw of the hider at `this` with the alpha `alpha` (float bits).
pub fn draw(w: &mut dyn World, this: u32, alpha: u32, f: &Frame) -> Res<()> {
    let scale = font_scale(w)?;
    if w.r32(this + hider::ON)? == 0 {
        return Ok(());
    }
    let unfilled = scratch_floats(w, [-1.0; 3])?;
    let e: [u32; 4] = [w.r32(this + 4)?, w.r32(this + 8)?, w.r32(this + 0xc)?, w.r32(this + 0x10)?];
    let one = 1f32.to_bits();
    if w.ccall(F_AUR_OPEN_VIEWPORT, &[e[0], e[1], e[2], e[3], unfilled, 0, one])? == 0 {
        return Ok(());
    }
    let ratio = ratios(w)?;
    if let Some(map) = f.map.filter(|m| m.has_map()) {
        let size = (e[2] as i32, e[3] as i32);
        if w.r32(MAP_FLAG)? != 0 && w.r32(COVER_FLAG)? != 0 {
            let dot = w.r32(this + hider::BLACKDOT)?;
            for q in cover(map, ratio, size) {
                let colour = scratch_floats(w, [-1.0; 3])?;
                let r = if f.cover_in_pixels {
                    let px = |v: f32, s: i32| ((v * s as f32).round() as i32) as u32;
                    [px(q[0], size.0), px(q[1], size.1), px(q[2], size.0), px(q[3], size.1)]
                } else {
                    q.map(f32::to_bits)
                };
                w.vcall(dot, V_DRAW_BUFFERED, &[r[0], r[1], r[2], r[3], 0, 0f32.to_bits(), colour, one])?;
            }
        }
        let flush = w.r32(FLUSH_ARG)?;
        w.ccall(F_AUR_FLUSH, &[flush])?;
        let strict = w.r32(MAP_FLAG)? != 0;
        let mut used = 0i32;
        for (i, note) in f.notes.iter().enumerate() {
            let Some(wp) = note.waypoint else { continue };
            if !wp.enabled && strict {
                continue;
            }
            if !map.is_world_point_explored(wp.position[0], wp.position[1]) && strict {
                continue;
            }
            let (ok, px, py) = map.map_pixel(wp.position[0], wp.position[1]);
            if !ok {
                continue;
            }
            let p = scaled((px, py), ratio);
            if f.current == Some(i) {
                let q = quad(p, scale, CURRENT_NOTE);
                let at = scratch_ints(w, q)?;
                w.w32(this + hider::BUTTON + 0x5c, note.id)?;
                w.vcall(this + hider::BUTTON, V_SET_EXTENT, &[at])?;
                w.vcall(this + hider::BUTTON, V_DRAW, &[alpha])?;
                continue;
            }
            let q = quad(p, scale, NOTE);
            if w.ri32(this + hider::POOL_COUNT)? == used {
                let b = w.ccall(addr::OPERATOR_NEW, &[BUTTON_SIZE])?;
                let b = if b == 0 { 0 } else { w.tcall(F_BUTTON_CTOR, b, &[])? };
                w.tcall(F_PTR_LIST_ADD, this + hider::POOL, &[b])?;
                let b = w.elem(this + hider::POOL, used)?;
                initialize_note_button(w, b, 0xe)?;
                let b = w.elem(this + hider::POOL, used)?;
                write_colour(w, b + 0x98, gui_colours::NORMAL)?;
                write_colour(w, b + 0x110, gui_colours::ORANGE)?;
                w.wbits(b + 0x48, 4, 0)?;
                let panel = w.r32(this + 0x38)?;
                w.tcall(F_ADD_EVENT, b, &[0x27, panel, F_NOTE_CLICKED])?;
            }
            let b = w.elem(this + hider::POOL, used)?;
            w.w32(b + 0x5c, note.id)?;
            let at = scratch_ints(w, q)?;
            w.vcall(b, V_SET_EXTENT, &[at])?;
            w.vcall(b, V_DRAW, &[alpha])?;
            used += 1;
        }
        if used < w.ri32(this + hider::POOL_COUNT)? {
            w.wi32(this + hider::POOL_COUNT, used)?;
        }
        let members = f.party.unwrap_or(3) as i32;
        for m in 1..members {
            if let Some(p) = map.member(m as usize) {
                let p = scaled(p, ratio);
                let circle = w.r32(this + hider::CIRCLE)?;
                if circle != 0 {
                    let at = scratch_ints(w, quad(p, scale, MEMBER))?;
                    w.vcall(circle, V_SET_EXTENT, &[at])?;
                    w.vcall(circle, V_IMAGE_DRAW, &[alpha])?;
                }
            }
        }
        if w.r32(this + hider::ARROW)? != 0
            && let Some(p) = map.member(0)
        {
            let q = quad(scaled(p, ratio), scale, ARROW);
            let unfilled = scratch_floats(w, [-1.0; 3])?;
            if w.ccall(F_AUR_OPEN_VIEWPORT, &[q[0] as u32, q[1] as u32, q[2] as u32, q[3] as u32, unfilled, 0, one])? != 0 {
                let arrow = w.r32(this + hider::ARROW)?;
                let yaw = map.member_yaw(0).unwrap_or(0.0);
                w.wf32(arrow + 0x38, yaw)?;
                w.vcall(arrow, V_IMAGE_DRAW, &[alpha])?;
                w.ccall(F_AUR_CLOSE_VIEWPORT, &[])?;
            }
        }
    }
    w.ccall(F_AUR_CLOSE_VIEWPORT, &[])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(res_x: i32, res_y: i32, bits: &[u32]) -> AreaMap {
        let mut m = AreaMap::new();
        m.res_x = res_x;
        m.res_y = res_y;
        m.explored = bits.to_vec();
        m
    }

    /// 0x895f..: a 3 x 2 grid (MapResX 2, rows 1), cells 0, 1 and 4 explored; the cell is 294 x 294 at
    /// ratio 1, the quad four cells, in the 588 x 294 hider's fractions.
    #[test]
    fn the_cover_is_a_quad_on_each_clear_cell_in_row_order() {
        let q = cover(&map(2, 1, &[0b010011]), (1.0, 1.0), (588, 294));
        let (cw, ch) = (294.0f32, 294.0f32);
        let expect = |x: f32, y: f32| [(x - cw * 2.0) / 588.0, (y - ch * 2.0) / 294.0, cw * 4.0 / 588.0, ch * 4.0 / 294.0];
        assert_eq!(q, [expect(2.0 * cw, 0.0), expect(0.0, ch), expect(2.0 * cw, ch)]);
        assert!(cover(&AreaMap::new(), (1.0, 1.0), (588, 294)).is_empty());
    }

    /// The quads: `ftol(p - scale x size / 2)`, `ftol(scale x size)`.
    #[test]
    fn an_images_quad_is_centred_on_the_scaled_pixel() {
        assert_eq!(quad((100, 50), 1.0, CURRENT_NOTE), [90, 40, 20, 20]);
        assert_eq!(quad((100, 50), 1.5, NOTE), [89, 39, 21, 21]);
        assert_eq!(scaled((300, 100), (1.6, 1.2)), (480, 120));
    }
}
