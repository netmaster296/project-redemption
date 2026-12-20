//! The conversation host's panels (dialog_host.rs `PanelHost`): what the standalone code's AddPanel, RemovePanel and the
//! manager's IsCached are answered with, for the panel (the computer camera dialog, one state:
//! `Dialog::camera_up`), the cinematic window and the three letterbox bars.

use super::*;
use tsl_render::area::Area;
use tsl_render::resources::{DEFAULT_TEXTURE_PACK, Resources};

/// A host over the install's GUI, a 101PER simulation and scene, the window as `--play` makes it for a conversation of the
/// kind (`computer`: the computer window, else the cinematic one, a camera dialog); None without the install.
fn with_host(computer: bool, f: impl FnOnce(&mut DialogHost<'_>)) -> Option<()> {
    let game = tsl_render::steam_install().filter(|g| g.join("chitin.key").is_file())?;
    let mut world = crate::gui::Gui::world(&game, None, 1280, 720).ok()?;
    let mut dialog = Dialog::new(&mut world).ok()?;
    dialog.detach(&mut world).ok()?;
    dialog.set_computer(&mut world, computer).ok()?;
    dialog.camera_dialog = !computer;
    dialog.attach(&mut world).ok()?;
    let mut res = Resources::new(&game, Some("101per"), DEFAULT_TEXTURE_PACK).ok()?;
    let area = Area::load(&mut res, "101per", true).ok()?;
    let mut scene = Scene::build(&mut res, &area, 0.0);
    let mut sim = PlaySim::new_with_client(&game, None, "101per", &scene, None, false).ok()?;
    let (player, tokens, mut panel, mut camera, mut cam_anim) = (Player::default(), TokenTable::new(), Panel::default(), ConversationCamera::default(), None);
    let mut host = DialogHost {
        sim: &mut sim,
        dialog: &mut dialog,
        world: &mut world,
        scene: &mut scene,
        play: None,
        player: &player,
        tokens: &tokens,
        tables: None,
        panel: &mut panel,
        subtitles: false,
        camera: &mut camera,
        cam_anim: &mut cam_anim,
        resources: None,
        calls: Vec::new(),
        holds: Vec::new(),
        lines: Vec::new(),
        err: None,
    };
    f(&mut host);
    Some(())
}

fn gui(panel_3c: u32) -> InGameDialog {
    InGameDialog { manager: MANAGER, panel_40: CINEMATIC, panel_44: COMPUTER, panel_3c, panel_48: PLACED_PANEL, ..Default::default() }
}

#[test]
fn the_placed_camera_panel_of_a_computer_conversation_has_one_state_for_the_manager_and_the_drawing() {
    let ran = with_host(true, |h| {
        let mut g = gui(COMPUTER);
        let terminal = h.dialog.panels();
        assert!(!h.panel_present(MANAGER, PLACED_PANEL), "before the panel is not in the manager");
        g.restore_dialog_panel(h);
        assert!(h.camera.effects.is_empty(), "with the panel not up does nothing: no DisableVideoEffect");
        h.add_panel(MANAGER, PLACED_PANEL, 0, 1);
        assert!(h.panel_present(MANAGER, PLACED_PANEL) && h.dialog.camera_up());
        assert_ne!(h.dialog.panels(), terminal, "the camera dialog is drawn in the terminal's place");
        assert!(h.lines.iter().any(|l| l.contains("computercam_p) up in the terminal's place")), "{:?}", h.lines);
        g.restore_dialog_panel(h);
        assert!(!h.panel_present(MANAGER, PLACED_PANEL) && !h.dialog.camera_up());
        assert_eq!(h.dialog.panels(), terminal, "the terminal is back");
        assert_eq!(h.camera.effects, vec![None], "DisableVideoEffect (the video effect is the viewer's script_video_effect)");
        g.restore_dialog_panel(h);
        assert_eq!(h.camera.effects, vec![None], "the panel is gone: the second does nothing");
        // holding the effect: the panel gives way and the effect stays on.
        h.add_panel(MANAGER, PLACED_PANEL, 0, 1);
        g.effect_held = 1;
        g.restore_dialog_panel(h);
        assert!(!h.panel_present(MANAGER, PLACED_PANEL));
        assert_eq!(h.camera.effects, vec![None], "a held effect is left on");
        // CloseDialog's RemovePanel takes it down as well.
        h.add_panel(MANAGER, PLACED_PANEL, 0, 1);
        h.remove_panel(MANAGER, PLACED_PANEL);
        assert!(!h.dialog.camera_up());
        assert_eq!(h.dialog.panels(), terminal);
    });
    assert!(ran.is_some() || tsl_render::steam_install().is_none(), "the host could not be made over the install");
}

#[test]
fn a_cinematic_conversation_has_no_placed_camera_panel_and_its_window_and_bars_come_in_by_add_panel() {
    let ran = with_host(false, |h| {
        let mut g = gui(CINEMATIC);
        assert!(!h.panel_present(MANAGER, CINEMATIC), "the window is not in the manager until adds it");
        for bar in BARS {
            assert!(!h.panel_present(MANAGER, bar));
        }
        h.add_panel(MANAGER, BARS[0], 0, 1);
        assert!(h.panel_present(MANAGER, BARS[0]) && !h.panel_present(MANAGER, BARS[1]) && !h.panel_present(MANAGER, BARS[2]));
        h.add_panel(MANAGER, BARS[1], 0, 1);
        h.add_panel(MANAGER, BARS[2], 0, 1);
        h.add_panel(MANAGER, CINEMATIC, 0, 1);
        assert!(h.panel_present(MANAGER, CINEMATIC) && BARS.iter().all(|&b| h.panel_present(MANAGER, b)));
        h.add_panel(MANAGER, PLACED_PANEL, 0, 1);
        assert!(!h.panel_present(MANAGER, PLACED_PANEL) && !h.dialog.camera_up());
        assert!(h.calls.iter().any(|c| c.contains("AddPanel 0x48")), "{:?}", h.calls);
        g.restore_dialog_panel(h);
        assert!(h.camera.effects.is_empty(), "no panel up: nothing to give way, no DisableVideoEffect");
    });
    assert!(ran.is_some() || tsl_render::steam_install().is_none(), "the host could not be made over the install");
}
