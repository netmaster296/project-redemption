/// The calls the setters make out of themselves.
pub trait RenderOptionCalls {
    fn init_extensions(&mut self);
    fn swap_control(&mut self) -> bool;
    fn swap_interval(&mut self, interval: u32);
}

/// GLRender's table entry : the WGL_EXT_swap_control bit of the extension mask.
pub const SWAP_CONTROL_BIT: u32 = 0x1000_0000;
/// static value: the anisotropy ceiling before InitExtensions asks the driver.
pub const MAX_ANISOTROPY_STATIC: f32 = 16.0;
/// static value.
pub const PACKED_COLOUR_STATIC: u32 = 0x7f00_0000;

/// The globals, as the engine holds them (the comments name each address).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderOptions {
    /// : creature shadows.
    pub shadows: u32,
    /// : grass.
    pub grass: u32,
    /// : soft shadows.
    pub soft_shadows: u32,
    /// : AllowSoftShadows (AurATISoftShadowsAvailable's first test).
    pub allow_soft_shadows: u32,
    pub frame_buffer: u32,
    pub anisotropy: u32,
    pub anisotropy_returned: u32,
    /// : the anisotropy ceiling.
    pub max_anisotropy: f32,
    /// : V-Sync (CAurInternalGL::Initialize hands it to wglSwapIntervalEXT at start-up).
    pub vsync: u8,
    pub packed_colour: u32,
    pub motion_blur: u8,
}

impl Default for RenderOptions {
    /// the game's statics (see the module's notes).
    fn default() -> RenderOptions {
        RenderOptions {
            shadows: 1,
            grass: 1,
            soft_shadows: 1,
            allow_soft_shadows: 1,
            frame_buffer: 1,
            anisotropy: 1,
            anisotropy_returned: 0,
            max_anisotropy: MAX_ANISOTROPY_STATIC,
            vsync: 1,
            packed_colour: PACKED_COLOUR_STATIC,
            motion_blur: 0,
        }
    }
}

/// `fistp qword` with the rounding control set to truncate (`or 0xc00`): the integer, or the x87's
/// integer indefinite for a NaN or a value outside the 64-bit range.
pub fn fistp_truncate_i64(x: f64) -> i64 {
    if x.is_nan() || x >= 9_223_372_036_854_775_808.0 || x < -9_223_372_036_854_775_808.0 { i64::MIN } else { x.trunc() as i64 }
}

pub fn ftol2_sse2(x: f64) -> i32 {
    if x.is_nan() || x >= 2_147_483_648.0 || x <= -2_147_483_649.0 { i32::MIN } else { x.trunc() as i32 }
}

pub const REFERENCE_MASK: u32 = 0x7e7e_c177;

impl RenderOptions {
    pub fn from_ini(ini: Option<&str>) -> RenderOptions {
        struct Load<'a> {
            text: &'a str,
            r: RenderOptions,
        }
        impl crate::options_setters::LoadCalls for Load<'_> {
            fn read(&mut self, section: &str, key: &str) -> Option<Vec<u8>> {
                crate::event_table::IniText::value(self.text, section, key).map(String::into_bytes)
            }
            fn set_defaults(&mut self) {}
            fn set_auto_level_up(&mut self, _: u32) {}
            fn small_fonts(&mut self, _: u32) {}
            fn shadows(&mut self, v: u32) {
                if v == 0 { self.r.render_opt_step_03() } else { self.r.render_opt_step_02() }
            }
            fn allow_soft_shadows(&mut self) {
                self.r.render_opt_step_17();
            }
            fn soft_shadows(&mut self, v: u32) {
                if v == 0 { self.r.render_opt_step_07() } else { self.r.render_opt_step_06() }
            }
            fn grass(&mut self, v: u32) {
                if v == 0 { self.r.render_opt_step_05() } else { self.r.render_opt_step_04() }
            }
            fn texture_quality(&mut self, _: u32) {}
            fn anti_aliasing(&mut self, _: u32) {}
            fn frame_buffer(&mut self, v: u32) {
                if v == 0 { self.r.render_opt_step_09() } else { self.r.render_opt_step_08() }
            }
            fn anisotropy(&mut self, v: u32) {
                self.r.render_opt_step_11(v);
            }
            fn vsync(&mut self, _: u32) {}
            fn sound_volumes(&mut self) {}
            fn camera_number(&mut self, _: usize, _: f32) {}
        }
        let Some(text) = ini else { return RenderOptions::default() };
        let mut load = Load { text, r: RenderOptions::default() };
        let (mut fields, mut extra) = (crate::options_save::Fields::default(), crate::options_setters::Extra::default());
        crate::options_setters::load_options(&mut fields, &mut extra, &mut load, true);
        load.r
    }

    /// Whether Scene::virtual method runs the soft shadows on the reference card (soft_shadows.rs `drawn`: the option
    /// AurNV2xLevelShadersAvailable 1, AurSoftShadowsAvailable 0, AurATISoftShadowsAvailable from AllowSoftShadows and
    /// the card's mask, the static byte 1).
    pub fn soft_shadows_drawn(&self) -> bool {
        crate::soft_shadows::drawn(self.soft_shadows, || true, || false, || crate::soft_shadows::ati_available(self.allow_soft_shadows, REFERENCE_MASK), 1)
    }

    /// : GLRender::InitExtensions.
    pub fn render_opt_step_01(&mut self, c: &mut impl RenderOptionCalls) {
        c.init_extensions();
    }

    /// : shadows on.
    pub fn render_opt_step_02(&mut self) {
        self.shadows = 1;
    }

    pub fn render_opt_step_03(&mut self) {
        self.shadows = 0;
        self.render_opt_step_07();
    }

    /// : grass on.
    pub fn render_opt_step_04(&mut self) {
        self.grass = 1;
    }

    /// : grass off.
    pub fn render_opt_step_05(&mut self) {
        self.grass = 0;
    }

    pub fn render_opt_step_06(&mut self) {
        self.soft_shadows = 1;
        self.render_opt_step_02();
    }

    /// : soft shadows off.
    pub fn render_opt_step_07(&mut self) {
        self.soft_shadows = 0;
    }

    /// : the frame-buffer effects on.
    pub fn render_opt_step_08(&mut self) {
        self.frame_buffer = 1;
    }

    /// : the frame-buffer effects off.
    pub fn render_opt_step_09(&mut self) {
        self.frame_buffer = 0;
    }

    pub fn render_opt_step_10(&self) -> i32 {
        ftol2_sse2(f64::from(self.render_opt_step_16()))
    }

    pub fn render_opt_step_11(&mut self, level: u32) -> u32 {
        self.render_opt_step_15(level);
        self.anisotropy_returned
    }

    /// : `fild` the level (exact, signed), `fld` the ceiling, `fcompp`; unless the ceiling is below
    /// the level (or the compare is unordered: C0 is set then too), both globals take the level. Answers whether
    /// they did.
    pub fn render_opt_step_15(&mut self, level: u32) -> bool {
        let fits = f64::from(level as i32) <= f64::from(self.max_anisotropy);
        if fits {
            self.anisotropy = level;
            self.anisotropy_returned = level;
        }
        fits
    }

    /// : the ceiling (returned in return value).
    pub fn render_opt_step_16(&self) -> f32 {
        self.max_anisotropy
    }

    /// (the byte argument): with WGL_EXT_swap_control, wglSwapIntervalEXT(byte!= 0) and the byte
    /// stored; without it nothing.
    pub fn render_opt_step_12(&mut self, c: &mut impl RenderOptionCalls, on: u8) {
        if c.swap_control() {
            c.swap_interval(u32::from(on != 0));
            self.vsync = on;
        }
    }

    /// (four floats): each times 255.0 (a double) and stored by `fistp qword` with the truncating
    /// control word, the low dwords packed `r | g << 8 | b << 16 | a << 24` without masking (a value past 255 or
    /// below 0 spills into the next bytes).
    pub fn render_opt_step_13(&mut self, r: f32, g: f32, b: f32, a: f32) {
        let k = |v: f32| fistp_truncate_i64(f64::from(v) * 255.0) as u32;
        self.packed_colour = k(r) | k(g) << 8 | k(b) << 16 | k(a) << 24;
    }

    /// : the motion blur byte.
    pub fn render_opt_step_14(&self) -> u8 {
        self.motion_blur
    }

    /// (LoadOptions with AllowSoftShadows=1): AllowSoftShadows on, soft shadows off.
    pub fn render_opt_step_17(&mut self) {
        self.allow_soft_shadows = 1;
        self.soft_shadows = 0;
    }

    /// : whether the extension mask holds WGL_EXT_swap_control.
    pub fn swap_control_in(mask: u32) -> bool {
        mask & SWAP_CONTROL_BIT == SWAP_CONTROL_BIT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Calls {
        log: Vec<String>,
        swap: bool,
    }

    impl RenderOptionCalls for Calls {
        fn init_extensions(&mut self) {
            self.log.push("InitExtensions".into());
        }
        fn swap_control(&mut self) -> bool {
            self.log.push("4844e0".into());
            self.swap
        }
        fn swap_interval(&mut self, interval: u32) {
            self.log.push(format!("wglSwapIntervalEXT {interval}"));
        }
    }

    /// The statics from the image (python -I tools/peek.py 9f5d30 9f5d34 9f5da8 9f60f4 9f4e74 9f48f4 9f48f8:b
    /// 9f4920:f32 9f5f58): 1, 1, 1, 1, 1, 1, 1, 16.0, 0x7f000000; and past the raw.data.
    #[test]
    fn the_statics_match_expected() {
        let o = RenderOptions::default();
        assert_eq!((o.shadows, o.grass, o.soft_shadows, o.allow_soft_shadows, o.frame_buffer, o.anisotropy, o.vsync), (1, 1, 1, 1, 1, 1, 1));
        assert_eq!((o.anisotropy_returned, o.motion_blur), (0, 0));
        assert_eq!(o.max_anisotropy.to_bits(), 16.0f32.to_bits());
        assert_eq!(o.packed_colour, 0x7f00_0000);
    }

    #[test]
    fn the_switches_store_and_chain() {
        let mut o = RenderOptions::default();
        o.render_opt_step_03();
        assert_eq!((o.shadows, o.soft_shadows), (0, 0));
        o.render_opt_step_06();
        assert_eq!((o.shadows, o.soft_shadows), (1, 1));
        o.render_opt_step_07();
        assert_eq!((o.shadows, o.soft_shadows), (1, 0));
        o.render_opt_step_05();
        assert_eq!(o.grass, 0);
        o.render_opt_step_04();
        assert_eq!(o.grass, 1);
        o.render_opt_step_09();
        assert_eq!(o.frame_buffer, 0);
        o.render_opt_step_08();
        assert_eq!(o.frame_buffer, 1);
        o.soft_shadows = 1;
        o.allow_soft_shadows = 0;
        o.render_opt_step_17();
        assert_eq!((o.allow_soft_shadows, o.soft_shadows), (1, 0));
        let mut c = Calls::default();
        o.render_opt_step_01(&mut c);
        assert_eq!(c.log, ["InitExtensions"]);
    }

    /// : `fild` keeps the level exact (16777217 is above a ceiling of 16777216.0, which a float
    /// conversion would round onto it), a negative level fits, a NaN ceiling stores nothing.
    #[test]
    fn the_anisotropy_stores_only_up_to_the_ceiling() {
        let mut o = RenderOptions::default();
        assert_eq!(o.render_opt_step_11(16), 16);
        assert_eq!((o.anisotropy, o.anisotropy_returned), (16, 16));
        // Above 16: nothing stored, the old value returned.
        assert_eq!(o.render_opt_step_11(17), 16);
        assert!(!o.render_opt_step_15(u32::MAX >> 1));
        assert_eq!(o.anisotropy, 16);
        // 0xffffffff is -1 to fild: it fits.
        assert!(o.render_opt_step_15(u32::MAX));
        assert_eq!(o.anisotropy, u32::MAX);
        o.max_anisotropy = 16_777_216.0;
        assert!(!o.render_opt_step_15(16_777_217));
        assert!(o.render_opt_step_15(16_777_216));
        o.max_anisotropy = f32::NAN;
        assert!(!o.render_opt_step_15(0));
        assert_eq!(o.anisotropy, 16_777_216);
        // : the ceiling truncated (cvttsd2si), the indefinite for a NaN or out of range.
        for (max, want) in [(16.0f32, 16), (16.9, 16), (-1.5, -1), (0.0, 0), (f32::NAN, i32::MIN), (3.0e9, i32::MIN), (-3.0e9, i32::MIN)] {
            o.max_anisotropy = max;
            assert_eq!(o.render_opt_step_10(), want, "{max}");
            assert_eq!(o.render_opt_step_16().to_bits(), max.to_bits());
        }
    }

    /// : nothing without the swap-control extension; with it the interval 0 or 1 and the whole byte.
    #[test]
    fn vsync_needs_the_swap_control_extension() {
        let mut o = RenderOptions::default();
        let mut c = Calls::default();
        o.render_opt_step_12(&mut c, 0);
        assert_eq!((o.vsync, c.log.clone()), (1, vec!["4844e0".to_string()]));
        let mut c = Calls { swap: true, ..Calls::default() };
        o.render_opt_step_12(&mut c, 0);
        o.render_opt_step_12(&mut c, 7);
        assert_eq!(c.log, ["4844e0", "wglSwapIntervalEXT 0", "4844e0", "wglSwapIntervalEXT 1"]);
        assert_eq!(o.vsync, 7);
        assert!(RenderOptions::swap_control_in(0x7e7e_c177), "the reference card's mask (livebatch NV1)");
        assert!(!RenderOptions::swap_control_in(0x0fff_ffff));
    }

    /// : `or 0xc00` on the control word before each fistp: truncation, not rounding (0.5 x 255 = 127.5
    /// gives 127, a rounding fistp 128); no masking, so -0.5 (-127, 0xffffff81) floods the higher bytes and 2.0
    /// (510) spills one bit into the next; a NaN is the indefinite, whose low dword is 0.
    #[test]
    fn the_colour_packs_truncated_and_unmasked() {
        let mut o = RenderOptions::default();
        o.render_opt_step_13(1.0, 0.5, 0.0, 1.0);
        assert_eq!(o.packed_colour, 0xff00_7fff);
        o.render_opt_step_13(0.999, 0.002, 0.25, 0.0);
        // 254.745 -> 254, 0.51 -> 0, 63.75 -> 63.
        assert_eq!(o.packed_colour, 0x003f_00fe);
        o.render_opt_step_13(0.0, 0.0, 2.0, 0.0);
        assert_eq!(o.packed_colour, 510 << 16);
        o.render_opt_step_13(-0.5, 0.0, 0.0, 0.0);
        assert_eq!(o.packed_colour, 0xffff_ff81);
        o.render_opt_step_13(f32::NAN, 1.0, f32::INFINITY, 0.0);
        assert_eq!(o.packed_colour, 0xff << 8);
        assert_eq!(fistp_truncate_i64(-0.99), 0);
        assert_eq!(fistp_truncate_i64(1e30), i64::MIN);
    }

    /// LoadOptions' keys through the setters: the install's ini (Shadows=1, Soft Shadows=0) has them off; no Soft
    /// Shadows key leaves the static 1 (soft shadows drawn); AllowSoftShadows=1 clears it before Soft Shadows is read
    /// Shadows=0 clears it through.
    #[test]
    fn the_ini_sets_the_globals_through_the_setters() {
        let install = "[Graphics Options]\nV-Sync=1\nAnisotropy=4\nFrame Buffer=1\nAnti Aliasing=4\nSoft Shadows=0\nShadows=1\n";
        let r = RenderOptions::from_ini(Some(install));
        assert_eq!((r.shadows, r.soft_shadows, r.frame_buffer, r.anisotropy), (1, 0, 1, 4));
        assert!(!r.soft_shadows_drawn());
        let r = RenderOptions::from_ini(Some("[Graphics Options]\nShadows=1\n"));
        assert_eq!(r.soft_shadows, 1);
        assert!(r.soft_shadows_drawn());
        assert!(RenderOptions::from_ini(None).soft_shadows_drawn());
        let r = RenderOptions::from_ini(Some("[Graphics Options]\nAllowSoftShadows=1\n"));
        assert_eq!((r.allow_soft_shadows, r.soft_shadows), (1, 0));
        let r = RenderOptions::from_ini(Some("[Graphics Options]\nAllowSoftShadows=1\nSoft Shadows=1\n"));
        assert!(r.soft_shadows_drawn());
        let r = RenderOptions::from_ini(Some("[Graphics Options]\nShadows=0\n"));
        assert_eq!((r.shadows, r.soft_shadows), (0, 0));
        // An anisotropy above the ceiling (16.0) keeps the static 1.
        assert_eq!(RenderOptions::from_ini(Some("[Graphics Options]\nAnisotropy=32\n")).anisotropy, 1);
    }

    #[test]
    fn the_motion_blur_byte_is_read_back() {
        let o = RenderOptions { motion_blur: 0x5a, ..RenderOptions::default() };
        assert_eq!(o.render_opt_step_14(), 0x5a);
    }
}
