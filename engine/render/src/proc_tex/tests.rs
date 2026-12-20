use super::*;

/// A texture as the controllers see it, recording what they hand it.
pub(super) struct Fake {
    pub width: i32,
    pub height: i32,
    pub bpp: i32,
    pub pixels: Option<Vec<u8>>,
    pub grid: (i32, i32),
    pub frames: Vec<i32>,
    pub rebuilds: Vec<(u8, Option<Vec<u8>>)>,
}

impl Fake {
    pub fn new(width: i32, height: i32, bpp: i32) -> Fake {
        Fake { width, height, bpp, pixels: Some(vec![0x7f; (width * height * bpp) as usize]), grid: (1, 1), frames: Vec::new(), rebuilds: Vec::new() }
    }
}

impl Texture for Fake {
    fn width(&mut self) -> i32 {
        self.width
    }
    fn height(&mut self) -> i32 {
        self.height
    }
    fn bytes_per_pixel(&mut self) -> i32 {
        self.bpp
    }
    fn pixels(&mut self) -> Option<&mut [u8]> {
        self.pixels.as_deref_mut()
    }
    fn frames_x(&mut self) -> i32 {
        self.grid.0
    }
    fn frames_y(&mut self) -> i32 {
        self.grid.1
    }
    fn set_frame(&mut self, frame: i32) {
        self.frames.push(frame);
    }
    fn rebuild(&mut self, mipmaps: u8, pixels: Option<&[u8]>) {
        self.rebuilds.push((mipmaps, pixels.map(<[u8]>::to_vec)));
    }
    fn compressed(&mut self) -> u8 {
        0
    }
    fn after_rebuild(&mut self) {}
    fn set_width(&mut self, width: i32) {
        self.width = width;
    }
    fn set_height(&mut self, height: i32) {
        self.height = height;
    }
    fn set_depth(&mut self, _depth: i32) {}
}

#[test]
fn scans_like_sscanf() {
    assert_eq!(scan_f32(" 0.02"), Some(0.02));
    assert_eq!(scan_f32("30.2abc"), Some(30.2));
    assert_eq!(scan_f32("-1e2 x"), Some(-100.0));
    assert_eq!(scan_f32("x"), None);
    assert_eq!(scan_int(" 32 "), Some(32));
    assert_eq!(scan_int("TRUE"), Some(1));
    assert_eq!(scan_int("false"), Some(0));
    assert_eq!(scan_int("1.5"), Some(1));
    assert_eq!(scan_int("zz"), None);
}

/// TextureController's constructor and ParseField: distortangle starts at
/// 1 and the amplitude at 5; channelscaleN on an empty list makes four 1.0s first.
#[test]
fn base_defaults_and_keys() {
    let mut b = Base::default();
    assert_eq!((b.distort, b.distort_angle, b.amplitude, b.speed), (0, 1, 5.0, 1.0));
    b.parse_field("channelscale2", "0.5", None);
    assert_eq!(b.channel_scale, [1.0, 1.0, 0.5, 1.0]);
    b.parse_field("channeltranslate0", "-1", None);
    assert!(b.channel_translate.is_empty(), "a negative value is the 'not given' mark");
    b.parse_field("DistortionAmplitude", "0.2", None);
    b.parse_field("distort", "2", None);
    assert_eq!((b.amplitude, b.distort), (0.2, 2));
}

/// plc_water01b's TXI (swpc_tex_tpa): proceduretype water, its channel lists, distort 2, speed 4;
/// the arturo keys go to no field of the water controller.
#[test]
fn water_from_the_install_txi() {
    let text = "isbumpmap 1\nbumpmapscaling 1\nproceduretype water\nchannelscale 4\n0.2\n0.2\n0.2\n30.2\nchanneltranslate 4\n0.5\n0.7\n0.6\n0.5\ndistort 2\narturowidth 15\narturoheight 15\ndistortionamplitude 1\nspeed 4\ndefaultheight 14\ndefaultwidth 32\n";
    let Some(Controller::Water(w)) = Controller::from_txi(text) else { panic!("water") };
    assert_eq!(w.base.channel_scale, [0.2, 0.2, 0.2, 30.2]);
    assert_eq!(w.base.channel_translate, [0.5, 0.7, 0.6, 0.5]);
    assert_eq!((w.base.distort, w.base.amplitude, w.base.speed), (2, 1.0, 4.0));
    assert_eq!((w.grid_width, w.grid_height), (31, 31));
    assert!(Controller::from_txi("proceduretype Water\n").is_none(), "strcmp: the case matters");
    let Some(Controller::Cycle(c)) = Controller::from_txi("fps 30\nproceduretype cycle\nnumx 2\n") else { panic!("cycle") };
    assert_eq!(c.fps, 1.0, "lines before proceduretype reach no controller");
}

/// Height2Channel with filmnoisetex's lists (scale 0.02 × 3, 0; translate 0 0 0 1):
/// RGB trunc(h × 0.02), alpha trunc(1 × 255).
#[test]
fn height_to_channel_rgba() {
    let mut b = Base { channel_scale: vec![0.02, 0.02, 0.02, 0.0], channel_translate: vec![0.0, 0.0, 0.0, 1.0], ..Base::default() };
    let mut t = Fake::new(2, 1, 4);
    let mut out = vec![0xaa; 8];
    b.height_to_channel(&mut t, &[255, 49], &mut out);
    assert_eq!(out, [5, 5, 5, 255, 0, 0, 0, 255]);
    // No lists: scale 1, translate 0.
    b.channel_scale.clear();
    b.channel_translate.clear();
    b.height_to_channel(&mut t, &[200, 7], &mut out);
    assert_eq!(out, [200, 200, 200, 200, 7, 7, 7, 7]);
}

/// The other sizes pack two nibbles a byte from the height's high nibble; the second nibble's
/// add masks the first away (`& 0xf0`).
#[test]
fn height_to_channel_nibbles() {
    let b = Base::default();
    let mut t = Fake::new(1, 1, 2);
    let mut out = vec![0; 2];
    b.height_to_channel(&mut t, &[0xb7], &mut out);
    assert_eq!(out, [0xb0, 0xb0]);
}

/// Distort without distortangle: both offsets frndint((h − 127) / 128 × amplitude − 0.5).
#[test]
fn distort_offsets() {
    let mut b = Base { distort: 1, distort_angle: 0, amplitude: 2.0, ..Base::default() };
    let mut t = Fake::new(4, 4, 1);
    t.pixels = Some((0..16).collect());
    b.set_image(&mut t);
    let mut out = vec![0; 16];
    // h = 255: (128/128) × 2 − 0.5 = 1.5 → 2 (half to even); h = 127: −0.5 → −0 → 0.
    let mut heights = vec![127u8; 16];
    heights[0] = 255;
    b.distort(&mut t, &heights, &mut out);
    assert_eq!(out[0], 10, "(0 + 2, 0 + 2) → texel 2 × 4 + 2");
    assert_eq!(out[5], 5);
}

/// CycleTID: the frame steps when the gathered time passes 1 / fps, and what is
/// left over is dropped; one step per frame at most.
#[test]
fn cycle_drops_the_remainder() {
    let mut c = Cycle { fps: 10.0, ..Cycle::default() };
    let mut t = Fake::new(1, 1, 4);
    t.grid = (2, 2);
    let mut g = Globals { dt: 0.25, ..Globals::default() };
    for f in 1..=6 {
        g.frame = f;
        c.control(&mut t, &g);
        c.control(&mut t, &g);
    }
    assert_eq!(t.frames, [1, 2, 3, 0, 1, 2], "0.25 s frames at 10 fps: one step each, never 2.5");
    let mut c = Cycle { fps: 10.0, ..Cycle::default() };
    t.frames.clear();
    g.dt = 0.06;
    for f in 1..=6 {
        g.frame = f;
        c.control(&mut t, &g);
    }
    assert_eq!(t.frames, [1, 2, 3], "0.12 > 0.1 every second frame");
}

/// : bilinear on a float grid, the cell from frndint(x − 0.5).
#[test]
fn bilinear_samples() {
    let grid = [0.0, 10.0, 20.0, 30.0];
    assert_eq!(water::bilinear(&grid, 0.0, 0.0, 2, 2), 0.0);
    assert_eq!(water::bilinear(&grid, 0.5, 0.0, 2, 2), 5.0);
    assert_eq!(water::bilinear(&grid, 1.0, 1.0, 2, 2), 30.0);
    // 1.5: cell frndint(1.0) = 1, its neighbour wraps to 0.
    assert_eq!(water::bilinear(&grid, 1.5, 0.0, 2, 2), 5.0);
}

/// : the centre >> 1 plus each edge neighbour >> 3.
#[test]
fn shift_blur_weights() {
    let mut image = vec![0u8; 9];
    image[4] = 200;
    water::shift_blur(&mut image, 3, 3);
    assert_eq!(image, [0, 25, 0, 25, 100, 25, 0, 25, 0]);
}

/// The ring distortion's texels: blue and alpha 255, red = green.
#[test]
fn ring_texels() {
    let mut r = RingDistort::default();
    let mut t = Fake::new(4, 4, 4);
    r.init(&mut t);
    let g = Globals { frame: 1, ..Globals::default() };
    r.control(&mut t, &g);
    let (_, Some(px)) = &t.rebuilds[0] else { panic!("rebuilt") };
    for texel in px.chunks(4) {
        assert_eq!((texel[0], texel[2], texel[3]), (texel[1], 255, 255));
        assert!((119..=135).contains(&texel[0]), "0.5 ± 0.03 of 255: {texel:?}");
    }
    assert_eq!(r.phase, 0.1);
}

/// The dirt without a module: a 16³ volume of colour 0 (every channel 0), one rand a texel.
#[test]
fn dirt_default() {
    let mut d = Dirty::new(0);
    let mut t = Fake::new(32, 32, 4);
    let mut rand = crate::grass::MsvcRand::seed(1);
    d.init(&mut t, &mut rand, None);
    assert_eq!((t.width, t.height), (16, 16));
    let (mip, Some(v)) = &t.rebuilds[0] else { panic!("rebuilt") };
    assert_eq!((*mip, v.len()), (0, 16 * 16 * 16 * 4));
    assert!(v.iter().all(|&b| b == 0));
    let mut fresh = crate::grass::MsvcRand::seed(1);
    for _ in 0..4096 {
        fresh.rand();
    }
    assert_eq!(rand.rand(), fresh.rand(), "4096 draws");
}

#[test]
fn constructor_defaults() {
    let w = water::Water::default();
    assert_eq!((w.grid_width, w.grid_height, w.phase, w.frames), (31, 31, 2, 0));
    assert_eq!((w.force_cycle_speed.to_bits(), w.angle_cycle_speed.to_bits()), (0x4265_2ee0, 0x4037_58b3));
    let a = arturo::Arturo::default();
    assert_eq!((a.grid_width, a.grid_height, a.base.frame), (15, 15, -1));
    let c = Cycle::default();
    assert_eq!((c.fps, c.index, c.elapsed), (1.0, 0, 0.0));
    assert!(wave::Wave::default().current.is_empty());
    assert!(is_linear(&Controller::new("ringtexdistort").unwrap()));
    assert!(!is_linear(&Controller::new("water").unwrap()));
}

use super::cycle::Cycle;
use super::dirty::Dirty;
use super::ringdistort::RingDistort;
