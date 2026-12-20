//! - is the text of the two labels (the timing panel's kind, which the 0x30 message sets):
//! kind 1 0xbe5c without the second line, 5 0xa5c0, 7 0xa5f2, 8 0xa5f1, 9 0xa59d, 10 0xbe5e, 0xb 0xbe5f
//! without it, any other 0x5e4 ("PAUSED"); with it, the second label says 0x21477 ("PRESS <Pause> TO
//! CONTINUE"). The first label takes the height of its text, the second goes under it two pixels lower, the
//! panel's height ends five pixels below the last label, and the button covers [the first label's left, its top
//! its width, the panel's height] (the extent copied before the branch, the second label's
//! place never reaches it)
//! - virtual method: with no minigame the in-game GUI places it; in a minigame it is centred on the
//! window and the first label says 0x5e4; the second 0x21475 ("Press <CancleCombat> to forfeit.") in the swoop
//! race and 0x2147e ("Press <PauseMinigame> to unpause.") in any other minigame
//! - the button: the combat pause flips (`SetPausedByCombat(!was, 4, 0)`) and an auto
//! pause is cleared; virtual method on a press of 0x27 in the swoop race sets GBL_QUIT_SWOOP, clears the pause and
//! removes the panel.
//!
//! Solo mode query (a message box): picks its text, virtual method answers it, virtual method closes
//! it when the game has moved on.

// The cores are standalone ahead of the play loop and the screens that will call them; the tests use them all.
#![allow(dead_code)]

use tsl_gui::mem::MemWorld;
use tsl_gui::obj::{control, manager, panel, text};
use tsl_gui::world::{Mem, Res};

use crate::gui::ResHost;
use crate::gui_menu::{self, Panel};

/// The loads of the constructor, in its order (all added to the panel).
pub const LOADS: [(&str, u32); 3] = [("LBL_PAUSEREASON", 1), ("LBL_PRESS", 1), ("BTN_UNPAUSE", 1)];

/// "PAUSED".
pub const PAUSED: u32 = 0x5e4;
/// The second line of the timing panel.
pub const PRESS_TO_CONTINUE: u32 = 0x21477;
/// virtual method's second lines in a minigame.
pub const FORFEIT: u32 = 0x21475;
pub const UNPAUSE_MINIGAME: u32 = 0x2147e;
/// The minigame state of the swoop race.
pub const SWOOP_RACE: i32 = 1;

/// text for a timing panel kind: the first label's strref, and whether the second label is shown.
pub fn reason(kind: u8) -> (u32, bool) {
    match kind {
        1 => (0xbe5c, false),
        5 => (0xa5c0, true),
        7 => (0xa5f2, true),
        8 => (0xa5f1, true),
        9 => (0xa59d, true),
        10 => (0xbe5e, true),
        0xb => (0xbe5f, false),
        _ => (PAUSED, true),
    }
}

/// An extent: left, top, width, height.
pub type Rect = [i32; 4];

/// What sets: the labels' extents, whether the second one shows, the panel's height and the button's
/// extent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub reason: Rect,
    pub press: Option<Rect>,
    pub panel_height: i32,
    pub button: Rect,
}

/// The layout from the labels' extents as they stand (left, top, width), the heights of their texts, and whether
/// the second shows. The second label keeps its own left and width and goes two pixels under the first's text. The
/// button is the first label's left, top and width (as copied before the branch) with the panel's height.
pub fn layout(reason: [i32; 3], reason_height: i32, press: [i32; 3], press_height: i32, show_press: bool) -> Layout {
    let first = [reason[0], reason[1], reason[2], reason_height];
    let after = reason[1] + 2 + reason_height;
    if show_press {
        let second = [press[0], after, press[2], press_height];
        Layout { reason: first, press: Some(second), panel_height: after + 5 + press_height, button: [reason[0], reason[1], reason[2], after + 5 + press_height] }
    } else {
        Layout { reason: first, press: None, panel_height: reason[1] + 5 + reason_height, button: [reason[0], reason[1], reason[2], reason[1] + 5 + reason_height] }
    }
}

/// How virtual method puts the panel up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Added {
    /// No minigame: (the in-game GUI's own placing).
    Placed,
    /// A minigame: centred on the window, 0x5e4 on the first label, `second` on the second, `glyph` when
    /// (the controller glyph, key 0x79) follows.
    Centred { second: u32, glyph: bool },
}

/// virtual method's choice from the minigame's (None: no minigame).
pub fn added(minigame: Option<i32>) -> Added {
    match minigame {
        None => Added::Placed,
        Some(SWOOP_RACE) => Added::Centred { second: FORFEIT, glyph: true },
        Some(_) => Added::Centred { second: UNPAUSE_MINIGAME, glyph: false },
    }
}

/// The window's centre for a panel of `size` (virtual method: `(window - size) / 2` in C integer division).
pub fn centred(window: (i32, i32), size: (i32, i32)) -> (i32, i32) {
    ((window.0 - size.0) / 2, (window.1 - size.1) / 2)
}

/// What the handlers ask of the client app, in the game's order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// `SetPausedByCombat(on, 4, 0)`.
    SetPausedByCombat(bool),
    /// `SetAutoPaused(0, 0)`.
    ClearAutoPaused,
    /// `CSWGlobalVariableTable::SetValueBoolean("GBL_QUIT_SWOOP", true)`.
    QuitSwoop,
    /// `CSWGuiManager::RemovePanel(this)`.
    RemovePanel,
}

/// the unpause button's 0x27 event (`pressed` is the event's argument; `paused` is
/// GetPausedByCombat, `auto_paused` GetAutoPaused).
pub fn unpause_pressed(pressed: bool, paused: bool, auto_paused: bool) -> Vec<Effect> {
    let mut out = Vec::new();
    if pressed {
        out.push(Effect::SetPausedByCombat(!paused));
        if auto_paused {
            out.push(Effect::ClearAutoPaused);
        }
    }
    out
}

/// virtual method: a press of 0x27 in the swoop race ends it; the base panel then handles the event.
pub fn input(event: u32, pressed: bool, minigame: Option<i32>) -> Vec<Effect> {
    if pressed && event == 0x27 && minigame == Some(SWOOP_RACE) {
        return vec![Effect::QuitSwoop, Effect::SetPausedByCombat(false), Effect::ClearAutoPaused, Effect::RemovePanel];
    }
    Vec::new()
}

/// Flattens embedded `\r`/`\n` breaks in a talk-table pause reason into `" - "` so multi-line
/// auto-pause strings (like `ENEMY SIGHTED!\nPress the Pause key...`) stay on one slim bar.
pub fn flatten_pause_text(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw.len() + 4);
    let mut in_break = false;
    for &b in raw {
        if b == b'\r' || b == b'\n' {
            if !in_break && !out.is_empty() {
                out.extend_from_slice(b" - ");
            }
            in_break = true;
        } else {
            in_break = false;
            out.push(b);
        }
    }
    while out.ends_with(b" - ") {
        out.truncate(out.len() - 3);
    }
    out
}

/// Compact single-line HUD placement for the pause banner: thin height (`text_height + 8`) tucked
/// high near `top_y` and centered horizontally in `window_width` so it stays clear of the target
/// combat queue and upper playfield. Returns `(panel, reason_label, unpause_button)`.
pub fn compact_banner(base_width: i32, text_height: i32, window_width: i32, top_y: i32) -> (Rect, Rect, Rect) {
    let max_w = (window_width * 56 / 100).max(280);
    let panel_w = base_width.max(580).min(max_w);
    let pad_x = 10;
    let pad_y = 3;
    let label_h = text_height.max(16);
    let panel_h = label_h + pad_y * 2;
    let panel_x = (window_width - panel_w) / 2;
    let panel = [panel_x, top_y.max(4), panel_w, panel_h];
    let label = [pad_x, pad_y, (panel_w - pad_x * 2).max(1), label_h];
    let button = [0, 0, panel_w, panel_h];
    (panel, label, button)
}

/// The pause panel built by its constructor.
pub struct Pause {
    pub p: Panel,
    base_width: i32,
}

impl Pause {
    pub fn new(w: &mut MemWorld<ResHost>) -> Res<Pause> {
        let p = gui_menu::build(w, "pause_p", &LOADS)?;
        // this+4 .. : the panel's flags |= 1 (the layout's pixels are the GUI's); both labels pulse (text flags
        // |= 0x40); the button takes no highlight (flags &= ~4).
        let flags = p.panel + panel::FLAGS;
        let f = w.r32(flags)?;
        w.w32(flags, f & !1 | 1)?;
        for tag in ["LBL_PAUSEREASON", "LBL_PRESS"] {
            if let Some(c) = p.get(tag) {
                let at = c + tsl_gui::obj::label::TEXT + text::FLAGS;
                let f = w.r32(at)?;
                w.w32(at, f & !0x40 | 0x40)?;
            }
        }
        if let Some(c) = p.get("BTN_UNPAUSE") {
            let f = w.r32(c + control::FLAGS)?;
            w.w32(c + control::FLAGS, f & !4)?;
        }
        let base_width = gui_menu::extent_of(w, p.panel + panel::EXTENT).map(|e| e[2]).unwrap_or(400);
        Ok(Pause { p, base_width })
    }

    fn ideal_height(&self, w: &mut MemWorld<ResHost>, tag: &str) -> Res<i32> {
        let Some(c) = self.p.get(tag) else { return Ok(0) };
        Ok(w.tcall(0x0041_7840, c + tsl_gui::obj::label::TEXT, &[])? as i32)
    }

    fn put(&self, w: &mut MemWorld<ResHost>, c: u32, r: Rect) -> Res<()> {
        let at = gui_menu::put_extent(w, r)?;
        w.vcall(c, gui_menu::V_SET_EXTENT, &[at])?;
        w.reset_scratch();
        Ok(())
    }

    /// : the texts and the layout.
    pub fn set_kind(&mut self, w: &mut MemWorld<ResHost>, kind: u8) -> Res<Layout> {
        let (strref, show_press) = reason(kind);
        let host_text = |w: &mut MemWorld<ResHost>, s: u32| crate::menu_data::gui_string(&w.host, s);
        let first = host_text(w, strref);
        gui_menu::set_text(w, &self.p, "LBL_PAUSEREASON", &first)?;
        let (Some(a), Some(b), Some(btn)) = (self.p.get("LBL_PAUSEREASON"), self.p.get("LBL_PRESS"), self.p.get("BTN_UNPAUSE")) else { return Ok(Layout { reason: [0; 4], press: None, panel_height: 0, button: [0; 4] }) };
        let h1 = self.ideal_height(w, "LBL_PAUSEREASON")?;
        let ea = gui_menu::extent_of(w, a + control::EXTENT)?;
        // The second label's text is set (and measured) only when it shows; its flag follows.
        let eb = gui_menu::extent_of(w, b + control::EXTENT)?;
        let mut h2 = 0;
        if show_press {
            let second = host_text(w, PRESS_TO_CONTINUE);
            gui_menu::set_text(w, &self.p, "LBL_PRESS", &second)?;
            h2 = self.ideal_height(w, "LBL_PRESS")?;
        }
        gui_menu::set_visible(w, &self.p, "LBL_PRESS", show_press)?;
        let l = layout([ea[0], ea[1], ea[2]], h1, [eb[0], eb[1], eb[2]], h2, show_press);
        self.put(w, a, l.reason)?;
        if let Some(r) = l.press {
            self.put(w, b, r)?;
        }
        let pe = gui_menu::extent_of(w, self.p.panel + panel::EXTENT)?;
        self.put(w, self.p.panel, [pe[0], pe[1], pe[2], l.panel_height])?;
        self.put(w, btn, l.button)?;
        Ok(l)
    }

    /// Compact single-line HUD layout positioned high at `top_y` (below `LBL_CMBTMSGBG` in combat,
    /// near the top edge out of combat) so the PAUSED indicator never blocks the combat queue.
    pub fn set_kind_compact(&mut self, w: &mut MemWorld<ResHost>, kind: u8, window_width: i32, top_y: i32) -> Res<Rect> {
        let (strref, show_press) = reason(kind);
        let mut combined = flatten_pause_text(&crate::menu_data::gui_string(&w.host, strref));
        if show_press {
            let second = flatten_pause_text(&crate::menu_data::gui_string(&w.host, PRESS_TO_CONTINUE));
            if !second.is_empty() {
                if !combined.is_empty() {
                    combined.extend_from_slice(b" - ");
                }
                combined.extend_from_slice(&second);
            }
        }
        let (Some(a), Some(btn)) = (self.p.get("LBL_PAUSEREASON"), self.p.get("BTN_UNPAUSE")) else {
            return Ok([0; 4]);
        };
        let (pre_panel, pre_label, _) = compact_banner(self.base_width, 18, window_width, top_y);
        self.put(w, a, pre_label)?;
        gui_menu::set_text(w, &self.p, "LBL_PAUSEREASON", &combined)?;
        gui_menu::set_visible(w, &self.p, "LBL_PRESS", false)?;
        let h1 = self.ideal_height(w, "LBL_PAUSEREASON")?;
        let (panel_rect, label_rect, btn_rect) = compact_banner(pre_panel[2], h1, window_width, top_y);
        self.put(w, a, label_rect)?;
        self.put(w, self.p.panel, panel_rect)?;
        self.put(w, btn, btn_rect)?;
        Ok(panel_rect)
    }

    /// virtual method in a minigame: centred, the texts of [`added`]. `None` for no minigame leaves the placing to the
    /// in-game GUI.
    pub fn added(&mut self, w: &mut MemWorld<ResHost>, minigame: Option<i32>) -> Res<Added> {
        let a = added(minigame);
        if let Added::Centred { second, .. } = a {
            let m = w.manager;
            let window = (i32::from(w.r16(m + manager::WIDTH)? as i16), i32::from(w.r16(m + manager::HEIGHT)? as i16));
            let e = gui_menu::extent_of(w, self.p.panel + panel::EXTENT)?;
            let (x, y) = centred(window, (e[2], e[3]));
            self.put(w, self.p.panel, [x, y, e[2], e[3]])?;
            gui_menu::set_strref(w, &self.p, "LBL_PAUSEREASON", PAUSED)?;
            let t = crate::menu_data::gui_string(&w.host, second);
            gui_menu::set_text(w, &self.p, "LBL_PRESS", &t)?;
        }
        Ok(a)
    }
}

// --- the solo mode query ----------------------------------------------------------------------------------

/// : the question. `stealth` is the argument (the query comes from the stealth button)
/// `solo` the party table's; `hidden` the player creature's bit 0.
pub fn solo_text(stealth: bool, solo: bool, hidden: bool) -> u32 {
    if stealth {
        0x9402
    } else if !solo {
        0x9401
    } else if !hidden {
        0x9403
    } else {
        0x9404
    }
}

/// What virtual method asks, in order, when the box is answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Solo {
    /// : CClientExoAppInternal::TogglePartyFollow.
    TogglePartyFollow,
    /// : the stealth request sent after the toggle.
    StealthRequest,
    /// : the box closed (the pause standalone unless the screen holds it, the modal popped, the panel
    /// destroyed, the input class back to 1).
    Close,
}

/// virtual method: `accept` events (0x27, 0x2d and 0x1f6) toggle solo mode, asking for stealth afterwards when the
/// query was made for it and there is a player; 0x28, 0x2e and 0x1f7 only close; anything else, or a release, is
/// the message box's (`None`).
pub fn solo_input(event: u32, pressed: bool, stealth_query: bool, have_player: bool) -> Option<Vec<Solo>> {
    if !pressed {
        return None;
    }
    match event {
        0x27 | 0x2d | 0x1f6 => {
            let mut out = vec![Solo::TogglePartyFollow];
            if have_player && stealth_query {
                out.push(Solo::StealthRequest);
            }
            out.push(Solo::Close);
            Some(out)
        }
        0x28 | 0x2e | 0x1f7 => Some(vec![Solo::Close]),
        _ => None,
    }
}

pub fn solo_destroyed(gui_busy: bool, area_busy: bool, area_not_ready: bool, player: Option<Player>) -> bool {
    if gui_busy || area_busy || area_not_ready {
        return true;
    }
    match player {
        None => false,
        Some(p) => p.dead || (p.has_stats && p.hit_points < 1),
    }
}

/// What virtual method reads of the server creature of the player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Player {
    /// The virtual answered nonzero (dead).
    pub dead: bool,
    /// (index 0x46b) is set.
    pub has_stats: bool,
    /// The virtual (current hit points).
    pub hit_points: i32,
}

// --- the examine panel ------------------------------------------------------------------------------------

/// CSWGuiExamine, a message box whose button says "Close" (strref 0x62e) and that cannot be cancelled.
pub const EXAMINE_BUTTON: u32 = 0x62e;

/// What virtual method asks when the examine panel is answered, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Examine {
    /// `CSWGuiManager::PlayGuiSound(0)`.
    Sound(u32),
    /// on the in-game GUI: with the examine panel up, its modal popped and the panel removed
    /// the input class 2 when the panel's is 1 and 0 otherwise.
    Close,
}

/// virtual method: a press of accept, back or the two menu keys (0x27, 0x28, 0x2d, 0x2e) closes it; anything else is
/// the message box's (`None`).
pub fn examine_input(event: u32, pressed: bool) -> Option<Vec<Examine>> {
    if pressed && matches!(event, 0x27 | 0x28 | 0x2d | 0x2e) {
        Some(vec![Examine::Sound(0), Examine::Close])
    } else {
        None
    }
}

pub fn examine_input_class(flag: i32) -> u32 {
    if flag == 1 { 2 } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// switch, case by case: the kinds with a strref and the ones with no second line.
    #[test]
    fn the_kinds_pick_their_text() {
        assert_eq!(reason(1), (0xbe5c, false));
        assert_eq!(reason(5), (0xa5c0, true));
        assert_eq!(reason(7), (0xa5f2, true));
        assert_eq!(reason(8), (0xa5f1, true));
        assert_eq!(reason(9), (0xa59d, true));
        assert_eq!(reason(10), (0xbe5e, true));
        assert_eq!(reason(0xb), (0xbe5f, false));
        for k in [0, 2, 3, 4, 6, 12, 255] {
            assert_eq!(reason(k), (0x5e4, true), "{k}");
        }
    }

    /// The vertical stack: the first label takes its text's height, the second sits two pixels under it, the
    /// panel ends five under the last label, and the button covers the first label's left, top and width.
    #[test]
    fn the_labels_stack_and_the_panel_ends_under_the_last() {
        let l = layout([10, 20, 300], 40, [12, 99, 280], 18, true);
        assert_eq!(l.reason, [10, 20, 300, 40]);
        assert_eq!(l.press, Some([12, 62, 280, 18]));
        assert_eq!(l.panel_height, 62 + 5 + 18);
        assert_eq!(l.button, [10, 20, 300, 85]);
        let one = layout([10, 20, 300], 40, [12, 99, 280], 18, false);
        assert_eq!(one.press, None);
        assert_eq!(one.panel_height, 20 + 5 + 40);
        assert_eq!(one.button, [10, 20, 300, 65]);
    }

    #[test]
    fn a_minigame_centres_the_panel_with_the_swoop_races_forfeit_line() {
        assert_eq!(added(None), Added::Placed);
        assert_eq!(added(Some(1)), Added::Centred { second: 0x21475, glyph: true });
        assert_eq!(added(Some(0)), Added::Centred { second: 0x2147e, glyph: false });
        assert_eq!(added(Some(3)), Added::Centred { second: 0x2147e, glyph: false });
        // C division truncates toward zero: a panel wider than the window sits at a negative half.
        assert_eq!(centred((1280, 720), (400, 101)), (440, 309));
        assert_eq!(centred((640, 480), (701, 100)), (-30, 190));
    }

    #[test]
    fn the_button_flips_the_pause_and_clears_an_auto_pause() {
        assert_eq!(unpause_pressed(true, false, true), vec![Effect::SetPausedByCombat(true), Effect::ClearAutoPaused]);
        assert_eq!(unpause_pressed(true, true, false), vec![Effect::SetPausedByCombat(false)]);
        assert!(unpause_pressed(false, true, true).is_empty());
    }

    #[test]
    fn a_press_in_the_swoop_race_quits_it() {
        assert_eq!(input(0x27, true, Some(1)), vec![Effect::QuitSwoop, Effect::SetPausedByCombat(false), Effect::ClearAutoPaused, Effect::RemovePanel]);
        assert!(input(0x27, true, Some(2)).is_empty());
        assert!(input(0x27, true, None).is_empty());
        assert!(input(0x28, true, Some(1)).is_empty());
        assert!(input(0x27, false, Some(1)).is_empty());
    }

    /// : the stealth query's own text; else solo off asks to turn it on, solo on asks to turn it off
    /// with the stealth warning when the player is hidden.
    #[test]
    fn the_solo_question() {
        assert_eq!(solo_text(true, false, false), 0x9402);
        assert_eq!(solo_text(true, true, true), 0x9402);
        assert_eq!(solo_text(false, false, true), 0x9401);
        assert_eq!(solo_text(false, true, false), 0x9403);
        assert_eq!(solo_text(false, true, true), 0x9404);
    }

    #[test]
    fn the_solo_answers() {
        assert_eq!(solo_input(0x27, true, true, true), Some(vec![Solo::TogglePartyFollow, Solo::StealthRequest, Solo::Close]));
        assert_eq!(solo_input(0x2d, true, false, true), Some(vec![Solo::TogglePartyFollow, Solo::Close]));
        assert_eq!(solo_input(0x1f6, true, true, false), Some(vec![Solo::TogglePartyFollow, Solo::Close]));
        for e in [0x28, 0x2e, 0x1f7] {
            assert_eq!(solo_input(e, true, true, true), Some(vec![Solo::Close]));
        }
        assert_eq!(solo_input(0x31, true, true, true), None);
        assert_eq!(solo_input(0x27, false, true, true), None);
    }

    #[test]
    fn the_solo_query_goes_when_the_game_moves_on() {
        let alive = Some(Player { dead: false, has_stats: true, hit_points: 10 });
        assert!(!solo_destroyed(false, false, false, alive));
        assert!(solo_destroyed(true, false, false, alive));
        assert!(solo_destroyed(false, true, false, alive));
        assert!(solo_destroyed(false, false, true, alive));
        assert!(!solo_destroyed(false, false, false, None));
        assert!(solo_destroyed(false, false, false, Some(Player { dead: true, has_stats: true, hit_points: 10 })));
        assert!(solo_destroyed(false, false, false, Some(Player { dead: false, has_stats: true, hit_points: 0 })));
        // Without stats the hit points are not asked: it stays.
        assert!(!solo_destroyed(false, false, false, Some(Player { dead: false, has_stats: false, hit_points: 0 })));
    }

    /// Over the install: the panel has its three controls; the kinds lay the labels out as the core says.
    #[test]
    fn the_panel_lays_itself_out() {
        let Some(game) = tsl_render::steam_install() else { return };
        let mut w = crate::gui::Gui::world(&game, None, 1280, 720).expect("world");
        let mut p = Pause::new(&mut w).expect("pause");
        for (tag, _) in LOADS {
            assert!(p.p.get(tag).is_some(), "{tag}");
        }
        let l = p.set_kind(&mut w, 0).expect("kind 0");
        let a = gui_menu::extent_of(&mut w, p.p.get("LBL_PAUSEREASON").unwrap() + control::EXTENT).unwrap();
        assert_eq!(a, l.reason);
        assert_eq!(gui_menu::extent_of(&mut w, p.p.get("LBL_PRESS").unwrap() + control::EXTENT).unwrap(), l.press.unwrap());
        assert_eq!(gui_menu::extent_of(&mut w, p.p.panel + panel::EXTENT).unwrap()[3], l.panel_height);
        let t = gui_menu::text_of(&mut w, tsl_gui::snapshot::Class::Label, p.p.get("LBL_PAUSEREASON").unwrap());
        assert_eq!(t, "PAUSED");
        let one = p.set_kind(&mut w, 1).expect("kind 1");
        assert!(one.press.is_none());
        let t = gui_menu::text_of(&mut w, tsl_gui::snapshot::Class::Label, p.p.get("LBL_PAUSEREASON").unwrap());
        assert!(t.starts_with("ENEMY SIGHTED!"), "{t}");
        // A minigame centres the panel on the window.
        p.added(&mut w, Some(1)).unwrap();
        let e = gui_menu::extent_of(&mut w, p.p.panel + panel::EXTENT).unwrap();
        assert_eq!((e[0], e[1]), centred((1280, 720), (e[2], e[3])));
        let t = gui_menu::text_of(&mut w, tsl_gui::snapshot::Class::Label, p.p.get("LBL_PRESS").unwrap());
        assert!(t.starts_with("Press "), "{t}");
    }

    #[test]
    fn compact_banner_is_thin_centered_and_high() {
        assert_eq!(
            flatten_pause_text(b"ENEMY SIGHTED!\nPress the Pause key to continue"),
            b"ENEMY SIGHTED! - Press the Pause key to continue"
        );
        let (panel, label, btn) = compact_banner(400, 18, 1280, 48);
        assert_eq!(panel[1], 48, "sits right below the combat mode banner");
        assert!(panel[3] <= 26, "single-line banner must be slim, got {}px", panel[3]);
        assert_eq!(panel[0], (1280 - panel[2]) / 2, "horizontally centered");
        assert_eq!(label[1], 3);
        assert_eq!(label[2], panel[2] - 20);
        assert_eq!(btn, [0, 0, panel[2], panel[3]]);

        let (oob_panel, _, _) = compact_banner(400, 18, 1280, 6);
        assert_eq!(oob_panel[1], 6, "out-of-combat banner sits near the very top");
        assert!(oob_panel[1] + oob_panel[3] <= 34);
    }

    #[test]
    fn the_examine_panel_closes_on_the_four_keys() {
        for e in [0x27, 0x28, 0x2d, 0x2e] {
            assert_eq!(examine_input(e, true), Some(vec![Examine::Sound(0), Examine::Close]));
            assert_eq!(examine_input(e, false), None);
        }
        assert_eq!(examine_input(0x31, true), None);
        assert_eq!((examine_input_class(1), examine_input_class(0), examine_input_class(2)), (2, 0, 0));
    }
}
