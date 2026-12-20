use std::path::Path;

use tsl_gui::mem::MemWorld;
use tsl_gui::obj::{control, listbox, slider};
use tsl_gui::snapshot::Class;
use tsl_gui::world::{Mem, Res, World};

use crate::gui::{Controls, ResHost};
use crate::gui_menu::{self, EV_ACCEPT, EV_BACK, Panel, Rows};

pub const GUI: &str = "titlemusic_p";
/// The tags the constructor loads, in its order (all added to the panel).
pub const LOADS: [&str; 14] = [
    "LBL_MUSIC_TITLE",
    "LBL_BAR1",
    "LBL_BAR2",
    "LBL_BAR3",
    "BTN_BACK",
    "BTN_PLAY",
    "BTN_LOOP",
    "BTN_STOP",
    "BTN_NEXT",
    "LB_MUSIC",
    "LBL_TRACKNAME",
    "LBL_UNLOCKED",
    "LBL_TRACKNUM",
    "SLI_VOLUME",
];
/// How many unlock flags the constructor makes (musictable.2da's UnlockPlanet is 0..10).
pub const UNLOCK_FLAGS: usize = 11;
/// The list entry's height before the GUI scale (0x24).
pub const ENTRY_HEIGHT: i32 = 0x24;
/// LBL_UNLOCKED's strref (the constructor's CSWGuiTextParams::SetStrRef(0xbdac)).
pub const UNLOCKED_STRREF: u32 = 0xbdac;
/// The restype the files are played as (CExoStreamingSoundSource::Play's second argument, 8: MP3).
pub const PLAY_TYPE: u16 = 8;
/// fade, and the time it spends in CExoSound::Render.
pub const FADE_MS: u32 = 500;
/// The menu music's fade when the screen opens, the wait after it (0x2ee).
pub const MENU_FADE_MS: u32 = 0x9c4;
pub const MENU_WAIT_MS: u32 = 0x2ee;
/// StartMenuMusic's arguments on closing.
pub const START_MENU_MUSIC: (u32, u32, u32) = (1, 0x7f, 2);

/// The colours the entries are set to: unselected border and text, and
/// selected for both.
pub const BORDER_OFF: [f32; 3] = [0.05, 0.35, 0.27];
pub const TEXT_OFF: [f32; 3] = [0.1, 0.7, 0.55];
pub const SELECTED: [f32; 3] = [0.95, 0.66, 0.3];

/// glyph codes for the ids is given: each prefixes the button's text
/// as the code and a space (0x61 the confirm button, 0x62 back, 0x64, 0x78, 0x79).
pub fn glyph(id: u8) -> Option<char> {
    Some(match id {
        0x61 => '\u{10}',
        0x62 => '\u{11}',
        0x64 => '\u{14}',
        0x78 => '\u{12}',
        0x79 => '\u{13}',
        _ => return None,
    })
}
/// The ids the constructor passes for BTN_PLAY, BTN_BACK, BTN_LOOP and BTN_STOP.
pub const GLYPHS: [(&str, u8); 4] = [("BTN_PLAY", 0x61), ("BTN_BACK", 0x62), ("BTN_LOOP", 0x78), ("BTN_STOP", 0x79)];

/// One row of musictable.2da: FileName, StrrefName, UnlockPlanet.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub file: String,
    pub strref: u32,
    pub unlock: i32,
}

/// A row of the list: the file name its custom field points at, and the text's strref.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub file: String,
    pub strref: u32,
}

/// The constructor's flags from [Game Options] UnlockedPlanetSongs (`value`; no key reads 0):
/// flag i is bit i, then flag 0 forced on.
pub fn unlock_flags(value: i32) -> [bool; UNLOCK_FLAGS] {
    let mut f = [false; UNLOCK_FLAGS];
    for (i, flag) in f.iter_mut().enumerate() {
        *flag = (1i32 << i) & value != 0;
    }
    f[0] = true;
    f
}

/// rows: those whose UnlockPlanet is 0 to 10 and whose flag is set, in the
/// table's order.
pub fn entries(rows: &[Row], flags: &[bool; UNLOCK_FLAGS]) -> Vec<Entry> {
    rows.iter().filter(|r| (0..UNLOCK_FLAGS as i32).contains(&r.unlock) && flags[r.unlock as usize]).map(|r| Entry { file: r.file.clone(), strref: r.strref }).collect()
}

/// musictable.2da as the loader gives it. A cell that isn't a number leaves GetINTEntry's out
/// value at the 0 started it with.
pub fn table(host: &mut ResHost) -> Vec<Row> {
    let Some(t) = host.res.read("musictable", "2da").ok().flatten().and_then(|d| tsl_formats::twoda::TwoDA::parse(&d).ok()) else { return Vec::new() };
    let num = |r: usize, c: &str| t.get(r, c).and_then(|v| v.trim().parse::<i64>().ok()).unwrap_or(0);
    (0..t.rows()).map(|r| Row { file: t.get(r, "filename").unwrap_or("").to_string(), strref: num(r, "strrefname") as u32, unlock: num(r, "unlockplanet") as i32 }).collect()
}

/// What a handler asks for besides changing the screen's own state.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// CExoStreamingSoundSource::SetLooping on the screen's stream.
    SetLooping(bool),
    /// : the stream faded out over `FADE_MS` (the screen renders the sound for that long).
    FadeOut,
    /// Play(file, 8, 0, 1, 0) on the stream.
    Play(String),
    /// LBL_TRACKNAME's text: the playing row's button text, or "" (None).
    TrackName(Option<usize>),
    /// The loop button's border and text pulse (SetPulsingAlpha(on, on, 0)).
    LoopPulse(bool),
    /// The list's SetSelectedControl(index).
    Select(i32),
    /// : row `new` selected, the previous one (if any) back to the unselected colours
    /// LBL_TRACKNUM reads this text.
    Highlight { old: Option<usize>, new: usize, text: String },
    /// : CExoSound's music volume, and the client option byte.
    Volume { fraction: f32, option: u8 },
    /// Stop(0) of a stream still playing.
    Stop,
    /// The close: the menu client's = 1, StartMenuMusic(1, 0x7f, 2), GUI sound 0
    /// PopModalPanel, RemovePanel.
    Close,
}

/// The screen's state (the fields of CSWGuiTitleMusic the handlers use).
#[derive(Clone, Debug, PartialEq)]
pub struct Music {
    pub entries: Vec<Entry>,
    pub selected: Option<usize>,
    /// : the loop button's state.
    pub looping: bool,
    /// : a track was started and not stopped by the screen.
    pub playing: bool,
    /// : the list's count at the constructor.
    pub count: usize,
    /// : the music volume byte.
    pub volume: u8,
}

/// "%d/%d".
pub fn track_number(index: i32, count: usize) -> String {
    format!("{}/{}", index + 1, count)
}

impl Music {
    /// After the constructor: has filled the list (`count` of its items).
    pub fn new(entries: Vec<Entry>, volume: u8) -> Music {
        let count = entries.len();
        Music { entries, selected: None, looping: false, playing: false, count, volume }
    }

    pub fn select(&mut self, index: i32) -> Vec<Effect> {
        if index < 0 || index as usize >= self.entries.len() {
            return Vec::new();
        }
        let old = self.selected;
        self.selected = Some(index as usize);
        vec![Effect::Highlight { old, new: index as usize, text: track_number(index, self.count) }]
    }

    /// The common tail of and : the stream's looping, a stream still
    /// playing faded out, the row played, LBL_TRACKNAME.
    fn start(&mut self, row: usize, stream_playing: bool) -> Vec<Effect> {
        let mut out = vec![Effect::SetLooping(self.looping)];
        if stream_playing {
            self.playing = false;
            out.push(Effect::FadeOut);
            out.push(Effect::TrackName(None));
        }
        out.push(Effect::Play(self.entries[row].file.clone()));
        out.push(Effect::TrackName(Some(row)));
        self.playing = true;
        out
    }

    /// BTN_PLAY's event 0x27: nothing without rows
    /// or a selected one; the track starts on a press; the flag is set either way.
    pub fn play(&mut self, pressed: bool, stream_playing: bool) -> Vec<Effect> {
        let Some(row) = self.selected.filter(|_| !self.entries.is_empty()) else { return Vec::new() };
        if pressed {
            return self.start(row, stream_playing);
        }
        self.playing = true;
        Vec::new()
    }

    /// BTN_LOOP: on a press the flag, the stream's looping and the pulse flip.
    pub fn loop_button(&mut self, pressed: bool) -> Vec<Effect> {
        if !pressed {
            return Vec::new();
        }
        self.looping = !self.looping;
        vec![Effect::SetLooping(self.looping), Effect::LoopPulse(self.looping)]
    }

    /// BTN_STOP: with rows, on a press, a stream still playing is faded out.
    pub fn stop(&mut self, pressed: bool, stream_playing: bool) -> Vec<Effect> {
        if self.entries.is_empty() || !pressed || !stream_playing {
            return Vec::new();
        }
        self.playing = false;
        vec![Effect::FadeOut, Effect::TrackName(None)]
    }

    pub fn next(&mut self, list_selected: i32, list_count: i32, stream_playing: bool) -> Vec<Effect> {
        let mut out = Vec::new();
        let at = if self.selected.is_none() {
            0
        } else {
            let n = list_selected + 1;
            if list_count <= n { 0 } else { n }
        };
        out.push(Effect::Select(at));
        out.extend(self.select(at));
        let Some(row) = self.selected else { return out };
        out.extend(self.start(row, stream_playing));
        out
    }

    pub fn volume_changed(&mut self, cur: i32, max: i32) -> Vec<Effect> {
        let fraction = ((f64::from(cur) / f64::from(max)) * 1.0 + 0.0) as f32;
        self.volume = cur as u8;
        vec![Effect::Volume { fraction, option: cur as u8 }]
    }

    /// virtual method before the draw: a started track that doesn't loop and whose stream has ended
    /// moves on to the next row.
    pub fn frame(&mut self, stream_ended: bool, list_selected: i32, list_count: i32) -> Vec<Effect> {
        if self.playing && !self.looping && stream_ended {
            return self.next(list_selected, list_count, false);
        }
        Vec::new()
    }

    /// virtual method for an input event with its flag (`pressed`): the effects, and the
    /// event to hand on to the slider (0x2f, 0x30). The panel's own HandleInputEvent follows.
    pub fn input(&mut self, event: u32, pressed: bool, stream_playing: bool, list_selected: i32, list_count: i32) -> (Vec<Effect>, Option<u32>) {
        if !pressed {
            return (Vec::new(), None);
        }
        match event {
            0x28 | 0x2e => {
                let mut out = Vec::new();
                if stream_playing {
                    out.push(Effect::Stop);
                }
                out.push(Effect::Close);
                (out, None)
            }
            0x29 => (self.loop_button(true), None),
            0x2a => (self.stop(true, stream_playing), None),
            0x2f | 0x30 => (Vec::new(), Some(event)),
            0x36 => (self.next(list_selected, list_count, stream_playing), None),
            _ => (Vec::new(), None),
        }
    }
}

/// The built screen.
pub struct Screen {
    pub p: Panel,
    pub music: Music,
    pub rows: Rows,
    pub list: u32,
    pub slider: u32,
    /// The list's selected index at the last frame (a change is the entry's event 0).
    last_selected: i32,
    /// The slider's value at the last frame (a change is its events).
    last_volume: i32,
    /// The lines the handlers print (the viewer's log).
    pub log: Vec<String>,
    pub closed: bool,
}

/// [Game Options] UnlockedPlanetSongs from ini text (AsINT of the value; none reads 0).
pub fn unlocked_value(ini: &str) -> i32 {
    crate::movie_ini::value(ini, "Game Options", "UnlockedPlanetSongs").map_or(0, crate::movie_ini::atoi)
}

/// The music volume byte the constructor takes from the client options: [Sound Options]
/// Music Volume of the ini, 100 where it has none.
pub fn volume_of(ini: &str) -> u8 {
    crate::movie_ini::value(ini, "Sound Options", "Music Volume").map_or(100, |v| crate::movie_ini::atoi(v).clamp(0, 100) as u8)
}

impl Screen {
    /// The constructor: the panel loaded, the list filled, the slider and the labels set, the
    /// panel added to the manager over what is up (flags 3, modal), as BTN_MUSIC adds it.
    pub fn build(w: &mut MemWorld<ResHost>, ini: &str) -> Res<Screen> {
        let loads: Vec<(&str, u32)> = LOADS.iter().map(|t| (*t, 1)).collect();
        let p = gui_menu::build(w, GUI, &loads)?;
        let list = p.get("LB_MUSIC").unwrap_or(0);
        let slider_c = p.get("SLI_VOLUME").unwrap_or(0);
        if list != 0 {
            // The 0xa4 virtual with 1: bit 5 of the list's flags.
            w.wbits(list + listbox::FLAGS, 0x20, 0x20)?;
        }
        let flags = unlock_flags(unlocked_value(ini));
        let table_rows = table(&mut w.host);
        let es = entries(&table_rows, &flags);
        let scale = gui_menu::scale_of(w)?;
        let height = gui_menu::ftol(f64::from(ENTRY_HEIGHT) * f64::from(scale));
        let mut r = Rows::new(w, list, Class::Button, height);
        let texts: Vec<Vec<u8>> = es.iter().map(|e| w.host.talk(e.strref)).collect();
        r.set(w, &texts)?;
        for &c in &r.rows[..es.len()] {
            // Each row's highlight flag (the controls' bit 2) is cleared.
            w.wbits(c + control::FLAGS, control::HIGHLIGHTS, 0)?;
        }
        let volume = volume_of(ini);
        let music = Music::new(es, volume);
        gui_menu::set_strref(w, &p, "LBL_UNLOCKED", UNLOCKED_STRREF)?;
        gui_menu::set_text(w, &p, "LBL_TRACKNAME", b"")?;
        for (tag, id) in GLYPHS {
            if let (Some(g), Some(c)) = (glyph(id), p.get(tag)) {
                let current = gui_menu::text_of(w, Class::Button, c);
                let text = format!("{g} {current}");
                gui_menu::set_text(w, &p, tag, text.as_bytes())?;
            }
        }
        if slider_c != 0 {
            w.tcall(gui_menu::F_SLIDER_SET_CUR, slider_c, &[u32::from(volume)])?;
        }
        if list != 0 {
            w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, p.panel, &[list, 0])?;
        }
        let m = w.manager;
        w.tcall(gui_menu::F_ADD_PANEL, m, &[p.panel, 3, 1])?;
        w.reset_scratch();
        let mut s = Screen { p, music, rows: r, list, slider: slider_c, last_selected: -1, last_volume: i32::from(volume), log: Vec::new(), closed: false };
        // The constructor's own call of the volume handler for the slider's first value.
        let (cur, max) = s.slider_values(w)?;
        if max > 0 {
            let fx = s.music.volume_changed(cur, max);
            s.apply(w, fx)?;
        }
        s.log.push(format!(
            "titlemusic: {} tracks listed (UnlockedPlanetSongs {:#x}): {}",
            s.music.count,
            unlocked_value(ini),
            s.music.entries.iter().map(|e| e.file.as_str()).collect::<Vec<_>>().join(", ")
        ));
        Ok(s)
    }

    fn slider_values(&self, w: &mut MemWorld<ResHost>) -> Res<(i32, i32)> {
        if self.slider == 0 {
            return Ok((0, 0));
        }
        Ok((w.ri32(self.slider + slider::CUR)?, w.ri32(self.slider + slider::MAX)?))
    }

    pub fn controls(&self) -> Controls {
        let mut c = self.p.controls.clone();
        c.extend(self.rows.rows[..self.music.entries.len()].iter().enumerate().map(|(i, &r)| (format!("ROW{i}"), Class::Button, r)));
        c
    }

    pub fn panels(&self) -> Vec<u32> {
        vec![self.p.panel]
    }

    fn list_state(&self, w: &mut MemWorld<ResHost>) -> Res<(i32, i32)> {
        Ok((i32::from(w.r16(self.list + listbox::SELECTED)? as i16), w.ri32(self.list + listbox::ITEM_COUNT)?))
    }

    /// Applies what a handler asked for to the controls and the sound.
    fn apply(&mut self, w: &mut MemWorld<ResHost>, effects: Vec<Effect>) -> Res<()> {
        for e in effects {
            match e {
                Effect::SetLooping(on) => {
                    crate::ui_audio::with(|a| a.music_set_looping(on));
                }
                Effect::FadeOut => {
                    self.log.push(format!("titlemusic: fade out {FADE_MS} ms"));
                    crate::ui_audio::with(|a| a.music_fade_out(FADE_MS));
                }
                Effect::Stop => {
                    crate::ui_audio::with(|a| a.music_stop());
                }
                Effect::Play(file) => {
                    self.log.push(format!("titlemusic: plays {file} as type {PLAY_TYPE}, looping {}", self.music.looping));
                    crate::ui_audio::with(|a| a.music_play(&file));
                }
                Effect::TrackName(row) => {
                    let text = row.map(|i| w.host.talk(self.music.entries[i].strref)).unwrap_or_default();
                    gui_menu::set_text(w, &self.p, "LBL_TRACKNAME", &text)?;
                }
                Effect::LoopPulse(on) => {
                    self.log.push(format!("titlemusic: loop {}", if on { "on" } else { "off" }));
                    if let Some(c) = self.p.get("BTN_LOOP") {
                        pulse(w, c, on)?;
                    }
                }
                Effect::Select(i) => gui_menu::select(w, self.list, i)?,
                Effect::Highlight { old, new, text } => {
                    if let Some(o) = old.and_then(|i| self.rows.rows.get(i).copied()) {
                        colour_row(w, o, BORDER_OFF, TEXT_OFF)?;
                    }
                    if let Some(&n) = self.rows.rows.get(new) {
                        colour_row(w, n, SELECTED, SELECTED)?;
                    }
                    gui_menu::set_text(w, &self.p, "LBL_TRACKNUM", text.as_bytes())?;
                    self.log.push(format!("titlemusic: track {text}: {}", self.music.entries[new].file));
                }
                Effect::Volume { fraction, option } => {
                    self.log.push(format!("titlemusic: music volume {fraction} (option byte {option})"));
                    crate::ui_audio::with(|a| a.music_volume(fraction));
                }
                Effect::Close => {
                    self.log.push(format!("titlemusic: closed (StartMenuMusic{START_MENU_MUSIC:?}, the click sound, the modal panel popped)"));
                    self.closed = true;
                }
            }
        }
        Ok(())
    }

    /// Once a frame: a change of the list's selection is the entry's event 0, one of the
    /// slider's value its handler; then virtual method's auto advance.
    pub fn frame(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let (sel, count) = self.list_state(w)?;
        if sel != self.last_selected {
            self.last_selected = sel;
            let fx = self.music.select(sel);
            self.apply(w, fx)?;
        }
        let (cur, max) = self.slider_values(w)?;
        if cur != self.last_volume && max > 0 {
            self.last_volume = cur;
            let fx = self.music.volume_changed(cur, max);
            self.apply(w, fx)?;
        }
        let ended = crate::ui_audio::with(|a| a.music_ended()).unwrap_or(false);
        let fx = self.music.frame(ended, sel, count);
        self.apply(w, fx)?;
        self.slider_hovered(w)
    }

    /// SLI_VOLUME's event 0 (the hover; here the manager's hover read each frame): the slider (its
    /// dispatch table ) gets bit 0, its highlight; no handler of event 1 clears it, so it stays.
    pub fn slider_hovered(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        if self.slider != 0 && w.r32(w.manager + tsl_gui::obj::manager::HOVER)? == self.slider {
            w.wbits(self.slider + crate::gui_options::SLIDER_HIGHLIGHT, 1, 1)?;
        }
        Ok(())
    }

    /// A button released: the handler of its 0x27 event.
    pub fn clicked(&mut self, w: &mut MemWorld<ResHost>, c: u32) -> Res<()> {
        let playing = crate::ui_audio::with(|a| a.music_playing()).unwrap_or(false);
        let (sel, count) = self.list_state(w)?;
        // The mouse over a row is over the list: its release is the selected row's.
        let c = if c == self.list && sel >= 0 { self.rows.rows.get(sel as usize).copied().unwrap_or(c) } else { c };
        let tag = self.p.tag(c).map(str::to_string);
        let fx = match tag.as_deref() {
            Some("BTN_PLAY") => self.music.play(true, playing),
            Some("BTN_LOOP") => self.music.loop_button(true),
            Some("BTN_STOP") => self.music.stop(true, playing),
            Some("BTN_NEXT") => self.music.next(sel, count, playing),
            Some("BTN_BACK") => self.music.input(EV_BACK, true, playing, sel, count).0,
            _ => match self.rows.index_of(c) {
                // A row clicked: the list selects it (event 0), and its 0x27 event is the play handler.
                Some(i) if i < self.music.entries.len() => {
                    gui_menu::select(w, self.list, i as i32)?;
                    self.last_selected = i as i32;
                    let mut fx = self.music.select(i as i32);
                    fx.extend(self.music.play(true, playing));
                    fx
                }
                _ => Vec::new(),
            },
        };
        self.apply(w, fx)
    }

    /// An input event: the panel's virtual method, and for Enter (event 0x27) the selected row's.
    pub fn event(&mut self, w: &mut MemWorld<ResHost>, event: u32) -> Res<()> {
        let playing = crate::ui_audio::with(|a| a.music_playing()).unwrap_or(false);
        let (sel, count) = self.list_state(w)?;
        let (fx, to_slider) = self.music.input(event, true, playing, sel, count);
        self.apply(w, fx)?;
        if let Some(e) = to_slider {
            w.vcall(self.slider, 0x3c, &[e, 1])?;
            w.reset_scratch();
        } else if event == EV_ACCEPT && self.music.selected.is_some() {
            let fx = self.music.play(true, playing);
            self.apply(w, fx)?;
        }
        Ok(())
    }
}

/// An entry's colours: the border and the text's default colour.
fn colour_row(w: &mut MemWorld<ResHost>, c: u32, border: [f32; 3], text: [f32; 3]) -> Res<()> {
    for (i, v) in border.iter().enumerate() {
        w.wf32(c + tsl_gui::obj::button::BORDER + tsl_gui::obj::border::COLOR + 4 * i as u32, *v)?;
    }
    let v = w.scratch(12)?;
    for (i, x) in text.iter().enumerate() {
        w.wf32(v + 4 * i as u32, *x)?;
    }
    w.tcall(gui_menu::F_SET_DEFAULT_COLOR, gui_menu::text_params(Class::Button, c), &[v])?;
    w.reset_scratch();
    Ok(())
}

/// CSWGuiBorderParams::SetPulsingAlpha(on, on, 0) on the button's border and its highlight's.
fn pulse(w: &mut MemWorld<ResHost>, c: u32, on: bool) -> Res<()> {
    let flag = u32::from(on);
    for part in [tsl_gui::obj::button::BORDER, tsl_gui::obj::button::HILIGHT] {
        w.tcall(gui_menu::F_BORDER_SET_PULSING, c + part + tsl_gui::obj::border::PARAMS, &[flag, flag, 0])?;
    }
    w.reset_scratch();
    Ok(())
}

/// The install's swkotor2.ini text (read only), or "".
pub fn ini_text(game: &Path) -> String {
    std::fs::read_to_string(game.join("swkotor2.ini")).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows() -> Vec<Row> {
        let r = |f: &str, s: u32, u: i32| Row { file: f.into(), strref: s, unlock: u };
        vec![r("mus_main", 1, 0), r("mus_kreia", 2, 9), r("mus_a_200", 3, 2), r("mus_a_001", 4, 0), r("odd", 5, 11), r("neg", 6, -1)]
    }

    /// The constructor: flag i is bit i of UnlockedPlanetSongs, flag 0 forced on.
    #[test]
    fn flags_are_the_ini_bits_with_the_first_always_on() {
        assert_eq!(unlock_flags(0), [true, false, false, false, false, false, false, false, false, false, false]);
        let f = unlock_flags(1 << 2 | 1 << 9 | 1 << 12);
        assert!(f[0] && f[2] && f[9] && !f[1] && !f[10]);
        assert_eq!(unlock_flags(-1), [true; 11]);
    }

    /// : UnlockPlanet in 0..=10 (cmp 0 jl, cmp 0xb jge) and its flag set.
    #[test]
    fn rows_are_listed_by_their_planet_flag() {
        let none = entries(&rows(), &unlock_flags(0));
        assert_eq!(none.iter().map(|e| e.file.as_str()).collect::<Vec<_>>(), ["mus_main", "mus_a_001"]);
        let some = entries(&rows(), &unlock_flags(1 << 9 | 1 << 2));
        assert_eq!(some.iter().map(|e| e.file.as_str()).collect::<Vec<_>>(), ["mus_main", "mus_kreia", "mus_a_200", "mus_a_001"]);
        assert_eq!(some[1].strref, 2);
    }

    fn music() -> Music {
        Music::new(vec![Entry { file: "a".into(), strref: 1 }, Entry { file: "b".into(), strref: 2 }, Entry { file: "c".into(), strref: 3 }], 100)
    }

    /// : the new row is selected, LBL_TRACKNUM reads "%d/%d" with the index + 1 and
    /// the constructor's count; the previous one is named for its colours back.
    #[test]
    fn selecting_a_row_names_the_track_number_and_the_old_row() {
        let mut m = music();
        assert_eq!(m.select(1), vec![Effect::Highlight { old: None, new: 1, text: "2/3".into() }]);
        assert_eq!(m.select(2), vec![Effect::Highlight { old: Some(1), new: 2, text: "3/3".into() }]);
        assert!(m.select(3).is_empty() && m.select(-1).is_empty());
        assert_eq!(m.selected, Some(2));
    }

    /// : nothing selected or no rows does nothing; a press with a stream playing fades
    /// it out and clears the name before the new track starts; looping is set first.
    #[test]
    fn play_starts_the_selected_row_after_fading_a_playing_stream() {
        let mut m = music();
        assert!(m.play(true, false).is_empty() && !m.playing);
        m.select(1);
        assert_eq!(m.play(true, false), vec![Effect::SetLooping(false), Effect::Play("b".into()), Effect::TrackName(Some(1))]);
        assert!(m.playing);
        m.looping = true;
        assert_eq!(m.play(true, true), vec![Effect::SetLooping(true), Effect::FadeOut, Effect::TrackName(None), Effect::Play("b".into()), Effect::TrackName(Some(1))]);
        // Without the press only the flag is set (the handler's tail after the if).
        let mut n = music();
        n.select(0);
        assert!(n.play(false, false).is_empty() && n.playing);
    }

    #[test]
    fn loop_and_stop() {
        let mut m = music();
        assert_eq!(m.loop_button(true), vec![Effect::SetLooping(true), Effect::LoopPulse(true)]);
        assert_eq!(m.loop_button(true), vec![Effect::SetLooping(false), Effect::LoopPulse(false)]);
        assert!(m.loop_button(false).is_empty() && !m.looping);
        m.playing = true;
        assert!(m.stop(true, false).is_empty() && m.playing);
        assert_eq!(m.stop(true, true), vec![Effect::FadeOut, Effect::TrackName(None)]);
        assert!(!m.playing);
        assert!(Music::new(Vec::new(), 0).stop(true, true).is_empty());
    }

    /// : the first row with nothing selected, else the list's selected + 1 (0 past the
    /// count), then the row plays.
    #[test]
    fn next_steps_the_list_and_wraps() {
        let mut m = music();
        let fx = m.next(-1, 3, false);
        assert_eq!(fx[0], Effect::Select(0));
        assert!(matches!(fx[1], Effect::Highlight { old: None, new: 0, .. }));
        assert_eq!(fx[2..], [Effect::SetLooping(false), Effect::Play("a".into()), Effect::TrackName(Some(0))]);
        let fx = m.next(1, 3, true);
        assert_eq!(fx[0], Effect::Select(2));
        assert!(fx.contains(&Effect::FadeOut) && fx.contains(&Effect::Play("c".into())));
        let fx = m.next(2, 3, false);
        assert_eq!(fx[0], Effect::Select(0));
        assert!(fx.contains(&Effect::Play("a".into())));
    }

    /// : cur / max in single precision, the option byte cur's low byte.
    /// : the hover on SLI_VOLUME sets its highlight bit, which stays when the hover
    /// moves on (the slider has no event 1 handler).
    #[test]
    fn the_slider_keeps_its_highlight_once_hovered() {
        let Some(game) = tsl_render::steam_install() else { return };
        let mut w = crate::gui::Gui::world(&game, None, 1280, 720).expect("the GUI's world");
        let mut m = Screen::build(&mut w, "").expect("the screen");
        assert_ne!(m.slider, 0);
        let hover = w.manager + tsl_gui::obj::manager::HOVER;
        let bit = |w: &mut MemWorld<ResHost>, s: u32| w.r32(s + crate::gui_options::SLIDER_HIGHLIGHT).unwrap() & 1;
        w.wbits(m.slider + crate::gui_options::SLIDER_HIGHLIGHT, 1, 0).unwrap();
        w.w32(hover, m.list).unwrap();
        m.slider_hovered(&mut w).unwrap();
        assert_eq!(bit(&mut w, m.slider), 0);
        w.w32(hover, m.slider).unwrap();
        m.slider_hovered(&mut w).unwrap();
        assert_eq!(bit(&mut w, m.slider), 1);
        w.w32(hover, m.list).unwrap();
        m.slider_hovered(&mut w).unwrap();
        assert_eq!(bit(&mut w, m.slider), 1);
    }

    #[test]
    fn the_slider_sets_the_music_volume() {
        let mut m = music();
        assert_eq!(m.volume_changed(50, 100), vec![Effect::Volume { fraction: 0.5, option: 50 }]);
        assert_eq!(m.volume_changed(100, 100), vec![Effect::Volume { fraction: 1.0, option: 100 }]);
        let Effect::Volume { fraction, .. } = m.volume_changed(1, 3)[0].clone() else { panic!() };
        assert_eq!(fraction.to_bits(), ((1.0f64 / 3.0) as f32).to_bits());
        assert_eq!(m.volume_changed(300, 100)[0], Effect::Volume { fraction: 3.0, option: 44 });
    }

    /// virtual method: only a started, non-looping track whose stream ended moves on.
    #[test]
    fn a_finished_track_moves_on_unless_it_loops() {
        let mut m = music();
        m.select(0);
        m.play(true, false);
        assert!(m.frame(false, 0, 3).is_empty());
        m.looping = true;
        assert!(m.frame(true, 0, 3).is_empty());
        m.looping = false;
        let fx = m.frame(true, 0, 3);
        assert!(fx.contains(&Effect::Play("b".into())));
        m.playing = false;
        assert!(m.frame(true, 0, 3).is_empty());
    }

    /// virtual method's cases: 0x28 and 0x2e close (a playing stream stopped
    /// first), 0x29/0x2a/0x36 press loop, stop and next, 0x2f/0x30 go to the slider; no press, nothing.
    #[test]
    fn the_input_events() {
        let mut m = music();
        assert_eq!(m.input(0x28, true, true, 0, 3).0, vec![Effect::Stop, Effect::Close]);
        assert_eq!(m.input(0x2e, true, false, 0, 3).0, vec![Effect::Close]);
        assert!(m.input(0x28, false, true, 0, 3).0.is_empty());
        assert_eq!(m.input(0x29, true, false, 0, 3).0, vec![Effect::SetLooping(true), Effect::LoopPulse(true)]);
        m.playing = true;
        assert_eq!(m.input(0x2a, true, true, 0, 3).0, vec![Effect::FadeOut, Effect::TrackName(None)]);
        assert_eq!(m.input(0x2f, true, false, 0, 3), (Vec::new(), Some(0x2f)));
        assert_eq!(m.input(0x30, true, false, 0, 3).1, Some(0x30));
        assert!(m.input(0x36, true, false, -1, 3).0.contains(&Effect::Play("a".into())));
        assert!(m.input(0x31, true, false, 0, 3).0.is_empty());
    }

    /// The glyph prefix chooses (the strings at : 0x14, 0x12, 0x13
    /// 0x11, 0x10 each followed by a space).
    #[test]
    fn the_glyphs() {
        assert_eq!(glyph(0x61), Some('\u{10}'));
        assert_eq!(glyph(0x62), Some('\u{11}'));
        assert_eq!(glyph(0x64), Some('\u{14}'));
        assert_eq!(glyph(0x78), Some('\u{12}'));
        assert_eq!(glyph(0x79), Some('\u{13}'));
        assert_eq!(glyph(0x60), None);
    }

    #[test]
    fn the_ini_keys() {
        let ini = "[Game Options]\nUnlockedPlanetSongs=516\n[Sound Options]\nMusic Volume=40\n";
        assert_eq!(unlocked_value(ini), 516);
        assert_eq!(volume_of(ini), 40);
        assert_eq!((unlocked_value(""), volume_of("")), (0, 100));
    }
}
