//! CClientOptions' additions for the advanced screens: the Advanced Sound default
//! the ini keys the Resolution, Advanced Sound and Key Mapping screens read, and the
//! [Keymapping] lines.

use super::*;

/// : return value at the sound engine's version, 3 at most (the `< 4` test), Force Software off
/// SetDefaultOptions does not call it.
#[test]
fn the_advanced_sound_default_is() {
    let mut o = ClientOptions { eax: 9, force_software: 1, caps: Capabilities { eax: 2, ..Capabilities::default() }, ..ClientOptions::default() };
    o.default_advanced_sound();
    assert_eq!((o.eax, o.force_software), (2, 0));
    o.caps.eax = 7;
    o.default_advanced_sound();
    assert_eq!(o.eax, 3);
    o.eax = 1;
    o.force_software = 1;
    o.set_defaults();
    assert_eq!((o.eax, o.force_software), (1, 1));
}

#[test]
fn the_ini_keys_of_the_advanced_screens_are_read() {
    let o = ClientOptions::from_ini("[Sound Options]\nEAX=2\nForce Software=1\n[Graphics Options]\nWidth=1920\nHeight=1080\nRefreshRate=144\n[Keymapping]\nAction280A=73\nAction200=9\n[Game Options]\nDifficulty Level=2\n");
    assert_eq!((o.eax, o.force_software), (2, 1));
    assert_eq!((o.display.width, o.display.height, o.display.refresh), (1920, 1080, 144));
    assert_eq!(o.keymapping, [("Action280A".to_string(), 73), ("Action200".to_string(), 9)]);
    assert_eq!(o.difficulty, 2);
    // Without the keys: the ini lacks them, the defaults stay (1280 x 720 @ 60, no mapping).
    let d = ClientOptions::from_ini("");
    assert_eq!((d.display.width, d.display.height, d.display.refresh, d.keymapping.len()), (1280, 720, 60, 0));
}

/// AurQueryAntiAliasingMode asks for 2, 4, 6 and 8 only.
#[test]
fn the_capabilities_answer_the_four_modes() {
    let c = Capabilities { anti_aliasing: [true, false, true, false], ..Capabilities::default() };
    assert!(c.anti_aliasing_mode(2) && !c.anti_aliasing_mode(4) && c.anti_aliasing_mode(6) && !c.anti_aliasing_mode(8));
    assert!(!c.anti_aliasing_mode(0) && !c.anti_aliasing_mode(3) && !c.anti_aliasing_mode(10));
}

/// The Key Mapping screen's lines go into [Keymapping] like WriteIniEntry's others: a new key at the
/// head of its section, an existing one replaced.
#[test]
fn keymapping_lines_are_written_like_any_other_key() {
    let text = "[Keymapping]\r\nAction280A=73\r\n[Other]\r\nKeep=me\r\n";
    let out = write_entry(&write_entry(text, KEYMAPPING, "Action280A", "67"), KEYMAPPING, "Action201", "20");
    assert_eq!(out, "[Keymapping]\r\nAction201=20\r\nAction280A=67\r\n[Other]\r\nKeep=me\r\n");
}

/// LoadOptions makes its setters' calls in its own order (Auto Level Up NPCs, Use Small Fonts
/// Shadows, Grass, Frame Buffer, V-Sync, then the volumes): the defaults' own call first.
#[test]
fn load_options_makes_the_setters_calls_in_order() {
    use crate::options_effects::Effect;
    let mut fx = Fx::up();
    let text = "[Graphics Options]\nShadows=0\nGrass=1\nFrame Buffer=1\nV-Sync=0\n[Game Options]\nUse Small Fonts=1\nAuto Level Up NPCs=1\nKeyboard Camera DPS=300\n[Sound Options]\nMusic Volume=50\n";
    let o = ClientOptions::load_with(text, false, &mut fx);
    assert_eq!(
        fx.effects,
        [
            Effect::UpdateAllFonts,
            Effect::PartyLevelUp,
            Effect::UpdateAllFonts,
            Effect::Shadows(false),
            Effect::SoftShadows(false),
            Effect::Grass(true),
            Effect::FrameBuffer(true),
            Effect::VSync(false),
            Effect::Music(0.5),
            Effect::Voice(0.85),
            Effect::SoundEffects(0.85),
        ]
    );
    assert!(o.game_bit(game::AUTO_LEVEL_UP) && o.feedback_bit(feedback::SMALL_FONTS) && o.font_size == 1);
    assert_eq!((o.shadows, o.grass, o.frame_buffer, o.vsync, o.camera[0]), (0, 1, 1, 0, 300.0));
    // The same read before the engine is up makes only the renderer's calls.
    let mut bare = Fx::bare();
    ClientOptions::load_with(text, true, &mut bare);
    assert!(bare.effects.iter().all(|e| !matches!(e, Effect::UpdateAllFonts | Effect::PartyLevelUp | Effect::Music(_) | Effect::Voice(_) | Effect::SoundEffects(_))));
}

/// The camera numbers' override stays at its static -1.0, so the getters answer the stored floats.
#[test]
fn the_camera_getters_answer_the_stored_numbers() {
    let mut o = ClientOptions::default();
    assert_eq!((o.camera_number(0), o.camera_number(1), o.camera_number(2)), (200.0, 500.0, 2000.0));
    o.set_camera_number(1, 640.0);
    assert_eq!(o.camera_number(1), 640.0);
    assert_eq!(o.extra().overrides, [-1.0; 3]);
}

/// calls (the font update, with a GUI manager);.. the screenshot byte.
#[test]
fn the_feedback_default_updates_the_fonts() {
    use crate::options_effects::Effect;
    let mut o = ClientOptions::default();
    let mut fx = Fx::up();
    o.default_feedback_with(&mut fx);
    assert_eq!(fx.effects, [Effect::UpdateAllFonts]);
    assert_eq!(o.font_size, 2);
}

/// InitializeClientOptions: EnableHardwareMouse missing turns the hardware cursor on and writes the
/// key; 0 leaves the software cursor (mouse mode 1); the mode is the argument of (1 = software).
#[test]
fn the_hardware_cursor_follows_the_ini() {
    use crate::options_effects::Effect;
    let mut o = ClientOptions::default();
    let mut fx = Fx::up();
    let written = o.initialize("", &mut fx);
    assert_eq!(fx.effects, [Effect::MouseMode(false)]);
    assert!(o.flags & 2 != 0);
    assert!(written.contains(&("Graphics Options".to_string(), "EnableHardwareMouse".to_string(), "1".to_string())));
    let mut o = ClientOptions::default();
    let mut fx = Fx::up();
    let written = o.initialize("[Graphics Options]\nEnableHardwareMouse=0\n", &mut fx);
    assert_eq!(fx.effects, [Effect::MouseMode(true)]);
    assert!(o.flags & 2 == 0 && written.iter().all(|w| w.1 != "EnableHardwareMouse"));
}

#[test]
fn set_default_options_clears_the_screenshot_byte_and_the_movies() {
    let mut o = ClientOptions { screenshot: 1, movies_shown: [0xff; 11], cheats: 5, ..ClientOptions::default() };
    o.set_defaults();
    assert_eq!((o.screenshot, o.movies_shown, o.cheats), (0, [0; 11], 0));
}
