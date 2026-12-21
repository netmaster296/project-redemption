use super::*;
use crate::client_options::Capabilities;
use crate::display::Mode;
use tsl_gui::snapshot::Class;

const INI: &str = "[Sound Options]\nEAX=1\nForce Software=0\n[Graphics Options]\nBrightness=57\nShadows=1\nSoft Shadows=0\nAnti Aliasing=4\nTexture Quality=2\nAnisotropy=4\nFrame Buffer=1\nV-Sync=1\nWidth=1280\nHeight=720\nRefreshRate=60\n[Keymapping]\nAction200=73\nAction201=69\nAction280A=73\nAction280B=69\n[Other]\nKeep=me\n";

fn world() -> Option<MemWorld<ResHost>> {
    let game = tsl_render::steam_install()?;
    Some(crate::gui::Gui::world(&game, None, 1280, 720).expect("the GUI's world"))
}

fn ctl(o: &MainOptions, tag: &str) -> u32 {
    o.controls().iter().find(|c| c.0 == tag).map(|c| c.2).unwrap_or_else(|| panic!("no {tag} on the screen up"))
}

fn click(w: &mut MemWorld<ResHost>, o: &mut MainOptions, tag: &str) {
    let c = ctl(o, tag);
    o.clicked(w, c).expect(tag);
}

fn text(w: &mut MemWorld<ResHost>, o: &MainOptions, tag: &str) -> String {
    crate::gui_menu::text_of(w, Class::Button, ctl(o, tag))
}

fn talk(w: &MemWorld<ResHost>, strref: u32) -> String {
    String::from_utf8_lossy(&w.host.talk(strref)).into_owned()
}

fn up(w: &mut MemWorld<ResHost>, ini: Option<&std::path::Path>, caps: Capabilities) -> MainOptions {
    let mut options = ClientOptions::from_ini(INI);
    options.caps = caps;
    let mut o = MainOptions::new(options, ini.map(std::path::Path::to_path_buf));
    o.open(w).expect("open");
    o
}

fn temp_ini(name: &str) -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!("tsl-optionsrest-{name}.ini"));
    std::fs::write(&p, INI).expect("write the temp ini");
    p
}

#[test]
fn advanced_graphics_steps_and_applies_its_values() {
    let Some(mut w) = world() else { return };
    // Every mode supported: from the ini's 4, right goes 6, 8 and stays at 8; left goes 6, 4.
    let mut o = up(&mut w, None, Capabilities { anti_aliasing: [true; 4], ..Capabilities::default() });
    click(&mut w, &mut o, "BTN_GRAPHICS");
    click(&mut w, &mut o, "BTN_ADVANCED");
    assert_eq!(o.depth(), 3);
    assert_eq!(text(&mut w, &o, "BTN_ANTIALIAS"), talk(&w, 0xbe65));
    for (tag, strref) in [("BTN_ANTIALIASRIGHT", 0xbe68), ("BTN_ANTIALIASRIGHT", 0xbe69), ("BTN_ANTIALIASRIGHT", 0xbe69), ("BTN_ANTIALIASLEFT", 0xbe68), ("BTN_ANTIALIASLEFT", 0xbe65)] {
        click(&mut w, &mut o, tag);
        assert_eq!(text(&mut w, &o, "BTN_ANTIALIAS"), talk(&w, strref), "after {tag}");
    }
    // Texture quality 2 -> 1 (texpacks.2da's StrrefName 48618 is "64MB_32BIT").
    click(&mut w, &mut o, "BTN_TEXQUALLEFT");
    assert_eq!(text(&mut w, &o, "BTN_TEXQUAL"), talk(&w, 48618));
    // Anisotropy 4: right doubles to 8 (0xbf6d); left halves 8 -> 4 -> 2 -> 1, then stays at 1 (0xbf6a).
    click(&mut w, &mut o, "BTN_ANISOTROPYRIGHT");
    assert_eq!(text(&mut w, &o, "BTN_ANISOTROPY"), talk(&w, 0xbf6d));
    for _ in 0..4 {
        click(&mut w, &mut o, "BTN_ANISOTROPYLEFT");
    }
    assert_eq!(text(&mut w, &o, "BTN_ANISOTROPY"), talk(&w, 0xbf6a));
    click(&mut w, &mut o, "CB_SOFTSHADOWS");
    click(&mut w, &mut o, "BTN_BACK");
    assert_eq!(o.depth(), 2);
    let op = &o.options;
    // Soft shadows on puts shadows on; the AA is back at 4.
    assert_eq!((op.anti_aliasing, op.texture_quality, op.anisotropy, op.soft_shadows, op.shadows), (4, 1, 1, 1, 1));
    assert!(o.take_log().iter().any(|l| l.contains("ReInitAurora")));

    // Cancel: nothing of the screen reaches the options, and no restart.
    click(&mut w, &mut o, "BTN_ADVANCED");
    click(&mut w, &mut o, "BTN_ANTIALIASRIGHT");
    click(&mut w, &mut o, "BTN_CANCEL");
    assert_eq!(o.options.anti_aliasing, 4);
    assert!(!o.take_log().iter().any(|l| l.contains("ReInitAurora")));

    // Default: 4 sample AA, 4x anisotropy, texture quality 2, v-sync, soft shadows.
    click(&mut w, &mut o, "BTN_ADVANCED");
    click(&mut w, &mut o, "BTN_DEFAULT");
    click(&mut w, &mut o, "BTN_BACK");
    let op = &o.options;
    assert_eq!((op.anti_aliasing, op.anisotropy, op.texture_quality, op.vsync, op.soft_shadows, op.frame_buffer), (4, 4, 2, 1, 1, 1));
}

/// A mode the renderer lacks is stepped over: only 8 supported, 0 -> 8, left -> 0.
#[test]
fn advanced_graphics_skips_unsupported_anti_aliasing_modes() {
    let Some(mut w) = world() else { return };
    let mut o = up(&mut w, None, Capabilities { anti_aliasing: [false, false, false, true], ..Capabilities::default() });
    o.options.anti_aliasing = 0;
    click(&mut w, &mut o, "BTN_GRAPHICS");
    click(&mut w, &mut o, "BTN_ADVANCED");
    click(&mut w, &mut o, "BTN_ANTIALIASRIGHT");
    click(&mut w, &mut o, "BTN_BACK");
    assert_eq!(o.options.anti_aliasing, 8);
    click(&mut w, &mut o, "BTN_ADVANCED");
    click(&mut w, &mut o, "BTN_ANTIALIASLEFT");
    click(&mut w, &mut o, "BTN_BACK");
    assert_eq!(o.options.anti_aliasing, 0);
}

/// The Advanced Sound screen over the Sound screen. The game's Sound screen has no Advanced button: its constructor
/// never loads optsound_p.gui's BTN_ADVANCED, so the screen is put up by hand.
fn advanced_sound(w: &mut MemWorld<ResHost>, o: &mut MainOptions) {
    assert!(!o.controls().iter().any(|c| c.0 == "BTN_ADVANCED"), "the Sound screen has no Advanced button");
    o.push(w, Kind::SoundAdvanced).expect("the Advanced Sound screen");
}

/// The return value stepper to the engine's ceiling, Force Software, Default, and the ini's "return value" and
/// "Force Software" written on a change only.
#[test]
fn advanced_sound_writes_its_keys_on_a_change() {
    let Some(mut w) = world() else { return };
    let ini = temp_ini("sound");
    let mut o = up(&mut w, Some(&ini), Capabilities { eax: 2, ..Capabilities::default() });
    click(&mut w, &mut o, "BTN_SOUND");
    advanced_sound(&mut w, &mut o);
    // From 1: right to 2 (the ceiling), another right does nothing; the text is 0xbe6c.
    click(&mut w, &mut o, "BTN_EAXRIGHT");
    click(&mut w, &mut o, "BTN_EAXRIGHT");
    assert_eq!(text(&mut w, &o, "BTN_EAX"), talk(&w, 0xbe6c));
    click(&mut w, &mut o, "BTN_BACK");
    assert_eq!(o.options.eax, 2);
    let file = std::fs::read_to_string(&ini).unwrap();
    assert!(file.contains("EAX=2") && file.contains("Force Software=0"), "{file}");
    // Cancel after a change leaves the options and the file.
    advanced_sound(&mut w, &mut o);
    click(&mut w, &mut o, "BTN_EAXLEFT");
    click(&mut w, &mut o, "BTN_CANCEL");
    assert_eq!(o.options.eax, 2);
    assert!(std::fs::read_to_string(&ini).unwrap().contains("EAX=2"));
    // Force Software on: the level stays, the file has it.
    advanced_sound(&mut w, &mut o);
    click(&mut w, &mut o, "CB_FORCESOFTWARE");
    click(&mut w, &mut o, "BTN_BACK");
    assert_eq!((o.options.force_software, o.options.eax), (1, 2));
    assert!(std::fs::read_to_string(&ini).unwrap().contains("Force Software=1"));
    // Off again: sets the level to 0 when the box turns off.
    advanced_sound(&mut w, &mut o);
    click(&mut w, &mut o, "CB_FORCESOFTWARE");
    click(&mut w, &mut o, "BTN_BACK");
    assert_eq!((o.options.force_software, o.options.eax), (0, 0));
    // Default: return value at min(engine, 3) = 2, software off.
    advanced_sound(&mut w, &mut o);
    click(&mut w, &mut o, "BTN_DEFAULT");
    click(&mut w, &mut o, "BTN_BACK");
    assert_eq!((o.options.force_software, o.options.eax), (0, 2));
    let _ = std::fs::remove_file(&ini);
}

/// The Resolution screen over given modes: the list as the constructor filters it, a pick written to
/// the ini, the display changed and the screens built again.
#[test]
fn resolution_lists_picks_and_writes_the_ini() {
    let Some(mut w) = world() else { return };
    let ini = temp_ini("resolution");
    let mut options = ClientOptions::from_ini(INI);
    let m = |width, height, frequency| Mode { width, height, bits: 32, frequency };
    options.modes = Some((vec![m(800, 600, 60), m(1280, 720, 60), m(1920, 1080, 59), m(1920, 1080, 144), m(1920, 1080, 0)], (1920, 1080)));
    let mut o = MainOptions::new(options, Some(ini.clone()));
    o.open(&mut w).unwrap();
    click(&mut w, &mut o, "BTN_GRAPHICS");
    click(&mut w, &mut o, "BTN_RESOLUTION");
    assert_eq!(o.depth(), 3);
    let rows: Vec<String> = (0..3).map(|i| text(&mut w, &o, &format!("ROW{i}"))).collect();
    assert_eq!(rows, ["1280 x 720 @ 60 Hz", "1920 x 1080 @ 144 Hz", "1920 x 1080"]);
    assert!(o.controls().iter().all(|c| c.0 != "ROW3"));
    // The second row: 1920 x 1080 @ 144, EnumDisplaySettings index 3.
    click(&mut w, &mut o, "ROW1");
    assert_eq!(o.options.display, crate::client_options::Display { width: 1920, height: 1080, refresh: 144, bits: 32, mode: 3 });
    let file = std::fs::read_to_string(&ini).unwrap();
    assert!(file.contains("Width=1920") && file.contains("Height=1080") && file.contains("RefreshRate=144"), "{file}");
    // Resolution, Graphics and the options screen away, the options screen and Graphics added again.
    assert_eq!(o.depth(), 2);
    assert!(o.controls().iter().any(|c| c.0 == "BTN_RESOLUTION"));
    // Opened again, the constructor selects the last row that is the current mode: "1920 x 1080"
    // (index 4: a mode without a rate is current by its size alone), after "1920 x 1080 @ 144 Hz"; OK takes it.
    click(&mut w, &mut o, "BTN_RESOLUTION");
    click(&mut w, &mut o, "BTN_OK");
    assert_eq!((o.options.display.mode, o.options.display.refresh), (4, 0));
    // Cancel leaves everything.
    click(&mut w, &mut o, "BTN_RESOLUTION");
    click(&mut w, &mut o, "BTN_CANCEL");
    assert_eq!((o.depth(), o.options.display.width), (3 - 1, 1920));
    let _ = std::fs::remove_file(&ini);
}

/// Key mapping: the page's first row by SortPos, a click waits for a key, a key bindablekeys.2da
/// refuses keeps the wait going, a bindable one ends it, Escape ends it, Accept writes the
/// [Keymapping] line.
#[test]
fn key_mapping_rebinds_and_writes_the_ini() {
    let Some(mut w) = world() else { return };
    let ini = temp_ini("keymap");
    let mut o = up(&mut w, Some(&ini), Capabilities::default());
    click(&mut w, &mut o, "BTN_GAMEPLAY");
    click(&mut w, &mut o, "BTN_KEYMAP");
    // Page 0 by SortPos: keymap.2da's action280a (SortPos 10, ActionStrRef 48979) is first.
    assert_eq!(text(&mut w, &o, "ROW0"), talk(&w, 48979));
    click(&mut w, &mut o, "ROW0");
    // Return is not bindable (key0, Bindable 0): the wait goes on. Q (key61, code 67) is.
    assert!(o.key(&mut w, "KEYBOARD_RETURN").unwrap());
    assert!(o.key(&mut w, "KEYBOARD_Q").unwrap());
    assert!(!o.key(&mut w, "KEYBOARD_Q").unwrap(), "the wait is over");
    click(&mut w, &mut o, "ROW0");
    assert!(o.key(&mut w, "KEYBOARD_ESC").unwrap());
    assert!(!o.key(&mut w, "KEYBOARD_X").unwrap(), "Escape ended the wait");
    click(&mut w, &mut o, "BTN_Accept");
    let file = std::fs::read_to_string(&ini).unwrap();
    assert!(file.contains("Action280A=67"), "{file}");
    assert_eq!(o.depth(), 2);
    // Cancel writes nothing: a second visit, a rebinding, Cancel.
    click(&mut w, &mut o, "BTN_KEYMAP");
    click(&mut w, &mut o, "ROW0");
    assert!(o.key(&mut w, "KEYBOARD_P").unwrap());
    click(&mut w, &mut o, "BTN_Cancel");
    assert!(std::fs::read_to_string(&ini).unwrap().contains("Action280A=67"));
    let _ = std::fs::remove_file(&ini);
}

/// Close on the options screen writes the options to the ini and ends the screen; a section's Default
/// button changes only its values.
#[test]
fn closing_the_main_options_writes_the_ini() {
    let Some(mut w) = world() else { return };
    let ini = temp_ini("close");
    let mut o = up(&mut w, Some(&ini), Capabilities::default());
    click(&mut w, &mut o, "BTN_SOUND");
    o.input(&mut w, 0x2a).unwrap();
    assert_eq!(o.options.music, 0x55);
    click(&mut w, &mut o, "BTN_BACK");
    assert!(o.is_open());
    click(&mut w, &mut o, "BTN_BACK");
    assert!(!o.is_open());
    let file = std::fs::read_to_string(&ini).unwrap();
    assert!(file.contains("Music Volume=85") && file.contains("Keep=me"), "{file}");
    let _ = std::fs::remove_file(&ini);
}

/// The main options menu's buttons pulse ( loop over the section buttons: SetPulsingAlpha(1, 1, 0)
/// on the highlight border's parameters: flag bits 2 and 3 set, bit 4 clear).
#[test]
fn the_main_options_buttons_pulse() {
    let Some(mut w) = world() else { return };
    let o = up(&mut w, None, Capabilities::default());
    for tag in ["BTN_GAMEPLAY", "BTN_FEEDBACK", "BTN_AUTOPAUSE", "BTN_GRAPHICS", "BTN_SOUND", "BTN_MODS"] {
        let params = ctl(&o, tag) + tsl_gui::obj::button::HILIGHT + tsl_gui::obj::border::PARAMS;
        assert_eq!(w.r32(params + 0x20).unwrap() & 0x1c, 0x0c, "{tag}");
    }
    // Back does not.
    let params = ctl(&o, "BTN_BACK") + tsl_gui::obj::button::HILIGHT + tsl_gui::obj::border::PARAMS;
    assert_eq!(w.r32(params + 0x20).unwrap() & 0x1c, 0);
}

/// The Graphics screen's gamma slider is highlighted while the mouse is on it
#[test]
fn the_gamma_slider_is_highlighted_under_the_mouse() {
    let Some(mut w) = world() else { return };
    let mut o = up(&mut w, None, Capabilities::default());
    click(&mut w, &mut o, "BTN_GRAPHICS");
    let slider = ctl(&o, "SLI_GAMMA");
    let hover = w.manager + tsl_gui::obj::manager::HOVER;
    w.w32(hover, slider).unwrap();
    o.frame(&mut w).unwrap();
    assert_eq!(w.r32(slider + 0x1bc).unwrap() & 1, 1);
    w.w32(hover, 0).unwrap();
    o.frame(&mut w).unwrap();
    assert_eq!(w.r32(slider + 0x1bc).unwrap() & 1, 0);
}

/// Main Menu -> Options -> Mods opens the circle-with-X checkbox screen, toggles Redeemed Combat,
/// keeps TSLRCM synced to detected status, and persists `[Mods] RedeemedCombat` to the ini.
#[test]
fn mods_screen_toggles_redeemed_combat_and_persists() {
    let Some(mut w) = world() else { return };
    let ini = temp_ini("mods");
    let mods_ini = std::env::temp_dir().join("tsl-optionsrest-user-mods.ini");
    let _ = std::fs::remove_file(&mods_ini);
    // Isolate user mods.ini so tests never touch %LOCALAPPDATA%.
    unsafe { std::env::set_var("REDEMPTION_MODS_INI", &mods_ini) };
    let mut options = ClientOptions::from_ini(INI);
    options.redeemed_combat = false;
    options.redeemed_pack_available = true;
    options.tslrcm_detected = true;
    let mut o = MainOptions::new(options, Some(ini.clone()));
    o.open(&mut w).expect("open");
    assert_eq!(text(&mut w, &o, "BTN_MODS"), "Mods");
    click(&mut w, &mut o, "BTN_MODS");
    assert_eq!(o.depth(), 2);
    assert_eq!(crate::gui_menu::text_of(&mut w, Class::Label, ctl(&o, "LBL_TITLE")), "Mods Options");
    assert_eq!(text(&mut w, &o, "CB_REDEEMED"), "Redeemed Combat");
    let cb_redeemed = ctl(&o, "CB_REDEEMED");
    let cb_tslrcm = ctl(&o, "CB_TSLRCM");
    // Authentic CSWGuiOptionsCheckbox vtable (circle-with-X art).
    assert_ne!(w.r32(cb_redeemed).unwrap(), tsl_gui::funcs::controls::TOGGLE_VTABLE);
    assert_eq!(w.r32(cb_redeemed + tsl_gui::obj::button::TOGGLE_FLAGS).unwrap() & 1, 0);
    assert_eq!(w.r32(cb_tslrcm + tsl_gui::obj::button::TOGGLE_FLAGS).unwrap() & 1, 1);

    // Toggle Redeemed Combat ON -> checkbox filled with X, persisted as RedeemedCombat=1.
    click(&mut w, &mut o, "CB_REDEEMED");
    assert!(o.options.redeemed_combat);
    assert_eq!(w.r32(cb_redeemed + tsl_gui::obj::button::TOGGLE_FLAGS).unwrap() & 1, 1);
    let saved = std::fs::read_to_string(&ini).unwrap();
    assert!(saved.contains("RedeemedCombat=1"), "{saved}");

    // Clicking TSLRCM keeps it synced to detected status rather than toggling off.
    click(&mut w, &mut o, "CB_TSLRCM");
    assert_eq!(w.r32(cb_tslrcm + tsl_gui::obj::button::TOGGLE_FLAGS).unwrap() & 1, 1);

    // Toggle Redeemed Combat OFF -> checkbox cleared, persisted as RedeemedCombat=0.
    click(&mut w, &mut o, "CB_REDEEMED");
    assert!(!o.options.redeemed_combat);
    assert_eq!(w.r32(cb_redeemed + tsl_gui::obj::button::TOGGLE_FLAGS).unwrap() & 1, 0);
    let saved = std::fs::read_to_string(&ini).unwrap();
    assert!(saved.contains("RedeemedCombat=0"), "{saved}");

    // Default restores Redeemed Combat ON when a pack is available.
    click(&mut w, &mut o, "BTN_DEFAULT");
    assert!(o.options.redeemed_combat);
    assert_eq!(w.r32(cb_redeemed + tsl_gui::obj::button::TOGGLE_FLAGS).unwrap() & 1, 1);

    click(&mut w, &mut o, "BTN_BACK");
    assert_eq!(o.depth(), 1);
    let _ = std::fs::remove_file(&ini);
    let _ = std::fs::remove_file(&mods_ini);
    unsafe { std::env::remove_var("REDEMPTION_MODS_INI") };
}

#[test]
fn mods_screen_blocks_false_toggle_when_pack_is_missing() {
    let Some(mut w) = world() else { return };
    let ini = temp_ini("mods-nopack");
    let mods_ini = std::env::temp_dir().join("tsl-optionsrest-user-mods-nopack.ini");
    let _ = std::fs::remove_file(&mods_ini);
    unsafe { std::env::set_var("REDEMPTION_MODS_INI", &mods_ini) };
    let mut options = ClientOptions::from_ini(INI);
    options.redeemed_combat = false;
    options.redeemed_pack_available = false;
    let mut o = MainOptions::new(options, Some(ini.clone()));
    o.open(&mut w).expect("open");
    click(&mut w, &mut o, "BTN_MODS");
    let cb_redeemed = ctl(&o, "CB_REDEEMED");
    assert_eq!(w.r32(cb_redeemed + tsl_gui::obj::button::TOGGLE_FLAGS).unwrap() & 1, 0);

    // Clicking Redeemed Combat without a pack must NOT flip ON or persist RedeemedCombat=1.
    click(&mut w, &mut o, "CB_REDEEMED");
    assert!(!o.options.redeemed_combat);
    assert_eq!(w.r32(cb_redeemed + tsl_gui::obj::button::TOGGLE_FLAGS).unwrap() & 1, 0);
    let saved = std::fs::read_to_string(&ini).unwrap();
    assert!(!saved.contains("RedeemedCombat=1"), "{saved}");

    let _ = std::fs::remove_file(&ini);
    let _ = std::fs::remove_file(&mods_ini);
    unsafe { std::env::remove_var("REDEMPTION_MODS_INI") };
}
