//! - SetBark(object, text, sound, flags): the panel goes back to its laid-out extent; the text is parsed for
//! tokens as the player's (the talk table's the player's client object, their gender, bit 0 of
//! clear) and set on the label; the new extent is the layout's left and top (or the overrides) times the
//! GUI's width and height over 800 by 600 (`ftol` of the product), the layout's width, and a height of the
//! text's ideal height plus 10 plus twice the border dimension; the panel's flags lose bit 7 and bits 8-9; the
//! time is `len x 0.11 + 1` seconds (the double steps, stored as an f32), the old stream is dropped for a new
//! one
//! - virtual method puts the label at (5, 5) with the extent less 10 each way and gives the panel the extent
//! - virtual method (each frame, unless the client's state byte says 13: a cutscene): the layout's extent, its width
//! `window - 2 x safe margin` unless, the overrides, the HUD's combat offset added to the top in
//! combat mode; then whether the speaker is near (below 6 units, squared 36, from the leader; an object that is
//! gone is not near; the stay-up flag and no object are always near) and the panel is drawn, the time falling by
//! the frame's seconds (when below 1.5), or destroyed: with the sound still playing it stays while the speaker is
//! near; with the stream over, a stream that did play ends it, else the time and the speaker decide
//! - Pause and Resume (called by the game's own pause): the stream paused and the panel
//! taken down, then the stream resumed and the panel back on layer 4; stops it for good.

// The cores are standalone ahead of the play loop and the screens that will call them; the tests use them all.
#![allow(dead_code)]

use tsl_gui::mem::MemWorld;
use tsl_gui::obj::{control, label, manager, panel};
use tsl_gui::world::{Mem, Res};

use crate::gui::ResHost;
use crate::gui_menu::{self, Panel};

/// "No object".
pub const NONE: u32 = 0x7f00_0000;
/// The constructor's load (added to the panel).
pub const LOADS: [(&str, u32); 1] = [("LBL_BARKTEXT", 1)];
/// The streams' priority group and volume (SetBark).
pub const GROUP: u32 = 0x1a;
pub const VOLUME: u32 = 0x7f;
/// The stream types SetBark tries in turn (the second only when the first does not play).
pub const TYPES: [u32; 2] = [8, 4];
/// The distance squared the speaker may be at (6 x 6).
pub const NEAR_SQUARED: f32 = 36.0;
/// The client's state byte at which virtual method does nothing (13, a cutscene).
pub const CUTSCENE: u8 = 13;
/// The label's margin inside the panel.
pub const MARGIN: i32 = 5;

/// The time SetBark gives a bark of `len` bytes: `len x 0.11f + 1.0` in doubles, stored as an f32.
pub fn bark_time(len: usize) -> f32 {
    (len as f64 * f64::from(0.11f32) + 1.0) as f32
}

/// The GUI's ratios: `ftol(pixel x ratio)`.
fn scaled(pixel: i32, ratio: f32) -> i32 {
    (f64::from(pixel) * f64::from(ratio)) as i32
}

/// The extent SetBark sets: `saved` is (left, top, width, height), `over` the overrides, `ratio`
/// the width and height over 800 by 600, `text` the ideal height of the text and `border` the border dimension.
pub fn extent(saved: [i32; 4], over: (i32, i32), ratio: (f32, f32), text: i32, border: i32) -> [i32; 4] {
    let left = if over.0 != -1 { over.0 } else { saved[0] };
    let top = if over.1 != -1 { over.1 } else { saved[1] };
    [scaled(left, ratio.0), scaled(top, ratio.1), saved[2], text + 10 + border * 2]
}

/// virtual method: the label's extent for a panel extent.
pub fn label_extent(panel: [i32; 4]) -> [i32; 4] {
    [MARGIN, MARGIN, panel[2] - 2 * MARGIN, panel[3] - 2 * MARGIN]
}

/// What virtual method reads each frame.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    /// The client's state byte.
    pub state: u8,
    pub saved: [i32; 4],
    pub window_width: i32,
    pub margin: i32,
    pub fits: bool,
    pub over: (i32, i32),
    /// Combat mode, and the HUD's offset.
    pub combat: Option<u8>,
    /// The speaker's place relative to the leader.
    pub near: bool,
    /// The frame's seconds.
    pub dt: f32,
}

/// What virtual method decides.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outcome {
    /// The extent virtual method is given (None: the frame did nothing).
    pub extent: Option<[i32; 4]>,
    pub draw: bool,
    /// `CSWGuiPanel::setToDestroy_`.
    pub destroy: bool,
    /// The stream stopped and dropped first.
    pub drop_source: bool,
    /// The top moved back up by the combat offset after the draw.
    pub top_restored: Option<u8>,
}

/// The state of the object's own fields.
#[derive(Clone, Copy, Debug)]
pub struct Bubble {
    pub time: f32,
    /// : there is a stream.
    pub source: bool,
    pub started: i32,
    pub object: u32,
    pub played: i32,
    pub flags: u32,
    pub over: (i32, i32),
}

impl Default for Bubble {
    /// The constructor's values: nothing playing, the overrides -1, no object.
    fn default() -> Bubble {
        Bubble { time: 0.0, source: false, started: 0, object: 0, played: 0, flags: 0, over: (-1, -1) }
    }
}

/// What SetBark does to the object and what it asks of the sound.
#[derive(Clone, Debug, PartialEq)]
pub struct Set {
    /// The old stream stopped first.
    pub dropped: bool,
    /// The bark's stream: 3D at the object (None: a plain stream).
    pub at: Option<[f32; 3]>,
}

impl Bubble {
    /// SetBark's changes of the fields: the object, the stay-up bit, the time, and the stream replaced. `len` is the
    /// parsed text's length; `at` the object's position with its height standalone to 0.5 over the ground
    /// (`tsl_audio::creature::bark_position`) for a bark over an object.
    pub fn set_bark(&mut self, object: u32, len: usize, flags: u32, at: Option<[f32; 3]>) -> Set {
        self.object = object;
        self.flags = self.flags & !1 | flags & 1;
        self.time = bark_time(len);
        let dropped = self.source;
        self.source = true;
        Set { dropped, at: if object != NONE { at } else { None } }
    }

    /// What Play answered (`played`: the length, 0 for none); with 0 the type 4 stream is tried after type 8.
    pub fn played(&mut self, length: i32) {
        self.played = length;
    }

    /// virtual method: the start second.
    pub fn added(&mut self, snapshot_ms: i64) {
        self.started = (snapshot_ms / 1000) as i32;
    }

    /// Whether the speaker is near: `leader` is the party leader's position when there is
    /// one, `speaker` the object's position when the lookup finds it and it answers (None: gone).
    pub fn near(&self, leader: Option<[f32; 3]>, speaker: Option<Option<[f32; 3]>>) -> bool {
        let Some(l) = leader else { return true };
        if self.object == NONE {
            return true;
        }
        match speaker.flatten() {
            None => false,
            Some(s) => {
                if self.flags & 1 != 0 {
                    return true;
                }
                // Vector::operator-= then dotProd, in f32.
                let d = [l[0] - s[0], l[1] - s[1], l[2] - s[2]];
                let sq = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
                f64::from(sq) < f64::from(NEAR_SQUARED)
            }
        }
    }

    /// virtual method. `playing` is CExoStreamingSoundSource::IsPlaying of the stream (when there is one).
    pub fn frame(&mut self, f: &Frame, playing: bool) -> Outcome {
        let mut o = Outcome { extent: None, draw: false, destroy: false, drop_source: false, top_restored: None };
        if f.state == CUTSCENE {
            return o;
        }
        let mut e = f.saved;
        if !f.fits {
            e[2] = f.window_width - 2 * f.margin;
        }
        if f.over.0 != -1 {
            e[0] = f.over.0;
        }
        if f.over.1 != -1 {
            e[1] = f.over.1;
        }
        if let Some(c) = f.combat {
            e[1] += i32::from(c);
        }
        o.extent = Some(e);
        let tick = |me: &mut Bubble| {
            if f.dt < 1.5 {
                me.time -= f.dt;
            }
        };
        if !self.source || !playing {
            // `source == 0 || ( == 0 &&!= 0)`: answers 0 (return_zero).
            if !self.source || self.played != 0 {
                if self.source {
                    o.drop_source = true;
                    self.source = false;
                }
                o.destroy = true;
            } else if self.time <= 0.0 || !f.near {
                o.destroy = true;
            } else {
                o.draw = true;
                tick(self);
            }
        } else if !f.near {
            o.destroy = true;
        } else {
            o.draw = true;
            tick(self);
        }
        if let Some(c) = f.combat {
            o.top_restored = Some(c);
        }
        o
    }
}

/// What Pause, Resume and the stop ask, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    PauseSound,
    ResumeSound,
    StopSound,
    /// `CSWGuiPanel::setToDestroy_`.
    Destroy,
    /// `CSWGuiManager::AddPanel(this, 4, 1)`.
    AddPanel,
}

impl Bubble {
    /// : only a bubble with time left or a stream does anything.
    pub fn pause(&self) -> Vec<Effect> {
        if self.time > 0.0 || self.source {
            let mut v = Vec::new();
            if self.source {
                v.push(Effect::PauseSound);
            }
            v.push(Effect::Destroy);
            v
        } else {
            Vec::new()
        }
    }

    pub fn resume(&self) -> Vec<Effect> {
        if self.time > 0.0 || self.source {
            let mut v = Vec::new();
            if self.source {
                v.push(Effect::ResumeSound);
            }
            v.push(Effect::AddPanel);
            v
        } else {
            Vec::new()
        }
    }

    /// (stop): the stream stopped and dropped when asked, the time zeroed, the panel destroyed.
    pub fn stop(&mut self, stop: bool) -> Vec<Effect> {
        let mut v = Vec::new();
        if stop && self.source {
            v.push(Effect::StopSound);
            self.source = false;
        }
        self.time = 0.0;
        v.push(Effect::Destroy);
        v
    }
}

/// The panel built by the constructor and laid out by SetBark.
pub struct BarkPanel {
    pub p: Panel,
    pub bubble: Bubble,
    /// : the extent the layout gave the panel.
    pub saved: [i32; 4],
}

impl BarkPanel {
    pub fn new(w: &mut MemWorld<ResHost>) -> Res<BarkPanel> {
        let p = gui_menu::build(w, "barkbubble_p", &LOADS)?;
        let saved = gui_menu::extent_of(w, p.panel + panel::EXTENT)?;
        Ok(BarkPanel { p, bubble: Bubble::default(), saved })
    }

    fn put(&self, w: &mut MemWorld<ResHost>, c: u32, r: [i32; 4]) -> Res<()> {
        let at = gui_menu::put_extent(w, r)?;
        w.vcall(c, gui_menu::V_SET_EXTENT, &[at])?;
        w.reset_scratch();
        Ok(())
    }

    /// virtual method: the label inside the panel, then the panel.
    pub fn set_extent(&self, w: &mut MemWorld<ResHost>, r: [i32; 4]) -> Res<()> {
        if let Some(l) = self.p.get("LBL_BARKTEXT") {
            self.put(w, l, label_extent(r))?;
        }
        self.put(w, self.p.panel, r)
    }

    /// SetBark's GUI half over `text` (already parsed for tokens): the panel back to its laid-out extent, the text on
    /// the label, the new extent from the text's height and the border's dimension, the flags, the fields.
    pub fn set_bark(&mut self, w: &mut MemWorld<ResHost>, text: &[u8], object: u32, flags: u32, at: Option<[f32; 3]>) -> Res<Set> {
        self.set_extent_raw(w, self.saved)?;
        gui_menu::set_text(w, &self.p, "LBL_BARKTEXT", text)?;
        let Some(l) = self.p.get("LBL_BARKTEXT") else { return Ok(Set { dropped: false, at: None }) };
        let border = w.ri32(l + label::BORDER + tsl_gui::obj::border::DIMENSION)?;
        let height = w.tcall(0x0041_7840, l + label::TEXT, &[])? as i32;
        let m = w.manager;
        let (mw, mh) = (i32::from(w.r16(m + manager::WIDTH)? as i16), i32::from(w.r16(m + manager::HEIGHT)? as i16));
        let ratio = crate::map_hider::ratios((mw, mh));
        let e = extent(self.saved, self.bubble.over, ratio, height, border);
        self.set_extent_raw(w, e)?;
        let f = w.r32(self.p.panel + panel::FLAGS)?;
        w.w32(self.p.panel + panel::FLAGS, f & !0x80 & !0x300)?;
        let set = self.bubble.set_bark(object, text.len(), flags, at);
        Ok(set)
    }

    /// The panel's SetExtent without virtual method's label step.
    fn set_extent_raw(&self, w: &mut MemWorld<ResHost>, r: [i32; 4]) -> Res<()> {
        self.set_extent(w, r)
    }

    /// The label's current extent (for tests).
    pub fn label_now(&self, w: &mut MemWorld<ResHost>) -> Res<[i32; 4]> {
        let l = self.p.get("LBL_BARKTEXT").unwrap_or(0);
        gui_menu::extent_of(w, l + control::EXTENT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame() -> Frame {
        Frame { state: 0, saved: [100, 20, 500, 60], window_width: 1280, margin: 32, fits: true, over: (-1, -1), combat: None, near: true, dt: 0.016 }
    }

    /// : `len x 0.11f + 1.0` in doubles, stored as an f32.
    #[test]
    fn the_time_is_a_tenth_and_a_bit_of_a_second_per_byte_plus_one() {
        assert_eq!(bark_time(0), 1.0);
        assert_eq!(bark_time(10), (10.0f64 * 0.10999999940395355 + 1.0) as f32);
        assert!((bark_time(100) - 12.0).abs() < 1e-5);
        assert_eq!(bark_time(37).to_bits(), ((37.0f64 * 0.10999999940395355 + 1.0) as f32).to_bits());
    }

    /// SetBark's extent: the layout's left and top (or the overrides) times the GUI ratios, ftol; the width as it
    /// was; the text, ten and twice the border for the height.
    #[test]
    fn the_extent_follows_the_text() {
        assert_eq!(extent([100, 20, 500, 60], (-1, -1), (1.0, 1.0), 40, 4), [100, 20, 500, 58]);
        // 1280 x 720 over 800 x 600: 1.6 and 1.2; 100 x 1.6 = 160, 20 x 1.2 = 24.
        assert_eq!(extent([100, 20, 500, 60], (-1, -1), (1.6, 1.2), 40, 4), [160, 24, 500, 58]);
        // An override replaces the layout's before the ratio: 33 x 1.6 = 52.8 truncates to 52.
        assert_eq!(extent([100, 20, 500, 60], (33, -1), (1.6, 1.2), 0, 0), [52, 24, 500, 10]);
        assert_eq!(label_extent([0, 0, 500, 58]), [5, 5, 490, 48]);
    }

    /// SetBark: the object and the stay-up bit are taken, the time follows the length, an old stream is dropped, and
    /// a bark over no object has no 3D position.
    #[test]
    fn set_bark_replaces_the_stream_and_sets_the_time() {
        let mut b = Bubble { flags: 0b110, ..Default::default() };
        let s = b.set_bark(0x1234, 20, 3, Some([1.0, 2.0, 3.0]));
        assert_eq!((b.object, b.flags), (0x1234, 0b111));
        assert_eq!(b.time, bark_time(20));
        assert_eq!(s, Set { dropped: false, at: Some([1.0, 2.0, 3.0]) });
        let s = b.set_bark(NONE, 5, 0, Some([9.0; 3]));
        assert_eq!(b.flags, 0b110);
        assert_eq!(s, Set { dropped: true, at: None });
    }

    #[test]
    fn near_is_inside_six_units_of_the_leader_unless_it_stays_up_or_has_no_object() {
        let leader = Some([0.0, 0.0, 0.0]);
        let mut b = Bubble { object: 7, ..Default::default() };
        assert!(b.near(leader, Some(Some([3.0, 3.0, 3.0]))));
        // 6 units is not below 6.
        assert!(!b.near(leader, Some(Some([6.0, 0.0, 0.0]))));
        // The speaker is gone: not near (its lookup, or its virtual 0xc, answered nothing).
        assert!(!b.near(leader, Some(None)));
        assert!(!b.near(leader, None));
        // Stay-up: near wherever it is, as long as it is there.
        b.flags = 1;
        assert!(b.near(leader, Some(Some([60.0, 0.0, 0.0]))));
        assert!(!b.near(leader, None));
        // No leader, or no object: near.
        assert!(b.near(None, None));
        b.object = NONE;
        assert!(b.near(leader, None));
    }

    /// virtual method's four ways out: a playing stream keeps it while near; a finished one that did play ends it; one
    /// that never played lives by its time; a gone stream ends it.
    #[test]
    fn the_frame_draws_while_it_has_reason_to() {
        let f = frame();
        // Playing and near: drawn, the time falls.
        let mut b = Bubble { time: 3.0, source: true, played: 2000, ..Default::default() };
        let o = b.frame(&f, true);
        assert!(o.draw && !o.destroy);
        assert_eq!(o.extent, Some([100, 20, 500, 60]));
        assert_eq!(b.time, 3.0 - 0.016);
        // Playing and away: destroyed.
        let mut b = Bubble { time: 3.0, source: true, ..Default::default() };
        assert!(b.frame(&Frame { near: false, ..f }, true).destroy);
        // Finished, and it had played: destroyed, the stream dropped.
        let mut b = Bubble { time: 3.0, source: true, played: 2000, ..Default::default() };
        let o = b.frame(&f, false);
        assert!(o.destroy && o.drop_source && !o.draw);
        assert!(!b.source);
        // No stream at all: destroyed with nothing to drop.
        let mut b = Bubble { time: 3.0, source: false, ..Default::default() };
        let o = b.frame(&f, false);
        assert!(o.destroy && !o.drop_source);
        // A stream that never played (no file): it lives by its time and the speaker.
        let mut b = Bubble { time: 1.0, source: true, played: 0, ..Default::default() };
        assert!(b.frame(&f, false).draw);
        let mut b = Bubble { time: 0.0, source: true, played: 0, ..Default::default() };
        assert!(b.frame(&f, false).destroy);
        let mut b = Bubble { time: 1.0, source: true, played: 0, ..Default::default() };
        assert!(b.frame(&Frame { near: false, ..f }, false).destroy);
    }

    /// The time falls only on frames shorter than 1.5 seconds; a cutscene frame does nothing at all.
    #[test]
    fn a_long_frame_does_not_count_and_a_cutscene_is_skipped() {
        let mut b = Bubble { time: 3.0, source: true, played: 1, ..Default::default() };
        b.frame(&Frame { dt: 2.0, ..frame() }, true);
        assert_eq!(b.time, 3.0);
        let o = b.frame(&Frame { state: CUTSCENE, ..frame() }, true);
        assert_eq!((o.extent, o.draw, o.destroy), (None, false, false));
    }

    /// The extent of the frame: the width from the window unless holds, the overrides, and the
    /// combat offset added to the top and given back after.
    #[test]
    fn the_frames_extent_has_the_safe_width_the_overrides_and_the_combat_offset() {
        let mut b = Bubble { time: 3.0, source: true, played: 1, ..Default::default() };
        let o = b.frame(&Frame { fits: false, over: (10, 30), combat: Some(40), ..frame() }, true);
        assert_eq!(o.extent, Some([10, 70, 1280 - 64, 60]));
        assert_eq!(o.top_restored, Some(40));
    }

    #[test]
    fn pause_resume_and_stop() {
        let b = Bubble { time: 2.0, source: true, ..Default::default() };
        assert_eq!(b.pause(), vec![Effect::PauseSound, Effect::Destroy]);
        assert_eq!(b.resume(), vec![Effect::ResumeSound, Effect::AddPanel]);
        let timer_only = Bubble { time: 2.0, source: false, ..Default::default() };
        assert_eq!(timer_only.pause(), vec![Effect::Destroy]);
        assert_eq!(timer_only.resume(), vec![Effect::AddPanel]);
        let idle = Bubble::default();
        assert!(idle.pause().is_empty() && idle.resume().is_empty());
        let mut b = Bubble { time: 2.0, source: true, ..Default::default() };
        assert_eq!(b.stop(true), vec![Effect::StopSound, Effect::Destroy]);
        assert_eq!((b.time, b.source), (0.0, false));
        let mut b = Bubble { time: 2.0, source: true, ..Default::default() };
        assert_eq!(b.stop(false), vec![Effect::Destroy]);
        assert!(b.source);
    }

    #[test]
    fn the_start_second_is_the_snapshot_over_a_thousand() {
        let mut b = Bubble::default();
        b.added(12_999);
        assert_eq!(b.started, 12);
    }

    /// Over the install: the panel builds, SetBark lays it out as the core says and the label sits inside it.
    #[test]
    fn the_panel_lays_a_bark_out() {
        let Some(game) = tsl_render::steam_install() else { return };
        let mut w = crate::gui::Gui::world(&game, None, 1280, 720).expect("world");
        let mut p = BarkPanel::new(&mut w).expect("bark");
        assert!(p.p.get("LBL_BARKTEXT").is_some());
        let set = p.set_bark(&mut w, b"Not a step closer, or you will find out what the Exile can do.", 0x7f00_0000, 0, None).expect("set");
        assert_eq!(set, Set { dropped: false, at: None });
        let e = gui_menu::extent_of(&mut w, p.p.panel + panel::EXTENT).unwrap();
        let ratio = crate::map_hider::ratios((1280, 720));
        assert_eq!((e[0], e[1], e[2]), (scaled(p.saved[0], ratio.0), scaled(p.saved[1], ratio.1), p.saved[2]), "{e:?} {:?}", p.saved);
        assert!(e[3] > 10, "{e:?}");
        assert_eq!(p.label_now(&mut w).unwrap(), label_extent(e));
        assert!((p.bubble.time - bark_time(62)).abs() < 1e-5);
    }
}
