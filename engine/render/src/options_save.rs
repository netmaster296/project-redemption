/// CClientOptions' fields (the object's offsets).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Fields {
    /// +0: bit 0, 2, 3, 4, 6, and bit 1 the hardware cursor.
    pub flags: u32,
    /// +4: the difficulty.
    pub difficulty: u8,
    /// +8: the gameplay bits (0 Auto Level Up NPCs, 1 Mouse Look, 2 AutoSave, 3 Reverse Minigame
    /// YAxis, 4 Reverse Ingame YAxis, 5 Combat Movement).
    pub game: u32,
    /// : Enable Mouse Teleporting To Buttons.
    pub mouse_teleport: u32,
    /// : CurSithLord, GameCompleted, PCGender, AppearanceType, BodyVariation
    /// TextureVariation (the last character's, for the main menu's 3D view).
    pub cur_sith_lord: u8,
    pub game_completed: u8,
    pub pc_gender: u8,
    pub appearance_type: u16,
    pub body_variation: u8,
    pub texture_variation: u8,
    /// : the feedback and autopause bits.
    pub feedback: u32,
    /// : Brightness.
    pub brightness: u8,
    pub shadows: u32,
    pub soft_shadows: u32,
    pub grass: u32,
    pub frame_buffer: u32,
    pub anisotropy: u32,
    pub texture_quality: u8,
    pub vsync: u32,
    pub anti_aliasing: u8,
    pub music: u8,
    pub voice: u8,
    pub effects: u8,
    pub movie: u8,
    pub mouse_sensitivity: u8,
    pub reverse_buttons: u32,
    pub screenshot: u8,
    pub movies_shown: [u8; 11],
    pub bytes_73: [u8; 9],
    pub f80: f32,
    pub f84: f32,
    pub font_size: u8,
    pub f8c: f32,
    pub camera: [f32; 3],
}

/// What SaveOptions reads besides the object.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Context {
    /// : Use Steam Cloud.
    pub use_steam_cloud: u8,
    /// : ForceSpeed.
    pub force_speed: u8,
    /// The server (the app manager's +8), when there is one.
    pub server: Option<Server>,
}

/// What the server side gives SaveOptions.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Server {
    /// GBL_MAIN_SITH_LORD (CSWGlobalVariableTable's GetValueNumber : 0 when it isn't a
    /// number variable).
    pub sith_lord: i8,
    /// The party's player character, when there is one.
    pub player: Option<Player>,
}

/// The player character's client creature as SaveOptions reads it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Player {
    /// Its server creature's (with a server creature).
    pub server_1200: Option<u32>,
    pub gender: u8,
    pub body_variation: u8,
    pub texture_variation: u8,
    pub appearance_type: u16,
}

pub const GAME: &str = "Game Options";
pub const GRAPHICS: &str = "Graphics Options";
pub const SOUND: &str = "Sound Options";
pub const AUTOPAUSE: &str = "Autopause Options";
pub const MOVIES: &str = "Movies Shown";

/// The CRT's "%f" of a float widened to a double: six decimals.
pub fn format_f(v: f32) -> String {
    format!("{:.6}", f64::from(v))
}

pub fn save_options(o: &Fields, c: &Context) -> Vec<(&'static str, String, String)> {
    // "%d": a dword field prints signed.
    let d = |v: u32| (v as i32).to_string();
    let g = |bit: u32| d(o.game >> bit & 1);
    let f = |bit: u32| d(o.feedback >> bit & 1);
    let mut out: Vec<(&'static str, String, String)> = Vec::new();
    let mut put = |section: &'static str, key: &str, value: String| out.push((section, key.to_string(), value));
    put(GAME, "Use Steam Cloud", d(c.use_steam_cloud.into()));
    put(GAME, "Combat Movement", g(5));
    put(GAME, "Reverse Minigame YAxis", g(3));
    put(GAME, "Reverse Ingame YAxis", g(4));
    put(GAME, "Reverse Mouse Buttons", d(o.reverse_buttons));
    put(GAME, "EnableScreenShot", d(o.screenshot.into()));
    put(GAME, "AutoSave", g(2));
    put(GAME, "Mouse Look", g(1));
    put(GAME, "Auto Level Up NPCs", g(0));
    put(GAME, "Difficulty Level", d(o.difficulty.into()));
    put(GAME, "Mouse Sensitivity", d(o.mouse_sensitivity.into()));
    put(GAME, "Enable Mouse Teleporting To Buttons", d(o.mouse_teleport));
    put(GAME, "Status Summary", f(5));
    put(GAME, "Floating Numbers", f(4));
    put(GAME, "Mini Map", f(3));
    put(GAME, "Subtitles", f(2));
    put(GAME, "Tutorial Popups", f(1));
    put(GAME, "Hide Unequippable", f(0));
    put(GAME, "Use Small Fonts", f(8));
    put(GAME, "Hide InGame GUI", f(9));
    let lord = match c.server {
        Some(s) => s.sith_lord.to_string(),
        None => d(o.cur_sith_lord.into()),
    };
    put(GAME, "CurSithLord", lord);
    put(GAME, "GameCompleted", d(o.game_completed.into()));
    let player = c.server.and_then(|s| s.player).filter(|p| p.server_1200.is_some_and(|v| v != 0) || o.game_completed > 2);
    let player = if c.server.is_some() { player } else { None };
    match player {
        Some(p) => {
            put(GAME, "PCGender", d(p.gender.into()));
            put(GAME, "AppearanceType", d(p.appearance_type.into()));
            put(GAME, "BodyVariation", d(p.body_variation.into()));
            put(GAME, "TextureVariation", d(p.texture_variation.into()));
        }
        None => {
            put(GAME, "PCGender", d(o.pc_gender.into()));
            put(GAME, "AppearanceType", d(o.appearance_type.into()));
            put(GAME, "BodyVariation", d(o.body_variation.into()));
            put(GAME, "TextureVariation", d(o.texture_variation.into()));
        }
    }
    put(AUTOPAUSE, "New Target Selected", f(16));
    put(AUTOPAUSE, "Action Menu", f(15));
    put(AUTOPAUSE, "Party Killed", f(14));
    put(AUTOPAUSE, "Enemy Sighted", f(12));
    put(AUTOPAUSE, "Mine Sighted", f(13));
    put(AUTOPAUSE, "End Of Combat Round", f(11));
    put(GRAPHICS, "Brightness", d(o.brightness.into()));
    put(GRAPHICS, "Shadows", d(o.shadows));
    put(GRAPHICS, "Soft Shadows", d(o.soft_shadows));
    put(GRAPHICS, "Grass", d(o.grass));
    put(GRAPHICS, "ForceSpeed", d(c.force_speed.into()));
    put(GRAPHICS, "Texture Quality", d(o.texture_quality.into()));
    put(GRAPHICS, "Anti Aliasing", d(o.anti_aliasing.into()));
    put(GRAPHICS, "Frame Buffer", d(o.frame_buffer));
    put(GRAPHICS, "Anisotropy", d(o.anisotropy));
    put(GRAPHICS, "V-Sync", d(o.vsync));
    put(SOUND, "Movie Volume", d(o.movie.into()));
    put(SOUND, "Sound Effects Volume", d(o.effects.into()));
    put(SOUND, "Voiceover Volume", d(o.voice.into()));
    put(SOUND, "Music Volume", d(o.music.into()));
    for (i, b) in o.movies_shown.iter().enumerate() {
        put(MOVIES, &format!("Movie{i:2}"), d((*b).into()));
    }
    put(GAME, "Keyboard Camera DPS", format_f(o.camera[0]));
    put(GAME, "Keyboard Camera Acceleration", format_f(o.camera[1]));
    put(GAME, "Keyboard Camera Deceleration", format_f(o.camera[2]));
    put(GAME, "Enable Tooltips", f(10));
    out
}

/// What the constructor and the setters call out of themselves.
pub trait OptionsCalls {
    fn set_render_option_flag(&mut self, value: f32);
    /// CClientOptions::SetDefaultOptions.
    fn set_defaults(&mut self);
    fn set_global_option_flag(&mut self, value: u32);
    fn party_level_up(&mut self);
    /// The server (the app manager's +8) isn't null.
    fn server(&self) -> bool;
}

/// : the
/// fields in the game's order, the tooltips bit, the teleport, the last
/// character's six fields zeroed, then SetDefaultOptions.
pub fn construct<C: OptionsCalls + ?Sized>(o: &mut Fields, c: &mut C) {
    o.flags &= !1;
    o.bytes_73[2] = 3;
    o.bytes_73[3] = 1;
    o.bytes_73[8] = 0x10;
    o.bytes_73[0] = 0;
    o.flags |= 4;
    o.flags |= 0x10;
    o.bytes_73[7] = 2;
    o.flags &= !8;
    o.flags |= 0x40;
    o.bytes_73[1] = 2;
    o.f80 = 3.0;
    o.f84 = 1.0;
    o.bytes_73[4] = 3;
    o.bytes_73[5] = 2;
    o.bytes_73[6] = 1;
    o.font_size = 2;
    o.f8c = 5.0;
    c.set_render_option_flag(1.0);
    o.feedback |= 0x400;
    o.mouse_teleport = 1;
    o.cur_sith_lord = 0;
    o.game_completed = 0;
    o.pc_gender = 0;
    o.appearance_type = 0;
    o.body_variation = 0;
    o.texture_variation = 0;
    c.set_defaults();
}

pub fn set_flag_3<C: OptionsCalls + ?Sized>(o: &mut Fields, c: &mut C, on: u32) {
    if on != (o.flags >> 3 & 1) {
        c.set_global_option_flag(if on == 0 { 1 } else { 2 });
        o.flags = (o.flags & !8) | ((on & 1) << 3);
    }
}

pub fn set_auto_level_up<C: OptionsCalls + ?Sized>(o: &mut Fields, c: &mut C, on: u32) {
    o.game = (o.game & !1) | (on & 1);
    if o.game & 1 != 0 && c.server() {
        c.party_level_up();
    }
}

pub fn cb_levelup<C: OptionsCalls + ?Sized>(o: &mut Fields, c: &mut C, event_arg: u32) {
    if event_arg != 0 {
        let on = u32::from(o.game & 1 == 0);
        set_auto_level_up(o, c, on);
    }
}

/// InitializeClientOptions's ini reads and writes and its call.
pub trait InitCalls {
    /// [section] key: the value, None when missing.
    fn read(&mut self, section: &str, key: &str) -> Option<Vec<u8>>;
    /// WriteIniEntry.
    fn write(&mut self, section: &str, key: &str, value: &[u8]);
    /// CClientOptions::SetEnableHardwareMouseCursor.
    fn set_hardware_cursor(&mut self, on: u32);
}

/// CClientExoAppInternal::InitializeClientOptions: [Game Options] TooltipDelay Sec
/// missing is written back as the read's untouched (empty) string, one below 1 as "1"
/// [Graphics Options] EnableHardwareMouse missing sets the hardware cursor and writes "1", else
/// its value (not 0) sets it.
pub fn initialize_client_options<C: InitCalls + ?Sized>(c: &mut C) {
    match c.read("Game Options", "TooltipDelay Sec") {
        None => c.write("Game Options", "TooltipDelay Sec", b""),
        Some(v) => {
            if crate::event_table::as_int(&v) < 1 {
                c.write("Game Options", "TooltipDelay Sec", b"1");
            }
        }
    }
    match c.read("Graphics Options", "EnableHardwareMouse") {
        None => {
            c.set_hardware_cursor(1);
            c.write("Graphics Options", "EnableHardwareMouse", b"1");
        }
        Some(v) => c.set_hardware_cursor(u32::from(crate::event_table::as_int(&v) != 0)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The keys in SaveOptions' order (the pushes before each WriteIniEntry,..
    /// ): 61 writes.
    #[test]
    fn save_options_writes_every_key_in_order() {
        let keys: Vec<String> = save_options(&Fields::default(), &Context::default()).into_iter().map(|e| e.1).collect();
        assert_eq!(keys.len(), 20 + 6 + 6 + 10 + 4 + 11 + 4);
        assert_eq!(&keys[..4], ["Use Steam Cloud", "Combat Movement", "Reverse Minigame YAxis", "Reverse Ingame YAxis"]);
        assert_eq!(&keys[20..26], ["CurSithLord", "GameCompleted", "PCGender", "AppearanceType", "BodyVariation", "TextureVariation"]);
        assert_eq!(&keys[26..28], ["New Target Selected", "Action Menu"]);
        assert_eq!(keys[46], "Movie 0");
        assert_eq!(keys[56], "Movie10");
        assert_eq!(keys.last().map(String::as_str), Some("Enable Tooltips"));
    }

    /// With a server: CurSithLord from GBL_MAIN_SITH_LORD (signed); the player's appearance when
    /// its server creature's is set or GameCompleted is over 2.
    #[test]
    fn the_server_branch() {
        let o = Fields { cur_sith_lord: 2, game_completed: 1, pc_gender: 1, appearance_type: 7, ..Fields::default() };
        let p = Player { server_1200: Some(1), gender: 0, body_variation: 4, texture_variation: 5, appearance_type: 0x222 };
        let get = |c: &Context, key: &str| save_options(&o, c).into_iter().find(|e| e.1 == key).map(|e| e.2);
        let c = Context { server: Some(Server { sith_lord: -1, player: Some(p) }), ..Context::default() };
        assert_eq!(get(&c, "CurSithLord").as_deref(), Some("-1"));
        assert_eq!(get(&c, "AppearanceType").as_deref(), Some("546"));
        let c = Context { server: Some(Server { sith_lord: 1, player: Some(Player { server_1200: Some(0), ..p }) }), ..Context::default() };
        assert_eq!(get(&c, "AppearanceType").as_deref(), Some("7"));
        let c = Context { server: None, ..Context::default() };
        assert_eq!(get(&c, "CurSithLord").as_deref(), Some("2"));
    }

    struct Calls(Vec<String>, bool);

    impl OptionsCalls for Calls {
        fn set_render_option_flag(&mut self, value: f32) {
            self.0.push(format!("7bc560 {value}"));
        }
        fn set_defaults(&mut self) {
            self.0.push("defaults".into());
        }
        fn set_global_option_flag(&mut self, value: u32) {
            self.0.push(format!("a1b4d4 {value}"));
        }
        fn party_level_up(&mut self) {
            self.0.push("level up".into());
        }
        fn server(&self) -> bool {
            self.1
        }
    }

    #[test]
    fn the_constructor_and_the_setters() {
        let mut o = Fields { flags: 0xffff_ffff, cur_sith_lord: 9, ..Fields::default() };
        let mut c = Calls(Vec::new(), true);
        construct(&mut o, &mut c);
        assert_eq!(o.flags, 0xffff_fff6);
        assert_eq!(o.bytes_73, [0, 2, 3, 1, 3, 2, 1, 2, 0x10]);
        assert_eq!((o.f80, o.f84, o.font_size, o.f8c, o.mouse_teleport, o.cur_sith_lord), (3.0, 1.0, 2, 5.0, 1, 0));
        assert_eq!(c.0, vec!["7bc560 1", "defaults"]);
        let mut c = Calls(Vec::new(), true);
        set_flag_3(&mut o, &mut c, 1);
        set_flag_3(&mut o, &mut c, 1);
        set_flag_3(&mut o, &mut c, 3);
        assert_eq!(c.0, vec!["a1b4d4 2", "a1b4d4 2"]);
        set_auto_level_up(&mut o, &mut c, 3);
        assert_eq!(o.game & 1, 1);
        assert_eq!(c.0.last().map(String::as_str), Some("level up"));
    }
}
