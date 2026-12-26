//! CAurGUIStringInternal, the renderer's text object, as the GUI asks it:
//! its text, colour, alignment, cursor and bounding rectangle, the lines WrapStrings breaks the
//! text into (the hyphen and space rules) and the heights it measures, with the CExoArrayList<int>
//! helpers and the CAurTexture getters those call (the font's metrics are the TXI's, behind the
//! font texture: CAurTextureBasic ).
//!
//! Not here: the constructor and SetFontTexture (they make and release CAurTexture handles:
//! texture management), the destructor, Draw and DrawBoundingRect (GL); a twin records them.

use crate::fpu::ftol;
use crate::world::{Mem, Res, World};

use super::a;

/// CAurGUIStringInternal's dispatch table.
pub const STRING_VTABLE: u32 = 0x0098_c0cc;

/// Field offsets of CAurGUIStringInternal.
pub mod s {
    /// The bounding rectangle in pixels (ints): position, then size.
    pub const X: u32 = 0x04;
    pub const Y: u32 = 0x08;
    pub const W: u32 = 0x0c;
    pub const H: u32 = 0x10;
    /// `char *`: the text (its own copy; operator new).
    pub const TEXT: u32 = 0x14;
    /// CAurTexture handles: the font, its 2x and 3x versions (the font scale picks), and three
    /// alternates (the "_ps" fonts) that Draw uses instead when says so.
    pub const FONT: u32 = 0x18;
    pub const FONT_2X: u32 = 0x1c;
    pub const FONT_3X: u32 = 0x20;
    pub const ALTERNATES: u32 = 0x24;
    /// Vector: the colour.
    pub const COLOR: u32 = 0x30;
    /// CExoArrayList<int>: each line's width in pixels, and its length in characters (negative:
    /// the line was broken inside a word, and Draw adds a hyphen).
    pub const WIDTHS: u32 = 0x3c;
    pub const WIDTH_COUNT: u32 = 0x40;
    pub const LENGTHS: u32 = 0x48;
    pub const LINE_COUNT: u32 = 0x4c;
    /// f32: the text's scale (NewCAurGUIString's times the font scale).
    pub const SCALE: u32 = 0x54;
    /// i16: the cursor's index (-1: none).
    pub const CURSOR: u32 = 0x58;
    /// u8: bits 0-2 horizontal (1 left, 2 centre, 4 right), bits 3-5 vertical (8 top, 0x10
    /// middle, 0x20 bottom). 9 from the constructor.
    pub const ALIGNMENT: u32 = 0x5a;
    /// f32: the font scale SCALE was last made with.
    pub const FONT_SCALE: u32 = 0x5c;
    pub const SIZE: u32 = 0x60;
}

/// CAurFontInfo.
pub mod font {
    pub const NUMCHARS: u32 = 0x00;
    /// f32s, in TXI units (100 pixels each).
    pub const HEIGHT: u32 = 0x04;
    pub const BASELINE: u32 = 0x08;
    pub const TEXTURE_WIDTH: u32 = 0x0c;
    pub const SPACING_R: u32 = 0x10;
    pub const SPACING_B: u32 = 0x14;
    /// CExoArrayList<Vector>: each character's cell, upper left and lower right (texture
    /// coordinates, 12 bytes an entry).
    pub const UPPER_LEFT: u32 = 0x18;
    pub const LOWER_RIGHT: u32 = 0x24;
}

/// f32: the font scale computes from the window's width (1.0 up to 2045 pixels
/// then 0.5 more per 1024).
pub const FONT_SCALE_GLOBAL: u32 = 0x009f_5f64;
/// i16: the display mode in use, and its table (10 bytes a mode: width, height, as
/// i16s) that the float bounding-rectangle methods divide by.
pub const MODE_INDEX: u32 = 0x00a3_09c0;
pub const MODE_WIDTH: u32 = 0x00a3_09cc;
pub const MODE_HEIGHT: u32 = 0x00a3_09ce;

const HUNDRED: f64 = 100.0;
const HALF: f64 = 0.5;
const HALF_F32: f32 = 0.5;
const QUARTER: f64 = 0.25;

// The functions these call.
pub const F_WRAP: u32 = 0x0047_af30;
pub const F_IDEAL_HEIGHT: u32 = 0x0047_aca0;
pub const F_INT_LIST_ADD: u32 = 0x0044_91c0;
pub const F_INT_LIST_CTOR: u32 = 0x0044_9230;
pub const F_INT_LIST_ALLOCATE: u32 = 0x0044_9320;
pub const F_INT_LIST_COPY: u32 = 0x0049_b760;
pub const F_INT_LIST_ASSIGN: u32 = 0x0042_8fc0;
pub const F_INT_LIST_DTOR: u32 = 0x0047_3e50;
/// _isalpha (the C runtime's, with its locale: the C locale in the English game, the
/// Polish one when the talk table is Polish, CClientExoApp::StartServices).
pub const F_ISALPHA: u32 = 0x0091_f4e0;

/// The font texture's CAurTexture slots: the font info and
/// the texture's name.
pub const TEXTURE_FONT_INFO: u32 = 0x38;
pub const TEXTURE_NAME: u32 = 0x40;

fn wide(v: f32) -> f64 {
    v as f64
}

/// : the font scale for the window size (height-capped so 21:9/32:9 ultrawide does not
/// over-scale vertically), stored in `FONT_SCALE_GLOBAL`.
pub fn font_scale(w: &mut dyn World) -> Res<f32> {
    let width = w.ri32(crate::addr::SCREEN_WIDTH)?;
    let height = w.ri32(crate::addr::SCREEN_HEIGHT).unwrap_or(0);
    let eff_width = if height > 0 { width.min(height.saturating_mul(16) / 9) } else { width };
    let over = eff_width.wrapping_sub(0x3fe);
    let over = if over < 0 { 0 } else { over };
    let steps = over.wrapping_add((over >> 31) & 0x3ff) >> 10;
    let scale = (steps as f64 * wide(HALF_F32) + 1.0) as f32;
    w.wf32(FONT_SCALE_GLOBAL, scale)?;
    Ok(scale)
}

/// : when the font scale changed since the string last looked, its scale follows
/// (`scale * new / old`), guarding against `old == 0.0` or non-finite values.
pub fn rescale(w: &mut dyn World, this: u32) -> Res<()> {
    let mine = w.rf32(this + s::FONT_SCALE)?;
    let global = w.rf32(FONT_SCALE_GLOBAL)?;
    // fucompp; test ah, 0x44; jp: rescaled unless equal (unordered rescales).
    if mine == global {
        return Ok(());
    }
    let old = mine;
    w.wf32(this + s::FONT_SCALE, global)?;
    let new = w.rf32(this + s::FONT_SCALE)?;
    let scale = w.rf32(this + s::SCALE)?;
    if old == 0.0 || !old.is_finite() || !scale.is_finite() {
        w.wf32(this + s::SCALE, new)?;
    } else {
        w.wf32(this + s::SCALE, (wide(new) / wide(old) * wide(scale)) as f32)?;
    }
    Ok(())
}

/// The font's CAurFontInfo: the font texture's (a vcall, as the code makes it).
fn font_info(w: &mut dyn World, this: u32) -> Res<u32> {
    let texture = w.r32(this + s::FONT)?;
    w.vcall(texture, TEXTURE_FONT_INFO, &[])
}

/// A character's cell corner: x (or y, `plus` 4) of the upper-left or lower-right list's entry.
fn cell(w: &mut dyn World, info: u32, list: u32, c: u8, plus: u32) -> Res<f64> {
    let data = w.r32(info + list)?;
    Ok(wide(w.rf32(data.wrapping_add(c as u32 * 12) + plus)?))
}

/// The metrics a width needs: texture width, spacingR, the string's scale.
struct Metrics {
    info: u32,
    texture_width: f64,
    spacing: f64,
    scale: f64,
}

impl Metrics {
    fn of(w: &mut dyn World, this: u32, info: u32) -> Res<Metrics> {
        Ok(Metrics {
            info,
            texture_width: wide(w.rf32(info + font::TEXTURE_WIDTH)?),
            spacing: wide(w.rf32(info + font::SPACING_R)?),
            scale: wide(w.rf32(this + s::SCALE)?),
        })
    }

    /// `fld spacingR; fadd lr.x; fsub ul.x; fmul texturewidth; fmul scale; fmul 100.0`.
    fn spaced_first(&self, w: &mut dyn World, c: u8) -> Res<i32> {
        let lr = cell(w, self.info, font::LOWER_RIGHT, c, 0)?;
        let ul = cell(w, self.info, font::UPPER_LEFT, c, 0)?;
        Ok(ftol((self.spacing + lr - ul) * self.texture_width * self.scale * HUNDRED))
    }

    /// The glyph alone: `fld lr.x; fsub ul.x; fmul texturewidth; fmul scale; fmul 100.0`.
    fn glyph(&self, w: &mut dyn World, c: u8) -> Res<i32> {
        let lr = cell(w, self.info, font::LOWER_RIGHT, c, 0)?;
        let ul = cell(w, self.info, font::UPPER_LEFT, c, 0)?;
        Ok(ftol((lr - ul) * self.texture_width * self.scale * HUNDRED))
    }

    /// The advance: `(lr.x - ul.x) * texturewidth + spacingR`, times the scale and 100, plus
    /// `round` (0.25 where the loop sums them, none where a break takes one back).
    fn advance(&self, w: &mut dyn World, c: u8, round: f64) -> Res<i32> {
        let lr = cell(w, self.info, font::LOWER_RIGHT, c, 0)?;
        let ul = cell(w, self.info, font::UPPER_LEFT, c, 0)?;
        let v = ((lr - ul) * self.texture_width + self.spacing) * self.scale * HUNDRED;
        Ok(ftol(if round == 0.0 { v } else { v + round }))
    }
}

fn byte(w: &mut dyn World, at: u32) -> Res<u8> {
    w.r8(at)
}

fn strlen(w: &mut dyn World, at: u32) -> Res<u32> {
    let mut n = 0u32;
    while w.r8(at.wrapping_add(n))? != 0 {
        n += 1;
        if n > 1 << 20 {
            return Err(crate::world::Stop::Declined("runaway string"));
        }
    }
    Ok(n)
}

fn strcpy(w: &mut dyn World, to: u32, from: u32) -> Res<()> {
    let n = strlen(w, from)?;
    let mut bytes = vec![0u8; n as usize + 1];
    w.read(from, &mut bytes[..n as usize])?;
    w.write(to, &bytes)
}

fn isalpha(w: &mut dyn World, c: u8) -> Res<bool> {
    Ok(w.ccall(F_ISALPHA, &[c as u32])? != 0)
}

fn add(w: &mut dyn World, list: u32, v: i32) -> Res<()> {
    w.tcall(F_INT_LIST_ADD, list, &[v as u32])?;
    Ok(())
}

/// CAurGUIStringInternal::WrapStrings: the
/// text broken into lines no wider than `width`. Breaks fall after a space (whose width the
/// line then loses) or after a hyphen between two letters; a word with no break before the
/// width is cut a character early, the line's length negative (Draw adds the hyphen whose width
/// is counted). Newlines end lines (one empty line per extra newline). Nothing for a string at
/// the origin with no width, nor for one or two characters wider than the width ('o's measure)
/// it gives up after 100 lines.
pub fn wrap_strings(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    if w.r32(this + s::X)? == 0 && w.r32(this + s::W)? == 0 {
        return Ok(0);
    }
    rescale(w, this)?;
    let info = font_info(w, this)?;
    w.w32(this + s::WIDTH_COUNT, 0)?;
    w.w32(this + s::LINE_COUNT, 0)?;
    let text = w.r32(this + s::TEXT)?;
    let mut start = text;
    let mut p = text;
    let m = Metrics::of(w, this, info)?;
    // : the space's width with its spacing, unused after.
    let _space = m.spaced_first(w, b' ')? as i16;
    let c0 = byte(w, p)?;
    let mut break_width = m.glyph(w, c0)? as i16;
    let mut cur = break_width as i32;
    let limit = if a(args, 0) == u32::MAX { w.r16(this + s::W)? as i16 } else { a(args, 0) as i16 };
    let o = m.spaced_first(w, b'o')? as i16;
    let t = w.r32(this + s::TEXT)?;
    let n = strlen(w, t)?;
    if (n == 1 && (limit as i32) < o as i32) || (n > 0 && n <= 2 && (limit as i32) < (o as i32) << 1) {
        // Keep short 1-2 character labels visible as one line rather than clearing LINE_COUNT to 0.
        let c_first = byte(w, t)?;
        let mut wsum = m.glyph(w, c_first)?;
        for idx in 1..n {
            let ch = byte(w, t.wrapping_add(idx))?;
            wsum = wsum.wrapping_add(m.advance(w, ch, QUARTER)?);
        }
        add(w, this + s::WIDTHS, wsum)?;
        add(w, this + s::LENGTHS, n as i32)?;
        return Ok(0);
    }
    let mut lines = 0i32;
    while byte(w, p)? != 0 {
        lines += 1;
        if lines > 4096 {
            // A CExoString of the text made and destroyed (nothing else).
            let t = w.r32(this + s::TEXT)?;
            let n = strlen(w, t)?;
            let mut bytes = vec![0u8; n as usize];
            w.read(t, &mut bytes)?;
            let temp = w.scratch(8)?;
            w.exo_init(temp, &bytes)?;
            w.exo_drop(temp)?;
            return Ok(0);
        }
        let mut brk = 0u32;
        while byte(w, p)? == b'\n' {
            p = p.wrapping_add(1);
            start = p;
            add(w, this + s::WIDTHS, 0)?;
            add(w, this + s::LENGTHS, 0)?;
        }
        if byte(w, p)? == 0 {
            cur = limit as i32;
        }
        while cur < limit as i32 {
            let c = byte(w, p)?;
            let breaks = c == b' '
                || (c == b'-' && p > start && {
                    let before = byte(w, p.wrapping_sub(1))?;
                    isalpha(w, before)? && {
                        let after = byte(w, p.wrapping_add(1))?;
                        isalpha(w, after)?
                    }
                });
            if breaks {
                brk = p;
                break_width = cur as i16;
            }
            p = p.wrapping_add(1);
            let c = byte(w, p)?;
            if c == 0 || c == b'\n' {
                break;
            }
            cur = m.advance(w, c, QUARTER)?.wrapping_add(cur);
            if byte(w, p)? == b' ' {
                brk = p;
                break_width = cur as i16;
            }
        }
        let c = byte(w, p)?;
        if c == 0 || c == b'\n' {
            add(w, this + s::WIDTHS, cur)?;
            add(w, this + s::LENGTHS, p.wrapping_sub(start) as i32)?;
            if byte(w, p)? == b'\n' {
                p = p.wrapping_add(1);
            }
        } else if brk == 0 {
            break_width = cur as i16;
            let c = byte(w, p)?;
            break_width = (break_width as i32).wrapping_sub(m.advance(w, c, 0.0)?) as i16;
            p = p.wrapping_sub(1);
            if p <= start {
                // Single character already exceeds width: emit it so text stays visible and progresses.
                let first_c = byte(w, start)?;
                p = start.wrapping_add(1);
                add(w, this + s::LENGTHS, 1)?;
                let gw = m.glyph(w, first_c)?;
                add(w, this + s::WIDTHS, gw)?;
            } else {
                let c = byte(w, p)?;
                break_width = (break_width as i32).wrapping_sub(m.advance(w, c, 0.0)?) as i16;
                break_width = (break_width as i32).wrapping_add(m.advance(w, b'-', 0.0)?) as i16;
                add(w, this + s::LENGTHS, p.wrapping_sub(start).wrapping_neg() as i32)?;
                add(w, this + s::WIDTHS, break_width as i32)?;
            }
        } else {
            if byte(w, brk)? == b' ' {
                add(w, this + s::LENGTHS, brk.wrapping_sub(start) as i32)?;
                break_width = (break_width as i32).wrapping_sub(m.advance(w, b' ', 0.0)?) as i16;
            } else {
                add(w, this + s::LENGTHS, brk.wrapping_sub(start).wrapping_add(1) as i32)?;
            }
            add(w, this + s::WIDTHS, break_width as i32)?;
            p = brk.wrapping_add(1);
        }
        start = p;
        let c = byte(w, p)?;
        cur = m.glyph(w, c)?;
    }
    Ok(0)
}

/// The line height `(fontheight + spacingB) * 100` in f32, times the scale, as GetIdealPixelHeight's
/// -1 branches round it (`fstp dword`).
fn scaled_line(w: &mut dyn World, this: u32, info: u32) -> Res<f32> {
    let h = wide(w.rf32(info + font::HEIGHT)?);
    let b = wide(w.rf32(info + font::SPACING_B)?);
    let scale = wide(w.rf32(this + s::SCALE)?);
    Ok(((h + b) * HUNDRED * scale) as f32)
}

/// The lists' copies around a measuring wrap, the wrap through the dispatch table, the
/// lists put back (operator=), the copies destroyed after the measure: the line count.
fn measure_lines(w: &mut dyn World, this: u32, width: u32) -> Res<(u32, u32, i16)> {
    let widths = w.scratch(12)?;
    w.tcall(F_INT_LIST_COPY, widths, &[this + s::WIDTHS])?;
    let lengths = w.scratch(12)?;
    w.tcall(F_INT_LIST_COPY, lengths, &[this + s::LENGTHS])?;
    w.vcall(this, crate::addr::gui_string::WRAP, &[width])?;
    let count = w.r16(this + s::LINE_COUNT)? as i16;
    w.tcall(F_INT_LIST_ASSIGN, this + s::LENGTHS, &[lengths])?;
    w.tcall(F_INT_LIST_ASSIGN, this + s::WIDTHS, &[widths])?;
    Ok((widths, lengths, count))
}

/// CAurGUIStringInternal::GetIdealPixelHeight (width, -1 for the bounding
/// rectangle's): the lines' count times the line height. With -1 and lines already wrapped
/// their count; otherwise the text is wrapped to count them and the lines put back as they
/// were. An explicit width rounds the unscaled line height to pixels first.
pub fn ideal_pixel_height(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    rescale(w, this)?;
    let width = a(args, 0);
    if width == u32::MAX {
        if w.r32(this + s::LINE_COUNT)? != 0 {
            let info = font_info(w, this)?;
            let line = scaled_line(w, this, info)?;
            let count = w.ri32(this + s::LINE_COUNT)?;
            return Ok(ftol(count as f64 * wide(line) + HALF) as u32);
        }
        let (widths, lengths, count) = measure_lines(w, this, width)?;
        let info = font_info(w, this)?;
        let line = scaled_line(w, this, info)?;
        let height = ftol(count as i32 as f64 * wide(line) + HALF);
        w.tcall(F_INT_LIST_DTOR, lengths, &[])?;
        w.tcall(F_INT_LIST_DTOR, widths, &[])?;
        return Ok(height as u32);
    }
    let (widths, lengths, count) = measure_lines(w, this, width)?;
    let info = font_info(w, this)?;
    let h = wide(w.rf32(info + font::HEIGHT)?);
    let b = wide(w.rf32(info + font::SPACING_B)?);
    let line = ((h + b) * HUNDRED) as f32;
    let pixels = ftol(wide(line) + HALF);
    let scale = wide(w.rf32(this + s::SCALE)?);
    let pixels = ftol(pixels as f64 * scale + HALF);
    let height = (count as i32).wrapping_mul(pixels);
    w.tcall(F_INT_LIST_DTOR, lengths, &[])?;
    w.tcall(F_INT_LIST_DTOR, widths, &[])?;
    Ok(height as u32)
}

/// CAurGUIStringInternal::GetFontPixelHeight: `fontheight * 100` (f32) times the
/// font scale (f32), rounded.
pub fn font_pixel_height(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let info = font_info(w, this)?;
    let h = (wide(w.rf32(info + font::HEIGHT)?) * HUNDRED) as f32;
    let scale = font_scale(w)?;
    let h = (wide(scale) * wide(h)) as f32;
    Ok(ftol(wide(h) + HALF) as u32)
}

/// GetColor: the colour copied out; returns `out`.
pub fn get_color(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let out = a(args, 0);
    for i in 0..3 {
        let v = w.r32(this + s::COLOR + 4 * i)?;
        w.w32(out + 4 * i, v)?;
    }
    Ok(out)
}

/// SetColor.
pub fn set_color(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let from = a(args, 0);
    for i in 0..3 {
        let v = w.r32(from + 4 * i)?;
        w.w32(this + s::COLOR + 4 * i, v)?;
    }
    Ok(0)
}

/// GetStringSize: strlen of the text.
pub fn get_string_size(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let t = w.r32(this + s::TEXT)?;
    strlen(w, t)
}

/// SetStringSize: longer than the text (16-bit compare), a new buffer of that
/// size with the text copied in (the old one deleted); otherwise the text cut there.
pub fn set_string_size(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let size = a(args, 0) as i16 as i32;
    let t = w.r32(this + s::TEXT)?;
    let len = strlen(w, t)? as i16 as i32;
    if size > len {
        let new = w.ccall(crate::addr::OPERATOR_NEW, &[size.wrapping_add(1) as u32])?;
        let old = w.r32(this + s::TEXT)?;
        strcpy(w, new, old)?;
        let old = w.r32(this + s::TEXT)?;
        let n = strlen(w, old)?;
        w.freed(old, n + 1);
        w.ccall(crate::addr::OPERATOR_DELETE, &[old])?;
        w.w32(this + s::TEXT, new)?;
    } else {
        let t = w.r32(this + s::TEXT)?;
        w.w8(t.wrapping_add(size as u32), 0)?;
    }
    Ok(0)
}

/// SetString: a new buffer when the text is longer than the old one's
/// (the old deleted), then copied in.
pub fn set_string(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let from = a(args, 0);
    let n = strlen(w, from)?;
    let t = w.r32(this + s::TEXT)?;
    let old_len = strlen(w, t)?;
    if n > old_len {
        let old = w.r32(this + s::TEXT)?;
        w.freed(old, old_len + 1);
        w.ccall(crate::addr::OPERATOR_DELETE, &[old])?;
        let size = strlen(w, from)? + 1;
        let new = w.ccall(crate::addr::OPERATOR_NEW, &[size])?;
        w.w32(this + s::TEXT, new)?;
    }
    let t = w.r32(this + s::TEXT)?;
    strcpy(w, t, from)?;
    Ok(0)
}

/// SetAlignment.
pub fn set_alignment(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    w.w8(this + s::ALIGNMENT, a(args, 0) as u8)?;
    Ok(0)
}

/// GetProperty0x46: the alignment byte (AL).
pub fn get_alignment(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    Ok(w.r8(this + s::ALIGNMENT)? as u32)
}

/// SetAlignmentVertical: the horizontal bits kept.
pub fn set_alignment_vertical(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let v = (w.r8(this + s::ALIGNMENT)? as u32 & 7) | (a(args, 0) & 0xff);
    w.w8(this + s::ALIGNMENT, v as u8)?;
    Ok(0)
}

/// GetAlignmentVertical.
pub fn get_alignment_vertical(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    Ok(w.r8(this + s::ALIGNMENT)? as u32 & 0x38)
}

/// SetAlignmentHorizontal: the vertical bits kept.
pub fn set_alignment_horizontal(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let v = (w.r8(this + s::ALIGNMENT)? as u32 & 0x38) | (a(args, 0) & 0xff);
    w.w8(this + s::ALIGNMENT, v as u8)?;
    Ok(0)
}

/// GetAlignmentHorizontal.
pub fn get_alignment_horizontal(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    Ok(w.r8(this + s::ALIGNMENT)? as u32 & 7)
}

/// SetCursorIndex.
pub fn set_cursor_index(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    w.w16(this + s::CURSOR, a(args, 0) as u16)?;
    Ok(0)
}

/// GetCursorIndex: AX.
pub fn get_cursor_index(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    Ok(w.r16(this + s::CURSOR)? as u32)
}

/// DisableCursor: the cursor's index -1.
pub fn disable_cursor(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    w.w16(this + s::CURSOR, 0xffff)?;
    Ok(0)
}

pub fn get_font_texture(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let t = w.r32(this + s::FONT)?;
    if t == 0 {
        return Ok(0);
    }
    w.vcall(t, TEXTURE_NAME, &[])
}

/// GetProperty0x38: the line count.
pub fn get_line_count(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    w.r32(this + s::LINE_COUNT)
}

/// GetPositionBoundingRect.
pub fn get_position(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let x = w.r32(this + s::X)?;
    w.w32(a(args, 0), x)?;
    let y = w.r32(this + s::Y)?;
    w.w32(a(args, 1), y)?;
    Ok(0)
}

/// SetPositionBoundingRect.
pub fn set_position(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    w.w32(this + s::X, a(args, 0))?;
    w.w32(this + s::Y, a(args, 1))?;
    Ok(0)
}

/// GetSizeBoundingRect.
pub fn get_size(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let x = w.r32(this + s::W)?;
    w.w32(a(args, 0), x)?;
    let y = w.r32(this + s::H)?;
    w.w32(a(args, 1), y)?;
    Ok(0)
}

/// SetSizeBoundingRect.
pub fn set_size(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    w.w32(this + s::W, a(args, 0))?;
    w.w32(this + s::H, a(args, 1))?;
    Ok(0)
}

/// The display mode's width and height (i16s of the mode table), as `fidiv`'s ints.
fn mode_size(w: &mut dyn World) -> Res<(i32, i32)> {
    let index = w.r16(MODE_INDEX)? as i16 as i32;
    let at = (index.wrapping_mul(10)) as u32;
    let width = w.r16(MODE_WIDTH.wrapping_add(at))? as i16 as i32;
    let height = w.r16(MODE_HEIGHT.wrapping_add(at))? as i16 as i32;
    Ok((width, height))
}

/// GetPositionBoundingRect: the position over the display
/// mode's size.
pub fn get_position_f(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let x = w.ri32(this + s::X)? as f64;
    let (mw, _) = mode_size(w)?;
    w.wf32(a(args, 0), (x / mw as f64) as f32)?;
    let y = w.ri32(this + s::Y)? as f64;
    let (_, mh) = mode_size(w)?;
    w.wf32(a(args, 1), (y / mh as f64) as f32)?;
    Ok(0)
}

/// SetPositionBoundingRect: times the display mode's size.
pub fn set_position_f(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (mw, _) = mode_size(w)?;
    let x = ftol(mw as f64 * wide(f32::from_bits(a(args, 0))));
    w.wi32(this + s::X, x)?;
    let (_, mh) = mode_size(w)?;
    let y = ftol(mh as f64 * wide(f32::from_bits(a(args, 1))));
    w.wi32(this + s::Y, y)?;
    Ok(0)
}

/// GetSizeBoundingRect.
pub fn get_size_f(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let x = w.ri32(this + s::W)? as f64;
    let (mw, _) = mode_size(w)?;
    w.wf32(a(args, 0), (x / mw as f64) as f32)?;
    let y = w.ri32(this + s::H)? as f64;
    let (_, mh) = mode_size(w)?;
    w.wf32(a(args, 1), (y / mh as f64) as f32)?;
    Ok(0)
}

/// SetSizeBoundingRect.
pub fn set_size_f(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (mw, _) = mode_size(w)?;
    let x = ftol(mw as f64 * wide(f32::from_bits(a(args, 0))));
    w.wi32(this + s::W, x)?;
    let (_, mh) = mode_size(w)?;
    let y = ftol(mh as f64 * wide(f32::from_bits(a(args, 1))));
    w.wi32(this + s::H, y)?;
    Ok(0)
}

// --- CExoArrayList<int> -------------------------------------------------------------------------------

/// (CExoArrayList<int>::Allocate: capacity): a new block (allocator: its size
/// -1 when capacity * 4 overflows), the entries copied, the old block deleted.
pub fn int_list_allocate(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let old = w.r32(this)?;
    let old_size = w.r32(this + 8)?.wrapping_mul(4);
    let cap = a(args, 0);
    w.w32(this + 8, cap)?;
    let cap = w.r32(this + 8)?;
    // mul; seto; neg; or: an overflowing size is -1.
    let size = cap.saturating_mul(4);
    // allocator jumps to allocator.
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
        // allocator jumps to allocator.
        w.ccall(crate::addr::OPERATOR_DELETE, &[old])?;
    }
    Ok(0)
}

/// _anon_5E0537A8::RequestPoolManagerSys::~RequestPoolManagerSys (really
/// CExoArrayList<int>::Add): grown to double (16 at first) when full.
pub fn int_list_add(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    if w.r32(this + 4)? == w.r32(this + 8)? {
        let cap = w.r32(this + 8)?;
        let grown = if cap != 0 { cap << 1 } else { 0x10 };
        w.tcall(F_INT_LIST_ALLOCATE, this, &[grown])?;
    }
    let n = w.r32(this + 4)?;
    let data = w.r32(this)?;
    w.w32(data.wrapping_add(n.wrapping_mul(4)), a(args, 0))?;
    let n = w.r32(this + 4)?;
    w.w32(this + 4, n.wrapping_add(1))?;
    Ok(0)
}

/// (CExoArrayList<int>::CExoArrayList(capacity)): empty, allocated if asked.
pub fn int_list_ctor(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    w.w32(this + 4, 0)?;
    w.w32(this + 8, 0)?;
    w.w32(this, 0)?;
    if a(args, 0) != 0 {
        w.tcall(F_INT_LIST_ALLOCATE, this, &[a(args, 0)])?;
    }
    Ok(this)
}

/// (the copy constructor): empty, then every entry of the other list added.
pub fn int_list_copy(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    w.w32(this + 4, 0)?;
    w.w32(this + 8, 0)?;
    w.w32(this, 0)?;
    copy_entries(w, this, a(args, 0))?;
    Ok(this)
}

/// CExoArrayList::operator=: the count reset, every entry of the other added.
pub fn int_list_assign(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    w.w32(this + 4, 0)?;
    copy_entries(w, this, a(args, 0))?;
    Ok(this)
}

fn copy_entries(w: &mut dyn World, this: u32, from: u32) -> Res<()> {
    let mut i = 0i32;
    while i < w.ri32(from + 4)? {
        let data = w.r32(from)?;
        let v = w.r32(data.wrapping_add(i as u32 * 4))?;
        w.tcall(F_INT_LIST_ADD, this, &[v])?;
        i += 1;
    }
    Ok(())
}

/// vectorCrossProduct: the block deleted.
pub fn int_list_dtor(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let data = w.r32(this)?;
    if data != 0 {
        let size = w.r32(this + 8)?.wrapping_mul(4);
        w.freed(data, size);
        w.ccall(crate::addr::OPERATOR_DELETE, &[data])?;
    }
    Ok(0)
}

// --- CAurTexture's getters ----------------------------------------------------------------------------

pub fn texture_target(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let t = w.r32(this + 0x10)?;
    Ok(if t == 0 { this } else { t })
}

/// CAurTexture::virtual method: the texture's font info, 0
/// when it isn't a basic texture.
pub fn texture_font_info(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let t = w.vcall(this, 0x08, &[])?;
    let basic = w.vcall(t, 0x04, &[])?;
    if basic == 0 {
        return Ok(0);
    }
    w.r32(basic + 0x38)
}

pub fn texture_name(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let t = w.vcall(this, 0x08, &[])?;
    let basic = w.vcall(t, 0x04, &[])?;
    if basic == 0 {
        return Ok(0);
    }
    Ok(basic + 0x7c)
}

// --- Construction and the font (the standalone world's; a twin records SetFontTexture) -----------

pub const F_TEXTURE_HANDLE: u32 = 0x0042_74e0;
/// : the slot's holder registration moved
/// from the old texture to the new one.
pub const F_HANDLE_ASSIGN: u32 = 0x0047_41e0;
/// AurTextureRelease: a handle no one holds deleted.
pub const F_TEXTURE_RELEASE: u32 = 0x0042_76a0;
pub const F_TEXTURE_FLAG: u32 = 0x0042_2a70;
/// CAurGUIDraw's and CAurGUIString's vtables (the constructor's first two).
const DRAW_VTABLE: u32 = 0x0098_c1f4;
const BASE_VTABLE: u32 = 0x0098_c154;

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|x| x == needle)
}

fn c_text(w: &mut dyn World, at: u32) -> Res<Vec<u8>> {
    let n = strlen(w, at)?;
    let mut out = vec![0u8; n as usize];
    w.read(at, &mut out)?;
    Ok(out)
}

/// A handle for the texture `name` (a NUL-terminated name in scratch memory) into `slot`.
fn assign_named(w: &mut dyn World, slot: u32, name: &[u8]) -> Res<()> {
    let at = w.scratch(name.len() as u32 + 1)?;
    w.write(at, name)?;
    let h = w.ccall(F_TEXTURE_HANDLE, &[at, 0])?;
    w.tcall(F_HANDLE_ASSIGN, slot, &[h])?;
    Ok(())
}

pub fn special_fonts(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let font = c_text(w, a(args, 0))?;
    if contains(&font, b"dialogfont16x16b") || contains(&font, b"dialogfont10x10b") {
        assign_named(w, this + 0x1c, b"d2xfont16x16b")?;
        assign_named(w, this + 0x20, b"d3xfont16x16b")?;
        assign_named(w, this + 0x24, b"diafnt16x16b_ps")?;
        assign_named(w, this + 0x28, b"d2xfont16x16b_ps")?;
        assign_named(w, this + 0x2c, b"d3xfont16x16b_ps")?;
        if w.r32(this + 0x24)? != 0 {
            let h = w.r32(this + 0x24)?;
            w.tcall(F_TEXTURE_FLAG, h, &[0])?;
        }
    }
    if contains(&font, b"fnt_d16x16b") {
        assign_named(w, this + 0x1c, b"d2xfnt_d16x16b")?;
        assign_named(w, this + 0x20, b"d3xfnt_d16x16b")?;
    }
    Ok(0)
}

/// CAurGUIStringInternal::CAurGUIStringInternal (text, font name or null, the colour's
/// three floats, scale): the handles cleared, the font's (and its special fonts'), the text
/// copied (one line of its whole length), white-less colour as given, no cursor, alignment 9
/// the rectangle at zero, the font scale and the scale times it.
pub fn construct(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (text, font) = (a(args, 0), a(args, 1));
    w.w32(this, DRAW_VTABLE)?;
    w.w32(this, BASE_VTABLE)?;
    w.w32(this, STRING_VTABLE)?;
    w.w32(this + s::FONT, 0)?;
    w.w32(this + s::FONT_2X, 0)?;
    w.w32(this + s::FONT_3X, 0)?;
    for i in 0..3 {
        // on each alternate's handle.
        w.w32(this + s::ALTERNATES + 4 * i, 0)?;
    }
    for i in 0..3 {
        w.wf32(this + s::COLOR + 4 * i, 0.0)?;
    }
    w.tcall(F_INT_LIST_CTOR, this + s::WIDTHS, &[0])?;
    w.tcall(F_INT_LIST_CTOR, this + s::LENGTHS, &[0])?;
    w.tcall(F_HANDLE_ASSIGN, this + s::FONT_2X, &[0])?;
    w.tcall(F_HANDLE_ASSIGN, this + s::FONT_3X, &[0])?;
    if font == 0 {
        w.tcall(F_HANDLE_ASSIGN, this + s::FONT, &[0])?;
    } else {
        let h = w.ccall(F_TEXTURE_HANDLE, &[font, 0])?;
        w.tcall(F_HANDLE_ASSIGN, this + s::FONT, &[h])?;
        w.tcall(F_SPECIAL_FONTS, this, &[font])?;
    }
    let n = strlen(w, text)?;
    let buffer = w.ccall(crate::addr::OPERATOR_NEW, &[n + 1])?;
    w.w32(this + s::TEXT, buffer)?;
    let t = w.r32(this + s::TEXT)?;
    strcpy(w, t, text)?;
    let n = strlen(w, text)?;
    w.tcall(F_INT_LIST_ADD, this + s::LENGTHS, &[n])?;
    for i in 0..3 {
        w.w32(this + s::COLOR + 4 * i, a(args, 2 + i as usize))?;
    }
    w.w16(this + s::CURSOR, 0xffff)?;
    w.w8(this + s::ALIGNMENT, 9)?;
    for off in [s::X, s::Y, s::W, s::H] {
        w.w32(this + off, 0)?;
    }
    let fs = font_scale(w)?;
    w.wf32(this + s::FONT_SCALE, fs)?;
    let fs = w.rf32(this + s::FONT_SCALE)?;
    let scale = (wide(f32::from_bits(a(args, 5))) * wide(fs)) as f32;
    w.wf32(this + s::SCALE, scale)?;
    Ok(this)
}

/// by address.
pub const F_SPECIAL_FONTS: u32 = 0x0047_9b60;

/// NewCAurGUIString: a 0x60-byte
/// string constructed.
pub fn new_gui_string(w: &mut dyn World, _: u32, args: &[u32]) -> Res<u32> {
    let at = w.ccall(crate::addr::OPERATOR_NEW, &[s::SIZE])?;
    if at == 0 {
        return Ok(0);
    }
    let colour = a(args, 2);
    let c = [w.r32(colour)?, w.r32(colour + 4)?, w.r32(colour + 8)?];
    construct(w, at, &[a(args, 0), a(args, 1), c[0], c[1], c[2], a(args, 3)])
}

/// CAurGUIStringInternal::SetFontTexture: every handle let go
/// (and released), the new font's (and its special fonts'), the widths to be measured again.
pub fn set_font_texture(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    if w.r32(this + s::FONT)? != 0 {
        let h = w.r32(this + s::FONT)?;
        w.tcall(F_HANDLE_ASSIGN, this + s::FONT, &[0])?;
        w.ccall(F_TEXTURE_RELEASE, &[h])?;
    }
    let h1 = w.r32(this + s::FONT_2X)?;
    let h2 = w.r32(this + s::FONT_3X)?;
    w.tcall(F_HANDLE_ASSIGN, this + s::FONT_2X, &[0])?;
    w.tcall(F_HANDLE_ASSIGN, this + s::FONT_3X, &[0])?;
    w.ccall(F_TEXTURE_RELEASE, &[h1])?;
    w.ccall(F_TEXTURE_RELEASE, &[h2])?;
    for i in 0..3 {
        let slot = this + s::ALTERNATES + 4 * i;
        let h = w.r32(slot)?;
        w.tcall(F_HANDLE_ASSIGN, slot, &[0])?;
        w.ccall(F_TEXTURE_RELEASE, &[h])?;
    }
    let font = a(args, 0);
    if font == 0 {
        w.tcall(F_HANDLE_ASSIGN, this + s::FONT, &[0])?;
    } else {
        let h = w.ccall(F_TEXTURE_HANDLE, &[font, 0])?;
        w.tcall(F_HANDLE_ASSIGN, this + s::FONT, &[h])?;
        w.tcall(F_SPECIAL_FONTS, this, &[font])?;
    }
    w.w32(this + s::WIDTH_COUNT, 0)?;
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::s;
    use crate::mem::{Font, FontMetrics, Host, MemWorld};
    use crate::world::{Mem, World};

    struct OneFont;

    impl Host for OneFont {
        fn gui(&mut self, _: &str) -> Option<Vec<u8>> {
            None
        }
        fn tlk(&mut self, _: u32) -> Vec<u8> {
            Vec::new()
        }
        fn texture_size(&mut self, _: &str) -> Option<(u32, u32)> {
            None
        }
        fn font(&mut self, _: &str) -> Option<Font> {
            None
        }
        fn font_metrics(&mut self, _: &str) -> Option<FontMetrics> {
            let width = |c: usize| match c as u8 {
                b' ' => 5.0,
                b'-' => 6.0,
                b'i' => 4.0,
                _ => 10.0,
            };
            Some(FontMetrics {
                numchars: 256,
                fontheight: 0.16,
                baselineheight: 0.12,
                texturewidth: 0.01,
                spacing_r: 0.0,
                spacing_b: 0.02,
                upper_left: (0..256).map(|_| [0.0, 1.0, 0.0]).collect(),
                lower_right: (0..256).map(|c| [width(c), 0.0, 0.0]).collect(),
            })
        }
    }

    fn world(width: i16) -> MemWorld<OneFont> {
        MemWorld::new(OneFont, width, 600).expect("world")
    }

    /// A string by NewCAurGUIString, at (1, 1) and `w` wide.
    fn string(m: &mut MemWorld<OneFont>, text: &str, w: u32) -> u32 {
        let t = m.scratch(text.len() as u32 + 1).expect("scratch");
        m.write(t, text.as_bytes()).expect("text");
        let f = m.scratch(16).expect("scratch");
        m.write(f, b"testfont").expect("font");
        let c = m.scratch(12).expect("scratch");
        let s = m.ccall(crate::addr::NEW_GUI_STRING, &[t, f, c, 1f32.to_bits()]).expect("string");
        m.vcall(s, 0x64, &[1, 1]).expect("position");
        m.vcall(s, 0x74, &[w, 40]).expect("size");
        s
    }

    fn list(m: &mut MemWorld<OneFont>, at: u32) -> Vec<i32> {
        let (data, n) = (m.r32(at).expect("data"), m.ri32(at + 4).expect("count"));
        (0..n).map(|i| m.ri32(data + 4 * i as u32).expect("entry")).collect()
    }

    fn wrapped(m: &mut MemWorld<OneFont>, text: &str, w: u32) -> (Vec<i32>, Vec<i32>, u32) {
        let at = string(m, text, w);
        m.vcall(at, 0x4c, &[u32::MAX]).expect("wrap");
        (list(m, at + s::WIDTHS), list(m, at + s::LENGTHS), at)
    }

    #[test]
    fn a_line_breaks_after_the_last_space_that_fits() {
        let mut m = world(800);
        // 'H' 9, "ello" 49, the space 54; 'w' takes it to 64: the line ends at the space, whose
        // width (taken back: 4) it leaves out (50); "world" is 9 + 4 x 10.
        let (widths, lengths, _) = wrapped(&mut m, "Hello world", 60);
        assert_eq!((widths, lengths), (vec![50, 49], vec![5, 5]));
    }

    #[test]
    fn a_hyphen_between_letters_breaks_and_stays() {
        let mut m = world(800);
        // "ab-" 9 + 10 + 6 = 25 breaks after the hyphen, which stays; "cd " 24 less the space's
        // 4; "ef" 19.
        let (widths, lengths, _) = wrapped(&mut m, "ab-cd ef", 35);
        assert_eq!((widths, lengths), (vec![25, 20, 19], vec![3, 2, 2]));
    }

    #[test]
    fn a_word_too_long_is_cut_a_character_early_with_a_hyphen() {
        let mut m = world(800);
        // "abcd" reaches 39: 'd' and 'c' taken back (9 each), the hyphen added (5): 26, two
        // characters, the next line from 'c'.
        let (widths, lengths, at) = wrapped(&mut m, "abcdefgh", 35);
        assert_eq!((widths, lengths), (vec![26, 26, 26, 19], vec![-2, -2, -2, 2]));
        // Draw walks the lengths: a negative one gets its hyphen.
        let lines = m.string(at).expect("string").lines;
        assert_eq!(lines, vec![b"ab-".to_vec(), b"cd-".to_vec(), b"ef-".to_vec(), b"gh".to_vec()]);
    }

    #[test]
    fn an_extra_newline_is_an_empty_line() {
        let mut m = world(800);
        // The empty line's width is 0; the next line keeps the newline's glyph width (9) as its
        // start, not the 'b's.
        let (widths, lengths, _) = wrapped(&mut m, "a\n\nb", 100);
        assert_eq!((widths, lengths), (vec![9, 0, 9], vec![1, 0, 1]));
    }

    #[test]
    fn the_ideal_height_counts_lines_and_puts_them_back() {
        let mut m = world(800);
        let at = string(&mut m, "abcdefgh", 35);
        // The constructor's one line of the whole text.
        assert_eq!(list(&mut m, at + s::LENGTHS), vec![8]);
        // An explicit width: 4 lines of ftol(ftol(18.0 + 0.5) * 1.0 + 0.5) = 18; the lists back.
        assert_eq!(m.vcall(at, 0x50, &[35]).expect("height"), 72);
        assert_eq!(list(&mut m, at + s::LENGTHS), vec![8]);
        // -1 with lines already there: their count times the line height.
        assert_eq!(m.vcall(at, 0x50, &[u32::MAX]).expect("height"), 18);
        m.vcall(at, 0x4c, &[u32::MAX]).expect("wrap");
        assert_eq!(m.vcall(at, 0x50, &[u32::MAX]).expect("height"), 72);
    }

    #[test]
    fn the_font_scale_grows_past_2045_pixels() {
        let mut m = world(800);
        let at = string(&mut m, "x", 100);
        // f32(0.16 * 100) = 16.0, times the scale 1.0, + 0.5.
        assert_eq!(m.vcall(at, 0x48, &[]).expect("pixels"), 16);
        let mut wide = MemWorld::new(OneFont, 2560, 1440).expect("world");
        let at = string(&mut wide, "x", 100);
        // 2560x1440 -> eff_width 2560 -> 1.5x, 24 pixels.
        assert_eq!(wide.vcall(at, 0x48, &[]).expect("pixels"), 24);
        assert_eq!(wide.rf32(at + s::SCALE).expect("scale"), 1.5);
        assert_eq!(wide.rf32(super::FONT_SCALE_GLOBAL).expect("global"), 1.5);
        // Ultrawide 3440x1440 caps to 16:9 height-equivalent (2560 -> 1.5x), 3840x1080 -> 1.0x, 4K 3840x2160 -> 2.0x.
        let mut uw = MemWorld::new(OneFont, 3440, 1440).expect("uw");
        assert_eq!(super::font_scale(&mut uw).unwrap(), 1.5);
        let mut suw = MemWorld::new(OneFont, 3840, 1080).expect("suw");
        assert_eq!(super::font_scale(&mut suw).unwrap(), 1.0);
        let mut uhd = MemWorld::new(OneFont, 3840, 2160).expect("uhd");
        assert_eq!(super::font_scale(&mut uhd).unwrap(), 2.0);
    }

    #[test]
    fn one_or_two_characters_narrower_than_the_os_stay_visible() {
        let mut m = world(800);
        let (widths, lengths, _) = wrapped(&mut m, "ab", 15);
        assert_eq!((widths, lengths), (vec![19], vec![2]));
        let (widths, lengths, _) = wrapped(&mut m, "ab", 20);
        assert_eq!((widths, lengths), (vec![19], vec![2]));
    }

    #[test]
    fn wrap_strings_leading_hyphen_long_logs_and_rescale_zero_guard() {
        let mut m = world(800);
        // Leading '-' (e.g. Pazaak "-1".."-6") must not fault on p - 1 read even at page offset 0.
        let (widths, lengths, at) = wrapped(&mut m, "-6", 40);
        assert_eq!(lengths, vec![2]);
        assert!(!widths.is_empty());
        // rescale with old == 0.0 must not produce NaN.
        m.wf32(at + s::FONT_SCALE, 0.0).unwrap();
        super::rescale(&mut m, at).unwrap();
        assert!(m.rf32(at + s::SCALE).unwrap().is_finite());
        // Long >100-line text does not truncate at 100 lines.
        let many = (0..150).map(|i| format!("L{i}")).collect::<Vec<_>>().join("\n");
        let (_, lengths, _) = wrapped(&mut m, &many, 100);
        assert_eq!(lengths.len(), 150);
    }
}
