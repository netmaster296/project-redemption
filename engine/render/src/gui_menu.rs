//! The in-game menu standalone: the screens the player opens from the HUD (equipment
//! inventory, character, abilities, party selection, journal with its messages, map, options)
//! each built from the game's own.gui through tsl-gui as its constructor builds it and filled
//! from tsl-sim the way its update reads the game's server (menu_data.rs)., "The
//! in-game menu".
//!
//! Screens are `Screen`s (gui_equip.rs, gui_inventory.rs, gui_character.rs, gui_party.rs
//! gui_screens.rs):
//! their constructor's LoadControl list, OnPanelAdded, the update before Draw
//! HandleInputEvent and the controls' 0x27 and 0 events (a click
//! the hover) - the game's handler functions, which the framework fires through AddEvent, are
//! called here by the screen code when the framework's mouse and key handling lands on their
//! control (gui_dialog.rs does the same for the conversation's replies).
//!
//! The item lists' rows are the game's CSWGuiInGameItemEntry (0x3b4 bytes: a button
//! with an icon box, its frame and a stack count): its SetExtent and Draw
//! are modelled here and registered in the GUI's world at their addresses (MemWorld::extra), so
//! the list box's own layout and drawing (tsl-gui) call them through the entry's dispatch table as the
//! game's list box does.

use tsl_formats::gff::{Gff, Value};
use tsl_gui::mem::MemWorld;
use tsl_gui::obj::{button, control, label, listbox, manager};
use tsl_gui::snapshot::Class;
use tsl_gui::world::{Mem, Res, World};
use tsl_sim::script::Runner;
use winit::keyboard::KeyCode;

use crate::gui::{Controls, ResHost};
use crate::gui_dialog::{self, Player};
use crate::menu_data::{self, Tables};
use tsl_render::menu_bar::{Portrait, PortraitEffect, portrait_click};

pub const F_ADD_PANEL: u32 = 0x0041_0530;
pub const F_REMOVE_PANEL: u32 = 0x0041_0670;
pub const F_SEND_PANEL_TO_BACK: u32 = 0x0041_0780;
pub const F_PANEL_SET_ACTIVE_CONTROL: u32 = 0x0040_ec00;
pub const F_PANEL_HANDLE_INPUT: u32 = 0x0040_eaa0;
pub const F_PANEL_ADD_CONTROL: u32 = 0x0040_fd80;
pub const F_SET_TEXT: u32 = 0x0041_6e30;
pub const F_SET_STRREF: u32 = 0x0041_6ea0;
pub const F_SET_COLOR: u32 = 0x0041_7010;
pub const F_SET_DEFAULT_COLOR: u32 = 0x0041_7140;
pub const F_SET_ALIGNMENT: u32 = 0x0041_6fa0;
pub const F_BORDER_SET_FILL: u32 = 0x0041_4840;
pub const F_BORDER_PARAMS_CTOR: u32 = 0x0041_43d0;
pub const F_BORDER_PARAMS_ASSIGN: u32 = 0x0041_44f0;
pub const F_BORDER_SET_PULSING: u32 = 0x0041_49f0;
pub const F_BORDER_CTOR: u32 = 0x0041_4a50;
pub const F_BORDER_INNER: u32 = 0x0041_4d80;
pub const F_INTERSECTION: u32 = 0x0040_e360;
pub const F_TEXT_CTOR: u32 = 0x0041_71a0;
pub const F_TEXT_PARAMS_CTOR: u32 = 0x0041_6aa0;
pub const F_TEXT_PARAMS_ASSIGN: u32 = 0x0041_6bd0;
pub const F_LINE_HEIGHT: u32 = 0x0041_78b0;
pub const F_BUTTON_CTOR: u32 = 0x0041_a510;
pub const F_LB_CLEAR: u32 = 0x0041_d290;
const F_BORDER_DIM: u32 = 0x0041_4980;
pub const F_LB_SET_ITEMS: u32 = 0x0041_fc30;
pub const F_LB_SET_ITEMS_ARRAY: u32 = 0x0041_fd90;
pub const F_LB_SET_SELECTED: u32 = 0x0041_e870;
pub const F_LB_SELECT_CONTROL: u32 = 0x0041_e9a0;
pub const F_SCROLL_SET_CUR: u32 = 0x0041_c7c0;
pub const F_PROGRESS_SET_MAX: u32 = 0x0041_bcb0;
pub const F_PROGRESS_SET_CUR: u32 = 0x0041_bcf0;
pub const F_SLIDER_SET_MAX: u32 = 0x0041_b190;
pub const F_SLIDER_SET_CUR: u32 = 0x0041_b1d0;
/// Control dispatch table slots: SetExtent, SetActive, SetEnabled, Initialize like another.
pub const V_SET_EXTENT: u32 = 0x04;
pub const V_SET_ACTIVE: u32 = 0x40;
pub const V_SET_ENABLED: u32 = 0x88;
pub const V_INITIALIZE_LIKE: u32 = 0x98;
/// CSWGuiButtonToggle::Initialize(extent, CSWGuiButtonToggle *model): slot 40 (copies SELECTED & HILIGHT_SELECTED too).
pub const V_TOGGLE_INITIALIZE_LIKE: u32 = 0xa0;
/// A border's or text's Draw.
const V_PART_DRAW: u32 = 0x0c;

pub const NORMAL: [f32; 3] = [0.1, 0.7, 0.55];
pub const HIGHLIGHT: [f32; 3] = [0.7, 0.7, 0.6];
pub const RED: [f32; 3] = [0.74, 0.11, 0.0];
pub const ORANGE: [f32; 3] = [0.95, 0.66, 0.3];
pub const DARK: [f32; 3] = [0.05, 0.35, 0.27];
pub const GREY: [f32; 3] = [0.4, 0.4, 0.3];

/// Input events (keymap.2da's rows, the GUI's own).
pub const EV_ACCEPT: u32 = 0x27;
pub const EV_BACK: u32 = 0x28;
pub const EV_UP: u32 = 0x31;
pub const EV_DOWN: u32 = 0x32;
pub const EV_LEFT: u32 = 0x33;
pub const EV_RIGHT: u32 = 0x34;
pub const EV_CHANGE_CHAR: u32 = 0xce;
/// The screens' own "next party member" event (their virtual method's 0x2a:
/// ChangeCharacterToNextLivingPartyMember).
pub const EV_NEXT_MEMBER: u32 = 0x2a;
pub const EV_EQUIP: u32 = 0xd1;
pub const EV_ESCAPE: u32 = 0xdf;
pub const EV_PREV_MENU: u32 = 0xf3;
pub const EV_NEXT_MENU: u32 = 0xf4;
pub const EV_WHEEL_UP: u32 = 0x1f4;
pub const EV_WHEEL_DOWN: u32 = 0x1f5;

/// _ftol2 as the game runs it (truncation).
pub fn ftol(x: f64) -> i32 {
    x as i32
}

/// : the GUI's scale for the window width (1 + 0.5 per whole 1024 pixels past 1022).
pub fn gui_scale(width: i32) -> f32 {
    let over = (width - 0x3fe).max(0) / 1024;
    (over as f32) * 0.5 + 1.0
}

/// The in-game screens, in CGuiInGame's order (UpdateCreatedInGameGUI's cases 0-7, the menu's
/// LBLH_ control IDs, the hot keys' events 0xd1 + n). Case 4 is CSWGuiPartySelection
/// : the menu's BTN_MSG opens it and
/// keymap.2da's row 213 (L) is "Party Select Screen".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenId {
    Equip,
    Inventory,
    Character,
    Abilities,
    Party,
    Journal,
    Map,
    Options,
    Factions,
}

impl ScreenId {
    pub const ALL: [ScreenId; 9] = [
        ScreenId::Equip,
        ScreenId::Inventory,
        ScreenId::Character,
        ScreenId::Abilities,
        ScreenId::Party,
        ScreenId::Journal,
        ScreenId::Map,
        ScreenId::Options,
        ScreenId::Factions,
    ];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn name(self) -> &'static str {
        ["equip", "inventory", "character", "abilities", "party", "journal", "map", "options", "factions"][self.index()]
    }

    /// By name (`--gui NAME`, the drive's steps). "messages" is the journal's (`named_view`).
    pub fn named(name: &str) -> Option<ScreenId> {
        let n = name.to_ascii_lowercase();
        let alias = match n.as_str() {
            "equipment" | "equ" => "equip",
            "inv" => "inventory",
            "char" | "cha" => "character",
            "abi" | "skills" | "feats" | "powers" => "abilities",
            "partyselect" | "partyselection" | "pty" => "party",
            "jou" | "quests" => "journal",
            "opt" | "optionsingame" => "options",
            "fac" | "faction" | "rep" | "reputation" => "factions",
            other => other,
        };
        ScreenId::ALL.into_iter().find(|s| s.name() == alias)
    }

    /// A `--gui` name: a screen, or the journal with its messages up ("messages", "msg").
    pub fn named_view(name: &str) -> Option<(ScreenId, bool)> {
        match name.to_ascii_lowercase().as_str() {
            "messages" | "msg" | "feedback" => Some((ScreenId::Journal, true)),
            other => ScreenId::named(other).map(|s| (s, false)),
        }
    }

    /// The screen a hot key's event opens.
    pub fn of_hotkey(event: u32) -> Option<ScreenId> {
        (EV_EQUIP..EV_EQUIP + 8).contains(&event).then(|| ScreenId::ALL[(event - EV_EQUIP) as usize])
    }

    /// The HUD's and the menu's button for it.
    pub fn button(self) -> &'static str {
        ["BTN_EQU", "BTN_INV", "BTN_CHAR", "BTN_ABI", "BTN_MSG", "BTN_JOU", "BTN_MAP", "BTN_OPT", tsl_render::gui_factions::TAG_BTN_FACTIONS][self.index()]
    }
}

// --- building panels -----------------------------------------------------------------------------

/// A screen's panel and its controls by tag.
pub struct Panel {
    pub panel: u32,
    pub controls: Controls,
}

impl Panel {
    pub fn get(&self, tag: &str) -> Option<u32> {
        self.controls.iter().find(|c| c.0.eq_ignore_ascii_case(tag)).map(|c| c.2)
    }

    pub fn class(&self, at: u32) -> Option<Class> {
        self.controls.iter().find(|c| c.2 == at).map(|c| c.1)
    }

    pub fn tag(&self, at: u32) -> Option<&str> {
        self.controls.iter().find(|c| c.2 == at).map(|c| c.0.as_str())
    }
}

/// The .gui's controls' CONTROLTYPEs by TAG (the class each constructor's member is).
pub(crate) fn control_types(host: &mut ResHost, gui: &str) -> Vec<(String, u32)> {
    use tsl_gui::mem::Host;
    let Some(data) = host.gui(gui) else { return Vec::new() };
    let Ok(gff) = Gff::parse(&data) else { return Vec::new() };
    let mut out = Vec::new();
    if let Some(Value::List(list)) = gff.root.get("CONTROLS") {
        for s in list {
            if let (Some(Value::String(tag)), Some(kind)) = (s.get("TAG"), s.get("CONTROLTYPE").and_then(Value::as_int)) {
                out.push((tag.clone(), kind as u32));
            }
        }
    }
    out
}

/// A screen built as its constructor builds it: CSWGuiPanel's constructor, StartLoadFromLayout
/// (`gui`, 1, 1), each (tag, add-to-panel flag) loaded in the constructor's order by
/// LoadControl(tag, add, 1) into a control of the class the .gui's CONTROLTYPE says, then
/// StopLoadFromLayout. A tag the .gui doesn't have is left unloaded (the game's member stays
/// as constructed and isn't added: LBL_ADORN and LBL_MORE in character_p).
pub fn build(w: &mut MemWorld<ResHost>, gui: &str, loads: &[(&str, u32)]) -> Res<Panel> {
    build_as(w, gui, loads, &|_, class| class)
}

/// `build`, with the member's class where the constructor's member isn't the .gui's type
/// (`class_of(tag, the .gui's class)`): the party selection's BTN_NPC are buttons
/// (CSWGuiPartySelectionButton, a CSWGuiRadioButton) loaded from toggles.
pub fn build_as(w: &mut MemWorld<ResHost>, gui: &str, loads: &[(&str, u32)], class_of: &dyn Fn(&str, Class) -> Class) -> Res<Panel> {
    build_hooked(w, gui, loads, class_of, &mut |_, _, _, _| Ok(()))
}

/// `build_as`, with `hook(world, tag, class, control)` run on each control made, before the layout loads it
pub fn build_hooked(w: &mut MemWorld<ResHost>, gui: &str, loads: &[(&str, u32)], class_of: &dyn Fn(&str, Class) -> Class, hook: &mut dyn FnMut(&mut MemWorld<ResHost>, &str, Class, u32) -> Res<()>) -> Res<Panel> {
    let types = control_types(&mut w.host, gui);
    let p = w.new_panel()?;
    w.start_load(p, gui, 1, 1)?;
    let mut controls = Vec::new();
    for &(tag, add) in loads {
        let Some(class) = types.iter().find(|t| t.0.eq_ignore_ascii_case(tag)).and_then(|t| Class::of_control_type(t.1)) else { continue };
        let class = class_of(tag, class);
        let c = w.new_control(class)?;
        hook(w, tag, class, c)?;
        w.load_control(p, c, tag, add, 1)?;
        controls.push((tag.to_string(), class, c));
    }
    w.stop_load(p)?;
    w.reset_scratch();
    Ok(Panel { panel: p, controls })
}

/// The text parameters of a control with a text (a label's, a button's).
pub fn text_params(class: Class, c: u32) -> u32 {
    match class {
        Class::Button | Class::Toggle => c + button::TEXT + 0x18,
        _ => c + label::TEXT + 0x18,
    }
}

/// A control's text (CSWGuiTextParams::SetText).
pub fn set_text(w: &mut MemWorld<ResHost>, p: &Panel, tag: &str, text: &[u8]) -> Res<()> {
    let Some(c) = p.get(tag) else { return Ok(()) };
    let class = p.class(c).unwrap_or(Class::Label);
    set_text_at(w, text_params(class, c), text)
}

pub fn set_text_at(w: &mut MemWorld<ResHost>, params: u32, text: &[u8]) -> Res<()> {
    let s = w.scratch(8)?;
    w.exo_init(s, text)?;
    w.tcall(F_SET_TEXT, params, &[s])?;
    w.reset_scratch();
    Ok(())
}

/// A control's text from the talk table (CSWGuiTextParams::SetStrRef).
pub fn set_strref(w: &mut MemWorld<ResHost>, p: &Panel, tag: &str, strref: u32) -> Res<()> {
    let Some(c) = p.get(tag) else { return Ok(()) };
    let class = p.class(c).unwrap_or(Class::Label);
    w.tcall(F_SET_STRREF, text_params(class, c), &[strref])?;
    w.reset_scratch();
    Ok(())
}

fn vector(w: &mut MemWorld<ResHost>, v: [f32; 3]) -> Res<u32> {
    let at = w.scratch(12)?;
    for (i, c) in v.iter().enumerate() {
        w.wf32(at + 4 * i as u32, *c)?;
    }
    Ok(at)
}

/// A control's text colour (CSWGuiTextParams::SetColor).
pub fn set_color(w: &mut MemWorld<ResHost>, p: &Panel, tag: &str, colour: [f32; 3]) -> Res<()> {
    let Some(c) = p.get(tag) else { return Ok(()) };
    let class = p.class(c).unwrap_or(Class::Label);
    set_color_at(w, text_params(class, c), colour)
}

pub fn set_color_at(w: &mut MemWorld<ResHost>, params: u32, colour: [f32; 3]) -> Res<()> {
    let v = vector(w, colour)?;
    w.tcall(F_SET_COLOR, params, &[v])?;
    w.reset_scratch();
    Ok(())
}

/// A control's text colour and default colour (CSWGuiTextParams::SetDefaultColor).
pub fn set_default_color(w: &mut MemWorld<ResHost>, p: &Panel, tag: &str, colour: [f32; 3]) -> Res<()> {
    let Some(c) = p.get(tag) else { return Ok(()) };
    let class = p.class(c).unwrap_or(Class::Label);
    let v = vector(w, colour)?;
    w.tcall(F_SET_DEFAULT_COLOR, text_params(class, c), &[v])?;
    w.reset_scratch();
    Ok(())
}

/// CSWGuiTextParams::SetDefaultColor on text parameters at an address.
pub fn set_default_color_at(w: &mut MemWorld<ResHost>, params: u32, colour: [f32; 3]) -> Res<()> {
    let v = vector(w, colour)?;
    w.tcall(F_SET_DEFAULT_COLOR, params, &[v])?;
    w.reset_scratch();
    Ok(())
}

/// A border's fill image (CSWGuiBorderParams::SetFillImage(resref, 0)).
pub fn set_fill_at(w: &mut MemWorld<ResHost>, params: u32, texture: &str) -> Res<()> {
    let r = w.scratch(16)?;
    w.write(r, &tsl_gui::funcs::draw::resref_of(texture.as_bytes()))?;
    w.tcall(F_BORDER_SET_FILL, params, &[r, 0])?;
    w.reset_scratch();
    Ok(())
}

/// A label's border fill (its image: a portrait, an item icon).
pub fn set_fill(w: &mut MemWorld<ResHost>, p: &Panel, tag: &str, texture: &str) -> Res<()> {
    let Some(c) = p.get(tag) else { return Ok(()) };
    let border = match p.class(c) {
        Some(Class::Button | Class::Toggle) => c + button::BORDER,
        _ => c + label::BORDER,
    };
    set_fill_at(w, border + tsl_gui::obj::border::PARAMS, texture)
}

/// A control shown or hidden (its flags' visible bit).
pub fn set_visible(w: &mut MemWorld<ResHost>, p: &Panel, tag: &str, on: bool) -> Res<()> {
    if let Some(c) = p.get(tag) {
        gui_dialog::flag(w, c, control::VISIBLE, on)?;
    }
    Ok(())
}

/// A control's text as the renderer has it (for the log).
pub fn text_of(w: &mut MemWorld<ResHost>, class: Class, c: u32) -> String {
    let t = match class {
        Class::Button | Class::Toggle => c + button::TEXT,
        _ => c + label::TEXT,
    };
    let Ok(s) = w.r32(t + tsl_gui::obj::text::GUI_STRING) else { return String::new() };
    w.string(s).map(|g| String::from_utf8_lossy(&g.text).into_owned()).unwrap_or_default()
}

/// strlen of a C string in the GUI's memory (at most 4096 bytes).
pub fn c_len(w: &mut MemWorld<ResHost>, at: u32) -> Res<usize> {
    for i in 0..4096 {
        if w.r8(at + i)? == 0 {
            return Ok(i as usize);
        }
    }
    Ok(4096)
}

// --- list boxes --------------------------------------------------------------------------------------

/// A list box's items replaced and
/// the scroll bar back at the top.
pub fn set_items(w: &mut MemWorld<ResHost>, list: u32, items: &[u32]) -> Res<()> {
    let array = w.scratch(4 * items.len().max(1) as u32)?;
    for (i, c) in items.iter().enumerate() {
        w.w32(array + 4 * i as u32, *c)?;
    }
    let l = w.scratch(12)?;
    w.w32(l, array)?;
    w.wi32(l + 4, items.len() as i32)?;
    w.wi32(l + 8, items.len() as i32)?;
    w.tcall(F_LB_SET_ITEMS, list, &[l, 0, 1, 0])?;
    w.tcall(F_SCROLL_SET_CUR, list + listbox::SCROLLBAR, &[0])?;
    w.reset_scratch();
    Ok(())
}

/// The list's selected item (-1: none) and its control.
pub fn selected(w: &mut MemWorld<ResHost>, list: u32) -> Res<Option<(usize, u32)>> {
    let s = w.r16(list + listbox::SELECTED)? as i16;
    let n = w.ri32(list + listbox::ITEM_COUNT)?;
    if s < 0 || s as i32 >= n {
        return Ok(None);
    }
    let data = w.r32(list + listbox::ITEMS)?;
    Ok(Some((s as usize, w.r32(data + 4 * s as u32)?)))
}

pub fn select(w: &mut MemWorld<ResHost>, list: u32, index: i32) -> Res<()> {
    w.tcall(F_LB_SET_SELECTED, list, &[index as u32, 0])?;
    w.reset_scratch();
    Ok(())
}

/// A description list box (LB_DESC, LB_DESCRIPTION): one label like its PROTOITEM holding the
/// whole text, as tall as the text's ideal height (one line when empty), set as the list's only
/// item ( steps: SetText, the extent).
pub struct TextBox {
    pub list: u32,
    pub label: u32,
}

impl TextBox {
    pub fn new(w: &mut MemWorld<ResHost>, list: u32) -> Res<TextBox> {
        let label = w.new_control(Class::Label)?;
        let proto = w.r32(list + listbox::PROTO)?;
        let width = w.ri32(list + listbox::INNER_WIDTH)? - 2 * i32::from(w.r8(list + listbox::PADDING)?);
        let at = w.scratch(16)?;
        for (i, v) in [0, 0, width.max(1), 20].iter().enumerate() {
            w.wi32(at + 4 * i as u32, *v)?;
        }
        if proto != 0 {
            w.vcall(label, V_INITIALIZE_LIKE, &[at, proto, 1f32.to_bits()])?;
        }
        w.reset_scratch();
        Ok(TextBox { list, label })
    }

    pub fn like_proto(w: &mut MemWorld<ResHost>, list: u32, scale: Option<f32>) -> Res<TextBox> {
        let label = w.new_control(Class::Label)?;
        let proto = w.r32(list + listbox::PROTO)?;
        if proto != 0 {
            let mut e = [0i32; 4];
            for (i, v) in e.iter_mut().enumerate() {
                *v = w.ri32(proto + 4 + 4 * i as u32)?;
            }
            if let Some(s) = scale {
                // fild, fmul dword (the f32 scale), (_ftol: truncation).
                e[3] = (f64::from(e[3]) * f64::from(s)) as i32;
            }
            let at = w.scratch(16)?;
            for (i, v) in e.iter().enumerate() {
                w.wi32(at + 4 * i as u32, *v)?;
            }
            w.vcall(label, V_INITIALIZE_LIKE, &[at, proto, 1f32.to_bits()])?;
        }
        w.reset_scratch();
        Ok(TextBox { list, label })
    }

    pub fn set(&self, w: &mut MemWorld<ResHost>, text: &[u8]) -> Res<()> {
        self.set_with(w, text, None)
    }

    /// `set` with the label's height made `ftol(height * scale)` (the equipment screen's description:
    /// GUI scale, fild / fmul / _ftol).
    pub fn set_with(&self, w: &mut MemWorld<ResHost>, text: &[u8], scale: Option<f32>) -> Res<()> {
        w.tcall(F_LB_CLEAR, self.list, &[])?;
        set_text_at(w, self.label + label::TEXT + 0x18, text)?;
        let mut e = [0i32; 4];
        for (i, v) in e.iter_mut().enumerate() {
            *v = w.ri32(self.label + 4 + 4 * i as u32)?;
        }
        e[3] = if text.is_empty() { w.tcall(F_LINE_HEIGHT, self.label + label::TEXT, &[])? as i32 } else { w.vcall(self.label + label::TEXT, 0x08, &[])? as i32 };
        if let Some(s) = scale {
            e[3] = (f64::from(e[3]) * f64::from(s)) as i32;
        }
        let at = w.scratch(16)?;
        for (i, v) in e.iter().enumerate() {
            w.wi32(at + 4 * i as u32, *v)?;
        }
        w.vcall(self.label, V_SET_EXTENT, &[at])?;
        let arr = w.scratch(4)?;
        w.w32(arr, self.label)?;
        w.tcall(F_LB_SET_ITEMS_ARRAY, self.list, &[arr, 1, 0, 0, 0])?;
        w.tcall(F_LB_SELECT_CONTROL, self.list, &[self.label, 0])?;
        w.reset_scratch();
        Ok(())
    }

    pub fn set_strref(&self, w: &mut MemWorld<ResHost>, strref: u32) -> Res<()> {
        let params = self.label + label::TEXT + 0x18;
        w.tcall(F_SET_STRREF, params, &[strref])?;
        let text = w.exo_get(params)?;
        w.tcall(F_LB_CLEAR, self.list, &[])?;
        let mut e = [0i32; 4];
        for (i, v) in e.iter_mut().enumerate() {
            *v = w.ri32(self.label + 4 + 4 * i as u32)?;
        }
        e[3] = if text.iter().take_while(|&&b| b != 0).count() < 1 { w.tcall(F_LINE_HEIGHT, self.label + label::TEXT, &[])? as i32 } else { w.vcall(self.label + label::TEXT, 0x08, &[])? as i32 };
        let at = w.scratch(16)?;
        for (i, v) in e.iter().enumerate() {
            w.wi32(at + 4 * i as u32, *v)?;
        }
        w.vcall(self.label, V_SET_EXTENT, &[at])?;
        let arr = w.scratch(4)?;
        w.w32(arr, self.label)?;
        w.tcall(F_LB_SET_ITEMS_ARRAY, self.list, &[arr, 1, 0, 0, 0])?;
        w.tcall(F_LB_SELECT_CONTROL, self.list, &[self.label, 0])?;
        w.reset_scratch();
        Ok(())
    }
}

/// A list of text rows made like the list's PROTOITEM (a label, a label with a highlight or a
/// button), as many as the screen asked for so far (kept and reused, as the screens' pools).
pub struct Rows {
    pub list: u32,
    class: Class,
    pub rows: Vec<u32>,
    height: i32,
    /// A class dispatch table the items are given as they are made (0: the class's own): the feedback list's check
    /// boxes (gui_optcheck.rs).
    vtable: u32,
}

impl Rows {
    pub fn new(w: &mut MemWorld<ResHost>, list: u32, class: Class, height: i32) -> Rows {
        let _ = w;
        Rows { list, class, rows: Vec::new(), height, vtable: 0 }
    }

    /// The items take this dispatch table before the prototype is copied onto them.
    pub fn with_vtable(mut self, vtable: u32) -> Rows {
        self.vtable = vtable;
        self
    }

    /// The rows made beforehand (the messages constructor's pools of 64: the log builders use them in order); rows past
    /// them are made as asked.
    pub fn pooled(mut self, rows: Vec<u32>) -> Rows {
        self.rows = rows;
        self
    }

    /// Rows with `texts` (each as tall as one row), set as the list's items.
    pub fn set(&mut self, w: &mut MemWorld<ResHost>, texts: &[Vec<u8>]) -> Res<()> {
        w.tcall(F_LB_CLEAR, self.list, &[])?;
        self.make_rows(w, texts)?;
        let items: Vec<u32> = self.rows[..texts.len()].to_vec();
        set_items(w, self.list, &items)
    }

    /// The rows for `texts` made (as many as the screen asked for so far, each like the list's PROTOITEM) and their texts set,
    /// the list untouched.
    fn make_rows(&mut self, w: &mut MemWorld<ResHost>, texts: &[Vec<u8>]) -> Res<()> {
        let proto = w.r32(self.list + listbox::PROTO)?;
        let width = w.ri32(self.list + listbox::INNER_WIDTH)? - 2 * i32::from(w.r8(self.list + listbox::PADDING)?);
        let height = if self.height > 0 { self.height } else if proto != 0 { w.ri32(proto + 0x10)? } else { 20 };
        while self.rows.len() < texts.len() {
            let c = w.new_control(self.class)?;
            if self.vtable != 0 {
                w.w32(c, self.vtable)?;
            }
            let at = w.scratch(16)?;
            for (i, v) in [0, 0, width.max(1), height.max(1)].iter().enumerate() {
                w.wi32(at + 4 * i as u32, *v)?;
            }
            if proto != 0 {
                if self.class == Class::Toggle {
                    w.vcall(c, V_TOGGLE_INITIALIZE_LIKE, &[at, proto])?;
                    if self.vtable != 0 {
                        crate::gui_optcheck::apply_border_colors(w, c)?;
                        w.vcall(c, V_SET_EXTENT, &[at])?;
                    }
                } else {
                    w.vcall(c, V_INITIALIZE_LIKE, &[at, proto, 1f32.to_bits()])?;
                }
            }
            w.reset_scratch();
            self.rows.push(c);
        }
        for (i, t) in texts.iter().enumerate() {
            set_text_at(w, text_params(self.class, self.rows[i]), t)?;
        }
        Ok(())
    }

    pub fn set_wrapped(&mut self, w: &mut MemWorld<ResHost>, texts: &[Vec<u8>], select_first: bool) -> Res<()> {
        self.make_rows(w, texts)?;
        let n = texts.len();
        let width = w.ri32(self.list + listbox::INNER_WIDTH)? - 2 * i32::from(w.r8(self.list + listbox::PADDING)?);
        for &r in &self.rows[..n] {
            // The extent the builders start from: (0, 0, the list's item width, 100 or 10), then the text's height and borders.
            let mut e = [0, 0, width, 100];
            let at = put_extent(w, e)?;
            w.vcall(r, V_SET_EXTENT, &[at])?;
            let text = match self.class {
                Class::Button | Class::Toggle => r + button::TEXT,
                _ => r + label::TEXT,
            };
            let height = w.vcall(text, 0x08, &[])? as i32;
            let dim = w.tcall(F_BORDER_DIM, r + label::HILIGHT + tsl_gui::obj::border::PARAMS, &[])? as i32;
            e[3] = height.wrapping_add(dim.wrapping_mul(2));
            let at = put_extent(w, e)?;
            w.vcall(r, V_SET_EXTENT, &[at])?;
            w.vcall(r, V_SET_ACTIVE, &[0])?;
            w.reset_scratch();
        }
        w.tcall(F_LB_CLEAR, self.list, &[])?;
        let array = w.scratch(4 * n.max(1) as u32)?;
        for (i, c) in self.rows[..n].iter().enumerate() {
            w.w32(array + 4 * i as u32, *c)?;
        }
        let l = w.scratch(12)?;
        w.w32(l, array)?;
        w.wi32(l + 4, n as i32)?;
        w.wi32(l + 8, n as i32)?;
        w.tcall(F_LB_SET_ITEMS, self.list, &[l, 0, 0, 1])?;
        w.reset_scratch();
        if n > 0 {
            select(w, self.list, if select_first { 0 } else { n as i32 - 1 })?;
        }
        Ok(())
    }

    /// The row's index, for a control.
    pub fn index_of(&self, c: u32) -> Option<usize> {
        self.rows.iter().position(|&r| r == c)
    }
}

// --- CSWGuiInGameItemEntry ----------------------------------------------------------------------------

/// CSWGuiInGameItemEntry's SetExtent and Draw (the game's addresses: the list box calls them
/// through the entry's dispatch table).
const ENTRY_SET_EXTENT: u32 = 0x008b_0c30;
const ENTRY_DRAW: u32 = 0x008b_0ec0;
/// The entry's size and parts: the item id, the icon box's frame (normal and highlighted), the
/// icon, the stack count, the flags (bit 0 pulsing, 1 equipped, 2 new) and the mark byte.
const ENTRY_SIZE: u32 = 0x3b4;
pub const ENTRY_ITEM: u32 = 0x1d0;
const ENTRY_FRAME: u32 = 0x1d4;
const ENTRY_FRAME_HILIGHT: u32 = 0x24c;
const ENTRY_ICON: u32 = 0x2c4;
const ENTRY_COUNT: u32 = 0x33c;
const ENTRY_FLAGS: u32 = 0x3ac;
pub const ENTRY_MARK: u32 = 0x3b0;
const BORDER_PARAMS: u32 = tsl_gui::obj::border::PARAMS;
const BORDER_COLOR: u32 = tsl_gui::obj::border::COLOR;
const BORDER_ALPHA: u32 = tsl_gui::obj::border::ALPHA;
/// The invalid object id an empty entry holds.
pub const NO_ITEM: u32 = 0x7f00_0000;

pub(crate) fn extent_of(w: &mut MemWorld<ResHost>, at: u32) -> Res<[i32; 4]> {
    Ok([w.ri32(at)?, w.ri32(at + 4)?, w.ri32(at + 8)?, w.ri32(at + 12)?])
}

pub(crate) fn put_extent(w: &mut MemWorld<ResHost>, e: [i32; 4]) -> Res<u32> {
    let at = w.scratch(16)?;
    for (i, v) in e.iter().enumerate() {
        w.wi32(at + 4 * i as u32, *v)?;
    }
    Ok(at)
}

/// The GUI's scale from the manager's width.
pub(crate) fn scale_of(w: &mut MemWorld<ResHost>) -> Res<f32> {
    let m = w.manager;
    Ok(gui_scale(w.r16(m + manager::WIDTH)? as i16 as i32))
}

/// CSWGuiStoreItemEntry::SetExtent: the extent kept (when
/// wider than 36), the icon box 36 x 36 (scaled) at its left for the frames and the icon, the
/// stack count in the box's bottom right (55 wide for three digits or more, else 21, 19 high)
/// the button's border and highlight to the right of the box and its text inside both borders'
/// inner extents.
fn entry_set_extent(w: &mut MemWorld<ResHost>, this: u32, args: &[u32]) -> Res<u32> {
    let e = extent_of(w, args.first().copied().unwrap_or(0))?;
    if e[2] <= 0x24 {
        return Ok(0);
    }
    for (i, v) in e.iter().enumerate() {
        w.wi32(this + 4 + 4 * i as u32, *v)?;
    }
    let s = scale_of(w)? as f64;
    let side = ftol(36.0 * s);
    let boxed = [e[0], e[1], side, side];
    for part in [ENTRY_FRAME, ENTRY_FRAME_HILIGHT, ENTRY_ICON] {
        let at = put_extent(w, boxed)?;
        w.vcall(this + part, V_SET_EXTENT, &[at])?;
    }
    // The count's width by its text's length (strlen of the params' text).
    let text = w.r32(this + ENTRY_COUNT + 0x18)?;
    let len = if text == 0 { 0 } else { c_len(w, text)? };
    let tw: i32 = if len < 3 { 0x15 } else { 0x37 };
    w.tcall(F_SET_ALIGNMENT, this + ENTRY_COUNT + 0x18, &[if len < 3 { 0x22 } else { 0x24 }])?;
    let count = [ftol(36.0 * s - tw as f64 * s + e[0] as f64), ftol(36.0 * s - 19.0 * s + e[1] as f64), ftol(tw as f64 * s + 1.0), ftol(19.0 * s + 1.0)];
    let at = put_extent(w, count)?;
    w.vcall(this + ENTRY_COUNT, V_SET_EXTENT, &[at])?;
    let width = w.ri32(this + 0xc)?;
    let rest = [ftol(36.0 * s + e[0] as f64), e[1], ftol(width as f64 - 36.0 * s), side];
    for part in [button::BORDER, button::HILIGHT] {
        let at = put_extent(w, rest)?;
        w.vcall(this + part, V_SET_EXTENT, &[at])?;
    }
    let a = w.scratch(16)?;
    let b = w.scratch(16)?;
    let out = w.scratch(16)?;
    let ia = w.tcall(F_BORDER_INNER, this + button::HILIGHT, &[a])?;
    let ib = w.tcall(F_BORDER_INNER, this + button::BORDER, &[b])?;
    let ix = w.ccall(F_INTERSECTION, &[out, ib, ia])?;
    w.vcall(this + button::TEXT, V_SET_EXTENT, &[ix])?;
    Ok(0)
}

/// CSWGuiStoreItemEntry::Draw: the border and the box's frame, or their highlighted
/// pair while the entry is active; the icon, the text and the count.
fn entry_draw(w: &mut MemWorld<ResHost>, this: u32, args: &[u32]) -> Res<u32> {
    let alpha = args.first().copied().unwrap_or(1f32.to_bits());
    let active = w.r32(this + control::FLAGS)? & control::ACTIVE != 0;
    let (b, f) = if active { (button::HILIGHT, ENTRY_FRAME_HILIGHT) } else { (button::BORDER, ENTRY_FRAME) };
    w.vcall(this + b, V_PART_DRAW, &[alpha])?;
    w.vcall(this + f, V_PART_DRAW, &[alpha])?;
    for part in [ENTRY_ICON, button::TEXT, ENTRY_COUNT] {
        w.vcall(this + part, V_PART_DRAW, &[alpha])?;
    }
    Ok(0)
}

/// The world's item entry class: CSWGuiButton's dispatch table with the entry's SetExtent and Draw
/// those two registered as host functions.
pub fn entry_vtable(w: &mut MemWorld<ResHost>) -> Res<u32> {
    w.extra.insert(ENTRY_SET_EXTENT, entry_set_extent);
    w.extra.insert(ENTRY_DRAW, entry_draw);
    let slots = tsl_gui::vtables::VTABLES.iter().find(|v| v.0 == tsl_gui::funcs::controls::BUTTON_VTABLE).map(|v| v.1).unwrap_or(&[]);
    let n = slots.len().max(42) as u32;
    let vt = w.ccall(tsl_gui::addr::OPERATOR_NEW, &[4 * n])?;
    for i in 0..n {
        let f = match i {
            1 => ENTRY_SET_EXTENT,
            14 => ENTRY_DRAW,
            _ => slots.get(i as usize).copied().unwrap_or(0x0045_58a0),
        };
        w.w32(vt + 4 * i, f)?;
    }
    Ok(vt)
}

/// A new CSWGuiInGameItemEntry: a button with its three extra borders and its count
/// text, no item, flags clear.
pub fn new_entry(w: &mut MemWorld<ResHost>, vtable: u32) -> Res<u32> {
    let e = w.ccall(tsl_gui::addr::OPERATOR_NEW, &[ENTRY_SIZE])?;
    w.tcall(F_BUTTON_CTOR, e, &[])?;
    w.w32(e, vtable)?;
    for part in [ENTRY_FRAME, ENTRY_FRAME_HILIGHT, ENTRY_ICON] {
        w.tcall(F_BORDER_CTOR, e + part, &[])?;
    }
    w.tcall(F_TEXT_CTOR, e + ENTRY_COUNT, &[])?;
    w.w32(e + ENTRY_ITEM, NO_ITEM)?;
    w.wbits(e + ENTRY_FLAGS, 7, 0)?;
    w.w32(e + ENTRY_MARK, 0)?;
    Ok(e)
}

/// Border params like the ones Initialize makes ("UIBIT_EQP_ITM1", no corner or edge, alpha 1,
/// white) assigned to `params`, then `colour`.
pub(crate) fn frame_params(w: &mut MemWorld<ResHost>, params: u32, colour: [f32; 3]) -> Res<()> {
    let names = w.scratch(48)?;
    w.write(names + 32, &tsl_gui::funcs::draw::resref_of(b"UIBIT_EQP_ITM1"))?;
    let white = vector(w, [1.0; 3])?;
    let tmp = w.scratch(0x80)?;
    w.tcall(F_BORDER_PARAMS_CTOR, tmp, &[names, names + 16, names + 32, 0, 0, 1f32.to_bits(), white, 0, 0])?;
    w.tcall(F_BORDER_PARAMS_ASSIGN, params, &[tmp])?;
    for (i, c) in colour.iter().enumerate() {
        w.wf32(params + 0x14 + 4 * i as u32, *c)?;
    }
    w.reset_scratch();
    Ok(())
}

pub fn init_entry_from(w: &mut MemWorld<ResHost>, e: u32, proto: u32, width: i32, pulsing: bool, label_proto: bool) -> Res<()> {
    if proto != 0 {
        let (text, border, hilight) = if label_proto { (label::TEXT, label::BORDER, label::HILIGHT) } else { (button::TEXT, button::BORDER, button::HILIGHT) };
        w.tcall(F_TEXT_PARAMS_ASSIGN, e + button::TEXT + 0x18, &[proto + text + 0x18])?;
        w.tcall(F_BORDER_PARAMS_ASSIGN, e + button::BORDER + BORDER_PARAMS, &[proto + border + BORDER_PARAMS])?;
        w.tcall(F_BORDER_PARAMS_ASSIGN, e + button::HILIGHT + BORDER_PARAMS, &[proto + hilight + BORDER_PARAMS])?;
    }
    for (i, c) in DARK.iter().enumerate() {
        w.wf32(e + button::BORDER + BORDER_COLOR + 4 * i as u32, *c)?;
    }
    for (i, c) in HIGHLIGHT.iter().enumerate() {
        w.wf32(e + button::HILIGHT + BORDER_COLOR + 4 * i as u32, *c)?;
    }
    w.tcall(F_BORDER_SET_PULSING, e + button::HILIGHT + BORDER_PARAMS, &[u32::from(pulsing), 1, 0])?;
    frame_params(w, e + ENTRY_FRAME + BORDER_PARAMS, DARK)?;
    frame_params(w, e + ENTRY_FRAME_HILIGHT + BORDER_PARAMS, HIGHLIGHT)?;
    w.tcall(F_BORDER_SET_PULSING, e + ENTRY_FRAME_HILIGHT + BORDER_PARAMS, &[u32::from(pulsing), 0, 1])?;
    let s = scale_of(w)? as f64;
    let at = put_extent(w, [0, 0, width, ftol(36.0 * s)])?;
    w.vcall(e, V_SET_EXTENT, &[at])?;
    w.wbits(e + ENTRY_FLAGS, 1, u32::from(pulsing))?;
    w.reset_scratch();
    Ok(())
}

/// What an entry shows: the item, its name, icon and
/// stack, whether it is equipped and new.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EntryItem {
    pub id: u32,
    pub name: Vec<u8>,
    pub icon: String,
    pub stack: u32,
    pub equipped: bool,
    pub new: bool,
    /// The mark byte: 2 and 3 draw the entry in red (CanEquipItem refuses
    /// it, the other hand's weapon doesn't go with it).
    pub mark: u8,
}

/// : the entry shows an item (or "None": GUI string 363 and the icon "inone" for
/// NO_ITEM): the name (", (Equipped)" after it: GUI string 0x7e5a), the colours (a new item's
/// in orange at half alpha), the frame by the stack size (UIBIT_EQP_ITM1 for one, ITM2 under
/// 100 with the count, ITM3 beyond), the count in fnt_d16x16, the icon stretched in its box.
pub fn set_entry(w: &mut MemWorld<ResHost>, e: u32, item: &EntryItem) -> Res<()> {
    w.w32(e + ENTRY_ITEM, item.id)?;
    w.wbits(e + ENTRY_FLAGS, 6, (u32::from(item.equipped) << 1) | (u32::from(item.new) << 2))?;
    let (name, count, frame, icon) = if item.id == NO_ITEM {
        (menu_data::gui_string(&w.host, 0x16b), Vec::new(), "UIBIT_EQP_ITM1", "inone".to_string())
    } else {
        let mut name = item.name.clone();
        if item.equipped {
            name.extend_from_slice(b" (");
            name.extend_from_slice(&menu_data::gui_string(&w.host, 0x7e5a));
            name.extend_from_slice(b")");
        }
        let (count, frame) = match item.stack {
            0 | 1 => (Vec::new(), "UIBIT_EQP_ITM1"),
            2..=99 => (item.stack.to_string().into_bytes(), "UIBIT_EQP_ITM2"),
            _ => (item.stack.to_string().into_bytes(), "UIBIT_EQP_ITM3"),
        };
        (name, count, frame, item.icon.clone())
    };
    if item.id != NO_ITEM {
        let (colour, alpha) = if item.new { (ORANGE, 0.5) } else { (DARK, 1.0) };
        let hilight = if item.new { ORANGE } else { HIGHLIGHT };
        for (part, c) in [(button::BORDER, colour), (ENTRY_FRAME, colour), (button::HILIGHT, hilight), (ENTRY_FRAME_HILIGHT, hilight)] {
            for (i, v) in c.iter().enumerate() {
                w.wf32(e + part + BORDER_COLOR + 4 * i as u32, *v)?;
            }
        }
        w.wf32(e + button::BORDER + BORDER_ALPHA, alpha)?;
        w.wf32(e + ENTRY_FRAME + BORDER_ALPHA, alpha)?;
    }
    // : the list's marks 2 and 3 colour the border, the frame and both
    // highlights red; 0 and 1 the normal pair.
    w.w32(e + ENTRY_MARK, u32::from(item.mark))?;
    if item.mark >= 2 {
        for part in [button::BORDER, ENTRY_FRAME, button::HILIGHT, ENTRY_FRAME_HILIGHT] {
            for (i, v) in RED.iter().enumerate() {
                w.wf32(e + part + BORDER_COLOR + 4 * i as u32, *v)?;
            }
        }
    }
    set_fill_at(w, e + ENTRY_FRAME + BORDER_PARAMS, frame)?;
    set_fill_at(w, e + ENTRY_FRAME_HILIGHT + BORDER_PARAMS, frame)?;
    set_text_at(w, e + button::TEXT + 0x18, &name)?;
    // The count's text parameters: TextParams(count, "fnt_d16x16", normal colour, 0x22, 1).
    let s = w.scratch(8)?;
    w.exo_init(s, &count)?;
    let font = w.scratch(16)?;
    w.write(font, &tsl_gui::funcs::draw::resref_of(b"fnt_d16x16"))?;
    let colour = vector(w, NORMAL)?;
    let params = w.scratch(0x54)?;
    w.tcall(F_TEXT_PARAMS_CTOR, params, &[s, font, colour, 0x22, 1f32.to_bits()])?;
    w.tcall(F_TEXT_PARAMS_ASSIGN, e + ENTRY_COUNT + 0x18, &[params])?;
    w.reset_scratch();
    let at = w.scratch(16)?;
    let ext = extent_of(w, e + 4)?;
    for (i, v) in ext.iter().enumerate() {
        w.wi32(at + 4 * i as u32, *v)?;
    }
    w.vcall(e, V_SET_EXTENT, &[at])?;
    w.reset_scratch();
    w.wbits(e + ENTRY_ICON + BORDER_PARAMS + 0x20, 3, 2)?;
    set_fill_at(w, e + ENTRY_ICON + BORDER_PARAMS, &icon)?;
    Ok(())
}

/// A pool of item entries for one list box (the screens' CExoArrayList of entries, :
/// the n-th, made and initialized like the list's PROTOITEM when there are fewer).
pub struct Entries {
    pub list: u32,
    pub entries: Vec<u32>,
    /// What each entry shows.
    pub shown: Vec<EntryItem>,
    vtable: u32,
    /// The list's PROTOITEM is a label with a highlight, not a button.
    label_proto: bool,
    /// Whether new entries pulse (the container window's give view only).
    pub pulsing: bool,
}

impl Entries {
    pub fn new(list: u32, vtable: u32) -> Entries {
        Entries { list, entries: Vec::new(), shown: Vec::new(), vtable, label_proto: false, pulsing: true }
    }

    /// Entries for a list whose PROTOITEM is a label with a highlight (the container window's).
    pub fn with_label_proto(list: u32, vtable: u32) -> Entries {
        Entries { label_proto: true, ..Entries::new(list, vtable) }
    }

    /// The entries showing `items`, set as the list's items.
    pub fn set(&mut self, w: &mut MemWorld<ResHost>, items: &[EntryItem]) -> Res<()> {
        let proto = w.r32(self.list + listbox::PROTO)?;
        let width = w.ri32(self.list + listbox::INNER_WIDTH)? - 2 * i32::from(w.r8(self.list + listbox::PADDING)?);
        w.tcall(F_LB_CLEAR, self.list, &[])?;
        while self.entries.len() < items.len() {
            let e = new_entry(w, self.vtable)?;
            init_entry_from(w, e, proto, width, self.pulsing, self.label_proto)?;
            self.entries.push(e);
        }
        for (i, item) in items.iter().enumerate() {
            set_entry(w, self.entries[i], item)?;
        }
        self.shown = items.to_vec();
        let list: Vec<u32> = self.entries[..items.len()].to_vec();
        set_items(w, self.list, &list)
    }

    pub fn index_of(&self, c: u32) -> Option<usize> {
        self.entries.iter().position(|&e| e == c).filter(|&i| i < self.shown.len())
    }
}

// --- the screens' interface ---------------------------------------------------------------------------

/// What a screen's handler asks of the menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Nothing more; the event goes on to the panel (CSWGuiPanel::HandleInputEvent).
    Pass,
    /// Handled.
    Done,
    /// Close the menu.
    Close,
    /// The next party member (ChangeCharacterToNextLivingPartyMember; BTN_NEXTNPC).
    NextMember,
    /// PlayGuiSound(1), then ChangeCharacterToNextLivingPartyMember(0, 0, 1) (the messages screen's 0x2a, menu_bar.rs `next_living`).
    NextLiving,
    /// The member with this creature id (the equipment screen's own cycling, and
    /// steps through the available NPCs): nothing when it is not in the party.
    Member(u32),
    /// The character sheet's BTN_LEVELUP: the level up's screens over the menu
    /// (gui_levelup.rs).
    LevelUp,
    /// The options screen's Load Game or Save Game (true): the save and load screen over the menu
    /// (gui_saveload.rs).
    SaveLoad(bool),
    /// The in-game options screen's Gameplay, Feedback, Autopause, Graphics and Sound buttons (and
    /// Gameplay's Mouse): the screen over it (gui_options.rs).
    Options(crate::gui_options::Kind),
    /// The Resolution screen chose a mode: Resolution, Graphics and the options
    /// screen under it away and built again at the new size.
    ResolutionDone,
    /// : the options written to the ini, the screen staying (the in-game options' Quit, before its box).
    SaveOptions,
    /// Open the KOTOR II // Redemption settings & controls overlay from the in-game Options screen.
    OpenRedemptionMenu,
    /// Open the 2004-grid Custom Combo Builder UI with live swept-hitbox preview.
    OpenComboBuilder,
}

/// What the screens read: the simulation, the 2DAs, the player the tokens are about, the party
/// member shown, and a log the menu prints.
pub struct Ctx<'a> {
    pub runner: &'a mut Runner,
    pub tables: &'a mut Tables,
    pub player: &'a Player,
    pub member: u32,
    pub log: &'a mut Vec<String>,
    /// What the save screen decided (taken by `InGameMenu::take_requests`).
    pub requests: &'a mut Vec<Request>,
    /// CClientOptions, the options screens' values (client_options.rs).
    pub options: &'a mut crate::client_options::ClientOptions,
}

/// What the save and load screen asks of the game (gui_saveload.rs).
#[derive(Clone, Debug)]
pub enum Request {
    /// The slot folder to load.
    Load { dir: std::path::PathBuf, folder: String },
    /// The game written into the slot `folder` (number, the name typed).
    Save { number: u32, folder: String, name: String },
    /// An options screen changed the options (the values now): the viewer applies what it can.
    Options(Box<crate::client_options::ClientOptions>),
    /// A key swkotor2.ini gets written at once (the mouse screen's Reverse Mouse Buttons).
    WriteKey { section: String, key: String, value: String },
    /// The Resolution screen changed the display: the window and the renderer follow.
    Display(crate::client_options::Display),
    /// ReInitAurora: the renderer started again with the options (the Advanced Graphics screen
    /// closing with a change).
    Reinit,
    /// The sound engine started again (the Advanced Sound screen closing with a change).
    Resound,
    /// The renderer, sound and font calls the setters made (options_effects.rs), in the game's order.
    Effects(Vec<crate::options_effects::Effect>),
    ShutDownToMainMenu,
    /// The messages screen's hidden key sequence: = 1, so Caps Lock starts the navigate camera (client_input.rs).
    NavigateCamera,
    /// (the map screen's OnPanelAdded asks for 0xd): the client's, the tutorial
    /// window --play shows (play_ui/presentation.rs).
    Tutorial { id: u8, args: [u32; 3] },
    /// Open the KOTOR II // Redemption settings & controls menu from In-Game Options -> Redemption.
    OpenRedemptionMenu,
    /// Open the 2004-grid Custom Combo Builder UI from In-Game Options -> Combos.
    OpenComboBuilder,
}

/// A message box a screen wants up (CGuiInGame CSWGuiMessageBox: SetAllowCancel, SetCallback
/// the text, AddPanel(1, 1)); the host builds it and tells the screen the answer (`Screen::answered`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub text: Vec<u8>,
    /// SetAllowCancel(1): the Cancel button is up and the callback runs on OK only.
    pub cancel: bool,
    /// Which callback (SetCallback) the answer is for.
    pub token: u32,
}

pub trait Screen {
    fn panel(&self) -> &Panel;
    /// What the screen draws over its panels (the map's hider: draws in the screen's own coordinates).
    fn overlay(&self, _w: &mut MemWorld<ResHost>) -> Vec<tsl_gui::mem::Draw> {
        Vec::new()
    }
    /// The message box the last call asked for, if any (taken once).
    fn take_message(&mut self) -> Option<Message> {
        None
    }
    /// colours for the box just taken, when the screen recolours it (the panel's and the buttons'
    /// borders, the buttons' texts); taken once after `take_message`.
    fn message_colours(&mut self) -> Option<([f32; 3], [f32; 3])> {
        None
    }
    /// The message box's answer: `ok` is its OK button.
    fn answered(&mut self, _w: &mut MemWorld<ResHost>, _cx: &mut Ctx, _token: u32, _ok: bool) -> Res<Act> {
        Ok(Act::Done)
    }
    /// The panels it draws, back to front (the journal's messages over the journal).
    fn panels(&self) -> Vec<u32> {
        vec![self.panel().panel]
    }
    /// Its controls by tag (with a sub-panel's).
    fn controls(&self) -> Controls {
        self.panel().controls.clone()
    }
    /// OnPanelAdded: filled for `cx.member`.
    fn opened(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()>;
    /// The controlled member changed under the screen (ChangeCharacterToNextLivingPartyMember, then the menu bar's refresh of
    /// the screens that list the member): refilled as it is opened, unless the screen's own contents do not depend on the member.
    fn member_changed(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        self.opened(w, cx)
    }
    /// The update before Draw.
    fn update(&mut self, _w: &mut MemWorld<ResHost>, _cx: &mut Ctx) -> Res<()> {
        Ok(())
    }
    /// OnPanelRemoved where the screen's own does more than the panel's, as the menu takes it down
    /// (a switch to another screen, or the menu closed by its keys and buttons).
    fn closed(&mut self, _w: &mut MemWorld<ResHost>, _cx: &mut Ctx) -> Res<()> {
        Ok(())
    }
    /// The frame's seconds, before the update (a screen's own timers: the equipment screen's swap delay).
    fn tick(&mut self, _dt: f32) {}
    /// request on the menu bar (the equipment screen's view switch): BTN_CHANGE2 and BTN_CHANGE3 shown
    /// and enabled (true) or hidden and disabled; taken once after each call into the screen.
    fn take_member_buttons(&mut self) -> Option<bool> {
        None
    }
    /// HandleInputEvent, before the panel's own.
    fn input(&mut self, _w: &mut MemWorld<ResHost>, _cx: &mut Ctx, _event: u32) -> Res<Act> {
        Ok(Act::Pass)
    }
    /// The left button down on `c`, the control under the mouse, after its HandleLMouseDown (a list's 0x1f8 handler: the
    /// abilities screen's charts).
    fn pressed(&mut self, _w: &mut MemWorld<ResHost>, _cx: &mut Ctx, _c: u32) -> Res<()> {
        Ok(())
    }
    /// The left button released over `c` (its 0x27 event's handler).
    fn clicked(&mut self, _w: &mut MemWorld<ResHost>, _cx: &mut Ctx, _c: u32) -> Res<Act> {
        Ok(Act::Done)
    }
    /// The hover moved to `c` (the controls' event 0: the description follows the mouse).
    fn hovered(&mut self, _w: &mut MemWorld<ResHost>, _cx: &mut Ctx, _c: u32) -> Res<()> {
        Ok(())
    }
    /// The hover left `c` (the controls' event 1), to another control or to no control, before the next one's event 0.
    fn left(&mut self, _w: &mut MemWorld<ResHost>, _cx: &mut Ctx, _c: u32) -> Res<()> {
        Ok(())
    }
    /// Characters typed (an edit box).
    fn typed(&mut self, _w: &mut MemWorld<ResHost>, _cx: &mut Ctx, _text: &str) -> Res<()> {
        Ok(())
    }
}

/// Esc, the back key and the exit button close a screen (each screen's virtual method: 0x28, 0x2d
/// 0x2e, 0xdf -> ).
pub fn closes(event: u32) -> bool {
    matches!(event, EV_BACK | 0x2d | 0x2e | EV_ESCAPE)
}

/// CSWGuiInGameOptions::virtual method: the events that write the options without closing (0x35, 0x36: the
/// close events fall through to the same after ).
pub fn options_writes(event: u32) -> bool {
    matches!(event, 0x35 | 0x36)
}

/// A screen's OnPanelRemoved where it does more than the panel's: CSWGuiInGameOptions::virtual method clears
/// the active control (its dispatch table +8, SetActiveControl(0, 0)) before CSWGuiPanel::virtual method; virtual method makes the
/// first button active again at the next opening.
/// Wrapper around [`crate::gui_screens::Options`] that injects a zero-overlap `"Combos"`
/// (`BTN_COMBOBUILDER`) button neatly to the left of `BTN_EXIT` under `LB_DESC` so players can
/// launch the 2004-grid Custom Combo Builder directly from the in-game Options menu.
struct OptionsWithCombos {
    inner: crate::gui_screens::Options,
    desc: TextBox,
    btn_combos: Option<u32>,
}

impl OptionsWithCombos {
    fn new(w: &mut MemWorld<ResHost>) -> Res<Self> {
        let inner = crate::gui_screens::Options::new(w)?;
        let panel = inner.panel();
        let desc = TextBox::new(w, panel.get("LB_DESC").unwrap_or(0))?;
        let mut btn_combos = None;
        if let (Some(btn_exit), Some(btn_proto)) = (panel.get("BTN_EXIT"), panel.get("BTN_SOUND")) {
            let exit_ext = extent_of(w, btn_exit + control::EXTENT)?;
            let desc_left = panel
                .get("LB_DESC")
                .and_then(|d| extent_of(w, d + control::EXTENT).ok())
                .map(|e| e[0])
                .unwrap_or(exit_ext[0] - exit_ext[2] - 12);
            let left_col_right = panel
                .get("BTN_MODS")
                .or_else(|| panel.get("BTN_QUIT"))
                .and_then(|m| extent_of(w, m + control::EXTENT).ok())
                .map(|e| e[0] + e[2] + 8)
                .unwrap_or(desc_left);
            let gap = 8;
            let min_x = desc_left.max(left_col_right);
            let avail_w = exit_ext[0] - gap - min_x;
            if avail_w >= 48 {
                let w_btn = avail_w.min(exit_ext[2].max(96));
                let x_btn = (exit_ext[0] - gap - w_btn).max(min_x);
                let combos_ext = [x_btn, exit_ext[1], w_btn, exit_ext[3]];
                let c = w.new_control(Class::Button)?;
                let ext_at = put_extent(w, combos_ext)?;
                w.vcall(c, V_INITIALIZE_LIKE, &[ext_at, btn_proto, 1f32.to_bits()])?;
                set_text_at(w, text_params(Class::Button, c), b"Combos")?;
                w.wbits(c + control::FLAGS, control::HIGHLIGHTS, control::HIGHLIGHTS)?;
                w.tcall(
                    F_BORDER_SET_PULSING,
                    c + button::HILIGHT + tsl_gui::obj::border::PARAMS,
                    &[1, 1, 0],
                )?;
                w.tcall(F_PANEL_ADD_CONTROL, panel.panel, &[c])?;
                let left_nav = panel.get("BTN_MODS").or_else(|| panel.get("BTN_QUIT")).unwrap_or(0);
                w.w32(c + tsl_gui::obj::navigable::LEFT, left_nav)?;
                w.w32(c + tsl_gui::obj::navigable::RIGHT, btn_exit)?;
                w.w32(c + tsl_gui::obj::navigable::UP, 0)?;
                w.w32(c + tsl_gui::obj::navigable::DOWN, 0)?;
                if left_nav != 0 {
                    w.w32(left_nav + tsl_gui::obj::navigable::RIGHT, c)?;
                }
                w.w32(btn_exit + tsl_gui::obj::navigable::LEFT, c)?;
                w.reset_scratch();
                btn_combos = Some(c);
            }
        }
        Ok(Self { inner, desc, btn_combos })
    }
}

impl Screen for OptionsWithCombos {
    fn panel(&self) -> &Panel {
        self.inner.panel()
    }
    fn overlay(&self, w: &mut MemWorld<ResHost>) -> Vec<tsl_gui::mem::Draw> {
        self.inner.overlay(w)
    }
    fn take_message(&mut self) -> Option<Message> {
        self.inner.take_message()
    }
    fn message_colours(&mut self) -> Option<([f32; 3], [f32; 3])> {
        self.inner.message_colours()
    }
    fn answered(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, token: u32, ok: bool) -> Res<Act> {
        self.inner.answered(w, cx, token, ok)
    }
    fn panels(&self) -> Vec<u32> {
        self.inner.panels()
    }
    fn controls(&self) -> Controls {
        let mut out = self.inner.controls();
        if let Some(c) = self.btn_combos {
            out.push(("BTN_COMBOBUILDER".to_string(), Class::Button, c));
        }
        out
    }
    fn opened(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        self.inner.opened(w, cx)
    }
    fn member_changed(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        self.inner.member_changed(w, cx)
    }
    fn update(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        self.inner.update(w, cx)
    }
    fn closed(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        self.inner.closed(w, cx)
    }
    fn tick(&mut self, dt: f32) {
        self.inner.tick(dt);
    }
    fn take_member_buttons(&mut self) -> Option<bool> {
        self.inner.take_member_buttons()
    }
    fn input(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, event: u32) -> Res<Act> {
        self.inner.input(w, cx, event)
    }
    fn pressed(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, c: u32) -> Res<()> {
        self.inner.pressed(w, cx, c)
    }
    fn clicked(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, c: u32) -> Res<Act> {
        if self.btn_combos == Some(c) {
            return Ok(Act::OpenComboBuilder);
        }
        self.inner.clicked(w, cx, c)
    }
    fn hovered(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, c: u32) -> Res<()> {
        if self.btn_combos == Some(c) {
            return self.desc.set(
                w,
                b"Open the 2004-grid Custom Combo Builder to inspect live 3D swept hitboxes and assemble custom unarmed, single, dual, and double-blade combat chains (also F11 in-game).",
            );
        }
        self.inner.hovered(w, cx, c)
    }
    fn left(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, c: u32) -> Res<()> {
        self.inner.left(w, cx, c)
    }
    fn typed(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, text: &str) -> Res<()> {
        self.inner.typed(w, cx, text)
    }
}

fn removed(w: &mut MemWorld<ResHost>, id: ScreenId, panel: u32) -> Res<()> {
    if id == ScreenId::Options {
        w.tcall(F_PANEL_SET_ACTIVE_CONTROL, panel, &[0, 0])?;
        w.reset_scratch();
    }
    Ok(())
}

// --- the menu ---------------------------------------------------------------------------------------------

pub(crate) fn answers_nothing(_w: &mut MemWorld<ResHost>, _this: u32, _args: &[u32]) -> Res<u32> {
    Ok(0)
}

const F_PAD_IN_USE: u32 = 0x0073_eee0;
/// CSWGuiButton::Draw.
const F_BUTTON_DRAW: u32 = 0x0041_a0a0;

fn prompt_draw(w: &mut MemWorld<ResHost>, this: u32, args: &[u32]) -> Res<u32> {
    if w.ccall(F_PAD_IN_USE, &[])? & 0xff != 0 {
        w.tcall(F_BUTTON_DRAW, this, args)?;
    }
    Ok(0)
}

fn build_top(w: &mut MemWorld<ResHost>) -> Res<(Panel, [u32; 2])> {
    use tsl_render::menu_ctor::{self as port, handler};
    port::prepare(w)?;
    w.extra.insert(crate::gui_hud::CHAR_BUTTON_DRAW, crate::gui_hud::char_button_draw);
    w.extra.insert(crate::gui_hud::CHAR_BUTTON_DISPLAY_TIP, crate::gui_hud::char_button_display_tip);
    w.extra.insert(PROMPT_DRAW, prompt_draw);
    for f in [handler::PORTRAIT, handler::STEP_BACK, handler::STEP_ON, port::F_PAD_IS_PLAYSTATION, F_PAD_IN_USE].into_iter().chain(handler::TABS) {
        w.extra.insert(f, answers_nothing);
    }
    let m = w.manager;
    let p = w.ccall(tsl_gui::addr::OPERATOR_NEW, &[port::SIZE])?;
    let built = port::construct(w, p, m)?;
    let types = control_types(&mut w.host, "top_p");
    let mut controls: Controls = built
        .loads
        .iter()
        .filter(|l| types.iter().any(|t| t.0.eq_ignore_ascii_case(&l.tag)))
        .filter_map(|l| l.offset.map(|o| (l.tag.clone(), l.class, p + o)))
        .collect();
    inject_factions_top_tab(w, p, &mut controls)?;
    w.reset_scratch();
    Ok((Panel { panel: p, controls }, port::PROMPTS.map(|o| p + o)))
}

/// Shifts the 7 left vanilla top-bar tabs (`Equip..Map`) left by one tab pitch to trim the right
/// tail of `LBL_SECTITLE`, and inserts the Factions Flag tab (`LBLH_FAC` + `BTN_FAC`) cleanly
/// between `Map` and `Options`.
fn inject_factions_top_tab(w: &mut MemWorld<ResHost>, panel: u32, controls: &mut Controls) -> Res<()> {
    use tsl_render::gui_factions::{
        FLAG_ICON_POS, SHIFTED_TAB_BUTTONS, SHIFTED_TAB_LABELS, TAG_BTN_FACTIONS,
        TAG_LBLH_FACTIONS, compute_top_bar_layout,
    };
    let find = |controls: &Controls, tag: &str| {
        controls.iter().find(|c| c.0.eq_ignore_ascii_case(tag)).map(|c| c.2)
    };
    let (Some(sec), Some(btn_equ), Some(btn_inv), Some(btn_map), Some(lblh_map)) = (
        find(controls, "LBL_SECTITLE"),
        find(controls, "BTN_EQU"),
        find(controls, "BTN_INV"),
        find(controls, "BTN_MAP"),
        find(controls, "LBLH_MAP"),
    ) else {
        return Ok(());
    };
    let sec_ext = extent_of(w, sec + control::EXTENT)?;
    let equ_ext = extent_of(w, btn_equ + control::EXTENT)?;
    let inv_ext = extent_of(w, btn_inv + control::EXTENT)?;
    let map_ext = extent_of(w, btn_map + control::EXTENT)?;
    let lblh_map_ext = extent_of(w, lblh_map + control::EXTENT)?;
    let layout = compute_top_bar_layout(sec_ext, equ_ext, inv_ext, map_ext, lblh_map_ext);

    // 1. Shorten LBL_SECTITLE to make room for shifted BTN_EQU.
    let at_sec = put_extent(w, layout.sectitle_ext)?;
    w.vcall(sec, V_SET_EXTENT, &[at_sec])?;
    w.reset_scratch();

    // 2. Shift Equip..Map buttons and icon highlight labels left by one tab pitch.
    for tag in SHIFTED_TAB_BUTTONS.iter().chain(SHIFTED_TAB_LABELS.iter()) {
        if let Some(c) = find(controls, tag) {
            let mut e = extent_of(w, c + control::EXTENT)?;
            e[0] += layout.shift_x;
            let at = put_extent(w, e)?;
            w.vcall(c, V_SET_EXTENT, &[at])?;
            w.reset_scratch();
        }
    }

    // 3. Create LBLH_FAC (Flag icon label) cloned from LBLH_MAP at Map's former slot.
    let lblh_fac = w.new_control(Class::LabelHilight)?;
    let at_lh = put_extent(w, layout.lblh_fac_ext)?;
    w.vcall(lblh_fac, V_INITIALIZE_LIKE, &[at_lh, lblh_map, 1f32.to_bits()])?;
    // Stretch 256x256 pr_rep_flag_pos.tga cleanly into the 36x36 (scaled) icon slot.
    w.wbits(lblh_fac + label::BORDER + BORDER_PARAMS + 0x20, 3, 2)?;
    w.wbits(lblh_fac + label::HILIGHT + BORDER_PARAMS + 0x20, 3, 2)?;
    set_fill_at(w, lblh_fac + label::BORDER + BORDER_PARAMS, FLAG_ICON_POS)?;
    set_fill_at(w, lblh_fac + label::HILIGHT + BORDER_PARAMS, FLAG_ICON_POS)?;
    w.tcall(F_PANEL_ADD_CONTROL, panel, &[lblh_fac])?;
    w.reset_scratch();

    // 4. Create BTN_FAC (clickable tab frame) cloned from BTN_MAP on top of LBLH_FAC.
    let btn_fac = w.new_control(Class::Button)?;
    let at_bf = put_extent(w, layout.btn_fac_ext)?;
    w.vcall(btn_fac, V_INITIALIZE_LIKE, &[at_bf, btn_map, 1f32.to_bits()])?;
    w.wbits(btn_fac + control::FLAGS, control::HIGHLIGHTS, 0)?;
    // Explicitly clear BTN_MAP's inherited "Map" tooltip strref/key and set "Factions".
    w.w32(btn_fac + control::TOOLTIP_STRREF, 0)?;
    w.w32(btn_fac + control::TOOLTIP_KEY, 0)?;
    tsl_gui::world::World::exo_set(w, btn_fac + control::TOOLTIP_TEXT, Some(b"Factions"))?;
    w.tcall(F_PANEL_ADD_CONTROL, panel, &[btn_fac])?;
    w.reset_scratch();

    controls.push((TAG_LBLH_FACTIONS.to_string(), Class::LabelHilight, lblh_fac));
    controls.push((TAG_BTN_FACTIONS.to_string(), Class::Button, btn_fac));
    Ok(())
}

/// AspyrFloatingButtonIcon::virtual method.
const PROMPT_DRAW: u32 = 0x0076_1280;

/// The tabs' tooltips and hot keys as the constructor sets them (tooltip strref, key event; menu_ctor.rs
/// TAB_TOOLTIPS writes them, a test ties the two), in the constructor's BTN_ order, and the screen each tab's handler
/// opens.
const TAB_TOOLTIPS: [(&str, u32, u32, ScreenId); 8] = [
    ("BTN_EQU", 0x7a9b, 0xd1, ScreenId::Equip),
    ("BTN_INV", 0xbded, 0xd2, ScreenId::Inventory),
    ("BTN_CHAR", 0xbe8e, 0xd3, ScreenId::Character),
    ("BTN_MAP", 0x7db5, 0xd7, ScreenId::Map),
    ("BTN_ABI", 0xbdef, 0xd4, ScreenId::Abilities),
    ("BTN_JOU", 0xbdf3, 0xd6, ScreenId::Journal),
    ("BTN_OPT", 0x0630, 0xd8, ScreenId::Options),
    ("BTN_MSG", 0xbdf1, 0xd5, ScreenId::Party),
];

/// The in-game menu: its top panel and the screens made so far.
pub struct InGameMenu {
    pub top: Panel,
    screens: Vec<Option<Box<dyn Screen>>>,
    /// The screen up (None: the menu is closed).
    pub current: Option<ScreenId>,
    /// The last screen shown: opening without a screen shows it again.
    last: ScreenId,
    /// The party member the screens show (an index into the party).
    member: usize,
    tables: Tables,
    entry_vtable: u32,
    /// Lines for the log, taken by `take_log`.
    log: Vec<String>,
    /// A screen's message box up over the menu (CGuiInGame CSWGuiMessageBox, AddPanel(1, 1)).
    msgbox: Option<MsgBox>,
    /// The control under the mouse last time (a hover change fires the screen's `hovered`).
    hover: u32,
    /// A level up up over the menu (CSWGuiLevelUpCharGen, AddPanel(3, 1)): it takes the input
    /// until it is over; its message then goes to the simulation.
    pub levelup: Option<Box<crate::gui_chargen::Chargen>>,
    /// The save and load screen over the screen up (the modal panel Load Game and Save Game
    /// add); while it is up it has the input and is all that is drawn.
    modal: Option<Box<crate::gui_saveload::InMenu>>,
    /// The options screens over the options screen, the last one up and taking the input.
    subs: Vec<crate::gui_options::Sub>,
    /// CClientOptions as the screens change it.
    pub options: crate::client_options::ClientOptions,
    /// The ini the options are written to when the options screen closes (None: kept for the
    /// session). Never the install's own file unless the caller says so.
    pub ini: Option<std::path::PathBuf>,
    /// The saves folder it lists (`--saves`).
    pub saves: std::path::PathBuf,
    /// What it decided, for the caller (play_ui.rs).
    requests: Vec<Request>,
    /// A box the menu bar itself wants up (the portrait buttons' 0x1d45f while the party selection is up), taken by
    /// `pump_message` before the screen's.
    bar_message: Option<Message>,
    prompts: [u32; 2],
    /// What virtual method last did (the prompts' bits and the pulses), logged when it changes.
    bar_frame: Option<String>,
    /// Party member creature ID that was selected right before the menu closed (`close_in`),
    /// consumed by `PlayUi::after_menu` to make whoever was selected in the menu the live controlled leader.
    last_closed_member: Option<u32>,
}

impl InGameMenu {
    /// The top panel built (not added) by the menu bar's constructor and the item entry class registered.
    pub fn new(w: &mut MemWorld<ResHost>) -> Res<InGameMenu> {
        let (top, prompts) = build_top(w)?;
        // The HUD's indicators the update leaves hidden here.
        for t in ["LBL_LEVELUP1", "LBL_DEBILATATED1", "LBL_DISABLED1", "LBL_CMBTEFCTINC1", "LBL_CMBTEFCTRED1"] {
            set_visible(w, &top, t, false)?;
        }
        let entry_vtable = entry_vtable(w)?;
        w.reset_scratch();
        Ok(InGameMenu { top, screens: (0..ScreenId::ALL.len()).map(|_| None).collect(), current: None, last: ScreenId::Equip, member: 0, tables: Tables::default(), entry_vtable, log: Vec::new(), hover: 0, levelup: None, modal: None, subs: Vec::new(), options: Default::default(), ini: None, saves: std::path::PathBuf::new(), requests: Vec::new(), msgbox: None, bar_message: None, prompts, bar_frame: None, last_closed_member: None })
    }

    /// Consumes the party member ObjectId that was selected in the menu immediately before closing.
    pub fn take_closed_member(&mut self) -> Option<u32> {
        self.last_closed_member.take()
    }

    /// CSWGuiInGameMenu::virtual method (menu_ctor.rs `update15`, as menu_bar.rs' pure functions over the
    /// simulation: a unit test ties the two together): the pad prompts' visible bits (the first with a party of more than
    /// one; on the equipment screen in 003EBO the second instead) and the inventory and journal tabs' pulsing borders
    /// (LBLH_INV's while a party item is new: the items' NEW flag stands for the party repository's new count, which
    /// tsl-sim does not keep; LBLH_JOU's never: redemption keeps no client journal mirror). The prompts draw only with a pad
    /// in use (`prompt_draw`): never here. Logged when what it does changes.
    fn bar_update15(&mut self, w: &mut MemWorld<ResHost>, runner: &Runner) -> Res<()> {
        use tsl_render::menu_bar::{self, Frame, Pulse};
        const NEW: u32 = tsl_world::item::flags::NEW;
        let f = Frame {
            prologue: runner.server.module.name.eq_ignore_ascii_case("003EBO"),
            party_size: Some(menu_data::party(runner).len() as i32),
            screen: self.current.unwrap_or(self.last).index() as i32,
            has_party_items: runner.server.party.items.iter().any(|i| i.flags & NEW != 0),
            journal_changed: false,
        };
        let (first, second) = menu_bar::pad_prompts(&f);
        for (p, on) in self.prompts.iter().zip([first, second]) {
            w.wbits(p + control::FLAGS, control::VISIBLE, if on { control::VISIBLE } else { 0 })?;
        }
        let labels = [self.top.get("LBLH_INV"), self.top.get("LBLH_JOU")];
        let pulsing = |w: &mut MemWorld<ResHost>, l: Option<u32>| -> Res<bool> { Ok(match l { Some(l) => (w.r32(l + 0x74 + 0x20)? >> 2) & 1 != 0, None => false }) };
        let (inv, jou) = (pulsing(w, labels[0])?, pulsing(w, labels[1])?);
        let pulses = menu_bar::pulses(&f, inv, jou);
        for (l, pulse) in labels.iter().zip([pulses.0, pulses.1]) {
            let args = match pulse {
                Pulse::Start => [1, 0, 1],
                Pulse::Stop => [0, 0, 0],
                Pulse::Keep => continue,
            };
            if let Some(l) = l {
                w.tcall(F_BORDER_SET_PULSING, l + 0x74, &args)?;
            }
        }
        w.reset_scratch();
        let line = format!("menu: virtual method: prompts {first} {second}, LBLH_INV {:?}, LBLH_JOU {:?}", pulses.0, pulses.1);
        if self.bar_frame.as_deref() != Some(line.as_str()) {
            self.log.push(line.clone());
            self.bar_frame = Some(line);
        }
        Ok(())
    }

    pub fn is_open(&self) -> bool {
        self.current.is_some()
    }

    pub fn take_log(&mut self) -> Vec<String> {
        std::mem::take(&mut self.log)
    }

    /// The screen's own draws over its panels (Screen::overlay) while it is the one up.
    pub fn overlay_draws(&self, w: &mut MemWorld<ResHost>) -> Vec<tsl_gui::mem::Draw> {
        if !self.subs.is_empty() || self.modal.is_some() || self.levelup.is_some() || self.msgbox.is_some() {
            return Vec::new();
        }
        match self.current.and_then(|s| self.screens[s.index()].as_ref()) {
            Some(s) => s.overlay(w),
            None => Vec::new(),
        }
    }

    /// The menu drawn: each of its panels back to front (CSWGuiPanel::Draw with the frame's seconds), a level up's
    /// chart cells right after the panel they belong to (the feats' and powers' CSWGuiSkillFlow items, gui_chargen.rs
    /// `overlay_for`: a box in front covers them), then the screen's own draws (the map's hider). The window's menu
    /// (gui.rs `frame`) draws the same; `--play` drew the panels alone, so the powers list stood empty in a level up
    /// opened from the sheet (the Peragus scout's l11.png) though its 25 lines were there.
    pub fn draw(&self, w: &mut MemWorld<ResHost>, dt: f32) -> Res<Vec<tsl_gui::mem::Draw>> {
        let mut out = Vec::new();
        for p in self.panels() {
            w.tcall(crate::gui::F_PANEL_DRAW, p, &[dt.to_bits()])?;
            w.reset_scratch();
            out.extend(w.take_draws());
            if let Some(l) = &self.levelup {
                out.extend(l.overlay_for(w, p));
            }
        }
        out.extend(self.overlay_draws(w));
        Ok(out)
    }

    /// The panels to draw, back to front: the screen's, then the menu.
    pub fn panels(&self) -> Vec<u32> {
        let mut v = self.screen_panels();
        v.extend(self.msgbox.map(|m| m.panel));
        v
    }

    fn screen_panels(&self) -> Vec<u32> {
        if let Some(s) = self.subs.last() {
            return s.panels();
        }
        if let Some(m) = &self.modal {
            return m.panels();
        }
        match self.current.and_then(|s| self.screens[s.index()].as_ref()) {
            Some(s) => {
                let mut p = s.panels();
                p.push(self.top.panel);
                if let Some(l) = &self.levelup {
                    p.extend(l.panels());
                }
                p
            }
            None => Vec::new(),
        }
    }

    /// The screen up and its controls (for what the mouse is over).
    pub fn controls(&self) -> Vec<(String, Class, u32)> {
        if let Some(m) = self.msgbox {
            let mut v = vec![("BTN_OK".to_string(), Class::Button, m.ok)];
            if m.allow_cancel {
                v.push(("BTN_CANCEL".to_string(), Class::Button, m.cancel));
            }
            return v;
        }
        if let Some(l) = &self.levelup {
            return l.controls();
        }
        if let Some(s) = self.subs.last() {
            return s.controls();
        }
        if let Some(m) = &self.modal {
            return m.controls();
        }
        let mut out = self.top.controls.clone();
        if let Some(s) = self.current.and_then(|s| self.screens[s.index()].as_ref()) {
            out.extend(s.controls());
        }
        out
    }

    pub(crate) fn member_id(&self, runner: &Runner) -> u32 {
        let party = menu_data::party(runner);
        party.get(self.member.min(party.len().saturating_sub(1))).copied().unwrap_or(tsl_nwscript::commands::INVALID)
    }

    /// UpdateCreatedInGameGUI's construction of a screen.
    fn make(&mut self, w: &mut MemWorld<ResHost>, id: ScreenId) -> Res<()> {
        if self.screens[id.index()].is_some() {
            return Ok(());
        }
        let s: Box<dyn Screen> = match id {
            ScreenId::Equip => Box::new(crate::gui_equip::Equip::new(w, self.entry_vtable)?),
            ScreenId::Inventory => Box::new(crate::gui_inventory::Inventory::new(w, self.entry_vtable)?),
            ScreenId::Character => Box::new(crate::gui_character::Character::new(w)?),
            ScreenId::Abilities => Box::new(crate::gui_character::Abilities::new(w)?),
            ScreenId::Party => Box::new(crate::gui_party::PartySelection::new(w)?),
            ScreenId::Journal => Box::new(crate::gui_journal::Journal::new(w)?),
            ScreenId::Map => Box::new(crate::gui_screens::Map::new(w)?),
            ScreenId::Options => Box::new(OptionsWithCombos::new(w)?),
            ScreenId::Factions => Box::new(FactionsScreen::new(w)?),
        };
        // Keep every screen's top-left title label centered inside the shortened LBL_SECTITLE pill.
        if let Some(sec) = self.top.get("LBL_SECTITLE") {
            let sec_ext = extent_of(w, sec + control::EXTENT)?;
            for tag in tsl_render::gui_factions::SCREEN_TITLE_TAGS {
                if let Some(title) = s.panel().get(tag) {
                    let cur = extent_of(w, title + control::EXTENT)?;
                    let clamped = tsl_render::gui_factions::clamp_title_extent(sec_ext, cur);
                    let at = put_extent(w, clamped)?;
                    w.vcall(title, V_SET_EXTENT, &[at])?;
                    w.reset_scratch();
                }
            }
        }
        self.screens[id.index()] = Some(s);
        Ok(())
    }

    /// Runs `f` on the screen up with the context.
    fn with_screen<R>(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player, f: impl FnOnce(&mut dyn Screen, &mut MemWorld<ResHost>, &mut Ctx) -> Res<R>) -> Res<Option<R>> {
        let Some(id) = self.current else { return Ok(None) };
        let member = self.member_id(runner);
        let screen: &mut dyn Screen = match self.subs.last_mut() {
            Some(s) => s,
            None => match self.modal.as_mut() {
            Some(m) => m.as_mut(),
            None => match self.screens[id.index()].as_mut() {
                Some(s) => s.as_mut(),
                None => return Ok(None),
            },
            },
        };
        let mut cx = Ctx { runner, tables: &mut self.tables, player, member, log: &mut self.log, requests: &mut self.requests, options: &mut self.options };
        let out = f(screen, w, &mut cx);
        if let Some(on) = screen.take_member_buttons() {
            self.member_buttons(w, on)?;
        }
        out.map(Some)
    }

    /// -> on the menu bar: BTN_CHANGE2's and BTN_CHANGE3's visible flag (bit 1) and
    /// their dispatch table (enabled), both `on`.
    fn member_buttons(&mut self, w: &mut MemWorld<ResHost>, on: bool) -> Res<()> {
        for tag in ["BTN_CHANGE2", "BTN_CHANGE3"] {
            if let Some(c) = self.top.get(tag) {
                w.wbits(c + control::FLAGS, control::VISIBLE, if on { control::VISIBLE } else { 0 })?;
                w.vcall(c, V_SET_ENABLED, &[u32::from(on)])?;
            }
        }
        w.reset_scratch();
        Ok(())
    }

    /// ShowSWInGameGui: the screen (None: the last one) and the menu up, the screen
    /// filled; the HUD is the caller's to take down.
    pub fn open(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player, screen: Option<ScreenId>) -> Res<()> {
        let id = screen.unwrap_or(self.last);
        if self.current.is_some() {
            return self.switch(w, runner, player, id);
        }
        // Always open on the active controlled party leader (`controlled_creature`) rather than a
        // stale portrait slot left over from a previous menu visit or party-leader switch.
        let party = menu_data::party(runner);
        let controlled = runner.server.party.controlled_creature();
        self.member = party.iter().position(|&id| id == controlled).unwrap_or(0);
        self.last_closed_member = None;
        self.make(w, id)?;
        let m = w.manager;
        let sp = self.screens[id.index()].as_ref().map(|s| s.panel().panel).unwrap_or(0);
        w.tcall(F_ADD_PANEL, m, &[self.top.panel, 0, 1])?;
        w.tcall(F_ADD_PANEL, m, &[sp, 2, 1])?;
        w.tcall(F_SEND_PANEL_TO_BACK, m, &[sp])?;
        w.reset_scratch();
        self.current = Some(id);
        self.last = id;
        self.activate_tab(w, id)?;
        self.update_top(w, runner, player)?;
        self.bar_update15(w, runner)?;
        self.with_screen(w, runner, player, |s, w, cx| s.opened(w, cx))?;
        let name = crate::gui_menu::member_name(runner, self.member_id(runner));
        self.log.insert(0, format!("menu {} up for {name}", id.name()));
        self.refresh_hover(w, runner, player)?;
        Ok(())
    }

    /// CSWGuiInGameMenu::SetActiveControlID(screen, 0): the panel's control at the screen's
    /// index made its active control. LoadControl put each control at its.gui ID, and the tabs' labels have the IDs
    /// 0 to 7 in the screens' order (LBLH_EQU, INV, CHA, ABI, MSG, JOU, MAP, OPT), so the screen's own tab label lights.
    fn activate_tab(&mut self, w: &mut MemWorld<ResHost>, id: ScreenId) -> Res<()> {
        if id == ScreenId::Factions {
            if let Some(lblh) = self.top.get(tsl_render::gui_factions::TAG_LBLH_FACTIONS) {
                w.tcall(F_PANEL_SET_ACTIVE_CONTROL, self.top.panel, &[lblh, 0])?;
            }
        } else {
            tsl_render::menu_ctor::set_active_control_id(w, self.top.panel, id.index() as i32, 0)?;
        }
        let active = w.r32(self.top.panel + tsl_gui::obj::panel::ACTIVE)?;
        let tag = self.top.tag(active).unwrap_or("none").to_string();
        self.log.push(format!("menu: SetActiveControlID({}): {tag} active", id.index()));
        w.reset_scratch();
        Ok(())
    }

    /// Another screen in the same menu:
    /// UpdateCreatedInGameGUI(old, new), the old panel out, the new one in at the back.
    pub fn switch(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player, id: ScreenId) -> Res<()> {
        let Some(old) = self.current else { return self.open(w, runner, player, Some(id)) };
        if old == id {
            return Ok(());
        }
        self.make(w, id)?;
        if self.subs.is_empty() && self.modal.is_none() {
            self.with_screen(w, runner, player, |s, w, cx| s.closed(w, cx))?;
        }
        let m = w.manager;
        if let Some(s) = self.screens[old.index()].as_ref() {
            w.tcall(F_REMOVE_PANEL, m, &[s.panel().panel])?;
            removed(w, old, s.panel().panel)?;
        }
        let sp = self.screens[id.index()].as_ref().map(|s| s.panel().panel).unwrap_or(0);
        w.tcall(F_ADD_PANEL, m, &[sp, 2, 1])?;
        w.tcall(F_SEND_PANEL_TO_BACK, m, &[sp])?;
        w.reset_scratch();
        self.current = Some(id);
        self.last = id;
        self.activate_tab(w, id)?;
        self.update_top(w, runner, player)?;
        self.bar_update15(w, runner)?;
        self.with_screen(w, runner, player, |s, w, cx| s.opened(w, cx))?;
        let name = member_name(runner, self.member_id(runner));
        self.log.insert(0, format!("menu {} up for {name}", id.name()));
        self.refresh_hover(w, runner, player)?;
        Ok(())
    }

    /// with the screen's own virtual method first (`Screen::closed`), for the closes the menu's keys and
    /// buttons make.
    pub fn close_in(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player) -> Res<()> {
        let selected_member = self.member_id(runner);
        if self.subs.is_empty() && self.modal.is_none() {
            self.with_screen(w, runner, player, |s, w, cx| s.closed(w, cx))?;
        }
        self.last_closed_member = (selected_member != tsl_nwscript::commands::INVALID).then_some(selected_member);
        self.close(w)
    }

    /// : the screen and the menu down (the HUD is the caller's to put back).
    pub fn close(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        self.close_modal(w)?;
        while !self.subs.is_empty() {
            self.close_sub(w)?;
        }
        if self.current == Some(ScreenId::Options) {
            self.save_options();
        }
        let Some(id) = self.current.take() else { return Ok(()) };
        let m = w.manager;
        if let Some(s) = self.screens[id.index()].as_ref() {
            w.tcall(F_REMOVE_PANEL, m, &[s.panel().panel])?;
            removed(w, id, s.panel().panel)?;
        }
        w.tcall(F_REMOVE_PANEL, m, &[self.top.panel])?;
        w.reset_scratch();
        self.log.push(format!("menu closed ({})", id.name()));
        self.member = 0;
        self.hover = 0;
        Ok(())
    }

    /// Controller RT/LT party-member switching while an in-game menu screen (Character, Inventory,
    /// Equipment, Abilities, etc.) is open without a message box, level-up, modal, or options
    /// sub-screen on top.
    pub fn switch_member(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player, forward: bool) -> Res<bool> {
        if !self.is_open()
            || self.msgbox.is_some()
            || self.levelup.is_some()
            || self.modal.is_some()
            || !self.subs.is_empty()
        {
            return Ok(false);
        }
        if menu_data::party(runner).len() <= 1 {
            return Ok(false);
        }
        crate::ui_audio::with(|a| a.gui_sound(1));
        self.change_member(w, runner, player, forward)?;
        Ok(true)
    }

    /// The next (or previous) party member shown (ChangeCharacterToNextLivingPartyMember changes
    /// the controlled character in the game; here the screens follow the member, the player's
    /// creature stays the leader: the viewer has one body to drive).
    fn change_member(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player, forward: bool) -> Res<()> {
        let n = menu_data::party(runner).len().max(1);
        self.member = if forward { (self.member + 1) % n } else { (self.member + n - 1) % n };
        self.update_top(w, runner, player)?;
        self.with_screen(w, runner, player, |s, w, cx| s.opened(w, cx))?;
        let name = member_name(runner, self.member_id(runner));
        self.log.push(format!("menu member {} ({name})", self.member));
        Ok(())
    }

    /// CClientExoAppInternal::ChangeCharacterToNextLivingPartyMember(0, 0, steps) over the party shown (menu_bar.rs
    /// `next_living`): where the controlled member ends up and whether it changed. A member is living unless dead or a
    /// party member below 1 hit point (hud_frame's reads of it).
    fn living_step(&self, runner: &mut Runner, steps: u8) -> (usize, bool) {
        let party = menu_data::party(runner);
        let living: Vec<bool> = party
            .iter()
            .map(|&id| crate::hud_frame::member_rules(runner, id).is_none_or(|(m, _)| !(m.dead || (m.party_member && m.hp.0 < 1))))
            .collect();
        let start = self.member.min(party.len().saturating_sub(1));
        tsl_render::menu_bar::next_living(party.len(), start, steps, |i| living.get(i).copied().unwrap_or(true))
    }

    /// The messages screen's 0x2a (and the options screen's): PlayGuiSound(1) then ChangeCharacterToNextLivingPartyMember(0, 0, 1).
    fn change_living(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player) -> Res<()> {
        let m = w.manager;
        w.tcall(0x0041_22a0, m, &[1])?;
        w.reset_scratch();
        let (to, _) = self.living_step(runner, 1);
        self.member = to;
        self.update_top(w, runner, player)?;
        self.with_screen(w, runner, player, |s, w, cx| s.member_changed(w, cx))?;
        let name = member_name(runner, self.member_id(runner));
        self.log.push(format!("menu member {} ({name})", self.member));
        Ok(())
    }

    pub(crate) fn act(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player, act: Act) -> Res<()> {
        match act {
            Act::Close if !self.subs.is_empty() => self.close_sub(w),
            Act::Close if self.modal.is_some() => self.close_modal(w),
            Act::Options(kind) => self.open_sub(w, runner, player, kind),
            // Only the main menu's Graphics screen reaches the Resolution screen.
            Act::ResolutionDone => self.close_sub(w),
            Act::Close => self.close_in(w, runner, player),
            Act::SaveLoad(save) => self.open_saveload(w, runner, player, save),
            Act::NextMember => self.change_member(w, runner, player, true),
            Act::NextLiving => self.change_living(w, runner, player),
            Act::Member(id) => match menu_data::party(runner).iter().position(|&p| p == id) {
                Some(i) if i != self.member => {
                    let n = menu_data::party(runner).len().max(1);
                    let forward = (i + n - self.member) % n <= n / 2;
                    while self.member != i {
                        self.change_member(w, runner, player, forward)?;
                    }
                    Ok(())
                }
                _ => Ok(()),
            },
            Act::LevelUp => self.open_level_up(w, runner, player),
            Act::SaveOptions => {
                self.save_options();
                Ok(())
            }
            Act::OpenRedemptionMenu => {
                self.requests.push(Request::OpenRedemptionMenu);
                self.close_in(w, runner, player)
            }
            Act::OpenComboBuilder => {
                self.requests.push(Request::OpenComboBuilder);
                self.close_in(w, runner, player)
            }
            Act::Pass | Act::Done => Ok(()),
        }
    }

    /// CSWGuiInGameMenu::virtual method, the parts shown here: the member's portrait
    /// vitality and Force bars, name (tokens substituted), classes and levels; the other
    /// members' portraits with their change buttons, shown for as many as the party has.
    fn update_top(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player) -> Res<()> {
        let id = self.member_id(runner);
        let party = menu_data::party(runner);
        let top = &self.top;
        // The bars: (vitality: GetMaxHitPoints(1), GetCurrentHitPoints(0), the colour by poison) and
        // (Force: the stats' current plus bonus over GetMaxForcePoints, a maximum of 0 shown as 1 and 0)
        // the status takes (tsl-render's menu_bar.rs: the flags and the icon counts of the member).
        let member = crate::hud_frame::member_rules(runner, id);
        if let Some((m, _)) = &member {
            let portrait = menu_data::creature(runner, id).map(|c| menu_data::alignment_portrait(runner, c)).unwrap_or_default();
            set_fill(w, top, "LBL_CHAR1", &portrait)?;
            let (vit_cur, vit_max) = m.hp;
            let (force_max, force_cur) = tsl_render::hud_rules::force_bar(m.force.0, m.force.1);
            if let Some(b) = top.get("PB_VIT1") {
                w.tcall(F_PROGRESS_SET_MAX, b, &[i32::from(vit_max) as u32])?;
                w.tcall(F_PROGRESS_SET_CUR, b, &[i32::from(vit_cur) as u32])?;
                let colour = if m.poisoned { tsl_render::hud_rules::POISONED_COLOR } else { tsl_render::hud_rules::VITALITY_COLOR };
                for (k, c) in colour.iter().enumerate() {
                    w.w32(b + tsl_gui::obj::progress::PROGRESS + tsl_gui::obj::border::COLOR + 4 * k as u32, *c)?;
                }
            }
            if let Some(b) = top.get("PB_FORCE1") {
                w.tcall(F_PROGRESS_SET_MAX, b, &[force_max as u32])?;
                w.tcall(F_PROGRESS_SET_CUR, b, &[force_cur as u32])?;
            }
            // : LBL_DEBILATATED1, LBL_DISABLED1 and LBL_LEVELUP1 by the status flags.
            let (flags, _good, _bad) = tsl_render::menu_bar::member_slot_args(m);
            for (tag, on) in tsl_render::hud_rules::slot_controls(true, flags) {
                set_visible(w, top, &format!("{tag}1"), on)?;
            }
        }
        if let Some(c) = menu_data::creature(runner, id) {
            let mut name = menu_data::loc_text(&w.host, &c.stats.first_name);
            let last = menu_data::loc_text(&w.host, &c.stats.last_name);
            if !last.is_empty() {
                name.push(b' ');
                name.extend_from_slice(&last);
            }
            let name = menu_data::parsed(&mut w.host, &name, player);
            set_text(w, top, "LBL_CHARNAME", &name)?;
            let rules = &c.stats.rules;
            let classes: Vec<(u8, u8)> = (0..rules.class_count.min(2)).map(|i| (rules.classes[i as usize].class, rules.classes[i as usize].level)).collect();
            for slot in 0..2 {
                let (n, l) = match classes.get(slot) {
                    Some(&(_, level)) => (
                        menu_data::class_name_for_runner(&w.host, &mut self.tables, runner, c, slot),
                        level.to_string().into_bytes(),
                    ),
                    None => (Vec::new(), Vec::new()),
                };
                set_text(w, top, &format!("LBL_TOP_CLASS{}", slot + 1), &n)?;
                set_text(w, top, &format!("LBL_TOP_CLASS{}LEVEL", slot + 1), &l)?;
            }
        }
        // The other members, in party order after the one shown.
        // The switch on the party's size is menu_bar.rs' `other_slots`: LBL_CHAR, LBL_BACK and BTN_CHANGE shown with the member
        // LBL_LEVELUP by CanLevelUp; a party of more than three leaves them as they were.
        // CSWParty::SetLeader turns the array left until the new leader is first: the slots are the members after the one shown, round.
        let at = self.member.min(party.len().saturating_sub(1));
        let others: Vec<u32> = tsl_render::menu_bar::slot_order(party.len(), at).into_iter().map(|i| party[i]).collect();
        let can_level = |runner: &mut Runner, k: usize| others.get(k).is_some_and(|&o| tsl_sim::levelup::can_level_up(runner, o).unwrap_or(false));
        let marks = [can_level(runner, 0), can_level(runner, 1)];
        if let Some(slots) = tsl_render::menu_bar::other_slots(party.len() as i32, marks) {
            for (k, n) in [(0usize, 2), (1, 3)] {
                let s = slots[k];
                set_visible(w, top, &format!("LBL_CHAR{n}"), s.portrait)?;
                set_visible(w, top, &format!("LBL_BACK{n}"), s.back)?;
                set_visible(w, top, &format!("BTN_CHANGE{n}"), s.change)?;
                set_visible(w, top, &format!("LBL_LEVELUP{n}"), s.level_up)?;
                if let (true, Some(&o)) = (s.portrait, others.get(k)) {
                    // (&out, 1) as for the member shown: the alignment variant.
                    let portrait = menu_data::creature(runner, o).map(|c| menu_data::alignment_portrait(runner, c)).unwrap_or_default();
                    set_fill(w, top, &format!("LBL_CHAR{n}"), &portrait)?;
                }
            }
        }
        w.reset_scratch();
        Ok(())
    }

    /// : the level up for the member shown (gui_levelup.rs), its screens over the
    /// menu.
    fn open_level_up(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player) -> Res<()> {
        let _ = player;
        let id = self.member_id(runner);
        let (Some(c), Some(sheet)) = (menu_data::creature(runner, id).cloned(), menu_data::sheet(runner, id)) else { return Ok(()) };
        let name = member_name(runner, id).into_bytes();
        let portrait = menu_data::alignment_portrait(runner, &c);
        let und_tier = tsl_sim::undivided::undivided_tier(&runner.server, id);
        let is_exile = tsl_sim::undivided::exile_id(&runner.server) == Some(id);
        let und_prestige = tsl_sim::undivided_prestige::is_undivided_prestige_eligible(&runner.server, id);
        let und_archetype = if is_exile {
            tsl_sim::undivided_prestige::active_undivided_prestige(&runner.server)
        } else {
            None
        };
        match crate::gui_chargen::Chargen::level_up_with_undivided_prestige(
            w,
            &c,
            name,
            &portrait,
            sheet.vitality.1 as i16,
            sheet.force.map_or(0, |f| f.1) as i16,
            sheet.defense as i16,
            und_tier,
            und_prestige,
            und_archetype,
        ) {
            Ok(l) => {
                self.log.extend(l.said.iter().map(|s| format!("levelup: {s}")));
                self.levelup = Some(Box::new(l));
            }
            Err(e) => self.log.push(format!("levelup: {e}")),
        }
        Ok(())
    }

    /// After the level up's input: when it is over, its message to the simulation
    /// (HandlePlayerToServerLevelUpMessage) and the screen filled again.
    fn level_up_after(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player) -> Res<()> {
        let Some(l) = self.levelup.as_mut() else { return Ok(()) };
        self.log.extend(l.said.drain(..).map(|s| format!("levelup: {s}")));
        let Some(state) = l.levelup.as_ref().filter(|s| s.over) else { return Ok(()) };
        let (id, frame) = (state.id, state.frame.clone());
        self.levelup = None;
        if let Some(frame) = frame {
            match tsl_sim::levelup::frame(runner, id, &frame) {
                Some(Ok(r)) => self.log.push(format!("levelup: the server levelled {}: level {:?}", r.levelled, tsl_sim::levelup::creature_level(runner, id))),
                other => self.log.push(format!("levelup: the server: {other:?}")),
            }
        }
        self.with_screen(w, runner, player, |s, w, cx| s.opened(w, cx))?;
        Ok(())
    }

    /// Each frame while up: the screen's update.
    pub fn frame(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player) -> Res<()> {
        self.frame_dt(w, runner, player, 0.0)
    }

    /// The same with the frame's seconds for the screen's timers (`Screen::tick`) first.
    pub fn frame_dt(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player, dt: f32) -> Res<()> {
        self.with_screen(w, runner, player, |s, w, cx| {
            s.tick(dt);
            s.update(w, cx)
        })?;
        // CSWGuiInGameMenu::virtual method runs every frame the menu's panel is up: the member's portrait, bars
        // name, classes and levels and the level-up marks are read again from the server creature each time, so a level
        // up finished over the sheet shows its new class level and loses the mark at once (they were set only when the
        // menu opened or the member changed: after the level up the sheet still read "Jedi Sentinel 1" with the arrow).
        if self.current.is_some() {
            self.update_top(w, runner, player)?;
            // The menu bar's own virtual method, each frame while it is up.
            self.bar_update15(w, runner)?;
        }
        Ok(())
    }

    fn item_events(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player, events: Vec<(u32, u32, u32)>) -> Res<()> {
        if events.is_empty() || self.levelup.is_some() || self.msgbox.is_some() {
            return Ok(());
        }
        let controls = self.controls();
        let named: Vec<u32> = controls.iter().map(|t| t.2).collect();
        let listboxes: Vec<u32> = controls.iter().filter(|t| t.1 == Class::ListBox).map(|t| t.2).collect();
        for (c, event, _flag) in events {
            // A list box's item: held by a list box, not by a panel, and none of the menu's
            // named panel controls (SaveLoad exposes LB_GAMES rows as `ROW{i}` in `controls`, whose
            // parent is the ListBox `LB_GAMES`).
            let parent = w.r32(c + control::PARENT)?;
            let is_list_item = parent != 0 && listboxes.contains(&parent);
            if (!is_list_item && named.contains(&c)) || parent == 0 || !named.contains(&parent) {
                continue;
            }
            match event {
                0 => {
                    self.with_screen(w, runner, player, |s, w, cx| s.hovered(w, cx, c))?;
                }
                1 => {
                    self.with_screen(w, runner, player, |s, w, cx| s.left(w, cx, c))?;
                }
                0x27 => {
                    let act = self.with_screen(w, runner, player, |s, w, cx| s.clicked(w, cx, c))?.unwrap_or(Act::Done);
                    self.act(w, runner, player, act)?;
                    self.pump_message(w, runner, player)?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// A key's input event: the hot keys switch or close, Q and E step through the tabs, Tab
    /// changes the member, the rest goes to the screen and then to its panel.
    pub fn input(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player, event: u32) -> Res<()> {
        let Some(current) = self.current else { return Ok(()) };
        if self.levelup.is_some() {
            if matches!(event, EV_WHEEL_UP | EV_WHEEL_DOWN) {
                // CSWGuiManager::HandleMouseWheel: scrolls LB_FEATS, LB_POWERS, LB_DESC, LB_SKILLS.
                let delta: i32 = if event == EV_WHEEL_UP { 120 } else { -120 };
                let m = w.manager;
                let _ = w.tcall(0x0041_34a0, m, &[delta as u32]);
                w.reset_scratch();
                return Ok(());
            }
            // The level up's screens take the game's events (gui_chargen_events.rs): the menu's Escape is their back, its
            // arrows (0x33, 0x34) the screens' left and right (0x2f, 0x30).
            let event = match event {
                EV_ESCAPE => EV_BACK,
                EV_LEFT => 0x2f,
                EV_RIGHT => 0x30,
                EV_UP => 0x31,
                EV_DOWN => 0x32,
                e => e,
            };
            if let Some(l) = self.levelup.as_mut() {
                l.event(w, event, 1)?;
            }
            return self.level_up_after(w, runner, player);
        }
        // A message box takes the input: accept is OK, the back keys Cancel (OK when it has no Cancel).
        if let Some(m) = self.msgbox {
            match event {
                EV_ACCEPT | 0x2d => self.answer_message(w, runner, player, true)?,
                // CSWGuiMessageBox::virtual method: Back and 0x2e answer Cancel when it
                // is allowed and OK when not (Escape, which the box leaves to the panel, is taken as Back here).
                EV_BACK | 0x2e | EV_ESCAPE => {
                    let mut b = tsl_render::message_box::MessageBox::default();
                    b.set_allow_cancel(u32::from(m.allow_cancel));
                    b.input(if event == EV_ESCAPE { EV_BACK } else { event }, 1);
                    self.answer_message(w, runner, player, b.flags & 1 != 0)?
                }
                _ => {}
            }
            return Ok(());
        }
        let modal = self.overlay();
        if !modal && let Some(id) = ScreenId::of_hotkey(event) {
            return if id == current { self.close_in(w, runner, player) } else { self.switch(w, runner, player, id) };
        }
        match event {
            _ if modal => {}
            EV_PREV_MENU | EV_NEXT_MENU => {
                // Step across all 9 pause menu tabs in visual order:
                // Equip | Inventory | Character | Abilities | Party | Journal | Map | Factions | Options.
                if let Some(forward) = tsl_render::menu_bar::key_step_event(event, 1).and_then(|e| tsl_render::menu_bar::step_handler(e, 1)) {
                    let next = tsl_render::gui_factions::step_pause_screen(current.index(), forward);
                    return self.switch(w, runner, player, ScreenId::ALL[next]);
                }
            }
            EV_CHANGE_CHAR => return self.change_member(w, runner, player, true),
            _ => {}
        }
        let act = self.with_screen(w, runner, player, |s, w, cx| s.input(w, cx, event))?.unwrap_or(Act::Pass);
        // CSWGuiInGameOptions::virtual method: 0x35 and 0x36 (left and right) write the options
        // without closing, then go on to the panel.
        if act == Act::Pass && !modal && self.subs.is_empty() && current == ScreenId::Options && options_writes(event) {
            self.save_options();
        }
        // Its 0x2a: PlayGuiSound(1), then the next living party member (below).
        if act == Act::Pass && !modal && self.subs.is_empty() && current == ScreenId::Options && event == EV_NEXT_MEMBER {
            let m = w.manager;
            w.tcall(0x0041_22a0, m, &[1])?;
            w.reset_scratch();
        }
        if act == Act::Pass && !modal && closes(event) {
            return self.close_in(w, runner, player);
        }
        if act == Act::Pass && !modal && event == EV_NEXT_MEMBER {
            return self.change_member(w, runner, player, true);
        }
        if act == Act::Pass
            && let Some(p) = self.subs.last().map(|s| s.panel().panel).or_else(|| self.modal.as_ref().map(|m| m.panel().panel)).or_else(|| self.current.and_then(|s| self.screens[s.index()].as_ref()).map(|s| s.panel().panel))
        {
            let prev_active = w.r32(p + tsl_gui::obj::panel::ACTIVE)?;
            let nav_event = match event {
                EV_LEFT => 0x2f,
                EV_RIGHT => 0x30,
                e => e,
            };
            w.tcall(F_PANEL_HANDLE_INPUT, p, &[nav_event, 1])?;
            w.reset_scratch();
            let active = w.r32(p + tsl_gui::obj::panel::ACTIVE)?;
            if active != prev_active {
                if prev_active != 0 {
                    self.with_screen(w, runner, player, |s, w, cx| s.left(w, cx, prev_active))?;
                }
                if active != 0 {
                    self.with_screen(w, runner, player, |s, w, cx| s.hovered(w, cx, active))?;
                }
            }
            // Accept reaches the panel's active control as its 0x27 event: the handler its
            // click fires.
            if event == EV_ACCEPT {
                if active != 0 {
                    let act = self.with_screen(w, runner, player, |s, w, cx| s.clicked(w, cx, active))?.unwrap_or(Act::Done);
                    self.act(w, runner, player, act)?;
                    self.pump_message(w, runner, player)?;
                }
            }
            self.refresh_hover(w, runner, player)?;
            return Ok(());
        }
        self.act(w, runner, player, act)?;
        // A box the screen's key asked for (the character sheet's 0x29) goes up as a click's does.
        self.pump_message(w, runner, player)
    }

    /// A key for the options screen on top when it waits for one (the key mapping screen):
    /// `name` as bindablekeys.2da spells the key. True when the screen took it.
    pub fn capture_key(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player, name: &str) -> Res<bool> {
        if self.subs.is_empty() {
            return Ok(false);
        }
        let member = self.member_id(runner);
        let Some(sub) = self.subs.last_mut() else { return Ok(false) };
        let mut cx = Ctx { runner, tables: &mut self.tables, player, member, log: &mut self.log, requests: &mut self.requests, options: &mut self.options };
        sub.key(w, &mut cx, name)
    }

    /// The options screen's Load Game or Save Game: the save and load screen (CSWGuiSaveLoad, the
    /// constructor ) built, added modally over the menu and filled.
    pub fn open_saveload(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player, save: bool) -> Res<()> {
        if self.modal.is_some() {
            return Ok(());
        }
        self.save_options();
        let mode = if save { crate::gui_saveload::Mode::Save } else { crate::gui_saveload::Mode::Load };
        // The party table's PCNAME, else the player's name.
        let pc = runner.server.party.table.as_ref().map(|t| t.pc_name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| format!("{} {}", player.first_name, player.last_name).trim().to_string());
        let s = crate::gui_saveload::SaveLoad::new(w, mode, &self.saves, false, &pc)?;
        let panel = s.panel().panel;
        let m = w.manager;
        w.tcall(F_ADD_PANEL, m, &[panel, 2, 1])?;
        w.reset_scratch();
        self.modal = Some(Box::new(crate::gui_saveload::InMenu { s }));
        self.hover = 0;
        self.with_screen(w, runner, player, |s, w, cx| s.opened(w, cx))?;
        // with no saves to load: the screen closed (PopModalPanel) and the box 0xa5fb (no Cancel, no
        // callback) added on the menu's manager, over the options screen.
        let no_saves = match self.modal.as_mut() {
            Some(m) => m.s.take_no_saves(w)?,
            None => None,
        };
        if let Some(text) = no_saves {
            self.close_modal(w)?;
            self.bar_message = Some(Message { text, cancel: false, token: 0 });
            self.pump_message(w, runner, player)?;
        }
        self.refresh_hover(w, runner, player)?;
        Ok(())
    }

    /// Whether a screen is up over the one the menu shows.
    pub fn overlay(&self) -> bool {
        self.modal.is_some() || !self.subs.is_empty()
    }

    /// and its kin: an options screen built, added modally over the options screen
    /// and filled.
    pub fn open_sub(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player, kind: crate::gui_options::Kind) -> Res<()> {
        let s = crate::gui_options::make(w, kind, true)?;
        let panel = s.panel().panel;
        let m = w.manager;
        w.tcall(F_ADD_PANEL, m, &[panel, 2, 1])?;
        w.reset_scratch();
        self.subs.push(crate::gui_options::Sub(s));
        self.hover = 0;
        self.with_screen(w, runner, player, |s, w, cx| s.opened(w, cx))?;
        self.refresh_hover(w, runner, player)?;
        Ok(())
    }

    /// An options screen away; the one under it shows again.
    pub fn close_sub(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let Some(s) = self.subs.pop() else { return Ok(()) };
        let mgr = w.manager;
        for p in s.panels().into_iter().rev() {
            w.tcall(F_REMOVE_PANEL, mgr, &[p])?;
        }
        w.reset_scratch();
        self.hover = 0;
        // The screen under it shows again (the Graphics screen refills after Advanced).
        if let Some(under) = self.subs.last_mut() {
            let mut o = crate::gui_options::OCtx { tables: &mut self.tables, log: &mut self.log, requests: &mut self.requests, options: &mut self.options };
            under.0.resumed(w, &mut o)?;
        }
        Ok(())
    }

    /// : the options written to the ini, when there is
    /// one; the options screen's close, Load Game, Save Game and Quit run it.
    pub fn save_options(&mut self) {
        match &self.ini {
            Some(ini) => match self.options.save(ini) {
                Ok(()) => self.log.push(format!("options written to {}", ini.display())),
                Err(e) => self.log.push(format!("options not written to {}: {e}", ini.display())),
            },
            None => self.log.push("options kept for this session (no ini to write: --ini FILE)".into()),
        }
    }

    /// The save and load screen away (its panels off the manager); the screen under it shows again.
    pub fn close_modal(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let Some(m) = self.modal.take() else { return Ok(()) };
        let mgr = w.manager;
        for p in m.panels().into_iter().rev() {
            w.tcall(F_REMOVE_PANEL, mgr, &[p])?;
        }
        w.reset_scratch();
        self.hover = 0;
        Ok(())
    }

    /// The save and load screen, for the headless drive.
    pub fn modal_mut(&mut self) -> Option<&mut crate::gui_saveload::SaveLoad> {
        self.modal.as_mut().map(|m| &mut m.s)
    }

    /// Whether the save and load screen is up.
    pub fn has_modal(&self) -> bool {
        self.modal.is_some()
    }

    /// What the save and load screen decided since the last call.
    pub fn take_requests(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.requests)
    }

    /// Characters typed (the save game's name box).
    pub fn typed(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player, text: &str) -> Res<()> {
        self.with_screen(w, runner, player, |s, w, cx| s.typed(w, cx, text))?;
        Ok(())
    }

    /// After the manager's HandleMouseMove: a new hover control is the screen's event 0.
    pub fn mouse_moved(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player) -> Res<()> {
        self.refresh_hover(w, runner, player)
    }

    /// The same, with the events the framework delivered during the mouse move (`MemWorld::take_events` around
    /// HandleMouseMove): the list box under the mouse moved its own selection and handed its items events 0 and 1, which
    /// the screen's item handlers take (`item_events`).
    pub fn mouse_moved_with(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player, events: Vec<(u32, u32, u32)>) -> Res<()> {
        self.refresh_hover(w, runner, player)?;
        self.item_events(w, runner, player, events)
    }

    fn refresh_hover(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player) -> Res<()> {
        let m = w.manager;
        let c = w.r32(m + manager::HOVER)?;
        if let Some(l) = self.levelup.as_mut() {
            if c != self.hover {
                self.hover = c;
                l.hovered(w, Some(c).filter(|&c| c != 0))?;
            }
            return Ok(());
        }
        if c != self.hover {
            let old = self.hover;
            self.hover = c;
            if old != 0 {
                self.with_screen(w, runner, player, |s, w, cx| s.left(w, cx, old))?;
            }
            if c != 0 {
                self.with_screen(w, runner, player, |s, w, cx| s.hovered(w, cx, c))?;
            }
        }
        Ok(())
    }

    /// The screen's click handler for the control with this tag (a mouse click on it without the
    /// pointer: tests and `--drive menuclick=TAG`); false when the screen has no such control.
    pub fn click_control(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player, tag: &str) -> Res<bool> {
        let Some(c) = self.controls().iter().find(|t| t.0 == tag).map(|t| t.2) else { return Ok(false) };
        if let Some(m) = self.msgbox {
            self.answer_message(w, runner, player, c == m.ok)?;
            return Ok(true);
        }
        let act = self.with_screen(w, runner, player, |s, w, cx| s.clicked(w, cx, c))?.unwrap_or(Act::Done);
        self.act(w, runner, player, act)?;
        self.pump_message(w, runner, player)?;
        Ok(true)
    }

    /// The message box a screen asked for, put up over the menu (AddPanel(box, 1, 1)); one at a time.
    fn pump_message(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player) -> Res<()> {
        if self.msgbox.is_some() {
            return Ok(());
        }
        let from_bar = self.bar_message.take();
        let Some(msg) = (match from_bar {
            Some(m) => Some(m),
            None => self.with_screen(w, runner, player, |s, _w, _cx| Ok(s.take_message()))?.flatten(),
        }) else { return Ok(()) };
        let (panel, ok, cancel) = crate::gui_chargen::build_message_box(w, &msg.text, msg.cancel)?;
        let m = w.manager;
        w.tcall(F_ADD_PANEL, m, &[panel, 1, 1])?;
        w.reset_scratch();
        self.log.push(format!("message box: {}", String::from_utf8_lossy(&msg.text)));
        let mut model = tsl_render::message_box::MessageBox::default();
        model.set_allow_cancel(u32::from(msg.cancel));
        let mut b = MsgBox { panel, ok, cancel, allow_cancel: msg.cancel, token: msg.token, model };
        self.box_added(w, &mut b)?;
        self.msgbox = Some(b);
        self.hover = 0;
        Ok(())
    }

    /// CSWGuiMessageBox::virtual method carried
    /// out on the box AddPanel just put up: the input class in the GUI world's client (CClientExoAppInternal, which
    /// GetInputClass reads) made 2 and the old one kept for the box to give back, the panel's two SetActiveControl calls
    /// (none, then OK), and the pointer on the middle of the button the answer is expected on (StoreCurrentMousePosition
    /// then GUI half: the manager's position and HandleMouseMove; the window's own cursor is not moved). The
    /// viewer has no pad in use. The menu's boxes are not the datapad box (no fill).
    fn box_added(&mut self, w: &mut MemWorld<ResHost>, b: &mut MsgBox) -> Res<()> {
        use tsl_render::message_box::{Client, Effect, Rects};
        let internal = client_internal(w)?;
        let class = w.r32(internal + INPUT_CLASS)?;
        let at = |w: &mut MemWorld<ResHost>, c: u32| -> Res<(i32, i32, i32, i32)> {
            let e = w.rext(c + control::EXTENT)?;
            Ok((e.left, e.top, e.width, e.height))
        };
        let panel = w.rext(b.panel + tsl_gui::obj::panel::EXTENT)?;
        let rects = Rects { panel: (panel.left, panel.top), ok: at(w, b.ok)?, cancel: at(w, b.cancel)? };
        for e in b.model.panel_added(Client { input_class: class, controller: false }, rects) {
            match e {
                Effect::SetInputClass(c, _) => {
                    w.w32(internal + INPUT_CLASS, c)?;
                    self.log.push(format!("message box: input class {c} (the class {class} kept to give back)"));
                }
                Effect::Focus(control) => {
                    let c = if control.is_some() { b.ok } else { 0 };
                    w.tcall(F_PANEL_SET_ACTIVE_CONTROL, b.panel, &[c, 0])?;
                }
                Effect::StoreMouseAndMove(x, y) => {
                    let m = w.manager;
                    w.tcall(F_STORE_MOUSE, m, &[])?;
                    w.wi32(m + manager::MOUSE_X, x)?;
                    w.wi32(m + manager::MOUSE_Y, y)?;
                    w.tcall(F_MANAGER_MOUSE_MOVE, m, &[x as u32, y as u32])?;
                    self.log.push(format!("message box: the pointer to ({x}, {y}), the middle of {}", if b.model.flags >> 1 & 1 == 0 || b.model.ok_default { "BTN_OK" } else { "BTN_CANCEL" }));
                }
                _ => {}
            }
        }
        w.reset_scratch();
        Ok(())
    }

    /// CSWGuiMessageBox::virtual method carried out as the box comes down: the kept
    /// input class given back and the pointer put back where StoreCurrentMousePosition left it (RestoreOldMousePosition's
    /// GUI half). The box itself is the viewer's own each time (gui_chargen.rs builds a fresh one), so its text's font and
    /// alignment and its colours need no reset; a menu box holds no pause.
    fn box_removed(&mut self, w: &mut MemWorld<ResHost>, b: &mut MsgBox) -> Res<()> {
        use tsl_render::message_box::Effect;
        for e in b.model.panel_removed() {
            match e {
                Effect::SetInputClass(c, _) => {
                    let internal = client_internal(w)?;
                    w.w32(internal + INPUT_CLASS, c)?;
                    self.log.push(format!("message box: input class {c} given back"));
                }
                Effect::RestoreMouse => {
                    let m = w.manager;
                    let (x, y) = (w.ri32(m + manager::STORED_X)?, w.ri32(m + manager::STORED_Y)?);
                    if x >= 0 {
                        w.wi32(m + manager::MOUSE_X, x)?;
                        w.wi32(m + manager::MOUSE_Y, y)?;
                        w.wi32(m + manager::STORED_X, -1)?;
                        w.wi32(m + manager::STORED_Y, -1)?;
                        w.tcall(F_MANAGER_MOUSE_MOVE, m, &[x as u32, y as u32])?;
                    }
                }
                _ => {}
            }
        }
        w.reset_scratch();
        Ok(())
    }

    /// The box's button: it comes down and the screen's callback hears the answer.
    fn answer_message(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player, ok: bool) -> Res<()> {
        let Some(mut m) = self.msgbox.take() else { return Ok(()) };
        let mg = w.manager;
        w.tcall(F_REMOVE_PANEL, mg, &[m.panel])?;
        self.box_removed(w, &mut m)?;
        // PlayGuiSound(0): the answer's sound (message_box.rs `ANSWER_SOUND`).
        w.tcall(0x0041_22a0, mg, &[tsl_render::message_box::ANSWER_SOUND])?;
        w.reset_scratch();
        self.hover = 0;
        self.log.push(format!("message box: {}", if ok { "OK" } else { "Cancel" }));
        let act = self.with_screen(w, runner, player, |s, w, cx| s.answered(w, cx, m.token, ok))?.unwrap_or(Act::Done);
        self.act(w, runner, player, act)?;
        self.pump_message(w, runner, player)
    }

    /// The screen's event 0 for the control with this tag (the hover moved onto it without the
    /// pointer: the tests); false when the screen has no such control.
    #[cfg(test)]
    pub fn hover_control(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player, tag: &str) -> Res<bool> {
        let Some(c) = self.controls().iter().find(|t| t.0 == tag).map(|t| t.2) else { return Ok(false) };
        self.with_screen(w, runner, player, |s, w, cx| s.hovered(w, cx, c))?;
        Ok(true)
    }

    /// The left button on the control under the mouse: its HandleLMouseDown/Up, then on the
    /// release the tab's or the screen's handler.
    pub fn click(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player, down: bool) -> Res<Option<String>> {
        let m = w.manager;
        // The level up's screens over the menu take the button through the manager, as the
        // window's level up does (gui.rs `manager_mouse`): the release goes to the control holding the capture, a box's
        // OK takes the mouse after a press on a chart, and the charts' presses reach their 0x1f8 (gui_chargen.rs
        // `pressed`). (No double click reaches the menu: its caller has none.)
        if self.msgbox.is_none()
            && let Some(l) = self.levelup.as_mut()
        {
            let (c, line) = crate::gui::mouse::manager_button(w, down, false)?;
            self.log.push(format!("levelup: mouse: {line}"));
            let Some(c) = c else { return Ok(None) };
            let tag = l.controls().iter().find(|t| t.2 == c).map(|t| t.0.clone()).unwrap_or_else(|| "?".into());
            if down {
                l.pressed(w, c)?;
            } else {
                l.clicked(w, c)?;
                self.level_up_after(w, runner, player)?;
            }
            return Ok(Some(tag));
        }
        let c = w.r32(m + manager::HOVER)?;
        let cap = if !down { w.r32(m + manager::CAPTURE)? } else { 0 };
        if !down && cap != 0 && cap != c {
            let _ = w.vcall(cap, crate::gui::V_LMOUSE_UP, &[]);
            w.reset_scratch();
            crate::gui_dialog::clear_capture(w)?;
        }
        if c == 0 {
            if !down {
                crate::gui_dialog::clear_capture(w)?;
            }
            return Ok(None);
        }
        let slot = if down { crate::gui::V_LMOUSE_DOWN } else { crate::gui::V_LMOUSE_UP };
        w.take_events();
        w.vcall(c, slot, &[])?;
        w.reset_scratch();
        if !down {
            crate::gui_dialog::clear_capture(w)?;
        }
        let events = w.take_events();
        let tag = self.controls().iter().find(|t| t.2 == c).map(|t| t.0.clone()).unwrap_or_else(|| "?".into());
        if down {
            self.with_screen(w, runner, player, |s, w, cx| s.pressed(w, cx, c))?;
            return Ok(Some(tag));
        }
        // A list box's release hands 0x27 to the item under the mouse first (its own handlers follow).
        let modal_before = self.modal.is_some();
        self.item_events(w, runner, player, events)?;
        if modal_before && self.modal.is_none() {
            return Ok(Some(tag));
        }
        if let Some(m) = self.msgbox {
            if c == m.ok || c == m.cancel {
                self.answer_message(w, runner, player, c == m.ok)?;
            }
            return Ok(Some(tag));
        }
        // The menu's tabs (8 vanilla + Factions Flag tab), and the change buttons.
        if !self.overlay() {
            if self.top.get(tsl_render::gui_factions::TAG_BTN_FACTIONS) == Some(c) {
                self.switch(w, runner, player, ScreenId::Factions)?;
                return Ok(Some(tag));
            }
            if let Some(&(_, _, _, id)) = TAB_TOOLTIPS.iter().find(|t| self.top.get(t.0) == Some(c)) {
                self.switch(w, runner, player, id)?;
                return Ok(Some(tag));
            }
        }
        if !self.overlay() && (self.top.get("BTN_CHANGE2") == Some(c) || self.top.get("BTN_CHANGE3") == Some(c)) {
            // (menu_bar.rs `portrait_click`): while the party selection is up (its virtual method set the menu bar's
            // through, its virtual method clears it) the box 0x1d45f goes up, else the controlled member
            // moves on one living member (BTN_CHANGE2) or two (BTN_CHANGE3), with sound 1 when it changed.
            let button = if self.top.get("BTN_CHANGE2") == Some(c) { Portrait::Change2 } else { Portrait::Change3 };
            let locked = self.current == Some(ScreenId::Party);
            let (to, changed) = self.living_step(runner, button.steps());
            for effect in portrait_click(button, 1, locked, |_| changed) {
                match effect {
                    PortraitEffect::ChangeToNextLiving { .. } => self.member = to,
                    PortraitEffect::PlayGuiSound(n) => {
                        let m = w.manager;
                        w.tcall(0x0041_22a0, m, &[n])?;
                        w.reset_scratch();
                    }
                    PortraitEffect::RefreshScreens => {
                        self.update_top(w, runner, player)?;
                        self.with_screen(w, runner, player, |s, w, cx| s.member_changed(w, cx))?;
                        let name = member_name(runner, self.member_id(runner));
                        self.log.push(format!("menu member {} ({name})", self.member));
                    }
                    PortraitEffect::Message { strref, allow_cancel } => {
                        let text = w.host.talk(strref);
                        self.log.push(format!("menu: message: {}", String::from_utf8_lossy(&text)));
                        self.bar_message = Some(Message { text, cancel: allow_cancel, token: 0 });
                        self.pump_message(w, runner, player)?;
                    }
                }
            }
            return Ok(Some(tag));
        }
        let act = self.with_screen(w, runner, player, |s, w, cx| s.clicked(w, cx, c))?.unwrap_or(Act::Done);
        self.act(w, runner, player, act)?;
        self.pump_message(w, runner, player)?;
        self.refresh_hover(w, runner, player)?;
        Ok(Some(tag))
    }
}

/// A message box up over the menu: its panel, OK, Cancel, whether Cancel is up, the callback's token, and the box's fields
/// as message_box.rs keeps them (the input class it gives back).
#[derive(Clone, Copy, Debug)]
struct MsgBox {
    panel: u32,
    ok: u32,
    cancel: u32,
    allow_cancel: bool,
    token: u32,
    model: tsl_render::message_box::MessageBox,
}

/// The GUI world's CClientExoAppInternal (g_pAppManager +4, then +4) and its input class (CClientExoApp::
/// GetInputClass's field).
fn client_internal(w: &mut MemWorld<ResHost>) -> Res<u32> {
    let apps = w.r32(tsl_gui::addr::APP_MANAGER)?;
    let app = w.r32(apps + 4)?;
    w.r32(app + 4)
}
const INPUT_CLASS: u32 = 0x9c;
/// CSWGuiManager::StoreCurrentMousePosition and HandleMouseMove (tsl-gui's).
const F_STORE_MOUSE: u32 = 0x0041_4150;
const F_MANAGER_MOUSE_MOVE: u32 = 0x0041_2c00;

/// The menu's input event for a key (keymap.2da's rows with icpcgui: the hot keys U, I, P, K,
/// L, J, M, O; Q and E PrevMenu, NextMenu; Esc; the arrows; Enter accepts; Tab the next party
/// member, the screens' 0x2a).
pub fn menu_event(key: KeyCode) -> Option<u32> {
    use KeyCode::*;
    let hot = [KeyU, KeyI, KeyP, KeyK, KeyL, KeyJ, KeyM, KeyO];
    if let Some(n) = hot.iter().position(|&k| k == key) {
        return Some(EV_EQUIP + n as u32);
    }
    Some(match key {
        KeyQ => EV_PREV_MENU,
        KeyE => EV_NEXT_MENU,
        Escape => EV_ESCAPE,
        ArrowUp => EV_UP,
        ArrowDown => EV_DOWN,
        ArrowLeft => EV_LEFT,
        ArrowRight => EV_RIGHT,
        Enter | NumpadEnter => EV_ACCEPT,
        KeyX => 0x29,
        Tab => EV_NEXT_MEMBER,
        _ => return None,
    })
}

/// The screen a HUD button opens (CSWGuiMainInterface's menu buttons: ShowSWInGameGui(n)).
pub fn of_hud_button(tag: &str) -> Option<ScreenId> {
    ScreenId::ALL.into_iter().find(|s| s.button().eq_ignore_ascii_case(tag))
}

/// A creature's first name (the transcript's name).
pub fn member_name(runner: &mut Runner, id: u32) -> String {
    tsl_sim::dialogue::display_name(runner, id)
}

/// A number as the screens print a modifier.
pub fn signed(n: i32) -> Vec<u8> {
    if n > 0 { format!("+{n}").into_bytes() } else { n.to_string().into_bytes() }
}

/// : a label's colour by a difference (above 0 orange, below red, else normal).
pub fn by_difference(d: i32) -> [f32; 3] {
    if d > 0 {
        ORANGE
    } else if d < 0 {
        RED
    } else {
        NORMAL
    }
}

// --- Factions pause menu screen (gui_factions.rs adapter over journal_p.gui) ------------------------

const FACTIONS_LOADS: [&str; 15] = [
    "LBL_TITLE",
    "LB_ITEMS",
    "LBL_ITEM_DESCRIPTION",
    "BTN_SWAPTEXT",
    "BTN_EXIT",
    "BTN_FILTER_TIME",
    "BTN_FILTER_NAME",
    "BTN_FILTER_PRIORITY",
    "BTN_FILTER_PLANET",
    "BTN_MESSAGES",
    "LBL_BAR1",
    "LBL_BAR2",
    "LBL_BAR3",
    "LBL_BAR4",
    "LBL_BAR5",
];

/// In-game 2004 KOTOR II Faction Reputation Screen displaying all 12 canonical factions,
/// signed standing (`-100..=+100`), tier badge, visual progress meter, perks, Citadel docking,
/// and alliance/Palindrome readiness.
struct FactionsScreen {
    p: Panel,
    rows: Rows,
    desc: TextBox,
    header_ext: [i32; 4],
    ui: tsl_render::gui_factions::FactionUiState,
    snapshot: Option<tsl_render::gui_factions::FactionsSnapshot>,
}

impl FactionsScreen {
    fn new(w: &mut MemWorld<ResHost>) -> Res<FactionsScreen> {
        use tsl_gui::obj::border;
        let loads: Vec<(&str, u32)> = FACTIONS_LOADS.iter().map(|t| (*t, 1)).collect();
        let mut p = build(w, "journal_p", &loads)?;
        set_text(w, &p, "LBL_TITLE", b"FACTIONS")?;
        crate::gui_options::hint(w, &p, "BTN_EXIT", 0x62)?;
        crate::gui_options::clear_highlight(
            w,
            &p,
            &[
                "BTN_SWAPTEXT",
                "BTN_EXIT",
                "BTN_FILTER_TIME",
                "BTN_FILTER_NAME",
                "BTN_FILTER_PRIORITY",
                "BTN_FILTER_PLANET",
                "BTN_MESSAGES",
            ],
        )?;

        let list = p.get("LB_ITEMS").unwrap_or(0);
        if list != 0 {
            let proto = w.r32(list + listbox::PROTO)?;
            if proto != 0 {
                for (at, colour) in [
                    (button::BORDER, DARK),
                    (button::HILIGHT, HIGHLIGHT),
                ] {
                    for (i, v) in colour.into_iter().enumerate() {
                        w.wf32(proto + at + border::COLOR + 4 * i as u32, v)?;
                    }
                }
                w.tcall(
                    F_BORDER_SET_PULSING,
                    proto + button::HILIGHT + border::PARAMS,
                    &[1, 1, 0],
                )?;
                w.reset_scratch();
            }
            w.wbits(
                list + listbox::FLAGS,
                listbox::DRAW_SCROLLBAR,
                listbox::DRAW_SCROLLBAR,
            )?;
        }

        // Partition the right description box into a top Standing Meter Header card (~27% height)
        // and the scrollable dossier TextBox directly underneath.
        let desc_list = p.get("LBL_ITEM_DESCRIPTION").unwrap_or(0);
        let mut header_ext = [410, 134, 313, 84];
        if desc_list != 0 {
            let orig = extent_of(w, desc_list + control::EXTENT)?;
            let header_h = ((orig[3] * 28) / 100).clamp(68, 128);
            let gap = 6;
            header_ext = [orig[0], orig[1], orig[2], header_h];
            let body_ext = [
                orig[0],
                orig[1] + header_h + gap,
                orig[2],
                (orig[3] - header_h - gap).max(96),
            ];
            let at_body = put_extent(w, body_ext)?;
            w.vcall(desc_list, V_SET_EXTENT, &[at_body])?;
            w.reset_scratch();

            // Create crisp header labels (Faction Name + Standing Badge) right beside the Flag icon.
            if let Some(title_proto) = p.get("LBL_TITLE") {
                let icon_reserve = (header_h - 26).clamp(24, 42) + 16;
                let text_x = header_ext[0] + icon_reserve;
                let text_w = (header_ext[2] - icon_reserve - 10).max(80);
                let line_h = ((header_h - 26) / 2).clamp(16, 26);

                let lbl_name = w.new_control(Class::Label)?;
                let at_n = put_extent(w, [text_x, header_ext[1] + 7, text_w, line_h])?;
                w.vcall(lbl_name, V_INITIALIZE_LIKE, &[at_n, title_proto, 1f32.to_bits()])?;
                w.tcall(F_SET_ALIGNMENT, text_params(Class::Label, lbl_name), &[0x11])?;
                w.wbits(lbl_name + control::FLAGS, control::MOUSE_TRANSPARENT, control::MOUSE_TRANSPARENT)?;
                w.tcall(F_PANEL_ADD_CONTROL, p.panel, &[lbl_name])?;

                let lbl_badge = w.new_control(Class::Label)?;
                let at_b = put_extent(w, [text_x, header_ext[1] + 8 + line_h, text_w, line_h])?;
                w.vcall(lbl_badge, V_INITIALIZE_LIKE, &[at_b, title_proto, 1f32.to_bits()])?;
                w.tcall(F_SET_ALIGNMENT, text_params(Class::Label, lbl_badge), &[0x11])?;
                w.wbits(lbl_badge + control::FLAGS, control::MOUSE_TRANSPARENT, control::MOUSE_TRANSPARENT)?;
                w.tcall(F_PANEL_ADD_CONTROL, p.panel, &[lbl_badge])?;
                w.reset_scratch();

                p.controls.push(("LBL_FAC_NAME".to_string(), Class::Label, lbl_name));
                p.controls.push(("LBL_FAC_STANDING".to_string(), Class::Label, lbl_badge));
            }
        }

        let rows = Rows::new(w, list, Class::Button, 0);
        let desc = TextBox::new(w, desc_list)?;
        Ok(FactionsScreen {
            p,
            rows,
            desc,
            header_ext,
            ui: tsl_render::gui_factions::FactionUiState::default(),
            snapshot: None,
        })
    }

    fn refresh_buttons(&self, w: &mut MemWorld<ResHost>) -> Res<()> {
        use tsl_render::gui_factions::FactionFilter;
        let filters = [
            ("BTN_SWAPTEXT", FactionFilter::All),
            ("BTN_FILTER_TIME", FactionFilter::Telos),
            ("BTN_FILTER_NAME", FactionFilter::Midgame),
            ("BTN_FILTER_PRIORITY", FactionFilter::Galaxy),
        ];
        for (tag, mode) in filters {
            set_text(w, &self.p, tag, mode.label().as_bytes())?;
            let col = if self.ui.filter == mode { HIGHLIGHT } else { NORMAL };
            set_default_color(w, &self.p, tag, col)?;
            set_color(w, &self.p, tag, col)?;
        }
        set_text(w, &self.p, "BTN_FILTER_PLANET", self.ui.sort.button_label().as_bytes())?;
        set_color(w, &self.p, "BTN_FILTER_PLANET", NORMAL)?;

        let overview_label = if self.ui.overview_mode {
            "View: Selected Faction [X]"
        } else {
            "Galaxy & Docking Overview [X]"
        };
        set_text(w, &self.p, "BTN_MESSAGES", overview_label.as_bytes())?;
        let ov_col = if self.ui.overview_mode { HIGHLIGHT } else { NORMAL };
        set_color(w, &self.p, "BTN_MESSAGES", ov_col)?;
        Ok(())
    }

    fn refresh_detail(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        use tsl_render::gui_factions::{
            format_faction_detail, format_galaxy_overview, format_standing_badge, standing_color,
        };
        let Some(snap) = self.snapshot.as_ref() else {
            return Ok(());
        };
        let visible = self.ui.visible_rows(snap);
        let sel_idx = self.ui.selected_visible_index(snap);
        let selected = visible.get(sel_idx).copied();
        if let Some(row) = selected {
            set_text(w, &self.p, "LBL_FAC_NAME", row.display_name.as_bytes())?;
            set_color(w, &self.p, "LBL_FAC_NAME", HIGHLIGHT)?;
            let badge = format_standing_badge(row);
            set_text(w, &self.p, "LBL_FAC_STANDING", badge.as_bytes())?;
            set_color(w, &self.p, "LBL_FAC_STANDING", standing_color(row.standing))?;
            let body = if self.ui.overview_mode {
                format_galaxy_overview(snap)
            } else {
                format_faction_detail(snap, row)
            };
            self.desc.set(w, body.as_bytes())?;
        } else {
            set_text(w, &self.p, "LBL_FAC_NAME", b"FACTIONS")?;
            set_text(w, &self.p, "LBL_FAC_STANDING", b"")?;
            self.desc.set(w, format_galaxy_overview(snap).as_bytes())?;
        }
        Ok(())
    }

    fn fill(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        use tsl_render::gui_factions::{format_list_row, snapshot_from_runner, standing_color};
        let snap = snapshot_from_runner(cx.runner);
        let visible = self.ui.visible_rows(&snap);
        let sel_idx = self.ui.selected_visible_index(&snap);
        if self.ui.selected_faction.is_none()
            && let Some(first) = visible.first()
        {
            self.ui.selected_faction = Some(first.id);
        }
        let labels: Vec<Vec<u8>> = visible.iter().map(|r| format_list_row(r).into_bytes()).collect();
        let colours: Vec<[f32; 3]> = visible.iter().map(|r| standing_color(r.standing)).collect();
        self.rows.set(w, &labels)?;
        for (i, &col) in colours.iter().enumerate() {
            if let Some(&ctrl) = self.rows.rows.get(i) {
                set_default_color_at(w, text_params(Class::Button, ctrl), col)?;
                set_color_at(w, text_params(Class::Button, ctrl), col)?;
            }
        }
        if !visible.is_empty() {
            select(w, self.rows.list, sel_idx as i32)?;
        }
        cx.log.push(format!(
            "factions: {} factions shown (goto_unlocked={}, docking={}, allies={}, hostile={})",
            visible.len(),
            snap.goto_unlocked,
            snap.docking.summary_badge,
            snap.allied_count,
            snap.hostile_count
        ));
        self.snapshot = Some(snap);
        self.refresh_buttons(w)?;
        self.refresh_detail(w)
    }
}

impl Screen for FactionsScreen {
    fn panel(&self) -> &Panel {
        &self.p
    }

    fn opened(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        self.fill(w, cx)
    }

    fn member_changed(&mut self, _w: &mut MemWorld<ResHost>, _cx: &mut Ctx) -> Res<()> {
        Ok(())
    }

    fn clicked(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, c: u32) -> Res<Act> {
        use tsl_render::gui_factions::FactionFilter;
        match self.p.tag(c).unwrap_or("") {
            "BTN_EXIT" => return Ok(Act::Close),
            "BTN_SWAPTEXT" => {
                self.ui.filter = FactionFilter::All;
                self.fill(w, cx)?;
                return Ok(Act::Done);
            }
            "BTN_FILTER_TIME" => {
                self.ui.filter = FactionFilter::Telos;
                self.fill(w, cx)?;
                return Ok(Act::Done);
            }
            "BTN_FILTER_NAME" => {
                self.ui.filter = FactionFilter::Midgame;
                self.fill(w, cx)?;
                return Ok(Act::Done);
            }
            "BTN_FILTER_PRIORITY" => {
                self.ui.filter = FactionFilter::Galaxy;
                self.fill(w, cx)?;
                return Ok(Act::Done);
            }
            "BTN_FILTER_PLANET" => {
                self.ui.sort = self.ui.sort.toggle();
                self.fill(w, cx)?;
                return Ok(Act::Done);
            }
            "BTN_MESSAGES" => {
                self.ui.overview_mode = !self.ui.overview_mode;
                self.refresh_buttons(w)?;
                self.refresh_detail(w)?;
                return Ok(Act::Done);
            }
            _ => {}
        }
        if let Some(i) = self.rows.index_of(c)
            && let Some(snap) = self.snapshot.clone()
        {
            self.ui.select_visible_index(&snap, i);
            select(w, self.rows.list, i as i32)?;
            self.refresh_buttons(w)?;
            self.refresh_detail(w)?;
        }
        Ok(Act::Done)
    }

    fn hovered(&mut self, w: &mut MemWorld<ResHost>, _cx: &mut Ctx, c: u32) -> Res<()> {
        if let Some(i) = self.rows.index_of(c)
            && let Some(snap) = self.snapshot.clone()
        {
            self.ui.select_visible_index(&snap, i);
            self.refresh_buttons(w)?;
            self.refresh_detail(w)?;
        }
        Ok(())
    }

    fn input(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, event: u32) -> Res<Act> {
        match event {
            EV_UP | EV_DOWN | EV_WHEEL_UP | EV_WHEEL_DOWN => {
                let down = matches!(event, EV_DOWN | EV_WHEEL_DOWN);
                if let Some(snap) = self.snapshot.clone() {
                    let next = self.ui.step_selection(&snap, down);
                    select(w, self.rows.list, next as i32)?;
                    self.refresh_buttons(w)?;
                    self.refresh_detail(w)?;
                }
                Ok(Act::Done)
            }
            EV_LEFT | EV_RIGHT | 0x2f | 0x30 => {
                let forward = matches!(event, EV_RIGHT | 0x30);
                self.ui.filter = self.ui.filter.step(forward);
                self.fill(w, cx)?;
                Ok(Act::Done)
            }
            0x29 => {
                self.ui.overview_mode = !self.ui.overview_mode;
                self.refresh_buttons(w)?;
                self.refresh_detail(w)?;
                Ok(Act::Done)
            }
            EV_ACCEPT => {
                self.ui.sort = self.ui.sort.toggle();
                self.fill(w, cx)?;
                Ok(Act::Done)
            }
            _ => Ok(Act::Pass),
        }
    }

    fn overlay(&self, w: &mut MemWorld<ResHost>) -> Vec<tsl_gui::mem::Draw> {
        let Some(snap) = self.snapshot.as_ref() else {
            return Vec::new();
        };
        let visible = self.ui.visible_rows(snap);
        let sel_idx = self.ui.selected_visible_index(snap);
        let selected = visible.get(sel_idx).copied();
        let origin = w
            .rext(self.p.panel + tsl_gui::obj::panel::EXTENT)
            .map_or((0, 0), |e| (e.left, e.top));
        tsl_render::gui_factions::build_meter_overlay_draws(origin, self.header_ext, selected)
    }
}

// --- standalone -----------------------------------------------------------------------------------

/// The menu over a saved game's simulation without the scene (redemption --gui equip --save
/// DIR): tsl-sim's server for the save with its load run, the menu open on a screen. Its log
/// lines print as they come (`menu...`, then each screen's).
pub struct Standalone {
    pub menu: InGameMenu,
    pub runner: Runner,
    pub player: Player,
}

impl Standalone {
    pub fn open(w: &mut MemWorld<ResHost>, game: &std::path::Path, save: &std::path::Path, screen: ScreenId, messages: bool) -> Result<Standalone, String> {
        let stop = |e: tsl_gui::world::Stop| e.to_string();
        let mut runner = menu_data::runner_for_save(game, save)?;
        let player = menu_data::player_of(&mut runner);
        let menu = InGameMenu::new(w).map_err(stop)?;
        let mut s = Standalone { menu, runner, player };
        s.menu.open(w, &mut s.runner, &s.player, Some(screen)).map_err(stop)?;
        if messages {
            // The journal's BTN_MESSAGES: its handler's event 0x29.
            s.menu.input(w, &mut s.runner, &s.player, 0x29).map_err(stop)?;
        }
        s.print_log();
        Ok(s)
    }

    fn print_log(&mut self) {
        for line in self.menu.take_log() {
            println!("{line}");
        }
    }

    pub fn input(&mut self, w: &mut MemWorld<ResHost>, event: u32) -> Res<()> {
        let r = self.menu.input(w, &mut self.runner, &self.player, event);
        self.print_log();
        r
    }

    pub fn mouse_moved(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let r = self.menu.mouse_moved(w, &mut self.runner, &self.player);
        self.print_log();
        r
    }

    pub fn click(&mut self, w: &mut MemWorld<ResHost>, down: bool) -> Res<Option<String>> {
        let r = self.menu.click(w, &mut self.runner, &self.player, down);
        self.print_log();
        r
    }

    /// The save and load screen over the options screen (Load Game or Save Game).
    pub fn open_saveload(&mut self, w: &mut MemWorld<ResHost>, save: bool) -> Result<(), String> {
        let r = self.menu.open_saveload(w, &mut self.runner, &self.player, save).map_err(|e| e.to_string());
        self.print_log();
        r
    }

    pub fn typed(&mut self, w: &mut MemWorld<ResHost>, text: &str) -> Res<()> {
        let r = self.menu.typed(w, &mut self.runner, &self.player, text);
        self.print_log();
        r
    }

    /// The screen's update before it is drawn.
    pub fn frame(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let r = self.menu.frame(w, &mut self.runner, &self.player);
        self.print_log();
        r
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const SAVE: &str = "__REDEMPTION_TEST_SAVES__/201TEL";

    /// The GUI's world, the 201TEL save's simulation and the menu (None without the install
    /// or the save).
    fn setup() -> Option<(MemWorld<ResHost>, Runner, Player, InGameMenu)> {
        setup_at(SAVE, "201tel")
    }

    /// The same over another save (and its module's name).
    pub(crate) fn setup_at(save: &str, module: &str) -> Option<(MemWorld<ResHost>, Runner, Player, InGameMenu)> {
        let game = tsl_render::steam_install()?;
        let save = std::path::Path::new(save);
        if !save.is_dir() {
            return None;
        }
        let mut w = crate::gui::Gui::world(&game, Some(module), 1280, 720).expect("the GUI's world");
        let mut runner = menu_data::runner_for_save(&game, save).expect("the save's simulation");
        let player = menu_data::player_of(&mut runner);
        let menu = InGameMenu::new(&mut w).expect("the menu");
        eprintln!("menu test over {}", save.display());
        Some((w, runner, player, menu))
    }

    /// The texts the menu's panels draw.
    fn texts(w: &mut MemWorld<ResHost>, menu: &InGameMenu) -> Vec<String> {
        let m = w.manager;
        w.tcall(crate::gui::F_DETERMINE_NEED_TO_DRAW, m, &[]).expect("need to draw");
        for p in menu.panels() {
            w.tcall(crate::gui::F_PANEL_DRAW, p, &[1f32.to_bits()]).expect("draw");
            w.reset_scratch();
        }
        crate::gui_dialog::texts(&w.take_draws())
    }

    pub(crate) fn log(menu: &mut InGameMenu) -> String {
        menu.take_log().join("\n")
    }

    /// The map's note buttons answer the mouse: a click on a pool button makes its
    /// note the current one, and the note line reads "Map Note: " and the note (SetMapNote); the current note's own
    /// button does nothing.
    #[test]
    fn a_click_on_a_map_note_makes_it_current() {
        let Some((mut w, mut r, player, mut menu)) = setup() else { return };
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Map)).expect("open");
        let _ = log(&mut menu);
        let label = menu.controls().iter().find(|t| t.0 == "LBL_Map").map(|t| t.2).expect("LBL_Map");
        let before = texts(&mut w, &menu);
        assert!(before.iter().any(|s| s.starts_with("Map Note: ")), "{before:?}");
        // The notes' buttons as Draw lays them: the viewport, then the images; the 14 pixel ones are the pool's.
        let draws = menu.overlay_draws(&mut w);
        let (vx, vy) = match draws.first() {
            Some(tsl_gui::mem::Draw::Viewport { x, y, .. }) => (*x, *y),
            other => panic!("{other:?}"),
        };
        let boxes: Vec<(i32, i32, i32, i32)> = draws
            .iter()
            .filter_map(|d| match d {
                tsl_gui::mem::Draw::Image { name, x, y, w, h, .. } if name == b"whitetarget" => Some((*x, *y, *w, *h)),
                _ => None,
            })
            .collect();
        assert!(boxes.len() >= 2, "{boxes:?}");
        let big = boxes.iter().map(|b| b.2).max().unwrap();
        let pool: Vec<_> = boxes.iter().filter(|b| b.2 != big).collect();
        let (x, y, bw, bh) = **pool.first().expect("a pool button");
        let m = w.manager;
        let at = |w: &mut MemWorld<ResHost>, px: i32, py: i32| {
            use tsl_gui::world::Mem as _;
            w.w32(m + tsl_gui::obj::manager::MOUSE_X, px as u32).unwrap();
            w.w32(m + tsl_gui::obj::manager::MOUSE_Y, py as u32).unwrap();
            w.w32(m + tsl_gui::obj::manager::HOVER, label).unwrap();
        };
        // On the current note's button: nothing changes.
        let (cx, cy, cw, ch) = *boxes.iter().find(|b| b.2 == big).unwrap();
        at(&mut w, vx + cx + cw / 2, vy + cy + ch / 2);
        menu.click(&mut w, &mut r, &player, false).expect("click");
        assert!(!log(&mut menu).contains("is the current one"));
        // On a pool button's centre: its note becomes the current one.
        at(&mut w, vx + x + bw / 2, vy + y + bh / 2);
        menu.click(&mut w, &mut r, &player, false).expect("click");
        let l = log(&mut menu);
        assert!(l.contains("is the current one"), "{l}");
        let after = texts(&mut w, &menu);
        assert!(after.iter().any(|s| s.starts_with("Map Note: ")), "{after:?}");
        // The clicked button's place is now the big one's (same centre, to a pixel of rounding).
        let again = menu.overlay_draws(&mut w);
        let bigs: Vec<(i32, i32, i32, i32)> = again
            .iter()
            .filter_map(|d| match d {
                tsl_gui::mem::Draw::Image { name, x, y, w, h, .. } if name == b"whitetarget" && *w == big => Some((*x, *y, *w, *h)),
                _ => None,
            })
            .collect();
        assert_eq!(bigs.len(), 1, "{bigs:?}");
        let (nx, ny, nw, nh) = bigs[0];
        assert!(((nx + nw / 2) - (x + bw / 2)).abs() <= 1 && ((ny + nh / 2) - (y + bh / 2)).abs() <= 1, "{bigs:?} vs {:?}", (x, y, bw, bh));
    }

    #[test]
    fn the_map_screens_keys_and_buttons_walk_the_notes() {
        let Some((mut w, mut r, player, mut menu)) = setup() else { return };
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Map)).expect("open");
        let note = |w: &mut MemWorld<ResHost>, menu: &InGameMenu| texts(w, menu).into_iter().find(|s| s.starts_with("Map Note: ")).expect("the note line");
        let first = note(&mut w, &menu);
        let mut seen = vec![first.clone()];
        for event in [0x32, 0x3e, 0x31, 0x3d] {
            menu.input(&mut w, &mut r, &player, event).expect("input");
            seen.push(note(&mut w, &menu));
        }
        // Forward twice, back twice: the walk returns to the first note, and steps move it (201TEL has six notes).
        assert_eq!(seen[4], first, "{seen:?}");
        assert_ne!(seen[1], first, "{seen:?}");
        assert_eq!(seen[3], seen[1], "{seen:?}");
        // BTN_DOWN is 0x32 and BTN_UP 0x31.
        assert!(menu.click_control(&mut w, &mut r, &player, "BTN_DOWN").expect("click"));
        assert_eq!(note(&mut w, &menu), seen[1]);
        assert!(menu.click_control(&mut w, &mut r, &player, "BTN_UP").expect("click"));
        assert_eq!(note(&mut w, &menu), first);
        for event in [0x28, 0x2d, 0x2e, 0xdf] {
            assert!(closes(event), "{event:#x}");
        }
        assert!(!closes(0x31) && !closes(0x2a));
        // virtual method empties the hider's list as the panel goes, and the next OnPanelAdded's
        // InitializeMapNotes starts again from the first note: stepped away, closed and opened, the first is back.
        menu.input(&mut w, &mut r, &player, 0x32).expect("input");
        assert_ne!(note(&mut w, &menu), first);
        menu.input(&mut w, &mut r, &player, 0xdf).expect("close");
        assert!(!menu.is_open());
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Map)).expect("open");
        assert_eq!(note(&mut w, &menu), first);
    }

    /// Each screen over the 201TEL save, opened by its hot key: what its fill read from the
    /// simulation (the log) and what it draws.
    #[test]
    fn the_menu_fills_each_screen_from_the_save() {
        let Some((mut w, mut r, player, mut menu)) = setup() else { return };
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Equip)).expect("open");
        let l = log(&mut menu);
        assert!(l.contains("menu equip up for Meetra Surik"), "{l}");
        assert!(l.contains("wears INV_WEAP_R Double-Bladed Lightsaber"), "{l}");
        assert!(l.contains("slot INV_BODY (Body): None | Ossus Keeper Robe"), "{l}");
        let t = texts(&mut w, &menu);
        assert!(t.iter().any(|s| s == "Body"), "{t:?}");
        assert!(t.iter().any(|s| s == "Meetra Surik"), "{t:?}");
        let expect = [
            (ScreenId::Inventory, "inventory: credits 4888, filter 0, 6 items: Bindo's Band"),
            // The scores, vitality and defense with her equipment's properties applied at load
            // (GetSTRStat ..., GetMaxHitPoints, GetArmorClass: the save's 286 and 26).
            (ScreenId::Character, "STR 13 DEX 18 CON 15 INT 14 WIS 39 CHA 24; vitality 286/286, defense 26"),
            // GetSkillRank's total with INT 14 (her equipment's +4 at load): the rank and +2.
            (ScreenId::Abilities, "Skills: Computer Use 100/102"),
            (ScreenId::Party, "0 Atton (po_patton, member)"),
            (ScreenId::Journal, "journal: 8 active quests"),
            (ScreenId::Map, "(lbl_map201tel), 6 map notes"),
            (ScreenId::Options, "options: load, save"),
        ];
        for (screen, line) in expect {
            menu.input(&mut w, &mut r, &player, EV_EQUIP + screen.index() as u32).expect("hot key");
            assert_eq!(menu.current, Some(screen));
            let l = log(&mut menu);
            assert!(l.contains(line), "{screen:?}: {l}");
            if screen == ScreenId::Character {
                // LBL_3DCHAR's view (gui_scene::show_member, Setup3DScene): charrec_light, the good pose, the lights
                // model's align18 (GoodEvil 85..89), the camera on camerahook raised by her head height.
                assert!(l.contains("3D view of Meetra Surik: charrec_light, pose good, lights align18, camera camerahook, fov 22.726, + 1.581"), "{l}");
            }
        }
        // The party selection draws the slots left and the first member's name and level.
        menu.input(&mut w, &mut r, &player, EV_EQUIP + ScreenId::Party.index() as u32).expect("L");
        let t = texts(&mut w, &menu);
        for s in ["0 Available Slots", "Atton", "Level 28 Jedi Sentinel", "Remove"] {
            assert!(t.iter().any(|x| x == s), "{s}: {t:?}");
        }
        // The journal's messages: its BTN_MESSAGES (event 0x29) puts them over it.
        menu.input(&mut w, &mut r, &player, EV_EQUIP + ScreenId::Journal.index() as u32).expect("J");
        let _ = log(&mut menu);
        menu.input(&mut w, &mut r, &player, 0x29).expect("messages");
        let l = log(&mut menu);
        assert!(l.contains("journal: messages up") && l.contains("messages: dialog, 64 lines"), "{l}");
        assert_eq!(menu.panels().len(), 3);
        menu.input(&mut w, &mut r, &player, EV_ESCAPE).expect("esc");
        assert_eq!(menu.panels().len(), 2, "Esc takes the messages down, the journal stays");
        assert!(menu.is_open());
    }

    /// The items a list box holds, as (control, height, text height, border dimension).
    fn list_rows(w: &mut MemWorld<ResHost>, list: u32) -> Vec<(u32, i32, i32, i32)> {
        use tsl_gui::world::Mem as _;
        let n = w.ri32(list + tsl_gui::obj::listbox::ITEM_COUNT).expect("count");
        let items = w.r32(list + tsl_gui::obj::listbox::ITEMS).expect("items");
        (0..n.max(0) as u32)
            .map(|i| {
                let r = w.r32(items + 4 * i).expect("item");
                let height = w.ri32(r + 4 + 12).expect("extent");
                let text = w.vcall(r + tsl_gui::obj::label::TEXT, 0x08, &[]).expect("text height") as i32;
                let dim = w.tcall(F_BORDER_DIM, r + tsl_gui::obj::label::HILIGHT + tsl_gui::obj::border::PARAMS, &[]).expect("border") as i32;
                w.reset_scratch();
                (r, height, text, dim)
            })
            .collect()
    }

    /// The messages screen: every row of the three logs is its text's height plus twice the border's
    /// dimension, the mode is the in-game GUI's and persists, left and right step it with the wrap
    /// and light the button, the effects mode lists the controlled member's icon list, and the sequence 0x2a 0x2f 0x27 0x2a puts
    /// "Punch it, Chewie!" in the feedback buffer.
    #[test]
    fn the_messages_screen_matches_expected() {
        let Some((mut w, mut r, player, mut menu)) = setup() else { return };
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Journal)).expect("J");
        menu.input(&mut w, &mut r, &player, 0x29).expect("messages");
        let l = log(&mut menu);
        assert!(l.contains("messages: tutorial 12"), "{l}");
        let list = |menu: &InGameMenu, tag: &str| menu.controls().iter().find(|t| t.0 == tag).map(|t| t.2).unwrap_or_else(|| panic!("{tag}"));
        for tag in ["LB_DIALOG", "LB_MESSAGES", "LB_COMBAT"] {
            let rows = list_rows(&mut w, list(&menu, tag));
            assert!(!rows.is_empty(), "{tag}");
            for (row, height, text, dim) in rows {
                assert_eq!(height, text + 2 * dim, "{tag} row {row:#x}: height {height}, text {text}, border {dim}");
            }
        }
        // The logs' rows are the constructor's pools
        // in order; the lists own none of them.
        {
            use tsl_gui::world::Mem as _;
            use tsl_render::messages_ctor as port;
            let screen = list(&menu, "LB_MESSAGES") - port::LB_MESSAGES;
            for (tag, pool) in [("LB_MESSAGES", port::POOLS[0]), ("LB_DIALOG", port::POOLS[1]), ("LB_COMBAT", port::POOLS[2])] {
                let base = w.r32(screen + pool).expect("pool");
                let rows = list_rows(&mut w, list(&menu, tag));
                for (i, r) in rows.iter().enumerate() {
                    assert_eq!(r.0, base + i as u32 * port::ROW_SIZE, "{tag} row {i}");
                }
                let flags = w.r32(list(&menu, tag) + tsl_gui::obj::listbox::FLAGS).expect("flags");
                assert_eq!(flags & tsl_gui::obj::listbox::OWNS_ITEMS, 0, "{tag}");
            }
        }
        // The leader's icon list: one good and one bad icon effect (type 0x43, permanent), the first rows effecticon.2da names.
        let leader = menu_data::party(&r)[0];
        let rows = menu.tables.rows(&w.host, "effecticon");
        let usable = |menu: &mut InGameMenu, w: &MemWorld<ResHost>, row: i32| {
            let cell = |menu: &mut InGameMenu, column: &str| menu.tables.string(&w.host, "effecticon", row, column);
            let icon = cell(menu, "IconResRef");
            (!icon.is_empty() && icon != b"****" && menu.tables.int(&w.host, "effecticon", row, "NameStrRef").is_some_and(|n| n > 0)).then(|| menu.tables.int(&w.host, "effecticon", row, "Good").unwrap_or(0))
        };
        let mut picked: [Option<i32>; 2] = [None, None];
        for row in 0..rows {
            match usable(&mut menu, &w, row) {
                Some(0) if picked[0].is_none() => picked[0] = Some(row),
                Some(g) if g != 0 && picked[1].is_none() => picked[1] = Some(row),
                _ => {}
            }
        }
        let (bad_row, good_row) = (picked[0].expect("a bad icon"), picked[1].expect("a good icon"));
        for icon in [good_row, bad_row] {
            let mut e = tsl_rules::game_effect::GameEffect::new(0, 0);
            e.kind = tsl_render::indicators::ICON_EFFECT_TYPE;
            e.subtype = 2;
            e.ints = Some(vec![icon]);
            e.count = 1;
            if let Some(tsl_sim::Thing::Creature(c)) = r.server.area.as_mut().and_then(|a| a.objects.get_mut(&tsl_world::ObjectId(leader))) {
                c.data.effects.push(tsl_world::effects::Effect::of(e));
            }
        }
        // The dialogue mode is up; the effects mode is three steps right; left from the first wraps to it.
        assert!(shown_in(&mut w, &menu, "LB_DIALOG") && !shown_in(&mut w, &menu, "LB_MESSAGES"));
        menu.input(&mut w, &mut r, &player, 0x2f).expect("left");
        assert!(shown_in(&mut w, &menu, "LB_EFFECTS_GOOD") && shown_in(&mut w, &menu, "LBL_EFFECTS_BAD") && !shown_in(&mut w, &menu, "LB_DIALOG"));
        let l = log(&mut menu);
        assert!(l.contains("messages: effects, 1 good and 1 bad"), "{l}");
        let (good_list, bad_list) = (list(&menu, "LB_EFFECTS_GOOD"), list(&menu, "LB_EFFECTS_BAD"));
        let (good_rows, bad_rows) = (list_rows(&mut w, good_list), list_rows(&mut w, bad_list));
        assert_eq!((good_rows.len(), bad_rows.len()), (1, 1));
        // rows are new and their lists own them; the first is selected.
        {
            use tsl_gui::world::Mem as _;
            for l in [good_list, bad_list] {
                let flags = w.r32(l + tsl_gui::obj::listbox::FLAGS).expect("flags");
                assert_ne!(flags & tsl_gui::obj::listbox::OWNS_ITEMS, 0);
                assert_eq!(w.ri16(l + tsl_gui::obj::listbox::SELECTED).expect("selected"), 0);
            }
            assert!(l.contains("owned by the lists"), "{l}");
        }
        let name = |menu: &mut InGameMenu, w: &MemWorld<ResHost>, row: i32| w.host.talk(menu.tables.int(&w.host, "effecticon", row, "NameStrRef").unwrap_or(0) as u32);
        let t = texts(&mut w, &menu);
        for row in [good_row, bad_row] {
            let n = String::from_utf8_lossy(&name(&mut menu, &w, row)).into_owned();
            assert!(t.contains(&n), "{n:?} in {t:?}");
        }
        menu.input(&mut w, &mut r, &player, 0x30).expect("right");
        assert!(shown_in(&mut w, &menu, "LB_DIALOG") && !shown_in(&mut w, &menu, "LB_EFFECTS_GOOD"));
        // The mode is kept: close and open again, and the buttons: BTN_FEEDBACK lights.
        menu.input(&mut w, &mut r, &player, 0x30).expect("right");
        assert!(shown_in(&mut w, &menu, "LB_MESSAGES"));
        let colour = |w: &mut MemWorld<ResHost>, menu: &InGameMenu, tag: &str| {
            use tsl_gui::world::Mem as _;
            let c = menu.controls().iter().find(|t| t.0 == tag).map(|t| t.2).expect(tag);
            [0, 1, 2].map(|k| w.r32(text_params(Class::Button, c) + 0x1c + 4 * k).expect("colour"))
        };
        assert_eq!(colour(&mut w, &menu, "BTN_FEEDBACK").map(f32::from_bits), [0.7, 0.7, 0.6]);
        assert_eq!(colour(&mut w, &menu, "BTN_DIALOG").map(f32::from_bits), [0.1, 0.7, 0.55]);
        // BTN_EXIT: the B glyph and a space before its text.
        let t = texts(&mut w, &menu);
        assert!(t.iter().any(|s| s.starts_with('\u{11}')), "{t:?}");
        // The sequence.
        let _ = log(&mut menu);
        for e in [0x2a, 0x2f, 0x27, 0x2a] {
            menu.input(&mut w, &mut r, &player, e).expect("key");
        }
        let l = log(&mut menu);
        assert!(l.contains("the sequence 0x2a 0x2f 0x27 0x2a") && l.contains("Punch it, Chewie!"), "{l}");
        assert!(menu.take_requests().iter().any(|q| matches!(q, Request::NavigateCamera)));
        menu.input(&mut w, &mut r, &player, EV_ESCAPE).expect("esc");
        menu.input(&mut w, &mut r, &player, 0x29).expect("messages again");
        let l = log(&mut menu);
        assert!(l.contains("Punch it, Chewie!"), "the line is in the buffer the screen reads: {l}");
    }

    /// `local_28`: a log row is its text's height plus twice GetBorderDim of its highlight border (row + 0x15c).
    /// The rows of the dialogue list built twice, the second time with every row's border dimension at 3: the height the
    /// builder handed SetExtent is the text's plus 6.
    #[test]
    fn a_log_row_is_as_tall_as_its_text_and_its_border() {
        let Some((mut w, _r, _player, _menu)) = setup() else { return };
        let loads: Vec<(&str, u32)> = ["LB_DIALOG", "BTN_EXIT"].iter().map(|t| (*t, 1)).collect();
        let p = build(&mut w, "messages_p", &loads).expect("messages_p");
        let list = p.get("LB_DIALOG").expect("LB_DIALOG");
        let mut rows = Rows::new(&mut w, list, Class::LabelHilight, 0);
        let texts: Vec<Vec<u8>> = vec![b"One short line".to_vec(), b"A line long enough to wrap onto a second row of the list when the list is narrow, and it is, so it does".repeat(2)];
        rows.set_wrapped(&mut w, &texts, false).expect("first");
        let flat: Vec<i32> = rows.rows.iter().map(|&r| w.ri32(r + 0x10).expect("height")).collect();
        for &r in &rows.rows {
            w.wi32(r + label::HILIGHT + tsl_gui::obj::border::PARAMS, 3).expect("dimension");
        }
        rows.set_wrapped(&mut w, &texts, false).expect("second");
        let tall: Vec<i32> = rows.rows.iter().map(|&r| w.ri32(r + 0x10).expect("height")).collect();
        assert_eq!(rows.rows.len(), 2);
        for (a, b) in flat.iter().zip(&tall) {
            assert_eq!(*b, *a + 6, "{flat:?} then {tall:?}: the border's dimension counts twice");
        }
    }

    /// Whether a control of the screen up is shown.
    fn shown_in(w: &mut MemWorld<ResHost>, menu: &InGameMenu, tag: &str) -> bool {
        use tsl_gui::world::Mem as _;
        let c = menu.controls().iter().find(|t| t.0 == tag).map(|t| t.2).unwrap_or_else(|| panic!("{tag}"));
        w.r32(c + control::FLAGS).expect("flags") & control::VISIBLE != 0
    }

    /// The journal's sort keys and the swap (0x27):
    /// the list is built again in the mode's order, the swap carries the mode to the other list.
    #[test]
    fn the_journal_sorts_by_its_filters_and_swaps_lists() {
        let Some((mut w, mut r, player, mut menu)) = setup() else { return };
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Journal)).expect("open");
        let listed = |menu: &mut InGameMenu, what: &str| -> Vec<String> {
            let l = log(menu);
            let line = l.lines().rev().find(|x| x.starts_with("journal: ") && x.contains(what)).unwrap_or_else(|| panic!("no {what} in {l}")).to_string();
            line.splitn(3, ": ").nth(2).map(|n| n.split(" | ").map(String::from).collect()).unwrap_or_default()
        };
        let by_date = listed(&mut menu, "active quests");
        assert_eq!(by_date.len(), 8);
        // Next filter: by name, the smallest name first.
        menu.input(&mut w, &mut r, &player, 0x30).expect("next filter");
        let by_name = listed(&mut menu, "active quests");
        let mut sorted = by_name.clone();
        sorted.sort();
        assert_eq!(by_name, sorted, "the names ascend");
        let mut same = by_date.clone();
        same.sort();
        assert_eq!(sorted, same, "the same quests");
        // The previous filter goes back to the date order.
        menu.input(&mut w, &mut r, &player, 0x2f).expect("previous filter");
        assert_eq!(listed(&mut menu, "active quests"), by_date);
        // The swap shows the completed list (and carries the active list's mode over).
        menu.input(&mut w, &mut r, &player, 0x30).expect("name");
        let _ = log(&mut menu);
        menu.input(&mut w, &mut r, &player, 0x27).expect("swap");
        let done = listed(&mut menu, "completed quests");
        let mut sorted = done.clone();
        sorted.sort();
        assert_eq!(done, sorted, "the completed list took the name order");
        menu.input(&mut w, &mut r, &player, 0x27).expect("swap back");
        assert_eq!(listed(&mut menu, "active quests").len(), 8);
    }

    /// Q and E step through the tabs in the menu's order, a screen's own hot key and Esc close.
    #[test]
    fn the_tabs_step_and_close() {
        let Some((mut w, mut r, player, mut menu)) = setup() else { return };
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Equip)).expect("open");
        menu.input(&mut w, &mut r, &player, EV_NEXT_MENU).expect("E");
        assert_eq!(menu.current, Some(ScreenId::Inventory));
        menu.input(&mut w, &mut r, &player, EV_PREV_MENU).expect("Q");
        menu.input(&mut w, &mut r, &player, EV_PREV_MENU).expect("Q");
        assert_eq!(menu.current, Some(ScreenId::Options));
        menu.input(&mut w, &mut r, &player, EV_EQUIP + ScreenId::Options.index() as u32).expect("O");
        assert!(!menu.is_open(), "the screen's own hot key closes the menu");
        menu.open(&mut w, &mut r, &player, None).expect("open the last");
        assert_eq!(menu.current, Some(ScreenId::Options));
        menu.input(&mut w, &mut r, &player, EV_ESCAPE).expect("esc");
        assert!(!menu.is_open());
    }

    /// The creature `menu` shows (the party's first).
    fn leader(r: &Runner) -> u32 {
        menu_data::party(r)[0]
    }

    fn hit_points(r: &Runner, id: u32) -> u32 {
        menu_data::creature(r, id).expect("a creature").object.current_hit_points()
    }

    /// The first medpac stack the party holds: its id and size.
    fn medpacs(r: &Runner) -> Option<(u32, u32)> {
        r.server.party.items.iter().find(|i| i.properties[0].iter().any(|p| p.kind == 10) && menu_data::base_int(r, i.base_item, "itemtype") == 0x2d).map(|i| (i.object.id.0, i.stack_size))
    }

    fn total_medpacs(r: &Runner) -> u32 {
        r.server.party.items.iter().filter(|i| i.properties[0].iter().any(|p| p.kind == 10) && menu_data::base_int(r, i.base_item, "itemtype") == 0x2d).map(|i| i.stack_size).sum()
    }

    /// Using a medpac from the inventory (the useable filter, Accept on the entry):
    /// and cast its spell on the leader through tsl-sim's cast path; after the
    /// events run the leader is healed and the stack one lower. A full-health leader gets the
    /// message of instead and keeps the stack.
    #[test]
    fn using_a_medpac_from_the_inventory_heals_and_decrements() {
        let Some((mut w, mut r, player, mut menu)) = setup_at("__REDEMPTION_TEST_SAVES__/301NAR-party", "301nar") else { return };
        let me = leader(&r);
        let total = total_medpacs(&r);
        let medpac = medpacs(&r).expect("a medpac stack in the party's items");
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Inventory)).expect("open");
        let _ = log(&mut menu);
        // Filter 9 (the useable ones): right, 6, 7, 8, 9. only asks for the list: the
        // next update builds it.
        for _ in 0..4 {
            menu.input(&mut w, &mut r, &player, EV_RIGHT).expect("filter");
        }
        assert!(!log(&mut menu).contains("filter 9"));
        menu.frame(&mut w, &mut r, &player).expect("frame");
        let l = log(&mut menu);
        assert!(l.contains("filter 9"), "{l}");
        // Down to the plain "Medpac" entry.
        let names = l.lines().find(|x| x.contains("filter 9")).and_then(|x| x.split(": ").last()).expect("the list").to_string();
        let at = names.split(" | ").position(|n| n == "Medpac x10").expect("the Medpac entry");
        for _ in 0..at {
            menu.input(&mut w, &mut r, &player, EV_DOWN).expect("down");
        }
        // At full health: the message, nothing used.
        menu.input(&mut w, &mut r, &player, EV_ACCEPT).expect("accept");
        let l = log(&mut menu);
        assert!(l.contains("inventory: message:"), "{l}");
        assert_eq!(medpacs(&r), Some(medpac), "{l}");
        assert_eq!(total_medpacs(&r), total, "{l}");
        // Hurt: the same accept casts.
        let max = hit_points(&r, me);
        if let Some(tsl_sim::area::Thing::Creature(c)) = r.server.area.as_mut().and_then(|a| a.objects.get_mut(&tsl_world::ObjectId(me))) {
            c.data.object.current_hp = 5;
        }
        assert_eq!(hit_points(&r, me), 5);
        menu.input(&mut w, &mut r, &player, EV_ACCEPT).expect("accept");
        let l = log(&mut menu);
        assert!(l.contains("spell cast"), "{l}");
        assert_eq!(total_medpacs(&r), total - 1, "{l}");
        // : the list kept for the next update (bits 0 and 2), which builds it with the selection the use
        // left and clears both.
        let selected = |w: &mut MemWorld<ResHost>, menu: &InGameMenu| {
            let list = menu.screens[ScreenId::Inventory.index()].as_ref().and_then(|s| s.panel().get("LB_ITEMS")).expect("LB_ITEMS");
            w.r16(list + listbox::SELECTED).expect("selected") as i16
        };
        let before = selected(&mut w, &menu);
        assert_eq!(before, at as i16);
        menu.frame(&mut w, &mut r, &player).expect("frame");
        assert_eq!(selected(&mut w, &menu), before);
        for _ in 0..20 {
            r.frame(100_000, &mut tsl_sim::script::Quiet);
        }
        assert!(hit_points(&r, me) > 5, "healed from 5 to {} (max {max})", hit_points(&r, me));
        eprintln!("the leader healed from 5 to {} (max {max}); medpacs {total} -> {}", hit_points(&r, me), total_medpacs(&r));
    }

    #[test]
    fn the_inventory_clears_the_new_items_it_described_when_it_closes() {
        let Some((mut w, mut r, player, mut menu)) = setup_at("__REDEMPTION_TEST_SAVES__/301NAR-party", "301nar") else { return };
        const NEW: u32 = tsl_world::item::flags::NEW;
        let me = leader(&r);
        // The first row: the leader's first worn item in slot order (the weapons and hide slots are left out).
        let first = (0..20u32).map(|i| 1u32 << i).filter(|b| ![0x4000, 0x8000, 0x10000, 0x20000].contains(b)).find_map(|b| menu_data::equipped(&r, me, b).map(|i| i.object.id.0)).expect("a worn item");
        let loose = r.server.party.items.last().map(|i| i.object.id.0).expect("a loose item");
        let set_new = |r: &mut Runner, id: u32| {
            if let Some(i) = r.server.party.items.iter_mut().find(|i| i.object.id.0 == id) {
                i.flags |= NEW;
            }
            if let Some(tsl_sim::area::Thing::Creature(c)) = r.server.area.as_mut().and_then(|a| a.objects.get_mut(&tsl_world::ObjectId(me))) {
                for (_, i) in c.data.equipment.iter_mut().filter(|(_, i)| i.object.id.0 == id) {
                    i.flags |= NEW;
                }
            }
        };
        set_new(&mut r, first);
        set_new(&mut r, loose);
        let flag = |r: &Runner, id: u32| menu_data::find_item(r, me, id).map(|i| i.flags & NEW != 0);
        assert_eq!((flag(&r, first), flag(&r, loose)), (Some(true), Some(true)));
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Inventory)).expect("open");
        menu.frame(&mut w, &mut r, &player).expect("frame");
        // A worn item is not used by its accept: BTN_USEITEM greyed.
        let button = menu.screens[ScreenId::Inventory.index()].as_ref().and_then(|s| s.panel().get("BTN_USEITEM")).expect("BTN_USEITEM");
        let colour = |w: &mut MemWorld<ResHost>, at: u32| [0, 4, 8].map(|k| w.rf32(at + k).expect("colour"));
        assert_eq!(colour(&mut w, button + button::TEXT + 0x18 + 0x1c), DARK);
        assert_eq!(colour(&mut w, button + button::BORDER + tsl_gui::obj::border::COLOR), GREY);
        // Still new while the screen is up; closed by its own key, the described one is seen, the other stays new.
        assert_eq!(flag(&r, first), Some(true));
        menu.input(&mut w, &mut r, &player, EV_ESCAPE).expect("close");
        assert!(menu.current.is_none());
        assert_eq!((flag(&r, first), flag(&r, loose)), (Some(false), Some(true)));
        assert!(log(&mut menu).contains("inventory: closed, 1 new items seen"));
    }

    /// The equipment list marks what the member can't equip ( / :
    /// CanEquipItem refuses it, mark 2; the other hand's weapon doesn't go with it, mark 3: drawn
    /// red) for Meetra, Atton and T3-M4 over 301NAR-party (T3-M4 swapped in for Mira by the party
    /// selection), by the standalone rules: Atton's jacket is his alone, a droid wears no implant a
    /// Jedi would and the reverse.
    #[test]
    fn the_equip_list_marks_what_cant_be_equipped() {
        let Some((mut w, mut r, player, mut menu)) = setup_at("__REDEMPTION_TEST_SAVES__/301NAR-party", "301nar") else { return };
        // Mira out, T3-M4 in (click portrait to focus, then Add/Remove).
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Party)).expect("open");
        for tag in ["BTN_NPC7", "BTN_ACCEPT", "BTN_NPC8", "BTN_ACCEPT", "BTN_DONE"] {
            assert!(menu.click_control(&mut w, &mut r, &player, tag).expect("click"), "{tag}");
        }
        let l = log(&mut menu);
        assert!(l.contains("party: done: Mira leaves, T3-M4 joins"), "{l}");
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Equip)).expect("open");
        let mut all: Vec<(String, Vec<String>)> = Vec::new();
        for _ in 0..3 {
            let id = menu_data::party(&r)[menu.member];
            let name = member_name(&mut r, id);
            let mut marked = Vec::new();
            for tag in ["BTN_INV_WEAP_R", "BTN_INV_WEAP_L", "BTN_INV_HEAD", "BTN_INV_BODY", "BTN_INV_ARM_L", "BTN_INV_HANDS", "BTN_INV_IMPLANT", "BTN_INV_BELT", "BTN_INV_WEAP_R2", "BTN_INV_WEAP_L2"] {
                let _ = log(&mut menu);
                assert!(menu.hover_control(&mut w, &mut r, &player, tag).expect("hover"), "{tag}");
                let l = log(&mut menu);
                for line in l.lines().filter(|x| x.starts_with("equip: slot ")) {
                    for entry in line.split(": ").last().unwrap_or("").split(" | ") {
                        if entry.ends_with("[no]") || entry.ends_with("[hands]") {
                            marked.push(format!("{tag} {entry}"));
                        }
                    }
                }
            }
            eprintln!("{name}: {} red entries: {}", marked.len(), marked.join("; "));
            all.push((name, marked));
            menu.input(&mut w, &mut r, &player, EV_NEXT_MEMBER).expect("next member");
        }
        let of = |name: &str| &all.iter().find(|a| a.0 == name).unwrap_or_else(|| panic!("{name} in {:?}", all.iter().map(|a| &a.0).collect::<Vec<_>>())).1;
        let has = |name: &str, what: &str| of(name).iter().any(|m| m.contains(what));
        // Atton's jacket is Atton's (the PC limitation): red for Meetra, not for Atton, and not listed for the droid (DroidOrHuman).
        // The droid's own modules are red for him; the War Bowcaster isn't (the bonus feats his
        // equipped items' properties give at load, effect 83, include its proficiency).
        assert!(has("Meetra Surik", "BTN_INV_BODY Atton's Ribbed Jacket [no]"), "{all:?}");
        assert!(!has("Atton", "Atton's Ribbed Jacket"), "{all:?}");
        assert!(!has("T3-M4", "Atton's Ribbed Jacket") && !has("T3-M4", "War Bowcaster") && has("T3-M4", "BTN_INV_HEAD Droid Assassination Module [no]"), "{all:?}");
        // Implants: the Jedi can't use the packages (the Implant feat), Atton can.
        assert!(has("Meetra Surik", "BTN_INV_IMPLANT Reflex Package [no]") && !has("Atton", "BTN_INV_IMPLANT Reflex Package"), "{all:?}");
        // The second set: a lightsaber in the right hand beside Atton's other weapon doesn't pair.
        assert!(has("Atton", "BTN_INV_WEAP_R2") && all.iter().all(|a| !a.1.is_empty()), "{all:?}");
    }

    /// The second weapon set and its swap: a weapon put in the second set's right hand through the
    /// equipment list (EQUIP_ITEM with 0x40000: RunEquip over the standalone CanEquipItem, no
    /// properties applied), then the swap button crosses the sets:
    /// the hands hold the second set's weapon and the second set the hands'. A second swap puts
    /// them back.
    #[test]
    fn the_second_weapon_set_and_the_swap() {
        let Some((mut w, mut r, player, mut menu)) = setup_at("__REDEMPTION_TEST_SAVES__/301NAR-party", "301nar") else { return };
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Equip)).expect("open");
        let me = menu_data::party(&r)[0];
        let held = |r: &Runner, bit: u32| menu_data::equipped(r, me, bit).map(|i| i.object.id.0);
        let first = held(&r, 0x10).expect("a weapon in the right hand");
        // A weapon from the party's items that fits the second set's right hand and Meetra can equip.
        let pick = menu_data::loose_items(&r, me)
            .into_iter()
            .find(|i| menu_data::equipable_slots(&r, i.base_item) & 0x10 != 0 && menu_data::can_equip(&r, me, i.object.id.0, 0x4_0000) == Some(1) && menu_data::base_int(&r, i.base_item, "weaponwield") != 3)
            .map(|i| (i.object.id.0, i.base_item))
            .expect("a one-handed weapon Meetra can equip");
        assert!(crate::gui_equip::equip(&mut r, me, pick.0, 0x4_0000), "equipped in the second set");
        assert_eq!(held(&r, 0x4_0000), Some(pick.0));
        assert_eq!(held(&r, 0x10), Some(first), "the hands are as they were");
        let _ = log(&mut menu);
        assert!(menu.click_control(&mut w, &mut r, &player, "BTN_SWAPWEAPONS").expect("swap"));
        let l = log(&mut menu);
        assert!(l.contains("swap weapons"), "{l}");
        assert_eq!(held(&r, 0x10), Some(pick.0), "{l}");
        assert_eq!(held(&r, 0x4_0000), Some(first), "{l}");
        assert!(menu.click_control(&mut w, &mut r, &player, "BTN_SWAPWEAPONS").expect("swap back"));
        assert_eq!(held(&r, 0x10), Some(first));
        assert_eq!(held(&r, 0x4_0000), Some(pick.0));
    }

    /// Whether a control of the menu bar is shown (its visible bit).
    fn shown(w: &mut MemWorld<ResHost>, menu: &InGameMenu, tag: &str) -> bool {
        use tsl_gui::world::Mem as _;
        let Some(c) = menu.top.get(tag) else { return false };
        w.r32(c + control::FLAGS).expect("flags") & control::VISIBLE != 0
    }

    /// A menu bar button pressed by the mouse (moved onto its middle, down, up): the tag the release reached.
    fn press(w: &mut MemWorld<ResHost>, r: &mut Runner, player: &Player, menu: &mut InGameMenu, tag: &str) -> Option<String> {
        let c = menu.top.get(tag).unwrap_or_else(|| panic!("{tag}"));
        let extent = |w: &mut MemWorld<ResHost>, at: u32| [0, 1, 2, 3].map(|i| w.ri32(at + 4 + 4 * i).expect("extent"));
        let (pe, ce) = (extent(w, menu.top.panel), extent(w, c));
        let m = w.manager;
        w.tcall(crate::gui::F_MOUSE_MOVE, m, &[(pe[0] + ce[0] + ce[2] / 2) as u32, (pe[1] + ce[1] + ce[3] / 2) as u32]).expect("mouse");
        w.reset_scratch();
        menu.mouse_moved(w, r, player).expect("hover");
        menu.click(w, r, player, true).expect("down");
        menu.click(w, r, player, false).expect("up")
    }

    /// The tab buttons' thunks hand the screen indexes menu_bar.rs pins, and this file's table of
    /// tabs says the same.
    #[test]
    fn the_tab_table_is_the_thunks() {
        for (button, _tip, _key, screen) in TAB_TOOLTIPS {
            assert_eq!(tsl_render::menu_bar::tab_screen(button), Some(screen.index() as u32), "{button}");
            assert_eq!(screen.button(), button);
        }
        // The tooltips the constructor writes, member by member.
        for ((tag, tip), (button, strref, key, _)) in tsl_render::menu_ctor::TAB_TAGS.iter().zip(tsl_render::menu_ctor::TAB_TOOLTIPS).zip(TAB_TOOLTIPS) {
            assert_eq!((*tag, tip.0, tip.1), (button, strref, key));
        }
    }

    #[test]
    fn the_menu_bar_is_the_constructors_object() {
        use tsl_render::menu_ctor as port;
        let Some((mut w, mut r, player, mut menu)) = setup() else { return };
        let p = menu.top.panel;
        assert_eq!(w.r32(p).unwrap(), port::VTABLE);
        for (off, tag) in port::LBLH.iter().zip(port::LBLH_TAGS).chain(port::TABS.iter().zip(port::TAB_TAGS)) {
            assert_eq!(menu.top.get(tag), Some(p + off), "{tag}");
        }
        for (off, (strref, key)) in port::TABS.iter().zip(port::TAB_TOOLTIPS) {
            assert_eq!((w.r32(p + off + control::TOOLTIP_STRREF).unwrap(), w.r32(p + off + control::TOOLTIP_KEY).unwrap()), (strref, key));
        }
        assert_eq!(menu.top.get("LBL_CHAR1"), Some(p + port::CHAR + 0x548));
        assert_eq!(menu.top.get("BTN_CHANGE3"), Some(p + port::CHANGE3));
        assert_eq!(menu.top.get("LBL_DISABLED1"), None, "top_p.gui calls it LBL_DISABLE1");
        for t in ["LBL_TOP_CLASS1", "LBL_CHARNAME"] {
            let c = menu.top.get(t).unwrap();
            assert_ne!(w.r32(c + control::FLAGS).unwrap() & control::MOUSE_TRANSPARENT, 0, "{t}");
        }
        assert_eq!(menu.prompts, port::PROMPTS.map(|o| p + o));
        for q in menu.prompts {
            assert_eq!(w.r32(q).unwrap(), port::ICON_VTABLE);
            assert_eq!(w.r32(q + control::FLAGS).unwrap() & (control::ENABLED | control::HIGHLIGHTS), 0);
        }
        // The panel's list holds each tab label at its .gui ID, the screens' order.
        let list = w.r32(p + tsl_gui::obj::panel::CONTROLS).unwrap();
        for (i, tag) in ["LBLH_EQU", "LBLH_INV", "LBLH_CHA", "LBLH_ABI", "LBLH_MSG", "LBLH_JOU", "LBLH_MAP", "LBLH_OPT"].iter().enumerate() {
            assert_eq!(w.r32(list + 4 * i as u32).unwrap(), menu.top.get(tag).unwrap(), "{tag}");
        }
        for id in [ScreenId::Abilities, ScreenId::Map, ScreenId::Options, ScreenId::Equip] {
            menu.open(&mut w, &mut r, &player, Some(id)).unwrap();
            let active = w.r32(p + tsl_gui::obj::panel::ACTIVE).unwrap();
            let want = ["LBLH_EQU", "LBLH_INV", "LBLH_CHA", "LBLH_ABI", "LBLH_MSG", "LBLH_JOU", "LBLH_MAP", "LBLH_OPT"][id.index()];
            assert_eq!(menu.top.tag(active), Some(want));
            assert!(log(&mut menu).contains(&format!("SetActiveControlID({}): {want} active", id.index())));
        }
        // virtual method ran: with a party of more than one the first prompt's bit is set; nothing of it is drawn.
        let party = menu_data::party(&r).len();
        assert_eq!(w.r32(menu.prompts[0] + control::FLAGS).unwrap() & control::VISIBLE != 0, party > 1);
        w.take_draws();
        for p in menu.panels() {
            w.tcall(crate::gui::F_PANEL_DRAW, p, &[0]).unwrap();
        }
        let names: Vec<Vec<u8>> = w
            .take_draws()
            .into_iter()
            .filter_map(|d| match d {
                tsl_gui::mem::Draw::Image { name, .. } | tsl_gui::mem::Draw::Buffered { name, .. } => Some(name),
                _ => None,
            })
            .collect();
        assert!(!names.is_empty(), "the menu drew");
        assert!(!names.iter().any(|n| n.starts_with(b"cus_button")), "a prompt drew");
    }

    /// over 301NAR-party (three members): BTN_CHANGE2 moves the controlled member one living member on, BTN_CHANGE3
    /// two (back to the first with three), the other members' slots show the three-member party's, and the
    /// vitality bar is the game's red (poison: green).
    #[test]
    fn the_portrait_buttons_step_the_member_and_the_bars_match_expected() {
        let Some((mut w, mut r, player, mut menu)) = setup_at("__REDEMPTION_TEST_SAVES__/301NAR-party", "301nar") else { return };
        let party = menu_data::party(&r);
        if party.len() != 3 {
            return;
        }
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Equip)).expect("open");
        for tag in ["LBL_CHAR2", "LBL_BACK2", "BTN_CHANGE2", "LBL_CHAR3", "LBL_BACK3", "BTN_CHANGE3", "LBL_CHAR1", "PB_VIT1", "PB_FORCE1"] {
            assert!(shown(&mut w, &menu, tag), "{tag}");
        }
        let vit = menu.top.get("PB_VIT1").expect("PB_VIT1");
        {
            use tsl_gui::world::Mem as _;
            let at = vit + tsl_gui::obj::progress::PROGRESS + tsl_gui::obj::border::COLOR;
            let colour = [0, 1, 2].map(|k| w.r32(at + 4 * k).expect("colour"));
            assert_eq!(colour, tsl_render::hud_rules::VITALITY_COLOR);
        }
        assert_eq!(menu.member, 0);
        assert_eq!(press(&mut w, &mut r, &player, &mut menu, "BTN_CHANGE2").as_deref(), Some("BTN_CHANGE2"));
        let l = log(&mut menu);
        assert_eq!(menu.member, 1, "{l}");
        assert_eq!(press(&mut w, &mut r, &player, &mut menu, "BTN_CHANGE3").as_deref(), Some("BTN_CHANGE3"));
        assert_eq!(menu.member, 0, "one place on and two more round a party of three");
        let l2 = log(&mut menu);
        assert!(l.contains("menu member 1") && l2.contains("menu member 0"), "{l} {l2}");
        // The status flags: shows the level-up mark of the member shown when CanLevelUp holds.
        let marked = tsl_sim::levelup::can_level_up(&mut r, party[0]).unwrap_or(false);
        assert_eq!(shown(&mut w, &menu, "LBL_LEVELUP1"), marked);
        assert!(!shown(&mut w, &menu, "LBL_DISABLED1"));
    }

    /// `living_step` starts from the member shown, held to the party's last index with `min` (a clamp: an input above the bound
    /// and one at the lower bound, both in release mode, since rustc 1.99.0 mishandles some clamps written as an `if` over a
    /// `max` or `min`): a member index past the party starts at the last member, so one step is the first.
    #[test]
    fn the_step_starts_from_a_member_held_to_the_party() {
        let Some((_w, mut r, _player, mut menu)) = setup_at("__REDEMPTION_TEST_SAVES__/301NAR-party", "301nar") else { return };
        let n = menu_data::party(&r).len();
        if n < 2 {
            return;
        }
        menu.member = 7 * n;
        assert_eq!(menu.living_step(&mut r, 1), (0, true), "above the party: the last member, one on is the first");
        menu.member = n - 1;
        assert_eq!(menu.living_step(&mut r, 1), (0, true));
        menu.member = 0;
        assert_eq!(menu.living_step(&mut r, 1), (1, true), "the lower bound");
    }

    /// The party selection by mouse: click Atton -> hover over Bao-Dur without stealing -> Remove,
    /// click Bao-Dur -> hover over Atton without stealing -> Add, Done: tsl-sim's party has Mira and Bao-Dur.
    #[test]
    fn the_party_selection_changes_the_party() {
        let Some((mut w, mut r, player, mut menu)) = setup() else { return };
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Party)).expect("open");
        let center = |w: &mut MemWorld<ResHost>, menu: &InGameMenu, tag: &str| -> (i32, i32) {
            let p = menu.panels().last().copied().expect("party panel");
            let c = menu.controls().iter().find(|t| t.0 == tag).map(|t| t.2).unwrap_or_else(|| panic!("{tag}"));
            let pe = extent_of(w, p + tsl_gui::obj::panel::EXTENT).expect("panel extent");
            let ce = extent_of(w, c + control::EXTENT).expect("ctrl extent");
            (pe[0] + ce[0] + ce[2] / 2, pe[1] + ce[1] + ce[3] / 2)
        };
        let hover = |w: &mut MemWorld<ResHost>, r: &mut Runner, menu: &mut InGameMenu, x: i32, y: i32| {
            let m = w.manager;
            w.tcall(crate::gui::F_MOUSE_MOVE, m, &[x as u32, y as u32]).expect("mouse");
            w.reset_scratch();
            menu.mouse_moved(w, r, &player).expect("hover");
        };
        let click = |w: &mut MemWorld<ResHost>, r: &mut Runner, menu: &mut InGameMenu, x: i32, y: i32| {
            hover(w, r, menu, x, y);
            menu.click(w, r, &player, true).expect("down");
            menu.click(w, r, &player, false).expect("up")
        };
        let accept = center(&mut w, &menu, "BTN_ACCEPT");
        let done = center(&mut w, &menu, "BTN_DONE");
        let npc0 = center(&mut w, &menu, "BTN_NPC0");
        let npc1 = center(&mut w, &menu, "BTN_NPC1");
        // Click Atton to select, hover across Bao-Dur (must NOT steal selection!), then click Remove.
        assert_eq!(click(&mut w, &mut r, &mut menu, npc0.0, npc0.1).as_deref(), Some("BTN_NPC0"));
        hover(&mut w, &mut r, &mut menu, npc1.0, npc1.1);
        assert_eq!(click(&mut w, &mut r, &mut menu, accept.0, accept.1).as_deref(), Some("BTN_ACCEPT"));
        // Click Bao-Dur to select, hover back across Atton (must NOT steal!), then click Add.
        assert_eq!(click(&mut w, &mut r, &mut menu, npc1.0, npc1.1).as_deref(), Some("BTN_NPC1"));
        hover(&mut w, &mut r, &mut menu, npc0.0, npc0.1);
        assert_eq!(click(&mut w, &mut r, &mut menu, accept.0, accept.1).as_deref(), Some("BTN_ACCEPT"));
        let l = log(&mut menu);
        assert!(l.contains("party: dropped Atton (1 picked)") && l.contains("party: picked Bao-Dur (2 picked)"), "{l}");
        assert_eq!(click(&mut w, &mut r, &mut menu, done.0, done.1).as_deref(), Some("BTN_DONE"));
        let l = log(&mut menu);
        assert!(l.contains("party: done: Atton leaves, Bao-Dur joins"), "{l}");
        assert!(!menu.is_open());
        assert_eq!(r.server.party.npcs[1..], [7, 1]);
    }

    /// over 201TEL (Atton and Mira picked): Atton dropped, Bao-Dur picked, Done. Bao-Dur stands at
    /// ComputeSafeLocation(5.0), facing the leader's way; the tail asks for the
    /// client objects' update and the menu's close; virtual method asked for the tutorial 0x29 and locked the menu bar's
    /// member buttons, which answer 0x1d45f while the screen is up.
    #[test]
    fn the_party_apply_places_the_new_member_by_the_formation() {
        let Some((mut w, mut r, player, mut menu)) = setup() else { return };
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Party)).expect("open");
        let l = log(&mut menu);
        let tutorial = l.find("party: client: Tutorial(41)").expect(&l);
        let lock = l.find("party: client: MemberChangeLocked(true)").expect(&l);
        assert!(tutorial < lock, "{l}");
        let change = menu.top.get("BTN_CHANGE2").expect("BTN_CHANGE2");
        let extent = |w: &mut MemWorld<ResHost>, at: u32| [0, 1, 2, 3].map(|i| w.ri32(at + 4 + 4 * i).expect("extent"));
        let (pe, ce) = (extent(&mut w, menu.top.panel), extent(&mut w, change));
        let m = w.manager;
        w.tcall(crate::gui::F_MOUSE_MOVE, m, &[(pe[0] + ce[0] + ce[2] / 2) as u32, (pe[1] + ce[1] + ce[3] / 2) as u32]).expect("mouse");
        w.reset_scratch();
        menu.mouse_moved(&mut w, &mut r, &player).expect("hover");
        menu.click(&mut w, &mut r, &player, true).expect("down");
        assert_eq!(menu.click(&mut w, &mut r, &player, false).expect("up").as_deref(), Some("BTN_CHANGE2"));
        assert!(log(&mut menu).contains(&format!("menu: message: {}", String::from_utf8_lossy(&w.host.talk(0x1d45f)))));
        assert_eq!(menu.current, Some(ScreenId::Party));
        // The box is up over the menu (SetAllowCancel(0), the text, AddPanel(1, 1)): only OK answers it.
        let up = menu.controls();
        assert!(up.iter().any(|t| t.0 == "BTN_OK") && !up.iter().any(|t| t.0 == "BTN_CANCEL"), "{up:?}");
        assert!(menu.click_control(&mut w, &mut r, &player, "BTN_OK").expect("OK"));
        assert!(!menu.controls().iter().any(|t| t.0 == "BTN_OK"), "the box is down");
        let leader = r.server.party.creatures[0];
        let (at, facing) = menu_data::creature(&r, leader).map(|c| (c.object.position(), c.object.orientation())).expect("the leader");
        let spot = crate::gui_party::selection_spot(&r, at, facing, 1);
        for tag in ["BTN_NPC0", "BTN_ACCEPT", "BTN_NPC1", "BTN_ACCEPT", "BTN_DONE"] {
            assert!(menu.click_control(&mut w, &mut r, &player, tag).expect("click"), "{tag}");
        }
        let l = log(&mut menu);
        assert!(l.contains("party: done: Atton leaves, Bao-Dur joins as"), "{l}");
        let update = l.find("party: client: UpdateClientObjects").expect(&l);
        let close = l.find("party: client: CloseMenu").expect(&l);
        assert!(update < close, "{l}");
        assert!(!l.contains("party: client: InputClass"), "the menu's screen is not a script's: {l}");
        let bao = r.server.party.creature_of_npc(1).expect("Bao-Dur's creature");
        let c = menu_data::creature(&r, bao).expect("in the area");
        let s = &r.server;
        let area = s.area.as_ref().unwrap();
        let walker = tsl_sim::place::walker(c, &s.rules);
        let expected = area.compute_safe_location(spot, 5.0, &walker, true).ok().flatten().unwrap_or(spot);
        assert_eq!(c.object.position(), expected, "spot {spot:?}");
        assert_eq!(c.object.orientation(), facing);
    }

    /// virtual method over 201TEL: the leader in a fight is case: the
    /// party may not change (0x1eee4).
    #[test]
    fn the_party_may_not_change_in_a_fight() {
        let Some((mut w, mut r, player, mut menu)) = setup() else { return };
        let leader = r.server.party.creatures[0];
        if let Some(tsl_sim::area::Thing::Creature(c)) = r.server.area.as_mut().and_then(|a| a.objects.get_mut(&tsl_world::ObjectId(leader))) {
            let f = &mut c.data.combat_round.creature_fields;
            f.push((tsl_combat::creature_field::IN_COMBAT.0, 1));
            f.push((tsl_sim::combat::COMBAT_STATE_BYTE.0, 1));
        }
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Party)).expect("open");
        let l = log(&mut menu);
        assert!(l.contains(&format!("may not change: {}", String::from_utf8_lossy(&w.host.talk(0x1eee4)))), "{l}");
    }

    /// The character sheet's level up over 201TEL: the Exile given level 30's experience,
    /// BTN_LEVELUP's screens (skills and powers recommended, the finish), the message handled
    /// by tsl-sim; then the sheet shows level 30 and the buttons go.
    #[test]
    fn the_menu_levels_the_exile_up() {
        let Some((mut w, mut r, player, mut menu)) = setup() else { return };
        let id = r.server.party.creatures[0];
        let next = r.server.rules.rule_tables.as_ref().map(|t| t.experience[29]).expect("exptable");
        assert!(tsl_sim::levelup::grant_experience(&mut r, id, next));
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Character)).expect("open");
        let _ = log(&mut menu);
        menu.act(&mut w, &mut r, &player, Act::LevelUp).expect("level up");
        assert!(menu.levelup.is_some());
        // The popups of the feats (0xa512) and automatic powers the level gives are modal over the panels.
        while menu.levelup.as_ref().is_some_and(|l| l.front() == Some(crate::gui_chargen::Kind::SkillInfo)) {
            menu.levelup.as_mut().expect("the level up").press_tag(&mut w, "BTN_OK").expect("OK");
        }
        for tag in ["BTN_STEPNAME2", "BTN_RECOMMENDED", "BTN_ACCEPT", "BTN_STEPNAME4", "RECOMMENDED_BTN", "ACCEPT_BTN", "BTN_STEPNAME5"] {
            // The powers screen's popup of the automatic powers is modal too.
            while menu.levelup.as_ref().is_some_and(|l| l.front() == Some(crate::gui_chargen::Kind::SkillInfo)) {
                menu.levelup.as_mut().expect("the level up").press_tag(&mut w, "BTN_OK").expect("OK");
            }
            menu.levelup.as_mut().expect("the level up").press_tag(&mut w, tag).expect(tag);
        }
        menu.level_up_after(&mut w, &mut r, &player).expect("after");
        let l = log(&mut menu);
        assert!(menu.levelup.is_none(), "{l}");
        assert!(l.contains("the server levelled true: level Some(30)"), "{l}");
        // The popups the two screens raised: the granted feat (0xa512) and power (0x1b413).
        assert!(l.contains("message 0xa512") && l.contains("message 0x1b413"), "{l}");
        assert_eq!(tsl_sim::levelup::can_level_up(&r, id), Some(false));
        assert!(l.contains("character: Meetra Surik:"), "{l}");
    }

    #[test]
    fn the_menus_level_up_takes_the_games_events() {
        let Some((mut w, mut r, player, mut menu)) = setup() else { return };
        let id = r.server.party.creatures[0];
        let next = r.server.rules.rule_tables.as_ref().map(|t| t.experience[29]).expect("exptable");
        assert!(tsl_sim::levelup::grant_experience(&mut r, id, next));
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Character)).expect("open");
        menu.act(&mut w, &mut r, &player, Act::LevelUp).expect("level up");
        while menu.levelup.as_ref().is_some_and(|l| l.front() == Some(crate::gui_chargen::Kind::SkillInfo)) {
            menu.levelup.as_mut().expect("the level up").press_tag(&mut w, "BTN_OK").expect("OK");
        }
        assert_eq!(menu.levelup.as_ref().map(|l| l.front()), Some(Some(crate::gui_chargen::Kind::LevelUpPanel)));
        // An event the panel has no case for: only its own HandleInputEvent, nothing changes.
        menu.input(&mut w, &mut r, &player, 0x31).expect("up");
        assert!(menu.levelup.is_some());
        // The first step's back is the cancel: the screens come down and the sheet is back.
        menu.input(&mut w, &mut r, &player, EV_ESCAPE).expect("back");
        let l = log(&mut menu);
        assert!(menu.levelup.is_none(), "{l}");
        assert!(l.contains("levelup: cancelled"), "{l}");
    }

    /// The level up over the in-game menu takes the mouse through the manager (`click`): the pop-ups' OK and a step's
    /// buttons by a press and a release at their middle, and a press on the powers chart selects the cell under it
    /// (0x1f8); the refusal 0x1eba5 a press on OK raises closes by its OK too. (The press used to go to the hover
    /// control and the release to whatever was under the mouse, and the chart took no press at all.)
    #[test]
    fn the_menus_level_up_takes_the_mouse_through_the_manager() {
        let Some((mut w, mut r, player, mut menu)) = setup() else { return };
        let id = r.server.party.creatures[0];
        let next = r.server.rules.rule_tables.as_ref().map(|t| t.experience[29]).expect("exptable");
        assert!(tsl_sim::levelup::grant_experience(&mut r, id, next));
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Character)).expect("open");
        menu.act(&mut w, &mut r, &player, Act::LevelUp).expect("level up");
        let front = |menu: &InGameMenu| menu.levelup.as_ref().and_then(|l| l.front());
        // The mouse to the middle of `tag` on the level up's front screen, then the button down and up.
        let click = |w: &mut MemWorld<ResHost>, r: &mut Runner, menu: &mut InGameMenu, tag: &str| -> Option<String> {
            let l = menu.levelup.as_ref().expect("the level up");
            let s = l.screens.last().expect("a screen");
            let c = s.get(tag).unwrap_or_else(|| panic!("no {tag}"));
            let p = w.rext(s.panel + tsl_gui::obj::panel::EXTENT).unwrap();
            let e = w.rext(c + control::EXTENT).unwrap();
            let m = w.manager;
            w.tcall(crate::gui::F_MOUSE_MOVE, m, &[(p.left + e.left + e.width / 2) as u32, (p.top + e.top + e.height / 2) as u32]).unwrap();
            w.reset_scratch();
            menu.mouse_moved(w, r, &player).unwrap();
            menu.click(w, r, &player, true).unwrap();
            menu.click(w, r, &player, false).unwrap()
        };
        while front(&menu) == Some(crate::gui_chargen::Kind::SkillInfo) {
            assert_eq!(click(&mut w, &mut r, &mut menu, "BTN_OK").as_deref(), Some("BTN_OK"));
        }
        for tag in ["BTN_STEPNAME2", "BTN_RECOMMENDED", "BTN_ACCEPT", "BTN_STEPNAME4"] {
            assert_eq!(click(&mut w, &mut r, &mut menu, tag).as_deref(), Some(tag));
        }
        while front(&menu) == Some(crate::gui_chargen::Kind::SkillInfo) {
            assert_eq!(click(&mut w, &mut r, &mut menu, "BTN_OK").as_deref(), Some("BTN_OK"));
        }
        assert_eq!(front(&menu), Some(crate::gui_chargen::Kind::Powers));
        assert_eq!(click(&mut w, &mut r, &mut menu, "ACCEPT_BTN").as_deref(), Some("ACCEPT_BTN"));
        assert_eq!(front(&menu), Some(crate::gui_chargen::Kind::Message), "0x1eba5: a power to pick");
        assert_eq!(click(&mut w, &mut r, &mut menu, "BTN_OK").as_deref(), Some("BTN_OK"));
        assert_eq!(front(&menu), Some(crate::gui_chargen::Kind::Powers));
        // A press on the chart's second row, first cell: selected (0x1f8).
        let (x, y) = menu.levelup.as_ref().unwrap().feat_cell_point(&mut w, 1, 0).expect("the cell");
        let m = w.manager;
        w.tcall(crate::gui::F_MOUSE_MOVE, m, &[x as u32, y as u32]).unwrap();
        w.reset_scratch();
        menu.mouse_moved(&mut w, &mut r, &player).unwrap();
        menu.click(&mut w, &mut r, &player, true).unwrap();
        menu.click(&mut w, &mut r, &player, false).unwrap();
        let p = menu.levelup.as_ref().and_then(|l| l.levelup.as_ref()).and_then(|s| s.powers.clone()).expect("the powers");
        assert_eq!(p.selected, p.chart[1][0], "{}", log(&mut menu));
    }

    /// The level up opened over the sheet as `--play` draws it (`InGameMenu::draw`, the Peragus scout's a25-levelup):
    /// - on the powers screen the chart's cells are drawn with the panel (uibit_abi_back, one per cell shown: the list
    /// stood empty in `--play`, which drew the panels without the chart)
    /// - after Accept the next frame's menu bar shows the new
    /// class level and no level-up mark (the sheet kept "1" and the arrow).
    #[test]
    fn a_level_up_over_the_sheet_draws_its_portrait_and_chart_and_the_bar_follows() {
        let Some((mut w, mut r, player, mut menu)) = setup() else { return };
        let id = r.server.party.creatures[0];
        // The player known by its PortraitId alone, as the new game makes it.
        let portrait = {
            match r.server.area.as_mut().and_then(|a| a.objects.get_mut(&tsl_world::ObjectId(id))) {
                Some(tsl_sim::area::Thing::Creature(c)) => c.data.object.portrait = [0; 16],
                _ => panic!("the player"),
            }
            menu_data::portrait_of(&r, menu_data::creature(&r, id).expect("the player"))
        };
        assert!(!portrait.is_empty());
        let next = r.server.rules.rule_tables.as_ref().map(|t| t.experience[29]).expect("exptable");
        assert!(tsl_sim::levelup::grant_experience(&mut r, id, next));
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Character)).expect("open");
        menu.frame(&mut w, &mut r, &player).expect("frame");
        // The level up takes the last class: its slot's level label.
        let slot = menu_data::creature(&r, id).map_or(1, |c| c.stats.rules.class_count.clamp(1, 2) as usize);
        let level_label = |w: &mut MemWorld<ResHost>, menu: &InGameMenu| text_of(w, Class::Label, menu.top.get(&format!("LBL_TOP_CLASS{slot}LEVEL")).expect("the level label"));
        let mark = |w: &mut MemWorld<ResHost>, menu: &InGameMenu| w.r32(menu.top.get("LBL_LEVELUP1").expect("the mark") + control::FLAGS).expect("flags") & control::VISIBLE != 0;
        let before = level_label(&mut w, &menu);
        assert!(mark(&mut w, &menu), "the mark is up before the level up");
        menu.act(&mut w, &mut r, &player, Act::LevelUp).expect("level up");
        let images = |w: &mut MemWorld<ResHost>, menu: &InGameMenu| -> Vec<String> {
            let m = w.manager;
            w.tcall(crate::gui::F_DETERMINE_NEED_TO_DRAW, m, &[]).expect("need to draw");
            menu.draw(w, 0.0).expect("draw").into_iter().filter_map(|d| match d { tsl_gui::mem::Draw::Image { name, .. } => Some(String::from_utf8_lossy(&name).to_ascii_lowercase()), _ => None }).collect()
        };
        let drawn = images(&mut w, &menu);
        assert!(drawn.iter().any(|n| *n == portrait), "the portrait {portrait} is drawn: {drawn:?}");
        let front = |menu: &InGameMenu| menu.levelup.as_ref().and_then(|l| l.front());
        let ok = |w: &mut MemWorld<ResHost>, menu: &mut InGameMenu| {
            while front(menu) == Some(crate::gui_chargen::Kind::SkillInfo) {
                menu.levelup.as_mut().expect("the level up").press_tag(w, "BTN_OK").expect("OK");
            }
        };
        ok(&mut w, &mut menu);
        for tag in ["BTN_STEPNAME2", "BTN_RECOMMENDED", "BTN_ACCEPT", "BTN_STEPNAME4"] {
            ok(&mut w, &mut menu);
            menu.levelup.as_mut().expect("the level up").press_tag(&mut w, tag).expect(tag);
        }
        ok(&mut w, &mut menu);
        assert_eq!(front(&menu), Some(crate::gui_chargen::Kind::Powers));
        let rows = menu.levelup.as_ref().and_then(|l| l.levelup.as_ref()).and_then(|s| s.powers.as_ref()).map_or(0, |p| p.chart.len());
        assert!(rows > 0);
        let cells = images(&mut w, &menu).iter().filter(|n| *n == "uibit_abi_back").count();
        assert!(cells > 0, "the chart's {rows} rows have cells drawn");
        for tag in ["RECOMMENDED_BTN", "ACCEPT_BTN", "BTN_STEPNAME5"] {
            ok(&mut w, &mut menu);
            menu.levelup.as_mut().expect("the level up").press_tag(&mut w, tag).expect(tag);
        }
        menu.level_up_after(&mut w, &mut r, &player).expect("after");
        assert!(menu.levelup.is_none(), "{}", log(&mut menu));
        menu.frame(&mut w, &mut r, &player).expect("frame");
        let after = level_label(&mut w, &menu);
        let class_level = menu_data::creature(&r, id).map(|c| c.stats.rules.classes[slot - 1].level).expect("the class level");
        assert_ne!(before, after);
        assert_eq!(after, class_level.to_string(), "{before} -> {after}");
        assert!(!mark(&mut w, &menu), "the level-up mark is gone");
    }

    #[test]
    fn a_dark_exile_s_menu_bar_and_level_up_show_the_alignment_portrait() {
        let Some((mut w, mut r, player, mut menu)) = setup() else { return };
        let id = r.server.party.creatures[0];
        let set = |r: &mut Runner, good_evil: u16| match r.server.area.as_mut().and_then(|a| a.objects.get_mut(&tsl_world::ObjectId(id))) {
            Some(tsl_sim::area::Thing::Creature(c)) => {
                c.data.object.portrait = [0; 16];
                c.data.stats.good_evil = good_evil;
            }
            _ => panic!("the player"),
        };
        set(&mut r, 60);
        let plain = menu_data::portrait_of(&r, menu_data::creature(&r, id).expect("the player"));
        let portrait_id = menu_data::creature(&r, id).expect("the player").object.portrait_id;
        let (vve, found) = tsl_world::rules::string_or(&r.server.rules, tsl_world::rules::Table::Portraits, portrait_id as i16 as i32, "BaseResRefVVE", b"");
        let vve = String::from_utf8_lossy(&vve).to_ascii_lowercase();
        assert!(found && !vve.is_empty() && vve != plain, "portraits.2da row {portrait_id} has a BaseResRefVVE ({vve:?}) other than {plain:?}");
        let images = |w: &mut MemWorld<ResHost>, menu: &InGameMenu| -> Vec<String> {
            let m = w.manager;
            w.tcall(crate::gui::F_DETERMINE_NEED_TO_DRAW, m, &[]).expect("need to draw");
            menu.draw(w, 0.0).expect("draw").into_iter().filter_map(|d| match d { tsl_gui::mem::Draw::Image { name, .. } => Some(String::from_utf8_lossy(&name).to_ascii_lowercase()), _ => None }).collect()
        };
        let next = r.server.rules.rule_tables.as_ref().map(|t| t.experience[29]).expect("exptable");
        assert!(tsl_sim::levelup::grant_experience(&mut r, id, next));
        // At 60: the plain portrait on the bar and in the level up.
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Character)).expect("open");
        menu.frame(&mut w, &mut r, &player).expect("frame");
        let drawn = images(&mut w, &menu);
        assert!(drawn.contains(&plain) && !drawn.contains(&vve), "at 60 the bar shows {plain}: {drawn:?}");
        menu.act(&mut w, &mut r, &player, Act::LevelUp).expect("level up");
        let drawn = images(&mut w, &menu);
        assert!(drawn.contains(&plain) && !drawn.contains(&vve), "at 60 the level up shows {plain}: {drawn:?}");
        // At 20: the dark variant on both.
        let Some((mut w, _, _, mut menu)) = setup() else { return };
        set(&mut r, 20);
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Character)).expect("open");
        menu.frame(&mut w, &mut r, &player).expect("frame");
        let drawn = images(&mut w, &menu);
        assert!(drawn.contains(&vve) && !drawn.contains(&plain), "at 20 the bar shows {vve}: {drawn:?}");
        menu.act(&mut w, &mut r, &player, Act::LevelUp).expect("level up");
        let drawn = images(&mut w, &menu);
        assert!(drawn.contains(&vve), "at 20 the level up shows {vve}: {drawn:?}");
    }

    /// through the menu's message host: the sheet's key 0x29 puts the box 0x8fcb up with Cancel (the levels
    /// as tokens 0 and 1); Cancel levels nothing, OK runs the automatic level up ( -> ).
    #[test]
    fn the_automatic_level_up_asks_first() {
        let Some((mut w, mut r, player, mut menu)) = setup() else { return };
        let id = r.server.party.creatures[0];
        let next = r.server.rules.rule_tables.as_ref().map(|t| t.experience[29]).expect("exptable");
        assert!(tsl_sim::levelup::grant_experience(&mut r, id, next));
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Character)).expect("open");
        let _ = log(&mut menu);
        menu.input(&mut w, &mut r, &player, 0x29).expect("0x29");
        let l = log(&mut menu);
        assert!(menu.msgbox.is_some_and(|m| m.allow_cancel), "the box with Cancel: {l}");
        assert!(l.contains("auto level up box (levels 29 to "), "{l}");
        // CSWGuiMessageBox::virtual method carried out: the input class 2 (0 kept), the pointer on Cancel's middle.
        {
            use tsl_gui::world::Mem as _;
            let internal = client_internal(&mut w).unwrap();
            assert_eq!(w.r32(internal + INPUT_CLASS).unwrap(), 2);
            assert!(l.contains("message box: input class 2 (the class 0 kept to give back)"), "{l}");
            let b = menu.msgbox.unwrap();
            let (pe, ce) = (w.rext(b.panel + tsl_gui::obj::panel::EXTENT).unwrap(), w.rext(b.cancel + control::EXTENT).unwrap());
            let m = w.manager;
            assert_eq!((w.ri32(m + manager::MOUSE_X).unwrap(), w.ri32(m + manager::MOUSE_Y).unwrap()), (pe.left + ce.left + ce.width / 2, pe.top + ce.top + ce.height / 2));
            assert!(l.contains("the middle of BTN_CANCEL"), "{l}");
        }
        menu.input(&mut w, &mut r, &player, EV_ESCAPE).expect("Cancel");
        assert!(menu.msgbox.is_none());
        // virtual method carried out: the class given back, the pointer put back.
        {
            use tsl_gui::world::Mem as _;
            let internal = client_internal(&mut w).unwrap();
            assert_eq!(w.r32(internal + INPUT_CLASS).unwrap(), 0);
            let m = w.manager;
            assert_eq!(w.ri32(m + manager::STORED_X).unwrap(), -1, "the stored position used");
        }
        assert_eq!(tsl_sim::levelup::can_level_up(&r, id), Some(true), "Cancel levels nothing");
        menu.input(&mut w, &mut r, &player, 0x29).expect("0x29");
        menu.input(&mut w, &mut r, &player, EV_ACCEPT).expect("OK");
        let l = log(&mut menu);
        assert!(l.contains("character: auto level up from 29 to Some(30)"), "{l}");
        assert_eq!(tsl_sim::levelup::can_level_up(&r, id), Some(false));
    }

    /// The widget state of the check box or item with this tag on the screen up.
    fn checked(w: &mut MemWorld<ResHost>, menu: &InGameMenu, tag: &str) -> bool {
        let c = menu.controls().iter().find(|t| t.0 == tag).map(|t| t.2).unwrap_or_else(|| panic!("no {tag}"));
        w.r32(c + button::TOGGLE_FLAGS).expect("flags") & 1 != 0
    }

    const OPTIONS_INI: &str = "[Game Options]\nDifficulty Level=1\nAutoSave=1\nSubtitles=1\nEnable Tooltips=1\n[Graphics Options]\nBrightness=57\nShadows=1\nSoft Shadows=1\nGrass=1\n[Sound Options]\nMusic Volume=85\n[Other]\nKeep=me\n";

    #[test]
    fn the_difficulty_button_lights_under_the_hover() {
        let Some((mut w, mut r, player, mut menu)) = setup() else { return };
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Options)).expect("open");
        assert!(menu.click_control(&mut w, &mut r, &player, "BTN_GAMEPLAY").expect("gameplay"));
        let button = menu.controls().iter().find(|t| t.0 == "BTN_DIFFICULTY").map(|t| t.2).expect("BTN_DIFFICULTY");
        let params = text_params(Class::Button, button);
        let state = |w: &mut MemWorld<ResHost>| {
            use tsl_gui::world::Mem as _;
            let colour = [0, 4, 8].map(|i| w.rf32(params + tsl_gui::obj::text::P_COLOR + i).unwrap());
            (colour, w.r32(params + 0x38).unwrap() & 0x40)
        };
        assert!(menu.hover_control(&mut w, &mut r, &player, "BTN_DIFFICULTY").expect("hover"));
        assert_eq!(state(&mut w), (tsl_render::gui_colours::HIGHLIGHT, 0x40));
        assert!(menu.hover_control(&mut w, &mut r, &player, "CB_AUTOSAVE").expect("hover"));
        assert_eq!(state(&mut w), (tsl_render::gui_colours::NORMAL, 0));
        assert_eq!(crate::gui_options::difficulty_hover_colour(true), (tsl_render::gui_colours::HIGHLIGHT, 0x40));
        // The manager's hover from the button to no control: its event 1 runs all the same.
        let m = w.manager;
        w.w32(m + manager::HOVER, button).unwrap();
        menu.refresh_hover(&mut w, &mut r, &player).expect("hover on");
        assert_eq!(state(&mut w), (tsl_render::gui_colours::HIGHLIGHT, 0x40));
        w.w32(m + manager::HOVER, 0).unwrap();
        menu.refresh_hover(&mut w, &mut r, &player).expect("hover off");
        assert_eq!(state(&mut w), (tsl_render::gui_colours::NORMAL, 0));
    }

    /// CSWGuiInGameOptions: virtual method writes the options on 0x35 and 0x36 without closing (and not on the
    /// up and down events); virtual method clears the active control as the panel comes off, and virtual method
    /// makes BTN_LOADGAME active again at the next opening.
    #[test]
    fn the_in_game_options_write_on_left_and_right_and_lose_the_active_control() {
        let Some((mut w, mut r, player, mut menu)) = setup() else { return };
        menu.ini = None;
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Options)).expect("open");
        let panel = menu.screens[ScreenId::Options.index()].as_ref().map(|s| s.panel().panel).expect("panel");
        let load = menu.controls().iter().find(|t| t.0 == "BTN_LOADGAME").map(|t| t.2).expect("BTN_LOADGAME");
        let active = |w: &mut MemWorld<ResHost>| w.r32(panel + tsl_gui::obj::panel::ACTIVE).unwrap();
        assert_eq!(active(&mut w), load);
        let kept = |menu: &InGameMenu| menu.log.iter().filter(|l| l.starts_with("options kept for this session")).count();
        let before = kept(&menu);
        for event in [EV_UP, EV_DOWN] {
            menu.input(&mut w, &mut r, &player, event).expect("up/down");
        }
        assert_eq!(kept(&menu), before);
        for event in [0x35, 0x36] {
            menu.input(&mut w, &mut r, &player, event).expect("left/right");
        }
        assert_eq!(kept(&menu), before + 2);
        assert_eq!(menu.current, Some(ScreenId::Options));
        assert!(options_writes(0x35) && options_writes(0x36) && !options_writes(EV_LEFT) && !options_writes(0x28));
        // 0x2a: GUI sound 1, then the next member.
        w.load_gui_sounds(&[true, true]).expect("sounds");
        w.take_gui_sounds();
        menu.input(&mut w, &mut r, &player, EV_NEXT_MEMBER).expect("next member");
        assert_eq!(w.take_gui_sounds(), vec![1]);
        menu.switch(&mut w, &mut r, &player, ScreenId::Map).expect("map");
        assert_eq!(active(&mut w), 0);
        menu.switch(&mut w, &mut r, &player, ScreenId::Options).expect("options");
        assert_eq!(active(&mut w), load);
        menu.close(&mut w).expect("close");
        assert_eq!(active(&mut w), 0);
    }

    /// through the buttons' event 0: LB_DESC's one item holds the strref (SetStrRef: the
    /// params' ) and its text; the list holds it alone.
    #[test]
    fn the_in_game_options_describe_by_strref() {
        let Some((mut w, mut r, player, mut menu)) = setup() else { return };
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Options)).expect("open");
        assert!(menu.hover_control(&mut w, &mut r, &player, "BTN_SAVEGAME").expect("hover"));
        let list = menu.controls().iter().find(|t| t.0 == "LB_DESC").map(|t| t.2).expect("LB_DESC");
        let data = w.r32(list + listbox::ITEMS).unwrap();
        let item = w.r32(data).expect("the item");
        let params = item + label::TEXT + 0x18;
        assert_eq!(w.r32(params + tsl_gui::obj::text::P_STRREF).unwrap(), 0xa53d);
        assert_eq!(w.exo_get(params).unwrap(), w.host.talk(0xa53d));
        assert_eq!(w.ri32(list + listbox::ITEM_COUNT).unwrap(), 1);
        assert!(w.ri32(item + 0x10).unwrap() > 0, "as tall as its text");
    }

    /// BTN_QUIT: the options written, then the box with 0xa56c and Cancel, added at 1, 1 over the menu
    /// its callback asks for the shut down to the main menu on OK only. The box takes the keys.
    #[test]
    fn the_in_game_options_quit_asks_first() {
        let Some((mut w, mut r, player, mut menu)) = setup() else { return };
        menu.ini = None;
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Options)).expect("open");
        let kept = |menu: &InGameMenu| menu.log.iter().filter(|l| l.starts_with("options kept for this session")).count();
        let before = kept(&menu);
        assert!(menu.click_control(&mut w, &mut r, &player, "BTN_QUIT").expect("quit"));
        assert_eq!(kept(&menu), before + 1, "the options are written first");
        let b = menu.msgbox.expect("the box");
        assert!(b.allow_cancel && b.token == crate::gui_screens::QUIT_CALLBACK);
        assert_eq!(menu.panels().last(), Some(&b.panel));
        let tags: Vec<String> = menu.controls().into_iter().map(|t| t.0).collect();
        assert_eq!(tags, ["BTN_OK", "BTN_CANCEL"]);
        let text = String::from_utf8_lossy(&w.host.talk(crate::gui_screens::QUIT_TEXT)).into_owned();
        assert!(!text.is_empty() && menu.log.iter().any(|l| l == &format!("message box: {text}")), "{text}");
        assert!(menu.click_control(&mut w, &mut r, &player, "BTN_CANCEL").expect("cancel"));
        assert!(menu.msgbox.is_none() && menu.requests.is_empty());
        assert_eq!(menu.current, Some(ScreenId::Options));
        // Esc on the box is its Cancel; accept its OK.
        menu.click_control(&mut w, &mut r, &player, "BTN_QUIT").expect("quit");
        menu.input(&mut w, &mut r, &player, EV_ESCAPE).expect("esc");
        assert!(menu.msgbox.is_none() && menu.requests.is_empty() && menu.current == Some(ScreenId::Options));
        menu.click_control(&mut w, &mut r, &player, "BTN_QUIT").expect("quit");
        menu.input(&mut w, &mut r, &player, EV_ACCEPT).expect("ok");
        assert!(menu.msgbox.is_none());
        assert!(matches!(menu.requests.as_slice(), [Request::ShutDownToMainMenu]));
    }

    #[test]
    fn the_options_screens_change_the_options() {
        use crate::client_options::{ClientOptions, feedback, game};
        let Some((mut w, mut r, player, mut menu)) = setup() else { return };
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("target").join("options-tests");
        std::fs::create_dir_all(&dir).expect("dir");
        let ini = dir.join("swkotor2.ini");
        std::fs::write(&ini, OPTIONS_INI).expect("ini");
        menu.options = ClientOptions::from_ini(OPTIONS_INI);
        menu.ini = Some(ini.clone());
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Options)).expect("open");
        let click = |w: &mut MemWorld<ResHost>, r: &mut Runner, menu: &mut InGameMenu, tag: &str| assert!(menu.click_control(w, r, &player, tag).expect(tag), "{tag}");
        click(&mut w, &mut r, &mut menu, "BTN_GAMEPLAY");
        assert_eq!(menu.subs.len(), 1);
        assert!(checked(&mut w, &menu, "CB_AUTOSAVE") && !checked(&mut w, &menu, "CB_LEVELUP"));
        click(&mut w, &mut r, &mut menu, "CB_LEVELUP");
        click(&mut w, &mut r, &mut menu, "CB_AUTOSAVE");
        assert!(menu.options.game_bit(game::AUTO_LEVEL_UP) && !menu.options.game_bit(game::AUTOSAVE));
        assert!(checked(&mut w, &menu, "CB_LEVELUP") && !checked(&mut w, &menu, "CB_AUTOSAVE"));
        click(&mut w, &mut r, &mut menu, "BTN_DIFFRIGHT");
        click(&mut w, &mut r, &mut menu, "BTN_DIFFRIGHT");
        assert_eq!(menu.options.difficulty, 2);
        for _ in 0..3 {
            click(&mut w, &mut r, &mut menu, "BTN_DIFFLEFT");
        }
        assert_eq!(menu.options.difficulty, 0);
        // : the gameplay defaults (difficulty 1, bits 2 and 5).
        click(&mut w, &mut r, &mut menu, "BTN_DEFAULT");
        assert_eq!((menu.options.difficulty, menu.options.game), (1, 0x24));
        assert!(checked(&mut w, &menu, "CB_AUTOSAVE") && checked(&mut w, &menu, "CB_DISABLEMOVE") && !checked(&mut w, &menu, "CB_LEVELUP"));
        // The mouse screen over it: Reverse Mouse Buttons writes its key at once.
        click(&mut w, &mut r, &mut menu, "BTN_MOUSE");
        assert_eq!(menu.subs.len(), 2);
        click(&mut w, &mut r, &mut menu, "CB_REVBUTTONS");
        assert_eq!(menu.options.reverse_buttons, 1);
        assert!(menu.take_requests().iter().any(|q| matches!(q, Request::WriteKey { key, value, .. } if key == "Reverse Mouse Buttons" && value == "1")));
        click(&mut w, &mut r, &mut menu, "BTN_BACK");
        click(&mut w, &mut r, &mut menu, "BTN_BACK");
        assert!(menu.subs.is_empty());
        click(&mut w, &mut r, &mut menu, "BTN_FEEDBACK");
        assert!(checked(&mut w, &menu, "ITEM2") && checked(&mut w, &menu, "ITEM7") && !checked(&mut w, &menu, "ITEM0"));
        click(&mut w, &mut r, &mut menu, "ITEM2");
        click(&mut w, &mut r, &mut menu, "ITEM6");
        assert!(!menu.options.feedback_bit(feedback::SUBTITLES) && menu.options.feedback_bit(feedback::HIDE_INGAME_GUI));
        assert!(!checked(&mut w, &menu, "ITEM2") && checked(&mut w, &menu, "ITEM6"));
        // Its Default puts the bits back: subtitles on, the quick menu buttons shown.
        click(&mut w, &mut r, &mut menu, "BTN_DEFAULT");
        assert!(menu.options.feedback_bit(feedback::SUBTITLES) && !menu.options.feedback_bit(feedback::HIDE_INGAME_GUI));
        click(&mut w, &mut r, &mut menu, "BTN_BACK");
        // Autopause: the check boxes are read back when the screen closes.
        click(&mut w, &mut r, &mut menu, "BTN_AUTOPAUSE");
        assert!(!checked(&mut w, &menu, "CB_MINESIGHTED") && checked(&mut w, &menu, "CB_ENEMYSIGHTED"));
        let mine = menu.controls().iter().find(|t| t.0 == "CB_MINESIGHTED").map(|t| t.2).expect("mine");
        w.wbits(mine + button::TOGGLE_FLAGS, 1, 1).expect("flag");
        click(&mut w, &mut r, &mut menu, "BTN_BACK");
        assert!(menu.options.feedback_bit(feedback::MINE_SIGHTED) && menu.options.feedback_bit(feedback::ENEMY_SIGHTED));
        // Graphics: Shadows off turns the soft shadows off; the gamma slider is
        // Brightness and a changed value reaches the options on the next frame.
        click(&mut w, &mut r, &mut menu, "BTN_GRAPHICS");
        click(&mut w, &mut r, &mut menu, "CB_SHADOWS");
        assert_eq!((menu.options.shadows, menu.options.soft_shadows), (0, 0));
        let gamma = menu.controls().iter().find(|t| t.0 == "SLI_GAMMA").map(|t| t.2).expect("slider");
        assert_eq!(w.ri32(gamma + tsl_gui::obj::slider::CUR).expect("cur"), 57);
        w.tcall(F_SLIDER_SET_CUR, gamma, &[30]).expect("set");
        w.reset_scratch();
        menu.frame(&mut w, &mut r, &player).expect("frame");
        assert_eq!(menu.options.brightness, 30);
        click(&mut w, &mut r, &mut menu, "BTN_BACK");
        // Sound: the music slider is Music Volume, its Default 0x55.
        click(&mut w, &mut r, &mut menu, "BTN_SOUND");
        let music = menu.controls().iter().find(|t| t.0 == "SLI_MUSIC").map(|t| t.2).expect("slider");
        w.tcall(F_SLIDER_SET_CUR, music, &[10]).expect("set");
        w.reset_scratch();
        menu.frame(&mut w, &mut r, &player).expect("frame");
        assert_eq!(menu.options.music, 10);
        click(&mut w, &mut r, &mut menu, "BTN_DEFAULT");
        assert_eq!(menu.options.music, 0x55);
        click(&mut w, &mut r, &mut menu, "BTN_BACK");
        // The options screen's close writes the ini: the keys that changed, the rest as it was.
        assert_eq!(std::fs::read_to_string(&ini).expect("ini"), OPTIONS_INI);
        click(&mut w, &mut r, &mut menu, "BTN_EXIT");
        assert!(!menu.is_open());
        // WriteIniEntry writes in text mode: CR LF line ends (exo_ini.rs).
        let out = std::fs::read_to_string(&ini).expect("ini").replace("\r\n", "\n");
        let back = ClientOptions::from_ini(&out);
        assert_eq!(back, menu.options);
        assert!(out.contains("Brightness=30\n") && out.contains("Shadows=0\n") && out.contains("Soft Shadows=0\n") && out.contains("Mine Sighted=1\n"));
        assert!(out.contains("AutoSave=1\n") && out.contains("[Other]\nKeep=me\n"));
        let l = log(&mut menu);
        assert!(l.contains("options written to"), "{l}");
    }

    /// From the in-game options screen the Graphics screen has no working Resolution button (it is
    /// built with 1: shows a message box), Advanced Graphics opens over its screen and
    /// Back brings the screen under it back, the Sound screen has no Advanced button, and Gameplay's
    /// Key Mapping button opens the key mapping screen.
    #[test]
    fn the_in_game_options_reach_the_advanced_screens_and_key_mapping() {
        use crate::client_options::ClientOptions;
        let Some((mut w, mut r, player, mut menu)) = setup() else { return };
        menu.options = ClientOptions::from_ini(OPTIONS_INI);
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Options)).expect("open");
        let click = |w: &mut MemWorld<ResHost>, r: &mut Runner, menu: &mut InGameMenu, tag: &str| assert!(menu.click_control(w, r, &player, tag).expect(tag), "{tag}");
        click(&mut w, &mut r, &mut menu, "BTN_GRAPHICS");
        click(&mut w, &mut r, &mut menu, "BTN_RESOLUTION");
        assert_eq!(menu.subs.len(), 1, "the Resolution screen is the main menu's");
        assert!(log(&mut menu).contains("resolution can't change in game"));
        click(&mut w, &mut r, &mut menu, "BTN_ADVANCED");
        assert_eq!(menu.subs.len(), 2);
        click(&mut w, &mut r, &mut menu, "BTN_BACK");
        assert_eq!(menu.subs.len(), 1);
        assert!(menu.controls().iter().any(|t| t.0 == "BTN_RESOLUTION"));
        click(&mut w, &mut r, &mut menu, "BTN_BACK");
        click(&mut w, &mut r, &mut menu, "BTN_SOUND");
        // The game's Sound screen has no Advanced button.
        assert!(!menu.controls().iter().any(|t| t.0 == "BTN_ADVANCED"));
        click(&mut w, &mut r, &mut menu, "BTN_BACK");
        click(&mut w, &mut r, &mut menu, "BTN_GAMEPLAY");
        click(&mut w, &mut r, &mut menu, "BTN_KEYMAP");
        assert_eq!(menu.subs.len(), 2);
        assert!(menu.controls().iter().any(|t| t.0 == "LST_EventList"));
    }

    /// The options screen's Load Game with no saves: the save screen closes and the menu's own box says
    /// "You have no Saved Games." (0xa5fb, OK alone) over the options screen; OK takes it down.
    #[test]
    fn load_game_without_saves_closes_with_the_box_over_the_options() {
        let Some((mut w, mut r, player, mut menu)) = setup() else { return };
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("target").join("saveload-tests").join("menu-empty");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("the empty saves folder");
        menu.saves = dir;
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Options)).expect("open");
        menu.open_saveload(&mut w, &mut r, &player, false).expect("Load Game");
        let l = log(&mut menu);
        assert!(menu.modal.is_none(), "the save screen closed: {l}");
        assert!(menu.msgbox.is_some_and(|m| !m.allow_cancel), "the box, OK alone: {l}");
        assert!(l.contains("message box: You have no Saved Games."), "{l}");
        assert_eq!(menu.current, Some(ScreenId::Options));
        let ok = menu.msgbox.unwrap().ok;
        menu.answer_message(&mut w, &mut r, &player, true).expect("OK");
        assert!(menu.msgbox.is_none() && menu.current == Some(ScreenId::Options), "{ok:#x}");
    }

    #[test]
    fn in_game_options_opens_mods_screen_and_emits_live_redeemed_toggle() {
        let Some((mut w, mut r, player, mut menu)) = setup() else { return };
        menu.options.redeemed_combat = false;
        menu.options.redeemed_pack_available = true;
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Options)).expect("open");
        assert!(menu.controls().iter().any(|t| t.0 == "BTN_MODS"), "in-game Options exposes BTN_MODS");
        assert!(menu.click_control(&mut w, &mut r, &player, "BTN_MODS").expect("mods"));
        assert_eq!(menu.subs.len(), 1);
        assert!(menu.controls().iter().any(|t| t.0 == "CB_REDEEMED"));

        // Toggle Redeemed Combat ON inside In-Game Options -> Mods.
        assert!(menu.click_control(&mut w, &mut r, &player, "CB_REDEEMED").expect("toggle on"));
        assert!(menu.options.redeemed_combat);
        let reqs = menu.take_requests();
        assert!(reqs.iter().any(|q| matches!(
            q,
            Request::WriteKey { section, key, value }
                if section == crate::client_options::MODS
                    && key == crate::client_options::MOD_REDEEMED_COMBAT_KEY
                    && value == "1"
        )));

        // Toggle Redeemed Combat OFF inside In-Game Options -> Mods.
        assert!(menu.click_control(&mut w, &mut r, &player, "CB_REDEEMED").expect("toggle off"));
        assert!(!menu.options.redeemed_combat);
        let reqs = menu.take_requests();
        assert!(reqs.iter().any(|q| matches!(
            q,
            Request::WriteKey { section, key, value }
                if section == crate::client_options::MODS
                    && key == crate::client_options::MOD_REDEEMED_COMBAT_KEY
                    && value == "0"
        )));
    }

    #[test]
    fn in_game_options_exposes_redemption_button_and_emits_open_request() {
        let Some((mut w, mut r, player, mut menu)) = setup() else { return };
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Options)).expect("open");
        assert!(
            menu.controls().iter().any(|t| t.0 == "BTN_REDEMPTION"),
            "in-game Options must expose BTN_REDEMPTION alongside BTN_MODS"
        );
        assert!(menu.controls().iter().any(|t| t.0 == "BTN_MODS"));
        assert!(menu.click_control(&mut w, &mut r, &player, "BTN_REDEMPTION").expect("redemption"));
        assert!(!menu.is_open(), "clicking Redemption closes the vanilla Options menu cleanly");
        let reqs = menu.take_requests();
        assert!(
            reqs.iter().any(|q| matches!(q, Request::OpenRedemptionMenu)),
            "clicking BTN_REDEMPTION must emit Request::OpenRedemptionMenu: {reqs:?}"
        );
    }

    #[test]
    fn in_game_options_exposes_combo_builder_button_zero_overlap_and_emits_request() {
        let Some((mut w, mut r, player, mut menu)) = setup() else { return };
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Options)).expect("open");
        let controls = menu.controls();
        let combo_ctl = controls
            .iter()
            .find(|t| t.0 == "BTN_COMBOBUILDER")
            .map(|t| t.2)
            .expect("in-game Options must expose BTN_COMBOBUILDER");
        let combo_ext = extent_of(&mut w, combo_ctl + control::EXTENT).expect("combo ext");
        assert!(combo_ext[2] >= 48 && combo_ext[3] > 0, "valid combo button size: {combo_ext:?}");
        let overlaps = |a: [i32; 4], b: [i32; 4]| {
            a[0] < b[0] + b[2] && a[0] + a[2] > b[0] && a[1] < b[1] + b[3] && a[1] + a[3] > b[1]
        };
        for tag in [
            "BTN_LOADGAME",
            "BTN_SAVEGAME",
            "BTN_GAMEPLAY",
            "BTN_FEEDBACK",
            "BTN_AUTOPAUSE",
            "BTN_GRAPHICS",
            "BTN_SOUND",
            "BTN_QUIT",
            "BTN_REDEMPTION",
            "BTN_MODS",
            "BTN_EXIT",
            "LB_DESC",
        ] {
            if let Some(&(_, _, other)) = controls.iter().find(|t| t.0 == tag) {
                let o_ext = extent_of(&mut w, other + control::EXTENT).expect("sibling ext");
                assert!(
                    !overlaps(combo_ext, o_ext),
                    "BTN_COMBOBUILDER {combo_ext:?} must not overlap {tag} {o_ext:?}"
                );
            }
        }
        assert!(menu.click_control(&mut w, &mut r, &player, "BTN_COMBOBUILDER").expect("click combos"));
        assert!(!menu.is_open(), "clicking Combos closes the vanilla Options menu cleanly");
        let reqs = menu.take_requests();
        assert!(
            reqs.iter().any(|q| matches!(q, Request::OpenComboBuilder)),
            "clicking BTN_COMBOBUILDER must emit Request::OpenComboBuilder: {reqs:?}"
        );
    }

    #[test]
    fn controller_can_complete_full_level_up_from_character_sheet() {
        assert_eq!(menu_event(KeyCode::KeyX), Some(0x29), "Xbox X (KeyX) must map to GUI event 0x29!");
        let Some(game) = tsl_render::steam_install() else { return };
        let Ok(mut w) = crate::gui::Gui::world(&game, Some("102per"), 1280, 720) else { return };
        let bic = {
            let res = tsl_render::resources::Resources::new(&game, None, "").expect("res");
            let tables = tsl_world::chargen::Tables::load(|name| res.read(name, "2da").ok().flatten()).expect("tables");
            let mut rand = tsl_world::chargen::Rand(1);
            let mut ch = tsl_world::chargen::Character::class_selection(&tables, &mut rand).remove(0);
            ch.quick(&tables);
            ch.set_name(b"Exile");
            ch.bic(&tables)
        };
        let server = tsl_sim::server::Server::new_game(&game, "102per", &bic, 0).expect("new_game");
        let defs = tsl_sim::script::definitions(&game).expect("defs");
        let mut r = tsl_sim::script::Runner::new(server, defs);
        let mut lenient = tsl_sim::script::Lenient::new(&r.scripts.defs);
        tsl_sim::load::run_load(&mut r, 0, &mut lenient);
        let player = menu_data::player_of(&mut r);
        let mut menu = InGameMenu::new(&mut w).expect("menu");

        let id = r.server.party.creatures[0];
        let lvl_before = tsl_sim::levelup::creature_level(&r, id).unwrap_or(0);
        // Grant enough XP to reach Level 4 so we exercise Skills, Feats, Powers, AND Attributes (Lv4)!
        let xp_lv4 = r.server.rules.rule_tables.as_ref().map(|t| t.experience[4]).expect("exptable");
        assert!(tsl_sim::levelup::grant_experience(&mut r, id, xp_lv4));

        menu.open(&mut w, &mut r, &player, Some(ScreenId::Character)).expect("open");
        let mut saw_abilities = false;
        let mut saw_skills = false;
        let mut saw_feats_or_powers = false;
        for target_lvl in (lvl_before + 1)..=4 {
            menu.frame(&mut w, &mut r, &player).expect("frame");
            // Press controller A (`EV_ACCEPT` = 0x27) on Character Sheet -> opens manual Level Up!
            menu.input(&mut w, &mut r, &player, EV_ACCEPT).expect("A opens level up");
            assert!(menu.levelup.is_some(), "Pressing A (0x27) on Character Sheet must open Level Up for lv {target_lvl}!");

            let mut recommended_feats = false;
            let mut recommended_powers = false;
            for _ in 0..40 {
                let Some(front) = menu.levelup.as_ref().and_then(|l| l.front()) else { break };
                match front {
                    crate::gui_chargen::Kind::SkillInfo | crate::gui_chargen::Kind::Message => {
                        menu.input(&mut w, &mut r, &player, EV_ACCEPT).expect("A dismiss popup");
                    }
                    crate::gui_chargen::Kind::LevelUpPanel => {
                        recommended_feats = false;
                        recommended_powers = false;
                        menu.input(&mut w, &mut r, &player, EV_ACCEPT).expect("A enter step / finish");
                    }
                    crate::gui_chargen::Kind::Abilities => {
                        saw_abilities = true;
                        menu.input(&mut w, &mut r, &player, EV_DOWN).expect("D-Pad down");
                        menu.input(&mut w, &mut r, &player, EV_RIGHT).expect("D-Pad right (+1 attr)");
                        menu.input(&mut w, &mut r, &player, EV_ACCEPT).expect("A accept abilities");
                    }
                    crate::gui_chargen::Kind::Skills => {
                        saw_skills = true;
                        menu.input(&mut w, &mut r, &player, EV_DOWN).expect("D-Pad down");
                        menu.input(&mut w, &mut r, &player, EV_RIGHT).expect("D-Pad right (+1 skill)");
                        menu.input(&mut w, &mut r, &player, EV_NEXT_MEMBER).expect("Y recommended skills");
                        menu.input(&mut w, &mut r, &player, EV_ACCEPT).expect("A accept skills");
                    }
                    crate::gui_chargen::Kind::Feats => {
                        saw_feats_or_powers = true;
                        if !recommended_feats {
                            recommended_feats = true;
                            menu.input(&mut w, &mut r, &player, EV_DOWN).expect("D-Pad down");
                            // Y picks recommended feats and shows a Kind::Message popup (dismissed by A next tick).
                            menu.input(&mut w, &mut r, &player, EV_NEXT_MEMBER).expect("Y recommended feats");
                        } else {
                            menu.input(&mut w, &mut r, &player, EV_ACCEPT).expect("A accept feats");
                        }
                    }
                    crate::gui_chargen::Kind::Powers => {
                        saw_feats_or_powers = true;
                        if !recommended_powers {
                            recommended_powers = true;
                            menu.input(&mut w, &mut r, &player, EV_DOWN).expect("D-Pad down");
                            // Test manual X toggle on lv 2 and Y recommended on lv 3+.
                            if target_lvl == 2 {
                                menu.input(&mut w, &mut r, &player, 0x29).expect("X pick power");
                            } else {
                                menu.input(&mut w, &mut r, &player, EV_NEXT_MEMBER).expect("Y recommended powers");
                            }
                        } else {
                            menu.input(&mut w, &mut r, &player, EV_ACCEPT).expect("A accept powers");
                        }
                    }
                    _ => {
                        menu.input(&mut w, &mut r, &player, EV_ACCEPT).expect("A");
                    }
                }
            }
            assert!(menu.levelup.is_none(), "Controller-only Level Up must complete cleanly for lv {target_lvl}!");
            let lvl_now = tsl_sim::levelup::creature_level(&r, id).unwrap_or(0);
            assert_eq!(lvl_now, target_lvl, "Controller-only Level Up must reach level {target_lvl}!");
        }
        assert!(saw_abilities, "Level 4 controller test must exercise the Attributes step!");
        assert!(saw_skills, "Controller test must exercise the Skills step!");
        assert!(saw_feats_or_powers, "Controller test must exercise Feats/Powers steps!");
    }

    #[test]
    fn controller_triggers_switch_party_member_in_menu() {
        let Some(game) = tsl_render::steam_install() else { return };
        let Ok(mut w) = crate::gui::Gui::world(&game, Some("102per"), 1280, 720) else { return };
        let bic = {
            let res = tsl_render::resources::Resources::new(&game, None, "").expect("res");
            let tables = tsl_world::chargen::Tables::load(|name| res.read(name, "2da").ok().flatten()).expect("tables");
            let mut rand = tsl_world::chargen::Rand(1);
            let mut ch = tsl_world::chargen::Character::class_selection(&tables, &mut rand).remove(0);
            ch.quick(&tables);
            ch.set_name(b"Exile");
            ch.bic(&tables)
        };
        let server = tsl_sim::server::Server::new_game(&game, "102per", &bic, 0).expect("new_game");
        let defs = tsl_sim::script::definitions(&game).expect("defs");
        let mut r = tsl_sim::script::Runner::new(server, defs);
        let mut lenient = tsl_sim::script::Lenient::new(&r.scripts.defs);
        tsl_sim::load::run_load(&mut r, 0, &mut lenient);
        let player = menu_data::player_of(&mut r);
        let mut menu = InGameMenu::new(&mut w).expect("menu");

        // Add a second party member (Atton) so RT/LT cycling has 2 members to toggle between.
        let pc = r.server.party.creatures[0];
        let pos = r
            .server
            .area
            .as_ref()
            .and_then(|a| a.get(tsl_world::ObjectId(pc)))
            .map(|t| t.object().position())
            .unwrap_or([0.0; 3]);
        if let tsl_sim::script::Answer::Push(loc) = r.engine_call(
            "Location",
            &[
                tsl_nwscript::vm::Value::Float(pos[0]),
                tsl_nwscript::vm::Value::Float(pos[1]),
                tsl_nwscript::vm::Value::Float(pos[2]),
                tsl_nwscript::vm::Value::Float(0.0),
            ],
            pc,
        ) && let tsl_sim::script::Answer::Push(created) = r.engine_call(
            "CreateObject",
            &[
                tsl_nwscript::vm::Value::Int(1),
                tsl_nwscript::vm::Value::String("p_atton".into()),
                loc[0].clone(),
                tsl_nwscript::vm::Value::Int(0),
            ],
            pc,
        ) && let [tsl_nwscript::vm::Value::Object(atton)] = created.as_slice()
        {
            r.server.party.creatures.push(*atton);
            r.server.party.client_slots.push(*atton);
        }
        let party = menu_data::party(&mut r);
        assert!(party.len() >= 2, "test requires >= 2 party members, got {}", party.len());

        // Closed menu refuses trigger switch.
        assert!(!menu.switch_member(&mut w, &mut r, &player, true).expect("closed switch"));

        // Open Character screen -> RT cycles forward, LT cycles back and wraps.
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Character)).expect("open character");
        assert_eq!(menu.member_id(&mut r), party[0]);
        assert!(menu.switch_member(&mut w, &mut r, &player, true).expect("RT next"));
        assert_eq!(menu.member_id(&mut r), party[1]);
        assert!(menu.switch_member(&mut w, &mut r, &player, false).expect("LT prev"));
        assert_eq!(menu.member_id(&mut r), party[0]);
        assert!(menu.switch_member(&mut w, &mut r, &player, false).expect("LT wrap"));
        assert_eq!(menu.member_id(&mut r), *party.last().unwrap());

        // Switch to Equipment screen and confirm RT still cycles party members.
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Equip)).expect("open equip");
        let before = menu.member_id(&mut r);
        assert!(menu.switch_member(&mut w, &mut r, &player, true).expect("RT in equip"));
        assert_ne!(menu.member_id(&mut r), before);

        // Open Save/Load modal -> RT/LT must NOT switch party behind the modal.
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Options)).expect("open options");
        menu.act(&mut w, &mut r, &player, Act::SaveLoad(false)).expect("open load modal");
        assert!(!menu.switch_member(&mut w, &mut r, &player, true).expect("blocked by modal"));
    }

    /// Verifies the Factions Flag tab on the vanilla pause menu top bar:
    /// - `BTN_FAC` & `LBLH_FAC` exist between shifted `BTN_MAP` and stationary `BTN_OPT` with zero overlap,
    /// - `LBL_SECTITLE` does not overlap shifted `BTN_EQU`,
    /// - Mouse click on `BTN_FAC` opens `ScreenId::Factions` and activates `LBLH_FAC`,
    /// - Gamepad `RB` (`EV_NEXT_MENU`) and `LB` (`EV_PREV_MENU`) cycle `Map <-> Factions <-> Options`,
    /// - All 12 factions populate from `tsl_sim::faction_bridge`, G0-T0 stays locked until recruited,
    ///   and overlay draws emit the flag emblem and visual standing meter.
    #[test]
    fn factions_flag_tab_mouse_and_gamepad_navigation_work_live() {
        use tsl_sim::faction_bridge::{self, FactionId};
        let Some(game) = tsl_render::steam_install() else { return };
        let Ok(mut w) = crate::gui::Gui::world(&game, Some("102per"), 1280, 720) else { return };
        let bic = {
            let res = tsl_render::resources::Resources::new(&game, None, "").expect("res");
            let tables = tsl_world::chargen::Tables::load(|name| res.read(name, "2da").ok().flatten()).expect("tables");
            let mut rand = tsl_world::chargen::Rand(1);
            let mut ch = tsl_world::chargen::Character::class_selection(&tables, &mut rand).remove(0);
            ch.quick(&tables);
            ch.set_name(b"Exile");
            ch.bic(&tables)
        };
        let server = tsl_sim::server::Server::new_game(&game, "102per", &bic, 0).expect("new_game");
        let defs = tsl_sim::script::definitions(&game).expect("defs");
        let mut r = tsl_sim::script::Runner::new(server, defs);
        let mut lenient = tsl_sim::script::Lenient::new(&r.scripts.defs);
        tsl_sim::load::run_load(&mut r, 0, &mut lenient);

        // Seed realistic Telos & midgame standings while leaving G0-T0 unrecruited first.
        faction_bridge::ensure_globals(&mut r);
        faction_bridge::write_raw_u8(&mut r, faction_bridge::GLOBAL_REP_UNLOCKED, 1);
        faction_bridge::set_rep(&mut r, FactionId::Tsf, 34);
        faction_bridge::set_rep(&mut r, FactionId::Ithorians, 55);
        faction_bridge::set_rep(&mut r, FactionId::Czerka, -30);
        faction_bridge::set_rep(&mut r, FactionId::GotoShadowNetwork, 40);

        let player = menu_data::player_of(&mut r);
        let mut menu = InGameMenu::new(&mut w).expect("menu");

        // 1. Verify top bar geometry: LBL_SECTITLE < BTN_EQU < ... < BTN_MAP < BTN_FAC < BTN_OPT.
        let ext = |w: &mut MemWorld<ResHost>, tag: &str| {
            let c = menu.top.get(tag).unwrap_or_else(|| panic!("missing {tag}"));
            extent_of(w, c + control::EXTENT).expect(tag)
        };
        let sec = ext(&mut w, "LBL_SECTITLE");
        let equ = ext(&mut w, "BTN_EQU");
        let map = ext(&mut w, "BTN_MAP");
        let fac = ext(&mut w, tsl_render::gui_factions::TAG_BTN_FACTIONS);
        let opt = ext(&mut w, "BTN_OPT");
        assert!(sec[0] + sec[2] < equ[0], "LBL_SECTITLE must not overlap shifted BTN_EQU");
        assert!(map[0] + map[2] < fac[0], "shifted BTN_MAP must sit left of BTN_FAC");
        assert!(fac[0] + fac[2] < opt[0], "BTN_FAC must sit left of BTN_OPT");
        // Verify BTN_FAC cleared BTN_MAP's inherited tooltip strref/key and advertises "Factions".
        let btn_fac = menu.top.get(tsl_render::gui_factions::TAG_BTN_FACTIONS).expect("BTN_FAC");
        assert_eq!(w.r32(btn_fac + control::TOOLTIP_STRREF).unwrap(), 0, "must clear inherited Map tooltip strref");
        assert_eq!(w.r32(btn_fac + control::TOOLTIP_KEY).unwrap(), 0, "must clear inherited Map hotkey");
        assert_eq!(
            tsl_gui::world::World::exo_get(&mut w, btn_fac + control::TOOLTIP_TEXT).unwrap(),
            b"Factions"
        );

        // 2. Open Map -> Gamepad RB (EV_NEXT_MENU) -> Factions -> RB -> Options -> LB -> Factions -> LB -> Map.
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Map)).expect("open map");
        menu.input(&mut w, &mut r, &player, EV_NEXT_MENU).expect("RB -> Factions");
        assert_eq!(menu.current, Some(ScreenId::Factions));
        let active = w.r32(menu.top.panel + tsl_gui::obj::panel::ACTIVE).unwrap();
        assert_eq!(menu.top.tag(active), Some(tsl_render::gui_factions::TAG_LBLH_FACTIONS));

        menu.input(&mut w, &mut r, &player, EV_NEXT_MENU).expect("RB -> Options");
        assert_eq!(menu.current, Some(ScreenId::Options));
        menu.input(&mut w, &mut r, &player, EV_PREV_MENU).expect("LB -> Factions");
        assert_eq!(menu.current, Some(ScreenId::Factions));
        menu.input(&mut w, &mut r, &player, EV_PREV_MENU).expect("LB -> Map");
        assert_eq!(menu.current, Some(ScreenId::Map));

        // 3. Mouse click directly on BTN_FAC opens Factions cleanly.
        assert_eq!(
            press(&mut w, &mut r, &player, &mut menu, tsl_render::gui_factions::TAG_BTN_FACTIONS).as_deref(),
            Some(tsl_render::gui_factions::TAG_BTN_FACTIONS)
        );
        assert_eq!(menu.current, Some(ScreenId::Factions));
        let drawn_texts = texts(&mut w, &menu);
        assert!(drawn_texts.iter().any(|s| s == "FACTIONS"), "{drawn_texts:?}");
        assert!(drawn_texts.iter().any(|s| s.contains("TSF") && s.contains("+34")), "{drawn_texts:?}");
        assert!(drawn_texts.iter().any(|s| s.contains("ITHORIANS") && s.contains("+55")), "{drawn_texts:?}");
        assert!(drawn_texts.iter().any(|s| s.contains("CZERKA") && s.contains("-30")), "{drawn_texts:?}");

        // Filter to Galaxy theater so row 12 (G0-T0 Network) is directly visible in the list viewport:
        // must remain strictly [LOCKED] until recruited, then unlock to +40 [Ascendant] once recruited!
        assert!(menu.click_control(&mut w, &mut r, &player, "BTN_FILTER_PRIORITY").expect("galaxy filter"));
        let gal_locked = texts(&mut w, &menu);
        assert!(
            gal_locked.iter().any(|s| s.contains("G0-T0 NETWORK") && s.contains("[LOCKED]")),
            "{gal_locked:?}"
        );
        faction_bridge::write_raw_u8(&mut r, faction_bridge::GLOBAL_GOTO_UNLOCKED, 1);
        assert!(menu.click_control(&mut w, &mut r, &player, "BTN_FILTER_PRIORITY").expect("refresh galaxy"));
        let gal_unlocked = texts(&mut w, &menu);
        assert!(
            gal_unlocked.iter().any(|s| s.contains("G0-T0 NETWORK") && s.contains("+40") && s.contains("Ascendant")),
            "{gal_unlocked:?}"
        );
        assert!(menu.click_control(&mut w, &mut r, &player, "BTN_SWAPTEXT").expect("all filter"));

        // 4. Gamepad D-Pad Down + Left/Right filter + X Galaxy Overview all work cleanly.
        menu.input(&mut w, &mut r, &player, EV_DOWN).expect("down");
        menu.input(&mut w, &mut r, &player, 0x29).expect("X galaxy overview");
        let ov_texts = texts(&mut w, &menu);
        assert!(ov_texts.iter().any(|s| s.contains("GALACTIC ALLIANCE")), "{ov_texts:?}");
        let overlay = menu.overlay_draws(&mut w);
        assert!(
            overlay.iter().any(|d| matches!(d, tsl_gui::mem::Draw::Image { name, .. } if name == b"pr_rep_flag_pos" || name == b"pr_rep_flag_neg")),
            "Factions screen overlay must draw the flag emblem"
        );
        assert_eq!(ScreenId::named("factions"), Some(ScreenId::Factions));
    }
}
