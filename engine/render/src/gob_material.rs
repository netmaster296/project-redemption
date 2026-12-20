//! A Gob's colour shift, alpha and illumination, as DynamicPartCalculateMaterial
//! applies them to each of the Gob's mesh parts ("Fidelity wave 2c: shadows
//! the glass...", the Gob entry, and "The scene state").
//!
//! - **The draw**: the part's material diffuse
//! its self-illumination (or a decal's (1, 1, 1)) and its alpha go through
//! DynamicPartCalculateMaterial, then env[93] = self-illumination + ambient x the scene's
//! ambient, env[94] = diffuse and alpha. Which draw path the part takes is
//! decided by the part's own alpha, not this one.

/// The Gob's fields DynamicPartCalculateMaterial reads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GobMaterial {
    /// a WORD tested for non-zero.
    pub shift: u16,
    /// a WORD tested for non-zero.
    pub illuminate: u16,
    pub colour: [f32; 3],
    pub alpha: f32,
    pub fade: f32,
    pub illumination: [f32; 3],
}

impl GobMaterial {
    pub const NEW: GobMaterial = GobMaterial { shift: 0, illuminate: 0, colour: [1.0; 3], alpha: 1.0, fade: 1.0, illumination: [0.0; 3] };

    /// DynamicPartCalculateMaterial on a part's diffuse, self-illumination and alpha
    /// `door` is the Gob's model classification & 8 (the model flag the fade
    /// asks about). Each product and sum is a float store in the engine (`fmul`/`fadd` of two
    /// floats, `fstp` to a float), so single precision gives the same bits.
    pub fn apply(&self, door: bool, diffuse: &mut [f32; 3], self_illum: &mut [f32; 3], alpha: &mut f32) {
        if self.shift != 0 {
            *alpha *= self.alpha;
            *diffuse = [self.colour[0] * diffuse[0], self.colour[1] * diffuse[1], self.colour[2] * diffuse[2]];
        }
        if door {
            *alpha *= self.fade;
        }
        if self.illuminate != 0 {
            *self_illum = [self.illumination[0] + self_illum[0], self.illumination[1] + self_illum[1], self.illumination[2] + self_illum[2]];
        }
    }

    /// Whether drawing with it changes nothing (Gob::Gob's values, or flags off with the alpha
    /// and the fade at 1).
    pub fn is_plain(&self) -> bool {
        self.shift == 0 && self.illuminate == 0 && self.fade == 1.0
    }
}

impl Default for GobMaterial {
    fn default() -> GobMaterial {
        GobMaterial::NEW
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh Gob changes nothing, a door's fade included (it stays 1).
    #[test]
    fn a_new_gob_changes_nothing() {
        let (mut d, mut s, mut a) = ([0.8, 0.6, 0.4], [0.1, 0.2, 0.3], 0.75);
        GobMaterial::NEW.apply(true, &mut d, &mut s, &mut a);
        assert_eq!((d, s, a), ([0.8, 0.6, 0.4], [0.1, 0.2, 0.3], 0.75));
        assert!(GobMaterial::NEW.is_plain());
    }

    #[test]
    fn dynamic_part_calculate_material_s_steps() {
        let m = GobMaterial { shift: 1, illuminate: 1, colour: [1.0, 0.3, 0.1], alpha: 0.4, fade: 0.25, illumination: [0.7, 0.0, 0.05] };
        let (mut d, mut s, mut a) = ([0.588f32, 0.588, 0.588], [0.1f32, 0.2, 0.3], 0.9f32);
        m.apply(false, &mut d, &mut s, &mut a);
        assert_eq!(a.to_bits(), (0.9f32 * 0.4f32).to_bits());
        assert_eq!(d.map(f32::to_bits), [1.0f32 * 0.588, 0.3f32 * 0.588, 0.1f32 * 0.588].map(f32::to_bits));
        assert_eq!(s.map(f32::to_bits), [0.7f32 + 0.1, 0.2, 0.05f32 + 0.3].map(f32::to_bits));
        // The same on a door: the fade after the shift's alpha.
        let (mut d, mut s, mut a) = ([0.5f32; 3], [0.0f32; 3], 1.0f32);
        m.apply(true, &mut d, &mut s, &mut a);
        assert_eq!(a.to_bits(), ((1.0f32 * 0.4f32) * 0.25f32).to_bits());
        // Flags off: the colour and the illumination are ignored, the door's fade is not.
        let off = GobMaterial { shift: 0, illuminate: 0, ..m };
        let (mut d, mut s, mut a) = ([0.5f32; 3], [0.2f32; 3], 1.0f32);
        off.apply(true, &mut d, &mut s, &mut a);
        assert_eq!((d, s, a), ([0.5; 3], [0.2; 3], 0.25));
        assert!(!off.is_plain());
        // RefreshHilite with no highlight: shift white at the stored alpha, illumination zero,
        // both flags set: the alpha alone changes.
        let unlit = GobMaterial { shift: 1, illuminate: 1, colour: [1.0; 3], alpha: 0.5, fade: 1.0, illumination: [0.0; 3] };
        let (mut d, mut s, mut a) = ([0.5f32; 3], [0.2f32; 3], 1.0f32);
        unlit.apply(false, &mut d, &mut s, &mut a);
        assert_eq!((d, s, a), ([0.5; 3], [0.2; 3], 0.5));
    }
}
