//! The pad's two panels on the GUI framework: the help overlay (`redemption --gui padhelp`, : the
//! controller diagram over the whole width) and Aspyr's custom-button panel (`--gui padmenu[:ROW]`
//! / : eight pictured rows). The placements and the pictures are [`tsl_render::gamepad_help`]
//! and [`tsl_render::gamepad_menu`]'s; this file only builds the controls the framework draws.

use tsl_gui::mem::MemWorld;
use tsl_gui::obj::{border, control, label};
use tsl_gui::snapshot::Class;
use tsl_gui::world::{Mem, Res};
use tsl_render::gamepad_help::{self, Rect};
use tsl_render::gamepad_menu::{self, PadPanel};

use crate::gui::ResHost;
use crate::gui_menu;

const F_ADD_PANEL: u32 = 0x0041_0530;
const F_PANEL_ADD_CONTROL: u32 = 0x0040_fd80;
const V_SET_EXTENT: u32 = 0x04;
/// The text colour of the rows' labels: (0.0, 0.66, 0.98) (0x3f28f5c3 and 0x3f7ae148 are the floats' bits).
pub const LABEL_COLOUR: [f32; 3] = [0.0, f32::from_bits(0x3f28_f5c3), f32::from_bits(0x3f7a_e148)];

fn set_extent(w: &mut MemWorld<ResHost>, c: u32, r: Rect) -> Res<()> {
    let at = gui_menu::put_extent(w, [r.x, r.y, r.w, r.h])?;
    w.vcall(c, V_SET_EXTENT, &[at])?;
    w.reset_scratch();
    Ok(())
}

/// A label on a panel with a picture as its fill.
fn picture(w: &mut MemWorld<ResHost>, panel: u32, texture: &str, at: Rect) -> Res<u32> {
    let c = w.new_control(Class::Label)?;
    set_extent(w, c, at)?;
    w.wbits(c + label::BORDER + border::FLAGS, 3, 2)?;
    w.wbits(c + control::FLAGS, control::MOUSE_TRANSPARENT, control::MOUSE_TRANSPARENT)?;
    if !texture.is_empty() {
        gui_menu::set_fill_at(w, c + label::BORDER + border::PARAMS, texture)?;
    }
    w.tcall(F_PANEL_ADD_CONTROL, panel, &[c])?;
    Ok(c)
}

fn whole_panel(w: &mut MemWorld<ResHost>) -> Res<u32> {
    let p = w.new_panel()?;
    let (gw, gh) = crate::gui_hud::gui_size(w)?;
    set_extent(w, p, Rect { x: 0, y: 0, w: gw, h: gh })?;
    Ok(p)
}

/// The help overlay: the diagram `cntrl_xb360_<lang>` (`cntrl_ps3_<lang>`) over the whole width, centred in the height
/// added to the manager as the engine adds it (AddPanel(panel, 1, 1)). Returns the panel and the rectangle used.
pub fn build_help(w: &mut MemWorld<ResHost>, playstation: bool, steam_language: &str) -> Res<(u32, Rect)> {
    use tsl_gui::mem::Host as _;
    let name = gamepad_help::diagram_name(playstation, steam_language);
    let size = w.host.texture_size(&name).map(|(tw, th)| (tw as i32, th as i32));
    let gui = crate::gui_hud::gui_size(w)?;
    let rect = gamepad_help::diagram_rect((gui.0 as i16, gui.1 as i16), size);
    let p = whole_panel(w)?;
    picture(w, p, &name, rect)?;
    let m = w.manager;
    w.tcall(F_ADD_PANEL, m, &[p, 1, 1])?;
    w.reset_scratch();
    Ok((p, rect))
}

/// The custom-button panel as it stands for `state`: the background, the rows (the highlighted picture on the selected row)
/// the party row's three columns and the labels from gamepad.txt (`labels`, the eight lines of the language). `solo` is the
/// party table's, `shown` which columns have a member, `portraits` their portrait pictures.
pub fn build_panel(w: &mut MemWorld<ResHost>, state: &PadPanel, solo: bool, shown: [bool; 3], portraits: &[String], labels: &[Vec<u8>]) -> Res<u32> {
    let p = whole_panel(w)?;
    let (gw, gh) = crate::gui_hud::gui_size(w)?;
    let (bg, rows) = gamepad_menu::layout((gw, gh), state.sel, state.party);
    picture(w, p, "cus_gpad_bg", bg)?;
    for (i, row) in rows.iter().enumerate() {
        let (normal, lit) = gamepad_menu::row_pictures(i, solo, state.can_stealth);
        if i == 1 {
            for (j, (frame, _portrait, hilight)) in row.members.iter().enumerate() {
                if shown[j] {
                    picture(w, p, if *hilight { lit } else { normal }, *frame)?;
                    if let Some(portrait) = portraits.get(j) {
                        picture(w, p, portrait, *_portrait)?;
                    }
                }
            }
        } else {
            picture(w, p, if row.hilight { lit } else { normal }, row.button)?;
        }
        let text = w.new_control(Class::Label)?;
        set_extent(w, text, row.label)?;
        w.wbits(text + control::FLAGS, control::MOUSE_TRANSPARENT, control::MOUSE_TRANSPARENT)?;
        let params = gui_menu::text_params(Class::Label, text);
        gui_menu::set_color_at(w, params, LABEL_COLOUR)?;
        gui_menu::set_text_at(w, params, labels.get(i).map_or(&[][..], |l| l.as_slice()))?;
        w.tcall(gui_menu::F_SET_ALIGNMENT, params, &[0x24])?;
        w.tcall(F_PANEL_ADD_CONTROL, p, &[text])?;
    }
    let m = w.manager;
    w.tcall(F_ADD_PANEL, m, &[p, 1, 1])?;
    w.reset_scratch();
    Ok(p)
}
