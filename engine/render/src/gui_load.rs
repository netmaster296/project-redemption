//! The load screen standalone (`redemption --gui load [--module NAME]`): CSWGuiLoadScreen's
//! constructor over loadscreen_p.gui, the module's picture as the panel's
//! background (CSWGuiLoadScreen::SetImage, : loadscreens.2da's bmpresref for the
//! module) and a hint in LBL_HINT.
//!
//! The constructor also gives a full-window label a fill image named after the resolution
//! ("800x600load" and so on, which no install has) and draws it in a black viewport under the
//! panel: that draws black, as the window is cleared here. The bar's
//! progress is the loader's; here it is set to 40%.

use tsl_gui::mem::MemWorld;
use tsl_gui::obj::panel;
use tsl_gui::snapshot::Class;
use tsl_gui::world::{Mem, Res, World};

use crate::gui::{Controls, ResHost};
use crate::gui_dialog::{self, Player, StandaloneTokens};

const F_ADD_PANEL: u32 = 0x0041_0530;
const F_SET_BACKGROUND: u32 = 0x0040_f390;
const F_PROGRESS_SET_MAX: u32 = 0x0041_bcb0;
const F_PROGRESS_SET_CUR: u32 = 0x0041_bcf0;
const F_SET_TEXT: u32 = 0x0041_6e30;
/// CSWGuiLabel's text parameters.
const LABEL_PARAMS: u32 = 0xf0;

/// The picture the module's loading screen shows (SetImage's resref).
pub fn picture_of(host: &ResHost, module: &str) -> Option<String> {
    picture(host, module)
}

/// The picture loadscreens.2da gives `module` (its row of that name), else the default row's.
fn picture(host: &ResHost, module: &str) -> Option<String> {
    let data = host.res.read("loadscreens", "2da").ok().flatten()?;
    let t = tsl_formats::twoda::TwoDA::parse(&data).ok()?;
    let row = |label: &str| t.row_labels.iter().position(|l| l.eq_ignore_ascii_case(label));
    let r = row(module).or_else(|| row("default"))?;
    t.get(r, "bmpresref").filter(|v| *v != "****").map(str::to_ascii_lowercase)
}

/// The first gameplay hint (loadscreenhints.2da) as shows it.
fn hint(host: &mut ResHost) -> Vec<u8> {
    let strref = host
        .res
        .read("loadscreenhints", "2da")
        .ok()
        .flatten()
        .and_then(|d| tsl_formats::twoda::TwoDA::parse(&d).ok())
        .and_then(|t| t.get(0, "gameplayhint").and_then(|v| v.parse::<u32>().ok()));
    let Some(strref) = strref else { return Vec::new() };
    let table = gui_dialog::token_table(host);
    let player = Player::default();
    let talk = |s: u32| host.talk(s);
    let mut tokens = StandaloneTokens { player: &player, table: &table, tlk: &talk };
    gui_dialog::substitute(&host.talk(strref), &mut tokens)
}

/// The control the bar is, in `build`'s controls.
pub const BAR: usize = 0;
/// The loading/continue status label (`LBL_LOADING`), in `build`'s controls.
pub const LOADING_LABEL: usize = 3;
/// Prompt displayed on `LBL_LOADING` once loading reaches 100% and awaits player confirmation.
pub const CONTINUE_PROMPT: &[u8] = b"Press A / Space / Click to Continue";

/// ShowLoadScreen's panel: the constructor's panel with the module's picture
/// (SetImage), LBL_LOADING's string from `show` (CSWGuiTextParams::SetStrRef, "Loading" or
/// "Saving") and the bar at `value`.
pub fn build_with(w: &mut MemWorld<ResHost>, module: &str, show: Option<crate::loadbar::Show>, value: i32) -> Res<(Vec<u32>, Controls)> {
    let m = w.manager;
    let p = w.new_panel()?;
    w.start_load(p, "loadscreen_p", 1, 1)?;
    w.wbits(p + panel::FLAGS, 1, 1)?;
    let mut controls = Vec::new();
    for (tag, class) in [("PB_PROGRESS", Class::Progress), ("LBL_HINT", Class::Label), ("LBL_LOGO", Class::Label), ("LBL_LOADING", Class::Label)] {
        let c = w.new_control(class)?;
        w.load_control(p, c, tag, 1, 1)?;
        controls.push((tag.to_string(), class, c));
    }
    w.stop_load(p)?;
    let bar = controls[0].2;
    w.tcall(F_PROGRESS_SET_CUR, bar, &[0])?;
    w.wbits(p + panel::FLAGS, 0x30, 0)?;
    if let Some(name) = picture(&w.host, module)
        && w.host.texture_exists(&name)
    {
        let r = w.scratch(16)?;
        w.write(r, &tsl_gui::funcs::draw::resref_of(name.as_bytes()))?;
        w.tcall(F_SET_BACKGROUND, p, &[r])?;
    }
    let text = hint(&mut w.host);
    let s = w.scratch(8)?;
    w.exo_init(s, &text)?;
    w.tcall(F_SET_TEXT, controls[1].2 + LABEL_PARAMS, &[s])?;
    w.tcall(F_PROGRESS_SET_MAX, bar, &[100])?;
    w.tcall(F_PROGRESS_SET_CUR, bar, &[value as u32])?;
    if let Some(show) = show {
        let text = w.host.talk(show.label());
        let s = w.scratch(8)?;
        w.exo_init(s, &text)?;
        w.tcall(F_SET_TEXT, controls[3].2 + LABEL_PARAMS, &[s])?;
    }
    w.tcall(F_ADD_PANEL, m, &[p, 2, 0])?;
    w.reset_scratch();
    Ok((vec![p], controls))
}

/// The hint LBL_HINT shows.
#[cfg_attr(not(test), allow(dead_code))]
pub fn hint_text(w: &mut MemWorld<ResHost>, controls: &Controls) -> Res<Vec<u8>> {
    match controls.iter().find(|c| c.0 == "LBL_HINT") {
        Some(c) => w.exo_get(c.2 + LABEL_PARAMS),
        None => Ok(Vec::new()),
    }
}

/// CSWGuiLoadScreen::AddHintToMessageBuffer: the
/// hint the screen showed appended to the in-game GUI's dialog buffer with an empty speaker
/// (CGuiInGame::AppendToDialogBuffer, which keeps no empty line). The viewer's --play keeps no live dialog buffer
/// yet, so after_loading (play_ui.rs) does not call it.
#[cfg_attr(not(test), allow(dead_code))]
pub fn add_hint_to_message_buffer(log: &mut tsl_net::client::message_log::MessageLog, hint: &[u8]) {
    log.append_to_dialog_buffer(&String::from_utf8_lossy(hint), "");
}

/// SetLoadBarProgress's SetCurValue on the bar.
pub fn set_bar(w: &mut MemWorld<ResHost>, controls: &Controls, value: i32) -> Res<()> {
    if let Some(bar) = controls.get(BAR) {
        w.tcall(F_PROGRESS_SET_CUR, bar.2, &[value as u32])?;
        w.reset_scratch();
    }
    Ok(())
}

/// Replaces `LBL_LOADING`'s text (e.g. with [`CONTINUE_PROMPT`]), widening its box horizontally
/// to match `PB_PROGRESS` if narrower so the continue prompt centers cleanly without clipping.
pub fn set_loading_label(w: &mut MemWorld<ResHost>, controls: &Controls, text: &[u8]) -> Res<()> {
    let Some(lbl) = controls.get(LOADING_LABEL) else { return Ok(()) };
    if let Some(bar) = controls.get(BAR) {
        let be = crate::gui_menu::extent_of(w, bar.2 + tsl_gui::obj::control::EXTENT)?;
        let le = crate::gui_menu::extent_of(w, lbl.2 + tsl_gui::obj::control::EXTENT)?;
        if be[2] > le[2] {
            let at = crate::gui_menu::put_extent(w, [be[0], le[1], be[2], le[3]])?;
            w.vcall(lbl.2, crate::gui_menu::V_SET_EXTENT, &[at])?;
            w.reset_scratch();
        }
    }
    let s = w.scratch(8)?;
    w.exo_init(s, text)?;
    w.tcall(F_SET_TEXT, lbl.2 + LABEL_PARAMS, &[s])?;
    w.reset_scratch();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// AddHintToMessageBuffer over the install's load screen: the hint LBL_HINT shows (the screen's
    /// the first loadscreenhints.2da row's text) becomes the dialog buffer's last line, speaker "".
    #[test]
    fn the_hint_goes_into_the_dialog_buffer() {
        let Some(game) = tsl_render::steam_install() else { return };
        let mut w = crate::gui::Gui::world(&game, None, 1280, 720).expect("the GUI's world");
        let (_, controls) = build_with(&mut w, "203tel", None, 30).unwrap();
        let text = hint_text(&mut w, &controls).unwrap();
        assert_eq!(text, hint(&mut w.host));
        assert!(!text.is_empty());
        let mut log = tsl_net::client::message_log::MessageLog::new();
        add_hint_to_message_buffer(&mut log, &text);
        let last = log.dialog_buffer().last().expect("a line");
        assert!(format!("{last:?}").contains(&*String::from_utf8_lossy(&text)), "{last:?}");
        // An empty hint adds nothing (AppendToDialogBuffer's test).
        let n = log.dialog_buffer().len();
        add_hint_to_message_buffer(&mut log, b"");
        assert_eq!(log.dialog_buffer().len(), n);
    }

    /// The constructor's full-window label takes a fill named after the screen's height ("800x600" up to
    /// 0x2ff, "1024x768" to 0x3bf, "1280x960" to 0x3ff, "1280x1024" to 0x4af, else "1600x1200", then "load"), which
    /// OnPanelAdded sets and virtual method clears: no install has any of the five textures, so
    /// the label draws nothing either way.
    #[test]
    fn the_resolution_pictures_are_in_no_install() {
        let Some(game) = tsl_render::steam_install() else { return };
        let mut w = crate::gui::Gui::world(&game, None, 1280, 720).expect("the GUI's world");
        for name in ["800x600load", "1024x768load", "1280x960load", "1280x1024load", "1600x1200load"] {
            assert!(!w.host.texture_exists(name), "{name}");
        }
        assert!(w.host.texture_exists("load_default"));
    }
}
