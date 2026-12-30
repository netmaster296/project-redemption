//! The conversation window standalone (`redemption --gui dialog`), and the API the dialogue code
//! drives it with (`run_conversation`, `show_dialog`).
//!
//! What isn't the game's: the letterbox bars' extents come from CGuiInGame (not read yet; here
//! the top bar ends where the DialogTop panel does, as sets it, and the bottom bar
//! starts at the reply panel); the reply under the mouse or the keys is coloured with the
//! highlight colour, as the labels' event 0 and 1 handlers do when
//! the framework fires them; and the tokens the talk table's ParseStr asks the game's
//! CSWTlkTable::GetTokenValue for come from `Player` (name, gender) here.

use std::collections::HashMap;
use std::path::Path;

use tsl_gui::mem::MemWorld;
#[cfg(test)]
use tsl_gui::mem::Draw;
use tsl_gui::obj::{control, listbox, manager, panel, text};
use tsl_gui::snapshot::Class;
use tsl_gui::world::{Mem, Res, World};


use crate::gui::ResHost;
use tsl_render::tlk_tokens;

#[path = "tlk_parse.rs"]
#[allow(dead_code)]
mod tlk_parse;

pub use tlk_parse::Tokens;

const F_GET_SAFE_MARGIN: u32 = 0x0041_1f30;
const F_PANEL_SET_EXTENT: u32 = 0x0040_e980;
const F_PANEL_ADD_CONTROL: u32 = 0x0040_fd80;
const F_PANEL_SET_ACTIVE_CONTROL: u32 = 0x0040_ec00;
const F_PANEL_HANDLE_INPUT: u32 = 0x0040_eaa0;
const F_ADD_PANEL: u32 = 0x0041_0530;
const F_REMOVE_PANEL: u32 = 0x0041_0670;
const F_MOUSE_MOVE: u32 = 0x0041_2c00;
const F_LABEL_INITIALIZE: u32 = 0x0041_97d0;
const F_TEXT_PARAMS_CTOR: u32 = 0x0041_6aa0;
const F_BORDER_PARAMS_CTOR: u32 = 0x0041_43d0;
const F_SET_TEXT: u32 = 0x0041_6e30;
const F_SET_FONT_RENAME: u32 = 0x0041_6e10;
const F_SET_COLOR: u32 = 0x0041_7010;
const F_LB_SET_ITEMS: u32 = 0x0041_fc30;
const F_LB_SET_SELECTED: u32 = 0x0041_e870;
const F_LB_HIT_LOCAL: u32 = 0x0041_fe90;
const F_RELEASE_MOUSE: u32 = 0x0041_0240;
/// Control dispatch table slots: SetExtent, Initialize like another label.
const V_SET_EXTENT: u32 = 0x04;
const V_INITIALIZE_LIKE: u32 = 0x98;
/// CSWGuiText's GetIdealHeight.
const V_IDEAL_HEIGHT: u32 = 0x08;
/// CSWGuiLabel's CSWGuiTextParams (its text + 0x18).
const LABEL_PARAMS: u32 = 0xf0;
/// 2.3333330154418945: the cinematic aspect (2.33:1) the bars leave between them.
const CINEMA_ASPECT: f64 = 2.333_333_015_441_894_5;
/// The reply labels CSWGuiDialog has (0x1e).
const MAX_REPLIES: usize = 30;
/// The conversation's text colour and the
/// highlight.
const NORMAL: [f32; 3] = [0.1, 0.7, 0.55];

/// Input events.
pub const EV_UP: u32 = 0x31;
pub const EV_DOWN: u32 = 0x32;
pub const EV_ACCEPT: u32 = 0x27;
pub const EV_WHEEL_UP: u32 = 0x1f4;
pub const EV_WHEEL_DOWN: u32 = 0x1f5;
/// Reply n's number key: 0xfe + n (keys 1 to 9).
pub const EV_REPLY_1: u32 = 0xfe;
/// The left button down: the manager's sends it to every panel in the dialogue's input class (3); during
/// a line virtual method skips it as it skips accept.
pub const EV_LEFT_DOWN: u32 = 0x1f9;

/// _ftol2 as the game runs it (SSE2 present: cvttsd2si, truncation).
fn ftol(x: f64) -> i32 {
    x as i32
}

/// : the GUI's scale for the window width: 1 + 0.5 per whole 1024 pixels past
/// 1022 (stored as f32).
fn gui_scale(width: i32) -> f32 {
    let over = (width - 0x3fe).max(0) / 1024;
    (over as f32) * 0.5 + 1.0
}

/// The text the game would show for `text`: Windows-1252 bytes ('?' for anything else).
pub fn bytes_of(text: &str) -> Vec<u8> {
    tsl_formats::text::encode(text)
}

/// The player the talk table's tokens are about (CSWTlkTable::GetTokenValue asks the player
/// creature; standalone has none, so these stand in).
#[derive(Clone, Debug)]
pub struct Player {
    pub first_name: String,
    pub last_name: String,
    pub female: bool,
    /// Values for any other token (by its StringTokens.2da name), e.g. "Class".
    pub other: HashMap<String, String>,
    /// SetCustomToken's table: <CUSTOMnn>.
    pub custom: HashMap<u32, String>,
    /// The creature stats the object cases read (tlk_tokens::Stats): race 6 (human), the
    /// first class 0 at level 1, a neutral alignment.
    pub stats: tlk_tokens::Stats,
    /// racialtypes.2da's and classes.2da's strrefs by row (see [`rules_strrefs`]); empty
    /// until filled, which reads as -1 (an empty text).
    pub rules: RulesStrrefs,
    /// The module's calendar fields.
    pub module: tlk_tokens::Module,
    /// The table's skip flag and flag word, which codes 19 to 22 move.
    pub skip: std::cell::Cell<u32>,
    pub flags: std::cell::Cell<u32>,
}

/// CSWRules' races (Name, ConverName, ConverNameLower) and classes (Name, Lower) strrefs.
#[derive(Clone, Debug, Default)]
pub struct RulesStrrefs {
    pub races: Vec<[u32; 3]>,
    pub classes: Vec<[u32; 2]>,
}

impl Default for Player {
    fn default() -> Player {
        Player {
            first_name: "Meetra".into(),
            last_name: "Surik".into(),
            female: true,
            other: HashMap::new(),
            custom: HashMap::new(),
            stats: tlk_tokens::Stats { race: 6, subrace: Vec::new(), gender: 1, alignment: 50, class: 0, level: 1 },
            rules: RulesStrrefs::default(),
            module: tlk_tokens::Module::default(),
            skip: std::cell::Cell::new(0),
            flags: std::cell::Cell::new(0),
        }
    }
}

/// racialtypes.2da's Name, ConverName and ConverNameLower and classes.2da's Name and Lower
/// strrefs by row, as rules_load.rs reads them (a missing cell is -1, here u32::MAX).
pub fn rules_strrefs(host: &mut ResHost) -> RulesStrrefs {
    let mut out = RulesStrrefs::default();
    let read = |host: &mut ResHost, name: &str, cols: &[&str]| -> Vec<Vec<u32>> {
        let Some(data) = host.res.read(name, "2da").ok().flatten() else { return Vec::new() };
        let Ok(t) = tsl_formats::twoda::TwoDA::parse(&data) else { return Vec::new() };
        (0..t.rows()).map(|row| cols.iter().map(|c| t.get(row, c).and_then(|v| v.parse::<i32>().ok()).unwrap_or(-1) as u32).collect()).collect()
    };
    out.races = read(host, "racialtypes", &["name", "convername", "convernamelower"]).into_iter().map(|v| [v[0], v[1], v[2]]).collect();
    out.classes = read(host, "classes", &["name", "lower"]).into_iter().map(|v| [v[0], v[1]]).collect();
    out
}

/// StringTokens.2da's rows by name (tlk_tokens::Entry: action code, strref1..4, default).
pub type TokenTable = HashMap<Vec<u8>, tlk_tokens::Entry>;

/// GetTokenValue's world for standalone: the player stands in for the table's object, the
/// talk table answers the strrefs.
struct StandaloneWorld<'a> {
    player: &'a Player,
    tlk: &'a dyn Fn(u32) -> Vec<u8>,
}

impl tlk_tokens::TokenWorld for StandaloneWorld<'_> {
    fn gui_string(&mut self, strref: u32) -> Vec<u8> {
        // A strref past the table is empty (the standalone talk table answers the same).
        if strref == u32::MAX { Vec::new() } else { (self.tlk)(strref) }
    }
    fn simple_string(&mut self, strref: u32) -> Vec<u8> {
        self.gui_string(strref)
    }
    fn fetch(&mut self, strref: u32) -> Vec<u8> {
        self.gui_string(strref)
    }
    fn object(&mut self) -> tlk_tokens::Object {
        let mut stats = self.player.stats.clone();
        stats.gender = u8::from(self.player.female);
        tlk_tokens::Object::Creature(stats)
    }
    fn pc_name(&mut self) -> Vec<u8> {
        bytes_of(format!("{} {}", self.player.first_name, self.player.last_name).trim())
    }
    fn race(&mut self, race: u16) -> [u32; 3] {
        self.player.rules.races.get(usize::from(race)).copied().unwrap_or([u32::MAX; 3])
    }
    fn class(&mut self, class: u8) -> [u32; 2] {
        self.player.rules.classes.get(usize::from(class)).copied().unwrap_or([u32::MAX; 2])
    }
    fn module(&mut self) -> tlk_tokens::Module {
        self.player.module
    }
    fn key_event(&mut self, _id: i32) -> Option<tlk_tokens::KeyEvent> {
        None
    }
    fn display_key(&mut self, _key: i32) -> Vec<u8> {
        Vec::new()
    }
    fn option_5c(&mut self) -> u32 {
        0
    }
    fn bounty(&mut self) -> u8 {
        0
    }
}

/// ParseStr's token values for standalone: CSWTlkTable::GetTokenValue itself (tlk_tokens.rs,
/// every action code) over [`StandaloneWorld`], with `Player::other` ahead of it for tokens
/// a caller sets by name; a token StringTokens.2da does not have is
/// <UNRECOGNIZED TOKEN> as the game shows it.
pub struct StandaloneTokens<'a> {
    pub player: &'a Player,
    pub table: &'a TokenTable,
    pub tlk: &'a dyn Fn(u32) -> Vec<u8>,
}

impl Tokens for StandaloneTokens<'_> {
    fn skipping(&mut self) -> bool {
        self.player.skip.get() != 0
    }
    fn custom(&mut self, number: u32) -> Option<Vec<u8>> {
        self.player.custom.get(&number).map(|t| bytes_of(t))
    }
    fn named(&mut self, name: &[u8]) -> Option<Vec<u8>> {
        let key = String::from_utf8_lossy(name).into_owned();
        if let Some(v) = self.player.other.get(&key) {
            return Some(bytes_of(v));
        }
        let entry = *self.table.get(name)?;
        let mut state = tlk_tokens::TableState { gender: u8::from(self.player.female), skip: self.player.skip.get(), flags: self.player.flags.get() };
        let mut world = StandaloneWorld { player: self.player, tlk: self.tlk };
        let mut out = tlk_tokens::UNRECOGNIZED.to_vec();
        tlk_tokens::get_token_value(&mut state, &mut world, &entry, &mut out);
        self.player.skip.set(state.skip);
        Some(out)
    }
}

/// StringTokens.2da (token, actioncode, default, strref1..4).
pub fn token_table(host: &mut ResHost) -> TokenTable {
    let mut table = HashMap::new();
    let Some(data) = host.res.read("stringtokens", "2da").ok().flatten() else { return table };
    let Ok(t) = tsl_formats::twoda::TwoDA::parse(&data) else { return table };
    for row in 0..t.rows() {
        let cell = |col: &str| t.get(row, col).and_then(|v| v.parse::<i32>().ok()).unwrap_or(-1);
        if let Some(name) = t.get(row, "token") {
            let entry = tlk_tokens::Entry { action: cell("actioncode"), strref: [cell("strref1"), cell("strref2"), cell("strref3"), cell("strref4")], default: cell("default") };
            table.insert(name.as_bytes().to_vec(), entry);
        }
    }
    table
}

/// A line as the game shows it: ParseStr over
/// the text, with `tokens`.
pub fn substitute(text: &[u8], tokens: &mut impl Tokens) -> Vec<u8> {
    tlk_parse::parse(text, tokens).text.unwrap_or_else(|| text.to_vec())
}

/// The conversation window's objects and state.
pub struct Dialog {
    /// The reply panel (CSWGuiDialogCinematic), its list box and message label.
    pub panel: u32,
    pub list: u32,
    pub message: u32,
    /// CSWGuiDialog's thirty reply labels.
    pub labels: Vec<u32>,
    /// CSWGuiDialogTop and its label.
    pub top: u32,
    pub top_label: u32,
    /// The letterbox bars (in-game GUI panels: black).
    pub bar_top: u32,
    pub bar_bottom: u32,
    /// How many replies are up and which are shown (their labels, in order).
    pub count: usize,
    shown: Vec<usize>,
    /// The reply the keys are on.
    pub current: i32,
    /// Message mode: the speaker's line in the bottom panel, no replies.
    pub message_mode: bool,
    top_added: bool,
    /// Top-panel line deferred while the top letterbox bar is still sliding in (R2-09).
    pending_top: Option<Vec<u8>>,
    highlighted: Option<u32>,
    scale: f32,
    margin: (i32, i32),
    /// The computer terminal window (gui_computer.rs), built the first time a conversation with a DLG of
    /// ConversationType 1 is up, and whether it is the window this conversation shows.
    computer: Option<Box<crate::gui_computer::Computer>>,
    computer_on: bool,
    /// CSWGuiDialog's own fields and small virtuals (tsl-render dialog_window.rs:, the
    /// two controls' visible bits), which the line with no replies and the picks go through.
    pub window: tsl_render::dialog_window::Window,
    /// CClientOptions bit 2 (Subtitles), as the caller's options hold it.
    pub subtitles: bool,
    /// The in-game GUI's (`InGameDialog::reading`): the entry's arrival sets it, virtual method reads and zeroes it.
    pub reading: u32,
    pub camera_dialog: bool,
    pub bars: Bars,
    window_added: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Bars {
    pub top: crate::gui_letterbox::Letterbox,
    pub bottom: crate::gui_letterbox::Letterbox,
    pub whole: crate::gui_letterbox::Letterbox,
    pub added: [bool; 3],
    /// The frames and seconds since the slide began, for the log.
    pub frames: u32,
    pub seconds: f32,
}

/// What a frame of the bars did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BarsFrame {
    /// The top bar settled this frame.
    pub top_settled: bool,
    pub bottom_arrived: bool,
}

impl Bars {
    pub fn new(window: (i32, i32), scale: f32) -> Bars {
        let l = crate::gui_letterbox::Letterbox::new(window, scale);
        Bars { top: l, bottom: l, whole: l, added: [false; 3], frames: 0, seconds: 0.0 }
    }
}

/// The window's calls out (dialog_window.rs's hosts) over the viewer's GUI memory: the cinematic window's controls,
/// its top panel and bottom bar. The first memory error stops the rest and is handed back.
struct WindowHost<'a> {
    w: &'a mut MemWorld<ResHost>,
    panel: u32,
    message: u32,
    top: u32,
    top_label: u32,
    bar_top: u32,
    bar_bottom: u32,
    margin: (i32, i32),
    top_added: &'a mut bool,
    subtitles: bool,
    reading: &'a mut u32,
    picked: Option<i32>,
    err: Option<tsl_gui::world::Stop>,
    /// The in-game GUI's IsCameraDialog and its bars (`Dialog::camera_dialog`): None without an in-game GUI.
    bars: Option<&'a mut Bars>,
}

impl WindowHost<'_> {
    fn ok<T: Default>(&mut self, r: Res<T>) -> T {
        match r {
            Ok(v) => v,
            Err(e) => {
                self.err.get_or_insert(e);
                T::default()
            }
        }
    }
}

impl tsl_render::dialog_window::Host for WindowHost<'_> {
    /// CGuiInGame::IsCameraDialog: the cinematic window up in `--play` (`Dialog::camera_dialog`); without an
    /// in-game GUI (the standalone window) there is none to ask, and no line waits.
    fn is_camera_dialog(&mut self) -> bool {
        self.bars.is_some()
    }
    fn subtitles(&mut self) -> bool {
        self.subtitles
    }
    fn reading(&mut self) -> u32 {
        *self.reading
    }
    fn clear_reading(&mut self) {
        *self.reading = 0;
    }
    fn set_message_text(&mut self, text: &[u8]) {
        let r = set_text(self.w, self.message, text);
        self.ok(r)
    }
    /// Steam's achievements: nothing here.
    fn achievement_pick(&mut self, _n: i32) {}
    fn achievements_close(&mut self) {}
    /// The pick handed back to the conversation's caller, which runs the selection.
    fn queue_selection(&mut self, n: i32, _count: i32, _flag: u32) {
        self.picked = Some(n);
    }
    fn update_dialog(&mut self) {}
}

impl tsl_render::dialog_window::CinematicHost for WindowHost<'_> {
    fn message_extent(&mut self) -> [i32; 4] {
        let r = extent(self.w, self.message);
        self.ok(r)
    }
    fn message_ideal_height(&mut self) -> i32 {
        let r = self.w.vcall(self.message + tsl_gui::obj::label::TEXT, V_IDEAL_HEIGHT, &[]);
        self.ok(r) as i32
    }
    fn set_message_extent(&mut self, e: [i32; 4]) {
        let r = set_extent(self.w, self.message, e);
        self.ok(r)
    }
    fn window_extent(&mut self) -> [i32; 4] {
        let r = extent(self.w, self.panel);
        self.ok(r)
    }
    fn set_window_top_and_height(&mut self, top: i32, height: i32) {
        let r = self.w.wi32(self.panel + 8, top).and_then(|_| self.w.wi32(self.panel + 0x10, height));
        self.ok(r)
    }
    fn gui_size(&mut self) -> (i16, i16) {
        let r = screen_size(self.w);
        let (a, b) = self.ok(r);
        (a as i16, b as i16)
    }
    /// on the bottom bar: with the in-game GUI's bars, its layout (gui_letterbox.rs
    /// `Letterbox::layout`: while it slides only the target's reach, once settled target and extent); without them the
    /// bar stands where it is put.
    fn bottom_bar_layout(&mut self, left: i32, top: i32, width: i32, height: i32) {
        let r = match self.bars.as_deref_mut() {
            Some(b) => {
                b.bottom.layout(left, top, width, height);
                let e = b.bottom.extent;
                set_panel_extent(self.w, self.bar_bottom, e)
            }
            None => set_panel_extent(self.w, self.bar_bottom, [left, top, width, height]),
        };
        self.ok(r)
    }
    fn set_top_text(&mut self, text: &[u8]) {
        let r = top_text(self.w, self.top, self.top_label, self.bar_top, self.margin, self.bars.as_deref_mut(), text);
        self.ok(r)
    }
    fn top_panel_present(&mut self) -> bool {
        *self.top_added
    }
    fn remove_top_panel(&mut self) {
        let m = self.w.manager;
        let r = self.w.tcall(F_REMOVE_PANEL, m, &[self.top]);
        self.ok(r);
        *self.top_added = false;
    }
}

fn screen_size(w: &mut MemWorld<ResHost>) -> Res<(i32, i32)> {
    let m = w.manager;
    Ok((w.r16(m + manager::WIDTH)? as i16 as i32, w.r16(m + manager::HEIGHT)? as i16 as i32))
}

fn extent(w: &mut MemWorld<ResHost>, at: u32) -> Res<[i32; 4]> {
    Ok([w.ri32(at + 4)?, w.ri32(at + 8)?, w.ri32(at + 0xc)?, w.ri32(at + 0x10)?])
}

/// `obj`'s SetExtent with `e`.
fn set_extent(w: &mut MemWorld<ResHost>, obj: u32, e: [i32; 4]) -> Res<()> {
    let at = w.scratch(16)?;
    for (i, v) in e.iter().enumerate() {
        w.wi32(at + 4 * i as u32, *v)?;
    }
    w.vcall(obj, V_SET_EXTENT, &[at])?;
    Ok(())
}

fn vector(w: &mut MemWorld<ResHost>, v: [f32; 3]) -> Res<u32> {
    let at = w.scratch(12)?;
    for (i, c) in v.iter().enumerate() {
        w.wf32(at + 4 * i as u32, *c)?;
    }
    Ok(at)
}

pub(crate) fn set_text(w: &mut MemWorld<ResHost>, label: u32, text: &[u8]) -> Res<()> {
    let s = w.scratch(8)?;
    w.exo_init(s, text)?;
    w.tcall(F_SET_TEXT, label + LABEL_PARAMS, &[s])?;
    Ok(())
}

fn set_color(w: &mut MemWorld<ResHost>, label: u32, colour: [f32; 3]) -> Res<()> {
    let v = vector(w, colour)?;
    w.tcall(F_SET_COLOR, label + LABEL_PARAMS, &[v])?;
    Ok(())
}

pub(crate) fn flag(w: &mut MemWorld<ResHost>, obj: u32, bit: u32, on: bool) -> Res<()> {
    w.wbits(obj + control::FLAGS, bit, if on { bit } else { 0 })
}

/// A black letterbox bar: a panel.
fn letterbox(w: &mut MemWorld<ResHost>) -> Res<u32> {
    let p = w.new_panel()?;
    for i in 0..3 {
        w.wf32(p + panel::COLOR + 4 * i, 0.0)?;
    }
    w.wf32(p + panel::ALPHA, 1.0)?;
    Ok(p)
}

fn top_text(w: &mut MemWorld<ResHost>, top: u32, top_label: u32, bar_top: u32, margin: (i32, i32), bars: Option<&mut Bars>, text: &[u8]) -> Res<()> {
    if let Some(b) = bars.as_ref()
        && !b.top.settled
    {
        println!("ui: letterbox: does nothing: the top bar has not settled, the top text {:?} is not set", String::from_utf8_lossy(text));
        return Ok(());
    }
    let (sw, sh) = screen_size(w)?;
    set_text(w, top_label, text)?;
    let ideal = w.vcall(top_label + tsl_gui::obj::label::TEXT, V_IDEAL_HEIGHT, &[])? as i32;
    let mut e = extent(w, top_label)?;
    if ideal > w.ri32(top + 0x10)? {
        let h = ideal.max(1);
        w.wi32(top + 0x10, h)?;
        e[3] = h;
    } else {
        let c = ftol(sw as f64 / CINEMA_ASPECT);
        // Clamp against ultrawide displays (21:9 / 32:9) where `sw / 2.333 > sh` makes
        // `(sh - c) / 2` negative, which otherwise collapses the top subtitle panel below 1px.
        let h = ((sh - c) / 2 - margin.1 - 5).max(ideal).max(1);
        w.wi32(top + 0x10, h)?;
        e[3] = h;
    }
    set_extent(w, top_label, e)?;
    let bar = (w.ri32(top + 0x10)? + margin.1).max(0);
    match bars {
        Some(b) => {
            b.top.layout(0, 0, sw, bar);
            let e = b.top.extent;
            set_panel_extent(w, bar_top, e)
        }
        None => set_panel_extent(w, bar_top, [0, 0, sw, bar]),
    }
}

fn set_panel_extent(w: &mut MemWorld<ResHost>, p: u32, e: [i32; 4]) -> Res<()> {
    let at = w.scratch(16)?;
    for (i, v) in e.iter().enumerate() {
        w.wi32(at + 4 * i as u32, *v)?;
    }
    w.tcall(F_PANEL_SET_EXTENT, p, &[at])?;
    Ok(())
}

pub(crate) fn clear_capture(w: &mut MemWorld<ResHost>) -> Res<()> {
    let m = w.manager;
    let cap = w.r32(m + manager::CAPTURE)?;
    if cap != 0 {
        let _ = w.tcall(F_RELEASE_MOUSE, m, &[cap]);
        w.w32(m + manager::CAPTURE, 0)?;
        w.w32(m + manager::CAPTURE_KIND, 0)?;
        w.reset_scratch();
    }
    Ok(())
}

pub(crate) fn over_listbox_scrollbar(w: &mut MemWorld<ResHost>, list: u32) -> bool {
    let hit = w.tcall(F_LB_HIT_LOCAL, list, &[0]).ok().unwrap_or(0);
    let is_bar = hit != 0 && w.vcall(hit, 0x6c, &[]).ok().unwrap_or(0) != 0;
    w.reset_scratch();
    is_bar
}

impl Dialog {
    /// CSWGuiDialog's and CSWGuiDialogCinematic's constructors, and the
    /// in-game GUI's letterbox bars; all four panels added to the manager.
    pub fn new(w: &mut MemWorld<ResHost>) -> Res<Dialog> {
        let m = w.manager;
        let (sw, sh) = screen_size(w)?;
        let bar_top = letterbox(w)?;
        let bar_bottom = letterbox(w)?;
        // CSWGuiDialog: the thirty reply labels, the list box and the message label.
        let mut labels = Vec::with_capacity(MAX_REPLIES);
        for _ in 0..MAX_REPLIES {
            labels.push(w.new_control(Class::Label)?);
        }
        let p = w.new_panel()?;
        w.start_load(p, "dialog_p", 0, 0)?;
        let list = w.new_control(Class::ListBox)?;
        w.load_control(p, list, "LB_REPLIES", 1, 0)?;
        let message = w.new_control(Class::Label)?;
        w.load_control(p, message, "LBL_MESSAGE", 1, 0)?;
        w.stop_load(p)?;
        let margins = w.scratch(8)?;
        w.tcall(F_GET_SAFE_MARGIN, m, &[margins, margins + 4])?;
        let margin = (w.ri32(margins)?, w.ri32(margins + 4)?);
        let s = gui_scale(sw);
        let mut d = Dialog {
            panel: p,
            list,
            message,
            labels,
            top: 0,
            top_label: 0,
            bar_top,
            bar_bottom,
            count: 0,
            shown: Vec::new(),
            current: -1,
            message_mode: false,
            top_added: false,
            pending_top: None,
            highlighted: None,
            scale: s,
            margin,
            computer: None,
            computer_on: false,
            window: tsl_render::dialog_window::Window { flags: tsl_render::dialog_window::flag::LINE | tsl_render::dialog_window::flag::WAITING, f275c: 0x7f00_0000, ..Default::default() },
            subtitles: crate::client_options::ClientOptions::default().feedback_bit(crate::client_options::feedback::SUBTITLES),
            reading: 0,
            camera_dialog: false,
            bars: Bars::new((sw, sh), s),
            window_added: true,
        };
        // The panel along the bottom bar.
        let (y, h) = d.bottom_place(sw, sh, false);
        let mut e = extent(w, list)?;
        e[3] = ftol(e[3] as f64 * s as f64);
        set_extent(w, list, e)?;
        d.set_extent(w, [margin.0, y, sw - 2 * margin.0, h])?;
        // The reply labels: each like PROTOITEM, as wide as the list's inside, 20 high (scaled).
        let proto = w.r32(list + listbox::PROTO)?;
        let width = w.ri32(list + listbox::INNER_WIDTH)? - 2 * i32::from(w.r8(list + listbox::PADDING)?);
        for &l in &d.labels {
            let at = w.scratch(16)?;
            w.wi32(at, 0)?;
            w.wi32(at + 4, 0)?;
            w.wi32(at + 8, width)?;
            w.wi32(at + 12, ftol(s as f64 * 20.0))?;
            w.vcall(l, V_INITIALIZE_LIKE, &[at, proto, 1f32.to_bits()])?;
            w.reset_scratch();
        }
        set_color(w, message, NORMAL)?;
        // CSWGuiDialogTop: the speaker's line over the top bar, centred, at its bottom, in the
        // message label's font and the conversation's colour.
        let top = w.new_panel()?;
        let c = ftol(sw as f64 / CINEMA_ASPECT);
        let top_h = ((sh - c) / 2 - margin.1 - 5).max(1);
        for (i, v) in [margin.0, margin.1, sw - 2 * margin.0, top_h].iter().enumerate() {
            w.wi32(top + 4 + 4 * i as u32, *v)?;
        }
        for i in 0..3 {
            w.wf32(top + panel::COLOR + 4 * i, -1.0)?;
        }
        let top_label = w.new_control(Class::Label)?;
        let ext = w.scratch(16)?;
        for (i, v) in [0, 0, sw - 2 * margin.0, top_h].iter().enumerate() {
            w.wi32(ext + 4 * i as u32, *v)?;
        }
        let font = w.scratch(16)?;
        let base: [u8; 16] = w.rbytes(message + LABEL_PARAMS + text::P_BASE_FONT)?;
        w.write(font, &base)?;
        let empty = w.scratch(8)?;
        w.exo_init(empty, b"")?;
        let colour = vector(w, NORMAL)?;
        let params = w.scratch(0x54)?;
        w.tcall(F_TEXT_PARAMS_CTOR, params, &[empty, font, colour, 0x22, 1f32.to_bits()])?;
        let none = w.scratch(48)?;
        let white = vector(w, [1.0; 3])?;
        let border = w.scratch(0x80)?;
        w.tcall(F_BORDER_PARAMS_CTOR, border, &[none, none + 16, none + 32, 0, 0, 1f32.to_bits(), white, 0, 0])?;
        w.tcall(F_LABEL_INITIALIZE, top_label, &[ext, params, border, 1f32.to_bits()])?;
        w.tcall(F_PANEL_ADD_CONTROL, top, &[top_label])?;
        w.wbits(top + panel::FLAGS, 1, 1)?;
        w.wbits(p + panel::FLAGS, 1, 1)?;
        d.top = top;
        d.top_label = top_label;
        w.reset_scratch();
        for panel in [bar_top, bar_bottom, p] {
            w.tcall(F_ADD_PANEL, m, &[panel, 0, 1])?;
        }
        w.reset_scratch();
        Ok(d)
    }

    /// Takes the window's panels out of the manager (between conversations, in --play): the
    /// bars, the reply panel and the top panel if it is up.
    pub fn detach(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        if let (true, Some(c)) = (self.computer_on, self.computer.as_mut()) {
            return c.detach(w);
        }
        let m = w.manager;
        clear_capture(w)?;
        for p in self.panels() {
            w.tcall(F_REMOVE_PANEL, m, &[p])?;
        }
        self.top_added = false;
        self.pending_top = None;
        set_text(w, self.top_label, b"")?;
        if self.camera_dialog {
            // CloseDialog for the cinematic window: the three bars removed, each one's
            // zeroed (no longer settled) and SetPanelAlpha'd; the window removed. They go at once: nothing slides
            // them out.
            for b in [&mut self.bars.top, &mut self.bars.bottom, &mut self.bars.whole] {
                b.settled = false;
                b.set_panel_alpha();
            }
            self.bars.added = [false; 3];
            self.window_added = false;
        }
        w.reset_scratch();
        Ok(())
    }

    /// Puts the window's panels back in the manager as the constructor added them (the top
    /// panel comes with the first replies), the top bar at the cinematic height the in-game
    /// GUI gives it (the bottom one follows the reply panel).
    pub fn attach(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        if let (true, Some(c)) = (self.computer_on, self.computer.as_mut()) {
            return c.attach(w);
        }
        clear_capture(w)?;
        if self.camera_dialog {
            // The in-game GUI's window and bars are not in the manager until the first line's adds them
            // (`bar_setup`, `add_panel`).
            self.window_added = false;
            self.bars.added = [false; 3];
            return Ok(());
        }
        let m = w.manager;
        for p in [self.bar_top, self.bar_bottom, self.panel] {
            w.tcall(F_ADD_PANEL, m, &[p, 0, 1])?;
        }
        let (sw, sh) = screen_size(w)?;
        let c = ftol(sw as f64 / CINEMA_ASPECT);
        set_panel_extent(w, self.bar_top, [0, 0, sw, (sh - c) / 2])?;
        w.reset_scratch();
        Ok(())
    }

    /// Message mode: the line is up with no replies (an accept skips it).
    pub fn is_message(&self) -> bool {
        match (self.computer_on, self.computer.as_ref()) {
            (true, Some(c)) => c.is_message(),
            _ => self.message_mode,
        }
    }

    /// Which window the next conversation shows: the computer terminal (CSWGuiDialogComputer) for a DLG of
    /// ConversationType 1, else the cinematic one. Between conversations only (the panels are detached).
    pub fn set_computer(&mut self, w: &mut MemWorld<ResHost>, on: bool) -> Res<()> {
        if on && self.computer.is_none() {
            let mut c = Box::new(crate::gui_computer::Computer::new(w)?);
            // Built without being added; the conversation attaches it.
            c.detach(w).ok();
            self.computer = Some(c);
        }
        // A conversation starts with the terminal: the computer camera dialog (up in its place for a placed camera's
        // entry) is taken down by / CloseDialog, and a conversation cut short must not leave it up.
        if let Some(camera) = self.computer.as_mut().and_then(|c| c.camera.as_mut()) {
            camera.up = false;
        }
        self.computer_on = on;
        Ok(())
    }

    /// UpdateSkills numbers for the computer window.
    pub fn set_skills(&mut self, skills: crate::gui_computer::Skills) {
        if let Some(c) = self.computer.as_mut() {
            c.skills = skills;
        }
    }

    pub fn is_computer(&self) -> bool {
        self.computer_on
    }

    /// The computer camera dialog: whether it is up in the computer
    /// window's place, and its AddPanel / RemovePanel and, as the standalone conversation code asks
    /// (dialog_host.rs). A conversation that is not the computer's has none.
    pub fn camera_up(&self) -> bool {
        self.computer.as_ref().and_then(|c| c.camera.as_ref()).is_some_and(|c| c.up)
    }
    pub fn set_camera_up(&mut self, up: bool) -> bool {
        match self.computer.as_mut().and_then(|c| c.camera.as_mut()) {
            Some(c) if self.computer_on => {
                c.up = up;
                true
            }
            _ => false,
        }
    }
    pub fn set_camera_return(&mut self, w: &mut MemWorld<ResHost>, flag: u32) -> Res<bool> {
        match self.computer.as_mut().and_then(|c| c.camera.as_mut()) {
            Some(c) => {
                c.set_return_shown(w, flag)?;
                Ok(c.return_shown(w))
            }
            None => Ok(false),
        }
    }

    /// The replies' labels on screen, in the order shown: [x, y, w, h] (the panel's origin
    /// plus the label's extent), for a mouse to find them.
    pub fn reply_rects(&self, w: &mut MemWorld<ResHost>) -> Res<Vec<[i32; 4]>> {
        if let (true, Some(c)) = (self.computer_on, self.computer.as_ref()) {
            return c.reply_rects(w);
        }
        let p = extent(w, self.panel)?;
        let mut rects = Vec::new();
        for &i in &self.shown {
            let e = extent(w, self.labels[i])?;
            rects.push([p[0] + e[0], p[1] + e[1], e[2], e[3]]);
        }
        Ok(rects)
    }

    /// The panels to draw, in order: the bars, the reply panel, the top panel when it is up.
    pub fn panels(&self) -> Vec<u32> {
        if let (true, Some(c)) = (self.computer_on, self.computer.as_ref()) {
            return c.panels();
        }
        if self.camera_dialog {
            // The manager draws by layer, then in the order added: adds (no panel here: `Bars`), the
            // top bar, the bottom bar, then the window; virtual method adds the top panel.
            let mut p = Vec::new();
            for (added, panel) in [(self.bars.added[0], self.bar_top), (self.bars.added[1], self.bar_bottom), (self.window_added, self.panel), (self.top_added, self.top)] {
                if added {
                    p.push(panel);
                }
            }
            return p;
        }
        let mut p = vec![self.bar_top, self.bar_bottom, self.panel];
        if self.top_added {
            p.push(self.top);
        }
        p
    }

    pub fn window_in_manager(&self) -> bool {
        !self.camera_dialog || self.window_added
    }

    pub fn bar_setup(&mut self, w: &mut MemWorld<ResHost>, which: u32) -> Res<()> {
        let (sw, sh) = screen_size(w)?;
        let scale = gui_scale(sw);
        let b = &mut self.bars;
        match which {
            0x008b_af10 => {
                b.whole.window = (sw, sh);
                b.whole.scale = scale;
                b.whole.whole();
            }
            0x008b_aca0 => {
                b.top.window = (sw, sh);
                b.top.scale = scale;
                b.top.top_bar();
                set_panel_extent(w, self.bar_top, b.top.extent)?;
            }
            0x008b_ada0 => {
                b.bottom.window = (sw, sh);
                b.bottom.scale = scale;
                b.bottom.bottom_bar();
                set_panel_extent(w, self.bar_bottom, b.bottom.extent)?;
            }
            _ => {}
        }
        b.frames = 0;
        b.seconds = 0.0;
        w.reset_scratch();
        Ok(())
    }

    pub fn add_panel(&mut self, w: &mut MemWorld<ResHost>, offset: u32, layer: u32) -> Res<()> {
        let m = w.manager;
        let panel = match offset {
            0x60 => {
                self.bars.added[0] = true;
                Some(self.bar_top)
            }
            0x64 => {
                self.bars.added[1] = true;
                Some(self.bar_bottom)
            }
            0x68 => {
                self.bars.added[2] = true;
                None
            }
            0x40 => {
                self.window_added = true;
                Some(self.panel)
            }
            _ => None,
        };
        if let Some(p) = panel {
            w.tcall(F_ADD_PANEL, m, &[p, layer, 1])?;
        }
        w.reset_scratch();
        Ok(())
    }

    pub fn bars_frame(&mut self, w: &mut MemWorld<ResHost>, dt: f32) -> Res<BarsFrame> {
        let mut out = BarsFrame::default();
        if !self.camera_dialog || self.bars.added == [false; 3] {
            return Ok(out);
        }
        let b = &mut self.bars;
        if b.added[2] {
            b.whole.frame(dt);
        }
        if b.added[0] {
            let was = b.top.settled;
            b.top.frame(dt);
            out.top_settled = !was && b.top.settled;
            set_panel_extent(w, self.bar_top, b.top.extent)?;
        }
        if b.added[1] {
            out.bottom_arrived = b.bottom.frame(dt).bottom_arrived;
            set_panel_extent(w, self.bar_bottom, b.bottom.extent)?;
        }
        if !(b.top.settled && b.bottom.settled) || out.top_settled || out.bottom_arrived {
            b.frames += 1;
            b.seconds += dt;
        }
        if out.top_settled
            && let Some(text) = self.pending_top.take()
        {
            self.set_top_text(w, &text)?;
        }
        w.reset_scratch();
        Ok(out)
    }

    /// call (the bottom bar arrived): the window's virtual method through its dispatch table (the cinematic's
    /// ): the kept line on LBL_MESSAGE, the window grown to it, the bottom bar's layout.
    pub fn show_kept(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        if let (true, Some(_)) = (self.computer_on, self.computer.as_ref()) {
            return Ok(());
        }
        // Guard against clobbering already-shown replies when a silent or ultra-short entry
        // (e.g., holotable `no_vo=1` or short astromech beep) transitions to `show_replies()`
        // BEFORE the bottom letterbox bar finishes its 500 ms slide-in!
        if !self.message_mode
            || (self.window.flags & tsl_render::dialog_window::flag::PENDING) == 0
        {
            return Ok(());
        }
        let (win, mut host) = self.window_host(w);
        win.dialog_refresh_view(tsl_render::dialog_window::Kind::Cinematic, &mut host);
        if let Some(e) = host.err {
            return Err(e);
        }
        self.sync_visible(w)?;
        w.reset_scratch();
        Ok(())
    }

    /// The bottom panel's top and height: the bottom
    /// bar's top, (ftol(W / 2.333333) + H) / 2 (the constructor) or H - (H - ftol(..)) / 2
    /// but no lower than H - 100 * scale; 100 * scale high.
    fn bottom_place(&self, sw: i32, sh: i32, reset: bool) -> (i32, i32) {
        let c = ftol(sw as f64 / CINEMA_ASPECT);
        let y0 = if reset { sh - (sh - c) / 2 } else { (c + sh) / 2 };
        let limit = sh as f64 - self.scale as f64 * 100.0;
        let y = if limit <= y0 as f64 { ftol(limit) } else { y0 };
        (y, ftol(100.0 * self.scale as f64))
    }

    /// CSWGuiDialogCinematic::SetExtent: the panel's, then the list box and the
    /// message label as wide as it.
    fn set_extent(&self, w: &mut MemWorld<ResHost>, e: [i32; 4]) -> Res<()> {
        set_panel_extent(w, self.panel, e)?;
        let pw = w.ri32(self.panel + 0xc)?;
        for c in [self.list, self.message] {
            let mut ce = extent(w, c)?;
            ce[2] = pw;
            set_extent(w, c, ce)?;
        }
        Ok(())
    }

    /// The bottom bar from `y` down: virtual method's call of the bar's own SetExtent
    /// which with the in-game GUI's bars is the letterbox's (`Letterbox::set_extent`: the bottom bar's height is the
    /// window's less its top), whether or not it has settled.
    fn bottom_bar(&mut self, w: &mut MemWorld<ResHost>, y: i32) -> Res<()> {
        let (sw, sh) = screen_size(w)?;
        if self.camera_dialog {
            self.bars.bottom.set_extent([0, y, sw, sh - y]);
            return set_panel_extent(w, self.bar_bottom, self.bars.bottom.extent);
        }
        set_panel_extent(w, self.bar_bottom, [0, y, sw, sh - y])
    }

    /// CSWGuiDialogCinematic::virtual method, before replies go up: the panel back in
    /// the bottom bar, the message label shortened by what the panel lost, emptied, and
    /// CSWGuiDialog::Reset (every reply label emptied and in the normal colour). `bar` false leaves the bottom bar where
    /// it is.
    fn reset_layout(&mut self, w: &mut MemWorld<ResHost>, bar: bool) -> Res<()> {
        let (sw, sh) = screen_size(w)?;
        let (y, h) = self.bottom_place(sw, sh, true);
        let lost = w.ri32(self.panel + 0x10)? - h;
        self.set_extent(w, [self.margin.0, y, sw - 2 * self.margin.0, h])?;
        // Restore LB_REPLIES height before show_replies trims it to whole lines so repeated
        // reply lists in a conversation never accumulate shrinkage.
        let mut le = extent(w, self.list)?;
        le[3] = h;
        set_extent(w, self.list, le)?;
        if bar {
            self.bottom_bar(w, y)?;
        }
        let mut e = extent(w, self.message)?;
        e[3] -= lost;
        set_extent(w, self.message, e)?;
        set_text(w, self.message, b"")?;
        // Reset.
        flag(w, self.list, control::VISIBLE, false)?;
        flag(w, self.message, control::VISIBLE, false)?;
        self.current = -1;
        self.count = 0;
        self.window.replies = 0;
        for i in 0..MAX_REPLIES {
            let l = self.labels[i];
            set_color(w, l, NORMAL)?;
            set_text(w, l, b"")?;
        }
        self.highlighted = None;
        Ok(())
    }

    /// : the speaker's line in the top panel, which grows to fit it; the top bar
    /// down to the panel's bottom.
    fn set_top_text(&mut self, w: &mut MemWorld<ResHost>, text: &[u8]) -> Res<()> {
        let bars = if self.camera_dialog { Some(&mut self.bars) } else { None };
        top_text(w, self.top, self.top_label, self.bar_top, self.margin, bars, text)
    }

    /// The window's calls out (dialog_window.rs) over this window's controls.
    fn window_host<'a>(&'a mut self, w: &'a mut MemWorld<ResHost>) -> (&'a mut tsl_render::dialog_window::Window, WindowHost<'a>) {
        let host = WindowHost {
            w,
            panel: self.panel,
            message: self.message,
            top: self.top,
            top_label: self.top_label,
            bar_top: self.bar_top,
            bar_bottom: self.bar_bottom,
            margin: self.margin,
            top_added: &mut self.top_added,
            subtitles: self.subtitles,
            reading: &mut self.reading,
            picked: None,
            err: None,
            bars: if self.camera_dialog { Some(&mut self.bars) } else { None },
        };
        (&mut self.window, host)
    }

    /// The window's two controls' visible bits as its fields have them (virtual method hides both, virtual method shows the
    /// message label).
    fn sync_visible(&self, w: &mut MemWorld<ResHost>) -> Res<()> {
        flag(w, self.list, control::VISIBLE, self.window.list_visible)?;
        flag(w, self.message, control::VISIBLE, self.window.message_visible)
    }

    /// The reading value as the entry's arrival sets it for this window (dialog_flow.rs
    /// `entry_arrives`): untouched with subtitles on; else, without an animated cut, 1 (the cinematic window is not a
    /// camera dialog, and the debug flag is clear).
    pub fn entry_arrived(&mut self, animated_cut: bool) {
        if !self.subtitles && !animated_cut {
            self.reading = 1;
        }
    }

    /// (CloseDialog's call on the window): it waits.
    pub fn close_wait(&mut self, w: &mut MemWorld<ResHost>) {
        let (win, mut host) = self.window_host(w);
        win.close_wait(&mut host);
    }

    /// The player's turn: CSWGuiDialogCinematic::virtual method: the speaker's line
    /// up top, CSWGuiDialog::SetReplies with `replies` (an empty one gets no label), the list
    /// box trimmed to whole lines, the top panel added.
    pub fn show_replies(&mut self, w: &mut MemWorld<ResHost>, entry: &[u8], replies: &[Vec<u8>]) -> Res<()> {
        if let (true, Some(c)) = (self.computer_on, self.computer.as_mut()) {
            return c.show_replies(w, entry, replies);
        }
        self.message_mode = false;
        self.window.flags &= !(tsl_render::dialog_window::flag::PENDING | tsl_render::dialog_window::flag::WAITING);
        self.window.list_visible = true;
        self.window.message_visible = false;
        if self.camera_dialog && !self.bars.top.settled {
            set_text(w, self.top_label, b"")?;
            self.pending_top = Some(entry.to_vec());
        } else {
            self.pending_top = None;
            self.set_top_text(w, entry)?;
        }
        self.reset_layout(w, true)?;
        // SetReplies.
        self.count = replies.len().min(MAX_REPLIES);
        self.window.replies = self.count as i32;
        self.shown.clear();
        let mut items = Vec::new();
        for (i, reply) in replies.iter().take(self.count).enumerate() {
            if reply.is_empty() {
                continue;
            }
            let l = self.labels[i];
            let mut line = format!("{}. ", i + 1).into_bytes();
            line.extend_from_slice(reply);
            set_text(w, l, &line)?;
            w.tcall(F_SET_FONT_RENAME, l + LABEL_PARAMS, &[])?;
            let mut e = extent(w, l)?;
            e[3] = w.vcall(l + tsl_gui::obj::label::TEXT, V_IDEAL_HEIGHT, &[])? as i32;
            set_extent(w, l, e)?;
            items.push(l);
            self.shown.push(i);
            w.reset_scratch();
        }
        let array = w.scratch(4 * items.len().max(1) as u32)?;
        for (i, l) in items.iter().enumerate() {
            w.w32(array + 4 * i as u32, *l)?;
        }
        let list = w.scratch(12)?;
        w.w32(list, array)?;
        w.wi32(list + 4, items.len() as i32)?;
        w.wi32(list + 8, items.len() as i32)?;
        w.tcall(F_LB_SET_ITEMS, self.list, &[list, 0, 0, 1])?;
        flag(w, self.list, control::VISIBLE, true)?;
        w.tcall(F_PANEL_SET_ACTIVE_CONTROL, self.panel, &[self.list, 0])?;
        self.current = 0;
        w.tcall(F_LB_SET_SELECTED, self.list, &[0, 0])?;
        let bottom = w.r16(self.list + listbox::BOTTOM)? as i16 as i32;
        let items_n = w.ri32(self.list + listbox::ITEM_COUNT)?;
        w.wbits(self.list + listbox::FLAGS, listbox::DRAW_SCROLLBAR, if bottom < items_n - 1 { listbox::DRAW_SCROLLBAR } else { 0 })?;
        let m = w.manager;
        // virtual method: the list box a whole number of lines high (trimmed before hit-testing
        // the current mouse position so hover matches the final reply extent).
        if w.r32(self.list + control::FLAGS)? & control::VISIBLE != 0 {
            let mut e = extent(w, self.list)?;
            let line = line_height(w, self.labels[0] + tsl_gui::obj::label::TEXT)?;
            if line > 0 {
                e[3] -= e[3] % line;
            }
            set_extent(w, self.list, e)?;
        }
        clear_capture(w)?;
        let (mx, my) = (w.r32(m + manager::MOUSE_X)?, w.r32(m + manager::MOUSE_Y)?);
        w.tcall(F_MOUSE_MOVE, m, &[mx, my])?;
        if !self.top_added {
            w.tcall(F_ADD_PANEL, m, &[self.top, 0, 1])?;
            self.top_added = true;
        }
        w.reset_scratch();
        self.highlight(w)
    }

    /// The speaker's line with no replies to pick (CSWGuiDialog::virtual method and
    /// CSWGuiDialogCinematic::virtual method): in the bottom panel's message label (subtitles on)
    /// the panel growing upwards to fit it; the top panel taken down.
    pub fn show_message(&mut self, w: &mut MemWorld<ResHost>, entry: &[u8]) -> Res<()> {
        if let (true, Some(c)) = (self.computer_on, self.computer.as_mut()) {
            return c.show_message(w, entry);
        }
        let m = w.manager;
        clear_capture(w)?;
        self.pending_top = None;
        set_text(w, self.top_label, b"")?;
        if self.top_added {
            w.tcall(F_REMOVE_PANEL, m, &[self.top])?;
            self.top_added = false;
        }
        // With the in-game GUI's bars the bottom bar is left to virtual method's layout, as the game's
        // virtual method has it: setting it here would end its slide at once.
        let bar = !self.camera_dialog;
        self.reset_layout(w, bar)?;
        self.message_mode = true;
        self.entry_arrived(false);
        // virtual method and the cinematic's virtual method: the line kept and, unless the window
        // waits in a camera dialog, put on LBL_MESSAGE (subtitles on, or the reading value), the window grown to
        // it and the bottom bar laid out from its top.
        let (win, mut host) = self.window_host(w);
        win.dialog_set_entry_text(tsl_render::dialog_window::Kind::Cinematic, &mut host, entry);
        if let Some(e) = host.err {
            return Err(e);
        }
        self.sync_visible(w)?;
        w.reset_scratch();
        Ok(())
    }

    /// A reply picked (HandleInputEvent's number keys and accept): the window's virtual method (the cinematic's
    /// ): below the reply count the pick, the top text emptied and the top panel taken down.
    fn pick(&mut self, w: &mut MemWorld<ResHost>, i: usize) -> Res<Option<usize>> {
        self.pending_top = None;
        let (win, mut host) = self.window_host(w);
        win.dialog_set_reply_count(tsl_render::dialog_window::Kind::Cinematic, &mut host, i32::try_from(i).unwrap_or(i32::MAX));
        let (picked, err) = (host.picked, host.err);
        if let Some(e) = err {
            return Err(e);
        }
        if picked.is_some() {
            set_text(w, self.top_label, b"")?;
            crate::gui_hud::play_gui_sound(w, 0);
        }
        w.reset_scratch();
        Ok(picked.and_then(|n| usize::try_from(n).ok()))
    }

    /// The reply the list box has selected, as an index
    /// into the replies given.
    fn selected(&self, w: &mut MemWorld<ResHost>) -> Res<Option<usize>> {
        let s = w.r16(self.list + listbox::SELECTED)? as i16;
        Ok(usize::try_from(s).ok().and_then(|s| self.shown.get(s).copied()))
    }

    /// The selected reply in the highlight colour, the one before back in the normal colour
    fn highlight(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        if self.message_mode {
            return Ok(());
        }
        let now = self.selected(w)?.map(|i| self.labels[i]);
        if now != self.highlighted {
            if let Some(l) = self.highlighted {
                set_color(w, l, NORMAL)?;
            }
            if let Some(l) = now {
                let mut c = [0f32; 3];
                for (i, v) in c.iter_mut().enumerate() {
                    *v = w.rf32(tsl_gui::addr::HIGHLIGHT_COLOR + 4 * i as u32)?;
                }
                set_color(w, l, c)?;
            }
            self.highlighted = now;
        }
        w.reset_scratch();
        Ok(())
    }

    /// CSWGuiDialog::HandleInputEvent for a pressed key's event: a number picks that
    /// reply, accept picks the selected one (or ends a message), up and down move the
    /// selection, and the rest goes on to the panel (the list box: the wheel scrolls).
    /// Returns the reply picked (an index into the replies given), or Some(0) when a message
    /// is accepted.
    pub fn input(&mut self, w: &mut MemWorld<ResHost>, event: u32) -> Res<Option<usize>> {
        if let (true, Some(c)) = (self.computer_on, self.computer.as_mut()) {
            return c.input(w, event);
        }
        let mut picked = None;
        if self.message_mode {
            // virtual method: with a line given accept (0x27, 0x2d) and 0x1f9 skip it
            // unless it waits for the letterbox (bit 1).
            if (event == EV_ACCEPT || event == 0x2d || event == EV_LEFT_DOWN) && self.window.flags & 2 == 0 {
                return Ok(Some(0));
            }
        } else {
            match event {
                e if (EV_REPLY_1..=EV_REPLY_1 + 8).contains(&e) => {
                    let i = (e - EV_REPLY_1) as usize;
                    if (i as i32) < self.window.replies {
                        return self.pick(w, i);
                    }
                }
                EV_ACCEPT | 0x2d => {
                    if let Some(i) = self.selected(w)? {
                        picked = self.pick(w, i)?;
                    }
                }
                0x31 | 0x3d if self.current > 0 => self.current -= 1,
                0x32 | 0x3e if self.current < self.count as i32 - 1 => self.current += 1,
                _ => {}
            }
        }
        if picked.is_some() {
            return Ok(picked);
        }
        if event != EV_ACCEPT && event != 0x2d && (!self.message_mode || event == 0 || event == 1) {
            w.tcall(F_PANEL_HANDLE_INPUT, self.panel, &[event, 1])?;
            w.reset_scratch();
        }
        self.highlight(w)?;
        Ok(None)
    }

    /// After the mouse moved (the manager's HandleMouseMove ran): the highlight follows the
    /// list box's selection.
    pub fn mouse_moved(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        if let (true, Some(c)) = (self.computer_on, self.computer.as_mut()) {
            return c.mouse_moved(w);
        }
        self.highlight(w)
    }

    /// Whether `c` is the active reply list box or one of its reply labels.
    pub fn is_reply_control(&self, c: u32) -> bool {
        if let (true, Some(comp)) = (self.computer_on, self.computer.as_ref()) {
            return comp.is_reply_control(c);
        }
        c == self.list || self.labels.contains(&c)
    }

    /// Whether the current mouse position sits over the active reply list box's scrollbar.
    pub fn over_reply_scrollbar(&self, w: &mut MemWorld<ResHost>) -> bool {
        if let (true, Some(comp)) = (self.computer_on, self.computer.as_ref()) {
            return comp.over_reply_scrollbar(w);
        }
        over_listbox_scrollbar(w, self.list)
    }

    /// The left button released over a reply label or the list: the labels' 0x27 event
    /// picks the list box's selection.
    pub fn clicked(&mut self, w: &mut MemWorld<ResHost>, over: u32) -> Res<Option<usize>> {
        if let (true, Some(c)) = (self.computer_on, self.computer.as_mut()) {
            return c.clicked(w, over);
        }
        // During a line the skip is the button's down (0x1f9 to the window, `input`); the release over the message
        // label is nothing (LB_REPLIES, whose labels answer a release, is hidden).
        if self.message_mode {
            return Ok(None);
        }
        if over == self.list || self.labels.contains(&over) {
            if over == self.list && over_listbox_scrollbar(w, self.list) {
                return Ok(None);
            }
            if let Some(i) = self.selected(w)? {
                return self.pick(w, i);
            }
        }
        Ok(None)
    }

    pub fn reply_count(&self) -> i32 {
        match (self.computer_on, self.computer.as_ref()) {
            (true, Some(c)) => c.reply_count(),
            _ => self.window.replies,
        }
    }
}

/// : a text object's font height (+1 under 16), its line height.
fn line_height(w: &mut MemWorld<ResHost>, text_obj: u32) -> Res<i32> {
    let s = w.r32(text_obj + text::GUI_STRING)?;
    if s == 0 {
        return Ok(0);
    }
    let h = w.vcall(s, 0x48, &[])? as i32;
    Ok(if h < 16 { h + 1 } else { h })
}

/// One step of a conversation for `run_conversation`: the speaker, the line spoken, and the
/// player's replies (none: the line is shown as a message and any accept goes on).
#[derive(Clone, Debug, Default)]
pub struct Node {
    /// Who speaks (the game's cinematic window doesn't show it; kept for the caller's log).
    #[allow(dead_code)]
    pub speaker: String,
    /// The line, as the talk table or the DLG has it (tokens are substituted here).
    pub entry: String,
    pub replies: Vec<String>,
    /// The line's voice-over resref ("" for none); played with `--sound`.
    pub voice: String,
}

// tsl-dialogue's entry points (its --talk window); redemption itself doesn't call them.
/// Opens the conversation window (`width` x `height`) on the install at `game` and runs a
/// conversation: `first` is shown, and each time the player picks a reply (or accepts a
/// message: 0) `next` is called with its index and gives the next node, or None to end.
/// Keys: 1-9 pick a reply, Up/Down move, Enter/Space pick the selected one, the wheel
/// scrolls, Esc ends. winit allows one event loop per process: one call per process.
#[allow(dead_code)]
pub fn run_conversation(game: &Path, width: u32, height: u32, player: Player, first: Node, next: Box<dyn FnMut(usize) -> Option<Node>>) -> Result<(), String> {
    let mut gui = crate::gui::Gui::dialog(game, width, height, player)?;
    gui.show_node(&first).map_err(|e| e.to_string())?;
    crate::gui::run_window(gui, Some(next))
}

// tsl-dialogue's entry points (its --talk window); redemption itself doesn't call them.
/// `show_dialog(speaker, entry, replies) -> chosen index`: one node in a window, the reply
/// picked (None: the window was closed). One call per process (winit's event loop); a whole
/// conversation goes through `run_conversation`.
#[allow(dead_code)]
pub fn show_dialog(game: &Path, speaker: &str, entry: &str, replies: &[String]) -> Result<Option<usize>, String> {
    let picked = std::rc::Rc::new(std::cell::Cell::new(None));
    let out = picked.clone();
    let node = Node { speaker: speaker.to_string(), entry: entry.to_string(), replies: replies.to_vec(), voice: String::new() };
    run_conversation(
        game,
        1280,
        720,
        Player::default(),
        node,
        Box::new(move |i| {
            out.set(Some(i));
            None
        }),
    )?;
    Ok(picked.get())
}

/// Formats a companion reaction remark for multi-beat native KOTOR II conversations.
fn space_quest_companion_remark(
    state: &tsl_render::space_quests::SpaceQuestEndingState,
    outcome: &tsl_render::space_quests::EndingDialogueOutcome,
) -> &'static str {
    if state.companions.contains(&tsl_render::space_boarding::CompanionId::Hk47) {
        if outcome.dark_delta > 0 {
            "HK-47: Approval: Exquisite ruthlessness, Master! Nothing lubricates galactic economics quite like intimidation."
        } else if outcome.undivided_delta > 0 {
            "HK-47: Observation: Calculated precision without sentimental waste. Most satisfying, Master."
        } else {
            "HK-47: Mild Disappointment: You spared the organics' credits, Master. Still, our ventral turret logged lovely kills."
        }
    } else if outcome.dark_delta > 0 {
        "Atton: \"Remind me never to get on the wrong side of your trade negotiations.\""
    } else if outcome.light_delta > 0 {
        "Atton: \"Huh. Helping the Republic actually paid off for once -- nice flying out there.\""
    } else {
        "Kreia: \"Measure every debt carefully. Even gratitude is a chain if you let it bind you.\""
    }
}

/// Converts the active beat of a `space_quests::SpaceQuestEndingState` into a native KOTOR II `gui_dialog::Node`.
#[allow(dead_code)]
pub fn space_quest_ending_node(state: &tsl_render::space_quests::SpaceQuestEndingState) -> Node {
    use tsl_render::space_quests::QuestDialogueBeat;
    match state.beat {
        QuestDialogueBeat::OpeningChoices => {
            let entry = format!(
                "{}\n\n{}\n\n{}",
                state.speaker(),
                state.prompt(),
                state.objective_recap
            );
            let mut replies: Vec<String> = state
                .choices()
                .iter()
                .map(|c| format!("{} {}", c.alignment_tag, c.label))
                .collect();
            if !state.probe_asked && !state.probe_question.is_empty() {
                replies.push(format!("[INVESTIGATE] {}", state.probe_question));
            }
            Node {
                speaker: state.speaker().to_string(),
                entry,
                replies,
                voice: String::new(),
            }
        }
        QuestDialogueBeat::ProbeResponse => Node {
            speaker: state.speaker().to_string(),
            entry: format!("{}\n\n{}", state.speaker(), state.probe_answer),
            replies: vec!["[Return to your decision]".to_string()],
            voice: String::new(),
        },
        QuestDialogueBeat::ReactionAndCompanion => {
            let (epilogue, remark) = if let Some(outcome) = state.chosen_outcome() {
                (outcome.epilogue_text.as_str(), space_quest_companion_remark(state, outcome))
            } else {
                ("", "")
            };
            Node {
                speaker: state.speaker().to_string(),
                entry: format!("{epilogue}\n\n{remark}"),
                replies: vec!["[Continue]".to_string()],
                voice: String::new(),
            }
        }
        QuestDialogueBeat::ClosingRewards => {
            let entry = if let Some(outcome) = state.chosen_outcome() {
                let mut text = outcome.epilogue_text.clone();
                if let Some(perk) = outcome.upgrade_perk {
                    text.push_str(&format!("\n\n[UPGRADE GRANTED: {perk}]"));
                }
                text.push_str(&format!("\n\n[G0-T0]: {}", outcome.goto_comment));
                text
            } else {
                state.prompt().to_string()
            };
            Node {
                speaker: state.speaker().to_string(),
                entry,
                replies: Vec::new(),
                voice: String::new(),
            }
        }
    }
}

/// Converts any `space_quests::SpaceQuestEndingState` into a genuine multi-beat native KOTOR II
/// `tsl_dialogue::model::Dlg` tree:
/// - Entry `0`: Questgiver opening prompt -> Choices `0..N` + optional `[INVESTIGATE]` Reply `N`.
/// - Entry `1`: Questgiver probe response -> loops back cleanly to Choices `0..N`.
/// - For each choice `i`: Reply `i` -> Reaction & Companion/HK-47 Remark entry -> `[Continue]` reply
///   -> Final Closing Epilogue + Ship Upgrade + `[G0-T0]` Economy Assessment entry!
#[allow(dead_code)]
pub fn build_space_quest_ending_dlg(
    state: &tsl_render::space_quests::SpaceQuestEndingState,
) -> tsl_dialogue::model::Dlg {
    use tsl_dialogue::model::{Camera, Dlg, Link, LocText, Node as DlgNode, Stage, angle_cycle};

    let default_cam = || Camera {
        listener: Vec::new(),
        angle: 0,
        id: -1,
        cam_height: 0,
        target_height: 0,
        animation: 0,
        fov: (-1.0f32).to_bits(),
        video_effect: -1,
    };
    let loc = |text: &str| {
        Some(LocText {
            strref: u32::MAX,
            strings: vec![(0, text.as_bytes().to_vec())],
        })
    };
    let plain_link = |index: u32| Link {
        active: [0; 16],
        index,
        params: [0; 5],
        active2: [0; 16],
        params2: [0; 5],
        not: 0,
        not2: 0,
        logic: 0,
        param_str: Vec::new(),
        param_str2: Vec::new(),
        display_inactive: Some(false),
    };
    let make_node = |text: &str, links: Vec<Link>| {
        let link_count = links.len() as u32;
        DlgNode {
            speaker: Vec::new(),
            text: loc(text),
            script: [0; 16],
            params: [0; 5],
            script2: [0; 16],
            params2: [0; 5],
            param_str: Vec::new(),
            param_str2: Vec::new(),
            unskippable: 0,
            wait_flags: 0,
            delay: 0,
            delay_source: 0,
            no_vo: 1,
            sound: [0; 16],
            quest: Vec::new(),
            quest_entry: 0,
            plot_index: -1,
            plot_xp: 0,
            fade_type: 0,
            fade_color: [0; 3],
            fade_length: 0,
            fade_delay: 0,
            sound_exists: 0,
            alien_race: 0,
            emotion: 4,
            facial_anim: 0,
            anims: Vec::new(),
            camera: default_cam(),
            links,
            link_count,
            source: 0,
        }
    };

    let n_choices = state.choices().len();
    let has_probe = !state.probe_question.is_empty() && !state.probe_answer.is_empty();
    let choice_links: Vec<Link> = (0..n_choices).map(|i| plain_link(i as u32)).collect();
    let mut opening_links = choice_links.clone();
    if has_probe {
        opening_links.push(plain_link(n_choices as u32));
    }

    let intro_text = format!(
        "{} ({})\n\n{}",
        state.speaker(),
        state.location_header,
        state.prompt()
    );
    let mut entries = Vec::with_capacity(2 + n_choices * 2);
    // Entry 0: Questgiver opening beat
    entries.push(make_node(&intro_text, opening_links));
    // Entry 1: Investigate probe beat -> returns player to choices 0..n_choices
    let probe_entry_idx = 1u32;
    entries.push(make_node(&state.probe_answer, choice_links));

    let mut replies = Vec::with_capacity(n_choices * 2 + usize::from(has_probe));
    // Replies 0..n_choices: branch into Reaction & Companion beat (Entry `2 + 2*i`)
    for (idx, choice) in state.choices().iter().enumerate() {
        let reaction_entry_idx = (2 + idx * 2) as u32;
        let reply_text = format!("{} {}", choice.alignment_tag, choice.label);
        replies.push(make_node(&reply_text, vec![plain_link(reaction_entry_idx)]));
    }
    // Reply n_choices (optional): [INVESTIGATE] -> Entry 1 (ProbeResponse)
    if has_probe {
        let probe_reply = format!("[INVESTIGATE] {}", state.probe_question);
        replies.push(make_node(&probe_reply, vec![plain_link(probe_entry_idx)]));
    }

    // For each choice, append Beat 2 (Reaction + Companion/HK-47 remark) -> [Continue] -> Beat 3 (Closing + G0-T0)
    for (idx, choice) in state.choices().iter().enumerate() {
        let closing_entry_idx = (2 + idx * 2 + 1) as u32;
        let continue_reply_idx = replies.len() as u32;
        replies.push(make_node("[Continue]", vec![plain_link(closing_entry_idx)]));

        let reaction_text = format!(
            "{}\n\n{}",
            choice.outcome.epilogue_text,
            space_quest_companion_remark(state, &choice.outcome)
        );
        entries.push(make_node(&reaction_text, vec![plain_link(continue_reply_idx)]));

        let mut closing = format!(
            "REWARDS: {:+} CR | +{} XP",
            choice.outcome.credits_delta, choice.outcome.xp_delta
        );
        if let Some(perk) = choice.outcome.upgrade_perk {
            closing.push_str(&format!(" | SHIP UPGRADE: {perk}"));
        }
        closing.push_str(&format!("\n\n[G0-T0]: {}", choice.outcome.goto_comment));
        entries.push(make_node(&closing, Vec::new()));
    }

    let cycle = angle_cycle(&[0; 16]);
    Dlg {
        ok: true,
        stage: Stage::Done,
        links_loaded: true,
        camera_model: [0; 16],
        end_conversation: [0; 16],
        end_abort: [0; 16],
        skippable: 1,
        conversation_type: 0,
        computer_type: 0,
        ambient_track: [0; 16],
        unequip_items: 0,
        unequip_head_item: 0,
        animated_cut: 0,
        old_hit_check: 0,
        alien_race_owner: 0,
        delay_entry: 0,
        entry_count: entries.len() as u32,
        entries,
        entries_allocated: true,
        reply_count: replies.len() as u32,
        replies,
        replies_allocated: true,
        starting_count: 1,
        starting: vec![plain_link(0)],
        starting_allocated: true,
        stunts: Vec::new(),
        stunt_count: 0,
        angle_cycle: cycle,
        second_cycle: cycle,
    }
}

/// Runs a multi-beat `SpaceQuestEndingState` inside the standalone KOTOR II conversation window
/// and returns the player's chosen `EndingDialogueOutcome` (if any).
#[allow(dead_code)]
pub fn run_space_quest_conversation(
    game: &Path,
    width: u32,
    height: u32,
    player: Player,
    state: tsl_render::space_quests::SpaceQuestEndingState,
) -> Result<Option<tsl_render::space_quests::EndingDialogueOutcome>, String> {
    use tsl_render::space_quests::QuestDialogueBeat;
    let first = space_quest_ending_node(&state);
    let shared = std::rc::Rc::new(std::cell::RefCell::new(state));
    let next_ref = shared.clone();
    run_conversation(
        game,
        width,
        height,
        player,
        first,
        Box::new(move |pick| {
            let mut st = next_ref.borrow_mut();
            match st.beat {
                QuestDialogueBeat::OpeningChoices => {
                    if !st.probe_asked && pick == st.choices().len() {
                        st.ask_probe_question();
                        Some(space_quest_ending_node(&st))
                    } else if st.select_choice(pick) {
                        Some(space_quest_ending_node(&st))
                    } else {
                        None
                    }
                }
                QuestDialogueBeat::ProbeResponse => {
                    st.beat = QuestDialogueBeat::OpeningChoices;
                    Some(space_quest_ending_node(&st))
                }
                QuestDialogueBeat::ReactionAndCompanion => {
                    st.beat = QuestDialogueBeat::ClosingRewards;
                    Some(space_quest_ending_node(&st))
                }
                QuestDialogueBeat::ClosingRewards => None,
            }
        }),
    )?;
    let chosen = shared.borrow().chosen_outcome().cloned();
    Ok(chosen)
}

/// The draws of the conversation window's panels, in order, for a test or a screenshot.
#[cfg(test)]
pub fn texts(draws: &[Draw]) -> Vec<String> {
    draws
        .iter()
        .filter_map(|d| match d {
            Draw::Text { string, .. } if !string.text.is_empty() => Some(String::from_utf8_lossy(&string.text).into_owned()),
            _ => None,
        })
        .collect()
}


#[cfg(test)]
#[path = "gui_dialog_letterbox_tests.rs"]
mod letterbox_tests;

#[cfg(test)]
mod token_tests {
    use super::*;
    use tlk_tokens::Entry;

    fn table() -> TokenTable {
        let mut t = TokenTable::new();
        let e = |action, s: [i32; 4], default| Entry { action, strref: s, default };
        t.insert(b"FullName".to_vec(), e(2, [-1; 4], -1));
        t.insert(b"FirstName".to_vec(), e(3, [-1; 4], -1));
        t.insert(b"Race".to_vec(), e(7, [-1; 4], -1));
        t.insert(b"Class".to_vec(), e(8, [-1; 4], -1));
        t.insert(b"He/She".to_vec(), e(1, [32085, 32087, -1, -1], -1));
        t.insert(b"Mystery".to_vec(), e(13, [-1; 4], -1));
        t
    }

    fn run(player: &Player, text: &str) -> String {
        let table = table();
        let talk = |s: u32| format!("[{s}]").into_bytes();
        let mut tokens = StandaloneTokens { player, table: &table, tlk: &talk };
        String::from_utf8(substitute(text.as_bytes(), &mut tokens)).unwrap()
    }

    /// ParseStr over GetTokenValue's cases: the names from the party table, a gender pair by
    /// the table's gender byte, the race and class by the rules' strrefs, and a token whose
    /// action code has no case keeps the game's marker.
    #[test]
    fn named_tokens_take_their_values_from_get_token_value() {
        let mut p = Player::default();
        p.rules.races = vec![[1, 2, 3]; 7];
        p.rules.classes = vec![[40, 41]];
        assert_eq!(run(&p, "<FullName>, <FirstName>"), "Meetra Surik, Meetra");
        assert_eq!(run(&p, "<He/She>"), "[32087]", "female: strref2");
        p.female = false;
        assert_eq!(run(&p, "<He/She>"), "[32085]");
        assert_eq!(run(&p, "<Race> <Class>"), "[1] [40]");
        assert_eq!(run(&p, "<Mystery>"), "<UNRECOGNIZED TOKEN>");
        assert_eq!(run(&p, "<NotInTheTable>"), "<UNRECOGNIZED TOKEN>");
    }

    #[test]
    fn space_quest_ending_nodes_and_dlgs_bridge_all_nine_missions() {
        use tsl_render::space_quests::QuestDialogueBeat;
        for &m in &tsl_sim::phase_d::StarfighterMission::ALL {
            let sortie = tsl_render::space_quests::sample_sortie_summary(m);
            let mut state = tsl_render::space_quests::ending_dialogue_for(m, &sortie, None);
            let n_choices = state.choices().len();
            assert!(n_choices >= 3);

            // Beat 1: OpeningChoices includes [INVESTIGATE] probe option
            let opening = space_quest_ending_node(&state);
            assert!(!opening.speaker.is_empty());
            assert!(opening.entry.is_ascii());
            assert_eq!(opening.replies.len(), n_choices + 1);
            assert!(opening.replies[n_choices].starts_with("[INVESTIGATE]"));

            // Multi-beat native `.dlg` includes Opening + Probe + 2 entries per choice (Reaction & Closing)
            let dlg = build_space_quest_ending_dlg(&state);
            assert!(dlg.ok);
            assert_eq!(dlg.entries.len(), 2 + n_choices * 2);
            assert_eq!(dlg.replies.len(), n_choices * 2 + 1);
            assert_eq!(dlg.starting.len(), 1);

            // Beat 1b: ProbeResponse
            state.ask_probe_question();
            assert_eq!(state.beat, QuestDialogueBeat::ProbeResponse);
            let probe = space_quest_ending_node(&state);
            assert_eq!(probe.replies.len(), 1);
            state.beat = QuestDialogueBeat::OpeningChoices;

            // Beat 2: ReactionAndCompanion (questgiver + HK-47 / companion remark)
            assert!(state.select_choice(0));
            assert_eq!(state.beat, QuestDialogueBeat::ReactionAndCompanion);
            let reaction = space_quest_ending_node(&state);
            assert_eq!(reaction.replies.len(), 1);
            assert!(reaction.entry.is_ascii());

            // Beat 3: ClosingRewards (message mode + G0-T0 assessment)
            state.beat = QuestDialogueBeat::ClosingRewards;
            let closing = space_quest_ending_node(&state);
            assert!(closing.replies.is_empty(), "closing beat renders in message mode");
            assert!(closing.entry.contains("[G0-T0]:"));
        }
    }
}
