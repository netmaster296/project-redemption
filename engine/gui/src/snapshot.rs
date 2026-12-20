//! What a built panel or control holds, field by field at each field's real width: what the
//! construction checks compare (the game's object against Rust's, or against the snapshot
//! taken when the game built it). Pointers to the renderer's objects count only as present or
//! not; pointers between GUI objects as the ID or offset they lead to.

use std::fmt;

use crate::funcs::{controls, draw, panel as panel_fns};
use crate::obj::{border, button, control, editbox, edit_text, image, label, listbox, navigable, panel, progress, scrollbar, slider, text};
use crate::world::{Mem, Res, World};

/// The framework classes a control can be (screens subclass them; a subclass is taken as the
/// class its Load slot belongs to).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Class {
    Control,
    Navigable,
    Label,
    LabelHilight,
    Button,
    Toggle,
    Slider,
    Progress,
    ScrollBar,
    ListBox,
    Editbox,
}

impl Class {
    /// The class by dispatch table, or failing that by the Load slot, or by the
    /// SetExtent slot (+4).
    pub fn of(w: &mut dyn World, at: u32) -> Res<Class> {
        let vtable = w.r32(at)?;
        let by_vtable = match vtable {
            controls::CONTROL_VTABLE => Some(Class::Control),
            controls::NAVIGABLE_VTABLE => Some(Class::Navigable),
            controls::LABEL_VTABLE => Some(Class::Label),
            controls::LABEL_HILIGHT_VTABLE => Some(Class::LabelHilight),
            controls::BUTTON_VTABLE => Some(Class::Button),
            controls::TOGGLE_VTABLE => Some(Class::Toggle),
            controls::SLIDER_VTABLE => Some(Class::Slider),
            controls::PROGRESS_VTABLE => Some(Class::Progress),
            controls::SCROLLBAR_VTABLE => Some(Class::ScrollBar),
            controls::LISTBOX_VTABLE => Some(Class::ListBox),
            controls::EDITBOX_VTABLE => Some(Class::Editbox),
            _ => None,
        };
        if let Some(c) = by_vtable {
            return Ok(c);
        }
        let load = w.r32(vtable + 0x48)?;
        Ok(match load {
            0x0041_98d0 => Class::Label,
            0x0041_9d30 => Class::LabelHilight,
            0x0041_9f80 => Class::Button,
            0x0041_a7a0 => Class::Toggle,
            0x0041_b030 => Class::Slider,
            0x0041_bb70 => Class::Progress,
            0x0041_c870 => Class::ScrollBar,
            0x0041_ffd0 => Class::ListBox,
            0x0042_11c0 => Class::Editbox,
            0x0041_88e0 => Class::Navigable,
            _ => Class::Control,
        })
    }

    /// The class for a .gui CONTROLTYPE (LoadProtoItem's, and the self-test's rebuilds).
    pub fn of_control_type(kind: u32) -> Option<Class> {
        Some(match kind {
            4 => Class::Label,
            5 => Class::LabelHilight,
            6 => Class::Button,
            7 => Class::Toggle,
            8 => Class::Slider,
            9 => Class::ScrollBar,
            10 => Class::Progress,
            11 => Class::ListBox,
            _ => return None,
        })
    }

    pub fn size(self) -> u32 {
        match self {
            Class::Control => control::SIZE,
            Class::Navigable => navigable::SIZE,
            Class::Label => label::SIZE,
            Class::LabelHilight => label::HILIGHT_SIZE,
            Class::Button => button::SIZE,
            Class::Toggle => button::TOGGLE_SIZE,
            Class::Slider => slider::SIZE,
            Class::Progress => progress::SIZE,
            Class::ScrollBar => scrollbar::SIZE,
            Class::ListBox => listbox::SIZE,
            Class::Editbox => editbox::SIZE,
        }
    }

    /// The game's constructor (LabelHilight's is inlined in LoadProtoItem: 0).
    pub fn ctor(self) -> u32 {
        match self {
            Class::Control => controls::F_CONTROL_CTOR,
            Class::Navigable => controls::F_NAVIGABLE_CTOR,
            Class::Label => controls::F_LABEL_CTOR,
            Class::LabelHilight => 0,
            Class::Button => controls::F_BUTTON_CTOR,
            Class::Toggle => controls::F_TOGGLE_CTOR,
            Class::Slider => controls::F_SLIDER_CTOR,
            Class::Progress => 0x0041_b7f0,
            Class::ScrollBar => controls::F_SCROLLBAR_CTOR,
            Class::ListBox => 0x0041_ce90,
            Class::Editbox => 0x0042_0fa0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    U8(u8),
    U16(u16),
    U32(u32),
    Bytes(Vec<u8>),
    Present(bool),
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Value::U8(v) => write!(f, "{v:#04x}"),
            Value::U16(v) => write!(f, "{v:#06x}"),
            Value::U32(v) => write!(f, "{v:#010x} ({})", *v as i32),
            Value::Bytes(b) => write!(f, "{:?}", String::from_utf8_lossy(b)),
            Value::Present(p) => f.write_str(if *p { "present" } else { "null" }),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub path: String,
    pub value: Value,
}

/// Fields read off one object.
pub struct Dump<'w> {
    w: &'w mut dyn World,
    pub fields: Vec<Field>,
}

impl<'w> Dump<'w> {
    pub fn new(w: &'w mut dyn World) -> Dump<'w> {
        Dump { w, fields: Vec::new() }
    }

    fn put(&mut self, path: String, value: Value) {
        self.fields.push(Field { path, value });
    }

    fn u8(&mut self, path: &str, name: &str, at: u32) -> Res<()> {
        let v = self.w.r8(at)?;
        self.put(format!("{path}.{name}"), Value::U8(v));
        Ok(())
    }

    fn u16(&mut self, path: &str, name: &str, at: u32) -> Res<()> {
        let v = self.w.r16(at)?;
        self.put(format!("{path}.{name}"), Value::U16(v));
        Ok(())
    }

    fn u32(&mut self, path: &str, name: &str, at: u32) -> Res<()> {
        let v = self.w.r32(at)?;
        self.put(format!("{path}.{name}"), Value::U32(v));
        Ok(())
    }

    fn masked(&mut self, path: &str, name: &str, at: u32, mask: u32) -> Res<()> {
        let v = self.w.r32(at)? & mask;
        self.put(format!("{path}.{name}"), Value::U32(v));
        Ok(())
    }

    fn words(&mut self, path: &str, name: &str, at: u32, n: u32) -> Res<()> {
        for i in 0..n {
            self.u32(path, &format!("{name}[{i}]"), at + 4 * i)?;
        }
        Ok(())
    }

    fn present(&mut self, path: &str, name: &str, at: u32) -> Res<()> {
        let v = self.w.r32(at)?;
        self.put(format!("{path}.{name}"), Value::Present(v != 0));
        Ok(())
    }

    fn bytes(&mut self, path: &str, name: &str, at: u32, n: usize) -> Res<()> {
        let mut b = vec![0u8; n];
        self.w.read(at, &mut b)?;
        self.put(format!("{path}.{name}"), Value::Bytes(b));
        Ok(())
    }

    fn c_text(&mut self, path: &str, name: &str, at: u32, max: u32) -> Res<()> {
        let mut out = Vec::new();
        for i in 0..max {
            let b = self.w.r8(at + i)?;
            if b == 0 {
                break;
            }
            out.push(b);
        }
        self.put(format!("{path}.{name}"), Value::Bytes(out));
        Ok(())
    }

    fn string(&mut self, path: &str, name: &str, at: u32) -> Res<()> {
        let t = self.w.exo_get(at)?;
        self.put(format!("{path}.{name}"), Value::Bytes(t));
        Ok(())
    }

    /// A pointer to another object of the same structure: whether it points back at `this`.
    fn is_self(&mut self, path: &str, name: &str, at: u32, this: u32) -> Res<()> {
        let v = self.w.r32(at)?;
        let what = if v == this { 1 } else if v == 0 { 0 } else { 2 };
        self.put(format!("{path}.{name}"), Value::U32(what));
        Ok(())
    }

    /// A pointer to a control: its ID (-2 for null).
    fn control_id(&mut self, path: &str, name: &str, at: u32) -> Res<()> {
        let v = self.w.r32(at)?;
        // A link the load left as the .gui's -1 (a control never added to a panel) is an id too.
        let id = if v == 0 { u32::MAX - 1 } else if v < 0x10000 || v == u32::MAX { v } else { self.w.r32(v + control::ID)? };
        self.put(format!("{path}.{name}"), Value::U32(id));
        Ok(())
    }

    pub fn border(&mut self, path: &str, at: u32) -> Res<()> {
        self.words(path, "extent", at + 4, 4)?;
        self.u32(path, "dimension", at + border::DIMENSION)?;
        self.u32(path, "inner_offset", at + border::INNER_OFFSET)?;
        self.u32(path, "inner_offset_y", at + border::INNER_OFFSET_Y)?;
        self.u32(path, "fill_angle", at + border::FILL_ANGLE)?;
        self.u32(path, "alpha", at + border::ALPHA)?;
        self.words(path, "color", at + border::COLOR, 3)?;
        self.masked(path, "flags", at + border::FLAGS, 0x1f)?;
        self.bytes(path, "corner", at + border::CORNER, 16)?;
        self.bytes(path, "edge", at + border::EDGE, 16)?;
        self.bytes(path, "fill", at + border::FILL, 16)?;
        self.is_self(path, "owner", at + border::OWNER, at)?;
        self.present(path, "corner_image", at + border::CORNER_IMAGE)?;
        self.present(path, "edge_image", at + border::EDGE_IMAGE)?;
        self.present(path, "fill_image", at + border::FILL_IMAGE)?;
        Ok(())
    }

    pub fn image(&mut self, path: &str, at: u32) -> Res<()> {
        self.words(path, "extent", at + 4, 4)?;
        let has = self.w.r32(at + image::GUI_IMAGE)? != 0;
        if has {
            self.words(path, "draw_extent", at + image::DRAW_EXTENT, 4)?;
        }
        self.present(path, "gui_image", at + image::GUI_IMAGE)?;
        self.bytes(path, "image", at + image::RESREF, 16)?;
        self.u32(path, "angle", at + image::ANGLE)?;
        self.u32(path, "alpha", at + image::ALPHA)?;
        self.words(path, "color", at + image::COLOR, 3)?;
        self.masked(path, "flags", at + image::FLAGS, 0xfff)?;
        self.is_self(path, "owner", at + image::OWNER, at)?;
        Ok(())
    }

    pub fn text(&mut self, path: &str, at: u32) -> Res<()> {
        self.words(path, "extent", at + 4, 4)?;
        self.present(path, "gui_string", at + text::GUI_STRING)?;
        self.string(path, "text", at + text::TEXT)?;
        self.u32(path, "strref", at + text::STRREF)?;
        self.bytes(path, "font", at + text::FONT, 16)?;
        self.words(path, "color", at + text::COLOR, 3)?;
        self.u32(path, "alpha", at + text::ALPHA)?;
        self.words(path, "default_color", at + text::DEFAULT_COLOR, 3)?;
        self.masked(path, "flags", at + text::FLAGS, 0x7f)?;
        self.c_text(path, "base_font", at + text::BASE_FONT, 20)?;
        self.is_self(path, "owner", at + text::OWNER, at)?;
        self.u32(path, "max_length", at + text::MAX_LENGTH)?;
        Ok(())
    }

    fn control_part(&mut self, path: &str, at: u32) -> Res<()> {
        self.words(path, "extent", at + 4, 4)?;
        self.control_id(path, "parent_control", at + control::PARENT_CONTROL)?;
        self.u32(path, "children", at + control::CHILDREN + 4)?;
        self.u32(path, "tooltip_strref", at + control::TOOLTIP_STRREF)?;
        self.string(path, "tooltip", at + control::TOOLTIP_TEXT)?;
        self.u32(path, "tooltip_key", at + control::TOOLTIP_KEY)?;
        self.present(path, "parent", at + control::PARENT)?;
        self.u32(path, "events", at + control::EVENTS + 4)?;
        self.u32(path, "flags", at + control::FLAGS)?;
        self.u32(path, "id", at + control::ID)?;
        self.u8(path, "click_sound", at + control::CLICK_SOUND)?;
        self.u8(path, "hover_sound", at + control::HOVER_SOUND)?;
        self.u32(path, "custom", at + control::CUSTOM)?;
        Ok(())
    }

    fn navigable_part(&mut self, path: &str, at: u32) -> Res<()> {
        self.control_part(path, at)?;
        for (name, off) in [("up", navigable::UP), ("left", navigable::LEFT), ("down", navigable::DOWN), ("right", navigable::RIGHT)] {
            self.control_id(path, name, at + off)?;
        }
        Ok(())
    }

    /// A control of `class` at `at`, with its parts.
    pub fn control(&mut self, path: &str, at: u32, class: Class) -> Res<()> {
        match class {
            Class::Control => self.control_part(path, at)?,
            Class::Navigable => self.navigable_part(path, at)?,
            Class::Label | Class::LabelHilight => {
                self.control_part(path, at)?;
                self.border(&format!("{path}.border"), at + label::BORDER)?;
                self.text(&format!("{path}.text"), at + label::TEXT)?;
                if class == Class::LabelHilight {
                    self.border(&format!("{path}.hilight"), at + label::HILIGHT)?;
                }
            }
            Class::Button | Class::Toggle => {
                self.navigable_part(path, at)?;
                self.border(&format!("{path}.border"), at + button::BORDER)?;
                self.border(&format!("{path}.hilight"), at + button::HILIGHT)?;
                self.text(&format!("{path}.text"), at + button::TEXT)?;
                if class == Class::Toggle {
                    self.u32(path, "toggle_event", at + button::TOGGLE_EVENT)?;
                    self.masked(path, "toggle_flags", at + button::TOGGLE_FLAGS, 1)?;
                    self.border(&format!("{path}.selected"), at + button::SELECTED)?;
                    self.border(&format!("{path}.hilight_selected"), at + button::HILIGHT_SELECTED)?;
                }
            }
            Class::Slider => {
                self.navigable_part(path, at)?;
                self.u32(path, "max", at + slider::MAX)?;
                self.u32(path, "cur", at + slider::CUR)?;
                self.u8(path, "sound", at + slider::SOUND)?;
                self.border(&format!("{path}.border"), at + slider::BORDER)?;
                self.border(&format!("{path}.hilight"), at + slider::HILIGHT)?;
                self.image(&format!("{path}.thumb"), at + slider::THUMB)?;
            }
            Class::Progress => {
                self.control_part(path, at)?;
                self.u32(path, "max", at + progress::MAX)?;
                self.u32(path, "cur", at + progress::CUR)?;
                self.masked(path, "from_left", at + progress::FLAGS, 1)?;
                self.border(&format!("{path}.border"), at + progress::BORDER)?;
                self.border(&format!("{path}.progress"), at + progress::PROGRESS)?;
            }
            Class::ScrollBar => {
                self.control_part(path, at)?;
                self.u32(path, "max", at + scrollbar::MAX)?;
                self.u32(path, "cur", at + scrollbar::CUR)?;
                self.u32(path, "visible", at + scrollbar::VISIBLE)?;
                self.masked(path, "bar_flags", at + scrollbar::FLAGS, 3)?;
                self.border(&format!("{path}.border"), at + scrollbar::BORDER)?;
                self.image(&format!("{path}.thumb"), at + scrollbar::THUMB)?;
                self.image(&format!("{path}.dir"), at + scrollbar::DIR)?;
            }
            Class::ListBox => {
                self.navigable_part(path, at)?;
                self.u32(path, "pressed", at + listbox::PRESSED)?;
                self.u32(path, "repeat_event", at + listbox::REPEAT_EVENT)?;
                self.u32(path, "drag_value", at + listbox::DRAG_VALUE)?;
                self.border(&format!("{path}.border"), at + listbox::BORDER)?;
                self.control(&format!("{path}.scrollbar"), at + listbox::SCROLLBAR, Class::ScrollBar)?;
                self.words(path, "inner", at + listbox::INNER, 4)?;
                self.u32(path, "items", at + listbox::ITEM_COUNT)?;
                self.u32(path, "item_extents", at + listbox::ITEM_EXTENTS + 4)?;
                self.u32(path, "item_height", at + listbox::ITEM_HEIGHT)?;
                self.u32(path, "lines", at + listbox::LINES)?;
                self.u32(path, "list_flags", at + listbox::FLAGS)?;
                self.u8(path, "padding", at + listbox::PADDING)?;
                self.u8(path, "sound", at + listbox::SOUND)?;
                self.u16(path, "line", at + listbox::LINE)?;
                self.u16(path, "visible", at + listbox::VISIBLE)?;
                self.u16(path, "selected", at + listbox::SELECTED)?;
                self.u16(path, "top", at + listbox::TOP)?;
                self.u16(path, "bottom", at + listbox::BOTTOM)?;
                self.words(path, "color", at + listbox::COLOR, 3)?;
                self.present(path, "tooltip_item", at + listbox::TOOLTIP_ITEM)?;
                let proto = self.w.r32(at + listbox::PROTO)?;
                self.put(format!("{path}.proto"), Value::Present(proto != 0));
                if proto != 0 {
                    let class = Class::of(self.w, proto)?;
                    self.put(format!("{path}.proto.class"), Value::U32(class as u32));
                    self.control(&format!("{path}.proto"), proto, class)?;
                }
            }
            Class::Editbox => {
                self.navigable_part(path, at)?;
                self.border(&format!("{path}.border"), at + editbox::BORDER)?;
                let t = at + editbox::TEXT;
                self.text(&format!("{path}.text"), t)?;
                self.u16(&format!("{path}.text"), "max_chars", t + edit_text::MAX_CHARS)?;
                self.masked(&format!("{path}.text"), "cursor", t + edit_text::FLAGS, 1)?;
                self.string(&format!("{path}.text"), "value", t + edit_text::VALUE)?;
            }
        }
        Ok(())
    }

    /// A panel (its own fields, and its background border).
    pub fn panel(&mut self, path: &str, at: u32) -> Res<()> {
        self.words(path, "extent", at + 4, 4)?;
        self.u32(path, "fonts", at + panel::FONTS)?;
        self.present(path, "manager", at + panel::MANAGER)?;
        self.control_id(path, "active", at + panel::ACTIVE)?;
        self.u32(path, "controls", at + panel::CONTROL_COUNT)?;
        self.present(path, "gff", at + panel::GFF)?;
        self.u32(path, "flags", at + panel::FLAGS)?;
        self.u8(path, "suffix", at + panel::SUFFIX)?;
        self.u32(path, "alpha", at + panel::ALPHA)?;
        self.words(path, "color", at + panel::COLOR, 3)?;
        self.u8(path, "sound", at + panel::SOUND)?;
        let b = self.w.r32(at + panel::BORDER)?;
        self.put(format!("{path}.background"), Value::Present(b != 0));
        if b != 0 {
            self.border(&format!("{path}.background"), b)?;
        }
        Ok(())
    }
}

/// The differences between two dumps (by path; missing fields count).
pub fn differences(game: &[Field], rust: &[Field]) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let n = game.len().max(rust.len());
    for i in 0..n {
        match (game.get(i), rust.get(i)) {
            (Some(g), Some(r)) if g.path == r.path => {
                if g.value != r.value {
                    out.push((g.path.clone(), g.value.to_string(), r.value.to_string()));
                }
            }
            (Some(g), Some(r)) => out.push((format!("{} / {}", g.path, r.path), "shape".into(), "shape".into())),
            (Some(g), None) => out.push((g.path.clone(), g.value.to_string(), "missing".into())),
            (None, Some(r)) => out.push((r.path.clone(), "missing".into(), r.value.to_string())),
            (None, None) => {}
        }
    }
    out
}

/// Kept for the map: the functions a rebuild calls.
pub const REBUILD: [u32; 3] = [panel_fns::CRESGFF_CTOR, panel_fns::F_LOAD_TAGGED, draw::F_BORDER_INNER];
