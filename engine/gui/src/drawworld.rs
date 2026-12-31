//! The standalone engine's renderer objects: a world in which the game's GUI draw code (the standalone flow
//! in `funcs/aurdraw.rs`) runs over the game's own layouts and globals, and whose OpenGL is a
//! recorder. redemption draws each GUI frame through it (render/src/gui.rs): every item of the
//! frame's draw list (`mem::Draw`, what the GUI framework asked of the renderer's text and image
//! objects and its viewports) becomes the call the GUI made on such an object here, and what the
//! standalone Draw calls of OpenGL is the frame's [`Gl`] stream, which redemption GL interpreter turns
//! into quads.

use std::collections::HashMap;

use crate::funcs::{self, aurdraw, aurstring, fontinfo};
use crate::gl::{self, Gl};
use crate::mem::{Draw, FontMetrics, GuiString, Host};
use crate::world::{Conv, GffList, Mem, Res, Stop, World};

const PAGE: u32 = 0x1000;
const HEAP: u32 = 0x2000_0000;
const HEAP_END: u32 = 0x5000_0000;
const SCRATCH: u32 = 0x6000_0000;
const SCRATCH_END: u32 = 0x7000_0000;
const IMAGE: u32 = 0x0040_0000;
const IMAGE_END: u32 = 0x00c0_0000;
/// The synthetic addresses opengl32's slots and the extension globals hold here.
const GL_FUNCS: u32 = 0x0e20_0000;
const EXT_BIND: u32 = GL_FUNCS + 0x1000;
const EXT_DISABLE: u32 = GL_FUNCS + 0x1004;

/// CAurTexture's and CAurTextureBasic's vtables.
const HANDLE_VTABLE: u32 = 0x0098_7fcc;
const BASIC_VTABLE: u32 = 0x0098_8094;
const TEX_TARGET: u32 = 0x0042_1f00;
const RETURN_THIS: u32 = 0x0045_8940;
const TEX_WIDTH: u32 = 0x0042_2740;
const TEX_HEIGHT: u32 = 0x0042_2780;
const TEX_NUM_X: u32 = 0x0042_2950;
const TEX_NUM_Y: u32 = 0x0042_29a0;
const TEX_BIND: u32 = 0x0042_2ed0;
/// CAurTextureBasic's fields: the font info, the GL id, the size, numx and numy, the name.
const BASIC_FONT_INFO: u32 = 0x38;
const BASIC_TID: u32 = 0x58;
const BASIC_WIDTH: u32 = 0x68;
const BASIC_HEIGHT: u32 = 0x6c;
const BASIC_NUM_X: u32 = 0xc6;
const BASIC_NUM_Y: u32 = 0xc8;
const BASIC_NAME: u32 = 0x7c;
const BASIC_SIZE: u32 = 0x100;

const BLEND_FACTORS: [u32; 8] = [0x302, 0x303, 1, 0, 0x300, 0x306, 0x305, 0x304];
const ALPHA_REFERENCE: f32 = 0.35;

#[derive(Clone, Copy, Debug, Default)]
pub struct Pads {
    pub playstation: bool,
    pub in_use: bool,
}

/// A world with no resources (the TXI parse needs none).
struct NoHost;

impl Host for NoHost {
    fn gui(&mut self, _: &str) -> Option<Vec<u8>> {
        None
    }
    fn tlk(&mut self, _: u32) -> Vec<u8> {
        Vec::new()
    }
    fn texture_size(&mut self, _: &str) -> Option<(u32, u32)> {
        None
    }
    fn font(&mut self, _: &str) -> Option<crate::mem::Font> {
        None
    }
}

pub struct DrawWorld<'h> {
    host: &'h mut dyn Host,
    pages: HashMap<u32, Box<[u8; PAGE as usize]>>,
    heap_next: u32,
    scratch_next: u32,
    /// The recorded stream since the last `take`.
    pub gl: Vec<Gl>,
    pub pads: Pads,
    /// The CAurTextureBasic of each texture name, and the handle made for it.
    basics: HashMap<Vec<u8>, u32>,
    handles: HashMap<Vec<u8>, u32>,
    /// The image objects by texture name (one each, as the GUI's controls keep theirs).
    images: HashMap<Vec<u8>, u32>,
    /// Whether each open viewport opened (a refused one's close is the caller's to skip).
    opened: Vec<bool>,
    /// The lines AurResGetNextLine hands out (the TXI parse), its buffer and the raw reads'.
    lines: Vec<Vec<u8>>,
    line_at: usize,
    line_buffer: u32,
    /// The pool's block (GLRender::RequestPool's) and the client arrays: which are on, and the
    /// vertex, colour and texture coordinate arrays' (address, stride).
    pool: u32,
    client: std::collections::BTreeSet<u32>,
    arrays: [(u32, u32); 3],
    next_tid: u32,
}

fn bump(next: &mut u32, end: u32, size: u32) -> Res<u32> {
    let at = *next;
    let size = size.max(1).div_ceil(16) * 16;
    if at.checked_add(size).is_none_or(|e| e > end) {
        return Err(Stop::Declined("out of memory"));
    }
    *next = at + size;
    Ok(at)
}

impl<'h> DrawWorld<'h> {
    /// The world for a window `width` x `height`: the GL slots, the window's size, the viewport
    /// stack as AurGUIStartLayer leaves it (level 0 the window, alpha 1), the image dispatch table.
    pub fn new(host: &'h mut dyn Host, width: i32, height: i32) -> Res<DrawWorld<'h>> {
        let mut w = DrawWorld {
            host,
            pages: HashMap::new(),
            heap_next: HEAP,
            scratch_next: SCRATCH,
            gl: Vec::new(),
            pads: Pads::default(),
            basics: HashMap::new(),
            handles: HashMap::new(),
            images: HashMap::new(),
            opened: Vec::new(),
            lines: Vec::new(),
            line_at: 0,
            line_buffer: 0,
            pool: 0,
            client: Default::default(),
            arrays: [(0, 0); 3],
            next_tid: 1,
        };
        for &(s, _) in gl::SLOTS {
            w.w32(s, GL_FUNCS + (s - 0x0098_6000))?;
        }
        w.w32(gl::EXT_BIND_BUFFER, EXT_BIND)?;
        w.w32(gl::EXT_DISABLE_VERTEX_ATTRIB, EXT_DISABLE)?;
        w.wi32(crate::addr::SCREEN_WIDTH, width)?;
        w.wi32(crate::addr::SCREEN_HEIGHT, height)?;
        w.wi32(pool::STRIDE, 0x18)?;
        w.start_layer(width, height)?;
        // The image's dispatch table, as the image holds it: the game's addresses.
        let image_slots = [0x0047_cf00u32, 0x0047_d040, 0x0047_ce50, 0x0047_ce80, 0x0047_cec0, 0x0047_d2f0, 0x0047_d210, 0x0047_cfa0, 0x0047_e390, 0x0047_e2b0];
        for (i, f) in image_slots.iter().enumerate() {
            w.w32(aurdraw::IMAGE_VTABLE + 4 * i as u32, *f)?;
        }
        // The string's dispatch table slots its Draw calls (Draw(1.0) goes through ).
        w.w32(aurstring::STRING_VTABLE + crate::addr::gui_string::DRAW, 0x0047_b500)?;
        // The texture vtables' slots the draws use.
        for (slot, f) in [(0x08, TEX_TARGET), (0x38, 0x0042_2600), (0x40, 0x0042_2680), (0x48, TEX_WIDTH), (0x4c, TEX_HEIGHT), (0x5c, TEX_NUM_X), (0x60, TEX_NUM_Y), (0xb8, TEX_BIND)] {
            w.w32(HANDLE_VTABLE + slot, f)?;
        }
        w.w32(BASIC_VTABLE + 4, RETURN_THIS)?;
        w.w32(BASIC_VTABLE + 8, TEX_TARGET)?;
        // The font scale keeps (1.0 up to a 2045-pixel window).
        aurstring::font_scale(&mut w)?;
        Ok(w)
    }

    /// AurGUIStartLayer's stack: level 0 the window (the GL viewport it reads), alpha 1.
    pub fn start_layer(&mut self, width: i32, height: i32) -> Res<()> {
        let e = aurdraw::vp::ENTRIES;
        self.w16(e, 0)?;
        self.w16(e + 2, 0)?;
        self.w16(e + 4, width as u16)?;
        self.w16(e + 6, height as u16)?;
        self.w16(e + 8, 0)?;
        self.wf32(aurdraw::vp::ALPHAS, 1.0)?;
        self.w16(aurdraw::vp::DEPTH, 0)?;
        self.opened.clear();
        Ok(())
    }

    /// The stream recorded since the last call.
    pub fn take(&mut self) -> Vec<Gl> {
        std::mem::take(&mut self.gl)
    }

    fn reset_scratch(&mut self) {
        self.pages.retain(|&p, _| !(SCRATCH..SCRATCH_END).contains(&p));
        self.scratch_next = SCRATCH;
    }

    /// One item of the GUI's draw list, as the call the GUI made on the renderer.
    pub fn draw(&mut self, d: &Draw) -> Res<()> {
        let r = self.draw_item(d);
        self.reset_scratch();
        r
    }

    fn draw_item(&mut self, d: &Draw) -> Res<()> {
        match d {
            Draw::Viewport { x, y, w, h, color, alpha } => {
                let c = self.vector(*color)?;
                let ok = aurdraw::open_viewport(self, 0, &[*x as u32, *y as u32, *w as u32, *h as u32, c, 0, alpha.to_bits()])?;
                self.opened.push(ok != 0);
            }
            Draw::CloseViewport => {
                if self.opened.pop() == Some(true) {
                    aurdraw::close_viewport(self, 0, &[])?;
                }
            }
            Draw::Image { name, x, y, w, h, flip, angle, color, alpha } => {
                let img = self.image(name)?;
                let c = self.vector(*color)?;
                aurdraw::image_draw_int(self, img, &[*x as u32, *y as u32, *w as u32, *h as u32, *flip, angle.to_bits(), c, alpha.to_bits()])?;
            }
            Draw::Buffered { name, x, y, w, h, flip, angle, color, alpha } => {
                let img = self.image(name)?;
                let c = self.vector(*color)?;
                aurdraw::image_draw_buffered_int(self, img, &[*x as u32, *y as u32, *w as u32, *h as u32, *flip, angle.to_bits(), c, alpha.to_bits()])?;
            }
            Draw::Flush { alpha } => {
                aurdraw::flush_quads(self, 0, &[alpha.to_bits()])?;
            }
            Draw::Text { string, alpha } => {
                let s = self.string(string)?;
                aurdraw::string_draw(self, s, &[alpha.to_bits()])?;
            }
        }
        Ok(())
    }

    fn vector(&mut self, c: [f32; 3]) -> Res<u32> {
        let at = self.scratch(12)?;
        for (i, v) in c.iter().enumerate() {
            self.wf32(at + 4 * i as u32, *v)?;
        }
        Ok(at)
    }

    /// The texture `name`'s CAurTextureBasic: a font's info from the host's TXI, an image's size.
    fn basic(&mut self, name: &[u8]) -> Res<u32> {
        let key = name.to_ascii_lowercase();
        if let Some(&b) = self.basics.get(&key) {
            return Ok(b);
        }
        let text = String::from_utf8_lossy(&key).to_string();
        let basic = self.alloc(BASIC_SIZE)?;
        self.w32(basic, BASIC_VTABLE)?;
        if let Some(m) = self.host.font_metrics(&text) {
            let info = self.font_info(&m)?;
            self.w32(basic + BASIC_FONT_INFO, info)?;
        }
        let (tw, th) = self.host.texture_size(&text).unwrap_or((0, 0));
        self.w32(basic + BASIC_WIDTH, tw)?;
        self.w32(basic + BASIC_HEIGHT, th)?;
        let (nx, ny) = self.host.texture_frames(&text);
        self.w16(basic + BASIC_NUM_X, nx as u16)?;
        self.w16(basic + BASIC_NUM_Y, ny as u16)?;
        self.w32(basic + BASIC_TID, self.next_tid)?;
        self.next_tid += 1;
        let n = key.len().min(31);
        self.write(basic + BASIC_NAME, &key[..n])?;
        self.basics.insert(key, basic);
        Ok(basic)
    }

    /// A CAurFontInfo laid out as ParseField fills it.
    fn font_info(&mut self, m: &FontMetrics) -> Res<u32> {
        let info = self.alloc(0x30)?;
        self.w32(info, m.numchars)?;
        for (off, v) in [(4u32, m.fontheight), (8, m.baselineheight), (0xc, m.texturewidth), (0x10, m.spacing_r), (0x14, m.spacing_b)] {
            self.wf32(info + off, v)?;
        }
        for (off, cells) in [(0x18u32, &m.upper_left), (0x24, &m.lower_right)] {
            // 256 entries at least: the code indexes them by any byte.
            let n = cells.len().max(256) as u32;
            let data = self.alloc(12 * n)?;
            for (i, c) in cells.iter().enumerate() {
                for k in 0..3 {
                    self.wf32(data + 12 * i as u32 + 4 * k, c[k as usize])?;
                }
            }
            self.w32(info + off, data)?;
            self.w32(info + off + 4, cells.len() as u32)?;
            self.w32(info + off + 8, n)?;
        }
        Ok(info)
    }

    /// A CAurTexture handle over the name's texture (0 for no name).
    fn handle(&mut self, name: &[u8]) -> Res<u32> {
        if name.is_empty() {
            return Ok(0);
        }
        let key = name.to_ascii_lowercase();
        if let Some(&h) = self.handles.get(&key) {
            return Ok(h);
        }
        let basic = self.basic(&key)?;
        let h = self.alloc(0x18)?;
        self.w32(h, HANDLE_VTABLE)?;
        self.w32(h + 0x10, basic)?;
        self.handles.insert(key, h);
        Ok(h)
    }

    /// The image object for a texture: CAurGUIImageInternal with its Material (the texture, the
    /// factor lists SRC_ALPHA and ONE_MINUS_SRC_ALPHA as leaves them).
    fn image(&mut self, name: &[u8]) -> Res<u32> {
        let key = name.to_ascii_lowercase();
        if let Some(&i) = self.images.get(&key) {
            return Ok(i);
        }
        let img = self.alloc(aurdraw::image::SIZE)?;
        self.w32(img, aurdraw::IMAGE_VTABLE)?;
        let m = self.alloc(0x4c)?;
        let h = self.handle(&key)?;
        self.w32(m, h)?;
        for (off, v) in [(0x28u32, 0u32), (0x34, 1)] {
            let data = self.alloc(8)?;
            self.w32(data, v)?;
            self.w32(m + off, data)?;
            self.w32(m + off + 4, 1)?;
            self.w32(m + off + 8, 2)?;
        }
        self.wf32(m + 0x48, 1.0)?;
        self.w32(m + 0x44, 1)?;
        self.w32(img + aurdraw::image::MATERIAL, m)?;
        self.images.insert(key, img);
        Ok(img)
    }

    /// A CAurGUIStringInternal holding the draw's string as the game's object held it.
    fn string(&mut self, g: &GuiString) -> Res<u32> {
        use aurstring::s;
        let at = self.scratch(s::SIZE)?;
        self.w32(at, aurstring::STRING_VTABLE)?;
        self.wi32(at + s::X, g.position.0)?;
        self.wi32(at + s::Y, g.position.1)?;
        self.wi32(at + s::W, g.size.0)?;
        self.wi32(at + s::H, g.size.1)?;
        let sanitized = sanitize_kotor_font_bytes(&g.text);
        let text = self.scratch(sanitized.len() as u32 + 1)?;
        self.write(text, &sanitized)?;
        self.w32(at + s::TEXT, text)?;
        for (i, name) in g.fonts.iter().enumerate() {
            let h = self.handle(name)?;
            self.w32(at + s::FONT + 4 * i as u32, h)?;
        }
        if g.fonts[0].is_empty() {
            let h = self.handle(&g.font)?;
            self.w32(at + s::FONT, h)?;
        }
        for (i, v) in g.color.iter().enumerate() {
            self.wf32(at + s::COLOR + 4 * i as u32, *v)?;
        }
        for (off, list) in [(s::WIDTHS, &g.widths), (s::LENGTHS, &g.lengths)] {
            let n = list.len() as u32;
            let data = self.scratch(4 * n.max(16))?;
            for (i, v) in list.iter().enumerate() {
                self.wi32(data + 4 * i as u32, *v)?;
            }
            self.w32(at + off, data)?;
            self.w32(at + off + 4, n)?;
            self.w32(at + off + 8, n.max(16))?;
        }
        self.wf32(at + s::SCALE, g.scale)?;
        self.w16(at + s::CURSOR, g.cursor as u16)?;
        self.w8(at + s::ALIGNMENT, g.alignment as u8)?;
        self.wf32(at + s::FONT_SCALE, g.font_scale)?;
        Ok(at)
    }

    fn page(&mut self, at: u32, create: bool) -> Res<&mut [u8; PAGE as usize]> {
        let p = at & !(PAGE - 1);
        let mapped = create || (IMAGE..IMAGE_END).contains(&p);
        match self.pages.entry(p) {
            std::collections::hash_map::Entry::Occupied(e) => Ok(e.into_mut()),
            std::collections::hash_map::Entry::Vacant(e) if mapped => Ok(e.insert(Box::new([0u8; PAGE as usize]))),
            std::collections::hash_map::Entry::Vacant(_) => Err(Stop::Fault(at)),
        }
    }

    fn map(&mut self, at: u32, size: u32) -> Res<()> {
        let mut p = at & !(PAGE - 1);
        while p < at + size.max(1) {
            self.page(p, true)?;
            p += PAGE;
        }
        Ok(())
    }

    fn c_text(&mut self, at: u32) -> Res<Vec<u8>> {
        let mut out = Vec::new();
        if at == 0 {
            return Ok(out);
        }
        loop {
            let b = self.r8(at + out.len() as u32)?;
            if b == 0 || out.len() > 0x10000 {
                return Ok(out);
            }
            out.push(b);
        }
    }

    fn basic_of(&mut self, handle: u32) -> Res<u32> {
        if handle == 0 {
            return Ok(0);
        }
        self.r32(handle + 0x10)
    }

    fn name_of(&mut self, handle: u32) -> Res<Vec<u8>> {
        let b = self.basic_of(handle)?;
        if b == 0 {
            return Ok(Vec::new());
        }
        self.c_text(b + BASIC_NAME)
    }

    /// The models of the calls the lifts make outside themselves.
    fn model(&mut self, f: u32, this: u32, args: &[u32]) -> Res<u32> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        match f {
            crate::addr::OPERATOR_NEW => self.alloc(a(0)),
            crate::addr::OPERATOR_DELETE => Ok(0),
            RETURN_THIS => Ok(this),
            TEX_WIDTH | TEX_HEIGHT => {
                let b = self.basic_of(this)?;
                if b == 0 {
                    return Ok(0);
                }
                self.r32(b + if f == TEX_WIDTH { BASIC_WIDTH } else { BASIC_HEIGHT })
            }
            TEX_NUM_X | TEX_NUM_Y => {
                let b = self.basic_of(this)?;
                if b == 0 {
                    return Ok(0);
                }
                Ok(self.ri16(b + if f == TEX_NUM_X { BASIC_NUM_X } else { BASIC_NUM_Y })? as i32 as u32)
            }
            TEX_BIND => {
                let name = self.name_of(this)?;
                self.gl.push(Gl::BindTexture(name));
                Ok(0)
            }
            gl::AUR_TEXTURE_MAKE_CURRENT => {
                self.gl.push(Gl::MakeCurrent);
                Ok(0)
            }
            gl::MATERIAL_BIND_TEXTURE0 => {
                let h = self.r32(this)?;
                let name = self.name_of(h)?;
                self.gl.push(Gl::BindTexture0(name));
                Ok(0)
            }
            aurdraw::F_BLEND => {
                // (render's material_helpers::gui_image_blend): glBlendFunc from the
                // lists' first entries, glAlphaFunc(GREATER, 0.35) for (ONE, ZERO), else 0.
                let src = self.r32(this + 0x28)?;
                let src = self.r32(src)?;
                let dst = self.r32(this + 0x34)?;
                let dst = self.r32(dst)?;
                let factor = |i: u32| BLEND_FACTORS.get(i as usize).copied().unwrap_or(0);
                self.gl.push(Gl::BlendFunc(factor(src), factor(dst)));
                let reference = if src == 2 && dst == 3 { ALPHA_REFERENCE } else { 0.0 };
                self.gl.push(Gl::AlphaFunc(0x204, reference.to_bits()));
                Ok(0)
            }
            aurdraw::F_TEXTURE_ID => {
                let h = self.r32(this)?;
                let b = self.basic_of(h)?;
                if b == 0 {
                    return Ok(0);
                }
                self.r32(b + BASIC_TID)
            }
            aurdraw::F_PS_PAD => Ok(self.pads.playstation as u32),
            aurdraw::F_PAD_IN_USE => Ok(self.pads.in_use as u32),
            aurdraw::F_CLEAR => {
                let m = a(0);
                let mask = (if m & 2 != 0 { 0x500 } else { 0 }) | (if m & 1 != 0 { 0x4000 } else { 0 }) | (if m & 4 != 0 { 0x400 } else { 0 });
                self.gl.push(Gl::Clear(mask));
                Ok(0)
            }
            gl::VBO_AVAILABLE => Ok(1),
            gl::REQUEST_POOL => {
                self.gl.push(Gl::RequestPool([a(0), a(1), a(2), a(3)]));
                let pool = self.alloc(a(1))?;
                self.pool = pool;
                self.w32(a(4), pool)?;
                Ok(1)
            }
            gl::LOCK_POOL => {
                self.gl.push(Gl::LockPool([a(1), a(2), a(3)]));
                Ok(a(0).wrapping_add(a(1)))
            }
            gl::UNLOCK_POOL => {
                self.gl.push(Gl::UnlockPool);
                Ok(1)
            }
            gl::SET_VERTEX_BUFFER => {
                self.gl.push(Gl::SetVertexBuffer([a(0), a(1)]));
                self.arrays[0] = (a(2).wrapping_add(a(1)), a(0));
                Ok(0)
            }
            gl::SET_COLOR_BUFFER => {
                self.gl.push(Gl::SetColorBuffer([a(0), a(1)]));
                self.arrays[1] = (a(2).wrapping_add(a(1)), a(0));
                Ok(0)
            }
            gl::SET_TEX_COORD_BUFFER => {
                self.gl.push(Gl::SetTexCoordBuffer([a(0), a(1)]));
                self.arrays[2] = (a(2).wrapping_add(a(1)), a(0));
                Ok(0)
            }
            EXT_BIND => {
                self.gl.push(Gl::BindBuffer(a(0), a(1)));
                Ok(0)
            }
            EXT_DISABLE => {
                self.gl.push(Gl::DisableVertexAttribArray(a(0)));
                Ok(0)
            }
            _ if (GL_FUNCS..GL_FUNCS + 0x1000).contains(&f) => {
                let s = f - GL_FUNCS + 0x0098_6000;
                match s {
                    // GL_MAX_VERTEX_ATTRIBS_ARB: the reference card's 16.
                    gl::slot::GET_INTEGERV => self.w32(a(1), 16)?,
                    gl::slot::ENABLE_CLIENT_STATE => {
                        self.client.insert(a(0));
                    }
                    gl::slot::DISABLE_CLIENT_STATE => {
                        self.client.remove(&a(0));
                    }
                    gl::slot::VERTEX_POINTER => self.arrays[0] = (a(3), a(2)),
                    gl::slot::COLOR_POINTER => self.arrays[1] = (a(3), a(2)),
                    gl::slot::TEX_COORD_POINTER => self.arrays[2] = (a(3), a(2)),
                    gl::slot::DRAW_ARRAYS => {
                        // What the driver draws from the arrays, as the immediate calls it
                        // amounts to (the renderer's GL interpreter reads those).
                        self.expand_arrays(a(0), a(1) as i32, a(2) as i32)?;
                        return Ok(0);
                    }
                    _ => {}
                }
                let mut peek = |at: u32| -> u32 { self.r32(at).unwrap_or(0) };
                let g = gl::decode(s, args, &mut peek).ok_or(Stop::Unmodelled(f))?;
                self.gl.push(g);
                Ok(0)
            }
            // The TXI parse's helpers (fontinfo.rs).
            fontinfo::F_FIRSTWORD => {
                let mut word = Vec::new();
                let mut p = a(0);
                while p != 0 {
                    let c = self.r8(p)?;
                    if matches!(c, 0 | b' ' | b'\t' | b'\n' | b'\r') {
                        break;
                    }
                    word.push(c);
                    p += 1;
                }
                word.push(0);
                // The static buffer at.
                self.write(0x00a3_2e18, &word)?;
                Ok(0x00a3_2e18)
            }
            fontinfo::F_STRICMP => {
                let (x, y) = (self.c_text(a(0))?, self.c_text(a(1))?);
                let (x, y) = (x.to_ascii_lowercase(), y.to_ascii_lowercase());
                Ok(match x.cmp(&y) {
                    std::cmp::Ordering::Less => u32::MAX,
                    std::cmp::Ordering::Equal => 0,
                    std::cmp::Ordering::Greater => 1,
                })
            }
            fontinfo::F_STRLEN => Ok(self.c_text(a(0))?.len() as u32),
            fontinfo::F_STRNCMP => {
                let n = a(2) as usize;
                let (mut x, mut y) = (self.c_text(a(0))?, self.c_text(a(1))?);
                x.truncate(n);
                y.truncate(n);
                Ok(if x == y { 0 } else { 1 })
            }
            fontinfo::F_MEMCPY => {
                let mut b = vec![0u8; a(2) as usize];
                self.read(a(1), &mut b)?;
                self.write(a(0), &b)?;
                Ok(a(0))
            }
            fontinfo::F_SKIP_BLANKS => {
                let mut p = a(0);
                if p == 0 {
                    return Ok(0);
                }
                while matches!(self.r8(p)?, b' ' | b'\t') {
                    p += 1;
                }
                Ok(p)
            }
            fontinfo::F_PARSE_INT => {
                let text = self.c_text(a(0))?;
                let mut out = Vec::new();
                if fontinfo::scan::scan(&text, b"%d", &mut out) == 1 {
                    self.w32(a(1), out[0])?;
                } else if let Some((word, _)) = fontinfo::scan::word(&text, 0) {
                    if word.eq_ignore_ascii_case(b"TRUE") {
                        self.w32(a(1), 1)?;
                    } else if word.eq_ignore_ascii_case(b"FALSE") {
                        self.w32(a(1), 0)?;
                    }
                }
                Ok(0)
            }
            fontinfo::F_PARSE_FLOAT | fontinfo::F_PARSE_VECTOR => {
                let text = self.c_text(a(0))?;
                let mut out = Vec::new();
                fontinfo::scan::scan(&text, if f == fontinfo::F_PARSE_FLOAT { b"%f" } else { b"%f %f %f" }, &mut out);
                for (i, v) in out.iter().enumerate() {
                    self.w32(a(1) + 4 * i as u32, *v)?;
                }
                Ok(0)
            }
            fontinfo::F_SSCANF => {
                let text = self.c_text(a(0))?;
                let format = self.c_text(a(1))?;
                let mut out = Vec::new();
                let n = fontinfo::scan::scan(&text, &format, &mut out);
                for (i, v) in out.iter().enumerate() {
                    if format == b"%d %c" && i == 1 {
                        self.w8(a(2 + i), *v as u8)?;
                    } else {
                        self.w32(a(2 + i), *v)?;
                    }
                }
                Ok(n as u32)
            }
            fontinfo::F_NEXT_LINE => {
                let Some(line) = self.lines.get(self.line_at).cloned() else { return Ok(0) };
                self.line_at += 1;
                if self.line_buffer == 0 {
                    self.line_buffer = self.alloc(0x1000)?;
                }
                let n = line.len().min(0xfff);
                let at = self.line_buffer;
                self.write(at, &line[..n])?;
                self.w8(at + n as u32, 0)?;
                Ok(at)
            }
            fontinfo::F_READ_RAW => Err(Stop::Declined("a TXI list read raw")),
            fontinfo::F_VECTORS_ALLOCATE => {
                let n = a(0);
                if n == 0 {
                    self.w32(this, 0)?;
                    self.w32(this + 8, 0)?;
                } else {
                    self.vectors_grow(this, n)?;
                }
                self.w32(this + 4, n)?;
                Ok(0)
            }
            fontinfo::F_VECTORS_ADD => {
                let (count, cap) = (self.r32(this + 4)?, self.r32(this + 8)?);
                if count == cap {
                    self.vectors_grow(this, if cap == 0 { 0x10 } else { cap << 1 })?;
                }
                let data = self.r32(this)?;
                let count = self.r32(this + 4)?;
                for k in 0..3 {
                    self.w32(data + 12 * count + 4 * k, a(k as usize))?;
                }
                self.w32(this + 4, count + 1)?;
                Ok(0)
            }
            _ => Err(Stop::Unmodelled(f)),
        }
    }

    /// glDrawArrays over the enabled client arrays, as glBegin, each vertex's colour, texture
    /// coordinates and position, glEnd.
    fn expand_arrays(&mut self, mode: u32, first: i32, count: i32) -> Res<()> {
        self.gl.push(Gl::Begin(mode));
        for i in first..first.saturating_add(count) {
            let at = |(p, stride): (u32, u32)| p.wrapping_add((i as u32).wrapping_mul(stride));
            if self.client.contains(&gl::CLIENT_STATES[2]) {
                let c = self.r32(at(self.arrays[1]))?;
                self.gl.push(Gl::Color4ub(c.to_le_bytes()));
            }
            if self.client.contains(&gl::CLIENT_STATES[0]) {
                let t = at(self.arrays[2]);
                let uv = [self.r32(t)?, self.r32(t + 4)?];
                self.gl.push(Gl::TexCoord2f(uv));
            }
            if self.client.contains(&gl::CLIENT_STATES[3]) {
                let v = at(self.arrays[0]);
                let xyz = [self.r32(v)?, self.r32(v + 4)?, self.r32(v + 8)?];
                self.gl.push(Gl::Vertex3fv(xyz));
            }
        }
        self.gl.push(Gl::End);
        Ok(())
    }

    /// : the capacity set, a new zeroed block, the entries copied.
    fn vectors_grow(&mut self, list: u32, n: u32) -> Res<()> {
        let old = self.r32(list)?;
        self.w32(list + 8, n)?;
        let data = self.alloc(12 * n)?;
        let count = self.r32(list + 4)?;
        for i in 0..count.min(n) {
            for k in 0..3 {
                let v = self.r32(old + 12 * i + 4 * k)?;
                self.w32(data + 12 * i + 4 * k, v)?;
            }
        }
        self.w32(list, data)
    }
}

/// The pool draws through (aurdraw's).
use aurdraw::pool;

impl World for DrawWorld<'_> {
    fn read(&mut self, at: u32, out: &mut [u8]) -> Res<()> {
        let mut done = 0;
        while done < out.len() {
            let a = at.wrapping_add(done as u32);
            let off = (a & (PAGE - 1)) as usize;
            let n = (PAGE as usize - off).min(out.len() - done);
            let page = self.page(a, false)?;
            out[done..done + n].copy_from_slice(&page[off..off + n]);
            done += n;
        }
        Ok(())
    }

    fn write(&mut self, at: u32, data: &[u8]) -> Res<()> {
        let mut done = 0;
        while done < data.len() {
            let a = at.wrapping_add(done as u32);
            let off = (a & (PAGE - 1)) as usize;
            let n = (PAGE as usize - off).min(data.len() - done);
            let page = self.page(a, false)?;
            page[off..off + n].copy_from_slice(&data[done..done + n]);
            done += n;
        }
        Ok(())
    }

    fn call(&mut self, f: u32, _conv: Conv, this: u32, args: &[u32]) -> Res<u32> {
        if let Some(run) = aurdraw::model(f) {
            return run(self, this, args);
        }
        match f {
            0x0042_4f60 => return fontinfo::parse_field(self, this, args),
            0x0042_9010 => return fontinfo::parse_vectors(self, this, args),
            _ => {}
        }
        if let Some(e) = funcs::find(f) {
            return (e.run)(self, this, args);
        }
        self.model(f, this, args)
    }

    fn gff_top(&mut self, _: u32) -> Res<Option<u32>> {
        Ok(None)
    }
    fn gff_struct(&mut self, _: u32, _: u32, _: &[u8]) -> Res<Option<u32>> {
        Ok(None)
    }
    fn gff_list(&mut self, _: u32, _: u32, _: &[u8]) -> Res<Option<GffList>> {
        Ok(None)
    }
    fn gff_list_count(&mut self, _: u32, _: &GffList) -> Res<u32> {
        Ok(0)
    }
    fn gff_list_element(&mut self, _: u32, _: &GffList, _: u32) -> Res<Option<u32>> {
        Ok(None)
    }
    fn gff_scalar(&mut self, _: u32, _: u32, _: &[u8], _: u32) -> Res<Option<u32>> {
        Ok(None)
    }
    fn gff_resref(&mut self, _: u32, _: u32, _: &[u8]) -> Res<Option<[u8; 16]>> {
        Ok(None)
    }
    fn gff_string(&mut self, _: u32, _: u32, _: &[u8]) -> Res<Option<Vec<u8>>> {
        Ok(None)
    }
    fn gff_vector(&mut self, _: u32, _: u32, _: &[u8]) -> Res<Option<[u32; 3]>> {
        Ok(None)
    }
    fn exo_set(&mut self, _: u32, _: Option<&[u8]>) -> Res<()> {
        Err(Stop::Declined("no CExoString in the draw world"))
    }
    fn exo_init(&mut self, _: u32, _: &[u8]) -> Res<()> {
        Err(Stop::Declined("no CExoString in the draw world"))
    }
    fn exo_drop(&mut self, _: u32) -> Res<()> {
        Ok(())
    }
    fn tlk(&mut self, _: u32) -> Res<Vec<u8>> {
        Ok(Vec::new())
    }
    fn alloc(&mut self, size: u32) -> Res<u32> {
        let at = bump(&mut self.heap_next, HEAP_END, size)?;
        self.map(at, size)?;
        Ok(at)
    }
    fn scratch(&mut self, size: u32) -> Res<u32> {
        let at = bump(&mut self.scratch_next, SCRATCH_END, size)?;
        self.map(at, size)?;
        let zero = vec![0u8; size as usize];
        self.write(at, &zero)?;
        Ok(at)
    }
}

/// A font texture's TXI read as the engine reads it into its CAurFontInfo: every line through
/// CAurFontInfo::ParseField, the lists' lines through the same reader. The
/// metrics the standalone world's fonts take (redemption `Host::font_metrics`).
pub fn font_metrics_from_txi(txi: &[u8]) -> Res<FontMetrics> {
    let mut host = NoHost;
    let mut w = DrawWorld::new(&mut host, 800, 600)?;
    w.lines = lines_of(txi);
    let info = w.alloc(0x30)?;
    loop {
        let l = w.call(fontinfo::F_NEXT_LINE, Conv::Cdecl, 0, &[])?;
        if l == 0 {
            break;
        }
        fontinfo::parse_field(&mut w, info, &[l])?;
        w.reset_scratch();
    }
    let list = |w: &mut DrawWorld, off: u32| -> Res<Vec<[f32; 3]>> {
        let (data, n) = (w.r32(info + off)?, w.r32(info + off + 4)?);
        let mut out = Vec::new();
        for i in 0..n.min(0x10000) {
            out.push([w.rf32(data + 12 * i)?, w.rf32(data + 12 * i + 4)?, w.rf32(data + 12 * i + 8)?]);
        }
        Ok(out)
    };
    Ok(FontMetrics {
        numchars: w.r32(info)?,
        fontheight: w.rf32(info + 4)?,
        baselineheight: w.rf32(info + 8)?,
        texturewidth: w.rf32(info + 0xc)?,
        spacing_r: w.rf32(info + 0x10)?,
        spacing_b: w.rf32(info + 0x14)?,
        upper_left: list(&mut w, 0x18)?,
        lower_right: list(&mut w, 0x24)?,
    })
}

/// The lines getnextline_res hands out: each with its newline, the last one whatever is left.
pub fn lines_of(text: &[u8]) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let mut start = 0;
    for (i, &b) in text.iter().enumerate() {
        if b == b'\n' {
            out.push(text[start..=i].to_vec());
            start = i + 1;
        }
    }
    if start < text.len() {
        out.push(text[start..].to_vec());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mem::{Font, MemWorld};

    /// ParseField's keys in any case; a list with a count, one up to `endlist`; and a list that
    /// reads the next key's line as its vector (the shared line buffer: ParseField then finds
    /// `lowerrightcoords` in it and reads that list from the line after).
    #[test]
    fn the_txi_is_read_as_parsefield_reads_it() {
        let m = font_metrics_from_txi(b"NumChars 2\r\nFONTHEIGHT 0.16\r\nspacingr 0.01\r\nTextureWidth 2.56\r\nupperleftcoords\r\n0 1 0\r\n0.5 1 0\r\nendlist\r\nlowerrightcoords 2\r\n0.5 0.5 0\r\n1 0.5 0\r\n").unwrap();
        assert_eq!((m.numchars, m.fontheight, m.spacing_r, m.texturewidth), (2, 0.16, 0.01, 2.56));
        assert_eq!(m.upper_left, [[0.0, 1.0, 0.0], [0.5, 1.0, 0.0]]);
        assert_eq!(m.lower_right, [[0.5, 0.5, 0.0], [1.0, 0.5, 0.0]]);
        let m = font_metrics_from_txi(b"upperleftcoords 1\nlowerrightcoords 1\n0.25 0.75 0\n").unwrap();
        assert_eq!(m.upper_left, [[0.0, 0.0, 0.0]]);
        assert_eq!(m.lower_right, [[0.25, 0.75, 0.0]]);
    }

    struct H;

    impl Host for H {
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
    }

    /// The draw's string fields as the GUI's object held them (mem.rs `GuiString`): the lists'
    /// lengths read within 0..=0x1000 whatever the counts say (a release-mode check of the clamp:
    /// above the bound and below it).
    #[test]
    fn a_strings_lists_are_read_within_their_bounds() {
        let mut w = MemWorld::new(H, 640, 480).unwrap();
        let t = w.alloc(8).unwrap();
        w.write(t, b"Hello").unwrap();
        let c = w.alloc(12).unwrap();
        let s = w.call(crate::addr::NEW_GUI_STRING, Conv::Cdecl, 0, &[t, 0, c, 1.0f32.to_bits()]).unwrap();
        for (count, expected) in [(-5i32, 0usize), (0x2000, 0x1000), (3, 3)] {
            let data = w.alloc(4 * 0x2000).unwrap();
            for list in [aurstring::s::WIDTHS, aurstring::s::LENGTHS] {
                w.w32(s + list, data).unwrap();
                w.wi32(s + list + 4, count).unwrap();
            }
            let g = w.string(s).unwrap();
            assert_eq!((g.widths.len(), g.lengths.len()), (expected, expected), "{count}");
        }
    }

    #[test]
    fn kotor_font_sanitizer_converts_utf8_dashes_quotes_and_ellipsis_to_ascii() {
        let raw = "[Bout 1 \u{2014} Bare-Handed] \u{201C}Let\u{2019}s go\u{2026}\u{201D} (A\u{2013}B)".as_bytes();
        let clean = sanitize_kotor_font_bytes(raw);
        assert_eq!(clean, b"[Bout 1 - Bare-Handed] \"Let's go...\" (A-B)");
        // Retail single-byte CP-1252 bytes and plain ASCII stay untouched.
        assert_eq!(sanitize_kotor_font_bytes(b"Plain ASCII 123"), b"Plain ASCII 123");
    }
}

/// Replaces multi-byte UTF-8 typographic punctuation (`—`, `–`, `’`, `‘`, `“`, `”`, `…`, NBSP)
/// with clean 8-bit ASCII so KOTOR II's legacy 1-byte `dialogfont16x16` bitmap font never draws
/// garbled bytes (`xx` / `â€"`). Retail ASCII and non-UTF-8 CP-1252 strings pass through intact.
fn sanitize_kotor_font_bytes(raw: &[u8]) -> Vec<u8> {
    if raw.is_ascii() {
        return raw.to_vec();
    }
    let Ok(s) = std::str::from_utf8(raw) else {
        return raw.to_vec();
    };
    let mut out = Vec::with_capacity(raw.len());
    for ch in s.chars() {
        match ch {
            '\u{2014}' | '\u{2013}' | '\u{2212}' => out.push(b'-'),
            '\u{2018}' | '\u{2019}' => out.push(b'\''),
            '\u{201C}' | '\u{201D}' => out.push(b'"'),
            '\u{2026}' => out.extend_from_slice(b"..."),
            '\u{00A0}' => out.push(b' '),
            c if c.is_ascii() => out.push(c as u8),
            c => {
                let mut buf = [0u8; 4];
                out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
            }
        }
    }
    out
}
