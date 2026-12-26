//! The procedural textures in redemption: one controller per texture name that has one, run once
//! per drawn frame the way the game's scene runs them (each Control on the frame counter, the
//! frame's seconds in ), and the pixels it rebuilds handed back for upload.
//!
//! The texture is the one the renderer decoded: RGBA (4 bytes a pixel) at the size of its
//! largest level, the controller's pixels (Distort's source) that image. The flipbooks keep
//! their CycleTID state here too, so their frame steps the way the game's does.

use std::collections::HashMap;

use super::{Controller, DISTORT_BUFFER, Globals, Texture};
use crate::grass::MsvcRand;

/// The texture as the controllers see it here.
struct Host {
    width: i32,
    height: i32,
    pixels: Vec<u8>,
    grid: (i32, i32),
    frame: i32,
    rebuilt: Option<Vec<u8>>,
}

impl Texture for Host {
    fn width(&mut self) -> i32 {
        self.width
    }
    fn height(&mut self) -> i32 {
        self.height
    }
    fn bytes_per_pixel(&mut self) -> i32 {
        4
    }
    fn pixels(&mut self) -> Option<&mut [u8]> {
        Some(&mut self.pixels)
    }
    fn frames_x(&mut self) -> i32 {
        self.grid.0
    }
    fn frames_y(&mut self) -> i32 {
        self.grid.1
    }
    fn set_frame(&mut self, frame: i32) {
        self.frame = frame;
    }
    fn rebuild(&mut self, _mipmaps: u8, pixels: Option<&[u8]>) {
        let n = (self.width * self.height * 4) as usize;
        let src = pixels.unwrap_or(&self.pixels);
        let mut out = src[..n.min(src.len())].to_vec();
        out.resize(n, 0);
        self.rebuilt = Some(out);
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

struct Entry {
    controller: Controller,
    host: Host,
}

/// Every procedural texture of the scene.
pub struct Runner {
    entries: HashMap<String, Entry>,
    globals: Globals,
    rand: MsvcRand,
    shared: Vec<u8>,
    last_time: Option<f32>,
}

impl Default for Runner {
    fn default() -> Runner {
        Runner { entries: HashMap::new(), globals: Globals::default(), rand: MsvcRand::seed(1), shared: vec![0; DISTORT_BUFFER], last_time: None }
    }
}

/// Whether a controller regenerates pixels (everything but the flipbooks and the dirt, which
/// builds its volume once).
fn regenerates(c: &Controller) -> bool {
    !matches!(c, Controller::Cycle(_) | Controller::Dirty(_))
}

impl Runner {
    /// Takes in a texture (its name, TXI text, largest level as RGBA and size, the flipbook's
    /// grid). Returns whether it regenerates pixels (the caller then keeps one mip level and
    /// uploads `step`'s pixels).
    pub fn add(&mut self, name: &str, txi: &str, rgba: &[u8], width: u32, height: u32, grid: (i32, i32)) -> bool {
        if let Some(e) = self.entries.get(&name.to_ascii_lowercase()) {
            return regenerates(&e.controller);
        }
        let Some(mut controller) = Controller::from_txi(txi) else { return false };
        let mut host = Host { width: width as i32, height: height as i32, pixels: rgba.to_vec(), grid, frame: 0, rebuilt: None };
        controller.init(&mut host, &mut self.globals, &mut self.rand, None);
        host.rebuilt = None;
        let r = regenerates(&controller);
        self.entries.insert(name.to_ascii_lowercase(), Entry { controller, host });
        r
    }

    /// One drawn frame at scene time `time`: every controller's Control. Returns the textures
    /// rebuilt this frame and their RGBA pixels.
    pub fn step(&mut self, time: f32) -> Vec<(String, Vec<u8>)> {
        let dt = self.last_time.map_or(0.0, |t| (time - t).max(0.0));
        self.last_time = Some(time);
        self.globals.frame = self.globals.frame.wrapping_add(1);
        self.globals.dt = dt;
        let mut out = Vec::new();
        let mut names: Vec<&String> = self.entries.keys().collect();
        names.sort();
        let names: Vec<String> = names.into_iter().cloned().collect();
        for name in names {
            let e = self.entries.get_mut(&name).expect("entry");
            e.controller.control(&mut e.host, &mut self.globals, &mut self.rand, &mut self.shared);
            if let Some(px) = e.host.rebuilt.take() {
                out.push((name, px));
            }
        }
        out
    }

    /// The flipbook frame a texture shows (its CycleTID state), if it has one.
    pub fn frame(&self, name: &str) -> Option<usize> {
        let e = self.entries.get(&name.to_ascii_lowercase())?;
        matches!(e.controller, Controller::Cycle(_)).then_some(e.host.frame.max(0) as usize)
    }

    /// Retains only procedural controllers whose lowercase texture name satisfies `keep`,
    /// evicting stale controllers from previously visited modules.
    pub fn retain(&mut self, mut keep: impl FnMut(&str) -> bool) {
        self.entries.retain(|name, _| keep(name));
    }

    /// Number of currently resident procedural texture controllers.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn water_regenerates_and_cycle_steps() {
        let mut r = Runner::default();
        let txi = "blending additive\nproceduretype water\ndistort 1\nwaterwidth 32\nwaterheight 32\ndistortionamplitude 0.2\nspeed 4\n";
        let rgba = vec![200u8; 16 * 16 * 4];
        assert!(r.add("plc_frcdist01", txi, &rgba, 16, 16, (1, 1)));
        assert!(!r.add("flip", "proceduretype cycle\nnumx 2\nnumy 2\nfps 10\n", &rgba, 16, 16, (2, 2)));
        assert!(!r.add("plain", "blending additive\n", &rgba, 16, 16, (1, 1)));
        let mut rebuilt = 0;
        for f in 0..8 {
            rebuilt += r.step(f as f32 * 0.25).len();
        }
        assert_eq!(rebuilt, 4, "water runs every other frame");
        assert_eq!(r.frame("FLIP"), Some(3), "seven steps of 0.25 s at 10 fps, the first with no time: 3 mod 4");
        assert_eq!(r.frame("plain"), None);

        // Evicting stale module textures drops water while keeping retained flipbook.
        assert_eq!(r.len(), 2);
        r.retain(|name| name == "flip");
        assert_eq!(r.len(), 1);
        assert_eq!(r.frame("FLIP"), Some(3));
        assert!(r.step(2.5).is_empty(), "evicted water controller must not rebuild pixels");
    }
}
