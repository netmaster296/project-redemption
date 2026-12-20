//! The interpreter keeps the state the GUI's GL uses: the viewport (glViewport: the drawing's
//! unit square is the viewport, the orthographic projection AurGUIStartLayer sets, and what falls
//! outside it is clipped), the modelview stack (an image turned by an angle that is no quarter
//! turn), GL_TEXTURE_2D (a viewport's fill is untextured), the bound texture (a font's bind, a
//! material's BindTexture0), the current colour (glColor4ubv, glColor4f) and texture coordinates
//! and GL_QUADS between glBegin and glEnd. The blend is always the material's SRC_ALPHA
//! ONE_MINUS_SRC_ALPHA in the GUI (render's material_helpers::gui_image_blend; the pass blends
//! so), its alpha test GREATER 0 changes nothing under it; the line loops are DrawBoundingRect's
//! debug outlines (no screen draws them) and are left out.

use tsl_gui::drawworld::DrawWorld;
use tsl_gui::gl::{CAPS, Gl, QUADS};
use tsl_gui::mem::{Draw, Host};

/// A corner of a quad: its place in the frame's pixels (top-down), texture coordinates (GL's: v up)
/// and colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Corner {
    pub pos: [f32; 2],
    pub uv: [f32; 2],
    pub colour: [f32; 4],
}

/// One quad: its texture ("" for none), the rectangle it is clipped to (the viewport: x, y, w, h
/// in the frame's pixels, top-down), its corners in GL's order.
#[derive(Clone, Debug, PartialEq)]
pub struct Quad {
    pub texture: String,
    pub clip: [i32; 4],
    pub corners: [Corner; 4],
}

/// The frame's GL stream: each draw made by the draw world's lifts, in order. An item the world
/// can't run is
/// left out and noted once.
pub fn frame(host: &mut dyn Host, draws: &[Draw], width: u32, height: u32) -> Vec<Gl> {
    let mut w = match DrawWorld::new(host, width as i32, height as i32) {
        Ok(w) => w,
        Err(e) => {
            note(&format!("the draw world: {e}"));
            return Vec::new();
        }
    };
    for d in draws {
        if let Err(e) = w.draw(d) {
            note(&format!("{e} drawing {}", kind(d)));
        }
    }
    w.take()
}

fn kind(d: &Draw) -> String {
    match d {
        Draw::Image { name, .. } | Draw::Buffered { name, .. } => format!("the image {}", String::from_utf8_lossy(name)),
        Draw::Text { string, .. } => format!("the text {:?}", String::from_utf8_lossy(&string.text)),
        Draw::Viewport { .. } => "a viewport".into(),
        Draw::CloseViewport => "a viewport's close".into(),
        Draw::Flush { .. } => "the buffered quads".into(),
    }
}

fn note(what: &str) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NOTES: AtomicUsize = AtomicUsize::new(0);
    if NOTES.fetch_add(1, Ordering::Relaxed) < 8 {
        eprintln!("gui: the renderer's objects declined {what}");
    }
}

/// A 2D affine matrix (GL's modelview restricted to the GUI's: x' = a x + c y + e, y' = b x + d y + f).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Affine([f32; 6]);

impl Affine {
    const IDENTITY: Affine = Affine([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    /// `self * other` (GL multiplies the current matrix on the right).
    fn then(self, o: Affine) -> Affine {
        let [a, b, c, d, e, f] = self.0;
        let [oa, ob, oc, od, oe, of] = o.0;
        Affine([a * oa + c * ob, b * oa + d * ob, a * oc + c * od, b * oc + d * od, a * oe + c * of + e, b * oe + d * of + f])
    }

    fn apply(self, x: f32, y: f32) -> [f32; 2] {
        let [a, b, c, d, e, f] = self.0;
        [a * x + c * y + e, b * x + d * y + f]
    }
}

fn fl(bits: u32) -> f32 {
    f32::from_bits(bits)
}

/// The GL calls as quads in the frame's pixels (a `width` x `height` frame).
pub fn quads(gl: &[Gl], width: u32, height: u32) -> Vec<Quad> {
    let h = height as f32;
    let mut out = Vec::new();
    let mut viewport = [0i32, 0, width as i32, height as i32];
    let mut matrix = Affine::IDENTITY;
    let mut stack: Vec<Affine> = Vec::new();
    let mut textured = true;
    let mut texture = String::new();
    let mut colour = [1.0f32; 4];
    let mut uv = [0.0f32; 2];
    let mut mode: Option<u32> = None;
    let mut corners: Vec<Corner> = Vec::new();
    for g in gl {
        match g {
            Gl::Viewport(v) => viewport = *v,
            Gl::Enable(c) if *c == CAPS[4] => textured = true,
            Gl::Disable(c) if *c == CAPS[4] => textured = false,
            Gl::BindTexture(name) | Gl::BindTexture0(name) => texture = String::from_utf8_lossy(name).to_ascii_lowercase(),
            Gl::Color4ub(c) => colour = c.map(|v| v as f32 / 255.0),
            Gl::Color4f(c) => colour = c.map(fl),
            Gl::TexCoord2f(t) => uv = t.map(fl),
            Gl::PushMatrix => stack.push(matrix),
            Gl::PopMatrix => matrix = stack.pop().unwrap_or(Affine::IDENTITY),
            Gl::LoadIdentity => matrix = Affine::IDENTITY,
            Gl::Translatef([x, y, _]) => matrix = matrix.then(Affine([1.0, 0.0, 0.0, 1.0, fl(*x), fl(*y)])),
            Gl::Scalef([x, y, _]) => matrix = matrix.then(Affine([fl(*x), 0.0, 0.0, fl(*y), 0.0, 0.0])),
            Gl::Rotatef([angle, _, _, z]) => {
                // About z (the GUI turns only so; a negative axis turns the other way).
                let r = (fl(*angle) as f64).to_radians() * if fl(*z) < 0.0 { -1.0 } else { 1.0 };
                let (s, c) = (r.sin() as f32, r.cos() as f32);
                matrix = matrix.then(Affine([c, s, -s, c, 0.0, 0.0]));
            }
            Gl::Begin(m) => {
                mode = Some(*m);
                corners.clear();
            }
            Gl::Vertex4f([x, y, _, w]) => {
                let w = fl(*w);
                let w = if w == 0.0 { 1.0 } else { w };
                corners.push(corner(matrix, viewport, h, fl(*x) / w, fl(*y) / w, uv, colour));
            }
            Gl::Vertex3fv([x, y, _]) => corners.push(corner(matrix, viewport, h, fl(*x), fl(*y), uv, colour)),
            Gl::End => {
                if mode == Some(QUADS) {
                    let tex = if textured { texture.clone() } else { String::new() };
                    let clip = [viewport[0], height as i32 - viewport[1] - viewport[3], viewport[2], viewport[3]];
                    for q in corners.as_chunks::<4>().0 {
                        let mut c = *q;
                        // A live 3D view's picture is drawn as the scene made it (gui_scene.rs
                        // `picture_colour`: the engine draws the scene into the viewport itself).
                        for k in &mut c {
                            let [r, g, b, a] = k.colour;
                            k.colour = crate::gui_scene::picture_colour(&tex, [r, g, b], a);
                        }
                        out.push(Quad { texture: tex.clone(), clip, corners: c });
                    }
                }
                mode = None;
                corners.clear();
            }
            _ => {}
        }
    }
    out
}

fn corner(m: Affine, viewport: [i32; 4], height: f32, x: f32, y: f32, uv: [f32; 2], colour: [f32; 4]) -> Corner {
    let [ux, uy] = m.apply(x, y);
    let px = viewport[0] as f32 + ux * viewport[2] as f32;
    let py = height - (viewport[1] as f32 + uy * viewport[3] as f32);
    Corner { pos: [px, py], uv, colour }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_gui::mem::{Font, FontMetrics};

    /// A host with two textures and a font of 16-pixel cells in a 256-pixel texture.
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
                "corner" => Some((16, 16)),
                "back" => Some((64, 32)),
                "font" => Some((256, 256)),
                _ => None,
            }
        }
        fn font(&mut self, _: &str) -> Option<Font> {
            None
        }
        fn font_metrics(&mut self, name: &str) -> Option<FontMetrics> {
            (name == "font").then(|| {
                let ul: Vec<[f32; 3]> = (0..256).map(|c| [(c % 16) as f32 / 16.0, 1.0 - (c / 16) as f32 / 16.0, 0.0]).collect();
                let lr: Vec<[f32; 3]> = (0..256).map(|c| [((c % 16) as f32 + 0.5) / 16.0, 1.0 - ((c / 16) as f32 + 1.0) / 16.0, 0.0]).collect();
                FontMetrics { numchars: 256, fontheight: 0.16, baselineheight: 0.12, texturewidth: 2.56, spacing_r: 0.0, spacing_b: 0.0, upper_left: ul, lower_right: lr }
            })
        }
    }

    fn image(name: &str, x: i32, y: i32, w: i32, h: i32, flip: u32, angle: f32) -> Draw {
        Draw::Image { name: name.as_bytes().to_vec(), x, y, w, h, flip, angle, color: [-1.0; 3], alpha: 1.0 }
    }

    /// The int Draw's quad over (10, 20, 64, 32) in a 640x480 frame: its corners at the
    /// rectangle's pixels (as `(x / 640) * 640` rounds), texture coordinates inset by half a texel
    /// (0.5 / 64, 0.5 / 32), white at the alpha (glColor4ubv after glColor4f).
    #[test]
    fn an_image_draws_its_rectangle_with_the_half_texel_inset() {
        let mut host = TestHost;
        let gl = frame(&mut host, &[image("back", 10, 20, 64, 32, 0, 0.0)], 640, 480);
        assert!(gl.contains(&Gl::BindTexture0(b"back".to_vec())));
        let q = quads(&gl, 640, 480);
        assert_eq!(q.len(), 1);
        let c = q[0].corners;
        let near = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3;
        assert!(near(c[0].pos, [10.0, 20.0]) && near(c[1].pos, [10.0, 52.0]) && near(c[2].pos, [74.0, 52.0]) && near(c[3].pos, [74.0, 20.0]), "{c:?}");
        assert_eq!(c[0].uv, [0.5 / 64.0, 1.0 - 0.5 / 32.0]);
        assert_eq!(c[2].uv, [1.0 - 0.5 / 64.0, 0.5 / 32.0]);
        assert_eq!(c[0].colour, [1.0; 4]);
        assert_eq!((q[0].texture.as_str(), q[0].clip), ("back", [0, 0, 640, 480]));
    }

    /// Flips swap the corners' texture coordinates (4 vertically), 90 degrees turns them, and an
    /// angle that is no quarter turn turns the quad itself about the game's centre.
    #[test]
    fn flips_and_turns_move_the_texture_or_the_quad() {
        let mut host = TestHost;
        let plain = quads(&frame(&mut host, &[image("corner", 0, 0, 16, 16, 0, 0.0)], 640, 480), 640, 480);
        let flipped = quads(&frame(&mut host, &[image("corner", 0, 0, 16, 16, 4, 0.0)], 640, 480), 640, 480);
        assert_eq!(flipped[0].corners[0].uv, plain[0].corners[1].uv);
        assert_eq!(flipped[0].corners[1].uv, plain[0].corners[0].uv);
        let turned = quads(&frame(&mut host, &[image("corner", 0, 0, 16, 16, 0, 90.0)], 640, 480), 640, 480);
        assert_eq!(turned[0].corners[1].uv, plain[0].corners[0].uv);
        assert_eq!(turned[0].corners[0].pos, plain[0].corners[0].pos);
        let tilted = quads(&frame(&mut host, &[image("corner", 100, 100, 16, 16, 0, 30.0)], 640, 480), 640, 480);
        assert_ne!(tilted[0].corners[0].pos, [100.0, 100.0]);
        assert_eq!(tilted[0].corners[0].uv, plain[0].corners[0].uv);
    }

    /// A viewport's fill is untextured in its colour, what follows is clipped to it and placed
    /// from its origin; a refused one opens nothing, and its close is skipped.
    #[test]
    fn viewports_fill_place_and_clip() {
        let mut host = TestHost;
        let draws = [
            Draw::Viewport { x: 100, y: 50, w: 200, h: 100, color: [0.0, 0.0, 1.0], alpha: 1.0 },
            image("corner", 10, 10, 16, 16, 0, 0.0),
            Draw::Viewport { x: 0, y: 0, w: 0, h: 10, color: [-1.0; 3], alpha: 1.0 },
            Draw::CloseViewport,
            Draw::CloseViewport,
            image("corner", 10, 10, 16, 16, 0, 0.0),
        ];
        let q = quads(&frame(&mut host, &draws, 640, 480), 640, 480);
        assert_eq!(q.len(), 3, "{q:?}");
        assert_eq!((q[0].texture.as_str(), q[0].corners[0].colour), ("", [0.0, 0.0, 1.0, 1.0]));
        assert_eq!(q[0].clip, [100, 50, 200, 100]);
        assert_eq!(q[1].clip, [100, 50, 200, 100]);
        assert!((q[1].corners[0].pos[0] - 110.0).abs() < 1e-3 && (q[1].corners[0].pos[1] - 60.0).abs() < 1e-3, "{:?}", q[1].corners[0]);
        assert_eq!(q[2].clip, [0, 0, 640, 480]);
    }

    /// The buffered corners are drawn at the flush, without the inset; a text's glyphs come from
    /// the font's cells with the texel offsets, its first line at the rectangle's top.
    #[test]
    fn buffered_quads_wait_for_the_flush_and_text_takes_its_glyphs() {
        let mut host = TestHost;
        let buffered = Draw::Buffered { name: b"corner".to_vec(), x: 0, y: 0, w: 16, h: 16, flip: 0, angle: 0.0, color: [-1.0; 3], alpha: 1.0 };
        let gl = frame(&mut host, &[buffered.clone()], 640, 480);
        assert!(quads(&gl, 640, 480).is_empty(), "nothing before the flush");
        let gl = frame(&mut host, &[buffered, Draw::Flush { alpha: 1.0 }], 640, 480);
        let q = quads(&gl, 640, 480);
        assert_eq!(q.len(), 1);
        assert_eq!(q[0].corners[0].uv, [0.0, 1.0]);
        let s = tsl_gui::mem::GuiString {
            text: b"AB".to_vec(),
            font: b"font".to_vec(),
            color: [1.0, 1.0, 1.0],
            alpha: 1.0,
            alignment: 9,
            position: (10, 20),
            size: (200, 40),
            lines: vec![b"AB".to_vec()],
            widths: vec![16],
            lengths: vec![2],
            scale: 1.0,
            font_scale: 1.0,
            cursor: -1,
            fonts: [b"font".to_vec(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new()],
        };
        let gl = frame(&mut host, &[Draw::Text { string: s, alpha: 1.0 }], 640, 480);
        let q = quads(&gl, 640, 480);
        assert_eq!(q.len(), 2, "{gl:?}");
        assert_eq!(q[0].texture, "font");
        assert!((q[0].corners[0].pos[0] - 10.0).abs() < 1e-3 && (q[0].corners[0].pos[1] - 20.0).abs() < 1e-3, "{:?}", q[0].corners[0]);
        // 'A' is 0x41: column 1, row 4; the cell less 1e-4 (the font scale 1's offsets).
        assert!((q[0].corners[0].uv[0] - (1.0 / 16.0 - 1e-4)).abs() < 1e-6, "{:?}", q[0].corners[0].uv);
        // 16 pixels high (fontheight 0.16 x 100).
        assert!((q[0].corners[1].pos[1] - 36.0).abs() < 1e-3, "{:?}", q[0].corners[1]);
    }
}
