//! The three classes' vtables are put in the world at the game's addresses with the game's slots, except the slots whose
//! work PazaakUi (gui_pazaak.rs) does itself, which take the base class's:
//!
//! - the card's HandleMouseCapturedMovement and HandleLMouseDown: PazaakUi's mouse code over
//! pazaak_display.rs's `captured_movement` and `mouse_down`; and its destructor
//! - the activated button's Draw and SetEnabled: pazaak_display.rs's `Activated` through
//! PazaakUi's pulse and apply_update.
//!
//! The constructor's [`Outside`] calls here: the message box and the tutorial are made when a window is shown
//! (gui_chargen's message box), so neither constructor nor SetAllowCancel runs; the opponent's name is set from the
//! simulation by PazaakUi::begin; the Forfeit button's glyph is (gamepad_text.rs `with_glyph`, 'b').

use tsl_gui::mem::MemWorld;
use tsl_gui::world::{Mem, Res, World};
use tsl_render::pazaak_card;
use tsl_render::pazaak_ctor::{self as ctor, Outside};

use crate::gui::ResHost;
use crate::gui_menu::Panel;

const PANEL_VTABLE: u32 = tsl_gui::funcs::panel::PANEL_VTABLE;
const BUTTON_VTABLE: u32 = tsl_gui::funcs::controls::BUTTON_VTABLE;
const F_SET_TEXT: u32 = 0x0041_6e30;

/// A base class's slot `i`.
fn base(vtable: u32, i: usize) -> u32 {
    tsl_gui::vtables::VTABLES.iter().find(|v| v.0 == vtable).and_then(|v| v.1.get(i).copied()).unwrap_or(0x0045_58a0)
}

/// The dispatch table slot `i` of `dispatch table` as the world has it (above).
pub fn slot(vtable: u32, f: u32, i: usize) -> u32 {
    match (vtable, i) {
        (ctor::VTABLE, 0 | 13 | 15 | 18) => base(PANEL_VTABLE, i),
        (ctor::CARD_VTABLE, 0 | 4 | 6) | (ctor::ACTIVATED_VTABLE, 0 | 14 | 34) => base(BUTTON_VTABLE, i),
        _ => f,
    }
}

fn card_load(w: &mut MemWorld<ResHost>, this: u32, args: &[u32]) -> Res<u32> {
    pazaak_card::load(w, this, args)
}

fn card_draw(w: &mut MemWorld<ResHost>, this: u32, args: &[u32]) -> Res<u32> {
    pazaak_card::draw(w, this, args.first().copied().unwrap_or(1f32.to_bits()))
}

fn card_draw_drag_drop(w: &mut MemWorld<ResHost>, this: u32, args: &[u32]) -> Res<u32> {
    let a = |i: usize| args.get(i).copied().unwrap_or(0) as i32;
    pazaak_card::draw_drag_drop(w, this, a(0), a(1))
}

fn card_handle_input(w: &mut MemWorld<ResHost>, this: u32, args: &[u32]) -> Res<u32> {
    let a = |i: usize| args.get(i).copied().unwrap_or(0);
    pazaak_card::handle_input_event(w, this, a(0), a(1))
}

fn card_lmouse_up(w: &mut MemWorld<ResHost>, this: u32, _args: &[u32]) -> Res<u32> {
    pazaak_card::handle_l_mouse_up(w, this)
}

fn card_selectable(w: &mut MemWorld<ResHost>, this: u32, _args: &[u32]) -> Res<u32> {
    pazaak_card::get_is_selectable(w, this)
}

/// A screen's handler (CSWGuiControl::AddEvent's member function): nothing here (the world kept the event).
fn screen_handler(_w: &mut MemWorld<ResHost>, _this: u32, _args: &[u32]) -> Res<u32> {
    Ok(0)
}

/// The three vtables and the host functions put in the world (again each time: cheap, and a world made for a new screen
/// has them too).
pub fn install(w: &mut MemWorld<ResHost>) -> Res<()> {
    for &(at, slots) in ctor::VTABLES {
        for (i, &f) in slots.iter().enumerate() {
            w.w32(at + 4 * i as u32, slot(at, f, i))?;
        }
    }
    w.extra.insert(pazaak_card::F_LOAD, card_load);
    w.extra.insert(pazaak_card::F_DRAW, card_draw);
    w.extra.insert(pazaak_card::F_DRAW_DRAG_DROP, card_draw_drag_drop);
    w.extra.insert(pazaak_card::F_HANDLE_INPUT, card_handle_input);
    w.extra.insert(pazaak_card::F_HANDLE_LMOUSE_UP, card_lmouse_up);
    w.extra.insert(pazaak_card::F_GET_IS_SELECTABLE, card_selectable);
    for h in ctor::handler::ALL {
        w.extra.insert(h, screen_handler);
    }
    Ok(())
}

/// The constructor's outside calls in redemption (above).
fn outside(w: &mut dyn World, call: Outside) -> Res<()> {
    if let Outside::Glyph { control } = call {
        let params = control + tsl_gui::obj::button::TEXT + 0x18;
        let text = String::from_utf8_lossy(&w.exo_get(params)?).into_owned();
        let t = w.scratch(8)?;
        w.exo_init(t, tsl_render::gamepad_text::with_glyph(&text, b'b').as_bytes())?;
        w.tcall(F_SET_TEXT, params, &[t])?;
        w.exo_drop(t)?;
    }
    Ok(())
}

/// The game screen built: the panel and its controls by tag, at their
/// places in it. `game` is CSWGuiPazaakGame's (the standalone's game is tsl-pazaak's Sequence: 0).
pub fn build_game(w: &mut MemWorld<ResHost>, show_tutorial: bool, opponent: u32) -> Res<Panel> {
    install(w)?;
    let m = w.manager;
    let s = w.ccall(tsl_gui::addr::OPERATOR_NEW, &[ctor::SIZE])?;
    let built = ctor::construct(w, s, m, 0, u32::from(show_tutorial), opponent, &mut outside)?;
    w.reset_scratch();
    Ok(Panel { panel: s, controls: built.controls(s) })
}

/// Whether `c` is one of the game screen's cards.
pub fn is_card(w: &mut MemWorld<ResHost>, c: u32) -> bool {
    w.r32(c).is_ok_and(|v| v == ctor::CARD_VTABLE)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The slots replaced are the ones the doc names, each by its base class's, and every other slot is the game's.
    #[test]
    fn only_the_slots_pazaakui_runs_are_the_base_classes() {
        let replaced = |at: u32| -> Vec<usize> {
            let slots = ctor::VTABLES.iter().find(|v| v.0 == at).unwrap().1;
            slots.iter().enumerate().filter(|&(i, &f)| slot(at, f, i) != f).map(|(i, _)| i).collect()
        };
        assert_eq!(replaced(ctor::VTABLE), [0, 13, 15, 18]);
        assert_eq!(replaced(ctor::CARD_VTABLE), [0, 4, 6]);
        // The activated button's slot 0 is the button's own already (the two classes share the deleting
        // destructor), so only its Draw and SetEnabled change.
        assert_eq!(replaced(ctor::ACTIVATED_VTABLE), [14, 34]);
        // The card's ported slots stay the game's addresses (the world runs them as pazaak_card.rs).
        let card = ctor::VTABLES.iter().find(|v| v.0 == ctor::CARD_VTABLE).unwrap().1;
        for (i, f) in [(7, pazaak_card::F_HANDLE_LMOUSE_UP), (14, pazaak_card::F_DRAW), (15, pazaak_card::F_HANDLE_INPUT), (18, pazaak_card::F_LOAD), (32, pazaak_card::F_GET_IS_SELECTABLE), (37, pazaak_card::F_DRAW_DRAG_DROP)] {
            assert_eq!(slot(ctor::CARD_VTABLE, card[i], i), f);
        }
        // Draw's base is CSWGuiPanel::Draw and the button's is the button's own.
        assert_eq!(slot(ctor::VTABLE, 0x0088_e510, 13), 0x0040_ec90);
        assert_eq!(slot(ctor::ACTIVATED_VTABLE, 0x0088_5b20, 14), 0x0041_a0a0);
    }
}
