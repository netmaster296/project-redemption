use crate::event_table::as_int;
use crate::options_save::Fields;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Extra {
    pub f0c: f32,
    pub cheats: u32,
    pub overrides: [f32; 3],
    pub force_speed: u8,
}

impl Default for Extra {
    fn default() -> Extra {
        Extra { f0c: 0.0, cheats: 0, overrides: [-1.0; 3], force_speed: 0 }
    }
}

/// The persistent visual effects swaps on the party (0x1f40 = 8000 with the frame buffer
/// off, 0x1f42 with it on: the two forms of one effect).
pub const VFX_FRAME_BUFFER_OFF: u32 = 8000;
pub const VFX_FRAME_BUFFER_ON: u32 = 0x1f42;

/// What the setters call out of themselves.
pub trait SetterCalls {
    fn shadows_on(&mut self);
    fn shadows_off(&mut self);
    fn soft_shadows_on(&mut self);
    fn soft_shadows_off(&mut self);
    fn grass_on(&mut self);
    fn grass_off(&mut self);
    /// AurSetAntiAliasingMode.
    fn set_anti_aliasing_mode(&mut self, mode: u32);
    /// -> CClientExoAppInternal::SetTexturePack(quality, 1).
    fn set_texture_pack(&mut self, quality: u32);
    fn set_anisotropy(&mut self, level: u32);
    fn set_vsync(&mut self, on: u32);
    fn frame_buffer_on(&mut self);
    fn frame_buffer_off(&mut self);
    /// CClientExoApp::GetSWParty on the client app; the party's object (0: none).
    fn get_party(&mut self) -> u32;
    /// The party's count (its first dword).
    fn party_count(&mut self, party: u32) -> u32;
    /// CSWParty::GetCharacter: the client creature (0: none).
    fn get_character(&mut self, party: u32, index: u32) -> u32;
    /// The creature's virtual method: it has this persistent effect.
    fn has_effect(&mut self, creature: u32, id: u32) -> bool;
    /// AurCheckFrameBufferModificationsAvailable.
    fn frame_buffer_modifications_available(&mut self) -> bool;
    /// The creature's virtual method: the effect removed.
    fn remove_effect(&mut self, creature: u32, id: u32);
    /// The creature's virtual method (id, 0, 0x7f000000, 0x7f000000, 0, 0, &(0, 0, 0)): the effect added.
    fn add_effect(&mut self, creature: u32, id: u32);
    /// (the GUI manager) isn't null.
    fn gui_manager(&self) -> bool;
    /// CSWGuiManager::UpdateAllFonts.
    fn update_all_fonts(&mut self);
    fn set_gui_manager_scale(&mut self, value: f32);
    /// and its +4 aren't null: the client app exists.
    fn client_app(&self) -> bool;
    fn set_mouse_mode(&mut self, software: u32);
    /// (the sound engine) isn't null.
    fn sound_engine(&self) -> bool;
    /// : the music volume.
    fn music_volume(&mut self, volume: f32);
    /// : the voiceover volume.
    fn voice_volume(&mut self, volume: f32);
    /// : the sound effects volume.
    fn effects_volume(&mut self, volume: f32);
}

/// : Shadows.
pub fn set_shadows<C: SetterCalls + ?Sized>(o: &mut Fields, c: &mut C, v: u32) {
    o.shadows = v;
    if o.shadows == 0 {
        c.shadows_off();
    } else {
        c.shadows_on();
    }
}

/// : Soft Shadows.
pub fn set_soft_shadows<C: SetterCalls + ?Sized>(o: &mut Fields, c: &mut C, v: u32) {
    o.soft_shadows = v;
    if o.soft_shadows == 0 {
        c.soft_shadows_off();
    } else {
        c.soft_shadows_on();
    }
}

/// : Grass.
pub fn set_grass<C: SetterCalls + ?Sized>(o: &mut Fields, c: &mut C, v: u32) {
    o.grass = v;
    if o.grass == 0 {
        c.grass_off();
    } else {
        c.grass_on();
    }
}

/// : Anti Aliasing (a byte).
pub fn set_anti_aliasing<C: SetterCalls + ?Sized>(o: &mut Fields, c: &mut C, v: u32) {
    o.anti_aliasing = v as u8;
    c.set_anti_aliasing_mode(u32::from(v as u8));
}

/// : Texture Quality (a byte).
pub fn set_texture_quality<C: SetterCalls + ?Sized>(o: &mut Fields, c: &mut C, v: u32) {
    o.texture_quality = v as u8;
    c.set_texture_pack(u32::from(o.texture_quality));
}

/// : Anisotropy.
pub fn set_anisotropy<C: SetterCalls + ?Sized>(o: &mut Fields, c: &mut C, v: u32) {
    o.anisotropy = v;
    c.set_anisotropy(v);
}

/// : V-Sync.
pub fn set_vsync<C: SetterCalls + ?Sized>(o: &mut Fields, c: &mut C, v: u32) {
    o.vsync = v;
    c.set_vsync(u32::from(o.vsync != 0));
}

/// : Frame Buffer. The party's members swap the effect that goes with the setting (when
/// they have the other one and the renderer can modify the frame buffer).
pub fn set_frame_buffer<C: SetterCalls + ?Sized>(o: &mut Fields, c: &mut C, v: u32) {
    let party = c.get_party();
    o.frame_buffer = v;
    let (has, add) = if o.frame_buffer == 0 { (VFX_FRAME_BUFFER_OFF, VFX_FRAME_BUFFER_ON) } else { (VFX_FRAME_BUFFER_ON, VFX_FRAME_BUFFER_OFF) };
    if o.frame_buffer == 0 {
        c.frame_buffer_off();
    } else {
        c.frame_buffer_on();
    }
    if party == 0 {
        return;
    }
    // `local_9` is a byte, compared with the count as an int.
    let mut i: u8 = 0;
    while u32::from(i) < c.party_count(party) {
        let creature = c.get_character(party, u32::from(i));
        if creature != 0 && c.has_effect(creature, has) && c.frame_buffer_modifications_available() {
            c.remove_effect(creature, has);
            c.add_effect(creature, add);
        }
        i = i.wrapping_add(1);
    }
}

/// : Use Small Fonts (the argument is tested whole for the size, by its bit 0 for the option).
pub fn set_small_fonts<C: SetterCalls + ?Sized>(o: &mut Fields, c: &mut C, v: u32) {
    o.feedback = (o.feedback & !0x100) | ((v & 1) << 8);
    o.font_size = if v == 0 { 2 } else { 1 };
    if c.gui_manager() {
        c.update_all_fonts();
    }
}

pub fn set_gui_scale<C: SetterCalls + ?Sized>(x: &mut Extra, c: &mut C, v: f32) {
    x.f0c = v;
    if c.gui_manager() {
        c.set_gui_manager_scale(v);
    }
}

/// CClientOptions::SetEnableHardwareMouseCursor: with the client app up, the mouse mode
/// (software when the hardware cursor is off) and +0 bit 1.
pub fn set_hardware_cursor<C: SetterCalls + ?Sized>(o: &mut Fields, c: &mut C, v: u32) {
    if c.client_app() {
        c.set_mouse_mode(u32::from(v == 0));
        o.flags = (o.flags & !2) | ((v & 1) << 1);
    }
}

/// / / (`which` 0, 1, 2): a camera keyboard number. The
/// override is written only when it isn't -1.0 (it always is: it keeps its static value).
pub fn set_camera_number(o: &mut Fields, x: &mut Extra, which: usize, v: f32) {
    if x.overrides[which] != -1.0 {
        x.overrides[which] = v;
    }
    o.camera[which] = v;
}

pub fn camera_number(o: &Fields, x: &Extra, which: usize) -> f32 {
    if x.overrides[which] == -1.0 { o.camera[which] } else { x.overrides[which] }
}

/// : the volumes to the sound engine (a byte over 100.0, as the x87 divides and stores a float).
pub fn sound_volumes<C: SetterCalls + ?Sized>(o: &Fields, c: &mut C) {
    if c.sound_engine() {
        c.music_volume(volume(o.music));
        c.voice_volume(volume(o.voice));
        c.effects_volume(volume(o.effects));
    }
}

pub fn volume(byte: u8) -> f32 {
    (f64::from(byte) / 100.0) as f32
}

/// CClientOptions::GetGammaSetting: min(Brightness + 15, 100) as the fraction c / 100.0 of the way from the
/// high bound down to the low, every step in double on the x87 (fld high; fsub low; fild c; fdiv 100.0
/// fmulp; fsubr high) and the answer stored as a float.
pub fn gamma_setting(brightness: u8, low: f32, high: f32) -> f32 {
    let c = f64::from((u32::from(brightness) + 15).min(100));
    (f64::from(high) - (f64::from(high) - f64::from(low)) * (c / 100.0)) as f32
}

/// CClientOptions::GetMouseSenSetting: the sensitivity byte / 100.0 * 45.0 + 10.0, in double on the x87
/// stored as a float.
pub fn mouse_sen_setting(sensitivity: u8) -> f32 {
    (f64::from(sensitivity) / 100.0 * 45.0 + 10.0) as f32
}

pub fn clear_screenshot(screenshot: &mut u8) {
    *screenshot = 0;
}

/// What LoadOptions calls: the ini, SetDefaultOptions and the setters.
pub trait LoadCalls {
    /// The ini's `key` under `section`; None when it isn't there.
    fn read(&mut self, section: &str, key: &str) -> Option<Vec<u8>>;
    /// CClientOptions::SetDefaultOptions.
    fn set_defaults(&mut self);
    fn set_auto_level_up(&mut self, v: u32);
    fn small_fonts(&mut self, v: u32);
    fn shadows(&mut self, v: u32);
    /// (AllowSoftShadows = 1).
    fn allow_soft_shadows(&mut self);
    fn soft_shadows(&mut self, v: u32);
    fn grass(&mut self, v: u32);
    fn texture_quality(&mut self, v: u32);
    fn anti_aliasing(&mut self, v: u32);
    fn frame_buffer(&mut self, v: u32);
    fn anisotropy(&mut self, v: u32);
    fn vsync(&mut self, v: u32);
    fn sound_volumes(&mut self);
    fn camera_number(&mut self, which: usize, v: f32);
}

pub const GAME: &str = "Game Options";
pub const AUTOPAUSE: &str = "Autopause Options";
pub const GRAPHICS: &str = "Graphics Options";
pub const SOUND: &str = "Sound Options";
pub const MOVIES_SHOWN: &str = "Movies Shown";

/// C's atof for the text of an ini value (the longest numeric prefix, as the CRT's reads it; no
/// exponent forms are read by the options' keys but they are handled).
pub fn atof(text: &[u8]) -> f64 {
    let s = String::from_utf8_lossy(text);
    let t = s.trim_start();
    let b = t.as_bytes();
    let mut end = 0;
    let mut i = 0;
    if i < b.len() && (b[i] == b'-' || b[i] == b'+') {
        i += 1;
    }
    let mut digits = 0;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
        digits += 1;
    }
    if i < b.len() && b[i] == b'.' {
        i += 1;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
            digits += 1;
        }
    }
    if digits > 0 {
        end = i;
        if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
            let mut j = i + 1;
            if j < b.len() && (b[j] == b'-' || b[j] == b'+') {
                j += 1;
            }
            let start = j;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            if j > start {
                end = j;
            }
        }
    }
    t[..end].parse().unwrap_or(0.0)
}

/// CClientOptions::LoadOptions: SetDefaultOptions, then every key
/// in the game's order; a key the ini lacks leaves the default. The reads of [Movies Shown] ignore
/// whether the key was there (as the engine does: the out string keeps its last value, null before the
/// first read), so a missing key takes the last value read.
pub fn load_options<C: LoadCalls + ?Sized>(o: &mut Fields, x: &mut Extra, c: &mut C, first_time: bool) {
    c.set_defaults();
    // the game's out string (local_18): replaced by each successful read, read as an int or a float
    // (0 when no read has succeeded).
    let mut last: Option<Vec<u8>> = None;
    let read = |c: &mut C, section: &str, key: &str, last: &mut Option<Vec<u8>>| -> Option<u32> {
        let v = c.read(section, key)?;
        let n = as_int(&v) as u32;
        *last = Some(v);
        Some(n)
    };
    macro_rules! key {
        ($section:expr, $key:expr, |$v:ident| $body:expr) => {
            if let Some($v) = read(c, $section, $key, &mut last) {
                $body
            }
        };
    }
    macro_rules! bit {
        ($section:expr, $key:expr, $word:ident, $bit:expr) => {
            key!($section, $key, |v| o.$word = (o.$word & !(1 << $bit)) | ((v & 1) << $bit));
        };
    }
    key!(GAME, "Difficulty Level", |v| o.difficulty = v as u8);
    key!(GAME, "Auto Level Up NPCs", |v| c.set_auto_level_up(v));
    bit!(GAME, "Mouse Look", game, 1);
    key!(GAME, "AutoSave", |v| {
        o.game = (o.game & !4) | ((v & 1) << 2);
        // the engine then stores the bit it just stored.
        o.game = (o.game & !4) | ((o.game >> 2 & 1) << 2);
    });
    bit!(GAME, "Reverse Minigame YAxis", game, 3);
    bit!(GAME, "Reverse Ingame YAxis", game, 4);
    bit!(GAME, "Combat Movement", game, 5);
    key!(GAME, "Mouse Sensitivity", |v| o.mouse_sensitivity = v as u8);
    key!(GAME, "Enable Mouse Teleporting To Buttons", |v| o.mouse_teleport = v);
    bit!(GAME, "Hide Unequippable", feedback, 0);
    bit!(GAME, "Tutorial Popups", feedback, 1);
    bit!(GAME, "Subtitles", feedback, 2);
    bit!(GAME, "Mini Map", feedback, 3);
    bit!(GAME, "Floating Numbers", feedback, 4);
    bit!(GAME, "Status Summary", feedback, 5);
    key!(GAME, "Use Small Fonts", |v| c.small_fonts(v));
    bit!(GAME, "Hide InGame GUI", feedback, 9);
    key!(GAME, "CurSithLord", |v| o.cur_sith_lord = v as u8);
    key!(GAME, "GameCompleted", |v| o.game_completed = v as u8);
    key!(GAME, "PCGender", |v| o.pc_gender = v as u8);
    key!(GAME, "AppearanceType", |v| o.appearance_type = v as u16);
    key!(GAME, "BodyVariation", |v| o.body_variation = v as u8);
    key!(GAME, "TextureVariation", |v| o.texture_variation = v as u8);
    bit!(AUTOPAUSE, "End Of Combat Round", feedback, 11);
    bit!(AUTOPAUSE, "Enemy Sighted", feedback, 12);
    bit!(AUTOPAUSE, "Mine Sighted", feedback, 13);
    bit!(AUTOPAUSE, "Party Killed", feedback, 14);
    bit!(AUTOPAUSE, "Action Menu", feedback, 15);
    bit!(AUTOPAUSE, "New Target Selected", feedback, 16);
    key!(GRAPHICS, "Brightness", |v| o.brightness = v as u8);
    key!(GRAPHICS, "Shadows", |v| c.shadows(v));
    key!(GRAPHICS, "AllowSoftShadows", |v| {
        if v == 1 {
            c.allow_soft_shadows();
        }
    });
    key!(GRAPHICS, "Soft Shadows", |v| c.soft_shadows(v));
    key!(GRAPHICS, "Grass", |v| c.grass(v));
    key!(GRAPHICS, "ForceSpeed", |v| x.force_speed = u8::from(v != 0));
    // Texture Quality and Anti Aliasing are bytes (`undefined1 uVar1`) in the engine: the call gets the byte.
    key!(GRAPHICS, "Texture Quality", |v| c.texture_quality(u32::from(v as u8)));
    if first_time {
        key!(GRAPHICS, "Anti Aliasing", |v| c.anti_aliasing(u32::from(v as u8)));
    }
    key!(GRAPHICS, "Anti Aliasing", |v| c.anti_aliasing(u32::from(v as u8)));
    key!(GRAPHICS, "Frame Buffer", |v| c.frame_buffer(v));
    if first_time {
        key!(GRAPHICS, "Anisotropy", |v| c.anisotropy(v));
    }
    key!(GRAPHICS, "Anisotropy", |v| c.anisotropy(v));
    key!(GRAPHICS, "V-Sync", |v| c.vsync(v));
    key!(SOUND, "Music Volume", |v| o.music = v as u8);
    key!(SOUND, "Voiceover Volume", |v| o.voice = v as u8);
    key!(SOUND, "Sound Effects Volume", |v| o.effects = v as u8);
    key!(SOUND, "Movie Volume", |v| o.movie = v as u8);
    c.sound_volumes();
    for i in 0..11usize {
        // The result of the read is not tested: the byte is the out string's number.
        let _ = read(c, MOVIES_SHOWN, &format!("Movie{i:2}"), &mut last);
        o.movies_shown[i] = last.as_deref().map_or(0, |t| as_int(t) as u8);
    }
    x.cheats = 0;
    key!(GAME, "EnableCheats", |v| x.cheats = v);
    for (i, name) in ["Keyboard Camera DPS", "Keyboard Camera Acceleration", "Keyboard Camera Deceleration"].into_iter().enumerate() {
        if read(c, GAME, name, &mut last).is_some() {
            let f = last.as_deref().map_or(0.0, |t| atof(t) as f32);
            c.camera_number(i, f);
        }
    }
    bit!(GAME, "Enable Tooltips", feedback, 10);
    key!(GAME, "Reverse Mouse Buttons", |v| o.reverse_buttons = v);
    key!(GAME, "EnableScreenShot", |v| o.screenshot = v as u8);
}

/// CServerInfo::SetDifficultyLevel: the level clamped to 0..= 4 and stored at the info's
/// (tsl-app's `server_info_from_ini` calls it with 2; the difficulty option reads the field back).
pub fn set_difficulty_level(stored: &mut i32, level: i32) {
    // `if (4 < n) n = 4; if (n < 0) n = 0;`
    *stored = level.clamp(0, 4);
}

/// The ini keys LoadOptions reads, in its order (section, key), the second Anti Aliasing and Anisotropy
/// reads of `first_time` included.
pub const READS: &[(&str, &str)] = &[
    (GAME, "Difficulty Level"),
    (GAME, "Auto Level Up NPCs"),
    (GAME, "Mouse Look"),
    (GAME, "AutoSave"),
    (GAME, "Reverse Minigame YAxis"),
    (GAME, "Reverse Ingame YAxis"),
    (GAME, "Combat Movement"),
    (GAME, "Mouse Sensitivity"),
    (GAME, "Enable Mouse Teleporting To Buttons"),
    (GAME, "Hide Unequippable"),
    (GAME, "Tutorial Popups"),
    (GAME, "Subtitles"),
    (GAME, "Mini Map"),
    (GAME, "Floating Numbers"),
    (GAME, "Status Summary"),
    (GAME, "Use Small Fonts"),
    (GAME, "Hide InGame GUI"),
    (GAME, "CurSithLord"),
    (GAME, "GameCompleted"),
    (GAME, "PCGender"),
    (GAME, "AppearanceType"),
    (GAME, "BodyVariation"),
    (GAME, "TextureVariation"),
    (AUTOPAUSE, "End Of Combat Round"),
    (AUTOPAUSE, "Enemy Sighted"),
    (AUTOPAUSE, "Mine Sighted"),
    (AUTOPAUSE, "Party Killed"),
    (AUTOPAUSE, "Action Menu"),
    (AUTOPAUSE, "New Target Selected"),
    (GRAPHICS, "Brightness"),
    (GRAPHICS, "Shadows"),
    (GRAPHICS, "AllowSoftShadows"),
    (GRAPHICS, "Soft Shadows"),
    (GRAPHICS, "Grass"),
    (GRAPHICS, "ForceSpeed"),
    (GRAPHICS, "Texture Quality"),
    (GRAPHICS, "Anti Aliasing"),
    (GRAPHICS, "Frame Buffer"),
    (GRAPHICS, "Anisotropy"),
    (GRAPHICS, "V-Sync"),
    (SOUND, "Music Volume"),
    (SOUND, "Voiceover Volume"),
    (SOUND, "Sound Effects Volume"),
    (SOUND, "Movie Volume"),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Every call, as text.
    #[derive(Default)]
    struct Log {
        calls: Vec<String>,
        ini: Vec<(String, String, String)>,
        party: Vec<u32>,
        effects: Vec<(u32, u32)>,
        manager: bool,
        client: bool,
        sound: bool,
        available: bool,
        reads: Vec<(String, String)>,
    }

    impl SetterCalls for Log {
        fn shadows_on(&mut self) {
            self.calls.push("478ca0".into());
        }
        fn shadows_off(&mut self) {
            self.calls.push("478cb0".into());
        }
        fn soft_shadows_on(&mut self) {
            self.calls.push("478cf0".into());
        }
        fn soft_shadows_off(&mut self) {
            self.calls.push("478d10".into());
        }
        fn grass_on(&mut self) {
            self.calls.push("478cd0".into());
        }
        fn grass_off(&mut self) {
            self.calls.push("478ce0".into());
        }
        fn set_anti_aliasing_mode(&mut self, mode: u32) {
            self.calls.push(format!("aa {mode}"));
        }
        fn set_texture_pack(&mut self, quality: u32) {
            self.calls.push(format!("pack {quality}"));
        }
        fn set_anisotropy(&mut self, level: u32) {
            self.calls.push(format!("aniso {level}"));
        }
        fn set_vsync(&mut self, on: u32) {
            self.calls.push(format!("vsync {on}"));
        }
        fn frame_buffer_on(&mut self) {
            self.calls.push("478d20".into());
        }
        fn frame_buffer_off(&mut self) {
            self.calls.push("478d30".into());
        }
        fn get_party(&mut self) -> u32 {
            self.calls.push("party".into());
            u32::from(!self.party.is_empty()) * 0x1000
        }
        fn party_count(&mut self, _: u32) -> u32 {
            self.party.len() as u32
        }
        fn get_character(&mut self, _: u32, i: u32) -> u32 {
            self.party[i as usize]
        }
        fn has_effect(&mut self, c: u32, id: u32) -> bool {
            self.effects.contains(&(c, id))
        }
        fn frame_buffer_modifications_available(&mut self) -> bool {
            self.available
        }
        fn remove_effect(&mut self, c: u32, id: u32) {
            self.calls.push(format!("remove {c} {id}"));
        }
        fn add_effect(&mut self, c: u32, id: u32) {
            self.calls.push(format!("add {c} {id}"));
        }
        fn gui_manager(&self) -> bool {
            self.manager
        }
        fn update_all_fonts(&mut self) {
            self.calls.push("fonts".into());
        }
        fn set_gui_manager_scale(&mut self, value: f32) {
            self.calls.push(format!("scale {value}"));
        }
        fn client_app(&self) -> bool {
            self.client
        }
        fn set_mouse_mode(&mut self, software: u32) {
            self.calls.push(format!("mode {software}"));
        }
        fn sound_engine(&self) -> bool {
            self.sound
        }
        fn music_volume(&mut self, v: f32) {
            self.calls.push(format!("music {v}"));
        }
        fn voice_volume(&mut self, v: f32) {
            self.calls.push(format!("voice {v}"));
        }
        fn effects_volume(&mut self, v: f32) {
            self.calls.push(format!("effects {v}"));
        }
    }

    impl LoadCalls for Log {
        fn read(&mut self, section: &str, key: &str) -> Option<Vec<u8>> {
            self.reads.push((section.into(), key.into()));
            self.ini.iter().find(|e| e.0 == section && e.1 == key).map(|e| e.2.clone().into_bytes())
        }
        fn set_defaults(&mut self) {
            self.calls.push("defaults".into());
        }
        fn set_auto_level_up(&mut self, v: u32) {
            self.calls.push(format!("7b5ef0 {v}"));
        }
        fn small_fonts(&mut self, v: u32) {
            self.calls.push(format!("7bc5a0 {v}"));
        }
        fn shadows(&mut self, v: u32) {
            self.calls.push(format!("7bc230 {v}"));
        }
        fn allow_soft_shadows(&mut self) {
            self.calls.push("479200".into());
        }
        fn soft_shadows(&mut self, v: u32) {
            self.calls.push(format!("7bc260 {v}"));
        }
        fn grass(&mut self, v: u32) {
            self.calls.push(format!("7bc290 {v}"));
        }
        fn texture_quality(&mut self, v: u32) {
            self.calls.push(format!("7bc2f0 {v}"));
        }
        fn anti_aliasing(&mut self, v: u32) {
            self.calls.push(format!("7bc2c0 {v}"));
        }
        fn frame_buffer(&mut self, v: u32) {
            self.calls.push(format!("7bc330 {v}"));
        }
        fn anisotropy(&mut self, v: u32) {
            self.calls.push(format!("7bc4f0 {v}"));
        }
        fn vsync(&mut self, v: u32) {
            self.calls.push(format!("7bc520 {v}"));
        }
        fn sound_volumes(&mut self) {
            self.calls.push("7bb6d0".into());
        }
        fn camera_number(&mut self, which: usize, v: f32) {
            self.calls.push(format!("camera {which} {v}"));
        }
    }

    fn ini(entries: &[(&str, &str, &str)]) -> Log {
        Log { ini: entries.iter().map(|e| (e.0.to_string(), e.1.to_string(), e.2.to_string())).collect(), ..Log::default() }
    }

    /// / / : the stored value, then the off or on call of the renderer.
    #[test]
    fn the_shadow_and_grass_setters_store_then_call_off_or_on() {
        let mut o = Fields::default();
        let mut l = Log::default();
        set_shadows(&mut o, &mut l, 0);
        set_shadows(&mut o, &mut l, 7);
        set_soft_shadows(&mut o, &mut l, 0);
        set_soft_shadows(&mut o, &mut l, 2);
        set_grass(&mut o, &mut l, 0);
        set_grass(&mut o, &mut l, 1);
        assert_eq!(l.calls, ["478cb0", "478ca0", "478d10", "478cf0", "478ce0", "478cd0"]);
        assert_eq!((o.shadows, o.soft_shadows, o.grass), (7, 2, 1));
    }

    #[test]
    fn the_advanced_setters_store_and_pass_on() {
        let mut o = Fields::default();
        let mut l = Log::default();
        set_anti_aliasing(&mut o, &mut l, 0x104);
        set_texture_quality(&mut o, &mut l, 0x1ff);
        set_anisotropy(&mut o, &mut l, 16);
        set_vsync(&mut o, &mut l, 5);
        set_vsync(&mut o, &mut l, 0);
        assert_eq!(l.calls, ["aa 4", "pack 255", "aniso 16", "vsync 1", "vsync 0"]);
        assert_eq!((o.anti_aliasing, o.texture_quality, o.anisotropy, o.vsync), (4, 255, 16, 0));
    }

    /// : the party's members that have one effect and can be modified take the other.
    #[test]
    fn the_frame_buffer_setter_swaps_the_partys_effect() {
        let mut o = Fields::default();
        let mut l = Log { party: vec![0x100, 0, 0x300], effects: vec![(0x100, 8000), (0x300, 8000)], available: true, ..Log::default() };
        set_frame_buffer(&mut o, &mut l, 0);
        // Off: the 8000 effect becomes 0x1f42 on the members that have 8000 (the empty slot is skipped).
        assert_eq!(l.calls, ["party", "478d30", "remove 256 8000", "add 256 8002", "remove 768 8000", "add 768 8002"]);
        let mut l = Log { party: vec![0x100], effects: vec![(0x100, 8002)], available: true, ..Log::default() };
        set_frame_buffer(&mut o, &mut l, 1);
        assert_eq!(l.calls, ["party", "478d20", "remove 256 8002", "add 256 8000"]);
        // Without the renderer's support, or without the party, only the flag.
        let mut l = Log { party: vec![0x100], effects: vec![(0x100, 8002)], available: false, ..Log::default() };
        set_frame_buffer(&mut o, &mut l, 1);
        assert_eq!(l.calls, ["party", "478d20"]);
        let mut l = Log::default();
        set_frame_buffer(&mut o, &mut l, 0);
        assert_eq!(l.calls, ["party", "478d30"]);
        assert_eq!(o.frame_buffer, 0);
    }

    /// : bit 8 from the argument's bit 0, the size from the argument being 0.
    #[test]
    fn the_small_fonts_setter() {
        let mut o = Fields { feedback: 0xffff_feff, ..Fields::default() };
        let mut l = Log { manager: true, ..Log::default() };
        set_small_fonts(&mut o, &mut l, 1);
        assert_eq!((o.feedback, o.font_size, l.calls.clone()), (0xffff_ffff, 1, vec!["fonts".to_string()]));
        // 2 is not zero: the size is 1 although bit 0 is clear.
        set_small_fonts(&mut o, &mut l, 2);
        assert_eq!((o.feedback, o.font_size), (0xffff_feff, 1));
        let mut l = Log::default();
        set_small_fonts(&mut o, &mut l, 0);
        assert_eq!((o.font_size, l.calls.len()), (2, 0));
    }

    #[test]
    fn the_scale_and_the_hardware_cursor() {
        let mut x = Extra::default();
        let mut l = Log::default();
        set_gui_scale(&mut x, &mut l, 1.0);
        assert_eq!((x.f0c, l.calls.len()), (1.0, 0));
        l.manager = true;
        set_gui_scale(&mut x, &mut l, 2.5);
        assert_eq!(l.calls, ["scale 2.5"]);
        let mut o = Fields { flags: 0xff, ..Fields::default() };
        let mut l = Log::default();
        set_hardware_cursor(&mut o, &mut l, 1);
        assert_eq!((o.flags, l.calls.len()), (0xff, 0), "no client app: nothing");
        l.client = true;
        set_hardware_cursor(&mut o, &mut l, 1);
        set_hardware_cursor(&mut o, &mut l, 0);
        // Hardware cursor on: mouse mode 0; off: 1.
        assert_eq!(l.calls, ["mode 0", "mode 1"]);
        assert_eq!(o.flags, 0xfd);
        set_hardware_cursor(&mut o, &mut l, 3);
        assert_eq!((o.flags, l.calls.last().map(String::as_str)), (0xff, Some("mode 0")));
    }

    /// and its getter: the override (statically -1.0) is only written while it differs from -1.0.
    #[test]
    fn the_camera_numbers_and_their_overrides() {
        let mut o = Fields::default();
        let mut x = Extra::default();
        for (i, v) in [200.0f32, 500.0, 2000.0].into_iter().enumerate() {
            set_camera_number(&mut o, &mut x, i, v);
            assert_eq!(camera_number(&o, &x, i), v);
        }
        assert_eq!(x.overrides, [-1.0; 3]);
        x.overrides[1] = 7.0;
        set_camera_number(&mut o, &mut x, 1, 9.0);
        assert_eq!((o.camera[1], x.overrides[1], camera_number(&o, &x, 1)), (9.0, 9.0, 9.0));
    }

    /// : the three volumes over 100.0, only with a sound engine.
    #[test]
    fn the_volumes_go_to_the_sound_engine() {
        let o = Fields { music: 85, voice: 0, effects: 100, ..Fields::default() };
        let mut l = Log::default();
        sound_volumes(&o, &mut l);
        assert!(l.calls.is_empty());
        l.sound = true;
        sound_volumes(&o, &mut l);
        assert_eq!(l.calls, ["music 0.85", "voice 0", "effects 1"]);
        assert_eq!(volume(55).to_bits(), 0.55f32.to_bits());
    }

    #[test]
    fn load_options_reads_the_keys_in_order() {
        let mut l = Log::default();
        load_options(&mut Fields::default(), &mut Extra::default(), &mut l, false);
        let mut want: Vec<(String, String)> = READS.iter().map(|r| (r.0.to_string(), r.1.to_string())).collect();
        // The movies, EnableCheats, the camera keys and the last three keys follow the sound ones.
        for i in 0..11 {
            want.push((MOVIES_SHOWN.into(), format!("Movie{i:2}")));
        }
        for k in ["EnableCheats", "Keyboard Camera DPS", "Keyboard Camera Acceleration", "Keyboard Camera Deceleration", "Enable Tooltips", "Reverse Mouse Buttons", "EnableScreenShot"] {
            want.push((GAME.into(), k.into()));
        }
        assert_eq!(l.reads, want);
        assert_eq!(l.reads.len(), 44 + 11 + 7);
        let mut l = Log::default();
        load_options(&mut Fields::default(), &mut Extra::default(), &mut l, true);
        assert_eq!(l.reads.len(), 64);
        assert_eq!(l.reads[36], (GRAPHICS.to_string(), "Anti Aliasing".to_string()));
        assert_eq!(l.reads[37], l.reads[36]);
        assert_eq!(l.reads[39].1, "Anisotropy");
        assert_eq!(l.reads[40].1, "Anisotropy");
    }

    /// The values: bits from bit 0 of the number, the setters called with the whole number, a missing
    /// key calling nothing, the movie bytes taking the last value read when their key is missing.
    #[test]
    fn load_options_applies_the_keys() {
        let mut l = ini(&[
            (GAME, "Difficulty Level", "3"),
            (GAME, "Auto Level Up NPCs", "1"),
            (GAME, "Mouse Look", "3"),
            (GAME, "AutoSave", "0"),
            (GAME, "Use Small Fonts", "1"),
            (GAME, "Subtitles", "0"),
            (GAME, "AppearanceType", "70000"),
            (AUTOPAUSE, "Mine Sighted", "1"),
            (GRAPHICS, "Shadows", "0"),
            (GRAPHICS, "AllowSoftShadows", "1"),
            (GRAPHICS, "Grass", "1"),
            (GRAPHICS, "ForceSpeed", "5"),
            (GRAPHICS, "Anti Aliasing", "4"),
            (GRAPHICS, "V-Sync", "0"),
            (SOUND, "Music Volume", "300"),
            (MOVIES_SHOWN, "Movie 1", "9"),
            (GAME, "EnableCheats", "1"),
            (GAME, "Keyboard Camera DPS", "123.5abc"),
            (GAME, "Enable Tooltips", "0"),
        ]);
        let mut o = Fields { feedback: 0xffff_ffff, game: 0xff, ..Fields::default() };
        let mut x = Extra::default();
        load_options(&mut o, &mut x, &mut l, true);
        assert_eq!(o.difficulty, 3);
        // Mouse Look takes bit 0 of 3; AutoSave 0 clears bit 2; bit 0 (Auto Level Up) is the setter's.
        assert_eq!(o.game, 0xff & !4);
        assert_eq!(o.feedback, !(1u32 << 2) & !(1 << 10));
        assert_eq!(o.appearance_type, 70000u32 as u16);
        assert_eq!(o.music, 300u32 as u8);
        assert_eq!((x.cheats, x.force_speed), (1, 1));
        // Movie 0 is missing and nothing was read as an out string before... the earlier reads were: the
        // last value read before the movies is "300" (Music Volume), so every missing movie takes it.
        assert_eq!(o.movies_shown[0], 300u32 as u8);
        assert_eq!(o.movies_shown[1], 9);
        assert_eq!(o.movies_shown[2], 9);
        assert_eq!(
            l.calls,
            ["defaults", "7b5ef0 1", "7bc5a0 1", "7bc230 0", "479200", "7bc290 1", "7bc2c0 4", "7bc2c0 4", "7bc520 0", "7bb6d0", "camera 0 123.5"]
        );
    }

    /// With no ini at all the out string was never set: the movie bytes are 0.
    #[test]
    fn load_options_over_an_empty_ini_reads_zero_movies() {
        let mut l = Log::default();
        let mut o = Fields { movies_shown: [7; 11], ..Fields::default() };
        load_options(&mut o, &mut Extra::default(), &mut l, false);
        assert_eq!(o.movies_shown, [0; 11]);
        assert_eq!(l.calls, ["defaults", "7bb6d0"]);
    }

    /// : `if (4 < n) n = 4; if (n < 0) n = 0; = n`.
    #[test]
    fn the_difficulty_level_is_clamped_to_zero_through_four() {
        let mut stored = 99;
        for (level, want) in [(2, 2), (4, 4), (5, 4), (i32::MAX, 4), (0, 0), (-1, 0), (i32::MIN, 0)] {
            set_difficulty_level(&mut stored, level);
            assert_eq!(stored, want, "{level}");
        }
    }

    #[test]
    fn atof_reads_the_numeric_prefix() {
        assert_eq!(atof(b"  -12.5e1xyz"), -125.0);
        assert_eq!(atof(b".5"), 0.5);
        assert_eq!(atof(b"x"), 0.0);
        assert_eq!(atof(b"3e"), 3.0);
    }

    #[test]
    fn the_gamma_and_mouse_settings_are_expected_doubles() {
        let low = f32::from_bits(0x3e6b_851f);
        assert_eq!(gamma_setting(6, low, 2.0).to_bits(), 0x3fd0_6c22);
        assert_eq!(gamma_setting(57, low, 2.0).to_bits(), 0x3f39_c0ec);
        assert_eq!(gamma_setting(99, low, 2.0).to_bits(), low.to_bits(), "capped at 100: the low bound");
        assert_eq!(gamma_setting(255, low, 2.0).to_bits(), low.to_bits());
        assert_eq!(mouse_sen_setting(13).to_bits(), 0x417d_999a);
        assert_eq!(mouse_sen_setting(44).to_bits(), 0x41ee_6666);
        assert_eq!(mouse_sen_setting(0), 10.0);
        assert_eq!(mouse_sen_setting(255), 124.75);
        let mut screenshot = 0x5a;
        clear_screenshot(&mut screenshot);
        assert_eq!(screenshot, 0);
    }
}
