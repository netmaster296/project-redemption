//! The fields sit at the object's offsets (`+4` and so on in the comments), the bit numbers are
//! the game's. Where the game's setters also call the renderer or the sound engine (the shadow
//! grass, frame buffer, anisotropy, v-sync and anti-aliasing setters, the volume setters), only
//! the stored value is here: the standalone engine applies it from the field.

use std::path::Path;

use tsl_render::options_save::Fields;
use tsl_render::options_setters::{self as os, Extra, LoadCalls, SetterCalls};

use crate::movie_ini::{atoi, value};
use crate::options_effects::Fx;

const MOVIES_SHOWN: &str = tsl_render::options_save::MOVIES;

pub const GAME: &str = "Game Options";
pub const GRAPHICS: &str = "Graphics Options";
pub const SOUND: &str = "Sound Options";
pub const KEYMAPPING: &str = "Keymapping";
pub const REDEMPTION: &str = "Redemption Options";
pub const RB_WHEEL_HOLD_MS_KEY: &str = "RbWheelHoldMs";
pub const FLOATING_DAMAGE_NUMBERS_KEY: &str = "FloatingDamageNumbers";
pub const MODS: &str = "Mods";
pub const MOD_REDEEMED_COMBAT_KEY: &str = "RedeemedCombat";
pub const MOD_AUTO_UPDATE_KEY: &str = "AutoUpdate";

/// Allowed frame-rate limit presets (`0` = Unlimited).
pub const FPS_LIMIT_PRESETS: [u32; 5] = [30, 60, 120, 144, 0];

/// Normalizes any INI integer into one of [`FPS_LIMIT_PRESETS`] (`<= 0` -> `0` Unlimited;
/// positive values clamp to the nearest finite preset `30 | 60 | 120 | 144`).
pub fn normalize_fps_limit(raw: i32) -> u32 {
    if raw <= 0 {
        return 0;
    }
    let mut best = 60u32;
    let mut best_dist = i32::MAX;
    for &p in &FPS_LIMIT_PRESETS {
        if p == 0 {
            continue;
        }
        let d = (p as i32 - raw).abs();
        if d < best_dist {
            best_dist = d;
            best = p;
        }
    }
    best
}

/// Human-readable label for a frame-rate limit preset.
pub fn fps_limit_label(fps: u32) -> &'static str {
    match fps {
        30 => "30",
        60 => "60",
        120 => "120",
        144 => "144",
        _ => "Unlimited",
    }
}

/// Steps cyclically through [`FPS_LIMIT_PRESETS`] (`30 -> 60 -> 120 -> 144 -> Unlimited -> 30`
/// when `forward == true`, or in reverse when `forward == false`).
pub fn step_fps_limit(cur: u32, forward: bool) -> u32 {
    let idx = FPS_LIMIT_PRESETS.iter().position(|&p| p == cur).unwrap_or(FPS_LIMIT_PRESETS.len() - 1);
    let len = FPS_LIMIT_PRESETS.len();
    let next = if forward { (idx + 1) % len } else { (idx + len - 1) % len };
    FPS_LIMIT_PRESETS[next]
}

/// What the machine can do, which the advanced screens ask the renderer and the sound engine
/// (AurQueryAntiAliasingMode 2/4/6/8, AurCheckFrameBufferModificationsAvailable
/// maximum anisotropy, soft shadows, return value
/// version). the game's answers depend on the video and sound hardware; these are the values a
/// capable machine gives (the standalone engine's renderer has multisampling by wgpu's counts
/// frame buffer effects and soft shadows, and no return value hardware of its own), a host overrides them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Capabilities {
    /// AurQueryAntiAliasingMode(2), (4), (6), (8).
    pub anti_aliasing: [bool; 4],
    /// AurCheckFrameBufferModificationsAvailable.
    pub frame_buffer: bool,
    pub max_anisotropy: u32,
    /// : AurSoftShadowsAvailable or AurATISoftShadowsAvailable.
    pub soft_shadows: bool,
    /// : the return value version the sound engine supports (0: none).
    pub eax: u32,
}

impl Default for Capabilities {
    fn default() -> Capabilities {
        let max_anisotropy = tsl_render::render_options::RenderOptions::default().render_opt_step_10() as u32;
        Capabilities { anti_aliasing: [true, true, false, true], frame_buffer: true, max_anisotropy, soft_shadows: true, eax: 3 }
    }
}

impl Capabilities {
    /// AurQueryAntiAliasingMode(mode) for mode 2, 4, 6 or 8.
    pub fn anti_aliasing_mode(&self, mode: u32) -> bool {
        matches!(mode, 2 | 4 | 6 | 8) && self.anti_aliasing[(mode / 2 - 1) as usize]
    }
}

/// CClientOptions +8: the gameplay bits.
pub mod game {
    pub const AUTO_LEVEL_UP: u32 = 0;
    pub const MOUSE_LOOK: u32 = 1;
    pub const AUTOSAVE: u32 = 2;
    pub const REVERSE_MINIGAME_Y: u32 = 3;
    pub const REVERSE_INGAME_Y: u32 = 4;
    pub const COMBAT_MOVEMENT: u32 = 5;
}

/// CClientOptions : the feedback bits and the autopause bits.
pub mod feedback {
    pub const HIDE_UNEQUIPPABLE: u32 = 0;
    pub const TUTORIAL_POPUPS: u32 = 1;
    pub const SUBTITLES: u32 = 2;
    pub const MINI_MAP: u32 = 3;
    pub const FLOATING_NUMBERS: u32 = 4;
    pub const STATUS_SUMMARY: u32 = 5;
    pub const SMALL_FONTS: u32 = 8;
    pub const HIDE_INGAME_GUI: u32 = 9;
    pub const TOOLTIPS: u32 = 10;
    pub const END_OF_COMBAT_ROUND: u32 = 11;
    pub const ENEMY_SIGHTED: u32 = 12;
    pub const MINE_SIGHTED: u32 = 13;
    pub const PARTY_KILLED: u32 = 14;
    pub const ACTION_MENU: u32 = 15;
    pub const NEW_TARGET_SELECTED: u32 = 16;
}

/// The display state the Resolution screen reads and sets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Display {
    pub width: u32,
    pub height: u32,
    pub refresh: u32,
    pub bits: u32,
    /// The EnumDisplaySettings index of the mode the window is in (u32::MAX: none known).
    pub mode: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ClientOptions {
    /// +4: the difficulty.2da row.
    pub difficulty: u8,
    /// +8: `game::*` bits.
    pub game: u32,
    /// : Enable Mouse Teleporting To Buttons.
    pub mouse_teleport: u32,
    /// : `feedback::*` bits.
    pub feedback: u32,
    /// : Brightness, 0..100 (the gamma slider).
    pub brightness: u8,
    pub gamma_min: f32,
    pub gamma_max: f32,
    pub shadows: u32,
    pub soft_shadows: u32,
    pub grass: u32,
    pub frame_buffer: u32,
    pub anisotropy: u32,
    /// : set to 1 by the defaults, read by nothing here.
    pub field_40: u32,
    /// : Texture Quality.
    pub texture_quality: u8,
    /// : set to 1 by the graphics defaults.
    pub field_45: u8,
    /// : V-Sync.
    pub vsync: u32,
    /// : Anti Aliasing.
    pub anti_aliasing: u8,
    pub music: u8,
    pub voice: u8,
    pub effects: u8,
    pub movie: u8,
    /// : Mouse Sensitivity.
    pub mouse_sensitivity: u8,
    /// : Reverse Mouse Buttons.
    pub reverse_buttons: u32,
    /// : EnableScreenShot.
    pub screenshot: u8,
    pub font_size: u8,
    /// +0: the object's flag word (bit 1 the hardware cursor).
    pub flags: u32,
    pub gui_scale: f32,
    /// : EnableCheats (LoadOptions).
    pub cheats: u32,
    pub camera: [f32; 3],
    /// The global at (the graphics defaults set it, the Graphics screen's "force speed"
    /// check box flips it): ForceSpeed.
    pub force_speed: bool,
    pub eax: u8,
    pub force_software: u32,
    /// The display the Resolution screen changes (the game's globals / a8 / ac /
    /// b0, not CClientOptions fields): width, height, refresh rate, bits per pixel, and the
    /// EnumDisplaySettings mode index the window runs in.
    pub display: Display,
    /// swkotor2.ini's [Keymapping] lines the Key Mapping screen reads and writes (the key as
    /// the file spells it, "Action280A", with the code): the CExoInput events' keys.
    pub keymapping: Vec<(String, u32)>,
    /// What the machine can do (see `Capabilities`).
    pub caps: Capabilities,
    /// The display modes the Resolution screen lists, with the desktop's size, when the host
    /// gives them (None: EnumDisplaySettingsA's, display.rs).
    pub modes: Option<(Vec<crate::display::Mode>, (u32, u32))>,
    /// What holds: the defaults for Shadows, Soft Shadows and
    /// Anti Aliasing depend on it. True here (the renderer the standalone engine has).
    pub capable: bool,
    /// : Use Steam Cloud (CClientExoApp::StartServices reads it, the save screens
    /// toggle it, SaveOptions writes it first).
    pub use_steam_cloud: u8,
    /// : CurSithLord, GameCompleted, PCGender, AppearanceType, BodyVariation
    /// TextureVariation (the last character's, for the main menu).
    pub cur_sith_lord: u8,
    pub game_completed: u8,
    pub pc_gender: u8,
    pub appearance_type: u16,
    pub body_variation: u8,
    pub texture_variation: u8,
    pub movies_shown: [u8; 11],
    /// [Graphics Options]' "Disable Vertex Buffer Objects" and "Disable Write-Only VBO" keys.
    pub vbo: VboKeys,
    /// [Redemption Options] WaitOnLoadScreen: optional pause on loading screens until the player
    /// presses A / Space / Enter / Click (defaults to `false`, matching vanilla KOTOR II where
    /// the loading screen shows while loading and auto-dismisses into fade-in when ready).
    pub wait_on_load_screen: bool,
    /// [Redemption Options] FpsLimit: frame-rate cap (`0` = Unlimited, else `30 | 60 | 120 | 144`).
    /// Defaults to `0` (Unlimited).
    pub fps_limit: u32,
    /// [Redemption Options] RbWheelHoldMs: hold duration in milliseconds (`50..=2000`, default `1000` = `1.00 s`)
    /// before holding `RB` (`RightShoulder`) opens the Radial Force & Items Wheel.
    pub rb_wheel_hold_ms: u32,
    /// [Redemption Options] FloatingDamageNumbers: displays world-projected floating combat damage
    /// numbers and callouts (Classic, Redeemed, and Door/Placeable bash hits). Defaults to `true`
    /// and stays synchronized with vanilla `feedback::FLOATING_NUMBERS`.
    pub floating_damage_numbers: bool,
    /// Opt-in Redeemed Combat overhaul toggle (Main Menu -> Options -> Mods; persisted in `[Mods]`).
    pub redeemed_combat: bool,
    /// Whether a `redeemed_anim.toml` combat pack was found (via CLI or beside the binary).
    pub redeemed_pack_available: bool,
    /// Whether TSLRCM (The Sith Lords Restored Content Mod) was detected in the game installation.
    pub tslrcm_detected: bool,
    /// Automatic background update check toggle (Options -> Mods; persisted in `[Mods]`, default ON).
    pub auto_update: bool,
}

/// Graphics VBO INI keys.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VboKeys {
    pub disable: [Option<i32>; 2],
    pub write_only: Option<i32>,
}

impl Default for ClientOptions {
    /// CClientOptions::SetDefaultOptions over a zeroed object.
    fn default() -> ClientOptions {
        let mut o = ClientOptions {
            difficulty: 0,
            game: 0,
            mouse_teleport: 0,
            feedback: 0,
            brightness: 0,
            gamma_min: 0.0,
            gamma_max: 0.0,
            shadows: 0,
            soft_shadows: 0,
            grass: 0,
            frame_buffer: 0,
            anisotropy: 0,
            field_40: 0,
            texture_quality: 0,
            field_45: 0,
            vsync: 0,
            anti_aliasing: 0,
            music: 0,
            voice: 0,
            effects: 0,
            movie: 0,
            mouse_sensitivity: 0,
            reverse_buttons: 0,
            screenshot: 0,
            font_size: 0,
            flags: 0,
            gui_scale: 1.0,
            cheats: 0,
            camera: [0.0; 3],
            force_speed: false,
            eax: 0,
            force_software: 0,
            display: Display { width: 1280, height: 720, refresh: 60, bits: 32, mode: u32::MAX },
            keymapping: Vec::new(),
            caps: Capabilities::default(),
            modes: None,
            capable: true,
            use_steam_cloud: 0,
            cur_sith_lord: 0,
            game_completed: 0,
            pc_gender: 0,
            appearance_type: 0,
            body_variation: 0,
            texture_variation: 0,
            movies_shown: [0; 11],
            vbo: Default::default(),
            wait_on_load_screen: false,
            fps_limit: 0,
            rb_wheel_hold_ms: tsl_render::force_wheel::RB_HOLD_ARM_THRESHOLD_DEFAULT_MS,
            floating_damage_numbers: true,
            redeemed_combat: false,
            redeemed_pack_available: false,
            tslrcm_detected: false,
            auto_update: true,
        };
        o.set_defaults();
        o.default_advanced_sound();
        o
    }
}

fn set_bit(word: &mut u32, bit: u32, on: bool) {
    *word = (*word & !(1 << bit)) | (u32::from(on) << bit);
}

impl ClientOptions {
    pub fn bit(word: u32, bit: u32) -> bool {
        word >> bit & 1 != 0
    }

    pub fn game_bit(&self, bit: u32) -> bool {
        Self::bit(self.game, bit)
    }

    pub fn feedback_bit(&self, bit: u32) -> bool {
        Self::bit(self.feedback, bit)
    }

    pub fn set_game_bit(&mut self, bit: u32, on: bool) {
        set_bit(&mut self.game, bit, on);
    }

    pub fn set_feedback_bit(&mut self, bit: u32, on: bool) {
        set_bit(&mut self.feedback, bit, on);
        if bit == feedback::FLOATING_NUMBERS {
            self.floating_damage_numbers = on;
        }
    }

    /// Returns whether floating damage numbers are enabled (default `true`).
    pub fn floating_damage_numbers_enabled(&self) -> bool {
        self.floating_damage_numbers && self.feedback_bit(feedback::FLOATING_NUMBERS)
    }

    /// Updates both `[Redemption Options] FloatingDamageNumbers` and vanilla `feedback::FLOATING_NUMBERS`.
    pub fn set_floating_damage_numbers(&mut self, on: bool) {
        self.floating_damage_numbers = on;
        set_bit(&mut self.feedback, feedback::FLOATING_NUMBERS, on);
    }

    /// SetDefaultOptions: every section's defaults, in its order.
    pub fn set_defaults(&mut self) {
        self.set_defaults_with(&mut Fx::bare());
    }

    /// The same with the calls the defaults make out of the object into `fx`
    /// also the words and [Movies Shown] zeroed.
    pub fn set_defaults_with(&mut self, fx: &mut dyn SetterCalls) {
        self.default_gameplay();
        self.default_feedback_with(fx);
        self.default_autopause();
        self.default_graphics();
        self.default_advanced_graphics();
        self.default_sound();
        self.default_mouse();
        os::clear_screenshot(&mut self.screenshot);
        self.default_camera();
        self.movies_shown = [0; 11];
        self.cheats = 0;
        self.rb_wheel_hold_ms = tsl_render::force_wheel::RB_HOLD_ARM_THRESHOLD_DEFAULT_MS;
    }

    /// (the Gameplay screen's Default button): Difficulty 1, Auto Level Up off
    /// Mouse Look off, AutoSave on, the Y axes normal, Combat Movement on.
    pub fn default_gameplay(&mut self) {
        self.difficulty = 1;
        self.game = 0x24;
    }

    /// (the Feedback screen's Default): bits 1-5, 7 and 10 on, 0, 6, 9 off, the
    /// small fonts off (font size 2). The autopause bits are not touched.
    #[allow(dead_code)] // the unit tests' short form
    pub fn default_feedback(&mut self) {
        self.default_feedback_with(&mut Fx::bare());
    }

    pub fn default_feedback_with(&mut self, fx: &mut dyn SetterCalls) {
        let keep = self.feedback & !0x7ff;
        let mut f = 0u32;
        for bit in [1, 2, 3, 4, 5, 7, 10] {
            f |= 1 << bit;
        }
        self.feedback = f | keep;
        self.floating_damage_numbers = true;
        self.set_small_fonts_with(self.feedback >> feedback::SMALL_FONTS & 1, fx);
        self.wait_on_load_screen = false;
    }

    /// (the Autopause screen's Default): Enemy Sighted, Party Killed and New Target
    /// Selected on; End Of Combat Round, Mine Sighted and Action Menu off.
    pub fn default_autopause(&mut self) {
        for (bit, on) in [(11, false), (12, true), (13, false), (14, true), (15, false), (16, true)] {
            set_bit(&mut self.feedback, bit, on);
        }
    }

    /// (the Graphics screen's Default): (Brightness 57, the gamma
    /// bounds 0.0575 and 2.0), Shadows on when the renderer is capable, Grass on, 1, ForceSpeed on,
    /// and FPS Limit unlocked (`0` = Unlimited).
    pub fn default_graphics(&mut self) {
        self.brightness = 0x39;
        self.gamma_min = f32::from_bits(0x3e6b_851f);
        self.gamma_max = 2.0;
        self.shadows = u32::from(self.capable);
        self.grass = 1;
        self.field_45 = 1;
        self.force_speed = true;
        self.fps_limit = 0;
    }

    /// : Frame Buffer 1, Anisotropy 4, 1, Texture Quality 2, V-Sync 1; with a
    /// capable renderer Anti Aliasing 4 and Soft Shadows 1, else 0 and 0.
    pub fn default_advanced_graphics(&mut self) {
        self.frame_buffer = 1;
        self.anisotropy = 4;
        self.field_40 = 1;
        self.texture_quality = 2;
        self.vsync = 1;
        if self.capable {
            self.anti_aliasing = 4;
            self.soft_shadows = 1;
        } else {
            self.anti_aliasing = 0;
            self.soft_shadows = 0;
        }
    }

    /// (the Sound screen's Default): the four volumes 0x55.
    pub fn default_sound(&mut self) {
        self.music = 0x55;
        self.voice = 0x55;
        self.effects = 0x55;
        self.movie = 0x55;
    }

    /// (the Advanced Sound screen's Default): return value at the sound engine's level (3 at
    /// most), Force Software off. SetDefaultOptions does not call it.
    pub fn default_advanced_sound(&mut self) {
        self.eax = self.caps.eax.min(3) as u8;
        self.force_software = 0;
    }

    /// (the Mouse screen's Default): Reverse Mouse Buttons off, sensitivity 0x2c.
    pub fn default_mouse(&mut self) {
        self.reverse_buttons = 0;
        self.mouse_sensitivity = 0x2c;
    }

    /// : the camera's keyboard numbers, 200, 500 and 2000.
    pub fn default_camera(&mut self) {
        for (i, v) in [0x4348_0000u32, 0x43fa_0000, 0x44fa_0000].into_iter().enumerate() {
            self.set_camera_number(i, f32::from_bits(v));
        }
    }

    /// What the object keeps outside its block (options_setters.rs `Extra`):, the camera
    /// overrides (statically -1.0) and ForceSpeed.
    pub fn extra(&self) -> Extra {
        Extra { f0c: self.gui_scale, cheats: self.cheats, overrides: [-1.0; 3], force_speed: u8::from(self.force_speed) }
    }

    /// The setters' results back into the object.
    fn take(&mut self, f: &Fields, x: &Extra) {
        self.flags = f.flags;
        self.difficulty = f.difficulty;
        self.game = f.game;
        self.mouse_teleport = f.mouse_teleport;
        self.cur_sith_lord = f.cur_sith_lord;
        self.game_completed = f.game_completed;
        self.pc_gender = f.pc_gender;
        self.appearance_type = f.appearance_type;
        self.body_variation = f.body_variation;
        self.texture_variation = f.texture_variation;
        self.feedback = f.feedback;
        self.brightness = f.brightness;
        self.shadows = f.shadows;
        self.soft_shadows = f.soft_shadows;
        self.grass = f.grass;
        self.frame_buffer = f.frame_buffer;
        self.anisotropy = f.anisotropy;
        self.texture_quality = f.texture_quality;
        self.vsync = f.vsync;
        self.anti_aliasing = f.anti_aliasing;
        (self.music, self.voice, self.effects, self.movie) = (f.music, f.voice, f.effects, f.movie);
        self.mouse_sensitivity = f.mouse_sensitivity;
        self.reverse_buttons = f.reverse_buttons;
        self.screenshot = f.screenshot;
        self.movies_shown = f.movies_shown;
        self.font_size = f.font_size;
        self.camera = f.camera;
        self.gui_scale = x.f0c;
        self.cheats = x.cheats;
        self.force_speed = x.force_speed != 0;
    }

    fn through<R>(&mut self, f: impl FnOnce(&mut Fields, &mut Extra) -> R) -> R {
        let (mut fields, mut extra) = (self.fields(), self.extra());
        let r = f(&mut fields, &mut extra);
        self.take(&fields, &extra);
        r
    }

    pub fn set_shadows(&mut self, v: u32, fx: &mut dyn SetterCalls) {
        self.through(|o, _| os::set_shadows(o, fx, v));
    }
    pub fn set_soft_shadows(&mut self, v: u32, fx: &mut dyn SetterCalls) {
        self.through(|o, _| os::set_soft_shadows(o, fx, v));
    }
    pub fn set_grass(&mut self, v: u32, fx: &mut dyn SetterCalls) {
        self.through(|o, _| os::set_grass(o, fx, v));
    }
    pub fn set_anti_aliasing(&mut self, v: u32, fx: &mut dyn SetterCalls) {
        self.through(|o, _| os::set_anti_aliasing(o, fx, v));
    }
    pub fn set_texture_quality(&mut self, v: u32, fx: &mut dyn SetterCalls) {
        self.through(|o, _| os::set_texture_quality(o, fx, v));
    }
    pub fn set_frame_buffer(&mut self, v: u32, fx: &mut dyn SetterCalls) {
        self.through(|o, _| os::set_frame_buffer(o, fx, v));
    }
    pub fn set_anisotropy(&mut self, v: u32, fx: &mut dyn SetterCalls) {
        self.through(|o, _| os::set_anisotropy(o, fx, v));
    }
    pub fn set_vsync(&mut self, v: u32, fx: &mut dyn SetterCalls) {
        self.through(|o, _| os::set_vsync(o, fx, v));
    }
    pub fn set_small_fonts_with(&mut self, v: u32, fx: &mut dyn SetterCalls) {
        self.through(|o, _| os::set_small_fonts(o, fx, v));
    }
    #[allow(dead_code)] // the unit tests' short form
    pub fn set_small_fonts(&mut self, on: bool) {
        self.set_small_fonts_with(u32::from(on), &mut Fx::bare());
    }
    #[allow(dead_code)]
    pub fn set_gui_scale(&mut self, v: f32, fx: &mut dyn SetterCalls) {
        self.through(|_, x| os::set_gui_scale(x, fx, v));
    }
    /// CClientOptions::SetEnableHardwareMouseCursor.
    pub fn set_hardware_cursor(&mut self, v: u32, fx: &mut dyn SetterCalls) {
        self.through(|o, _| os::set_hardware_cursor(o, fx, v));
    }
    pub fn set_camera_number(&mut self, which: usize, v: f32) {
        self.through(|o, x| os::set_camera_number(o, x, which, v));
    }
    pub fn camera_number(&self, which: usize) -> f32 {
        os::camera_number(&self.fields(), &self.extra(), which)
    }
    /// (Auto Level Up NPCs, options_save.rs): the bit, and with a server the party's catch-up.
    pub fn set_auto_level_up(&mut self, on: u32, fx: &mut Fx) {
        self.through(|o, _| tsl_render::options_save::set_auto_level_up(o, fx, on));
    }
    /// CB_LEVELUP's handler (options_save::cb_levelup), with the event's down flag.
    pub fn cb_levelup(&mut self, down: u32, fx: &mut Fx) {
        self.through(|o, _| tsl_render::options_save::cb_levelup(o, fx, down));
    }
    /// CClientExoAppInternal::InitializeClientOptions: the hardware cursor from
    /// [Graphics Options] EnableHardwareMouse (missing: on). The ini keys it writes back are returned.
    pub fn initialize(&mut self, text: &str, fx: &mut Fx) -> Vec<(String, String, String)> {
        struct Init<'a> {
            text: &'a str,
            o: &'a mut ClientOptions,
            fx: &'a mut Fx,
            written: Vec<(String, String, String)>,
        }
        impl tsl_render::options_save::InitCalls for Init<'_> {
            fn read(&mut self, section: &str, key: &str) -> Option<Vec<u8>> {
                tsl_render::event_table::IniText::value(self.text, section, key).map(String::into_bytes)
            }
            fn write(&mut self, section: &str, key: &str, value: &[u8]) {
                self.written.push((section.into(), key.into(), String::from_utf8_lossy(value).into_owned()));
            }
            fn set_hardware_cursor(&mut self, on: u32) {
                self.o.set_hardware_cursor(on, self.fx);
            }
        }
        let mut init = Init { text, o: self, fx, written: Vec::new() };
        tsl_render::options_save::initialize_client_options(&mut init);
        init.written
    }
    pub fn sound_volumes(&self, fx: &mut dyn SetterCalls) {
        os::sound_volumes(&self.fields(), fx);
    }

    #[allow(dead_code)] // pinned by the tests; the viewer draws with `slider_gamma`
    /// CClientOptions::GetGammaSetting: max - min(Brightness + 15, 100) / 100 * (max - min), in double
    /// (options_setters.rs).
    pub fn gamma_setting(&self) -> f32 {
        os::gamma_setting(self.brightness, self.gamma_min, self.gamma_max)
    }

    #[allow(dead_code)] // pinned by the tests; mouse look has its own scale (follow.rs)
    /// CClientOptions::GetMouseSenSetting: sensitivity / 100 * 45 + 10 degrees, in double (options_setters.rs).
    pub fn mouse_sen_setting(&self) -> f32 {
        os::mouse_sen_setting(self.mouse_sensitivity)
    }

    /// The Graphics screen's gamma slider's setting for a slider value:
    /// 2.0 - min(v + 15, 100) / max * 1.77.
    pub fn slider_gamma(cur: i32, max: i32) -> f32 {
        let v = (cur + 15).min(100);
        (2.0 - f64::from(v as f32 / max as f32) * 1.77) as f32
    }

    /// CClientOptions::LoadOptions over an ini text, the calls out of the object dropped (the
    /// engine isn't up): `load_with`.
    pub fn from_ini(text: &str) -> ClientOptions {
        ClientOptions::load_with(text, false, &mut Fx::bare())
    }

    pub fn load_with(text: &str, first_time: bool, fx: &mut Fx) -> ClientOptions {
        let mut o = ClientOptions::default();
        o.set_defaults_with(fx);
        let mut calls = Loaded { text, calls: Vec::new() };
        let (mut fields, mut extra) = (o.fields(), o.extra());
        os::load_options(&mut fields, &mut extra, &mut calls, first_time);
        o.take(&fields, &extra);
        o.floating_damage_numbers = o.feedback_bit(feedback::FLOATING_NUMBERS);
        // The setters LoadOptions called, in its order, on the values it had read by then (they touch
        // other bits and fields than its own reads do).
        for call in calls.calls {
            match call {
                Call::AutoLevelUp(v) => o.set_auto_level_up(v, fx),
                Call::SmallFonts(v) => o.set_small_fonts_with(v, fx),
                Call::Shadows(v) => o.set_shadows(v, fx),
                Call::AllowSoftShadows => {}
                Call::SoftShadows(v) => o.set_soft_shadows(v, fx),
                Call::Grass(v) => o.set_grass(v, fx),
                Call::TextureQuality(v) => o.set_texture_quality(v, fx),
                Call::AntiAliasing(v) => o.set_anti_aliasing(v, fx),
                Call::FrameBuffer(v) => o.set_frame_buffer(v, fx),
                Call::Anisotropy(v) => o.set_anisotropy(v, fx),
                Call::VSync(v) => o.set_vsync(v, fx),
                Call::Volumes => o.sound_volumes(fx),
                Call::Camera(i, v) => o.set_camera_number(i, v),
            }
        }
        let get = |section: &str, key: &str| value(text, section, key).map(atoi);
        // The sound set-up's keys (Advanced Sound), not LoadOptions'.
        if let Some(v) = get(SOUND, "EAX") {
            o.eax = v as u8;
        }
        if let Some(v) = get(SOUND, "Force Software") {
            o.force_software = v as u32;
        }
        if let Some(v) = get(GRAPHICS, "Width") {
            o.display.width = v as u32;
        }
        if let Some(v) = get(GRAPHICS, "Height") {
            o.display.height = v as u32;
        }
        if let Some(v) = get(GRAPHICS, "RefreshRate") {
            o.display.refresh = v as u32;
        }
        o.keymapping = keymapping_of(text);
        if let Some(v) = get(GAME, "Use Steam Cloud") {
            o.use_steam_cloud = v as u8;
        }
        // The Graphics screen's back key reads these two (twice the first) through CExoIni and `atol`: an empty text is 0.
        let vbo = |key: &str| value(text, GRAPHICS, key).map(|t| if t.is_empty() { 0 } else { atoi(t) });
        let disable = vbo("Disable Vertex Buffer Objects");
        o.vbo = VboKeys { disable: [disable, disable], write_only: vbo("Disable Write-Only VBO") };
        if let Some(v) = get(REDEMPTION, "WaitOnLoadScreen").or_else(|| get(GAME, "WaitOnLoadScreen")) {
            o.wait_on_load_screen = v != 0;
        }
        if let Some(v) = get(REDEMPTION, "FpsLimit") {
            o.fps_limit = normalize_fps_limit(v);
        }
        if let Some(v) = get(REDEMPTION, RB_WHEEL_HOLD_MS_KEY) {
            o.rb_wheel_hold_ms = tsl_render::force_wheel::normalize_rb_hold_ms(v);
        }
        if let Some(v) = get(REDEMPTION, FLOATING_DAMAGE_NUMBERS_KEY) {
            o.set_floating_damage_numbers(v != 0);
        }
        if let Some(v) = get(MODS, MOD_REDEEMED_COMBAT_KEY) {
            o.redeemed_combat = v != 0;
        }
        if let Some(v) = get(MODS, MOD_AUTO_UPDATE_KEY) {
            o.auto_update = v != 0;
        }
        o
    }

    /// The fields SaveOptions reads (options_save.rs `Fields`).
    pub fn fields(&self) -> Fields {
        Fields {
            flags: self.flags,
            difficulty: self.difficulty,
            game: self.game,
            mouse_teleport: self.mouse_teleport,
            cur_sith_lord: self.cur_sith_lord,
            game_completed: self.game_completed,
            pc_gender: self.pc_gender,
            appearance_type: self.appearance_type,
            body_variation: self.body_variation,
            texture_variation: self.texture_variation,
            feedback: self.feedback,
            brightness: self.brightness,
            shadows: self.shadows,
            soft_shadows: self.soft_shadows,
            grass: self.grass,
            frame_buffer: self.frame_buffer,
            anisotropy: self.anisotropy,
            texture_quality: self.texture_quality,
            vsync: self.vsync,
            anti_aliasing: self.anti_aliasing,
            music: self.music,
            voice: self.voice,
            effects: self.effects,
            movie: self.movie,
            mouse_sensitivity: self.mouse_sensitivity,
            reverse_buttons: self.reverse_buttons,
            screenshot: self.screenshot,
            movies_shown: self.movies_shown,
            font_size: self.font_size,
            camera: self.camera,
            ..Default::default()
        }
    }

    /// An ini file, read only (the defaults when it can't be read).
    pub fn load(ini: &Path) -> ClientOptions {
        std::fs::read_to_string(ini).map(|t| ClientOptions::from_ini(&t)).unwrap_or_default()
    }

    /// What SaveOptions writes of these values, in its order: (section, key, text)
    /// (options_save.rs; no server: the last character's keys are the object's own).
    pub fn entries(&self) -> Vec<(&'static str, String, String)> {
        self.entries_with(None)
    }

    /// The same with the server's side (GBL_MAIN_SITH_LORD and the player character).
    pub fn entries_with(&self, server: Option<tsl_render::options_save::Server>) -> Vec<(&'static str, String, String)> {
        let context = tsl_render::options_save::Context { use_steam_cloud: self.use_steam_cloud, force_speed: u8::from(self.force_speed), server };
        tsl_render::options_save::save_options(&self.fields(), &context)
    }

    pub fn written(&self, text: &str) -> String {
        // One object for the whole save: its list is read once and kept.
        use tsl_render::exo_ini::{ExoIni, IniFiles, MemFiles};
        const FILE: &str = "swkotor2.ini";
        let mut files = MemFiles::default();
        files.files.insert(FILE.into(), text.as_bytes().to_vec());
        let mut ini = ExoIni::default();
        for (section, key, v) in self.entries() {
            ini.write_entry(&mut files, FILE, section, &key, &v);
        }
        ini.write_entry(&mut files, FILE, REDEMPTION, "WaitOnLoadScreen", if self.wait_on_load_screen { "1" } else { "0" });
        ini.write_entry(&mut files, FILE, REDEMPTION, "FpsLimit", &self.fps_limit.to_string());
        ini.write_entry(
            &mut files,
            FILE,
            REDEMPTION,
            RB_WHEEL_HOLD_MS_KEY,
            &tsl_render::force_wheel::clamp_rb_hold_ms(self.rb_wheel_hold_ms).to_string(),
        );
        ini.write_entry(
            &mut files,
            FILE,
            REDEMPTION,
            FLOATING_DAMAGE_NUMBERS_KEY,
            if self.floating_damage_numbers_enabled() { "1" } else { "0" },
        );
        String::from_utf8_lossy(&files.read(FILE).unwrap_or_default()).into_owned()
    }

    /// The same into the file `ini` (created when it doesn't exist, as WriteIniEntry's fopen "w").
    pub fn save(&self, ini: &Path) -> std::io::Result<()> {
        let text = std::fs::read_to_string(ini).unwrap_or_default();
        // the engine holds [Movies Shown] in this object; the viewer's movie
        // player writes the file itself (movie_ini.rs), so its bytes are taken from the file.
        let mut o = self.clone();
        for (i, b) in o.movies_shown.iter_mut().enumerate() {
            if let Some(v) = value(&text, MOVIES_SHOWN, &format!("Movie{i:2}")) {
                *b = atoi(v) as u8;
            }
        }
        std::fs::write(ini, o.written(&text))
    }
}

/// The setters LoadOptions called, in its order (replayed on the object after its own reads).
enum Call {
    AutoLevelUp(u32),
    SmallFonts(u32),
    Shadows(u32),
    AllowSoftShadows,
    SoftShadows(u32),
    Grass(u32),
    TextureQuality(u32),
    AntiAliasing(u32),
    FrameBuffer(u32),
    Anisotropy(u32),
    VSync(u32),
    Volumes,
    Camera(usize, f32),
}

struct Loaded<'a> {
    text: &'a str,
    calls: Vec<Call>,
}

impl LoadCalls for Loaded<'_> {
    fn read(&mut self, section: &str, key: &str) -> Option<Vec<u8>> {
        tsl_render::event_table::IniText::value(self.text, section, key).map(String::into_bytes)
    }
    fn set_defaults(&mut self) {}
    fn set_auto_level_up(&mut self, v: u32) {
        self.calls.push(Call::AutoLevelUp(v));
    }
    fn small_fonts(&mut self, v: u32) {
        self.calls.push(Call::SmallFonts(v));
    }
    fn shadows(&mut self, v: u32) {
        self.calls.push(Call::Shadows(v));
    }
    fn allow_soft_shadows(&mut self) {
        self.calls.push(Call::AllowSoftShadows);
    }
    fn soft_shadows(&mut self, v: u32) {
        self.calls.push(Call::SoftShadows(v));
    }
    fn grass(&mut self, v: u32) {
        self.calls.push(Call::Grass(v));
    }
    fn texture_quality(&mut self, v: u32) {
        self.calls.push(Call::TextureQuality(v));
    }
    fn anti_aliasing(&mut self, v: u32) {
        self.calls.push(Call::AntiAliasing(v));
    }
    fn frame_buffer(&mut self, v: u32) {
        self.calls.push(Call::FrameBuffer(v));
    }
    fn anisotropy(&mut self, v: u32) {
        self.calls.push(Call::Anisotropy(v));
    }
    fn vsync(&mut self, v: u32) {
        self.calls.push(Call::VSync(v));
    }
    fn sound_volumes(&mut self) {
        self.calls.push(Call::Volumes);
    }
    fn camera_number(&mut self, which: usize, v: f32) {
        self.calls.push(Call::Camera(which, v));
    }
}

/// The [Keymapping] lines of an ini: the key as spelled and its code.
pub fn keymapping_of(text: &str) -> Vec<(String, u32)> {
    let mut section = false;
    let mut out = Vec::new();
    for line in text.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = name.eq_ignore_ascii_case(KEYMAPPING);
        } else if section && let Some((k, v)) = line.split_once('=') {
            out.push((k.trim().to_string(), atoi(v).max(0) as u32));
        }
    }
    out
}

/// CExoIniInternal::WriteIniEntry for one key on ini text (exo_ini.rs holds the port:
/// the file read as nodes, a key that exists replaced in place, a new key at its section's head, a
/// new section at the end after a blank line; the file written back in text mode, CR LF).
pub fn write_entry(text: &str, section: &str, key: &str, value: &str) -> String {
    tsl_render::exo_ini::write_text(text, section, key, value)
}

/// Default user-writable mods configuration file outside the game installation.
pub fn mods_ini_path() -> std::path::PathBuf {
    if let Ok(path) = std::env::var("REDEMPTION_MODS_INI")
        && !path.is_empty()
    {
        return std::path::PathBuf::from(path);
    }
    #[cfg(windows)]
    if let Ok(local) = std::env::var("LOCALAPPDATA")
        && !local.is_empty()
    {
        return std::path::PathBuf::from(local).join("ProjectRedemption").join("mods.ini");
    }
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME")
        && !xdg.is_empty()
    {
        return std::path::PathBuf::from(xdg).join("project-redemption").join("mods.ini");
    }
    if let Ok(home) = std::env::var("HOME")
        && !home.is_empty()
    {
        return std::path::PathBuf::from(home).join(".local").join("share").join("project-redemption").join("mods.ini");
    }
    std::env::temp_dir().join("project-redemption-mods.ini")
}

/// Reads the persisted `[Mods] RedeemedCombat` toggle from an explicit `--ini` file (if present
/// and defining the key) or from the user-writable [`mods_ini_path`]. Returns `None` when the user
/// has not yet saved a preference.
pub fn load_redeemed_combat_pref(ini: Option<&Path>) -> Option<bool> {
    if let Some(path) = ini
        && let Ok(text) = std::fs::read_to_string(path)
        && let Some(v) = value(&text, MODS, MOD_REDEEMED_COMBAT_KEY)
    {
        return Some(atoi(v) != 0);
    }
    let user_ini = mods_ini_path();
    let text = std::fs::read_to_string(user_ini).ok()?;
    value(&text, MODS, MOD_REDEEMED_COMBAT_KEY).map(|v| atoi(v) != 0)
}

/// Persists `[Mods] RedeemedCombat=0|1` into the user-writable [`mods_ini_path`] (and also into
/// `ini` when an explicit `--ini FILE` is active).
pub fn save_redeemed_combat_pref(ini: Option<&Path>, enabled: bool) -> std::io::Result<()> {
    let val = if enabled { "1" } else { "0" };
    let write_to = |path: &Path| -> std::io::Result<()> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let existing = std::fs::read_to_string(path).unwrap_or_default();
        std::fs::write(path, write_entry(&existing, MODS, MOD_REDEEMED_COMBAT_KEY, val))
    };
    let user_ini = mods_ini_path();
    write_to(&user_ini)?;
    if let Some(path) = ini
        && path != user_ini.as_path()
    {
        write_to(path)?;
    }
    Ok(())
}

/// Reads the persisted `[Mods] AutoUpdate` toggle from an explicit `--ini` file or from the
/// user-writable [`mods_ini_path`]. Returns `None` when not explicitly saved (defaults to `true`).
pub fn load_auto_update_pref(ini: Option<&Path>) -> Option<bool> {
    if let Some(path) = ini
        && let Ok(text) = std::fs::read_to_string(path)
        && let Some(v) = value(&text, MODS, MOD_AUTO_UPDATE_KEY)
    {
        return Some(atoi(v) != 0);
    }
    let user_ini = mods_ini_path();
    let text = std::fs::read_to_string(user_ini).ok()?;
    value(&text, MODS, MOD_AUTO_UPDATE_KEY).map(|v| atoi(v) != 0)
}

/// Persists `[Mods] AutoUpdate=0|1` into the user-writable [`mods_ini_path`] (and also into `ini`
/// when an explicit `--ini FILE` is active).
pub fn save_auto_update_pref(ini: Option<&Path>, enabled: bool) -> std::io::Result<()> {
    let val = if enabled { "1" } else { "0" };
    let write_to = |path: &Path| -> std::io::Result<()> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let existing = std::fs::read_to_string(path).unwrap_or_default();
        std::fs::write(path, write_entry(&existing, MODS, MOD_AUTO_UPDATE_KEY, val))
    };
    let user_ini = mods_ini_path();
    write_to(&user_ini)?;
    if let Some(path) = ini
        && path != user_ini.as_path()
    {
        write_to(path)?;
    }
    Ok(())
}

/// Default user-writable pack directory outside the game installation and repository
/// (e.g. `%LOCALAPPDATA%\ProjectRedemption\pack` on Windows,
/// `~/.local/share/project-redemption/pack` on Linux/macOS).
pub fn user_redeemed_pack_dir() -> std::path::PathBuf {
    mods_ini_path()
        .parent()
        .map(|p| p.join("pack"))
        .unwrap_or_else(|| std::path::PathBuf::from("pack"))
}

/// Resolves a Redeemed Combat pack manifest (`redeemed_anim.toml`) from an explicit CLI path,
/// `REDEMPTION_REDEEMED_PACK`, standard folders beside the running binary (`pack/redeemed_anim.toml`,
/// `../pack/redeemed_anim.toml`), the per-user data directory (`%LOCALAPPDATA%\ProjectRedemption\pack`
/// or `~/.local/share/project-redemption/pack`), or `./pack/redeemed_anim.toml`.
pub fn discover_redeemed_pack(explicit: Option<&Path>) -> Option<std::path::PathBuf> {
    let resolve = |p: &Path| -> Option<std::path::PathBuf> {
        if p.is_file() {
            return Some(p.canonicalize().unwrap_or_else(|_| p.to_path_buf()));
        }
        let nested = p.join("redeemed_anim.toml");
        if nested.is_file() {
            return Some(nested.canonicalize().unwrap_or(nested));
        }
        None
    };
    if let Some(p) = explicit {
        return resolve(p).or_else(|| Some(p.to_path_buf()));
    }
    if let Some(env_pack) = std::env::var_os("REDEMPTION_REDEEMED_PACK").filter(|v| !v.is_empty())
        && let Some(found) = resolve(Path::new(&env_pack))
    {
        return Some(found);
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(exe_dir) = exe.parent()
    {
        let candidates = [
            exe_dir.join("pack").join("redeemed_anim.toml"),
            exe_dir.join("..").join("pack").join("redeemed_anim.toml"),
            exe_dir.join("..").join("..").join("pack").join("redeemed_anim.toml"),
            exe_dir.join("..").join("..").join("..").join("pack").join("redeemed_anim.toml"),
            exe_dir.join("redeemed_anim.toml"),
        ];
        for cand in candidates {
            if cand.is_file() {
                return Some(cand.canonicalize().unwrap_or(cand));
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        let cwd_pack = cwd.join("pack").join("redeemed_anim.toml");
        if cwd_pack.is_file() {
            return Some(cwd_pack.canonicalize().unwrap_or(cwd_pack));
        }
    }
    let user_pack = user_redeemed_pack_dir().join("redeemed_anim.toml");
    if user_pack.is_file() {
        return Some(user_pack.canonicalize().unwrap_or(user_pack));
    }
    None
}

/// Detects whether TSLRCM (The Sith Lords Restored Content Mod) is installed in `<game>/override/`
/// or in the Steam Workshop folder (`208580/485537937`).
pub fn detect_tslrcm(game: &Path) -> bool {
    let override_dir = game.join("override");
    if let Ok(entries) = std::fs::read_dir(&override_dir) {
        for entry in entries.flatten() {
            if let Some(name) = entry.file_name().to_str()
                && name.to_ascii_lowercase().contains("tslrcm")
            {
                return true;
            }
        }
    }
    // Check Steam Workshop TSLRCM (workshop item 485537937 for KOTOR II app 208580).
    if let Some(steamapps) = game.parent().and_then(Path::parent) {
        let workshop = steamapps.join("workshop").join("content").join("208580").join("485537937");
        if workshop.is_dir() {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_match_expected() {
        let o = ClientOptions::default();
        assert_eq!(o.difficulty, 1);
        // Bit 2 (AutoSave) and bit 5 (Combat Movement): 0x4 | 0x20.
        assert_eq!(o.game, 0x24);
        assert_eq!(o.feedback, 0x4be | 0x15000);
        assert_eq!((o.brightness, o.gamma_min.to_bits(), o.gamma_max), (0x39, 0x3e6b_851f, 2.0));
        assert_eq!((o.shadows, o.grass, o.soft_shadows, o.anti_aliasing), (1, 1, 1, 4));
        assert_eq!((o.frame_buffer, o.anisotropy, o.texture_quality, o.vsync), (1, 4, 2, 1));
        assert_eq!((o.music, o.voice, o.effects, o.movie), (0x55, 0x55, 0x55, 0x55));
        assert_eq!((o.mouse_sensitivity, o.reverse_buttons, o.font_size), (0x2c, 0, 2));
        assert_eq!(o.camera, [200.0, 500.0, 2000.0]);
        assert!(o.force_speed);
        // With returning 0: no shadows, no soft shadows, no anti-aliasing.
        let mut weak = ClientOptions { capable: false, ..ClientOptions::default() };
        weak.set_defaults();
        assert_eq!((weak.shadows, weak.soft_shadows, weak.anti_aliasing), (0, 0, 0));
    }

    #[test]
    fn each_screens_default_touches_only_its_fields() {
        let mut o = ClientOptions { feedback: 0xffff_ffff, ..ClientOptions::default() };
        o.default_autopause();
        // changes bits 11-16 only.
        assert_eq!(o.feedback, 0xffff_ffff & !((1 << 11) | (1 << 13) | (1 << 15)));
        o.default_feedback();
        // sets the bits it names, clears the others below bit 11 and leaves bits 11 and up.
        assert_eq!(o.feedback & 0x7ff, 0x4be);
        assert_eq!(o.feedback >> 11, 0xffff_ffff_u32 >> 11 & !((1 << 0) | (1 << 2) | (1 << 4)));
        let mut g = ClientOptions { game: 0xff, difficulty: 0, ..ClientOptions::default() };
        g.default_gameplay();
        assert_eq!((g.difficulty, g.game), (1, 0x24));
    }

    #[test]
    fn the_ini_is_read_as_load_options_does() {
        let text = "[Game Options]\nDifficulty Level=2\nAuto Level Up NPCs=1\nMouse Look=1\nAutoSave=0\nCombat Movement=0\nMouse Sensitivity=70\nSubtitles=0\nUse Small Fonts=1\nHide InGame GUI=1\nEnable Tooltips=0\nKeyboard Camera DPS=123.5\n[Autopause Options]\nEnd Of Combat Round=1\nEnemy Sighted=0\n[Graphics Options]\nBrightness=40\nShadows=0\nGrass=0\nTexture Quality=1\nForceSpeed=0\nV-Sync=0\n[Sound Options]\nMusic Volume=30\nMovie Volume=7\n";
        let o = ClientOptions::from_ini(text);
        assert_eq!(o.difficulty, 2);
        assert!(o.game_bit(game::AUTO_LEVEL_UP) && o.game_bit(game::MOUSE_LOOK));
        assert!(!o.game_bit(game::AUTOSAVE) && !o.game_bit(game::COMBAT_MOVEMENT));
        assert_eq!(o.mouse_sensitivity, 70);
        assert!(!o.feedback_bit(feedback::SUBTITLES) && o.feedback_bit(feedback::SMALL_FONTS) && o.feedback_bit(feedback::HIDE_INGAME_GUI) && !o.feedback_bit(feedback::TOOLTIPS));
        assert_eq!(o.font_size, 1);
        assert!(o.feedback_bit(feedback::END_OF_COMBAT_ROUND) && !o.feedback_bit(feedback::ENEMY_SIGHTED));
        // A key the text lacks keeps its default (Party Killed's).
        assert!(o.feedback_bit(feedback::PARTY_KILLED));
        assert_eq!((o.brightness, o.shadows, o.grass, o.texture_quality, o.vsync), (40, 0, 0, 1, 0));
        assert!(!o.force_speed);
        assert_eq!((o.music, o.movie, o.voice), (30, 7, 0x55));
        assert_eq!(o.camera[0], 123.5);
    }

    #[test]
    fn the_gamma_and_mouse_settings_are_expected_formulas() {
        let mut o = ClientOptions::default();
        // : Brightness 57 gives 0.7256 with the bounds 2.0 and 0.23; the object's
        // own default bounds are 0.0575 and 2.0.
        o.gamma_min = 0.23;
        assert!((o.gamma_setting() - 0.7256).abs() < 1e-4);
        o.brightness = 99;
        assert!((o.gamma_setting() - (2.0 - 1.77)).abs() < 1e-6);
        o.mouse_sensitivity = 44;
        assert!((o.mouse_sen_setting() - (0.44 * 45.0 + 10.0)).abs() < 1e-4);
        // The slider's own mapping: 2.0 - min(v + 15, 100) / max * 1.77.
        assert!((ClientOptions::slider_gamma(57, 100) - (2.0 - 0.72 * 1.77)).abs() < 1e-6);
        assert!((ClientOptions::slider_gamma(95, 100) - (2.0 - 1.77)).abs() < 1e-6);
    }

    #[test]
    fn writing_an_entry_follows_write_ini_entry() {
        let t = "[A]\r\nx=1\r\ny=2\r\n\r\n[B]\r\nz=3\r\n";
        // An existing key's line is replaced in place.
        assert_eq!(write_entry(t, "A", "y", "9"), "[A]\r\nx=1\r\ny=9\r\n\r\n[B]\r\nz=3\r\n");
        // A new key goes right after the header.
        assert_eq!(write_entry(t, "B", "w", "4"), "[A]\r\nx=1\r\ny=2\r\n\r\n[B]\r\nw=4\r\nz=3\r\n");
        // A new section goes at the end, after a blank line.
        assert_eq!(write_entry(t, "C", "k", "v"), "[A]\r\nx=1\r\ny=2\r\n\r\n[B]\r\nz=3\r\n\r\n[C]\r\nk=v\r\n");
        // The key is compared with its case, and only within its section.
        assert_eq!(write_entry(t, "B", "x", "5"), "[A]\r\nx=1\r\ny=2\r\n\r\n[B]\r\nx=5\r\nz=3\r\n");
        assert_eq!(write_entry(t, "B", "Z", "5"), "[A]\r\nx=1\r\ny=2\r\n\r\n[B]\r\nZ=5\r\nz=3\r\n");
    }

    #[test]
    fn a_saved_ini_reads_back_and_leaves_other_keys() {
        let text = "[Display Options]\nWidth=1280\n\n[Game Options]\nCurSithLord=2\nSubtitles=1\n[Movies Shown]\nMovie 0=13\n";
        let mut o = ClientOptions::from_ini(text);
        o.set_feedback_bit(feedback::SUBTITLES, false);
        o.difficulty = 2;
        o.music = 10;
        o.camera = [1.0, 2.0, 3.5];
        let out = o.written(text).replace("\r\n", "\n");
        assert!(out.contains("CurSithLord=2\n") && out.contains("Width=1280\n") && out.contains("Movie 0=13\n"));
        assert!(out.contains("Keyboard Camera Deceleration=3.500000\n"));
        let back = ClientOptions::from_ini(&out);
        assert_eq!(back, o);
        // The key written once: Subtitles replaced in its place.
        assert_eq!(out.matches("Subtitles=").count(), 1);
        assert!(out.contains("Subtitles=0\n"));
    }

    #[test]
    fn the_entries_come_in_save_options_order() {
        let entries = ClientOptions::default().entries();
        let keys: Vec<&str> = entries.iter().map(|e| e.1.as_str()).collect();
        assert_eq!(&keys[..5], ["Use Steam Cloud", "Combat Movement", "Reverse Minigame YAxis", "Reverse Ingame YAxis", "Reverse Mouse Buttons"]);
        assert_eq!(keys.last(), Some(&"Enable Tooltips"));
        assert_eq!(keys.len(), 61);
    }

    #[test]
    fn save_options_then_load_options_round_trips() {
        let mut o = ClientOptions::from_ini("");
        o.difficulty = 3;
        o.game = 0x3f;
        o.mouse_teleport = 0;
        // Bits 6 and 7 aren't keys SaveOptions writes: they stay as the defaults leave them (6 off, 7 on).
        o.feedback = 0x1_ffff & !(1 << 6);
        o.set_small_fonts(true);
        o.brightness = 77;
        (o.shadows, o.soft_shadows, o.grass, o.frame_buffer, o.anisotropy, o.vsync) = (0, 1, 0, 0, 8, 0);
        (o.texture_quality, o.anti_aliasing) = (1, 2);
        (o.music, o.voice, o.effects, o.movie) = (10, 20, 30, 40);
        (o.mouse_sensitivity, o.reverse_buttons, o.screenshot) = (61, 1, 1);
        o.camera = [150.5, 400.25, 1999.0];
        o.force_speed = false;
        o.use_steam_cloud = 1;
        (o.cur_sith_lord, o.game_completed, o.pc_gender, o.appearance_type, o.body_variation, o.texture_variation) = (2, 1, 1, 546, 9, 8);
        o.movies_shown = [1, 2, 4, 8, 16, 32, 64, 128, 3, 5, 0xff];
        let text = o.written("");
        let back = ClientOptions::from_ini(&text);
        assert_eq!(back, o);
        for (section, key, _) in o.entries() {
            assert_eq!(text.lines().filter(|l| l.split('=').next() == Some(key.as_str())).count(), 1, "{section} {key}");
        }
        let game: Vec<&str> = text.lines().skip_while(|l| *l != "[Game Options]").skip(1).take_while(|l| !l.starts_with('[')).filter(|l| !l.trim().is_empty()).map(|l| l.split('=').next().unwrap()).collect();
        let want: Vec<String> = o.entries().into_iter().filter(|e| e.0 == GAME).map(|e| e.1).rev().collect();
        assert_eq!(game, want);
    }

    #[test]
    fn wait_on_load_screen_defaults_vanilla_off_round_trips_and_preserves_vanilla_entries() {
        let mut o = ClientOptions::default();
        assert!(!o.wait_on_load_screen, "Wait on Load Screen defaults off like vanilla KOTOR II");
        assert_eq!(o.entries().len(), 61, "vanilla SaveOptions entry count unchanged");

        o.wait_on_load_screen = true;
        let saved = o.written("");
        assert!(saved.contains("[Redemption Options]"), "written under [Redemption Options]: {saved}");
        assert!(saved.contains("WaitOnLoadScreen=1"), "saved true value: {saved}");
        let back = ClientOptions::from_ini(&saved);
        assert!(back.wait_on_load_screen);
        assert_eq!(back, o);

        // Fallback read from [Game Options] if present.
        let from_game = ClientOptions::from_ini("[Game Options]\nWaitOnLoadScreen=1\n");
        assert!(from_game.wait_on_load_screen);

        // Feedback defaults reset Wait on Load Screen back to vanilla auto-dismiss (off).
        let mut reset = back;
        reset.default_feedback();
        assert!(!reset.wait_on_load_screen);
        let saved_off = reset.written("");
        assert!(saved_off.contains("WaitOnLoadScreen=0"));
        assert!(!ClientOptions::from_ini(&saved_off).wait_on_load_screen);
    }

    #[test]
    fn redeemed_pack_discovery_and_pref_roundtrip() {
        let dir = std::env::temp_dir().join("pr-redeemed-discover-test");
        let pack_dir = dir.join("pack");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&pack_dir).expect("create temp pack dir");
        let manifest = pack_dir.join("redeemed_anim.toml");
        std::fs::write(&manifest, "version = 1\n").expect("write dummy manifest");

        // Explicit directory or file resolves cleanly to redeemed_anim.toml.
        let found_dir = discover_redeemed_pack(Some(&pack_dir)).expect("discover by dir");
        let found_file = discover_redeemed_pack(Some(&manifest)).expect("discover by file");
        assert_eq!(found_dir, found_file);

        // Saving and loading [Mods] RedeemedCombat persists cleanly to an isolated INI.
        let ini = dir.join("test-mods.ini");
        save_redeemed_combat_pref(Some(&ini), true).expect("save true");
        assert_eq!(load_redeemed_combat_pref(Some(&ini)), Some(true));
        save_redeemed_combat_pref(Some(&ini), false).expect("save false");
        assert_eq!(load_redeemed_combat_pref(Some(&ini)), Some(false));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fps_limit_defaults_unlimited_steps_normalizes_and_round_trips() {
        let o = ClientOptions::default();
        assert_eq!(o.fps_limit, 0, "FPS Limit must default to 0 (Unlimited)");
        assert_eq!(fps_limit_label(0), "Unlimited");
        assert_eq!(fps_limit_label(30), "30");
        assert_eq!(fps_limit_label(60), "60");
        assert_eq!(fps_limit_label(120), "120");
        assert_eq!(fps_limit_label(144), "144");

        // Forward cycle: 0 -> 30 -> 60 -> 120 -> 144 -> 0
        let mut v = 0;
        let mut seq = Vec::new();
        for _ in 0..5 {
            v = step_fps_limit(v, true);
            seq.push(v);
        }
        assert_eq!(seq, vec![30, 60, 120, 144, 0]);

        // Reverse cycle: 0 -> 144 -> 120 -> 60 -> 30 -> 0
        let mut rev = Vec::new();
        for _ in 0..5 {
            v = step_fps_limit(v, false);
            rev.push(v);
        }
        assert_eq!(rev, vec![144, 120, 60, 30, 0]);

        // Normalization clamps non-preset INI values cleanly.
        assert_eq!(normalize_fps_limit(-10), 0);
        assert_eq!(normalize_fps_limit(0), 0);
        assert_eq!(normalize_fps_limit(24), 30);
        assert_eq!(normalize_fps_limit(59), 60);
        assert_eq!(normalize_fps_limit(115), 120);
        assert_eq!(normalize_fps_limit(165), 144);

        // Full INI round-trip for every preset while preserving vanilla 61 entries.
        for &preset in &FPS_LIMIT_PRESETS {
            let mut opt = ClientOptions::default();
            opt.fps_limit = preset;
            assert_eq!(opt.entries().len(), 61);
            let saved = opt.written("");
            assert!(saved.contains("[Redemption Options]"), "missing section: {saved}");
            assert!(saved.contains(&format!("FpsLimit={preset}")), "missing FpsLimit={preset}: {saved}");
            let back = ClientOptions::from_ini(&saved);
            assert_eq!(back.fps_limit, preset);
            assert_eq!(back, opt);
        }

        // Graphics defaults reset fps_limit back to 0 (Unlimited).
        let mut reset = ClientOptions::from_ini("[Redemption Options]\nFpsLimit=60\n");
        assert_eq!(reset.fps_limit, 60);
        reset.default_graphics();
        assert_eq!(reset.fps_limit, 0);
    }

    #[test]
    fn rb_wheel_hold_ms_defaults_1000ms_normalizes_and_round_trips() {
        use tsl_render::force_wheel::{
            ForceWheelCastContext, ForceWheelState, RB_HOLD_ARM_THRESHOLD_DEFAULT_MS,
            RB_WHEEL_HOLD_PRESETS_MS, rb_hold_label, step_rb_hold_ms,
        };
        use tsl_render::gamepad::{PadFrame, button as pad_btn};

        let o = ClientOptions::default();
        assert_eq!(o.rb_wheel_hold_ms, RB_HOLD_ARM_THRESHOLD_DEFAULT_MS);
        assert_eq!(o.rb_wheel_hold_ms, 1000, "RB wheel hold delay must default to 1000 ms (1.00 s)");
        assert_eq!(o.entries().len(), 61, "vanilla SaveOptions entry count unchanged");
        assert_eq!(rb_hold_label(o.rb_wheel_hold_ms), "1.00s (Default)");

        // Round-trip every UI preset including 0.25 s (250 ms), 1.00 s (1000 ms), and 1.50 s (1500 ms).
        for &preset in &RB_WHEEL_HOLD_PRESETS_MS {
            let mut opt = ClientOptions::default();
            opt.rb_wheel_hold_ms = preset;
            let saved = opt.written("");
            assert!(saved.contains("[Redemption Options]"), "missing section: {saved}");
            assert!(
                saved.contains(&format!("{RB_WHEEL_HOLD_MS_KEY}={preset}")),
                "missing {RB_WHEEL_HOLD_MS_KEY}={preset}: {saved}"
            );
            let back = ClientOptions::from_ini(&saved);
            assert_eq!(back.rb_wheel_hold_ms, preset);
            assert_eq!(back, opt);
        }

        // Verify persisted 0.25 s and 1.50 s values drive live ForceWheelState hold thresholds cleanly.
        let ctx = ForceWheelCastContext::default();
        let rb = PadFrame { buttons: 1 << pad_btn::RIGHT_SHOULDER, ..PadFrame::default() };
        for (saved_ms, just_under_s, step_open_s) in [(250u32, 0.24f32, 0.01f32), (1500u32, 1.49f32, 0.01f32)] {
            let mut opt = ClientOptions::default();
            opt.rb_wheel_hold_ms = saved_ms;
            let loaded = ClientOptions::from_ini(&opt.written(""));
            assert_eq!(loaded.rb_wheel_hold_ms, saved_ms);

            let mut fw = ForceWheelState::new();
            fw.set_hold_threshold_ms(loaded.rb_wheel_hold_ms);
            fw.sync_known_powers(&[26, 35, 37, 28]);
            let mut rem = just_under_s;
            while rem > 0.0 {
                let dt = rem.min(0.20);
                let out = fw.step_pad(&rb, dt, &ctx);
                assert!(!fw.is_open() && !fw.is_visible());
                assert_eq!(out.time_scale, 1.0);
                assert!(out.sfx.is_empty());
                rem -= dt;
            }
            let opened = fw.step_pad(&rb, step_open_s, &ctx);
            assert!(fw.is_open(), "wheel must open at {saved_ms} ms threshold");
            assert!((opened.time_scale - tsl_render::force_wheel::FORCE_WHEEL_TIME_SCALE).abs() < 1e-5);
        }

        // Clamping and normalization on edge/invalid INI values (`50..=2000 ms`, default `1000 ms`).
        assert_eq!(ClientOptions::from_ini("[Redemption Options]\nRbWheelHoldMs=0\n").rb_wheel_hold_ms, 1000);
        assert_eq!(ClientOptions::from_ini("[Redemption Options]\nRbWheelHoldMs=-100\n").rb_wheel_hold_ms, 1000);
        assert_eq!(ClientOptions::from_ini("[Redemption Options]\nRbWheelHoldMs=20\n").rb_wheel_hold_ms, 50);
        assert_eq!(ClientOptions::from_ini("[Redemption Options]\nRbWheelHoldMs=450\n").rb_wheel_hold_ms, 450);
        assert_eq!(ClientOptions::from_ini("[Redemption Options]\nRbWheelHoldMs=5000\n").rb_wheel_hold_ms, 2000);

        // Preset stepping, Gameplay Default non-clobber, and full set_defaults() reset.
        assert_eq!(step_rb_hold_ms(1000, true), 1250);
        assert_eq!(step_rb_hold_ms(1000, false), 750);
        let mut reset = ClientOptions::from_ini("[Redemption Options]\nRbWheelHoldMs=250\n");
        assert_eq!(reset.rb_wheel_hold_ms, 250);
        reset.default_gameplay();
        assert_eq!(reset.rb_wheel_hold_ms, 250, "Gameplay default must not clobber Mods RB hold setting");
        reset.set_defaults();
        assert_eq!(reset.rb_wheel_hold_ms, 1000, "Full set_defaults must restore 1000 ms default");
    }

    #[test]
    fn floating_damage_numbers_defaults_on_and_persists_cleanly() {
        let mut opt = ClientOptions::default();
        assert!(opt.floating_damage_numbers);
        assert!(opt.floating_damage_numbers_enabled());
        assert!(opt.feedback_bit(feedback::FLOATING_NUMBERS));

        opt.set_floating_damage_numbers(false);
        assert!(!opt.floating_damage_numbers);
        assert!(!opt.floating_damage_numbers_enabled());
        assert!(!opt.feedback_bit(feedback::FLOATING_NUMBERS));

        let saved_off = opt.written("");
        assert!(saved_off.contains(&format!("{FLOATING_DAMAGE_NUMBERS_KEY}=0")));
        let back_off = ClientOptions::from_ini(&saved_off);
        assert!(!back_off.floating_damage_numbers_enabled());
        assert_eq!(back_off, opt);

        // Explicit [Redemption Options] key takes precedence and round-trips back to true.
        let mut back_on = ClientOptions::from_ini("[Redemption Options]\nFloatingDamageNumbers=1\n");
        assert!(back_on.floating_damage_numbers_enabled());
        back_on.set_feedback_bit(feedback::FLOATING_NUMBERS, false);
        assert!(!back_on.floating_damage_numbers_enabled());
        back_on.default_feedback();
        assert!(back_on.floating_damage_numbers_enabled());
    }
}

#[cfg(test)]
#[path = "client_options_tests.rs"]
mod more_tests;
