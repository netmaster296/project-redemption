//! The OpenGL calls the renderer's GUI draw objects make (CAurGUIStringInternal's and
//! CAurGUIImageInternal's Draw, the viewports, the buffered quads' pool), as the engine makes them:
//! through opengl32's import slots (`call dword ptr [slot]`), and through the two extension entry
//! points it keeps in globals (wglGetProcAddress's).
//!
//! Also recorded in the same stream, as the calls into the rest of the renderer the draws make at
//! their places (not GL, but what decides the texture and the blend): AurTextureMakeCurrent
//! Material::BindTexture0, a font texture's bind, and the vertex pool
//! (GLRender's RequestPool, LockPool, UnlockPool, SetVertexBuffer, SetColorBuffer
//! SetTexCoordBuffer).

use crate::world::{Conv, Mem, Res, World};

pub mod slot {
    pub const SCALEF: u32 = 0x0098_624c;
    pub const TEX_COORD3F: u32 = 0x0098_6250;
    pub const ENABLE: u32 = 0x0098_6268;
    pub const BLEND_FUNC: u32 = 0x0098_626c;
    pub const CLEAR: u32 = 0x0098_6274;
    pub const COLOR4F: u32 = 0x0098_6278;
    pub const DISABLE: u32 = 0x0098_62a0;
    pub const LOAD_IDENTITY: u32 = 0x0098_62a4;
    pub const ALPHA_FUNC: u32 = 0x0098_62ac;
    pub const GET_INTEGERV: u32 = 0x0098_62cc;
    pub const END: u32 = 0x0098_62d4;
    pub const VERTEX3FV: u32 = 0x0098_62d8;
    pub const COLOR4UBV: u32 = 0x0098_62e0;
    pub const BEGIN: u32 = 0x0098_62e4;
    pub const POP_MATRIX: u32 = 0x0098_62e8;
    pub const PUSH_MATRIX: u32 = 0x0098_62f8;
    pub const TEX_COORD2F: u32 = 0x0098_62fc;
    pub const DISABLE_CLIENT_STATE: u32 = 0x0098_6300;
    pub const DRAW_ARRAYS: u32 = 0x0098_6304;
    pub const TEX_COORD_POINTER: u32 = 0x0098_6308;
    pub const COLOR_POINTER: u32 = 0x0098_630c;
    pub const VERTEX_POINTER: u32 = 0x0098_6310;
    pub const ENABLE_CLIENT_STATE: u32 = 0x0098_6314;
    pub const NORMAL3F: u32 = 0x0098_6318;
    pub const ROTATEF: u32 = 0x0098_6348;
    pub const TRANSLATEF: u32 = 0x0098_634c;
    pub const VERTEX2F: u32 = 0x0098_6350;
    pub const VIEWPORT: u32 = 0x0098_636c;
    pub const VERTEX4F: u32 = 0x0098_6374;
}

pub const SLOTS: &[(u32, &str)] = &[
    (slot::SCALEF, "glScalef"),
    (slot::TEX_COORD3F, "glTexCoord3f"),
    (slot::ENABLE, "glEnable"),
    (slot::BLEND_FUNC, "glBlendFunc"),
    (slot::CLEAR, "glClear"),
    (slot::COLOR4F, "glColor4f"),
    (slot::DISABLE, "glDisable"),
    (slot::LOAD_IDENTITY, "glLoadIdentity"),
    (slot::ALPHA_FUNC, "glAlphaFunc"),
    (slot::GET_INTEGERV, "glGetIntegerv"),
    (slot::END, "glEnd"),
    (slot::VERTEX3FV, "glVertex3fv"),
    (slot::COLOR4UBV, "glColor4ubv"),
    (slot::BEGIN, "glBegin"),
    (slot::POP_MATRIX, "glPopMatrix"),
    (slot::PUSH_MATRIX, "glPushMatrix"),
    (slot::TEX_COORD2F, "glTexCoord2f"),
    (slot::DISABLE_CLIENT_STATE, "glDisableClientState"),
    (slot::DRAW_ARRAYS, "glDrawArrays"),
    (slot::TEX_COORD_POINTER, "glTexCoordPointer"),
    (slot::COLOR_POINTER, "glColorPointer"),
    (slot::VERTEX_POINTER, "glVertexPointer"),
    (slot::ENABLE_CLIENT_STATE, "glEnableClientState"),
    (slot::NORMAL3F, "glNormal3f"),
    (slot::ROTATEF, "glRotatef"),
    (slot::TRANSLATEF, "glTranslatef"),
    (slot::VERTEX2F, "glVertex2f"),
    (slot::VIEWPORT, "glViewport"),
    (slot::VERTEX4F, "glVertex4f"),
];

/// The extension entry points the engine keeps in globals: glDisableVertexAttribArrayARB (one
/// argument) and glBindBufferARB (two).
pub const EXT_DISABLE_VERTEX_ATTRIB: u32 = 0x00a3_2cfc;
pub const EXT_BIND_BUFFER: u32 = 0x00a3_2d4c;

/// The GL capability table at that glEnable and glDisable index, as the image's.data
/// holds it (GL_BLEND at 0, GL_TEXTURE_2D at 4, GL_LIGHTING at 5, GL_DEPTH_TEST at 11): the
/// draws read it, nothing writes it.
pub const CAPS: [u32; 12] = [0xbe2, 0xbc0, 0xb60, 0xb44, 0xde1, 0xb50, 0xc60, 0xc61, 0xc62, 0x8620, 0xb90, 0xb71];
/// The primitive table at (glBegin's modes): index 6 is GL_QUADS (7), 9 GL_LINE_LOOP (2).
pub const PRIMS: [u32; 10] = [0, 1, 3, 4, 5, 6, 7, 8, 9, 2];
/// The client-state table at : texture coordinates, normals, colours, vertices.
pub const CLIENT_STATES: [u32; 4] = [0x8078, 0x8075, 0x8076, 0x8074];

/// GL_LIGHTING (CAPS[5]): what every GUI draw turns off first and back on last.
pub const LIGHTING: u32 = CAPS[5];
pub const QUADS: u32 = PRIMS[6];

/// The renderer functions recorded in the stream (not GL).
pub const AUR_TEXTURE_MAKE_CURRENT: u32 = 0x0042_7f30;
pub const MATERIAL_BIND_TEXTURE0: u32 = 0x004d_ae60;
/// CAurTexture::virtual method: the texture bound for drawing.
pub const TEXTURE_BIND_SLOT: u32 = 0xb8;
pub const REQUEST_POOL: u32 = 0x0043_2eb0;
pub const LOCK_POOL: u32 = 0x0043_2ee0;
pub const UNLOCK_POOL: u32 = 0x0043_2f10;
pub const SET_VERTEX_BUFFER: u32 = 0x0043_5180;
pub const SET_COLOR_BUFFER: u32 = 0x0043_5210;
pub const SET_TEX_COORD_BUFFER: u32 = 0x0043_5330;
pub const VBO_AVAILABLE: u32 = 0x0048_4790;

/// One call, as the draws make it. Floats are their bits (the comparisons are bit for bit).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Gl {
    Begin(u32),
    End,
    Enable(u32),
    Disable(u32),
    /// glColor4ubv: the four bytes it points at.
    Color4ub([u8; 4]),
    Color4f([u32; 4]),
    TexCoord2f([u32; 2]),
    TexCoord3f([u32; 3]),
    Normal3f([u32; 3]),
    Vertex2f([u32; 2]),
    Vertex4f([u32; 4]),
    /// glVertex3fv: the three floats it points at.
    Vertex3fv([u32; 3]),
    PushMatrix,
    PopMatrix,
    LoadIdentity,
    Translatef([u32; 3]),
    Rotatef([u32; 4]),
    Scalef([u32; 3]),
    Viewport([i32; 4]),
    BlendFunc(u32, u32),
    AlphaFunc(u32, u32),
    Clear(u32),
    /// glGetIntegerv(pname): what it was asked (the answer is the driver's).
    GetIntegerv(u32),
    EnableClientState(u32),
    DisableClientState(u32),
    /// The array pointers: (size, type, stride); the pointer itself is the caller's memory.
    ColorPointer(i32, u32, i32),
    TexCoordPointer(i32, u32, i32),
    VertexPointer(i32, u32, i32),
    DrawArrays(u32, i32, i32),
    DisableVertexAttribArray(u32),
    BindBuffer(u32, u32),
    Unpatched(u32),
    /// AurTextureMakeCurrent.
    MakeCurrent,
    /// Material::BindTexture0 on a material whose texture is named so.
    BindTexture0(Vec<u8>),
    /// A font texture's (its bind).
    BindTexture(Vec<u8>),
    /// GLRender's pool: RequestPool(a, size, flags, d, out), LockPool(pool, offset, size, flag),
    /// UnlockPool(pool), Set{Vertex,Color,TexCoord}Buffer(stride, offset, pool, d).
    RequestPool([u32; 4]),
    LockPool([u32; 3]),
    UnlockPool,
    SetVertexBuffer([u32; 2]),
    SetColorBuffer([u32; 2]),
    SetTexCoordBuffer([u32; 2]),
}

/// Reads memory a call points at (the colour bytes, the three floats).
pub trait Peek {
    fn word(&mut self, at: u32) -> u32;
}

impl<F: FnMut(u32) -> u32> Peek for F {
    fn word(&mut self, at: u32) -> u32 {
        self(at)
    }
}

/// A call through `slot` with these stack words, as a [`Gl`] value (None: a slot the lifts never
/// call).
pub fn decode(slot_at: u32, a: &[u32], peek: &mut dyn Peek) -> Option<Gl> {
    let w = |i: usize| a.get(i).copied().unwrap_or(0);
    Some(match slot_at {
        slot::BEGIN => Gl::Begin(w(0)),
        slot::END => Gl::End,
        slot::ENABLE => Gl::Enable(w(0)),
        slot::DISABLE => Gl::Disable(w(0)),
        slot::COLOR4UBV => Gl::Color4ub(peek.word(w(0)).to_le_bytes()),
        slot::COLOR4F => Gl::Color4f([w(0), w(1), w(2), w(3)]),
        slot::TEX_COORD2F => Gl::TexCoord2f([w(0), w(1)]),
        slot::TEX_COORD3F => Gl::TexCoord3f([w(0), w(1), w(2)]),
        slot::NORMAL3F => Gl::Normal3f([w(0), w(1), w(2)]),
        slot::VERTEX2F => Gl::Vertex2f([w(0), w(1)]),
        slot::VERTEX4F => Gl::Vertex4f([w(0), w(1), w(2), w(3)]),
        slot::VERTEX3FV => {
            let p = w(0);
            Gl::Vertex3fv([peek.word(p), peek.word(p.wrapping_add(4)), peek.word(p.wrapping_add(8))])
        }
        slot::PUSH_MATRIX => Gl::PushMatrix,
        slot::POP_MATRIX => Gl::PopMatrix,
        slot::LOAD_IDENTITY => Gl::LoadIdentity,
        slot::TRANSLATEF => Gl::Translatef([w(0), w(1), w(2)]),
        slot::ROTATEF => Gl::Rotatef([w(0), w(1), w(2), w(3)]),
        slot::SCALEF => Gl::Scalef([w(0), w(1), w(2)]),
        slot::VIEWPORT => Gl::Viewport([w(0) as i32, w(1) as i32, w(2) as i32, w(3) as i32]),
        slot::BLEND_FUNC => Gl::BlendFunc(w(0), w(1)),
        slot::ALPHA_FUNC => Gl::AlphaFunc(w(0), w(1)),
        slot::CLEAR => Gl::Clear(w(0)),
        slot::GET_INTEGERV => Gl::GetIntegerv(w(0)),
        slot::ENABLE_CLIENT_STATE => Gl::EnableClientState(w(0)),
        slot::DISABLE_CLIENT_STATE => Gl::DisableClientState(w(0)),
        slot::COLOR_POINTER => Gl::ColorPointer(w(0) as i32, w(1), w(2) as i32),
        slot::TEX_COORD_POINTER => Gl::TexCoordPointer(w(0) as i32, w(1), w(2) as i32),
        slot::VERTEX_POINTER => Gl::VertexPointer(w(0) as i32, w(1), w(2) as i32),
        slot::DRAW_ARRAYS => Gl::DrawArrays(w(0), w(1) as i32, w(2) as i32),
        _ => return None,
    })
}

/// The stack words each slot takes, for the recorders.
pub fn arity(slot_at: u32) -> Option<usize> {
    Some(match slot_at {
        slot::END | slot::PUSH_MATRIX | slot::POP_MATRIX | slot::LOAD_IDENTITY => 0,
        slot::BEGIN | slot::ENABLE | slot::DISABLE | slot::COLOR4UBV | slot::VERTEX3FV | slot::CLEAR | slot::ENABLE_CLIENT_STATE | slot::DISABLE_CLIENT_STATE => 1,
        slot::TEX_COORD2F | slot::VERTEX2F | slot::BLEND_FUNC | slot::ALPHA_FUNC | slot::GET_INTEGERV => 2,
        slot::TEX_COORD3F | slot::NORMAL3F | slot::TRANSLATEF | slot::SCALEF | slot::DRAW_ARRAYS => 3,
        slot::COLOR4F | slot::VERTEX4F | slot::ROTATEF | slot::VIEWPORT | slot::COLOR_POINTER | slot::TEX_COORD_POINTER | slot::VERTEX_POINTER => 4,
        _ => return None,
    })
}

/// A GL call as the engine makes it: the slot read, then what it holds called (the worlds
/// restore the stack whatever the callee pops).
pub fn call(w: &mut dyn World, slot_at: u32, args: &[u32]) -> Res<()> {
    let f = w.r32(slot_at)?;
    w.call(f, Conv::Cdecl, 0, args)?;
    Ok(())
}

/// glColor4ubv on a colour word: the word stored where the call can read it, as the game's local.
pub fn color4ubv(w: &mut dyn World, rgba: u32) -> Res<()> {
    let at = w.scratch(4)?;
    w.w32(at, rgba)?;
    call(w, slot::COLOR4UBV, &[at])
}

pub fn f(v: f32) -> u32 {
    v.to_bits()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every slot the lifts call decodes, with the arity the recorders pop (glColor4ubv and
    /// glVertex3fv read through their pointer).
    #[test]
    fn every_slot_decodes_with_its_arity() {
        let mut peek = |at: u32| at.wrapping_mul(3);
        for &(s, name) in SLOTS {
            let n = arity(s).unwrap_or_else(|| panic!("{name}"));
            let args: Vec<u32> = (0..n as u32).map(|i| 0x100 + i).collect();
            let g = decode(s, &args, &mut peek).unwrap_or_else(|| panic!("{name}"));
            match (name, g) {
                ("glColor4ubv", Gl::Color4ub(b)) => assert_eq!(b, 0x300u32.to_le_bytes()),
                ("glVertex3fv", Gl::Vertex3fv(v)) => assert_eq!(v, [0x300, 0x30c, 0x318]),
                ("glViewport", Gl::Viewport(v)) => assert_eq!(v, [0x100, 0x101, 0x102, 0x103]),
                _ => {}
            }
        }
        assert_eq!(SLOTS.len(), 29);
        assert!(decode(0x0098_6238, &[], &mut peek).is_none(), "glLightfv is no draw's");
    }

    /// The tables the code indexes, as the image holds them (tools/peek.py 9f4928, 9885f4, 988658).
    #[test]
    fn the_tables_are_the_images() {
        assert_eq!((CAPS[0], CAPS[4], CAPS[5], CAPS[11]), (0xbe2, 0xde1, 0xb50, 0xb71));
        assert_eq!((PRIMS[6], PRIMS[9]), (7, 2));
        assert_eq!(CLIENT_STATES, [0x8078, 0x8075, 0x8076, 0x8074]);
    }
}
