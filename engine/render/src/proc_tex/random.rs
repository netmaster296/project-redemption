//! RandomTextureController (`proceduretype random`: filmnoisetex, the film grain): a fresh
//! byte from rand for every pixel each frame, coloured by Height2Channel (filmnoisetex's
//! channelscale 0.02 and channeltranslate 0 0 0 1: faint grey noise, opaque).

use super::{Base, Globals, Rand, Texture};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Random {
    pub base: Base,
    /// : the noise (width × height).
    pub noise: Vec<u8>,
    /// : the coloured pixels (width × height × bytes per pixel); None before Init.
    pub colour: Option<Vec<u8>>,
}

impl Random {
    /// RandomTextureController::Init.
    pub fn init(&mut self, tex: &mut dyn Texture) {
        let (wd, ht, bpp) = (tex.width(), tex.height(), tex.bytes_per_pixel());
        if self.base.distort != 0 {
            self.base.set_image(tex);
        }
        self.noise = vec![0; (wd * ht).max(0) as usize];
        self.colour = Some(vec![0; (wd * ht * bpp).max(0) as usize]);
    }

    /// RandomTextureController::Control.
    pub fn control(&mut self, tex: &mut dyn Texture, g: &Globals, rand: &mut dyn Rand, shared: &mut [u8]) {
        if self.base.frame == g.frame {
            return;
        }
        self.base.frame = g.frame;
        if self.colour.is_none() {
            return;
        }
        let (wd, ht) = (tex.width(), tex.height());
        for y in 0..ht {
            for x in 0..wd {
                self.noise[(y * wd + x) as usize] = (rand.rand() & 0xff) as u8;
            }
        }
        if self.base.distort == 0 {
            let mut colour = self.colour.take().unwrap_or_default();
            self.base.height_to_channel(tex, &self.noise, &mut colour);
            tex.rebuild(1, Some(&colour));
            self.colour = Some(colour);
        } else {
            self.base.distort(tex, &self.noise, shared);
            let size = (wd * ht * tex.bytes_per_pixel()).max(0) as usize;
            tex.rebuild(1, Some(&shared[..size.min(shared.len())]));
        }
    }
}
