use super::perlin::{build_octave_mod, octave_count, pixel};
use super::{Base, Globals, Rand, Texture};
use crate::particles::x87::w;

/// One kind's dirt settings as CSWSArea holds them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DirtSettings {
    /// : 0xAARRGGBB.
    pub argb: u32,
    /// : the volume's side.
    pub size: i32,
    pub formula: u8,
    /// : 1 for the noise, else rand.
    pub function: i32,
}

/// CSWSArea's dirt arrays, the words DirtyTextureController's Init reads (the three
/// colours, the three sizes, the three formulas, the three functions; tsl-world's `Area::dirt` as the
/// .are loader fills them, the formula's 1 and 0 already swapped).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AreaDirt {
    pub words: [u32; 12],
}

impl AreaDirt {
    /// The area's three layers in CSWSArea's order.
    pub fn from_layers(layers: &[tsl_world::area::Dirt; 3]) -> AreaDirt {
        let mut words = [0u32; 12];
        for (k, d) in layers.iter().enumerate() {
            words[k] = d.argb;
            words[3 + k] = d.size;
            words[6 + k] = d.formula;
            words[9 + k] = d.func;
        }
        AreaDirt { words }
    }

    pub fn settings(&self, kind: i32) -> Option<DirtSettings> {
        let k = usize::try_from(kind).ok().filter(|&k| k < 3)?;
        Some(DirtSettings { argb: self.words[k], size: self.words[3 + k] as i32, formula: self.words[6 + k] as u8, function: self.words[9 + k] as i32 })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Dirty {
    pub base: Base,
    /// : the volume (size³ × bytes per pixel); None before Init.
    pub volume: Option<Vec<u8>>,
    /// : 0, 1 or 2 (dirty, dirty2, dirty3): which of the area's settings.
    pub kind: i32,
    /// : the formula byte.
    pub formula: u8,
    /// : 0.0.
    pub level: f32,
}

impl Dirty {
    pub fn new(kind: i32) -> Dirty {
        Dirty { base: Base::default(), volume: None, kind, formula: 0, level: 0.0 }
    }

    /// DirtyTextureController's Init: `dirt` is the area's settings for this kind
    /// (None without a module).
    pub fn init(&mut self, tex: &mut dyn Texture, rand: &mut dyn Rand, dirt: Option<DirtSettings>) {
        match dirt.filter(|d| d.size != 0) {
            Some(d) => self.generate(tex, rand, d.argb, d.size, d.formula, d.function),
            None => self.generate(tex, rand, 0, 0x10, 0, 0),
        }
    }

    pub fn init_from_area(&mut self, tex: &mut dyn Texture, rand: &mut dyn Rand, area: Option<&AreaDirt>) {
        let dirt = area.and_then(|a| a.settings(self.kind));
        self.init(tex, rand, dirt);
    }

    /// The arguments hands the generator: (colour, size, formula word's low
    /// byte, function).
    pub fn init_arguments(kind: i32, area: Option<&AreaDirt>) -> (u32, i32, u8, i32) {
        match area.and_then(|a| a.settings(kind)).filter(|d| d.size != 0) {
            Some(d) => (d.argb, d.size, d.formula, d.function),
            None => (0, 0x10, 0, 0),
        }
    }

    pub fn generate(&mut self, tex: &mut dyn Texture, rand: &mut dyn Rand, argb: u32, size: i32, formula: u8, function: i32) {
        let bpp = tex.bytes_per_pixel();
        self.level = 0.0;
        self.formula = formula;
        let plane = size.wrapping_mul(size).max(0) as usize;
        let mut a = vec![0u8; plane];
        let mut b = vec![0u8; plane];
        let mut c = vec![0u8; plane];
        let mut volume = vec![0u8; (size.wrapping_mul(size).wrapping_mul(size).wrapping_mul(bpp)).max(0) as usize];
        tex.set_depth(size);
        tex.set_height(size);
        tex.set_width(size);
        let width = tex.width();
        let height = tex.height();
        let alpha = (argb as i32) >> 24;
        let red = ((argb as i32) >> 16) & 0xff;
        let green = ((argb as i32) >> 8) & 0xff;
        let blue = (argb as i32) & 0xff;
        let depth = tex.height();
        tex.set_depth(depth);
        let top = red.max(green).max(blue);
        if function == 1 {
            noise_image(tex, &mut a, top, rand);
            noise_image(tex, &mut b, top, rand);
            noise_image(tex, &mut c, top, rand);
        }
        let mut at = 0usize;
        for z in 0..height {
            for y in 0..width {
                for x in 0..width {
                    let v: i32 = if function == 1 {
                        let p = |img: &[u8], i: i32| img.get(i as usize).copied().unwrap_or(0) as i32;
                        p(&a, height * z + y) + p(&b, height * z + x) + p(&c, width * y + x)
                    } else {
                        rand.rand() & 0xff
                    };
                    let m = |d: i32| if d == 0 { 0u8 } else { v.wrapping_rem(d) as u8 };
                    for (k, value) in [(3, m(alpha)), (0, m(red)), (1, m(green)), (2, m(blue))] {
                        if let Some(p) = volume.get_mut(at + k) {
                            *p = value;
                        }
                    }
                    at += 4;
                }
            }
        }
        tex.rebuild(0, Some(&volume));
        self.volume = Some(volume);
    }

    /// (the Control slot): only notes the frame.
    pub fn control(&mut self, g: &Globals) {
        if self.base.frame != g.frame && self.volume.is_some() {
            self.base.frame = g.frame;
        }
    }
}

pub fn noise_image(tex: &mut dyn Texture, image: &mut [u8], top: i32, rand: &mut dyn Rand) {
    tex.width();
    let n = tex.height();
    let count = octave_count(n);
    let mut size = 4;
    let mut amplitude = 1.0f32;
    let mut octaves = Vec::with_capacity(count as usize);
    for _ in 0..count {
        octaves.push(build_octave_mod(size, amplitude, top, 0, rand));
        size <<= 1;
        amplitude = (w(amplitude) * 0.5) as f32;
    }
    for r in 0..n {
        for c in 0..n {
            if let Some(p) = image.get_mut((r * n + c) as usize) {
                *p = pixel(&octaves, r, c, 4, n);
            }
        }
    }
}

#[cfg(test)]
mod area_tests {
    use super::*;

    #[test]
    fn the_init_reads_its_kinds_words_and_defaults_without_a_size() {
        let layers = [
            tsl_world::area::Dirt { argb: 0x1122_3344, size: 8, formula: 0x101, func: 1 },
            tsl_world::area::Dirt { argb: 5, size: 0, formula: 1, func: 0 },
            tsl_world::area::Dirt { argb: 6, size: 32, formula: 2, func: 0 },
        ];
        let area = AreaDirt::from_layers(&layers);
        // The formula word's low byte.
        assert_eq!(Dirty::init_arguments(0, Some(&area)), (0x1122_3344, 8, 1, 1));
        // A size of 0: the default.
        assert_eq!(Dirty::init_arguments(1, Some(&area)), (0, 0x10, 0, 0));
        assert_eq!(Dirty::init_arguments(2, Some(&area)), (6, 32, 2, 0));
        // No module.
        assert_eq!(Dirty::init_arguments(0, None), (0, 0x10, 0, 0));
    }
}
