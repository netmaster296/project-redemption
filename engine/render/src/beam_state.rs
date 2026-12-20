use crate::soft_shadows::{SoftHost, gl};

pub const BLEND_TABLE: [u32; 4] = [0x302, 0x303, 1, 0];
/// GLRender's capability table entry 5: GL_LIGHTING.
pub const CAP_LIGHTING: u32 = 2896;
/// glColorMask and glColor4fv (the imports).
pub const GL_COLOR_MASK: u32 = 0x0098_63a4;
pub const GL_COLOR4FV: u32 = 0x0098_63ac;

/// The globals reads and the block Homogenize writes (each field names its address; floats as bits).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BeamGlobals {
    /// : the colour's three floats (white in the image).
    pub colour: [u32; 3],
    /// : the alpha (0.2 in the image).
    pub alpha: u32,
    /// : the stencil shadows are on (glStencilMask(0) then).
    pub stencil: u32,
    /// The static block Homogenize fills (aur_math.rs `HOMOGENIZE_BLOCK`).
    pub block: [u32; 4],
}

impl BeamGlobals {
    /// The image's values: white, 0.2, static 1, the block empty.
    pub fn image() -> BeamGlobals {
        BeamGlobals { colour: [1f32.to_bits(); 3], alpha: 0.2f32.to_bits(), stencil: 1, block: [0; 4] }
    }
}

pub fn beam_globals_update(h: &mut impl SoftHost, g: &mut BeamGlobals) {
    h.call(gl::BLEND_FUNC, &[BLEND_TABLE[0], BLEND_TABLE[2]]);
    h.call(GL_COLOR_MASK, &[1, 1, 1, 1]);
    h.call(gl::DISABLE, &[CAP_LIGHTING]);
    g.block = crate::aur_math::homogenize_bits(g.colour, g.alpha);
    h.call(GL_COLOR4FV, &g.block);
    if g.stencil != 0 {
        h.call(gl::STENCIL_MASK, &[0]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Log(Vec<(u32, Vec<u32>)>);

    impl SoftHost for Log {
        fn call(&mut self, f: u32, args: &[u32]) -> u32 {
            self.0.push((f, args.to_vec()));
            0
        }
        fn generate(&mut self, _: u32, _: u32) -> u32 {
            unreachable!()
        }
        fn get_integer(&mut self, _: u32) -> u32 {
            unreachable!()
        }
        fn text(&mut self, _: u32, _: &[u32], _: &str) {
            unreachable!()
        }
    }

    #[test]
    fn the_beam_state_is_the_expected() {
        let mut log = Log::default();
        let mut g = BeamGlobals::image();
        beam_globals_update(&mut log, &mut g);
        let colour = crate::projections::BEAM_COLOUR.map(f32::to_bits);
        assert_eq!(
            log.0,
            [
                (gl::BLEND_FUNC, vec![0x302, 1]),
                (GL_COLOR_MASK, vec![1, 1, 1, 1]),
                (gl::DISABLE, vec![0x0b50]),
                (GL_COLOR4FV, colour.to_vec()),
                (gl::STENCIL_MASK, vec![0]),
            ]
        );
        assert_eq!(g.block, colour);
        // Without the stencil flag no glStencilMask; a signalling alpha is quieted, the colour's NaNs kept as they are.
        let mut log = Log::default();
        let mut g = BeamGlobals { colour: [0x7f80_0001, 0xffc0_0000, 0], alpha: 0x7f80_0002, stencil: 0, block: [9; 4] };
        beam_globals_update(&mut log, &mut g);
        assert_eq!(log.0.len(), 4);
        assert_eq!(g.block, [0x7f80_0001, 0xffc0_0000, 0, 0x7fc0_0002]);
    }
}
