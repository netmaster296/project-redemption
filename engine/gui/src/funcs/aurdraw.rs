//! Not modelled: an image flipped
//! both ways (flip bits 0xc: the corner order is read from uninitialized stack bytes), a buffered
//! image turned by an angle that rounds to no quarter turn (the same), an image texture whose
//! frame count is 0.

use crate::fpu::{ftol, wide};
use crate::gl::{self, CAPS, CLIENT_STATES, PRIMS, slot};
use crate::world::{Conv, Mem, Res, Stop, World};

use super::a;
use super::aurstring::{self, font, s};

/// The "draw nothing" switch every draw checks first.
pub const NO_DRAW: u32 = 0x00a3_2a30;
/// The texture state's cache word the draws clear (GL's bound texture forgotten).
pub const TEXTURE_CACHE: u32 = 0x00a1_dd74;

/// The viewport stack.
pub mod vp {
    /// i16: the open viewport's index (0: AurGUIStartLayer's whole window).
    pub const DEPTH: u32 = 0x00a3_09c0;
    /// The entries, 10 bytes each: x, y (absolute, i16), width, height (i16), the depth-test
    /// flag (u16).
    pub const ENTRIES: u32 = 0x00a3_09c8;
    pub const ENTRY_SIZE: u32 = 10;
    /// f32 per level: the alpha each viewport was opened with.
    pub const ALPHAS: u32 = 0x00a3_0980;
}

/// The buffered quads (CAurGUIImageInternal::DrawBuffered's batch).
pub mod buf {
    /// The floats: 5 a vertex (x, y, z, u, v) or 6 with a colour (x, y, z, RGBA, u, v).
    pub const DATA: u32 = 0x00a3_0a30;
    /// i32: the floats written.
    pub const COUNT: u32 = 0x00a3_2a34;
    /// The batch's texture id, its material, whether it has a colour (u8).
    pub const TEXTURE_ID: u32 = 0x00a3_2a38;
    pub const MATERIAL: u32 = 0x00a3_2a3c;
    pub const COLOURED: u32 = 0x00a3_2a40;
    /// f32: the batch's alpha (the flush's argument).
    pub const ALPHA: u32 = 0x009f_5f60;
    /// u8: a flush is forced at the next buffered draw.
    pub const FORCE: u32 = 0x00a1_bb9e;
    /// The batch's limit in floats.
    pub const LIMIT: i32 = 0x800;
}

/// The vertex pool draws through: its handle, the vertex size (24) and the count
/// glGetIntegerv answers for GL_MAX_VERTEX_ATTRIBS_ARB.
pub mod pool {
    pub const HANDLE: u32 = 0x00a1_de90;
    pub const STRIDE: u32 = 0x009f_50a4;
    pub const ATTRIBS: u32 = 0x00a1_de94;
}

// The functions these call.
pub const F_PS_PAD: u32 = 0x0078_0170;
/// : a pad is in use (the button glyphs 0x10-0x16 drawn in a line's first eight).
pub const F_PAD_IN_USE: u32 = 0x0073_eee0;
pub const F_CLEAR: u32 = 0x0040_8740;
pub const F_MATERIAL_CTOR: u32 = 0x004d_9ff0;
/// Material::InitializeTextures.
pub const F_INIT_TEXTURES: u32 = 0x004d_a820;
pub const F_BLEND: u32 = 0x004d_b2e0;
pub const F_TEXTURE_ID: u32 = 0x004d_af90;

/// The vtables: CAurGUIDraw, CAurGUIImage, CAurGUIImageInternal.
pub const DRAW_VTABLE: u32 = 0x0098_c1f4;
pub const IMAGE_BASE_VTABLE: u32 = 0x0098_c228;
pub const IMAGE_VTABLE: u32 = 0x0098_c1fc;
/// The image's dispatch table slots.
pub mod image {
    pub const DRAW_F: u32 = 0x14;
    pub const DRAW_I: u32 = 0x18;
    pub const DRAW_BUFFERED_F: u32 = 0x20;
    /// The material (0x4c bytes; its +0 the texture handle).
    pub const MATERIAL: u32 = 0x04;
    pub const SIZE: u32 = 0x08;
}
/// A texture handle's dispatch table slots the image asks: width, height, numx, numy.
pub const TEXTURE_WIDTH: u32 = 0x48;
pub const TEXTURE_HEIGHT: u32 = 0x4c;
pub const TEXTURE_NUM_X: u32 = 0x5c;
pub const TEXTURE_NUM_Y: u32 = 0x60;

const HUNDRED: f64 = 100.0;
const C255: f64 = 255.0;
const TWO: f64 = 2.0;
const HALF: f64 = 0.5;
const INSET: f64 = 0.0001f32 as f64;
const INSET_STEP: f64 = 0.0009f32 as f64;
const PAD_GLYPH: f32 = 0.011_25;

/// `frndint; fistp dword`: the nearest integer (ties to even), 0x80000000 out of range.
pub fn round_i32(v: f32) -> i32 {
    let r = wide(v).round_ties_even();
    if r.is_nan() || r >= 2_147_483_648.0 || r < -2_147_483_648.0 { i32::MIN } else { r as i32 }
}

/// : a float the code passes on through the x87 (a signalling NaN comes
/// out quiet).
pub fn x87(bits: u32) -> u32 {
    if bits & 0x7f80_0000 == 0x7f80_0000 && bits & 0x007f_ffff != 0 { bits | 0x0040_0000 } else { bits }
}

fn x87f(v: f32) -> f32 {
    f32::from_bits(x87(v.to_bits()))
}

/// `fistp qword` with the control word's rounding set to chop: truncated, 64 bits.
fn trunc_i64(v: f64) -> i64 {
    if v.is_nan() || v >= i64::MAX as f64 || v < i64::MIN as f64 { i64::MIN } else { v.trunc() as i64 }
}

fn strlen(w: &mut dyn World, at: u32) -> Res<u32> {
    let mut n = 0u32;
    while w.r8(at.wrapping_add(n))? != 0 {
        n += 1;
        if n > 1 << 20 {
            return Err(Stop::Declined("runaway string"));
        }
    }
    Ok(n)
}

fn glf(w: &mut dyn World, s: u32, v: &[f32]) -> Res<()> {
    let words: Vec<u32> = v.iter().map(|x| x.to_bits()).collect();
    gl::call(w, s, &words)
}

fn vertex(w: &mut dyn World, x: f32, y: f32) -> Res<()> {
    glf(w, slot::VERTEX4F, &[x, y, 0.0, 1.0])
}

// --- The viewport stack ------------------------------------------------------------------------------

fn depth(w: &mut dyn World) -> Res<i32> {
    Ok(w.ri16(vp::DEPTH)? as i32)
}

fn entry(d: i32) -> u32 {
    (vp::ENTRIES as i32).wrapping_add(d.wrapping_mul(vp::ENTRY_SIZE as i32)) as u32
}

/// The open viewport's width (the entry's +4) and height (+6), as the code reads them.
fn vp_w(w: &mut dyn World) -> Res<f64> {
    let d = depth(w)?;
    Ok(w.ri16(entry(d) + 4)? as f64)
}

fn vp_h(w: &mut dyn World) -> Res<f64> {
    let d = depth(w)?;
    Ok(w.ri16(entry(d) + 6)? as f64)
}

/// : the alphas of every open level multiplied, from the
/// window's.
pub fn viewport_alpha(w: &mut dyn World) -> Res<f32> {
    let mut p = 1.0f32;
    let mut i = 0i32;
    while i <= depth(w)? {
        p = (wide(p) * wide(w.rf32((vp::ALPHAS as i32).wrapping_add(i.wrapping_mul(4)) as u32)?)) as f32;
        i += 1;
    }
    Ok(p)
}

/// The table's model of : the float's bits.
pub fn viewport_alpha_model(w: &mut dyn World, _: u32, _: &[u32]) -> Res<u32> {
    Ok(viewport_alpha(w)?.to_bits())
}

/// AurGUIOpenViewport (x, y, width, height, Vector *colour, BYTE depth test
/// float alpha): 0 for a rectangle with nothing on the window (x + width or y + height negative
/// an empty size, x or y, relative, past the window's size); otherwise a new level at the parent's
/// origin plus (x, y), glViewport'd to it, filled with the colour at the alpha unless the colour is
/// (-1, -1, -1) or the alpha rounds to 0 in 255ths ((-2, -2, -2) is black at 150/255), with depth
/// and stencil cleared and the depth test on for a 3D view; 1.
pub fn open_viewport(w: &mut dyn World, _: u32, args: &[u32]) -> Res<u32> {
    if w.r32(NO_DRAW)? != 0 {
        return Ok(0);
    }
    let (x, y, ww, hh) = (a(args, 0) as i32, a(args, 1) as i32, a(args, 2) as i32, a(args, 3) as i32);
    let refused = x.wrapping_add(ww) < 0
        || y.wrapping_add(hh) < 0
        || ww <= 0
        || hh <= 0
        || x >= w.ri32(crate::addr::SCREEN_WIDTH)?
        || y >= w.ri32(crate::addr::SCREEN_HEIGHT)?;
    if refused {
        return Ok(0);
    }
    let cur_d = depth(w)?;
    // vp::ENTRIES holds 10 entries (indices 0..=9) before buf::DATA at 0x00a3_0a30.
    if cur_d < 0 || cur_d >= 9 {
        return Ok(0);
    }
    let px = (w.ri16(entry(cur_d))? as i32).wrapping_add(x) as i16;
    let py = (w.ri16(entry(cur_d) + 2)? as i32).wrapping_add(y) as i16;
    let d = (w.r16(vp::DEPTH)?).wrapping_add(1);
    w.w16(vp::DEPTH, d)?;
    let e = entry(d as i16 as i32);
    w.w16(e, px as u16)?;
    w.w16(e + 2, py as u16)?;
    w.w16(e + 4, ww as u16)?;
    w.w16(e + 6, hh as u16)?;
    let flag = a(args, 5) as u8;
    w.w16(e + 8, flag as u16)?;
    let alpha_bits = x87(a(args, 6));
    w.w32((vp::ALPHAS as i32).wrapping_add((d as i16 as i32).wrapping_mul(4)) as u32, alpha_bits)?;
    let gl_y = (w.ri16(vp::ENTRIES + 6)? as i32).wrapping_sub(py as i32).wrapping_sub(hh);
    gl::call(w, slot::VIEWPORT, &[px as i32 as u32, gl_y as u32, ww as u32, hh as u32])?;
    let colour = a(args, 4);
    let c = [w.rf32(colour)?, w.rf32(colour + 4)?, w.rf32(colour + 8)?];
    let alpha = f32::from_bits(alpha_bits);
    let r = round_i32((wide(c[0]) * C255) as f32);
    let g = round_i32((wide(c[1]) * C255) as f32);
    let b = round_i32((wide(c[2]) * C255) as f32);
    let al = round_i32((wide(alpha) * C255) as f32);
    let mut rgba = (g.wrapping_shl(8) | r | b.wrapping_shl(16) | al.wrapping_shl(24)) as u32;
    if c != [-1.0; 3] && al > 0 {
        if c == [-2.0; 3] {
            rgba = 0x9600_0000;
        }
        gl::call(w, slot::DISABLE, &[CAPS[4]])?;
        gl::call(w, slot::DISABLE, &[CAPS[5]])?;
        gl::call(w, slot::BEGIN, &[PRIMS[6]])?;
        gl::color4ubv(w, rgba)?;
        vertex(w, 0.0, 0.0)?;
        vertex(w, 1.0, 0.0)?;
        vertex(w, 1.0, 1.0)?;
        vertex(w, 0.0, 1.0)?;
        gl::call(w, slot::END, &[])?;
        gl::call(w, slot::ENABLE, &[CAPS[4]])?;
        gl::call(w, slot::ENABLE, &[CAPS[5]])?;
    }
    if flag != 0 {
        w.ccall(F_CLEAR, &[2])?;
        gl::call(w, slot::ENABLE, &[CAPS[11]])?;
    }
    Ok(1)
}

/// AurGUICloseViewport: back to the parent level, its rectangle glViewport'd again and
/// its depth test on or off (no check of an empty stack: the engine reads the entry before the
/// first).
pub fn close_viewport(w: &mut dyn World, _: u32, _: &[u32]) -> Res<u32> {
    if w.r32(NO_DRAW)? != 0 {
        return Ok(0);
    }
    if depth(w)? <= 0 {
        return Ok(0);
    }
    let d = (w.r16(vp::DEPTH)?).wrapping_sub(1);
    w.w16(vp::DEPTH, d)?;
    let e = entry(d as i16 as i32);
    let h = w.ri16(e + 6)? as i32;
    let ww = w.ri16(e + 4)? as i32;
    let y = w.ri16(e + 2)? as i32;
    let gl_y = (w.ri16(vp::ENTRIES + 6)? as i32).wrapping_sub(y).wrapping_sub(h);
    let x = w.ri16(e)? as i32;
    gl::call(w, slot::VIEWPORT, &[x as u32, gl_y as u32, ww as u32, h as u32])?;
    if w.ri16(e + 8)? != 0 {
        gl::call(w, slot::ENABLE, &[CAPS[11]])?;
    } else {
        gl::call(w, slot::DISABLE, &[CAPS[11]])?;
    }
    Ok(0)
}

// --- CAurGUIStringInternal's drawing -------------------------------------------------------------

/// A character's cell corner from the font info's upper-left or lower-right
/// list: x, or y with `plus` 4.
fn cell(w: &mut dyn World, info: u32, list: u32, c: u8, plus: u32) -> Res<f64> {
    let data = w.r32(info + list)?;
    Ok(wide(w.rf32(data.wrapping_add(c as u32 * 12).wrapping_add(plus))?))
}

/// lengths[i] (the list's data read each time, as the code does).
fn length(w: &mut dyn World, this: u32, i: i32) -> Res<i32> {
    let data = w.r32(this + s::LENGTHS)?;
    w.ri32(data.wrapping_add((i as u32).wrapping_mul(4)))
}

/// A line's step down: `((spacingB * scale * 100 / height + ul.y) - lr.y) * l48 + top` with the
/// character at `p` (the code takes the next line's first character's cell).
fn step_down(w: &mut dyn World, this: u32, info: u32, p: u32, l48: f32, top: f32) -> Res<f64> {
    let c = w.r8(p)?;
    let spb = wide(w.rf32(info + font::SPACING_B)?);
    let scale = wide(w.rf32(this + s::SCALE)?);
    let h = vp_h(w)?;
    let ul = cell(w, info, font::UPPER_LEFT, c, 4)?;
    let lr = cell(w, info, font::LOWER_RIGHT, c, 4)?;
    Ok(((spb * scale * HUNDRED / h + ul) - lr) * wide(l48) + wide(top))
}

/// The pointer past a skipped line: its length added (made positive only where the code does),
/// then a newline or a space after it.
fn skip_line(w: &mut dyn World, this: u32, p: u32, line: i32, absolute: bool) -> Res<u32> {
    let len = length(w, this, line)?;
    let mut p = if absolute && len < 0 { p.wrapping_add(len.wrapping_neg() as u32) } else { p.wrapping_add(len as u32) };
    let c = w.r8(p)?;
    if c == b'\n' || c == b' ' {
        p = p.wrapping_add(1);
    }
    Ok(p)
}

/// A glyph's quad: the cell's texture coordinates less the texel offsets, from `x0` to `x1` and
/// `y0` (top) to `y1`.
#[allow(clippy::too_many_arguments)]
fn glyph(w: &mut dyn World, info: u32, c: u8, x0: f32, x1: f32, y0: f32, y1: f32, ta: f32, tb: f32, tc: f32) -> Res<()> {
    let ul_x = cell(w, info, font::UPPER_LEFT, c, 0)?;
    let ul_y = cell(w, info, font::UPPER_LEFT, c, 4)?;
    glf(w, slot::TEX_COORD2F, &[(ul_x - wide(ta)) as f32, (ul_y - wide(tb)) as f32])?;
    vertex(w, x0, y0)?;
    let lr_y = cell(w, info, font::LOWER_RIGHT, c, 4)?;
    glf(w, slot::TEX_COORD2F, &[(ul_x - wide(ta)) as f32, (lr_y - wide(tc)) as f32])?;
    vertex(w, x0, y1)?;
    let lr_x = cell(w, info, font::LOWER_RIGHT, c, 0)?;
    glf(w, slot::TEX_COORD2F, &[(lr_x - wide(ta)) as f32, (lr_y - wide(tc)) as f32])?;
    vertex(w, x1, y1)?;
    glf(w, slot::TEX_COORD2F, &[(lr_x - wide(ta)) as f32, (ul_y - wide(tb)) as f32])?;
    vertex(w, x1, y0)?;
    Ok(())
}

/// CAurGUIStringInternal::Draw: the text's lines as glyph quads from the
/// font's cells, in the open viewport's unit square.
///
/// The scale follows the font scale first. Nothing for an empty text or with the
/// draw switch on; lighting off, and nothing more for a string at x 0 with no width. The vertical
/// alignment drops whole lines from the top while they don't fit (middle: half the overflow
/// bottom: all of it). The font bound is the 3x one past a font scale of 2, the 2x one past 1
/// else the font (each its "_ps" alternate with a PlayStation pad). Then each line: empty ones
/// only step down; one whose step lands above the top is skipped; the widths, when the string
/// has none, are measured here (the text's length times the current character's advance: the
/// game's); the horizontal alignment from the line's width; past the bottom of the bounding
/// rectangle it stops. Characters below 0x20 take white, the rest the colour, both at the alpha
/// times the open viewports'; the pad glyphs 0x10-0x16 are skipped by 0.01125 (and a space after
/// them) unless a pad is in use and they are among the line's first eight. A line cut inside a
/// word ends with a hyphen. Past the window's bottom it stops.
pub fn string_draw(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let alpha = f32::from_bits(a(args, 0));
    aurstring::rescale(w, this)?;
    let text = w.r32(this + s::TEXT)?;
    let n = strlen(w, text)?;
    if n == 0 || w.r32(NO_DRAW)? != 0 {
        return Ok(0);
    }
    gl::call(w, slot::DISABLE, &[CAPS[5]])?;
    w.w32(TEXTURE_CACHE, 0)?;
    if w.r32(this + s::X)? == 0 && w.r32(this + s::W)? == 0 {
        return Ok(0);
    }
    let font_handle = w.r32(this + s::FONT)?;
    let info = w.vcall(font_handle, aurstring::TEXTURE_FONT_INFO, &[])?;
    let texw = wide(w.rf32(info + font::TEXTURE_WIDTH)?);
    let scale = wide(w.rf32(this + s::SCALE)?);
    let vw = vp_w(w)?;
    let l2c = (texw * scale * HUNDRED / vw) as f32;
    let texw = wide(w.rf32(info + font::TEXTURE_WIDTH)?);
    let vh = vp_h(w)?;
    let l48 = (texw * scale * HUNDRED / vh) as f32;
    let mut line = 0i32;
    let mut p = w.r32(this + s::TEXT)?;
    let y = w.ri32(this + s::Y)? as f64;
    let mut top = (y / vp_h(w)?) as f32;
    let fh = |w: &mut dyn World| -> Res<f64> { Ok(wide(w.rf32(info + font::HEIGHT)?)) };
    let sc = |w: &mut dyn World| -> Res<f64> { Ok(wide(w.rf32(this + s::SCALE)?)) };
    match w.r8(this + s::ALIGNMENT)? & 0x38 {
        0x10 => {
            let h = w.ri32(this + s::H)? as f64;
            let count = w.ri32(this + s::LINE_COUNT)? as f64;
            let lh = fh(w)? * sc(w)? * HUNDRED;
            let mut l4c = ((h - count * lh) / (vp_h(w)? * TWO)) as f32;
            while l4c < 0.0 {
                let step = fh(w)? * sc(w)? * HUNDRED / vp_h(w)?;
                l4c = (step + wide(l4c)) as f32;
                p = skip_line(w, this, p, line, true)?;
                line = line.wrapping_add(1);
            }
            top = (wide(top) + wide(l4c)) as f32;
        }
        0x20 => {
            let count = w.ri32(this + s::LINE_COUNT)? as f64;
            let mut l50 = (count * (fh(w)? * sc(w)? * HUNDRED)) as f32;
            while wide(l50) > w.ri32(this + s::H)? as f64 {
                l50 = (wide(l50) - fh(w)? * sc(w)? * HUNDRED) as f32;
                p = skip_line(w, this, p, line, true)?;
                line = line.wrapping_add(1);
            }
            let h = w.ri32(this + s::H)? as f64;
            top = ((h - wide(l50)) / vp_h(w)? + wide(top)) as f32;
        }
        _ => {}
    }
    let mut fonts = [w.r32(this + s::FONT)?, w.r32(this + s::FONT_2X)?, w.r32(this + s::FONT_3X)?];
    if w.ccall(F_PS_PAD, &[])? & 0xff != 0 {
        for (k, f) in fonts.iter_mut().enumerate() {
            let alt = w.r32(this + s::ALTERNATES + 4 * k as u32)?;
            if alt != 0 {
                *f = w.r32(this + s::ALTERNATES + 4 * k as u32)?;
            }
        }
    }
    let fs = aurstring::font_scale(w)?;
    let bound = if w.r32(this + s::FONT_3X)? != 0 && wide(fs) >= TWO {
        fonts[2]
    } else if w.r32(this + s::FONT_2X)? != 0 && wide(fs) > 1.0 {
        fonts[1]
    } else {
        fonts[0]
    };
    w.vcall(bound, gl::TEXTURE_BIND_SLOT, &[])?;
    gl::call(w, slot::BEGIN, &[PRIMS[6]])?;
    while line < w.ri32(this + s::LINE_COUNT)? {
        // Empty lines: a step down each.
        loop {
            if length(w, this, line)? != 0 {
                break;
            }
            top = step_down(w, this, info, p, l48, top)? as f32;
            p = p.wrapping_add(1);
            line = line.wrapping_add(1);
            if line == w.ri32(this + s::LINE_COUNT)? {
                break;
            }
        }
        if line == w.ri32(this + s::LINE_COUNT)? {
            break;
        }
        // A line whose step lands above the top is skipped (its length added as it is).
        if step_down(w, this, info, p, l48, top)? < 0.0 {
            p = skip_line(w, this, p, line, false)?;
            top = step_down(w, this, info, p, l48, top)? as f32;
            line = line.wrapping_add(1);
            continue;
        }
        let mut len = length(w, this, line)?;
        let hyphen = len < 0;
        if hyphen {
            len = len.wrapping_mul(-1);
        }
        let x = w.ri32(this + s::X)? as f64;
        let mut pen = (x / vp_w(w)?) as f32;
        if w.r32(this + s::WIDTH_COUNT)? == 0 {
            // The widths measured here: the text's length times the advance of the character
            // at the line's start, less one spacing.
            let mut sum: i16 = 0;
            let mut q = w.r32(this + s::TEXT)?;
            while w.r8(q)? != 0 {
                let c = w.r8(q)?;
                let lr = cell(w, info, font::LOWER_RIGHT, c, 0)?;
                let ul = cell(w, info, font::UPPER_LEFT, c, 0)?;
                let texw = wide(w.rf32(info + font::TEXTURE_WIDTH)?);
                let spr = wide(w.rf32(info + font::SPACING_R)?);
                let adv = ftol(((lr - ul) * texw + spr) * sc(w)? * HUNDRED);
                sum = (sum as i32).wrapping_add(adv) as i16;
                q = q.wrapping_add(1);
            }
            let spr = wide(w.rf32(info + font::SPACING_R)?);
            let sp = ftol(spr * sc(w)? * HUNDRED);
            sum = (sum as i32).wrapping_sub(sp) as i16;
            w.tcall(aurstring::F_INT_LIST_ADD, this + s::WIDTHS, &[sum as i32 as u32])?;
        }
        let horizontal = w.r8(this + s::ALIGNMENT)? & 7;
        if horizontal == 2 || horizontal == 4 {
            let widths = w.r32(this + s::WIDTHS)?;
            let lw = w.ri32(widths.wrapping_add((line as u32).wrapping_mul(4)))?;
            let free = w.ri32(this + s::W)?.wrapping_sub(lw) as f64;
            pen = if horizontal == 2 { (free / (vp_w(w)? * TWO) + wide(pen)) as f32 } else { (free / vp_w(w)? + wide(pen)) as f32 };
        }
        let bottom = (w.ri32(this + s::Y)?.wrapping_add(w.ri32(this + s::H)?)) as f64 / vp_h(w)?;
        if wide(top) > bottom {
            break;
        }
        let r = round_i32((wide(w.rf32(this + s::COLOR)?) * C255) as f32);
        let g = round_i32((wide(w.rf32(this + s::COLOR + 4)?) * C255) as f32);
        let b = round_i32((wide(w.rf32(this + s::COLOR + 8)?) * C255) as f32);
        let al = round_i32((wide(viewport_alpha(w)?) * wide(alpha) * C255) as f32);
        let rgba = (g.wrapping_shl(8) | r | b.wrapping_shl(16) | al.wrapping_shl(24)) as u32;
        let white = (al.wrapping_shl(24) as u32) | 0x00ff_ffff;
        let mut k = 0i32;
        while k < len {
            let pad = w.ccall(F_PAD_IN_USE, &[])? & 0xff != 0;
            let plain = !(pad && k <= 7);
            let c = w.r8(p)?;
            if plain && (0x10..=0x16).contains(&c) {
                pen = (wide(pen) + wide(PAD_GLYPH)) as f32;
                p = p.wrapping_add(1);
                if w.r8(p)? == b' ' {
                    k = k.wrapping_add(1);
                    p = p.wrapping_add(1);
                }
                k = k.wrapping_add(1);
                continue;
            }
            let x0 = pen;
            let lr = cell(w, info, font::LOWER_RIGHT, c, 0)?;
            let ul = cell(w, info, font::UPPER_LEFT, c, 0)?;
            let x1 = ((lr - ul) * wide(l2c) + wide(pen)) as f32;
            let y0 = (1.0 - wide(top)) as f32;
            let y1 = (1.0 - (fh(w)? * sc(w)? * HUNDRED / vp_h(w)? + wide(top))) as f32;
            gl::color4ubv(w, if c < 0x20 { white } else { rgba })?;
            let ta = (wide(fs) * INSET) as f32;
            let tb = ((wide(fs) - 1.0) * INSET_STEP + INSET) as f32;
            glyph(w, info, c, x0, x1, y0, y1, ta, tb, ta)?;
            let spr = wide(w.rf32(info + font::SPACING_R)?);
            let lr = cell(w, info, font::LOWER_RIGHT, c, 0)?;
            let ul = cell(w, info, font::UPPER_LEFT, c, 0)?;
            pen = (((spr * sc(w)? * HUNDRED / vp_w(w)? + lr) - ul) * wide(l2c) + wide(pen)) as f32;
            p = p.wrapping_add(1);
            k = k.wrapping_add(1);
        }
        let c = w.r8(p)?;
        if c == b'\n' || c == b' ' {
            p = p.wrapping_add(1);
        }
        if hyphen {
            let x0 = pen;
            let lr = cell(w, info, font::LOWER_RIGHT, b'-', 0)?;
            let ul = cell(w, info, font::UPPER_LEFT, b'-', 0)?;
            let x1 = ((lr - ul) * wide(l2c) + wide(pen)) as f32;
            let y0 = (1.0 - wide(top)) as f32;
            let y1 = (1.0 - (fh(w)? * sc(w)? * HUNDRED / vp_h(w)? + wide(top))) as f32;
            gl::color4ubv(w, rgba)?;
            let ta = (wide(fs) * INSET) as f32;
            let tb = ((wide(fs) - 1.0) * INSET_STEP + INSET) as f32;
            glyph(w, info, b'-', x0, x1, y0, y1, ta, tb, ta)?;
        }
        top = step_down(w, this, info, p, l48, top)? as f32;
        if wide(top) > 1.0 {
            break;
        }
        line = line.wrapping_add(1);
    }
    gl::call(w, slot::END, &[])?;
    gl::call(w, slot::ENABLE, &[CAPS[5]])?;
    Ok(0)
}

/// CAurGUIStringInternal::Draw: Draw(1.0) through the dispatch table.
pub fn string_draw_opaque(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    w.vcall(this, crate::addr::gui_string::DRAW, &[1.0f32.to_bits()])?;
    Ok(0)
}

/// CAurGUIStringInternal::DrawBoundingRect: the bounding rectangle as a line loop in
/// 0xffe5a566 (five vertices: the first side drawn twice), blending, texturing and lighting off
/// around it.
pub fn string_draw_bounding_rect(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    if w.r32(NO_DRAW)? != 0 {
        return Ok(0);
    }
    gl::call(w, slot::DISABLE, &[CAPS[5]])?;
    gl::call(w, slot::DISABLE, &[CAPS[4]])?;
    gl::call(w, slot::DISABLE, &[CAPS[0]])?;
    let y = w.ri32(this + s::Y)? as f64;
    let y0 = (1.0 - y / vp_h(w)?) as f32;
    let yh = w.ri32(this + s::Y)?.wrapping_add(w.ri32(this + s::H)?) as f64;
    let y1 = (1.0 - yh / vp_h(w)?) as f32;
    let x = w.ri32(this + s::X)? as f64;
    let x0 = (x / vp_w(w)?) as f32;
    let xw = w.ri32(this + s::X)?.wrapping_add(w.ri32(this + s::W)?) as f64;
    let x1 = (xw / vp_w(w)?) as f32;
    gl::call(w, slot::BEGIN, &[PRIMS[9]])?;
    gl::color4ubv(w, 0xffe5_a566)?;
    vertex(w, x0, y0)?;
    vertex(w, x0, y1)?;
    vertex(w, x1, y1)?;
    vertex(w, x1, y0)?;
    vertex(w, x0, y1)?;
    gl::call(w, slot::END, &[])?;
    gl::call(w, slot::ENABLE, &[CAPS[5]])?;
    gl::call(w, slot::ENABLE, &[CAPS[0]])?;
    gl::call(w, slot::ENABLE, &[CAPS[4]])?;
    Ok(0)
}

// --- CAurGUIImageInternal ------------------------------------------------------------------------------

/// CAurGUIDraw::CAurGUIDraw.
pub fn draw_ctor(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    w.w32(this, DRAW_VTABLE)?;
    Ok(this)
}

/// The image's constructors' common part: the base classes' vtables, a new Material (operator
/// new 0x4c) at +4.
fn image_base(w: &mut dyn World, this: u32) -> Res<()> {
    draw_ctor(w, this, &[])?;
    w.w32(this, IMAGE_BASE_VTABLE)?;
    w.w32(this, IMAGE_VTABLE)?;
    let m = w.ccall(crate::addr::OPERATOR_NEW, &[0x4c])?;
    let material = if m == 0 { 0 } else { w.tcall(F_MATERIAL_CTOR, m, &[])? };
    w.w32(this + image::MATERIAL, material)?;
    Ok(())
}

/// CAurGUIImageInternal::CAurGUIImageInternal: no texture.
pub fn image_ctor(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    image_base(w, this)?;
    Ok(this)
}

/// CAurGUIImageInternal::CAurGUIImageInternal: the material's textures
/// initialized with the name.
pub fn image_ctor_named(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    image_base(w, this)?;
    let m = w.r32(this + image::MATERIAL)?;
    w.tcall(F_INIT_TEXTURES, m, &[a(args, 0), 0, 0, 0])?;
    Ok(this)
}

/// : a new image, by the constructor
/// that takes the name when there is one.
pub fn new_image(w: &mut dyn World, _: u32, args: &[u32]) -> Res<u32> {
    let name = a(args, 0);
    let m = w.ccall(crate::addr::OPERATOR_NEW, &[image::SIZE])?;
    if m == 0 {
        return Ok(0);
    }
    if name == 0 { image_ctor(w, m, &[]) } else { image_ctor_named(w, m, &[name]) }
}

/// CAurGUIImageInternal::SetTexture.
pub fn image_set_texture(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let m = w.r32(this + image::MATERIAL)?;
    w.tcall(F_INIT_TEXTURES, m, &[a(args, 0), 0, 0, 0])?;
    Ok(0)
}

/// The material's texture handle (the material's +0).
fn texture(w: &mut dyn World, this: u32) -> Res<u32> {
    let m = w.r32(this + image::MATERIAL)?;
    w.r32(m)
}

pub fn image_height(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let t = texture(w, this)?;
    w.vcall(t, TEXTURE_HEIGHT, &[])
}

pub fn image_width(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let t = texture(w, this)?;
    w.vcall(t, TEXTURE_WIDTH, &[])
}

/// The whole texture at the viewport's origin, uncoloured (Draw and Draw(alpha)): the int Draw
/// through the dispatch table with the height asked first.
fn draw_whole(w: &mut dyn World, this: u32, alpha: u32) -> Res<u32> {
    let colour = w.scratch(12)?;
    for i in 0..3 {
        w.wf32(colour + 4 * i, -1.0)?;
    }
    let t = texture(w, this)?;
    let h = w.vcall(t, TEXTURE_HEIGHT, &[])?;
    let t = texture(w, this)?;
    let wd = w.vcall(t, TEXTURE_WIDTH, &[])?;
    w.vcall(this, image::DRAW_I, &[0, 0, wd, h, 0, 0.0f32.to_bits(), colour, alpha])?;
    Ok(0)
}

/// CAurGUIImageInternal::Draw: the whole texture at full alpha.
pub fn image_draw_plain(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    draw_whole(w, this, 1.0f32.to_bits())
}

/// CAurGUIImageInternal::Draw.
pub fn image_draw_alpha(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    draw_whole(w, this, a(args, 0))
}

/// The int draws' conversion: pixels over the open viewport's size, each as `fild; fidiv;
/// fstp dword`.
fn to_unit(w: &mut dyn World, args: &[u32]) -> Res<[f32; 4]> {
    let x = (a(args, 0) as i32 as f64 / vp_w(w)?) as f32;
    let y = (a(args, 1) as i32 as f64 / vp_h(w)?) as f32;
    let ww = (a(args, 2) as i32 as f64 / vp_w(w)?) as f32;
    let hh = (a(args, 3) as i32 as f64 / vp_h(w)?) as f32;
    Ok([x, y, ww, hh])
}

/// CAurGUIImageInternal::Draw (int x, y, w, h, BYTE flip, float angle, Vector *colour
/// float alpha): the float Draw over the open viewport's unit square.
pub fn image_draw_int(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    if w.r32(NO_DRAW)? != 0 {
        return Ok(0);
    }
    let [x, y, ww, hh] = to_unit(w, args)?;
    w.w32(TEXTURE_CACHE, 0)?;
    w.vcall(this, image::DRAW_F, &[x.to_bits(), y.to_bits(), ww.to_bits(), hh.to_bits(), a(args, 4) & 0xff, x87(a(args, 5)), a(args, 6), x87(a(args, 7))])?;
    Ok(0)
}

pub fn image_draw_buffered_int(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    if w.r32(NO_DRAW)? != 0 {
        return Ok(0);
    }
    let [x, y, ww, hh] = to_unit(w, args)?;
    w.vcall(this, image::DRAW_BUFFERED_F, &[x.to_bits(), y.to_bits(), ww.to_bits(), hh.to_bits(), a(args, 4) & 0xff, x87(a(args, 5)), a(args, 6), x87(a(args, 7))])?;
    Ok(0)
}

/// The corner order a flip gives (bits 2 and 3 of the flip byte): None for both (the engine reads
/// uninitialized bytes).
fn corners(flip: u32) -> Option<[u8; 4]> {
    match flip & 0xc {
        0 => Some([0, 1, 2, 3]),
        4 => Some([1, 0, 3, 2]),
        8 => Some([3, 2, 1, 0]),
        _ => None,
    }
}

/// The vertex each texture corner goes to after `turns` quarter turns of the corners `c`.
fn turned(c: [u8; 4], turns: u8) -> [u8; 4] {
    if turns == 0 {
        return c;
    }
    let mut idx = [0u8; 4];
    for k in 0..4 {
        idx[c[k] as usize] = ((k as u8) + turns) % 4;
    }
    idx
}

/// `(colour * 255)` per channel and `prod * alpha * 255`, each rounded to the nearest, packed.
fn packed_colour(w: &mut dyn World, colour: [f32; 3], alpha: f32) -> Res<u32> {
    let r = round_i32((wide(colour[0]) * C255) as f32);
    let g = round_i32((wide(colour[1]) * C255) as f32);
    let b = round_i32((wide(colour[2]) * C255) as f32);
    let al = round_i32((wide(viewport_alpha(w)?) * wide(alpha) * C255) as f32);
    Ok((g.wrapping_shl(8) | r | b.wrapping_shl(16) | al.wrapping_shl(24)) as u32)
}

/// CAurGUIImageInternal::Draw (float x, y, w, h in the viewport's unit square, BYTE
/// flip, float angle, Vector *colour, float alpha): one textured quad.
///
/// The texture's frame (its width over numx, its height over numy) gives the half-texel inset
/// AurTextureMakeCurrent and the material's BindTexture0. Flips swap the corners (4 vertically, 8
/// horizontally); 90, 180 and 270 degrees turn them, any other angle turns the quad about a centre
/// whose y is taken from the width. Lighting off, the material's blend
/// . A colour of (-1, -1, -1) draws white at the alpha times the open viewports'
/// (glColor4f, then glColor4ubv with the alpha truncated); another colour rounds each channel.
pub fn image_draw_float(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    if w.r32(NO_DRAW)? != 0 {
        return Ok(0);
    }
    let (x, y, ww, hh) = (f32::from_bits(a(args, 0)), f32::from_bits(a(args, 1)), f32::from_bits(a(args, 2)), f32::from_bits(a(args, 3)));
    let flip = a(args, 4) & 0xff;
    let mut angle = f32::from_bits(a(args, 5));
    let colour_at = a(args, 6);
    let alpha = f32::from_bits(a(args, 7));
    let t = texture(w, this)?;
    let t2 = texture(w, this)?;
    let num_x = w.vcall(t2, TEXTURE_NUM_X, &[])? as i32;
    let width = w.vcall(t, TEXTURE_WIDTH, &[])? as i32;
    if num_x == 0 || (width == i32::MIN && num_x == -1) {
        return Err(Stop::Declined("an image texture with no frames"));
    }
    let frame_w = width / num_x;
    let t3 = texture(w, this)?;
    let t4 = texture(w, this)?;
    let num_y = w.vcall(t4, TEXTURE_NUM_Y, &[])? as i32;
    let height = w.vcall(t3, TEXTURE_HEIGHT, &[])? as i32;
    if num_y == 0 || (height == i32::MIN && num_y == -1) {
        return Err(Stop::Declined("an image texture with no frames"));
    }
    let frame_h = height / num_y;
    w.ccall(gl::AUR_TEXTURE_MAKE_CURRENT, &[])?;
    let m = w.r32(this + image::MATERIAL)?;
    w.tcall(gl::MATERIAL_BIND_TEXTURE0, m, &[])?;
    let Some(c) = corners(flip) else {
        return Err(Stop::Declined("an image flipped both ways"));
    };
    if angle < 0.0 {
        angle = (wide(angle) + 360.0) as f32;
    }
    gl::call(w, slot::PUSH_MATRIX, &[])?;
    let idx = if angle == 0.0 {
        c
    } else if angle == 90.0 {
        turned(c, 1)
    } else if angle == 180.0 {
        turned(c, 2)
    } else if angle == 270.0 {
        turned(c, 3)
    } else {
        let l40 = (-wide(x) - wide(ww) / TWO) as f32;
        let l44 = (-(1.0 - wide(y)) + wide(ww) / TWO) as f32;
        gl::call(w, slot::LOAD_IDENTITY, &[])?;
        glf(w, slot::TRANSLATEF, &[-l40, -l44, 0.0])?;
        glf(w, slot::ROTATEF, &[x87f(angle), 0.0, 0.0, 1.0])?;
        glf(w, slot::SCALEF, &[1.0, 1.0, 1.0])?;
        glf(w, slot::TRANSLATEF, &[l40, l44, 0.0])?;
        c
    };
    let u = (HALF / frame_w as f64) as f32;
    let v = (HALF / frame_h as f64) as f32;
    gl::call(w, slot::DISABLE, &[CAPS[5]])?;
    let m = w.r32(this + image::MATERIAL)?;
    w.tcall(F_BLEND, m, &[])?;
    let mut uv = [[0f32; 2]; 4];
    uv[idx[0] as usize] = [u, (1.0 - wide(v)) as f32];
    uv[idx[1] as usize] = [u, v];
    uv[idx[2] as usize] = [(1.0 - wide(u)) as f32, v];
    uv[idx[3] as usize] = [(1.0 - wide(u)) as f32, (1.0 - wide(v)) as f32];
    gl::call(w, slot::BEGIN, &[PRIMS[6]])?;
    let colour = [w.rf32(colour_at)?, w.rf32(colour_at + 4)?, w.rf32(colour_at + 8)?];
    if colour == [-1.0; 3] {
        let a4 = (wide(viewport_alpha(w)?) * wide(alpha)) as f32;
        glf(w, slot::COLOR4F, &[1.0, 1.0, 1.0, a4])?;
        let at = trunc_i64(wide(viewport_alpha(w)?) * wide(alpha) * C255) as u32;
        gl::color4ubv(w, at.wrapping_shl(24) | 0x00ff_ffff)?;
    } else {
        let rgba = packed_colour(w, colour, alpha)?;
        gl::color4ubv(w, rgba)?;
    }
    let top = (1.0 - wide(y)) as f32;
    let bottom = (1.0 - (wide(hh) + wide(y))) as f32;
    let right = (wide(ww) + wide(x)) as f32;
    glf(w, slot::TEX_COORD2F, &uv[0])?;
    vertex(w, x87f(x), top)?;
    glf(w, slot::TEX_COORD2F, &uv[1])?;
    vertex(w, x87f(x), bottom)?;
    glf(w, slot::TEX_COORD2F, &uv[2])?;
    vertex(w, right, bottom)?;
    glf(w, slot::TEX_COORD2F, &uv[3])?;
    vertex(w, right, top)?;
    gl::call(w, slot::END, &[])?;
    gl::call(w, slot::POP_MATRIX, &[])?;
    gl::call(w, slot::ENABLE, &[CAPS[5]])?;
    Ok(0)
}

fn wbuf(w: &mut dyn World, at: i32, v: f32) -> Res<()> {
    w.wf32((buf::DATA as i32).wrapping_add(at.wrapping_mul(4)) as u32, v)
}

/// CAurGUIImageInternal::DrawBuffered (float x, y, w, h, BYTE flip, float angle
/// Vector *colour, float alpha): the quad added to the batch at.
///
/// The batch is flushed first when the texture id, the
/// colour flag or the alpha changes, when the quad wouldn't fit in 0x800 floats, or when a flush
/// is forced; the new batch takes this image's texture, material, flag and alpha. The angle is
/// rounded to quarter turns (`(angle + 45) / 90`, truncated); the texture corners go to the
/// vertices without an inset. Without a colour each vertex is x, y, z, u, v; with one the colour
/// word follows z (the channels and the alpha times the open viewports' rounded).
pub fn image_draw_buffered_float(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    if w.r32(NO_DRAW)? != 0 {
        return Ok(0);
    }
    let (x, y, ww, hh) = (f32::from_bits(a(args, 0)), f32::from_bits(a(args, 1)), f32::from_bits(a(args, 2)), f32::from_bits(a(args, 3)));
    let flip = a(args, 4) & 0xff;
    let mut angle = f32::from_bits(a(args, 5));
    let colour_at = a(args, 6);
    let alpha = f32::from_bits(a(args, 7));
    let colour = [w.rf32(colour_at)?, w.rf32(colour_at + 4)?, w.rf32(colour_at + 8)?];
    let coloured = !(colour[0] == -1.0 && colour[1] == -1.0 && colour[2] == -1.0);
    let m = w.r32(this + image::MATERIAL)?;
    let id = w.tcall(F_TEXTURE_ID, m, &[])?;
    let count = w.ri32(buf::COUNT)?;
    let flush = id != w.r32(buf::TEXTURE_ID)?
        || coloured as u8 != w.r8(buf::COLOURED)?
        || alpha != w.rf32(buf::ALPHA)?
        || (coloured && count.wrapping_add(0x18) >= buf::LIMIT)
        || (!coloured && count.wrapping_add(0x14) >= buf::LIMIT)
        || w.r8(buf::FORCE)? != 0;
    if flush {
        let last = w.r32(buf::ALPHA)?;
        flush_quads(w, 0, &[last])?;
        w.w32(buf::TEXTURE_ID, id)?;
        let m = w.r32(this + image::MATERIAL)?;
        w.w32(buf::MATERIAL, m)?;
        w.w8(buf::COLOURED, coloured as u8)?;
        w.wf32(buf::ALPHA, alpha)?;
        w.w8(buf::FORCE, 0)?;
    }
    let Some(c) = corners(flip) else {
        return Err(Stop::Declined("an image flipped both ways"));
    };
    if !angle.is_finite() {
        return Err(Stop::Declined("a buffered image turned past three quarters"));
    }
    angle = wide(angle).rem_euclid(360.0) as f32;
    let turns = ftol((wide(angle) + 45.0) / 90.0).rem_euclid(4) as u8;
    let idx = turned(c, turns);
    let (z0, z1) = (0.0f32, 0.0f32);
    let right = (wide(x) + wide(ww)) as f32;
    let top = (1.0 - wide(y)) as f32;
    let bottom = (1.0 - (wide(y) + wide(hh))) as f32;
    let n = w.ri32(buf::COUNT)?;
    let at = |i: i32| n.wrapping_add(i);
    if !coloured {
        let uv = |k: u8, plus: i32| n.wrapping_add(5 * k as i32).wrapping_add(plus);
        wbuf(w, at(0), x87f(x))?;
        wbuf(w, at(1), top)?;
        wbuf(w, at(2), 0.0)?;
        wbuf(w, uv(idx[0], 3), (wide(z0) + 0.0) as f32)?;
        wbuf(w, uv(idx[0], 4), (1.0 - wide(z1)) as f32)?;
        wbuf(w, at(5), x87f(x))?;
        wbuf(w, at(6), bottom)?;
        wbuf(w, at(7), 0.0)?;
        wbuf(w, uv(idx[1], 3), (wide(z0) + 0.0) as f32)?;
        wbuf(w, uv(idx[1], 4), (0.0 - wide(z1)) as f32)?;
        wbuf(w, at(10), right)?;
        wbuf(w, at(11), bottom)?;
        wbuf(w, at(12), 0.0)?;
        wbuf(w, uv(idx[2], 3), (wide(z0) + 1.0) as f32)?;
        wbuf(w, uv(idx[2], 4), (0.0 - wide(z1)) as f32)?;
        wbuf(w, at(15), right)?;
        wbuf(w, at(16), top)?;
        wbuf(w, at(17), 0.0)?;
        wbuf(w, uv(idx[3], 3), (wide(z0) + 1.0) as f32)?;
        wbuf(w, uv(idx[3], 4), (1.0 - wide(z1)) as f32)?;
        let n = w.ri32(buf::COUNT)?;
        w.wi32(buf::COUNT, n.wrapping_add(0x14))?;
    } else {
        let rgba = packed_colour(w, colour, alpha)?;
        let uv = |k: u8, plus: i32| n.wrapping_add(6 * k as i32).wrapping_add(plus);
        let word = |w: &mut dyn World, i: i32, v: u32| w.w32((buf::DATA as i32).wrapping_add(i.wrapping_mul(4)) as u32, v);
        wbuf(w, at(0), x87f(x))?;
        wbuf(w, at(1), top)?;
        wbuf(w, at(2), 0.0)?;
        word(w, at(3), rgba)?;
        wbuf(w, uv(idx[0], 4), (wide(z0) + 0.0) as f32)?;
        wbuf(w, uv(idx[0], 5), (1.0 - wide(z1)) as f32)?;
        wbuf(w, at(6), x87f(x))?;
        wbuf(w, at(7), bottom)?;
        wbuf(w, at(8), 0.0)?;
        word(w, at(9), rgba)?;
        wbuf(w, uv(idx[1], 4), (wide(z0) + 0.0) as f32)?;
        wbuf(w, uv(idx[1], 5), (wide(z1) + 0.0) as f32)?;
        wbuf(w, at(12), right)?;
        wbuf(w, at(13), bottom)?;
        wbuf(w, at(14), 0.0)?;
        word(w, at(15), rgba)?;
        wbuf(w, uv(idx[2], 4), (1.0 - wide(z0)) as f32)?;
        wbuf(w, uv(idx[2], 5), (wide(z1) + 0.0) as f32)?;
        wbuf(w, at(18), right)?;
        wbuf(w, at(19), top)?;
        wbuf(w, at(20), (wide(z1) + 0.0) as f32)?;
        word(w, at(21), rgba)?;
        wbuf(w, uv(idx[3], 4), (1.0 - wide(z0)) as f32)?;
        wbuf(w, uv(idx[3], 5), (1.0 - wide(z1)) as f32)?;
        let n = w.ri32(buf::COUNT)?;
        w.wi32(buf::COUNT, n.wrapping_add(0x18))?;
    }
    Ok(0)
}

pub fn flush_quads(w: &mut dyn World, _: u32, args: &[u32]) -> Res<u32> {
    let alpha = f32::from_bits(a(args, 0));
    if w.ri32(buf::COUNT)? > 0 {
        gl::call(w, slot::DISABLE, &[CAPS[5]])?;
        w.w32(TEXTURE_CACHE, 0)?;
        w.ccall(gl::AUR_TEXTURE_MAKE_CURRENT, &[])?;
        if w.r32(buf::MATERIAL)? != 0 {
            let m = w.r32(buf::MATERIAL)?;
            w.tcall(gl::MATERIAL_BIND_TEXTURE0, m, &[])?;
            let m = w.r32(buf::MATERIAL)?;
            w.tcall(F_BLEND, m, &[])?;
        }
        if w.r8(buf::COLOURED)? == 0 {
            let a4 = (wide(viewport_alpha(w)?) * wide(alpha)) as f32;
            glf(w, slot::COLOR4F, &[1.0, 1.0, 1.0, a4])?;
            let n = w.ri32(buf::COUNT)?;
            quads_textured(w, 0, &[buf::DATA, (n / 5) as u32])?;
        } else {
            let n = w.ri32(buf::COUNT)?;
            quads_coloured(w, 0, &[buf::DATA, (n / 6) as u32])?;
        }
        gl::call(w, slot::ENABLE, &[CAPS[5]])?;
    }
    w.w32(buf::COUNT, 0)?;
    Ok(0)
}

/// : GL_QUADS of five-float vertices (x, y, z, u, v).
/// Without vertex buffer objects one by one (glTexCoord2f, glVertex3fv); with them (the
/// reference card) from client arrays: no buffer bound, the vertex and texture coordinate arrays
/// on, normals and colours off, glDrawArrays.
pub fn quads_textured(w: &mut dyn World, _: u32, args: &[u32]) -> Res<u32> {
    let (data, count) = (a(args, 0), a(args, 1) as i32);
    if w.ccall(gl::VBO_AVAILABLE, &[])? == 0 {
        gl::call(w, slot::BEGIN, &[7])?;
        let mut i = 0i32;
        while i < count {
            let v = data.wrapping_add((i as u32).wrapping_mul(0x14));
            let (u, t) = (w.r32(v + 0xc)?, w.r32(v + 0x10)?);
            gl::call(w, slot::TEX_COORD2F, &[x87(u), x87(t)])?;
            gl::call(w, slot::VERTEX3FV, &[v])?;
            i += 1;
        }
        gl::call(w, slot::END, &[])?;
    } else {
        let bind = w.r32(gl::EXT_BIND_BUFFER)?;
        w.call(bind, Conv::Cdecl, 0, &[0x8892, 0])?;
        let stride = 0x14u32;
        gl::call(w, slot::ENABLE_CLIENT_STATE, &[CLIENT_STATES[3]])?;
        gl::call(w, slot::ENABLE_CLIENT_STATE, &[CLIENT_STATES[0]])?;
        gl::call(w, slot::DISABLE_CLIENT_STATE, &[CLIENT_STATES[1]])?;
        gl::call(w, slot::DISABLE_CLIENT_STATE, &[CLIENT_STATES[2]])?;
        gl::call(w, slot::TEX_COORD_POINTER, &[2, 0x1406, stride, data.wrapping_add(0xc)])?;
        gl::call(w, slot::VERTEX_POINTER, &[3, 0x1406, stride, data])?;
        gl::call(w, slot::DRAW_ARRAYS, &[7, 0, count as u32])?;
    }
    Ok(0)
}

/// : GL_QUADS of six-float vertices (x, y, z, RGBA, u, v).
/// Every vertex attribute array off first (glGetIntegerv's count of them); without vertex buffer
/// objects one by one (glColor4ubv, glTexCoord2f, glVertex3fv); with them, fewer than 0x800 copied
/// into the pool (its 24 x 2048 bytes requested the first time) and drawn from it, more from the
/// client arrays with no buffer bound; the colour and texture coordinate arrays off after.
pub fn quads_coloured(w: &mut dyn World, _: u32, args: &[u32]) -> Res<u32> {
    let (data, count) = (a(args, 0), a(args, 1) as i32);
    gl::call(w, slot::GET_INTEGERV, &[0x8869, pool::ATTRIBS])?;
    let mut i = 0i32;
    while i < w.ri32(pool::ATTRIBS)? {
        let f = w.r32(gl::EXT_DISABLE_VERTEX_ATTRIB)?;
        w.call(f, Conv::Cdecl, 0, &[i as u32])?;
        i += 1;
    }
    if w.ccall(gl::VBO_AVAILABLE, &[])? == 0 {
        gl::call(w, slot::BEGIN, &[7])?;
        let mut i = 0i32;
        while i < count {
            let v = data.wrapping_add((i as u32).wrapping_mul(0x18));
            gl::call(w, slot::COLOR4UBV, &[v + 0xc])?;
            let (u, t) = (w.r32(v + 0x10)?, w.r32(v + 0x14)?);
            gl::call(w, slot::TEX_COORD2F, &[x87(u), x87(t)])?;
            gl::call(w, slot::VERTEX3FV, &[v])?;
            i += 1;
        }
        gl::call(w, slot::END, &[])?;
        return Ok(0);
    }
    if count < 0x800 {
        if w.r32(pool::HANDLE)? == 0 {
            let size = w.r32(pool::STRIDE)?.wrapping_shl(0xb);
            w.ccall(gl::REQUEST_POOL, &[0, size, 0x42, 0, pool::HANDLE])?;
        }
        let size = w.r32(pool::STRIDE)?.wrapping_mul(count as u32);
        let handle = w.r32(pool::HANDLE)?;
        let at = w.ccall(gl::LOCK_POOL, &[handle, 0, size, 1])?;
        let mut bytes = vec![0u8; size as usize];
        w.read(data, &mut bytes)?;
        w.write(at, &bytes)?;
        let handle = w.r32(pool::HANDLE)?;
        w.ccall(gl::UNLOCK_POOL, &[handle])?;
        let (stride, handle) = (w.r32(pool::STRIDE)?, w.r32(pool::HANDLE)?);
        w.ccall(gl::SET_VERTEX_BUFFER, &[stride, 0, handle, 0])?;
        let (stride, handle) = (w.r32(pool::STRIDE)?, w.r32(pool::HANDLE)?);
        w.ccall(gl::SET_COLOR_BUFFER, &[stride, 0xc, handle, 0])?;
        let (stride, handle) = (w.r32(pool::STRIDE)?, w.r32(pool::HANDLE)?);
        w.ccall(gl::SET_TEX_COORD_BUFFER, &[stride, 0x10, handle, 0])?;
        gl::call(w, slot::ENABLE_CLIENT_STATE, &[CLIENT_STATES[3]])?;
        gl::call(w, slot::ENABLE_CLIENT_STATE, &[CLIENT_STATES[2]])?;
        gl::call(w, slot::ENABLE_CLIENT_STATE, &[CLIENT_STATES[0]])?;
        gl::call(w, slot::DISABLE_CLIENT_STATE, &[CLIENT_STATES[1]])?;
        gl::call(w, slot::DRAW_ARRAYS, &[7, 0, count as u32])?;
    } else {
        let bind = w.r32(gl::EXT_BIND_BUFFER)?;
        w.call(bind, Conv::Cdecl, 0, &[0x8892, 0])?;
        let stride = 0x18u32;
        gl::call(w, slot::ENABLE_CLIENT_STATE, &[CLIENT_STATES[3]])?;
        gl::call(w, slot::ENABLE_CLIENT_STATE, &[CLIENT_STATES[2]])?;
        gl::call(w, slot::ENABLE_CLIENT_STATE, &[CLIENT_STATES[0]])?;
        gl::call(w, slot::DISABLE_CLIENT_STATE, &[CLIENT_STATES[1]])?;
        gl::call(w, slot::COLOR_POINTER, &[4, 0x1401, stride, data.wrapping_add(0xc)])?;
        gl::call(w, slot::TEX_COORD_POINTER, &[2, 0x1406, stride, data.wrapping_add(0x10)])?;
        gl::call(w, slot::VERTEX_POINTER, &[3, 0x1406, stride, data])?;
        gl::call(w, slot::DRAW_ARRAYS, &[7, 0, count as u32])?;
        let bind = w.r32(gl::EXT_BIND_BUFFER)?;
        w.call(bind, Conv::Cdecl, 0, &[0x8892, 0])?;
    }
    gl::call(w, slot::DISABLE_CLIENT_STATE, &[CLIENT_STATES[2]])?;
    gl::call(w, slot::DISABLE_CLIENT_STATE, &[CLIENT_STATES[0]])?;
    Ok(0)
}

pub fn model(f: u32) -> Option<crate::overlay::Model> {
    Some(match f {
        0x0047_b500 => string_draw,
        0x0047_a130 => string_draw_opaque,
        0x0047_a800 => string_draw_bounding_rect,
        0x0047_cd50 => image_ctor,
        0x0047_d070 => image_ctor_named,
        0x0047_ce50 => image_set_texture,
        0x0047_ce80 => image_height,
        0x0047_cec0 => image_width,
        0x0047_cf00 => image_draw_plain,
        0x0047_cfa0 => image_draw_alpha,
        0x0047_d210 => image_draw_int,
        0x0047_d2f0 => image_draw_float,
        0x0047_e2b0 => image_draw_buffered_int,
        0x0047_e390 => image_draw_buffered_float,
        0x0047_ea60 => flush_quads,
        0x0047_eb60 => new_image,
        0x0047_cd10 => draw_ctor,
        0x0047_9270 => viewport_alpha_model,
        0x0047_9460 => open_viewport,
        0x0047_99c0 => close_viewport,
        0x0043_1140 => quads_coloured,
        0x0043_1590 => quads_textured,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drawworld::DrawWorld;
    use crate::gl::Gl;
    use crate::mem::{Draw, Font, FontMetrics, GuiString, Host};

    /// Two textures and a 16x16-cell font in a 256-pixel texture (fontheight 0.16).
    struct TestHost;

    impl Host for TestHost {
        fn gui(&mut self, _: &str) -> Option<Vec<u8>> {
            None
        }
        fn tlk(&mut self, _: u32) -> Vec<u8> {
            Vec::new()
        }
        fn texture_size(&mut self, name: &str) -> Option<(u32, u32)> {
            match name {
                "tex" => Some((64, 32)),
                "font" => Some((256, 256)),
                _ => None,
            }
        }
        fn font(&mut self, _: &str) -> Option<Font> {
            None
        }
        fn font_metrics(&mut self, name: &str) -> Option<FontMetrics> {
            (name == "font").then(|| {
                let ul = (0..256).map(|c| [(c % 16) as f32 / 16.0, 1.0 - (c / 16) as f32 / 16.0, 0.0]).collect();
                let lr = (0..256).map(|c| [((c % 16) as f32 + 0.5) / 16.0, 1.0 - ((c / 16) as f32 + 1.0) / 16.0, 0.0]).collect();
                FontMetrics { numchars: 256, fontheight: 0.16, baselineheight: 0.12, texturewidth: 2.56, spacing_r: 0.01, spacing_b: 0.0, upper_left: ul, lower_right: lr }
            })
        }
    }

    fn colour(w: &mut DrawWorld, c: [f32; 3]) -> u32 {
        let at = w.scratch(12).unwrap();
        for (i, v) in c.iter().enumerate() {
            w.wf32(at + 4 * i as u32, *v).unwrap();
        }
        at
    }

    /// : the alphas of levels 0 to the depth multiplied, each step rounded to a float.
    #[test]
    fn the_viewports_alpha_multiplies_the_open_levels() {
        let mut host = TestHost;
        let mut w = DrawWorld::new(&mut host, 640, 480).unwrap();
        assert_eq!(viewport_alpha(&mut w).unwrap(), 1.0);
        for (i, a) in [0.5f32, 0.1, 0.3].iter().enumerate() {
            w.wf32(vp::ALPHAS + 4 * (i as u32 + 1), *a).unwrap();
        }
        w.w16(vp::DEPTH, 3).unwrap();
        let expected = (((0.5f64 * 0.1f32 as f64) as f32 as f64) * 0.3f32 as f64) as f32;
        assert_eq!(viewport_alpha(&mut w).unwrap().to_bits(), expected.to_bits());
        // An emptied stack (depth -1) multiplies nothing.
        w.w16(vp::DEPTH, 0xffff).unwrap();
        assert_eq!(viewport_alpha(&mut w).unwrap(), 1.0);
    }

    /// : a rectangle with nothing on the window opens nothing and answers 0; one that
    /// opens nests at the parent's origin, glViewport's y counted from the window's bottom, the
    /// fill (-2, -2, -2) is black at 150/255 and (-1, -1, -1) or an alpha under half a 255th none.
    #[test]
    fn a_viewport_opens_nested_or_is_refused() {
        let mut host = TestHost;
        let mut w = DrawWorld::new(&mut host, 640, 480).unwrap();
        let none = colour(&mut w, [-1.0; 3]);
        for args in [[-50, 0, 40, 10], [0, -20, 10, 19], [0, 0, 0, 10], [0, 0, 10, -1], [640, 0, 10, 10], [0, 480, 10, 10]] {
            let a: Vec<u32> = args.iter().map(|&v| v as u32).chain([none, 0, 1.0f32.to_bits()]).collect();
            assert_eq!(open_viewport(&mut w, 0, &a).unwrap(), 0, "{args:?}");
            assert!(w.take().is_empty());
        }
        let black = colour(&mut w, [-2.0; 3]);
        assert_eq!(open_viewport(&mut w, 0, &[100, 50, 200, 100, black, 0, 1.0f32.to_bits()]).unwrap(), 1);
        let gl = w.take();
        assert_eq!(gl[0], Gl::Viewport([100, 480 - 50 - 100, 200, 100]));
        assert!(gl.contains(&Gl::Color4ub([0, 0, 0, 0x96])), "{gl:?}");
        // A child at (10, 5) of it: the window's (110, 55); no fill under 0.5/255.
        let red = colour(&mut w, [1.0, 0.0, 0.0]);
        assert_eq!(open_viewport(&mut w, 0, &[10, 5, 20, 20, red, 0, 0.0019f32.to_bits()]).unwrap(), 1);
        assert_eq!(w.take(), vec![Gl::Viewport([110, 480 - 55 - 20, 20, 20])]);
        assert_eq!(w.ri16(vp::DEPTH).unwrap(), 2);
        // Closing goes back to the parent's rectangle, and the depth test off (its flag 0).
        close_viewport(&mut w, 0, &[]).unwrap();
        assert_eq!(w.take(), vec![Gl::Viewport([100, 330, 200, 100]), Gl::Disable(crate::gl::CAPS[11])]);
        // A 3D view's (flag 1): the depth and stencil cleared, the depth test on.
        open_viewport(&mut w, 0, &[0, 0, 20, 20, none, 1, 1.0f32.to_bits()]).unwrap();
        assert_eq!(w.take()[1..], [Gl::Clear(0x500), Gl::Enable(crate::gl::CAPS[11])]);
    }

    fn image_colours(c: [f32; 3]) -> Vec<Gl> {
        let mut host = TestHost;
        let mut w = DrawWorld::new(&mut host, 640, 480).unwrap();
        w.draw(&Draw::Image { name: b"tex".to_vec(), x: 0, y: 0, w: 64, h: 32, flip: 0, angle: 0.0, color: c, alpha: 0.5 }).unwrap();
        w.take().into_iter().filter(|g| matches!(g, Gl::Color4ub(_) | Gl::Color4f(_))).collect()
    }

    /// CAurGUIImageInternal::Draw: white takes glColor4f and a glColor4ubv whose alpha is
    /// truncated (0.5 x 255 = 127.5 gives 127); a colour rounds to the nearest, ties to even (128).
    #[test]
    fn an_images_white_alpha_truncates_and_a_colours_rounds() {
        let one = 1.0f32.to_bits();
        assert_eq!(image_colours([-1.0; 3]), vec![Gl::Color4f([one, one, one, 0.5f32.to_bits()]), Gl::Color4ub([255, 255, 255, 127])]);
        assert_eq!(image_colours([1.0, 0.5, 0.0]), vec![Gl::Color4ub([255, 128, 0, 128])]);
    }

    /// DrawBuffered: quads of one texture, colour flag and alpha wait in the batch; a change of
    /// alpha flushes the batch first; the flush draws the
    /// five-float vertices from client arrays (the reference card's vertex buffer objects).
    #[test]
    fn buffered_quads_flush_when_the_batch_changes() {
        let mut host = TestHost;
        let mut w = DrawWorld::new(&mut host, 640, 480).unwrap();
        let quad = |alpha: f32| Draw::Buffered { name: b"tex".to_vec(), x: 0, y: 0, w: 8, h: 8, flip: 0, angle: 0.0, color: [-1.0; 3], alpha };
        w.draw(&quad(1.0)).unwrap();
        w.draw(&quad(1.0)).unwrap();
        assert_eq!(w.ri32(buf::COUNT).unwrap(), 0x28);
        assert!(w.take().is_empty());
        w.draw(&quad(0.5)).unwrap();
        let gl = w.take();
        let one = 1.0f32.to_bits();
        assert!(gl.contains(&Gl::Color4f([one, one, one, one])), "{gl:?}");
        assert_eq!(gl.iter().filter(|g| matches!(g, Gl::Vertex3fv(_))).count(), 8);
        assert_eq!(w.ri32(buf::COUNT).unwrap(), 0x14);
        w.draw(&Draw::Flush { alpha: 0.5 }).unwrap();
        assert_eq!(w.take().iter().filter(|g| matches!(g, Gl::Vertex3fv(_))).count(), 4);
        assert_eq!(w.ri32(buf::COUNT).unwrap(), 0);
    }

    fn text(s: &[u8], alignment: u32) -> GuiString {
        GuiString {
            text: s.to_vec(),
            font: b"font".to_vec(),
            color: [1.0, 1.0, 1.0],
            alpha: 1.0,
            alignment,
            position: (10, 20),
            size: (300, 40),
            lines: vec![s.to_vec()],
            widths: vec![100],
            lengths: vec![s.len() as i32],
            scale: 1.0,
            font_scale: 1.0,
            cursor: -1,
            fonts: [b"font".to_vec(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new()],
        }
    }

    fn texcoords(gl: &[Gl]) -> Vec<[f32; 2]> {
        gl.iter().filter_map(|g| if let Gl::TexCoord2f(t) = g { Some(t.map(f32::from_bits)) } else { None }).collect()
    }

    /// CAurGUIStringInternal::Draw: a glyph's texture coordinates are its cell less the font
    /// scale's offsets (1e-4 x scale across; (scale - 1) x 0.0009 + 1e-4 down at the top),
    /// characters below 0x20 are white, and a centred line starts at half the free width.
    #[test]
    fn a_glyph_takes_its_cell_less_the_font_scales_offsets() {
        let mut host = TestHost;
        // A 2560-pixel window: the font scale 1.5.
        let mut w = DrawWorld::new(&mut host, 2560, 1440).unwrap();
        let mut s = text(&[b'A', 1], 9);
        s.font_scale = 1.5;
        s.color = [1.0, 0.0, 0.0];
        w.draw(&Draw::Text { string: s, alpha: 1.0 }).unwrap();
        let gl = w.take();
        let ta = (1.5f64 * INSET) as f32;
        let tb = ((1.5f64 - 1.0) * INSET_STEP + INSET) as f32;
        assert_eq!(texcoords(&gl)[0], [((1.0f32 / 16.0) as f64 - ta as f64) as f32, ((1.0f32 - 4.0 / 16.0) as f64 - tb as f64) as f32]);
        let colours: Vec<[u8; 4]> = gl.iter().filter_map(|g| if let Gl::Color4ub(c) = g { Some(*c) } else { None }).collect();
        assert_eq!(colours, [[255, 0, 0, 255], [255, 255, 255, 255]]);
        // Centred (2): the pen starts at x + (300 - 100) / 2 over the window's width.
        let mut host = TestHost;
        let mut w = DrawWorld::new(&mut host, 640, 480).unwrap();
        w.draw(&Draw::Text { string: text(b"A", 10), alpha: 1.0 }).unwrap();
        let first = w.take().into_iter().find_map(|g| if let Gl::Vertex4f(v) = g { Some(f32::from_bits(v[0])) } else { None }).unwrap();
        assert_eq!(first, (200.0f64 / (640.0 * 2.0) + (10.0f64 / 640.0) as f32 as f64) as f32);
    }

    /// A line cut inside a word (its length negative) ends with the hyphen's glyph (cell 0x2d).
    #[test]
    fn a_cut_line_ends_with_a_hyphen() {
        let mut host = TestHost;
        let mut w = DrawWorld::new(&mut host, 640, 480).unwrap();
        let mut s = text(b"ABCD", 9);
        s.lengths = vec![-2, 2];
        s.widths = vec![40, 40];
        w.draw(&Draw::Text { string: s, alpha: 1.0 }).unwrap();
        let us: Vec<f32> = texcoords(&w.take()).iter().map(|t| t[0]).step_by(4).collect();
        let cell = |c: u32| (((c % 16) as f32 / 16.0) as f64 - INSET as f32 as f64) as f32;
        assert_eq!(us, [cell(0x41), cell(0x42), cell(0x2d), cell(0x43), cell(0x44)]);
    }

    #[test]
    fn viewport_stack_caps_overflow_and_underflow_and_buffered_angles_wrap() {
        let mut host = TestHost;
        let mut w = DrawWorld::new(&mut host, 640, 480).unwrap();
        let none = colour(&mut w, [-1.0; 3]);
        // Closing at depth 0 must be a safe no-op (no underflow).
        assert_eq!(close_viewport(&mut w, 0, &[]).unwrap(), 0);
        assert_eq!(w.ri16(vp::DEPTH).unwrap(), 0);
        // Opening > 9 nested viewports must refuse instead of overflowing into buf::DATA.
        for _ in 0..9 {
            assert_eq!(open_viewport(&mut w, 0, &[0, 0, 100, 100, none, 0, 1.0f32.to_bits()]).unwrap(), 1);
        }
        assert_eq!(w.ri16(vp::DEPTH).unwrap(), 9);
        assert_eq!(open_viewport(&mut w, 0, &[0, 0, 100, 100, none, 0, 1.0f32.to_bits()]).unwrap(), 0);
        assert_eq!(w.ri16(vp::DEPTH).unwrap(), 9);

        // Buffered image rotation near 360 deg and negative angles must not fail with Stop::Declined.
        for angle in [-90.0f32, -1.0, 315.0, 359.0, 360.0] {
            w.draw(&Draw::Buffered { name: b"tex".to_vec(), x: 0, y: 0, w: 16, h: 16, flip: 0, angle, color: [-1.0; 3], alpha: 1.0 }).unwrap();
        }
        w.draw(&Draw::Flush { alpha: 1.0 }).unwrap();
        assert!(!w.take().is_empty());
    }
}
