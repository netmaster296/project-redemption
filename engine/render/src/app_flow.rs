use tsl_world::c2da::C2da;
use tsl_world::crt;

/// CClientExoAppInternal's fields these functions read and write (offset in each comment).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct App {
    /// : the menu music is to start (StartMenuMusic clears it).
    pub menu_music_due: bool,
    /// : the menu music's streaming source (0: none).
    pub menu_music: u32,
    /// : the load music's streaming source (0: none).
    pub load_music: u32,
    /// != 0: the GUI manager.
    pub gui_manager: bool,
    /// != 0: the load screen's panel.
    pub load_screen: bool,
    pub pending_flag: u32,
    pub pending_text: Vec<u8>,
    /// : set while the load music must not start.
    pub load_music_off: u32,
    /// and : the load screen's picture name, and whether it was set since the screen last showed it.
    pub load_picture: Vec<u8>,
    pub load_picture_set: u32,
    /// : the load music's name.
    pub load_music_name: Vec<u8>,
    /// != 0: the in-game GUI (ShowLoadScreen fades only when it exists).
    pub in_game_gui: bool,
    /// : the milliseconds spent since the last hint; : the low-resolution timer at the last call.
    pub hint_spent: u32,
    pub hint_timer: u32,
    /// : the next gameplay hint's row; + category: the next story hint's row, per area number 0 to 10.
    pub gameplay_row: u8,
    pub story_row: [u8; 11],
}

/// What the standalone functions call out of the object. Each method is one exe call (its address in the comment)
/// the standalone's implementation answers it, a test logs it.
pub trait Host {
    /// != 0: the sound engine exists.
    fn sound_engine(&self) -> bool;
    fn sound_state(&mut self, state: u32, flag: u32);
    /// allocator(4) + CExoStreamingSoundSource::CExoStreamingSoundSource(kind): the new source's handle.
    fn stream_new(&mut self, kind: u32) -> u32;
    /// CExoStreamingSoundSource::SetLooping.
    fn stream_set_looping(&mut self, source: u32, on: u32);
    /// CExoStreamingSoundSource::SetVolume.
    fn stream_set_volume(&mut self, source: u32, volume: u8);
    /// CExoStreamingSoundSource::SetPriorityGroup.
    fn stream_set_priority_group(&mut self, source: u32, group: u8);
    fn stream_play(&mut self, source: u32, resref: &[u8], kind: u32, a: u32, b: u32, c: u32);
    /// CExoStreamingSoundSource::IsPlaying.
    fn stream_is_playing(&mut self, source: u32) -> bool;
    /// CExoStreamingSoundSource::Resume.
    fn stream_resume(&mut self, source: u32);
    /// CExoStreamingSoundSource::GetFilePlaying: the resref it plays.
    fn stream_file_playing(&mut self, source: u32) -> Vec<u8>;
    /// CExoStreamingSoundSource::Stop.
    fn stream_stop(&mut self, source: u32, arg: u32);
    fn stream_free(&mut self, source: u32);
    fn stream_fade(&mut self, source: u32, ms: u32);
    /// CExoSound::Render.
    fn sound_render(&mut self);
    /// CExoTimers::GetHighResolutionTimer / 1000: the clock in milliseconds.
    fn now_ms(&mut self) -> u32;
    /// CExoTimers::GetLowResolutionTimer.
    fn low_res_timer(&mut self) -> u32;
    /// `*!= 0`: the server app's internal object exists.
    fn server_app(&self) -> bool;
    /// `*(* + 4)!= 0`: and the object it holds.
    fn server_internal(&self) -> bool;
    /// : the current server module's name, empty with no module.
    fn server_module_name(&mut self) -> Vec<u8>;
    fn module_is_story(&mut self, module: &[u8]) -> bool;
    /// The ini: a value as
    /// text (an empty or missing key reads as an empty string).
    fn ini_read(&mut self, file: &str, section: &str, key: &str) -> Vec<u8>;
    fn ini_write_int(&mut self, value: i32, file: &str, section: &str, key: &str);
    /// allocator(0x54) + C2DA::C2DA(CResRef(name)) + Load2DArray: the table, None when it does not load
    fn load_2da(&mut self, name: &str) -> Option<C2da>;
    /// CSWGuiLoadScreen::SetHint's (the hint's text into the label), with the load screen up.
    fn set_hint_text(&mut self, strref: i32);
}

/// GetNextLoadScreenHintSTRREF's ini key: the bit mask of planet songs the game has
/// unlocked (a module's number, its first digit, is its bit).
pub const INI_FILE: &str = ".\\swkotor2.ini";
pub const INI_SECTION: &str = "Game Options";
pub const INI_KEY_SONGS: &str = "UnlockedPlanetSongs";
/// The module that unlocks nothing: the finale's.
pub const FINALE_MODULE: &[u8] = b"950COR";

/// CExoString::operator[](0): the first byte, 0 when the string is empty.
fn first_byte(s: &[u8]) -> u8 {
    s.first().copied().unwrap_or(0)
}

pub fn next_hint_strref(app: &mut App, host: &mut dyn Host, module: &[u8], mode: u8) -> i32 {
    if !module.is_empty() {
        // `local_1e = first - '0'`, and the finale's name makes it 0xff, which is no bit (the test is `< 10`):
        // CExoString::CompareNoCase answers TRUE for equal names, and the engine sets 0xff
        // when that is nonzero.
        let mut bit = first_byte(module).wrapping_sub(b'0');
        if module.eq_ignore_ascii_case(FINALE_MODULE) {
            bit = 0xff;
        }
        if bit < 10 {
            let text = host.ini_read(INI_FILE, INI_SECTION, INI_KEY_SONGS);
            let mut songs = if text.is_empty() { 0 } else { crt::atol(&text) };
            songs |= 1i32.wrapping_shl(u32::from(bit & 0x1f));
            host.ini_write_int(songs, INI_FILE, INI_SECTION, INI_KEY_SONGS);
        }
    }
    let story = match mode {
        1 => false,
        2 => true,
        _ => host.server_app() && host.server_internal() && host.module_is_story(module),
    };
    let mut strref = 0i32;
    if !story {
        let Some(table) = host.load_2da("loadscreenhints") else { return 0 };
        let mut value = 0i32;
        let mut read = |row: u8| {
            let (v, found) = table.int_entry(i32::from(row), b"GamePlayHint");
            if let Some(v) = v {
                value = v;
            }
            found
        };
        if read(app.gameplay_row) {
            strref = value;
            app.gameplay_row = app.gameplay_row.wrapping_add(1);
        } else {
            app.gameplay_row = 0;
            if read(app.gameplay_row) {
                strref = value;
                app.gameplay_row = app.gameplay_row.wrapping_add(1);
            }
        }
        return strref;
    }
    let Some(table) = host.load_2da("loadstoryhints") else { return 0 };
    let category = first_byte(module).wrapping_sub(b'0');
    if category > 10 {
        return 0;
    }
    let limit = table.rows() + 1;
    let mut tries = 0i32;
    let mut value = 0i32;
    loop {
        let row = i32::from(app.story_row[usize::from(category)]);
        let (v, found) = table.int_entry(row, b"AreaNumber");
        if let Some(v) = v {
            value = v;
        }
        if !found {
            app.story_row[usize::from(category)] = 0;
            tries += 1;
            if tries > limit {
                break;
            }
            continue;
        }
        if value != i32::from(category) {
            let at = usize::from(category);
            app.story_row[at] = app.story_row[at].wrapping_add(1);
            tries += 1;
            if tries > limit {
                break;
            }
            continue;
        }
        // The area's own row: its StoryHint, 0 when the cell is empty.
        let row = i32::from(app.story_row[usize::from(category)]);
        let (v, found) = table.int_entry(row, b"StoryHint");
        if let Some(v) = v {
            value = v;
        }
        strref = if found { value } else { 0 };
        let at = usize::from(category);
        app.story_row[at] = app.story_row[at].wrapping_add(1);
        break;
    }
    strref
}

pub fn update_loading_screen_hint(app: &mut App, host: &mut dyn Host, screen_loaded: bool) {
    if !screen_loaded {
        return;
    }
    let now = host.low_res_timer();
    let before = if app.hint_timer == 0 { now } else { app.hint_timer };
    let delta = now.wrapping_sub(before);
    app.hint_timer = now;
    app.hint_spent = app.hint_spent.wrapping_add(delta);
    if app.hint_spent < 10_000 {
        return;
    }
    app.hint_spent = 0;
    // `local_60`: 1 (no name) unless the server app's internal exists and its module's name has a length.
    let named = host.server_app() && !host.server_module_name().is_empty();
    if named {
        let name = host.server_module_name();
        let strref = next_hint_strref(app, host, &name, 2);
        set_hint(app, host, strref);
    } else {
        let strref = next_hint_strref(app, host, b"", 1);
        set_hint(app, host, strref);
    }
}

pub fn set_hint(app: &App, host: &mut dyn Host, strref: i32) {
    if app.load_screen {
        host.set_hint_text(strref);
    }
}

pub fn load_screen_flag(app: &App, panel_field_59c: u32) -> u32 {
    if app.load_screen { panel_field_59c } else { 0 }
}

/// LoadScreenExists: the panel and the manager exist and the manager holds the panel (`cached` is
/// CMFCVisualManagerBitmapCache::IsCached's answer, which the caller computes only when both exist).
pub fn load_screen_exists(app: &App, cached: impl FnOnce() -> bool) -> bool {
    app.load_screen && app.gui_manager && cached()
}

pub fn pending_set(app: &mut App, text: &[u8]) {
    app.pending_text = text.to_vec();
    app.pending_flag = 1;
}

pub fn pending_take(app: &mut App) -> &[u8] {
    app.pending_flag = 0;
    &app.pending_text
}

/// C2DA::GetCExoStringEntry by a row's label: the out string and whether the cell was found. A missing row
/// or column leaves the table's default text in the out string.
pub fn string_by_label(table: &C2da, label: &[u8], column: &[u8]) -> (Vec<u8>, bool) {
    let row = table.row_by_label(label).unwrap_or(-1);
    table.string_entry(row, column)
}

/// What CExoResMan::Exists answers, by resource type.
pub trait Resources {
    fn exists(&mut self, name: &[u8], res_type: u16) -> bool;
}

/// The resource types the load screen asks about: tga (3), tpc (0xbbf) for the picture, wav (8) for the music.
pub const RES_TGA: u16 = 3;
pub const RES_TPC: u16 = 0xbbf;
pub const RES_WAV: u16 = 8;

pub fn resref_of(name: &[u8]) -> Vec<u8> {
    name.iter().take(16).map(u8::to_ascii_lowercase).collect()
}

/// The text `Format("load_%s", name)` makes.
fn load_name(module: &[u8]) -> Vec<u8> {
    let mut s = b"load_".to_vec();
    s.extend_from_slice(module);
    s
}

/// The loadscreens.2da column `column` for `module`, as and GetLoadMusicByModuleName look it up: the
/// module's row; failing that "load_<module>" when a resource of that name exists (`types`), failing that the DEFAULT
/// row. `out` starts empty and keeps what the failed lookups leave in it. Returns the text.
fn load_screen_lookup(table: &C2da, res: &mut dyn Resources, module: &[u8], column: &[u8], types: &[u16]) -> Vec<u8> {
    let (mut out, found) = string_by_label(table, module, column);
    if !found {
        out = load_name(module);
        if !types.iter().any(|&t| res.exists(&resref_of(&out), t)) {
            let (text, _) = string_by_label(table, b"DEFAULT", column);
            out = text;
        }
    }
    out
}

pub fn set_load_picture(app: &mut App, table: &C2da, res: &mut dyn Resources, module: &[u8]) {
    if module.is_empty() {
        app.load_picture.clear();
        app.load_picture_set = 1;
        return;
    }
    let name = load_screen_lookup(table, res, module, b"BMPResRef", &[RES_TGA, RES_TPC]);
    if app.load_picture.eq_ignore_ascii_case(&name) {
        return;
    }
    app.load_picture = name;
    app.load_picture_set = 1;
}

pub fn load_music_by_module_name(table: &C2da, res: &mut dyn Resources, module: &[u8]) -> Vec<u8> {
    if module.is_empty() {
        return Vec::new();
    }
    load_screen_lookup(table, res, module, b"MusicResRef", &[RES_WAV])
}

/// The menu music's resref.
pub const MENU_MUSIC: &[u8] = b"mus_sion";

pub fn start_menu_music(app: &mut App, host: &mut dyn Host, volume: u8, group: u8) {
    let wrong_file = app.menu_music != 0 && {
        let playing = host.stream_file_playing(app.menu_music);
        // CResRef::operator!=(CExoString): the resref, compared as text up to 16 bytes.
        !resref_equals(&playing, MENU_MUSIC)
    };
    if !app.menu_music_due && !wrong_file {
        return;
    }
    app.menu_music_due = false;
    if wrong_file {
        stop_menu_music(app, host);
    }
    if app.menu_music == 0 {
        let source = host.stream_new(0);
        app.menu_music = source;
        host.stream_set_looping(source, 1);
        host.stream_set_volume(source, volume);
        host.stream_set_priority_group(source, group);
        host.stream_play(source, MENU_MUSIC, 8, 0, 1, 0);
    } else if !host.stream_is_playing(app.menu_music) {
        host.stream_play(app.menu_music, MENU_MUSIC, 8, 0, 1, 1);
    }
}

/// CResRef::operator==(CExoString): `memcmp(string.CStr, resref, min(strlen + 1, 16)) == 0`
/// the text with its NUL against the 16 bytes of the resref (a short slice reads as zero-padded), case-sensitive.
pub fn resref_equals(resref: &[u8], text: &[u8]) -> bool {
    let n = (text.len() + 1).min(16);
    (0..n).all(|i| text.get(i).copied().unwrap_or(0) == resref.get(i).copied().unwrap_or(0))
}

pub fn stop_menu_music(app: &mut App, host: &mut dyn Host) {
    if app.menu_music != 0 {
        fade_and_stop(host, app.menu_music, 500);
        let source = app.menu_music;
        if source != 0 {
            host.stream_free(source);
        }
        app.menu_music = 0;
    }
}

pub fn fade_and_stop(host: &mut dyn Host, source: u32, ms: u32) {
    let start = host.now_ms();
    let mut now = start;
    host.stream_fade(source, ms);
    while now.wrapping_sub(start) < ms {
        host.sound_render();
        now = host.now_ms();
    }
}

pub fn start_load_music(app: &mut App, host: &mut dyn Host) {
    if app.menu_music != 0 {
        stop_menu_music(app, host);
    }
    if !host.sound_engine() || app.load_music_off != 0 {
        return;
    }
    if app.load_music == 0 {
        if app.load_music_name.is_empty() {
            // is 3.
            host.sound_state(LOAD_MUSIC_OFF_STATE, 0);
        } else {
            let source = host.stream_new(1);
            app.load_music = source;
            host.stream_set_looping(source, 1);
            host.stream_set_priority_group(source, 2);
            let name = app.load_music_name.clone();
            host.stream_play(source, &name, 8, 0, 1, 0);
        }
    } else if !host.stream_is_playing(app.load_music) {
        host.stream_resume(app.load_music);
    }
}

pub const LOAD_MUSIC_OFF_STATE: u32 = 3;
pub const LOAD_MUSIC_STATE: u32 = 4;

pub fn stop_load_music(app: &mut App, host: &mut dyn Host) {
    if app.load_music != 0 {
        host.stream_stop(app.load_music, 0);
        let source = app.load_music;
        if source != 0 {
            host.stream_free(source);
        }
        app.load_music = 0;
    }
}

pub fn take_load_music_if_same(app: &mut App, resref: &[u8]) -> u32 {
    let mut taken = 0;
    if app.load_music != 0 {
        let end = resref.iter().take(16).position(|&b| b == 0).unwrap_or(resref.len().min(16));
        if resref[..end].eq_ignore_ascii_case(&app.load_music_name) {
            taken = app.load_music;
            app.load_music = 0;
        }
    }
    taken
}

/// : the menu music fades over 2500 ms while the engine renders for 750 ms, then the
/// source stops (Stop(0)).
pub fn fade_menu_music_short(app: &App, host: &mut dyn Host) {
    let start = host.now_ms();
    let mut now = start;
    if app.menu_music != 0 {
        host.stream_fade(app.menu_music, 0x9c4);
    }
    while now.wrapping_sub(start) < 0x2ee {
        host.sound_render();
        now = host.now_ms();
    }
    if app.menu_music != 0 {
        host.stream_stop(app.menu_music, 0);
    }
}

pub fn state_one_and_render(host: &mut dyn Host) {
    let start = host.now_ms();
    let mut now = start;
    host.sound_state(1, 0);
    while now.wrapping_sub(start) < 500 {
        host.sound_render();
        now = host.now_ms();
    }
}

/// ShowLoadScreen's first part: the sound engine's state: saving selects 3, else a load music name selects 4.
pub fn show_load_screen_sound(app: &App, host: &mut dyn Host, saving: bool) {
    if !host.sound_engine() {
        return;
    }
    if saving {
        host.sound_state(LOAD_MUSIC_OFF_STATE, 0);
    } else if !app.load_music_name.is_empty() {
        host.sound_state(LOAD_MUSIC_STATE, 0);
    }
}

#[cfg(test)]
pub(crate) mod tests;
