//! LifeTextureController (`proceduretype life`, which no shipped TXI uses): Conway's game of
//! life on the texels' first byte, stepped every fifth frame. A living texel is red with its
//! green and blue brightening by 4 a step; a dead one fades its blue by 4, or shows blue 0x80
//! the step it dies. The step's pixels go to the controller's own buffer and the texture is
//! rebuilt from its own pixels (which Init seeded): the engine never shows the steps.

use super::{Base, Globals, Rand, Texture};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Life {
    pub base: Base,
    /// : the cells (width × height × bytes per pixel).
    pub cells: Vec<u8>,
}

impl Life {
    /// LifeTextureController::Init: each texel alive (red 0xff) when rand % 100 > 60
    /// written to the texture's pixels and to the controller's buffer.
    pub fn init(&mut self, tex: &mut dyn Texture, rand: &mut dyn Rand) {
        let (wd, ht, bpp) = (tex.width(), tex.height(), tex.bytes_per_pixel());
        let size = (wd * ht * bpp).max(0) as usize;
        self.cells = vec![0; size];
        let bpp = bpp.max(0) as usize;
        for y in 0..ht {
            for x in 0..wd {
                let mut texel = [0u8, 0, 0, 0xff];
                if rand.rand() % 100 > 0x3c {
                    texel[0] = 0xff;
                }
                let at = (y * wd + x) as usize * bpp;
                if let Some(p) = tex.pixels() {
                    for (b, &t) in p.iter_mut().skip(at).zip(&texel[..bpp.min(4)]) {
                        *b = t;
                    }
                }
                for (b, &t) in self.cells.iter_mut().skip(at).zip(&texel[..bpp.min(4)]) {
                    *b = t;
                }
            }
        }
    }

    /// LifeTextureController::Control.
    pub fn control(&mut self, tex: &mut dyn Texture, g: &Globals) {
        if self.base.frame > g.frame.wrapping_sub(5) {
            return;
        }
        self.base.frame = g.frame;
        let mut texel = [0u8, 0, 0, 0xff];
        let (wd, ht, bpp) = (tex.width(), tex.height(), tex.bytes_per_pixel());
        let old = self.cells.clone();
        let b = bpp.max(0) as usize;
        for y in 0..ht {
            for x in 0..wd {
                let mut neighbours = 0;
                let mut centre = 0u8;
                for dy in -1..2 {
                    for dx in -1..2 {
                        let i = ((((y + dy + ht) % ht) * wd + (x + dx + wd) % wd) * bpp) as usize;
                        let v = old.get(i).copied().unwrap_or(0);
                        if dx == 0 && dy == 0 {
                            centre = v;
                        } else if v != 0 {
                            neighbours += 1;
                        }
                    }
                }
                let alive = if centre == 0 { neighbours == 3 } else { neighbours == 2 || neighbours == 3 };
                let at = (y * wd + x) as usize * b;
                if alive {
                    let mut v = 0u8;
                    if bpp > 2 {
                        // The loop variable left at 2: the blue byte.
                        let c = self.cells.get(at + 2).copied().unwrap_or(0) as i32;
                        v = if c + 4 < 0x100 { (c + 4) as u8 } else { 0xff };
                    }
                    texel[0] = 0xff;
                    texel[1] = v;
                    texel[2] = v;
                } else {
                    texel[0] = 0;
                    texel[1] = 0;
                    if self.cells.get(at).copied().unwrap_or(0) == 0 {
                        if bpp > 2 {
                            let c = self.cells.get(at + 2).copied().unwrap_or(0) as i32;
                            texel[2] = if c - 4 < 0 { 0 } else { (c - 4) as u8 };
                        }
                    } else {
                        texel[2] = 0x80;
                    }
                }
                for (p, &t) in self.cells.iter_mut().skip(at).zip(&texel[..b.min(4)]) {
                    *p = t;
                }
            }
        }
        tex.pixels();
        tex.rebuild(1, None);
        tex.after_rebuild();
    }
}
