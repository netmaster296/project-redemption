//! The drawables: CSWGuiBorder with CSWGuiBorderParams, CSWGuiImage with CSWGuiImageParams
//! CSWGuiText with CSWGuiTextParams, and CSWGuiEditText. Their layout math is Rust; the
//! renderer objects they own (CAurGUIImageInternal, CAurGUIStringInternal) are the game's
//! called through their vtables (addr::gui_image, addr::gui_string).

use crate::addr::{self, gui_image, gui_string};
use crate::obj::{border, edit_text, image, text};
use crate::rect::Extent;
use crate::world::{BYTE, DWORD, FLOAT, INT, Mem, Res, World};

use super::a;

/// CResRef's 16 bytes lowercased, as its operator= stores them.
pub fn lower16(r: [u8; 16]) -> [u8; 16] {
    r.map(|b| b.to_ascii_lowercase())
}

pub fn resref_of(name: &[u8]) -> [u8; 16] {
    let mut r = [0u8; 16];
    for (i, &b) in name.iter().take(16).enumerate() {
        if b == 0 {
            break;
        }
        r[i] = b.to_ascii_lowercase();
    }
    r
}

/// CResRef::CopyToString: the 16 bytes and a NUL, as a C string.
pub fn resref_text(r: &[u8; 16]) -> Vec<u8> {
    let end = r.iter().position(|&b| b == 0).unwrap_or(16);
    r[..end].to_vec()
}

/// A C string in scratch memory, for the renderer.
pub fn c_string(w: &mut dyn World, text: &[u8]) -> Res<u32> {
    let at = w.scratch(text.len() as u32 + 1)?;
    w.write(at, text)?;
    w.w8(at + text.len() as u32, 0)?;
    Ok(at)
}

/// : a renderer image for a texture name.
fn new_image(w: &mut dyn World, name: &[u8]) -> Res<u32> {
    let s = c_string(w, name)?;
    w.ccall(addr::NEW_GUI_IMAGE, &[s])
}

// --- CSWGuiBorderParams (at border + 0x14) ----------------------------------------------------------

/// CSWGuiBorderParams::CSWGuiBorderParams (CResRef *corner, *edge, *fill, style
/// dimension, float alpha, Vector *colour, inner offset, inner offset y).
pub fn border_params_ctor(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    w.write(this + 0x14, &[0u8; 12])?;
    for (field, src) in [(0x24u32, a(args, 0)), (0x34, a(args, 1)), (0x44, a(args, 2))] {
        w.write(this + field, &[0u8; 16])?;
        let r: [u8; 16] = w.rbytes(src)?;
        w.write(this + field, &lower16(r))?;
    }
    w.wbits(this + 0x20, 3, a(args, 3))?;
    w.w32(this, a(args, 4))?;
    w.w32(this + 0x10, a(args, 5))?;
    w.wbits(this + 0x20, 4, 0)?;
    let colour: [u8; 12] = w.rbytes(a(args, 6))?;
    w.write(this + 0x14, &colour)?;
    w.wbits(this + 0x20, 8, 0)?;
    w.wbits(this + 0x20, 0x10, 0)?;
    w.w32(this + 0x54, 0)?;
    w.w32(this + 0x0c, 0)?;
    w.w32(this + 4, a(args, 7))?;
    w.w32(this + 8, a(args, 8))?;
    Ok(this)
}

/// CSWGuiBorderParams::operator=: copies (the dimension as the source's
/// GetBorderDim, the inner offset y as the inner offset where it was 0), then remakes the
/// images on its own border.
pub fn border_params_assign(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let src = a(args, 0);
    for field in [0x24u32, 0x34, 0x44] {
        let r: [u8; 16] = w.rbytes(src + field)?;
        w.write(this + field, &lower16(r))?;
    }
    let sf = w.r32(src + 0x20)?;
    w.wbits(this + 0x20, 3, sf)?;
    let angle = w.r32(src + 0x0c)?;
    w.w32(this + 0x0c, angle)?;
    let dim = w.tcall(F_BORDER_DIM, src, &[])?;
    w.w32(this, dim)?;
    let alpha = w.r32(src + 0x10)?;
    w.w32(this + 0x10, alpha)?;
    w.wbits(this + 0x20, 4, sf)?;
    let colour: [u8; 12] = w.rbytes(src + 0x14)?;
    w.write(this + 0x14, &colour)?;
    w.wbits(this + 0x20, 8, sf)?;
    w.wbits(this + 0x20, 0x10, sf)?;
    let io = w.r32(src + 4)?;
    w.w32(this + 4, io)?;
    let ioy = w.r32(src + 8)?;
    w.w32(this + 8, if ioy == 0 { io } else { ioy })?;
    let owner = w.r32(this + 0x54)?;
    w.tcall(F_BORDER_SET_BORDER, this, &[owner])?;
    Ok(this)
}

/// SetCornerImage / SetEdgeImage / SetFillImage ( / / : CResRef *
/// force): stores the name (lowercased) if it differs or `force`, and with an owner border
/// replaces its image (none for an empty name).
fn set_border_image(w: &mut dyn World, this: u32, args: &[u32], field: u32, slot: u32) -> Res<u32> {
    let (src, force) = (a(args, 0), a(args, 1));
    let new: [u8; 16] = w.rbytes(src)?;
    let old: [u8; 16] = w.rbytes(this + field)?;
    if new == old && force == 0 {
        return Ok(0);
    }
    w.write(this + field, &lower16(new))?;
    let owner = w.r32(this + 0x54)?;
    if owner == 0 {
        return Ok(0);
    }
    let old_image = w.r32(owner + slot)?;
    if old_image != 0 {
        w.vcall(old_image, gui_image::DELETE, &[1])?;
        w.w32(owner + slot, 0)?;
    }
    let name: [u8; 16] = w.rbytes(this + field)?;
    if name[0] != 0 {
        let image = new_image(w, &resref_text(&name))?;
        w.w32(owner + slot, image)?;
    }
    Ok(0)
}

pub fn border_set_corner(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    set_border_image(w, this, args, 0x24, border::CORNER_IMAGE)
}
pub fn border_set_edge(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    set_border_image(w, this, args, 0x34, border::EDGE_IMAGE)
}
pub fn border_set_fill(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    set_border_image(w, this, args, 0x44, border::FILL_IMAGE)
}

/// CSWGuiBorderParams::SetBorder: attaches the params to their border and
/// makes its three images.
pub fn border_params_set_border(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let owner = a(args, 0);
    w.w32(this + 0x54, owner)?;
    if owner != 0 {
        w.tcall(F_BORDER_SET_CORNER, this, &[this + 0x24, 1])?;
        w.tcall(F_BORDER_SET_EDGE, this, &[this + 0x34, 1])?;
        w.tcall(F_BORDER_SET_FILL, this, &[this + 0x44, 1])?;
    }
    Ok(0)
}

/// CSWGuiBorderParams::GetBorderDim: the dimension, or (0) the corner image's
/// height when the border has both a corner and an edge image.
pub fn border_dim(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let dim = w.r32(this)?;
    if dim != 0 {
        return Ok(dim);
    }
    let owner = w.r32(this + 0x54)?;
    if owner != 0 {
        let corner = w.r32(owner + border::CORNER_IMAGE)?;
        if corner != 0 && w.r32(owner + border::EDGE_IMAGE)? != 0 {
            return w.vcall(corner, gui_image::GET_HEIGHT, &[]);
        }
    }
    Ok(0)
}

/// CSWGuiBorderParams::SetPulsingAlpha: flags bits 2-4.
pub fn border_set_pulsing(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    w.wbits(this + 0x20, 4, (a(args, 0) & 1) << 2)?;
    w.wbits(this + 0x20, 8, (a(args, 1) & 1) << 3)?;
    w.wbits(this + 0x20, 0x10, (a(args, 2) & 1) << 4)?;
    Ok(0)
}

// --- CSWGuiBorder ---------------------------------------------------------------------------------

pub const BORDER_VTABLE: u32 = 0x0098_75bc;
pub const DRAWABLE_VTABLE: u32 = 0x0098_75d4;
pub const IMAGE_VTABLE: u32 = 0x0098_764c;
pub const TEXT_VTABLE: u32 = 0x0098_76b4;
pub const EDIT_TEXT_VTABLE: u32 = 0x0098_76e4;

/// A drawable's constructor head: its dispatch table and a zero extent.
fn drawable(w: &mut dyn World, this: u32, vtable: u32) -> Res<()> {
    w.w32(this, DRAWABLE_VTABLE)?;
    w.write(this + 4, &[0u8; 16])?;
    w.w32(this, vtable)
}

/// CSWGuiBorder::CSWGuiBorder: params of no images, style 0, dimension 0, alpha 1
/// colour (1, 1, 1), offsets 0; then attached to itself.
pub fn border_ctor(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    drawable(w, this, BORDER_VTABLE)?;
    let empty = w.scratch(16)?;
    let white = w.scratch(12)?;
    for i in 0..3 {
        w.wf32(white + 4 * i, 1.0)?;
    }
    w.tcall(F_BORDER_PARAMS_CTOR, this + border::PARAMS, &[empty, empty, empty, 0, 0, 1f32.to_bits(), white, 0, 0])?;
    for slot in [border::CORNER_IMAGE, border::EDGE_IMAGE, border::FILL_IMAGE] {
        w.w32(this + slot, 0)?;
    }
    w.tcall(F_BORDER_SET_BORDER, this + border::PARAMS, &[this])?;
    Ok(this)
}

/// CSWGuiBorder::Initialize.
pub fn border_initialize(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let e = w.rext(a(args, 0))?;
    w.wext(this + 4, e)?;
    w.tcall(F_BORDER_PARAMS_ASSIGN, this + border::PARAMS, &[a(args, 1)])?;
    Ok(0)
}

/// The sizes GetInnerExtent works from: corner (width, height) and edge width, or the
/// dimension for all three.
fn frame_sizes(w: &mut dyn World, this: u32) -> Res<(i32, i32, i32)> {
    let dim = w.tcall(F_BORDER_DIM, this + border::PARAMS, &[])? as i32;
    if dim != 0 {
        let d = w.tcall(F_BORDER_DIM, this + border::PARAMS, &[])? as i32;
        return Ok((d, d, d));
    }
    let corner = w.r32(this + border::CORNER_IMAGE)?;
    let edge = w.r32(this + border::EDGE_IMAGE)?;
    if corner == 0 || edge == 0 || w.r32(this + 0x10)? == 0 || w.r32(this + 0x0c)? == 0 {
        return Ok((0, 0, 0));
    }
    let corner_h = w.vcall(corner, gui_image::GET_HEIGHT, &[])? as i32;
    let corner_w = w.vcall(corner, gui_image::GET_WIDTH, &[])? as i32;
    w.vcall(edge, gui_image::GET_HEIGHT, &[])?;
    let edge_w = w.vcall(edge, gui_image::GET_WIDTH, &[])? as i32;
    Ok((corner_w, corner_h, edge_w))
}

/// The inner extent along one axis: (position, size).
fn inner_axis(pos: i32, size: i32, frame: i32, edge: i32) -> (i32, i32) {
    let room = size.wrapping_add(frame.wrapping_mul(-2));
    let tiles = if edge == 0 { 0 } else { room.wrapping_div(edge) };
    if room < 1 || (tiles == 0 && room < edge / 2) {
        (size / 2 + pos, 0)
    } else {
        let inner = size.wrapping_add(frame.wrapping_mul(-2));
        (pos.wrapping_add(frame), if inner < 0 { 0 } else { inner })
    }
}

/// CSWGuiBorder::GetInnerExtent: inside the frame (the corner's width and
/// height, or the dimension), collapsed to the centre when not even half an edge tile fits
/// then grown by the inner offsets (x by at most the frame's dimension).
pub fn border_inner(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (corner_w, corner_h, edge_w) = frame_sizes(w, this)?;
    let e = w.rext(this + border::EXTENT)?;
    let (x, width) = inner_axis(e.left, e.width, corner_w, edge_w);
    let (y, height) = inner_axis(e.top, e.height, corner_h, edge_w);
    let mut offset_x = w.ri32(this + border::INNER_OFFSET)?;
    let ioy = w.ri32(this + border::INNER_OFFSET_Y)?;
    let offset_y = if ioy == 0 { offset_x } else { ioy };
    let first = offset_x;
    let dim = w.tcall(F_BORDER_DIM, this + border::PARAMS, &[])? as i32;
    let left_offset = if dim <= first { w.tcall(F_BORDER_DIM, this + border::PARAMS, &[])? as i32 } else { first };
    let dim = w.tcall(F_BORDER_DIM, this + border::PARAMS, &[])? as i32;
    if dim <= offset_x {
        offset_x = w.tcall(F_BORDER_DIM, this + border::PARAMS, &[])? as i32;
    }
    let out = a(args, 0);
    let inner = Extent::new(
        x.wrapping_sub(left_offset),
        y.wrapping_sub(offset_y),
        width.wrapping_add(offset_x.wrapping_mul(2)),
        height.wrapping_add(offset_y.wrapping_mul(2)),
    );
    w.wext(out, inner)?;
    Ok(out)
}

/// CSWGuiBorder::Load: from the named
/// struct: CORNER, EDGE, FILL (ResRefs, through the setters), FILLSTYLE, DIMENSION
/// INNEROFFSET, INNEROFFSETY (INT), COLOR (Vector, default white), PULSING (BYTE: pulsing
/// bit 0 the frame, bit 1 the fill).
pub fn border_load(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (gff, sp, name) = (a(args, 0), a(args, 1), a(args, 2));
    let label = w.exo_get(name)?;
    let s = w.r32(sp)?;
    let Some(b) = w.gff_struct(gff, s, &label)? else { return Ok(0) };
    let p = this + border::PARAMS;
    for (field, setter) in [(&b"CORNER"[..], F_BORDER_SET_CORNER), (b"EDGE", F_BORDER_SET_EDGE), (b"FILL", F_BORDER_SET_FILL)] {
        let r = w.gff_resref(gff, b, field)?.unwrap_or([0; 16]);
        let cell = w.scratch(16)?;
        w.write(cell, &r)?;
        w.tcall(setter, p, &[cell, 0])?;
    }
    let style = w.gff_scalar(gff, b, b"FILLSTYLE", INT)?.unwrap_or(0);
    w.wbits(this + border::FLAGS, 3, style)?;
    for (field, at) in [(&b"DIMENSION"[..], border::DIMENSION), (b"INNEROFFSET", border::INNER_OFFSET), (b"INNEROFFSETY", border::INNER_OFFSET_Y)] {
        let v = w.gff_scalar(gff, b, field, INT)?.unwrap_or(0);
        w.w32(this + at, v)?;
    }
    let one = 1f32.to_bits();
    let colour = w.gff_vector(gff, b, b"COLOR")?.unwrap_or([one; 3]);
    for (i, c) in colour.iter().enumerate() {
        w.w32(this + border::COLOR + 4 * i as u32, *c)?;
    }
    let pulsing = w.gff_scalar(gff, b, b"PULSING", BYTE)?.unwrap_or(0) & 0xff;
    w.tcall(F_BORDER_SET_PULSING, p, &[(pulsing > 0) as u32, (pulsing & 1 != 0) as u32, (pulsing & 2 != 0) as u32])?;
    Ok(0)
}

/// The global is passed: the renderer's buffered quads are flushed with it.
pub const FLUSH_ARG: u32 = 0x009f_5f60;
pub const AUR_FLUSH: u32 = 0x0047_ea60;
/// 180, 90 and 270 degrees (f32 bits): the edges' and corners' rotations.
const DEG_180: u32 = 0x4334_0000;
const DEG_90: u32 = 0x42b4_0000;
const DEG_270: u32 = 0x4387_0000;

fn image_wh(w: &mut dyn World, img: u32) -> Res<(i32, i32)> {
    let width = w.vcall(img, gui_image::GET_WIDTH, &[])? as i32;
    let height = w.vcall(img, gui_image::GET_HEIGHT, &[])? as i32;
    Ok((width, height))
}

/// CSWGuiBorder::Draw: the four corners (DrawBuffered
/// flipped and turned into place), the edges tiled along the sides between them (stretched by
/// the leftover pixels one at a time), the buffered quads flushed, then the fill inside
/// (FillCenter, FillTile, or one stretched image turned by the fill angle) and a flush again
/// (with or without a fill).
/// The pulsing alpha replaces the frame's or the fill's own when the border pulses.
pub fn border_draw(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let (width, height) = (w.ri32(this + 0x0c)?, w.ri32(this + 0x10)?);
    if width == 0 || height == 0 {
        return Ok(0);
    }
    let mut frame_alpha = w.r32(this + border::ALPHA)?;
    let mut fill_alpha = frame_alpha;
    let flags = w.r32(this + border::FLAGS)?;
    if (flags >> 2) & 1 != 0 {
        if (flags >> 3) & 1 != 0 {
            frame_alpha = w.r32(addr::PULSE_ALPHA)?;
        }
        if (flags >> 4) & 1 != 0 {
            fill_alpha = w.r32(addr::PULSE_ALPHA)?;
        }
    }
    let (left, top) = (w.ri32(this + 0x04)?, w.ri32(this + 0x08)?);
    let colour = this + border::COLOR;
    // The top-left corner cell and the right and bottom strips (the game's local_10, local_8,
    // local_1c and local_28), all 0 without a corner image.
    let (mut cell_w, mut cell_h, mut right_w, mut bottom_h) = (0i32, 0i32, 0i32, 0i32);
    if w.r32(this + border::CORNER_IMAGE)? != 0 {
        let (corner_w, corner_h, edge_w, edge_h);
        if w.tcall(F_BORDER_DIM, this + border::PARAMS, &[])? == 0 {
            let corner = w.r32(this + border::CORNER_IMAGE)?;
            (corner_w, corner_h) = image_wh(w, corner)?;
            let edge = w.r32(this + border::EDGE_IMAGE)?;
            (edge_w, edge_h) = if edge != 0 { image_wh(w, edge)? } else { (corner_w, corner_h) };
        } else {
            let dim = w.tcall(F_BORDER_DIM, this + border::PARAMS, &[])? as i32;
            (corner_w, corner_h, edge_w, edge_h) = (dim, dim, dim, dim);
        }
        // Edge tiles across: as many whole ones as fit (one if at least half of one does).
        let mut spare_x = width.wrapping_sub(corner_w.wrapping_mul(2));
        let mut across = 0;
        if 0 < spare_x {
            let n = if edge_w == 0 { 0 } else { spare_x / edge_w };
            across = n;
            if n == 0 && edge_w / 2 <= spare_x {
                across = 1;
            }
            spare_x = spare_x.wrapping_sub(across.wrapping_mul(edge_w));
        }
        let grow_x = if across == 0 { 0 } else { spare_x / across };
        spare_x = spare_x.wrapping_sub(grow_x.wrapping_mul(across));
        // Down: counted by the edge's width too, as the game does, but taken by its height.
        let mut spare_y = height.wrapping_sub(corner_h.wrapping_mul(2));
        let mut down = 0;
        if 0 < spare_y {
            let n = if edge_w == 0 { 0 } else { spare_y / edge_w };
            down = n;
            if n == 0 && edge_w / 2 <= spare_y {
                down = 1;
            }
            spare_y = spare_y.wrapping_sub(down.wrapping_mul(edge_h));
        }
        let grow_y = if down == 0 { 0 } else { spare_y / down };
        spare_y = spare_y.wrapping_sub(grow_y.wrapping_mul(down));
        let (mut x, mut y) = (left, top);
        if across == 0 || down == 0 {
            if across == 0 {
                if down == 0 {
                    cell_h = height / 2;
                    cell_w = width / 2;
                } else {
                    y = y.wrapping_add(corner_h);
                    cell_h = corner_h;
                    cell_w = width / 2;
                }
            } else {
                x = x.wrapping_add(corner_w);
                cell_h = height / 2;
                cell_w = corner_w;
            }
        } else {
            x = x.wrapping_add(corner_w);
            y = y.wrapping_add(corner_h);
            cell_w = corner_w;
            cell_h = corner_h;
        }
        let mut right = left.wrapping_add(width).wrapping_sub(cell_w);
        let mut bottom = top.wrapping_add(height).wrapping_sub(cell_h);
        if down == 0 && height % 2 != 0 {
            bottom = bottom.wrapping_sub(1);
        }
        if across == 0 && width % 2 != 0 {
            right = right.wrapping_sub(1);
        }
        bottom_h = height.wrapping_add(top).wrapping_sub(bottom);
        right_w = width.wrapping_add(left).wrapping_sub(right);
        for (cx, cy, cw, ch, flip, angle) in [
            (left, top, cell_w, cell_h, 0, 0),
            (left, bottom, cell_w, bottom_h, 4, 0),
            (right, bottom, right_w, bottom_h, 0, DEG_180),
            (right, top, right_w, cell_h, 8, 0),
        ] {
            let corner = w.r32(this + border::CORNER_IMAGE)?;
            w.vcall(corner, gui_image::DRAW_BUFFERED, &[cx as u32, cy as u32, cw as u32, ch as u32, flip, angle, colour, frame_alpha])?;
        }
        if w.r32(this + border::EDGE_IMAGE)? != 0 {
            for _ in 0..across {
                let mut tile = edge_w.wrapping_add(grow_x);
                if spare_x != 0 {
                    tile = tile.wrapping_add(1);
                    spare_x -= 1;
                }
                let edge = w.r32(this + border::EDGE_IMAGE)?;
                w.vcall(edge, gui_image::DRAW_BUFFERED, &[x as u32, top as u32, tile as u32, cell_h as u32, 0, 0, colour, frame_alpha])?;
                let edge = w.r32(this + border::EDGE_IMAGE)?;
                w.vcall(edge, gui_image::DRAW_BUFFERED, &[x as u32, bottom as u32, tile as u32, bottom_h as u32, 0, DEG_180, colour, frame_alpha])?;
                x = x.wrapping_add(tile);
            }
            for _ in 0..down {
                let mut tile = edge_w.wrapping_add(grow_y);
                if spare_y != 0 {
                    tile = tile.wrapping_add(1);
                    spare_y -= 1;
                }
                let edge = w.r32(this + border::EDGE_IMAGE)?;
                w.vcall(edge, gui_image::DRAW_BUFFERED, &[left as u32, y as u32, cell_w as u32, tile as u32, 0, DEG_90, colour, frame_alpha])?;
                let edge = w.r32(this + border::EDGE_IMAGE)?;
                w.vcall(edge, gui_image::DRAW_BUFFERED, &[right as u32, y as u32, right_w as u32, tile as u32, 0, DEG_270, colour, frame_alpha])?;
                y = y.wrapping_add(tile);
            }
        }
    }
    let flush = w.r32(FLUSH_ARG)?;
    w.ccall(AUR_FLUSH, &[flush])?;
    if w.r32(this + border::FILL_IMAGE)? != 0 {
        let fill_h = height.wrapping_sub(cell_h).wrapping_sub(bottom_h);
        let fill_w = width.wrapping_sub(cell_w).wrapping_sub(right_w);
        let fill_x = left.wrapping_add(cell_w);
        let fill_y = top.wrapping_add(cell_h);
        let fill_args = [fill_h as u32, fill_w as u32, fill_x as u32, fill_y as u32, fill_alpha, colour];
        match w.r32(this + border::FLAGS)? & 3 {
            0 => {
                w.tcall(F_BORDER_FILL_CENTER, this, &fill_args)?;
            }
            1 => {
                w.tcall(F_BORDER_FILL_TILE, this, &fill_args)?;
            }
            2 => {
                let fill = w.r32(this + border::FILL_IMAGE)?;
                let angle = w.r32(this + border::FILL_ANGLE)?;
                w.vcall(fill, gui_image::DRAW, &[fill_x as u32, fill_y as u32, fill_w as u32, fill_h as u32, 0, angle, colour, fill_alpha])?;
            }
            _ => {}
        }
    }
    // With or without a fill.
    let flush = w.r32(FLUSH_ARG)?;
    w.ccall(AUR_FLUSH, &[flush])?;
    Ok(0)
}

/// One fill tile (the fill image's Draw).
#[allow(clippy::too_many_arguments)]
fn fill_tile(w: &mut dyn World, this: u32, x: i32, y: i32, tw: i32, th: i32, angle: u32, colour: u32, alpha: u32) -> Res<()> {
    let fill = w.r32(this + border::FILL_IMAGE)?;
    w.vcall(fill, gui_image::DRAW, &[x as u32, y as u32, tw as u32, th as u32, 0, angle, colour, alpha])?;
    Ok(())
}

/// CSWGuiBorder::FillCenter: the fill
/// image tiled over the area, as many whole tiles as fit each way, the leftover pixels spread
/// over them one at a time (one stretched tile where none fits).
pub fn border_fill_center(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (mut h, width, x, y) = (a(args, 0) as i32, a(args, 1) as i32, a(args, 2) as i32, a(args, 3) as i32);
    let (alpha, colour) = (a(args, 4), a(args, 5));
    let fill = w.r32(this + border::FILL_IMAGE)?;
    let (iw, ih) = image_wh(w, fill)?;
    if !(0 < iw && 0 < ih) {
        return Ok(0);
    }
    let across = width / iw;
    let down = h / ih;
    let angle = w.r32(this + border::FILL_ANGLE)?;
    h = h.wrapping_sub(down.wrapping_mul(ih));
    let rest_w = width.wrapping_sub(across.wrapping_mul(iw));
    let mut grow_y = 0;
    if down != 0 {
        grow_y = h / down;
        h = h.wrapping_sub(grow_y.wrapping_mul(down));
    }
    let spare_h = h;
    if across == 0 {
        if down == 0 {
            fill_tile(w, this, x, y, rest_w, h, angle, colour, alpha)?;
        } else {
            let mut ty = y;
            for _ in 0..down {
                let mut th = ih.wrapping_add(grow_y);
                if h != 0 {
                    h -= 1;
                    th = th.wrapping_add(1);
                }
                fill_tile(w, this, x, ty, rest_w, th, angle, colour, alpha)?;
                ty = ty.wrapping_add(th);
            }
        }
    } else {
        let mut spare_w = rest_w.wrapping_sub((rest_w / across).wrapping_mul(across));
        let mut tx = x;
        for _ in 0..across {
            let mut tw = iw.wrapping_add(rest_w / across);
            if spare_w != 0 {
                spare_w -= 1;
                tw = tw.wrapping_add(1);
            }
            if down == 0 {
                fill_tile(w, this, tx, y, tw, h, angle, colour, alpha)?;
            } else {
                let mut ty = y;
                h = spare_h;
                for _ in 0..down {
                    let mut th = ih.wrapping_add(grow_y);
                    if h != 0 {
                        h -= 1;
                        th = th.wrapping_add(1);
                    }
                    fill_tile(w, this, tx, ty, tw, th, angle, colour, alpha)?;
                    ty = ty.wrapping_add(th);
                }
            }
            tx = tx.wrapping_add(tw);
        }
    }
    Ok(0)
}

/// CSWGuiBorder::FillTile: one fill
/// image at its own size, centred on each axis it fits in, stretched on the others.
pub fn border_fill_tile(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (h, width, x, y) = (a(args, 0) as i32, a(args, 1) as i32, a(args, 2) as i32, a(args, 3) as i32);
    let (alpha, colour) = (a(args, 4), a(args, 5));
    let fill = w.r32(this + border::FILL_IMAGE)?;
    let (iw, ih) = image_wh(w, fill)?;
    let angle = w.r32(this + border::FILL_ANGLE)?;
    let (dx, dy, dw, dh) = if iw < width && ih < h {
        ((width - iw) / 2 + x, (h - ih) / 2 + y, iw, ih)
    } else if iw < width {
        ((width - iw) / 2 + x, y, iw, h)
    } else if ih < h {
        (x, (h - ih) / 2 + y, width, ih)
    } else {
        (x, y, width, h)
    };
    fill_tile(w, this, dx, dy, dw, dh, angle, colour, alpha)?;
    Ok(0)
}

// --- CSWGuiImageParams (at image + 0x28) and CSWGuiImage ----------------------------------------------

/// CSWGuiImageParams::CSWGuiImageParams (CResRef *, draw style, flip style, float
/// angle, alignment, float alpha, Vector *colour).
pub fn image_params_ctor(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    w.write(this, &[0u8; 16])?;
    w.write(this + 0x18, &[0u8; 12])?;
    let r: [u8; 16] = w.rbytes(a(args, 0))?;
    w.write(this, &lower16(r))?;
    w.wbits(this + 0x24, 2, (a(args, 1) & 1) << 1)?;
    w.wbits(this + 0x24, 0x3c, (a(args, 2) & 0xf) << 2)?;
    w.w32(this + 0x10, a(args, 3))?;
    w.wbits(this + 0x24, 0xfc0, (a(args, 4) & 0x3f) << 6)?;
    w.w32(this + 0x14, a(args, 5))?;
    w.wbits(this + 0x24, 1, 0)?;
    let colour: [u8; 12] = w.rbytes(a(args, 6))?;
    w.write(this + 0x18, &colour)?;
    w.w32(this + 0x28, 0)?;
    Ok(this)
}

/// CSWGuiImageParams::operator=, then attached to its own image again.
pub fn image_params_assign(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let src = a(args, 0);
    let r: [u8; 16] = w.rbytes(src)?;
    w.write(this, &lower16(r))?;
    let sf = w.r32(src + 0x24)?;
    w.wbits(this + 0x24, 2, sf)?;
    w.wbits(this + 0x24, 0x3c, sf)?;
    let angle = w.r32(src + 0x10)?;
    w.w32(this + 0x10, angle)?;
    w.wbits(this + 0x24, 0xfc0, sf)?;
    let alpha = w.r32(src + 0x14)?;
    w.w32(this + 0x14, alpha)?;
    w.wbits(this + 0x24, 1, sf)?;
    let colour: [u8; 12] = w.rbytes(src + 0x18)?;
    w.write(this + 0x18, &colour)?;
    let owner = w.r32(this + 0x28)?;
    w.tcall(F_IMAGE_SET_OBJECT, this, &[owner])?;
    Ok(this)
}

/// CSWGuiImageParams::SetImage: like the border's setters; a new
/// image re-aligns its owner (SetExtent with its own extent).
pub fn image_set_image(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (src, force) = (a(args, 0), a(args, 1));
    let new: [u8; 16] = w.rbytes(src)?;
    let old: [u8; 16] = w.rbytes(this)?;
    if new == old && force == 0 {
        return Ok(0);
    }
    w.write(this, &lower16(new))?;
    let owner = w.r32(this + 0x28)?;
    if owner == 0 {
        return Ok(0);
    }
    let old_image = w.r32(owner + image::GUI_IMAGE)?;
    if old_image != 0 {
        w.vcall(old_image, gui_image::DELETE, &[1])?;
        w.w32(owner + image::GUI_IMAGE, 0)?;
    }
    let name: [u8; 16] = w.rbytes(this)?;
    if name[0] != 0 {
        let img = new_image(w, &resref_text(&name))?;
        w.w32(owner + image::GUI_IMAGE, img)?;
        if img != 0 {
            w.vcall(owner, 0x04, &[owner + 4])?;
        }
    }
    Ok(0)
}

pub fn image_set_alignment(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    w.wbits(this + 0x24, 0xfc0, (a(args, 0) & 0x3f) << 6)?;
    realign(w, this)
}
pub fn image_set_draw_style(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    w.wbits(this + 0x24, 2, (a(args, 0) & 1) << 1)?;
    realign(w, this)
}
fn realign(w: &mut dyn World, this: u32) -> Res<u32> {
    let owner = w.r32(this + 0x28)?;
    if owner != 0 {
        w.vcall(owner, 0x04, &[owner + 4])?;
    }
    Ok(0)
}

/// CSWGuiImageParams::SetImageObject: attaches the params, making the image.
pub fn image_set_object(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let owner = a(args, 0);
    w.w32(this + 0x28, owner)?;
    if owner != 0 {
        w.tcall(F_IMAGE_SET_IMAGE, this, &[this, 1])?;
        let f = w.r32(this + 0x24)?;
        w.tcall(F_IMAGE_SET_ALIGNMENT, this, &[(f >> 6) & 0x3f])?;
        let f = w.r32(this + 0x24)?;
        w.tcall(F_IMAGE_SET_DRAW_STYLE, this, &[(f >> 1) & 1])?;
    }
    Ok(0)
}

/// CSWGuiImage::CSWGuiImage: no image, alignment 0x12 (centred), alpha 1, white.
pub fn image_ctor(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    drawable(w, this, IMAGE_VTABLE)?;
    w.write(this + image::DRAW_EXTENT, &[0u8; 16])?;
    let empty = w.scratch(16)?;
    let white = w.scratch(12)?;
    for i in 0..3 {
        w.wf32(white + 4 * i, 1.0)?;
    }
    w.tcall(F_IMAGE_PARAMS_CTOR, this + image::PARAMS, &[empty, 0, 0, 0, 0x12, 1f32.to_bits(), white])?;
    w.w32(this + image::GUI_IMAGE, 0)?;
    w.tcall(F_IMAGE_SET_OBJECT, this + image::PARAMS, &[this])?;
    Ok(this)
}

/// CSWGuiImage::Initialize.
pub fn image_initialize(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let e = w.rext(a(args, 0))?;
    w.wext(this + 4, e)?;
    w.tcall(F_IMAGE_PARAMS_ASSIGN, this + image::PARAMS, &[a(args, 1)])?;
    Ok(0)
}

/// CSWGuiImage::GetImageExtent: (0, 0, the image's width, height).
pub fn image_extent(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let img = w.r32(this + image::GUI_IMAGE)?;
    let (mut width, mut height) = (0, 0);
    if img != 0 {
        width = w.vcall(img, gui_image::GET_WIDTH, &[])?;
        height = w.vcall(img, gui_image::GET_HEIGHT, &[])?;
    }
    let out = a(args, 0);
    w.wext(out, Extent::new(0, 0, width as i32, height as i32))?;
    Ok(out)
}

/// CSWGuiImage::SetExtent: with an image, where it's drawn: the whole extent
/// (draw style 0), or its own size aligned within (style 1; clipped to the extent).
pub fn image_set_extent(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let e = w.rext(a(args, 0))?;
    w.wext(this + 4, e)?;
    let img = w.r32(this + image::GUI_IMAGE)?;
    if img == 0 {
        return Ok(0);
    }
    let flags = w.r32(this + image::FLAGS)?;
    let d = this + image::DRAW_EXTENT;
    if (flags >> 1) & 1 == 0 {
        w.wext(d, e)?;
        return Ok(0);
    }
    let height = w.vcall(img, gui_image::GET_HEIGHT, &[])? as i32;
    w.wi32(d + 12, height)?;
    let width = w.vcall(img, gui_image::GET_WIDTH, &[])? as i32;
    w.wi32(d + 8, width)?;
    if width < e.width {
        match (flags >> 6) & 7 {
            1 => w.wi32(d, e.left)?,
            2 => w.wi32(d, (e.width - width) / 2 + e.left)?,
            4 => w.wi32(d, e.left + e.width - width)?,
            _ => {}
        }
    } else {
        w.wi32(d + 8, e.width)?;
        w.wi32(d, e.left)?;
    }
    if height < e.height {
        match (flags >> 6) & 0x38 {
            8 => w.wi32(d + 4, e.top)?,
            0x10 => w.wi32(d + 4, (e.height - height) / 2 + e.top)?,
            0x20 => w.wi32(d + 4, e.top + e.height - height)?,
            _ => {}
        }
    } else {
        w.wi32(d + 12, e.height)?;
        w.wi32(d + 4, e.top)?;
    }
    Ok(0)
}

/// CSWGuiImage::Load: IMAGE, DRAWSTYLE
/// FLIPSTYLE, ALIGNMENT (default 0x12), ROTATE (FLOAT; without it ROTATESTYLE 0-3 is a
/// quarter turn count).
pub fn image_load(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (gff, sp, name) = (a(args, 0), a(args, 1), a(args, 2));
    let label = w.exo_get(name)?;
    let s = w.r32(sp)?;
    let Some(st) = w.gff_struct(gff, s, &label)? else { return Ok(0) };
    let p = this + image::PARAMS;
    let r = w.gff_resref(gff, st, b"IMAGE")?.unwrap_or([0; 16]);
    let cell = w.scratch(16)?;
    w.write(cell, &r)?;
    w.tcall(F_IMAGE_SET_IMAGE, p, &[cell, 0])?;
    let style = w.gff_scalar(gff, st, b"DRAWSTYLE", INT)?.unwrap_or(0);
    w.tcall(F_IMAGE_SET_DRAW_STYLE, p, &[style])?;
    let flip = w.gff_scalar(gff, st, b"FLIPSTYLE", INT)?.unwrap_or(0);
    w.wbits(this + image::FLAGS, 0x3c, (flip & 0xf) << 2)?;
    let align = w.gff_scalar(gff, st, b"ALIGNMENT", INT)?.unwrap_or(0x12);
    w.tcall(F_IMAGE_SET_ALIGNMENT, p, &[align])?;
    let rotate = w.gff_scalar(gff, st, b"ROTATE", FLOAT)?;
    let angle = match rotate {
        Some(bits) => f32::from_bits(bits),
        None => match w.gff_scalar(gff, st, b"ROTATESTYLE", INT)?.unwrap_or(0) {
            0 => 0.0,
            1 => 90.0,
            2 => 180.0,
            3 => 270.0,
            _ => 0.0,
        },
    };
    w.wf32(this + image::ANGLE, angle)?;
    Ok(0)
}

/// CSWGuiImage::Draw: the image at its draw extent, with
/// its flip (flags bits 2-5), angle, colour and alpha (the pulsing alpha while it pulses).
pub fn image_draw(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    if w.r32(this + image::GUI_IMAGE)? == 0 || w.r32(this + 0x0c)? == 0 || w.r32(this + 0x10)? == 0 {
        return Ok(0);
    }
    let mut alpha = w.r32(this + 0x3c)?;
    if w.r32(this + 0x4c)? & 1 != 0 {
        alpha = w.r32(addr::PULSE_ALPHA)?;
    }
    let angle = w.r32(this + 0x38)?;
    let flip = (w.r32(this + 0x4c)? >> 2) & 0xf;
    let (x, y, dw, dh) = (w.r32(this + 0x14)?, w.r32(this + 0x18)?, w.r32(this + 0x1c)?, w.r32(this + 0x20)?);
    let img = w.r32(this + image::GUI_IMAGE)?;
    w.vcall(img, gui_image::DRAW, &[x, y, dw, dh, flip, angle, this + 0x40, alpha])?;
    Ok(0)
}

// --- CSWGuiTextParams (at text + 0x18) and CSWGuiText -------------------------------------------------

/// CSWGuiManager::GetUpdatedFontName: the font with the size letter "b" appended
/// (the client option is read and then ignored: always "b"), except fnt_console.
pub fn updated_font_name(base: &[u8]) -> Vec<u8> {
    if base == b"fnt_console" {
        return base.to_vec();
    }
    let mut name = base.to_vec();
    let len = (name.len() & 0xff).min(name.len());
    name.truncate(len);
    name.push(b'b');
    name
}

/// The default CSWGuiTextParams constructor: empty text, strref -1, white, alpha
/// 1, alignment 9, base font dialogfont16x16.
pub fn text_params_ctor(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    w.write(this, &[0u8; 8])?;
    w.write(this + text::P_FONT, &[0u8; 16])?;
    w.write(this + text::P_COLOR, &[0u8; 12])?;
    w.write(this + text::P_DEFAULT_COLOR, &[0u8; 12])?;
    w.wbits(this + text::P_FLAGS, 0x3f, 9)?;
    for i in 0..3 {
        w.wf32(this + text::P_DEFAULT_COLOR + 4 * i, 1.0)?;
    }
    let white: [u8; 12] = w.rbytes(this + text::P_DEFAULT_COLOR)?;
    w.write(this + text::P_COLOR, &white)?;
    w.w32(this + text::P_OWNER, 0)?;
    w.w32(this + text::P_STRREF, u32::MAX)?;
    w.wf32(this + text::P_ALPHA, 1.0)?;
    w.wbits(this + text::P_FLAGS, 0x40, 0)?;
    let font = w.scratch(16)?;
    w.write(font, &resref_of(b"dialogfont16x16"))?;
    w.tcall(F_TEXT_SET_BASE_FONT, this, &[font])?;
    Ok(this)
}

/// The other CSWGuiTextParams constructor (CExoString *text, CResRef *font, Vector
/// *colour, alignment, float alpha).
pub fn text_params_ctor_with(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    w.write(this, &[0u8; 8])?;
    w.write(this + text::P_FONT, &[0u8; 16])?;
    w.write(this + text::P_COLOR, &[0u8; 12])?;
    w.write(this + text::P_DEFAULT_COLOR, &[0u8; 12])?;
    w.w32(this + text::P_OWNER, 0)?;
    let t = w.exo_get(a(args, 0))?;
    w.exo_set(this, Some(&t))?;
    let colour: [u8; 12] = w.rbytes(a(args, 2))?;
    w.write(this + text::P_DEFAULT_COLOR, &colour)?;
    w.tcall(F_TEXT_SET_BASE_FONT, this, &[a(args, 1)])?;
    let colour: [u8; 12] = w.rbytes(this + text::P_DEFAULT_COLOR)?;
    w.write(this + text::P_COLOR, &colour)?;
    w.wbits(this + text::P_FLAGS, 0x3f, a(args, 3))?;
    w.w32(this + text::P_STRREF, u32::MAX)?;
    w.w32(this + text::P_ALPHA, a(args, 4))?;
    w.wbits(this + text::P_FLAGS, 0x40, 0)?;
    Ok(this)
}

/// CSWGuiTextParams::operator=: the text, strref, base font, the source's
/// colour as both colours, alignment, alpha, pulsing; then attached to its own text again.
pub fn text_params_assign(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let src = a(args, 0);
    let t = w.exo_get(src)?;
    w.exo_set(this, Some(&t))?;
    let strref = w.r32(src + text::P_STRREF)?;
    w.w32(this + text::P_STRREF, strref)?;
    let base = c_text(w, src + text::P_BASE_FONT, 20)?;
    w.write(this + text::P_BASE_FONT, &base)?;
    w.w8(this + text::P_BASE_FONT + base.len() as u32, 0)?;
    let colour: [u8; 12] = w.rbytes(src + text::P_COLOR)?;
    w.write(this + text::P_DEFAULT_COLOR, &colour)?;
    w.write(this + text::P_COLOR, &colour)?;
    let sf = w.r32(src + text::P_FLAGS)?;
    w.wbits(this + text::P_FLAGS, 0x3f, sf)?;
    let alpha = w.r32(src + text::P_ALPHA)?;
    w.w32(this + text::P_ALPHA, alpha)?;
    w.wbits(this + text::P_FLAGS, 0x40, sf)?;
    let owner = w.r32(this + text::P_OWNER)?;
    w.tcall(F_TEXT_SET_OBJECT, this, &[owner])?;
    Ok(this)
}

/// A NUL-terminated string in memory (at most `max` bytes).
fn c_text(w: &mut dyn World, at: u32, max: usize) -> Res<Vec<u8>> {
    let mut out = Vec::new();
    for i in 0..max {
        let b = w.r8(at + i as u32)?;
        if b == 0 {
            break;
        }
        out.push(b);
    }
    Ok(out)
}

/// The text object's string, if it has both.
fn owner_string(w: &mut dyn World, params: u32) -> Res<Option<(u32, u32)>> {
    let owner = w.r32(params + text::P_OWNER)?;
    if owner == 0 {
        return Ok(None);
    }
    let s = w.r32(owner + text::GUI_STRING)?;
    Ok((s != 0).then_some((owner, s)))
}

/// (CResRef *font): the font in use; the string gets it (if valid) and rewraps.
pub fn text_set_font(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let r: [u8; 16] = w.rbytes(a(args, 0))?;
    w.write(this + text::P_FONT, &lower16(r))?;
    if let Some((owner, s)) = owner_string(w, this)? {
        let font: [u8; 16] = w.rbytes(this + text::P_FONT)?;
        if font[0] != 0 {
            let name = c_string(w, &resref_text(&font))?;
            w.vcall(s, gui_string::SET_FONT, &[name])?;
            w.tcall(F_TEXT_WRAP, owner, &[])?;
        }
    }
    Ok(0)
}

/// : the font in use becomes the base font's sized name, if it differs
/// (case-insensitively).
pub fn text_update_font(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let base = c_text(w, this + text::P_BASE_FONT, 20)?;
    let wanted = updated_font_name(&base);
    let current: [u8; 16] = w.rbytes(this + text::P_FONT)?;
    if !wanted.eq_ignore_ascii_case(&resref_text(&current)) {
        let cell = w.scratch(16)?;
        w.write(cell, &resref_of(&wanted))?;
        w.tcall(F_TEXT_SET_FONT, this, &[cell])?;
    }
    Ok(0)
}

/// CSWGuiTextParams::SetBaseFont: the base name (CopyToString: 16 bytes
/// and a NUL), then the font in use.
pub fn text_set_base_font(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let r: [u8; 16] = w.rbytes(a(args, 0))?;
    w.write(this + text::P_BASE_FONT, &r)?;
    w.w8(this + text::P_BASE_FONT + 16, 0)?;
    w.tcall(F_TEXT_UPDATE_FONT, this, &[])?;
    Ok(0)
}

/// CSWGuiTextParams::SetFontRename.
pub fn text_set_font_rename(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    w.tcall(F_TEXT_UPDATE_FONT, this, &[])?;
    Ok(0)
}

/// CSWGuiTextParams::SetText: strref -1; the string gets it.
pub fn text_set_text(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let t = w.exo_get(a(args, 0))?;
    w.exo_set(this, Some(&t))?;
    w.w32(this + text::P_STRREF, u32::MAX)?;
    if let Some((owner, s)) = owner_string(w, this)? {
        let t = w.exo_get(this)?;
        let c = c_string(w, &t)?;
        w.vcall(s, gui_string::SET_STRING, &[c])?;
        w.tcall(F_TEXT_WRAP, owner, &[])?;
    }
    Ok(0)
}

/// CSWGuiTextParams::SetStrRef: the talk table's text unless -1.
pub fn text_set_strref(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let strref = a(args, 0);
    w.w32(this + text::P_STRREF, strref)?;
    if strref == u32::MAX {
        return Ok(0);
    }
    let t = w.tlk(strref)?;
    w.exo_set(this, Some(&t))?;
    if let Some((owner, s)) = owner_string(w, this)? {
        let t = w.exo_get(this)?;
        let c = c_string(w, &t)?;
        w.vcall(s, gui_string::SET_STRING, &[c])?;
        w.tcall(F_TEXT_WRAP, owner, &[])?;
    }
    Ok(0)
}

/// CSWGuiTextParams::SetAlignment.
pub fn text_set_alignment(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    w.wbits(this + text::P_FLAGS, 0x3f, a(args, 0))?;
    if let Some((owner, s)) = owner_string(w, this)? {
        let f = w.r32(this + text::P_FLAGS)? & 0x3f;
        w.vcall(s, gui_string::SET_ALIGNMENT, &[f])?;
        w.tcall(F_TEXT_WRAP, owner, &[])?;
    }
    Ok(0)
}

/// SetColor.
pub fn text_set_color(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let colour: [u8; 12] = w.rbytes(a(args, 0))?;
    w.write(this + text::P_COLOR, &colour)?;
    if let Some((_, s)) = owner_string(w, this)? {
        w.vcall(s, gui_string::SET_COLOR, &[this + text::P_COLOR])?;
    }
    Ok(0)
}

/// CSWGuiTextParams::SetTextObject: attaches the params; makes the string if
/// the text has none; sends it the font, text, alignment and colour (keeping the strref).
pub fn text_set_object(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let owner = a(args, 0);
    w.w32(this + text::P_OWNER, owner)?;
    if owner == 0 {
        return Ok(0);
    }
    if w.r32(owner + text::GUI_STRING)? == 0 {
        let s = new_string(w, this)?;
        w.w32(owner + text::GUI_STRING, s)?;
    }
    let strref = w.r32(this + text::P_STRREF)?;
    w.tcall(F_TEXT_UPDATE_FONT, this, &[])?;
    w.tcall(F_TEXT_SET_TEXT, this, &[this])?;
    let f = w.r32(this + text::P_FLAGS)? & 0x3f;
    w.tcall(F_TEXT_SET_ALIGNMENT, this, &[f])?;
    w.tcall(F_TEXT_SET_COLOR, this, &[this + text::P_COLOR])?;
    w.w32(this + text::P_STRREF, strref)?;
    Ok(0)
}

/// NewCAurGUIString(text, font, &colour, 1.0) for the params at `params`.
fn new_string(w: &mut dyn World, params: u32) -> Res<u32> {
    let font: [u8; 16] = w.rbytes(params + text::P_FONT)?;
    let font = c_string(w, &resref_text(&font))?;
    let t = w.exo_get(params)?;
    let t = c_string(w, &t)?;
    w.ccall(addr::NEW_GUI_STRING, &[t, font, params + text::P_COLOR, 1f32.to_bits()])
}

pub fn text_set_default_color(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let colour: [u8; 12] = w.rbytes(a(args, 0))?;
    w.write(this + text::P_DEFAULT_COLOR, &colour)?;
    w.tcall(F_TEXT_SET_COLOR, this, &[a(args, 0)])?;
    Ok(0)
}
pub fn text_restore_color(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    w.tcall(F_TEXT_SET_COLOR, this, &[this + text::P_DEFAULT_COLOR])?;
    Ok(0)
}

/// CSWGuiText::CSWGuiText.
pub fn text_ctor(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    drawable(w, this, TEXT_VTABLE)?;
    w.tcall(F_TEXT_PARAMS_CTOR, this + text::PARAMS, &[])?;
    w.w32(this + text::GUI_STRING, 0)?;
    w.tcall(F_TEXT_SET_OBJECT, this + text::PARAMS, &[this])?;
    w.w32(this + text::MAX_LENGTH, 400)?;
    Ok(this)
}

/// CSWGuiText::Initialize: a new
/// string, the params copied, the extent sent to it, wrapped.
pub fn text_initialize(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (ext, src, alpha) = (a(args, 0), a(args, 1), a(args, 2));
    let old = w.r32(this + text::GUI_STRING)?;
    if old != 0 {
        w.vcall(old, gui_string::DELETE, &[1])?;
    }
    let font: [u8; 16] = w.rbytes(src + text::P_FONT)?;
    let font = c_string(w, &resref_text(&font))?;
    let t = w.exo_get(src)?;
    let t = c_string(w, &t)?;
    let s = w.ccall(addr::NEW_GUI_STRING, &[t, font, src + text::P_COLOR, alpha])?;
    w.w32(this + text::GUI_STRING, s)?;
    w.tcall(F_TEXT_PARAMS_ASSIGN, this + text::PARAMS, &[src])?;
    let e = w.rext(ext)?;
    w.wext(this + 4, e)?;
    let s = w.r32(this + text::GUI_STRING)?;
    if s != 0 {
        w.vcall(s, gui_string::SET_POSITION, &[e.left as u32, e.top as u32])?;
        w.vcall(s, gui_string::SET_SIZE, &[e.width as u32, e.height as u32])?;
        let f = w.r32(src + text::P_FLAGS)? & 0x3f;
        w.vcall(s, gui_string::SET_ALIGNMENT, &[f])?;
        w.tcall(F_TEXT_WRAP, this, &[])?;
    }
    Ok(0)
}

/// CSWGuiText::Load: FONT (default
/// dialogfont16x16), COLOR (default white), TEXT, STRREF (DWORD, default -1), ALIGNMENT
/// (default 9), PULSING; then a new string for it.
pub fn text_load(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (gff, sp, name) = (a(args, 0), a(args, 1), a(args, 2));
    let label = w.exo_get(name)?;
    let s = w.r32(sp)?;
    let Some(st) = w.gff_struct(gff, s, &label)? else { return Ok(0) };
    let p = this + text::PARAMS;
    let font = w.gff_resref(gff, st, b"FONT")?.unwrap_or_else(|| resref_of(b"dialogfont16x16"));
    let cell = w.scratch(16)?;
    w.write(cell, &font)?;
    w.tcall(F_TEXT_SET_BASE_FONT, p, &[cell])?;
    let one = 1f32.to_bits();
    let colour = w.gff_vector(gff, st, b"COLOR")?.unwrap_or([one; 3]);
    let cell = w.scratch(12)?;
    for (i, c) in colour.iter().enumerate() {
        w.w32(cell + 4 * i as u32, *c)?;
    }
    w.tcall(F_TEXT_SET_DEFAULT_COLOR, p, &[cell])?;
    let t = w.gff_string(gff, st, b"TEXT")?.unwrap_or_default();
    let cell = w.scratch(8)?;
    w.exo_set(cell, Some(&t))?;
    w.tcall(F_TEXT_SET_TEXT, p, &[cell])?;
    let strref = w.gff_scalar(gff, st, b"STRREF", DWORD)?.unwrap_or(u32::MAX);
    w.tcall(F_TEXT_SET_STRREF, p, &[strref])?;
    let align = w.gff_scalar(gff, st, b"ALIGNMENT", INT)?.unwrap_or(9);
    w.tcall(F_TEXT_SET_ALIGNMENT, p, &[align])?;
    let pulsing = w.gff_scalar(gff, st, b"PULSING", BYTE)?.unwrap_or(0);
    w.wbits(this + text::FLAGS, 0x40, (pulsing & 1) << 6)?;
    let old = w.r32(this + text::GUI_STRING)?;
    if old != 0 {
        w.vcall(old, gui_string::DELETE, &[1])?;
        w.w32(this + text::GUI_STRING, 0)?;
    }
    let s = new_string(w, p)?;
    w.w32(this + text::GUI_STRING, s)?;
    w.tcall(F_TEXT_SET_OBJECT, p, &[this])?;
    Ok(0)
}

/// CSWGuiText::SetExtent: the string's position and size, rewrapped.
pub fn text_set_extent(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let e = w.rext(a(args, 0))?;
    w.wext(this + 4, e)?;
    let s = w.r32(this + text::GUI_STRING)?;
    if s != 0 {
        w.vcall(s, gui_string::SET_POSITION, &[e.left as u32, e.top as u32])?;
        w.vcall(s, gui_string::SET_SIZE, &[e.width as u32, e.height as u32])?;
        w.tcall(F_TEXT_WRAP, this, &[])?;
    }
    Ok(0)
}

/// CSWGuiText::wrapText: WrapStrings(-1), with a string and a size.
pub fn text_wrap(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let s = w.r32(this + text::GUI_STRING)?;
    if s != 0 && w.r32(this + 0x10)? != 0 && w.r32(this + 0x0c)? != 0 {
        w.vcall(s, gui_string::WRAP, &[u32::MAX])?;
    }
    Ok(0)
}

/// CSWGuiText::GetIdealHeight: the string's ideal height (one more for a font
/// under 16 pixels).
pub fn text_ideal_height(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let s = w.r32(this + text::GUI_STRING)?;
    if s == 0 {
        return Ok(0);
    }
    let font = w.vcall(s, gui_string::FONT_HEIGHT, &[])? as i32;
    let h = w.vcall(s, gui_string::IDEAL_HEIGHT, &[u32::MAX])?;
    Ok(if font < 0x10 { h.wrapping_add(1) } else { h })
}

/// : the font's pixel height (one more under 16).
pub fn text_line_height(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let s = w.r32(this + text::GUI_STRING)?;
    if s == 0 {
        return Ok(0);
    }
    let font = w.vcall(s, gui_string::FONT_HEIGHT, &[])? as i32;
    let h = w.vcall(s, gui_string::FONT_HEIGHT, &[])?;
    Ok(if font < 0x10 { h.wrapping_add(1) } else { h })
}

/// CSWGuiText::Draw: the renderer string drawn with the
/// text's own alpha (the pulsing alpha while it pulses).
pub fn text_draw(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    if w.r32(this + text::GUI_STRING)? == 0 {
        return Ok(0);
    }
    let mut alpha = w.r32(this + text::ALPHA)?;
    if (w.r32(this + text::FLAGS)? >> 6) & 1 != 0 {
        alpha = w.r32(addr::PULSE_ALPHA)?;
    }
    let s = w.r32(this + text::GUI_STRING)?;
    w.vcall(s, gui_string::DRAW, &[alpha])?;
    Ok(0)
}

// --- CSWGuiEditText -----------------------------------------------------------------------------------

/// The text an edit text shows: its value, with "_" after it while it has the cursor.
fn edit_shown(w: &mut dyn World, this: u32) -> Res<Vec<u8>> {
    let mut v = w.exo_get(this + edit_text::VALUE)?;
    if w.r32(this + edit_text::FLAGS)? & 1 != 0 {
        v.push(b'_');
    }
    Ok(v)
}

fn edit_show(w: &mut dyn World, this: u32) -> Res<()> {
    let shown = edit_shown(w, this)?;
    let cell = w.scratch(8)?;
    w.exo_set(cell, Some(&shown))?;
    w.tcall(F_TEXT_SET_TEXT, this + text::PARAMS, &[cell])?;
    Ok(())
}

/// CSWGuiEditText::RemoveLastChar.
pub fn edit_remove_last(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let mut v = w.exo_get(this + edit_text::VALUE)?;
    if !v.is_empty() {
        v.pop();
        w.exo_set(this + edit_text::VALUE, Some(&v))?;
        edit_show(w, this)?;
    }
    Ok(0)
}

/// CSWGuiEditText::AddNewChar: appended unless the value is at its
/// maximum length (-1: none).
pub fn edit_add_char(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let max = w.ri16(this + edit_text::MAX_CHARS)? as i32;
    let mut v = w.exo_get(this + edit_text::VALUE)?;
    if max != -1 && max <= v.len() as i32 {
        return Ok(0);
    }
    let add = c_text(w, a(args, 0), 4096)?;
    v.extend_from_slice(&add);
    w.exo_set(this + edit_text::VALUE, Some(&v))?;
    edit_show(w, this)?;
    Ok(0)
}

/// (CExoString *value): sets the value.
pub fn edit_set_value(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let v = w.exo_get(a(args, 0))?;
    w.exo_set(this + edit_text::VALUE, Some(&v))?;
    edit_show(w, this)?;
    Ok(0)
}

/// (cursor): shows or hides the cursor.
pub fn edit_set_cursor(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    w.wbits(this + edit_text::FLAGS, 1, a(args, 0))?;
    if a(args, 0) == 0 {
        w.tcall(F_TEXT_SET_TEXT, this + text::PARAMS, &[this + edit_text::VALUE])?;
    } else {
        edit_show(w, this)?;
    }
    Ok(0)
}

pub const F_BORDER_DIM: u32 = 0x0041_4980;
pub const F_BORDER_FILL_CENTER: u32 = 0x0041_5a60;
pub const F_BORDER_FILL_TILE: u32 = 0x0041_5d20;
pub const F_BORDER_SET_BORDER: u32 = 0x0041_4920;
pub const F_BORDER_SET_CORNER: u32 = 0x0041_4680;
pub const F_BORDER_SET_EDGE: u32 = 0x0041_4760;
pub const F_BORDER_SET_FILL: u32 = 0x0041_4840;
pub const F_BORDER_SET_PULSING: u32 = 0x0041_49f0;
pub const F_BORDER_PARAMS_CTOR: u32 = 0x0041_43d0;
pub const F_BORDER_PARAMS_ASSIGN: u32 = 0x0041_44f0;
pub const F_BORDER_INNER: u32 = 0x0041_4d80;
pub const F_IMAGE_SET_OBJECT: u32 = 0x0041_6230;
pub const F_IMAGE_SET_IMAGE: u32 = 0x0041_6090;
pub const F_IMAGE_SET_ALIGNMENT: u32 = 0x0041_6190;
pub const F_IMAGE_SET_DRAW_STYLE: u32 = 0x0041_61e0;
pub const F_IMAGE_PARAMS_CTOR: u32 = 0x0041_5ea0;
pub const F_IMAGE_PARAMS_ASSIGN: u32 = 0x0041_5f80;
pub const F_IMAGE_EXTENT: u32 = 0x0041_64b0;
pub const F_TEXT_SET_BASE_FONT: u32 = 0x0041_6de0;
pub const F_TEXT_UPDATE_FONT: u32 = 0x0041_6d60;
pub const F_TEXT_SET_FONT: u32 = 0x0041_6cc0;
pub const F_TEXT_SET_TEXT: u32 = 0x0041_6e30;
pub const F_TEXT_SET_STRREF: u32 = 0x0041_6ea0;
pub const F_TEXT_SET_ALIGNMENT: u32 = 0x0041_6fa0;
pub const F_TEXT_SET_COLOR: u32 = 0x0041_7010;
pub const F_TEXT_SET_OBJECT: u32 = 0x0041_7070;
pub const F_TEXT_SET_DEFAULT_COLOR: u32 = 0x0041_7140;
pub const F_TEXT_RESTORE_COLOR: u32 = 0x0041_7180;
pub const F_TEXT_PARAMS_CTOR: u32 = 0x0041_6960;
pub const F_TEXT_PARAMS_ASSIGN: u32 = 0x0041_6bd0;
pub const F_TEXT_WRAP: u32 = 0x0041_7800;
pub const F_TEXT_LINE_HEIGHT: u32 = 0x0041_78b0;
