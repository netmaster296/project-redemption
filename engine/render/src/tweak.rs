//! The tint colours of doors and placeables (UseTweakColor / TweakColor), as the game applies
//! them.
//!
//! Drawing then binds a different fragment program for the Gob's parts, where the draw path
//! allows it (which paths: [`TintMode::for_draw`]). The tint is an offset on the light, not a
//! multiplier: `rgb = tex * (clamp(v0) + 2 * tint - 1)` (the shader implements it).

use tsl_world::loc::{Loc, Talk};

use crate::resources::Resources;

/// UseTweakColor's colour as the client unpacks it: `byte / 255.0` divided in double
/// precision (the C runtime leaves the x87 at 53 bits), stored as f32.
pub fn unpack(packed: u32) -> [f32; 3] {
    let channel = |shift: u32| (((packed >> shift) & 0xff) as f64 / 255.0) as f32;
    [channel(0), channel(8), channel(16)]
}

/// extra offset by the placeable's name: `strstr(name, "Chemical")` adds 0.16
/// to all three channels, then `strstr(name, "Plasteel")` adds 0.1 (case-sensitive; both can
/// apply; no clamp). The constants are the f32 values 0.16f and 0.1f as doubles
/// each sum is rounded to f32 on the store.
pub fn name_offset(colour: [f32; 3], name: &[u8]) -> [f32; 3] {
    let mut colour = colour;
    if contains(name, b"Chemical") {
        colour = colour.map(|c| (c as f64 + 0.16f32 as f64) as f32);
    }
    if contains(name, b"Plasteel") {
        colour = colour.map(|c| (c as f64 + 0.1f32 as f64) as f32);
    }
    colour
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    // strstr stops at the first NUL.
    let end = haystack.iter().position(|b| *b == 0).unwrap_or(haystack.len());
    haystack[..end].windows(needle.len()).any(|w| w == needle)
}

/// A door's tint: the colour as unpacked.
pub fn door_colour(use_tweak: u8, packed: u32) -> Option<[f32; 3]> {
    (use_tweak != 0).then(|| unpack(packed))
}

/// A placeable's tint: the colour, plus the name offsets.
pub fn placeable_colour(use_tweak: u8, packed: u32, name: &[u8]) -> Option<[f32; 3]> {
    (use_tweak != 0).then(|| name_offset(unpack(packed), name))
}

struct TlkText<'a>(&'a Resources);

impl Talk for TlkText<'_> {
    fn fetch(&self, strref: u32, _: u8) -> Vec<u8> {
        if strref == u32::MAX { Vec::new() } else { self.0.talk_text(strref).into_bytes() }
    }
}

/// The name the client holds (CSWCObject, read from the add message by
/// ReadCExoLocStringClient): the English string of the placeable's LocName, or its strref's
/// dialog.tlk text. (The server-side writer was not read; LocName at CSWSPlaceable is
/// the name the loader fills.)
pub fn display_name(res: &Resources, loc: &Loc) -> Vec<u8> {
    loc.clone().get_string(0, 0, &TlkText(res))
}

/// Which fragment program a tinted part draws with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TintMode {
    /// No tint program: lightmapped parts, path 6 (bump map fallback), environment map plus
    /// lightmap.
    None,
    /// Mode 0x4e (RenderFlatVP): `rgb = tex * (v0 + 2t - 1)`, alpha = tex.a.
    Flat,
    /// Mode 0x4f (RenderEnvironmentMapped): `rgb = lerp(env, tex * (v0 + 2t - 1), tex.a)`,
    /// alpha = 1.
    Environment,
}

impl TintMode {
    /// The draw path picks decides whether a Gob's tint is used: a part with alpha
    /// below 1 always takes path 1 (RenderFlatVP, tinted); otherwise lightmap and environment
    /// map together (RenderEMLMVP) and a lightmap alone (RenderLightmappedVP) do not look at the
    /// tint, an environment map alone (RenderEnvironmentMappedVP) uses mode 0x4f, the bump map
    /// fallback (path 6) does not, and everything else is RenderFlatVP.
    pub fn for_draw(alpha: f32, lightmap: bool, envmap: bool, bump_fallback: bool) -> TintMode {
        if alpha < 1.0 {
            return TintMode::Flat;
        }
        match (lightmap, envmap) {
            (true, _) => TintMode::None,
            (false, true) => TintMode::Environment,
            (false, false) if bump_fallback => TintMode::None,
            (false, false) => TintMode::Flat,
        }
    }

    /// The value the shader reads (draw.tint.w).
    pub fn code(self) -> f32 {
        match self {
            TintMode::None => 0.0,
            TintMode::Flat => 1.0,
            TintMode::Environment => 2.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reference of the fragment program text:
    /// `MAD temp1, c1, 2, -1; ADD r1.rgb, v0, temp1; MUL r0.rgb, r0, r1`.
    fn flat(tex: [f32; 3], v0: [f32; 3], tint: [f32; 3]) -> [f32; 3] {
        std::array::from_fn(|i| (tex[i] * (v0[i].clamp(0.0, 1.0) + (tint[i] * 2.0 - 1.0))).clamp(0.0, 1.0))
    }

    #[test]
    fn the_colour_bytes_are_red_green_blue_from_the_low_byte() {
        // Door List[13] of 151HAR: TweakColor 3158319 = 0x30312F.
        let c = unpack(0x30312F);
        assert_eq!(c[0].to_bits(), (0x2F as f32 / 255.0).to_bits());
        assert_eq!(c[1].to_bits(), (0x31 as f32 / 255.0).to_bits());
        assert_eq!(c[2].to_bits(), (0x30 as f32 / 255.0).to_bits());
        assert!(c[0] < c[1] && c[1] > c[2]);
    }

    #[test]
    fn the_doors_dark_ratio_is_what_the_game_showed() {
        // Measured on the 151HAR door's pixels (game / redemption with no tint): 0.365, 0.383
        // 0.374; the program with v0 clamped to 1 predicts 1 + (2t - 1) per channel.
        let out = flat([1.0; 3], [1.0; 3], unpack(0x30312F));
        let expected = [0.369, 0.384, 0.376];
        for i in 0..3 {
            assert!((out[i] - expected[i]).abs() < 0.0015, "{out:?}");
        }
    }

    #[test]
    fn the_tint_is_an_offset_not_a_multiplier() {
        // A neutral 0.5 tint changes nothing; a multiply by 0.5 would halve the light.
        let neutral = flat([0.8; 3], [0.6; 3], [0.5; 3]);
        assert!(neutral.iter().all(|v| (v - 0.48).abs() < 1e-6), "{neutral:?}");
        // Tint 0 subtracts a whole unit: black whatever the light.
        assert_eq!(flat([1.0; 3], [1.0; 3], [0.0; 3]), [0.0; 3]);
        // Tint 1 adds one: the texture shows at full strength in any light, clamped at 1.
        assert_eq!(flat([0.5; 3], [0.0; 3], [1.0; 3]), [0.5; 3]);
    }

    #[test]
    fn the_light_is_clamped_before_the_offset() {
        // v0 is the clamped vertex colour: 3.0 of light counts as 1.
        let a = flat([1.0; 3], [3.0; 3], [0.25; 3]);
        let b = flat([1.0; 3], [1.0; 3], [0.25; 3]);
        assert_eq!(a, b);
        assert_eq!(a, [0.5; 3]);
    }

    #[test]
    fn chemical_and_plasteel_offsets() {
        let base = unpack(0x30312F);
        let chem = name_offset(base, b"Chemical Container");
        for i in 0..3 {
            assert_eq!(chem[i].to_bits(), ((base[i] as f64 + 0.16f32 as f64) as f32).to_bits());
        }
        let plast = name_offset(base, b"Plasteel Crate");
        for i in 0..3 {
            assert_eq!(plast[i].to_bits(), ((base[i] as f64 + 0.1f32 as f64) as f32).to_bits());
        }
        // Both, in that order.
        let both = name_offset(base, b"Chemical Plasteel");
        for i in 0..3 {
            let step = (base[i] as f64 + 0.16f32 as f64) as f32;
            assert_eq!(both[i].to_bits(), ((step as f64 + 0.1f32 as f64) as f32).to_bits());
        }
        // strstr is case-sensitive and stops at a NUL; no clamp above 1.
        assert_eq!(name_offset(base, b"chemical"), base);
        assert_eq!(name_offset(base, b"Che\0mical Chemical"), base);
        assert!(name_offset([1.0; 3], b"Chemical")[0] > 1.15);
    }

    #[test]
    fn the_flag_gates_the_tint() {
        assert_eq!(door_colour(0, 0x30312F), None);
        assert!(door_colour(1, 0x30312F).is_some());
        // Doors take no name offsets.
        assert_eq!(door_colour(1, 0x30312F), Some(unpack(0x30312F)));
        assert_eq!(placeable_colour(0, 0x30312F, b"Chemical"), None);
        assert_eq!(placeable_colour(1, 0x30312F, b"Chemical"), Some(name_offset(unpack(0x30312F), b"Chemical")));
    }

    #[test]
    fn the_draw_path_decides() {
        use TintMode::*;
        assert_eq!(TintMode::for_draw(1.0, false, false, false), Flat);
        assert_eq!(TintMode::for_draw(1.0, true, false, false), None);
        assert_eq!(TintMode::for_draw(1.0, true, true, false), None);
        assert_eq!(TintMode::for_draw(1.0, false, true, false), Environment);
        assert_eq!(TintMode::for_draw(1.0, false, false, true), None);
        // Alpha below 1 forces path 1 whatever else the mesh has.
        assert_eq!(TintMode::for_draw(0.5, true, true, false), Flat);
        assert_eq!(TintMode::for_draw(0.99, false, true, false), Flat);
    }
}
