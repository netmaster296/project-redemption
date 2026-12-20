//! What it shows is one picture: the controller diagram `cntrl_xb360_<lang>` (or `cntrl_ps3_<lang>`
//! for a PlayStation pad), stretched to the GUI's whole width and centred vertically. The page
//! number (ios_help_1.. 4x, ios_tut_1.. 4) only chooses names the engine builds and never uses, and
//! which flags the state machine keeps; the same diagram is drawn for every page. The functions here
//! return the calls the engine makes as [`HelpEffect`]s, in its order, for the caller to run on the HUD.

use crate::gamepad_text::{language_index, texture_suffix};

/// HUD offsets the overlay's calls use (the CSWGuiMainInterface's members).
pub mod at {
    /// The panel the overlay is added as (`this + 0x148b4`).
    pub const PANEL: u32 = 0x148b4;
    /// The two controls whose fill image is the diagram (page shown by the pad's Help).
    pub const FILL_A: u32 = 0x14b74;
    pub const FILL_B: u32 = 0x14bec;
    /// The picture control that takes the extent.
    pub const PICTURE: u32 = 0x14af0;
    pub const TUT_FILL_A: u32 = 0x150e4;
    pub const TUT_FILL_B: u32 = 0x1515c;
    pub const TUT_PICTURE: u32 = 0x15060;
    pub const HIDE_ON_CLOSE: u32 = 0x150a8;
}

/// A rectangle as the game's four ints at: x, y, width, height.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// A call and its callers make, in the game's order.
#[derive(Clone, Debug, PartialEq)]
pub enum HelpEffect {
    /// CSWGuiBorderParams::SetFillImage(texture, 0) on the control at this HUD offset.
    FillImage { control: u32, texture: String },
    /// `*(control + 0x20) = (*(control + 0x20) & ~3) | 2` (the fill drawn).
    FillOn { control: u32 },
    /// `*(control + 0x48) = (*(control + 0x48) & ~2) | 2` (the control shown).
    Show { control: u32 },
    /// The control's virtual method +4 (SetExtent) with the rectangle.
    Extent { control: u32, rect: Rect },
    /// CSWGuiManager::AddPanel(panel, 1, 1).
    AddPanel { panel: u32 },
    /// (the tutorial variant).
    Global5,
    /// CSWGuiManager::RemovePanel(panel).
    RemovePanel { panel: u32 },
    /// CSWGuiPanel::SetBackground(CResRef): the panel's picture cleared.
    ClearBackground,
    /// `*(control + 0x48) &= ~2` (hidden).
    Hide { control: u32 },
    /// CClientExoApp::SetPausedByCombat(on, reason, 0).
    SetPausedByCombat { on: bool, reason: u32 },
    /// CClientExoApp::SetInputClass(class, 0).
    SetInputClass { class: u32 },
}

/// The page's name pair (the unused CResRef): the text builds for a page. Pages 0.. 3 are
/// ios_help_1, ios_help_2 (the one with the "w" variant), ios_help_3, ios_help_4x; 4.. 7 are ios_tut_1.. 4; a
/// page outside 0.. 7 leaves the empty name.
pub fn page_name(page: u32) -> &'static str {
    ["ios_help_1", "ios_help_2", "ios_help_3", "ios_help_4x", "ios_tut_1", "ios_tut_2", "ios_tut_3", "ios_tut_4"]
        .get(page as usize)
        .copied()
        .unwrap_or("")
}

/// The diagram's name: `cntrl_xb360_%s` or, for a PlayStation pad, `cntrl_ps3_%s`, with the
/// language's suffix from the Steam language.
pub fn diagram_name(playstation: bool, steam_language: &str) -> String {
    let suffix = texture_suffix(language_index(steam_language));
    if playstation { format!("cntrl_ps3_{suffix}") } else { format!("cntrl_xb360_{suffix}") }
}

/// The diagram's rectangle (the branch the engine always takes, mode 1: is stored 1 and never
/// changes). `gui` is the GUI manager's size, `texture` the diagram's
/// pixel size when the texture loaded. The picture takes the whole width, its height follows the texture's
/// proportions (the product truncated to an int), and it is centred in the GUI's height: (height - h) as
/// an f32, halved as a double, truncated. Without the texture its size is the GUI's own, so the picture
/// is `(gui_w / gui_w) * gui_h` high: the screen's height, at y 0.
pub fn diagram_rect(gui: (i16, i16), texture: Option<(i32, i32)>) -> Rect {
    let w = f32::from(gui.0);
    let h = f32::from(gui.1);
    let (tex_w, tex_h) = match texture {
        Some((tw, th)) => (tw as f32, th as f32),
        None => (gui.0 as i32 as f32, gui.1 as i32 as f32),
    };
    let scale = (f64::from(w) / f64::from(tex_w)) as f32;
    let height = (f64::from(tex_h) * f64::from(scale)) as i32;
    let rest = (f64::from(h) - f64::from(height as f32)) as f32;
    Rect { x: 0, y: (f64::from(rest) / 2.0) as i32, w: w as i32, h: height }
}

/// What the overlay's functions read of the game.
pub trait HelpEnv {
    fn gui_size(&self) -> (i16, i16);
    fn steam_language(&self) -> String;
    /// : the pad is a PlayStation one.
    fn playstation_pad(&self) -> bool;
    /// and its width and height; None when no texture by that name.
    fn texture_size(&mut self, name: &str) -> Option<(i32, i32)>;
    /// CClientExoApp::GetClientOptions bit 1: the tutorial pages (4 and up) are shown.
    fn tutorial_pages(&self) -> bool;
    /// CMFCVisualManagerBitmapCache::IsCached(manager, panel): the overlay's panel is up.
    fn panel_up(&self, panel: u32) -> bool;
    /// CClientExoApp::GetPausedByCombat.
    fn paused_by_combat(&self) -> bool;
    /// CClientExoApp::GetInputClass.
    fn input_class(&self) -> u32;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HelpState {
    /// : the page shown.
    pub page: i32,
    /// : a tutorial run of pages (the close key goes to the next page).
    pub chain: bool,
    /// : the pause by combat that was on before the overlay.
    pub was_paused: bool,
    /// : the input class to give back.
    pub saved_class: u32,
}

/// : the calls. `silent` chooses the
/// tutorial variant's controls, which do not take the panel.
pub fn build<E: HelpEnv + ?Sized>(env: &mut E, page: u32, silent: bool) -> Vec<HelpEffect> {
    let name = diagram_name(env.playstation_pad(), &env.steam_language());
    let texture = env.texture_size(&name);
    let rect = diagram_rect(env.gui_size(), texture);
    let mut out = Vec::new();
    if !silent {
        for control in [at::FILL_A, at::FILL_B] {
            out.push(HelpEffect::FillImage { control, texture: name.clone() });
        }
        out.push(HelpEffect::FillOn { control: at::FILL_A });
        out.push(HelpEffect::FillOn { control: at::FILL_B });
        out.push(HelpEffect::Extent { control: at::PICTURE, rect });
        out.push(HelpEffect::AddPanel { panel: at::PANEL });
    } else {
        out.push(HelpEffect::Global5);
        for control in [at::TUT_FILL_A, at::TUT_FILL_B] {
            out.push(HelpEffect::FillImage { control, texture: name.clone() });
        }
        out.push(HelpEffect::Show { control: at::TUT_PICTURE });
        out.push(HelpEffect::Extent { control: at::TUT_PICTURE, rect });
    }
    let _ = page;
    out
}

pub fn open<E: HelpEnv + ?Sized>(state: &mut HelpState, env: &mut E, page: i32, silent: bool) -> Vec<HelpEffect> {
    let mut out = Vec::new();
    if page < 4 || env.tutorial_pages() {
        state.page = page;
        if silent || !env.panel_up(at::PANEL) {
            out.extend(build(env, page as u32, silent));
            if !silent {
                state.was_paused = env.paused_by_combat();
                if !state.was_paused {
                    out.push(HelpEffect::SetPausedByCombat { on: true, reason: 0xd });
                }
                state.saved_class = env.input_class();
                out.push(HelpEffect::SetInputClass { class: 2 });
            }
        }
    }
    out
}

/// : close the overlay. The panel goes, its picture is cleared and the
/// tutorial control hidden; in a tutorial run a page counted up from below zero shows the
/// next page; once the page is 1 or more, or there is no run, the globals are cleared and the input class
/// (and the pause, if the overlay's own) given back.
pub fn close<E: HelpEnv + ?Sized>(state: &mut HelpState, env: &mut E) -> Vec<HelpEffect> {
    let mut out = vec![HelpEffect::RemovePanel { panel: at::PANEL }, HelpEffect::ClearBackground, HelpEffect::Hide { control: at::HIDE_ON_CLOSE }];
    if state.chain {
        state.page += 1;
        if state.page < 1 {
            out.extend(build(env, state.page as u32, false));
        }
    }
    if 1 <= state.page || !state.chain {
        state.page = 0;
        state.chain = false;
        out.push(HelpEffect::SetInputClass { class: state.saved_class });
        if !state.was_paused {
            out.push(HelpEffect::SetPausedByCombat { on: false, reason: 0 });
        }
    }
    out
}

pub fn input<E: HelpEnv + ?Sized>(state: &mut HelpState, env: &mut E, event: i32) -> Vec<HelpEffect> {
    if 0x26 < event {
        if 0x28 < event {
            if event != 0x2e {
                return Vec::new();
            }
            state.chain = false;
        }
        return close(state, env);
    }
    Vec::new()
}

/// The overlay's part of CSWGuiMainInterface::virtual method: a help page asked for
/// while a modal panel was up opens after its delay; the tutorial variant closes itself when its 5 seconds are used.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pending {
    /// : the page waiting (-1 none).
    pub page: i32,
    /// : frames to wait; counted down while a page is waiting and no modal panel is up.
    pub delay: i32,
    /// : the waiting page opens silent (the tutorial variant).
    pub silent: bool,
    /// : the tutorial variant's seconds left (0.0 none; build sets 5.0).
    pub seconds: f32,
}

impl Default for Pending {
    fn default() -> Pending {
        Pending { page: -1, delay: 0, silent: false, seconds: 0.0 }
    }
}

/// The two blocks at the top of virtual method, in order. `modal_up` is the GUI manager's being set (the engine tests it
/// equal to 0 for the first block). The first: with no modal panel and a page waiting, when the delay has run out
/// (below 1) the page is opened and cleared, and the delay goes down by one either way. The second:
/// with seconds left, the frame time comes off and, once it is 0 or less, the overlay closes.
pub fn tick<E: HelpEnv + ?Sized>(pending: &mut Pending, state: &mut HelpState, env: &mut E, dt: f32, modal_up: bool) -> Vec<HelpEffect> {
    let mut out = Vec::new();
    if !modal_up && -1 < pending.page {
        if pending.delay < 1 {
            out.extend(open(state, env, pending.page, pending.silent));
            pending.page = -1;
        }
        pending.delay -= 1;
    }
    if 0.0 < pending.seconds {
        pending.seconds -= dt;
        // `x < 0!= (x == 0)` of the x87 flags: below zero or equal to it (a NaN neither).
        if pending.seconds <= 0.0 {
            out.extend(close(state, env));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Env {
        gui: (i16, i16),
        language: &'static str,
        ps: bool,
        texture: Option<(i32, i32)>,
        tutorial: bool,
        up: bool,
        paused: bool,
        class: u32,
        asked: Vec<String>,
    }
    impl Default for Env {
        fn default() -> Env {
            Env { gui: (1280, 720), language: "english", ps: false, texture: Some((1024, 512)), tutorial: false, up: false, paused: false, class: 0, asked: vec![] }
        }
    }
    impl HelpEnv for Env {
        fn gui_size(&self) -> (i16, i16) {
            self.gui
        }
        fn steam_language(&self) -> String {
            self.language.into()
        }
        fn playstation_pad(&self) -> bool {
            self.ps
        }
        fn texture_size(&mut self, name: &str) -> Option<(i32, i32)> {
            self.asked.push(name.into());
            self.texture
        }
        fn tutorial_pages(&self) -> bool {
            self.tutorial
        }
        fn panel_up(&self, _panel: u32) -> bool {
            self.up
        }
        fn paused_by_combat(&self) -> bool {
            self.paused
        }
        fn input_class(&self) -> u32 {
            self.class
        }
    }

    /// : the width is the GUI's, the height the texture's proportion, the y centres it.
    /// 1280 / 1024 = 1.25; 512 * 1.25 = 640; (720 - 640) / 2 = 40.
    #[test]
    fn the_diagram_fills_the_width_and_is_centred() {
        assert_eq!(diagram_rect((1280, 720), Some((1024, 512))), Rect { x: 0, y: 40, w: 1280, h: 640 });
        // 1920 / 1024 = 1.875, 512 * 1.875 = 960: taller than 1080? No, 960 < 1080: y = 60.
        assert_eq!(diagram_rect((1920, 1080), Some((1024, 512))), Rect { x: 0, y: 60, w: 1920, h: 960 });
        // A picture taller than the GUI goes above it: truncation toward zero, (768 - 1000) / 2 = -116.
        assert_eq!(diagram_rect((1024, 768), Some((1024, 1000))), Rect { x: 0, y: -116, w: 1024, h: 1000 });
        // 800 / 1024 as an f32 times 333: 260.15 truncated.
        assert_eq!(diagram_rect((800, 600), Some((1024, 333))).h, 260);
        // No texture: the GUI's own size stands in.
        assert_eq!(diagram_rect((640, 480), None), Rect { x: 0, y: 0, w: 640, h: 480 });
    }

    #[test]
    fn the_diagram_is_named_for_the_pad_and_the_language() {
        assert_eq!(diagram_name(false, "english"), "cntrl_xb360_eng");
        assert_eq!(diagram_name(true, "english"), "cntrl_ps3_eng");
        assert_eq!(diagram_name(false, "french"), "cntrl_xb360_fre");
        assert_eq!(diagram_name(true, "german"), "cntrl_ps3_ger");
        assert_eq!(diagram_name(false, "italian"), "cntrl_xb360_ita");
        assert_eq!(diagram_name(false, "spanish"), "cntrl_xb360_spa");
        assert_eq!(page_name(0), "ios_help_1");
        assert_eq!(page_name(3), "ios_help_4x");
        assert_eq!(page_name(7), "ios_tut_4");
        assert_eq!(page_name(8), "");
    }

    /// : both fills, the flags, the picture's extent, then the panel (1, 1).
    #[test]
    fn showing_builds_the_overlay_in_order() {
        let mut env = Env::default();
        let fx = build(&mut env, 0, false);
        let tex = || "cntrl_xb360_eng".to_string();
        assert_eq!(
            fx,
            vec![
                HelpEffect::FillImage { control: at::FILL_A, texture: tex() },
                HelpEffect::FillImage { control: at::FILL_B, texture: tex() },
                HelpEffect::FillOn { control: at::FILL_A },
                HelpEffect::FillOn { control: at::FILL_B },
                HelpEffect::Extent { control: at::PICTURE, rect: Rect { x: 0, y: 40, w: 1280, h: 640 } },
                HelpEffect::AddPanel { panel: at::PANEL },
            ]
        );
        assert_eq!(env.asked, vec!["cntrl_xb360_eng"]);
        // The silent variant: 5.0 into the global, the other pair of fills, the control shown, no panel.
        let fx = build(&mut env, 4, true);
        assert_eq!(fx[0], HelpEffect::Global5);
        assert!(matches!(fx.last(), Some(HelpEffect::Extent { control, .. }) if *control == at::TUT_PICTURE));
        assert!(!fx.iter().any(|e| matches!(e, HelpEffect::AddPanel { .. })));
    }

    /// : opening pauses by combat (0xd) when not paused, keeps the input class, takes class 2.
    #[test]
    fn opening_pauses_and_takes_the_input() {
        let mut env = Env { class: 7, ..Env::default() };
        let mut st = HelpState::default();
        let fx = open(&mut st, &mut env, 0, false);
        assert!(fx.ends_with(&[HelpEffect::SetPausedByCombat { on: true, reason: 0xd }, HelpEffect::SetInputClass { class: 2 }]));
        assert_eq!((st.page, st.was_paused, st.saved_class), (0, false, 7));
        // Already paused: no pause call, but the flag remembered.
        let mut env = Env { paused: true, class: 1, ..Env::default() };
        let fx = open(&mut st, &mut env, 1, false);
        assert!(!fx.iter().any(|e| matches!(e, HelpEffect::SetPausedByCombat { .. })));
        assert!(st.was_paused);
        // The panel already up: nothing is built and nothing changes but the page.
        let mut env = Env { up: true, ..Env::default() };
        assert!(open(&mut st, &mut env, 2, false).is_empty());
        assert_eq!(st.page, 2);
        // A tutorial page needs the option bit.
        let mut env = Env::default();
        assert!(open(&mut st, &mut env, 4, false).is_empty());
        assert_eq!(st.page, 2);
        env.tutorial = true;
        assert!(!open(&mut st, &mut env, 4, true).is_empty());
        assert_eq!(st.page, 4);
        // A silent call neither pauses nor takes the input.
        assert!(!open(&mut st, &mut env, 5, true).iter().any(|e| matches!(e, HelpEffect::SetInputClass { .. })));
    }

    /// : close gives back what open took; a tutorial run counts its page up from below zero.
    #[test]
    fn closing_gives_the_input_back() {
        let mut env = Env::default();
        let mut st = HelpState { page: 0, chain: false, was_paused: false, saved_class: 3 };
        let fx = close(&mut st, &mut env);
        assert_eq!(
            fx,
            vec![
                HelpEffect::RemovePanel { panel: at::PANEL },
                HelpEffect::ClearBackground,
                HelpEffect::Hide { control: at::HIDE_ON_CLOSE },
                HelpEffect::SetInputClass { class: 3 },
                HelpEffect::SetPausedByCombat { on: false, reason: 0 },
            ]
        );
        // Paused before: the pause stays.
        let mut st = HelpState { page: 2, chain: false, was_paused: true, saved_class: 0 };
        assert!(!close(&mut st, &mut env).iter().any(|e| matches!(e, HelpEffect::SetPausedByCombat { .. })));
        // A run at page -2: the page counts to -1 and the next page is shown, the globals stay.
        let mut st = HelpState { page: -2, chain: true, was_paused: false, saved_class: 3 };
        let fx = close(&mut st, &mut env);
        assert_eq!(st.page, -1);
        assert!(fx.iter().any(|e| matches!(e, HelpEffect::AddPanel { .. })));
        assert!(!fx.iter().any(|e| matches!(e, HelpEffect::SetInputClass { .. })));
        // At page -1 the count reaches 0: shown again; at 0 it does not and the run goes on until 1.
        close(&mut st, &mut env);
        assert_eq!(st.page, 0);
        let fx = close(&mut st, &mut env);
        assert_eq!(st.page, 0);
        assert!(!st.chain);
        assert!(fx.iter().any(|e| matches!(e, HelpEffect::SetInputClass { class: 3 })));
    }

    /// : A and B close; Back ends the run first; other events and small numbers do nothing.
    #[test]
    fn the_overlay_takes_a_b_and_back() {
        let mut env = Env::default();
        for e in [0x27, 0x28] {
            let mut st = HelpState { saved_class: 4, ..HelpState::default() };
            assert!(input(&mut st, &mut env, e).contains(&HelpEffect::SetInputClass { class: 4 }));
        }
        let mut st = HelpState { page: -1, chain: true, saved_class: 4, ..HelpState::default() };
        let fx = input(&mut st, &mut env, 0x2e);
        assert!(!st.chain);
        assert!(fx.contains(&HelpEffect::SetInputClass { class: 4 }), "the run ended, so the close gave the input back");
        let mut st = HelpState::default();
        for e in [0x26, 0x29, 0x2d, 0x2f, 0, -1] {
            assert!(input(&mut st, &mut env, e).is_empty());
        }
    }

    /// : a waiting page opens when its delay has run out, the delay counts down meanwhile
    /// a modal panel up stops both; the tutorial's seconds close it at 0 or below.
    #[test]
    fn a_waiting_page_opens_and_the_tutorial_times_out() {
        let mut env = Env::default();
        let mut st = HelpState::default();
        let mut p = Pending { page: 2, delay: 2, ..Pending::default() };
        assert!(tick(&mut p, &mut st, &mut env, 0.03, true).is_empty());
        assert_eq!((p.page, p.delay), (2, 2), "a modal panel up: nothing counts");
        assert!(tick(&mut p, &mut st, &mut env, 0.03, false).is_empty());
        assert_eq!(p.delay, 1);
        assert!(tick(&mut p, &mut st, &mut env, 0.03, false).is_empty());
        assert_eq!((p.page, p.delay), (2, 0));
        let fx = tick(&mut p, &mut st, &mut env, 0.03, false);
        assert!(fx.iter().any(|e| matches!(e, HelpEffect::AddPanel { .. })));
        assert_eq!((p.page, p.delay, st.page), (-1, -1, 2));
        // The silent flag reaches the open: the tutorial's own controls.
        let mut env = Env { tutorial: true, ..Env::default() };
        let mut p = Pending { page: 5, delay: 0, silent: true, seconds: 0.0 };
        let fx = tick(&mut p, &mut st, &mut env, 0.03, false);
        assert_eq!(fx[0], HelpEffect::Global5);
        // Seconds: 0.25 and 0.25 take it to 0, which closes; with none left nothing runs.
        let mut p = Pending { seconds: 0.25, ..Pending::default() };
        let mut st = HelpState { saved_class: 6, ..HelpState::default() };
        assert!(tick(&mut p, &mut st, &mut env, 0.125, false).is_empty());
        let fx = tick(&mut p, &mut st, &mut env, 0.125, false);
        assert!(fx.contains(&HelpEffect::SetInputClass { class: 6 }));
        assert_eq!(p.seconds, 0.0);
        assert!(tick(&mut p, &mut st, &mut env, 0.125, false).is_empty());
    }
}
