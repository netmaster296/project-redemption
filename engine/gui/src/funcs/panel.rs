//! CSWGuiPanel: construction from a .gui file (StartLoadFromLayout, the controls by tag with
//! their scaling and widescreen anchoring, StopLoadFromLayout), its layout, and what happens
//! when it's added to or removed from the manager.

use crate::addr;
use crate::fpu::ftol;
use crate::obj::{border, control, label, manager, panel};
use crate::rect::Extent;
use crate::world::{FLOAT, Mem, Res, World};

use super::a;
use super::controls::F_BORDER_CTOR;
use super::core::{F_EXTENT_LOAD, F_NAV_GET};
use super::draw::F_BORDER_SET_FILL;

pub const PANEL_VTABLE: u32 = 0x0098_739c;

/// The GUI's size from the manager (CClientExoApp::GetSWGuiManager), if there is one.
pub fn gui_size(w: &mut dyn World) -> Res<Option<(i16, i16)>> {
    let app = addr::client_app(w)?;
    if app == 0 {
        return Ok(None);
    }
    let internal = w.r32(app + 4)?;
    let m = w.r32(internal + 0x274)?;
    if m == 0 {
        return Ok(None);
    }
    Ok(Some((w.ri16(m + manager::WIDTH)?, w.ri16(m + manager::HEIGHT)?)))
}

/// The design size (800x600, as stored).
fn design(w: &mut dyn World) -> Res<(u32, u32)> {
    Ok((w.r32(addr::DESIGN_WIDTH)?, w.r32(addr::DESIGN_HEIGHT)?))
}

/// The scale from the 800x600 layouts to the GUI (or, without a manager, the window): `fild`
/// the size, `fild qword` the design size, `fdivp`, rounded to f32.
pub fn scale(size: i32, design: u32) -> f32 {
    (size as f64 / design as f64) as f32
}

/// `fild v; fmul scale; ftol`.
pub fn scaled(v: i32, s: f32) -> i32 {
    ftol(v as f64 * s as f64)
}

/// CSWGuiPanel::CSWGuiPanel: a background border, visible, alpha 1, sound
/// 0xff.
pub fn panel_ctor(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    w.w32(this, super::controls::OBJECT_VTABLE)?;
    w.write(this + 4, &[0u8; 16])?;
    w.w32(this, PANEL_VTABLE)?;
    w.write(this + panel::CONTROLS, &[0u8; 12])?;
    w.write(this + panel::COLOR, &[0u8; 12])?;
    let at = w.ccall(addr::OPERATOR_NEW, &[border::SIZE])?;
    let b = if at == 0 { 0 } else { w.tcall(F_BORDER_CTOR, at, &[])? };
    w.w32(this + panel::BORDER, b)?;
    let f = this + panel::FLAGS;
    w.wbits(f, panel::LAYOUT_OPEN, 0)?;
    w.w32(this + panel::ACTIVE, 0)?;
    w.w32(this + panel::MANAGER, a(args, 0))?;
    w.w32(this + panel::GFF, 0)?;
    w.wbits(f, panel::VISIBLE, panel::VISIBLE)?;
    w.wbits(f, panel::DRAWN, panel::DRAWN)?;
    w.wbits(f, panel::CENTER_X | panel::CENTER_Y, 0)?;
    w.wbits(f, 0x300, 0)?;
    w.wbits(f, panel::PINNED, 0)?;
    w.wf32(this + panel::ALPHA, 1.0)?;
    w.w8(this + panel::SUFFIX, 0)?;
    w.wbits(f, panel::SCALED, panel::SCALED)?;
    w.w8(this + panel::SOUND, 0xff)?;
    w.w32(this + panel::FONTS, 1)?;
    Ok(this)
}

/// AurGUIStartLayer, (AurGUIOpenViewport: left, top, width, height, Vector
/// *colour, 0, alpha; 0 when nothing of it shows), AurGUICloseViewport, AurGUIStopLayer.
pub const AUR_START_LAYER: u32 = 0x0047_92c0;
pub const AUR_OPEN_VIEWPORT: u32 = 0x0047_9460;
pub const AUR_CLOSE_VIEWPORT: u32 = 0x0047_99c0;
pub const AUR_STOP_LAYER: u32 = 0x0047_93f0;

/// CSWGuiPanel::Draw: a panel DetermineNeedToDraw marked, on screen and
/// inside the GUI, in a layer and a viewport of its own extent (shifted by the panel offset
/// in its colour and alpha): its background border, then every visible control in ID order.
pub fn panel_draw(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let e = w.rext(this + panel::EXTENT)?;
    if (w.r32(this + panel::FLAGS)? >> 6) & 1 == 0 || e.height <= 0 || e.width <= 0 {
        return Ok(0);
    }
    let m = w.r32(this + panel::MANAGER)?;
    let mw = i32::from(w.ri16(m + manager::WIDTH)?);
    let mh = i32::from(w.ri16(m + manager::HEIGHT)?);
    // Only cull if completely outside the screen bounds; partially overlapping modals still render.
    if e.left.saturating_add(e.width) <= 0 || e.top.saturating_add(e.height) <= 0 || e.left >= mw || e.top >= mh {
        return Ok(0);
    }
    let count = w.ri32(this + panel::CONTROL_COUNT)?;
    let at = w.scratch(16)?;
    w.wext(at, e)?;
    w.tcall(super::core::F_PANEL_OFFSET_EXTENT, this, &[at])?;
    w.ccall(AUR_START_LAYER, &[])?;
    let v = w.rext(at)?;
    let alpha = w.r32(this + panel::ALPHA)?;
    let shown = w.ccall(AUR_OPEN_VIEWPORT, &[v.left as u32, v.top as u32, v.width as u32, v.height as u32, this + panel::COLOR, 0, alpha])?;
    if shown != 0 {
        let b = w.r32(this + panel::BORDER)?;
        w.vcall(b, 0x0c, &[a(args, 0)])?;
        for i in 0..count {
            let c = w.elem(this + panel::CONTROLS, i)?;
            if c != 0 && (w.r32(c + control::FLAGS)? >> 1) & 1 != 0 {
                let c = w.elem(this + panel::CONTROLS, i)?;
                w.vcall(c, 0x38, &[a(args, 0)])?;
            }
        }
        w.ccall(AUR_CLOSE_VIEWPORT, &[])?;
    }
    w.ccall(AUR_STOP_LAYER, &[])?;
    Ok(0)
}

/// CSWGuiPanel::SetExtent: the background border gets (0, 0, width, height).
pub fn panel_set_extent(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let e = w.rext(a(args, 0))?;
    w.wext(this + 4, e)?;
    background(w, this, Extent::new(0, 0, e.width, e.height))?;
    Ok(0)
}

/// SetExtent on the panel's background border.
fn background(w: &mut dyn World, this: u32, e: Extent) -> Res<()> {
    let b = w.r32(this + panel::BORDER)?;
    let at = w.scratch(16)?;
    w.wext(at, e)?;
    w.vcall(b, 0x04, &[at])?;
    Ok(())
}

/// CSWGuiPanel::CenterPanel: centred in the GUI, then SCALED.
pub fn panel_center(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let m = w.r32(this + panel::MANAGER)?;
    let e = w.rext(this + 4)?;
    let gw = w.ri16(m + manager::WIDTH)? as i32;
    w.wi32(this + 4, (gw - e.width) / 2)?;
    let gh = w.ri16(m + manager::HEIGHT)? as i32;
    w.wi32(this + 8, (gh - e.height) / 2)?;
    background(w, this, Extent::new(0, 0, e.width, e.height))?;
    w.wbits(this + panel::FLAGS, panel::SCALED, panel::SCALED)?;
    Ok(0)
}

/// CSWGuiPanel::SetActiveControl: the old one unhighlighted
/// (event 1), the new one highlighted (event 0) with its hover sound.
pub fn panel_set_active(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (c, sound) = (a(args, 0), a(args, 1));
    let old = w.r32(this + panel::ACTIVE)?;
    if old == c {
        return Ok(0);
    }
    if old != 0 {
        w.vcall(old, 0x3c, &[1, 1])?;
    }
    w.w32(this + panel::ACTIVE, c)?;
    if c != 0 {
        w.vcall(c, 0x3c, &[0, 1])?;
        let m = w.r32(this + panel::MANAGER)?;
        if sound != 0 && m != 0 {
            let s = w.r8(c + control::HOVER_SOUND)? as u32;
            w.tcall(super::core::F_PLAY_GUI_SOUND, m, &[s])?;
        }
    }
    Ok(0)
}

/// CSWGuiPanel::StartLoadFromLayout:
/// opens the.gui (CResGFF of type "GUI ") and reads the panel: EXTENT, COLOR (default -1s)
/// the BORDER struct or a BACKGROUND image, ALPHA (clamped to 0..1, NaN to 1) and the CONTROLS
/// list; then scales the extent to the GUI and marks the panel SCALED.
pub fn panel_start_load(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    start_load(w, this, args, None)
}

/// StartLoadFromLayout with the CResGFF already open (in verification checks the game's run
/// after the fact, on the file it opened): `gff`'s Demand result is `demanded`.
pub fn start_load(w: &mut dyn World, this: u32, args: &[u32], open: Option<(u32, bool)>) -> Res<u32> {
    if w.r32(this + panel::FLAGS)? & panel::LAYOUT_OPEN != 0 {
        return Ok(0);
    }
    let (gff, demanded) = match open {
        Some(o) => o,
        None => {
            let at = w.ccall(addr::OPERATOR_NEW, &[0xa0])?;
            let gff = if at == 0 {
                0
            } else {
                let kind = super::draw::c_string(w, b"GUI ")?;
                w.tcall(CRESGFF_CTOR, at, &[0x7ff, kind, a(args, 0)])?
            };
            w.w32(this + panel::GFF, gff)?;
            let gff = w.r32(this + panel::GFF)?;
            let ok = w.tcall(CRES_DEMAND, gff, &[])? != 0;
            (gff, ok)
        }
    };
    if demanded {
        let top = w.gff_top(gff)?.unwrap_or(0);
        let sp = w.scratch(4)?;
        w.w32(sp, top)?;
        w.tcall(F_EXTENT_LOAD, this + 4, &[gff, sp])?;
        let minus = (-1f32).to_bits();
        let colour = w.gff_vector(gff, top, b"COLOR")?.unwrap_or([minus; 3]);
        for (i, c) in colour.iter().enumerate() {
            w.w32(this + panel::COLOR + 4 * i as u32, *c)?;
        }
        let b = w.r32(this + panel::BORDER)?;
        if w.gff_struct(gff, top, b"BORDER")?.is_some() {
            let name = border_name(w)?;
            w.vcall(b, 0x10, &[gff, sp, name])?;
            let e = w.rext(this + 4)?;
            let at = w.scratch(16)?;
            w.wext(at, Extent::new(0, 0, e.width, e.height))?;
            w.vcall(b, 0x04, &[at])?;
        } else {
            let r = w.gff_resref(gff, top, b"BACKGROUND")?.unwrap_or([0; 16]);
            let cell = w.scratch(16)?;
            w.write(cell, &r)?;
            w.tcall(F_BORDER_SET_FILL, b + border::PARAMS, &[cell, 0])?;
        }
        let alpha = f32::from_bits(w.gff_scalar(gff, top, b"ALPHA", FLOAT)?.unwrap_or(1f32.to_bits()));
        w.wf32(this + panel::ALPHA, clamp_alpha(alpha))?;
        if let Some(list) = w.gff_list(gff, top, b"CONTROLS")? {
            w.write(this + panel::CONTROL_LIST, &list)?;
        }
        w.wbits(this + panel::FLAGS, panel::LAYOUT_OPEN, panel::LAYOUT_OPEN)?;
    }
    let mut e = w.rext(this + 4)?;
    let (sx, sy) = match gui_size(w)? {
        Some((gw, gh)) => {
            let (dw, dh) = design(w)?;
            (scale(gw as i32, dw), scale(gh as i32, dh))
        }
        None => {
            let (dw, dh) = design(w)?;
            let (sw, sh) = (w.ri32(addr::SCREEN_WIDTH)?, w.ri32(addr::SCREEN_HEIGHT)?);
            (scale(sw, dw), scale(sh, dh))
        }
    };
    if a(args, 2) != 0 {
        e.height = scaled(e.height, sy);
        e.width = scaled(e.width, sx);
    }
    if a(args, 1) != 0 {
        e.top = scaled(e.top, sy);
        e.left = scaled(e.left, sx);
    }
    let at = w.scratch(16)?;
    w.wext(at, e)?;
    w.vcall(this, 0x04, &[at])?;
    let b = w.r32(this + panel::BORDER)?;
    w.vcall(b, 0x04, &[at])?;
    w.wbits(this + panel::FLAGS, panel::SCALED, panel::SCALED)?;
    Ok(0)
}

/// ALPHA clamped as StartLoadFromLayout does it (x87 compares: NaN counts as not below 1).
pub fn clamp_alpha(a: f32) -> f32 {
    let below_one = |v: f32| v < 1.0;
    let t = if below_one(a) { a } else { 1.0 };
    if t <= 0.0 { 0.0 } else if below_one(a) { a } else { 1.0 }
}

fn border_name(w: &mut dyn World) -> Res<u32> {
    let s = w.scratch(8)?;
    let text = super::draw::c_string(w, b"BORDER")?;
    w.w32(s, text)?;
    w.w32(s + 4, 7)?;
    Ok(s)
}

/// CSWGuiPanel::SetBackground: the background border's fill image
/// (SetFillImage, not forced).
pub fn panel_set_background(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let b = w.r32(this + panel::BORDER)?;
    w.tcall(F_BORDER_SET_FILL, b + border::PARAMS, &[a(args, 0), 0])?;
    Ok(0)
}

/// CSWGuiPanel::StopLoadFromLayout: closes the.gui and turns the navigation IDs
/// into controls.
pub fn panel_stop_load(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    if w.r32(this + panel::FLAGS)? & panel::LAYOUT_OPEN != 0 {
        let gff = w.r32(this + panel::GFF)?;
        w.tcall(CRES_RELEASE, gff, &[])?;
        let gff = w.r32(this + panel::GFF)?;
        if gff != 0 {
            w.vcall(gff, 0x00, &[1])?;
        }
        w.w32(this + panel::GFF, 0)?;
        w.wbits(this + panel::FLAGS, panel::LAYOUT_OPEN, 0)?;
        w.tcall(F_PANEL_RESOLVE_MOVES, this, &[])?;
    }
    Ok(0)
}

/// How LoadControl anchors a control in a GUI wider than 4:3, by
/// addr::ANCHOR_MODE. `g` is {GUI width, GUI height, (4/3) / aspect, 1}.
pub struct Anchor {
    pub width: f32,
    pub height: f32,
    pub k: f32,
    pub one: f32,
}

impl Anchor {
    pub fn new(gui_w: i16, gui_h: i16) -> Anchor {
        let (width, height) = (gui_w as i32 as f32, gui_h as i32 as f32);
        // fld w; fdiv h (53-bit); fdivr 1.3333333730697632 (the f32 4/3 as a double); fstp.
        let k = (1.3333333730697632f64 / (width as f64 / height as f64)) as f32;
        Anchor { width, height, k, one: 1.0 }
    }

    /// (v, size, k): v scaled towards the nearer edge (mode 2: from the left).
    pub fn toward_edge(v: f32, size: f32, k: f32, mode: u32) -> f32 {
        let half = size as f64 / 2.0;
        if (v as f64) < half || mode == 2 {
            (v as f64 * k as f64) as f32
        } else {
            let t = (size as f64 - v as f64) as f32;
            let t = (t as f64 * k as f64) as f32;
            (size as f64 - t as f64) as f32
        }
    }

    /// (x, y): mode 4, or mode 1 for a point in the bottom half with x within
    /// 0.4375..=0.5625 of the width, scales x about the centre; otherwise toward an edge.
    pub fn x(&self, x: f32, y: f32, mode: u32) -> f32 {
        let half_w = (self.width as f64 / 2.0) as f32;
        let half_h = (self.height as f64 / 2.0) as f32;
        let centred = mode == 4 || {
            // `fld y; fld h/2; fcompp; test ah, 0x41; jp`: on when h/2 <= y (NaN: off).
            let low = half_h <= y;
            let ratio = x as f64 / self.width as f64;
            // `fcomp 0.4375; test ah, 1` and `fcomp 0.5625; test ah, 0x41; jp`: NaN fails both.
            low && mode == 1 && ratio >= 0.4375 && ratio <= 0.5625
        };
        if centred {
            let v = (x as f64 - half_w as f64) as f32;
            let v = (v as f64 * self.k as f64) as f32;
            (v as f64 + half_w as f64) as f32
        } else {
            Anchor::toward_edge(x, self.width, self.k, mode)
        }
    }

    /// Anchor a horizontal interval `[x0, x1]` as a single unit so controls straddling the screen
    /// midline or `[0.4375, 0.5625]` zone keep their aspect ratio instead of stretching across edges.
    pub fn x_range(&self, x0: f32, x1: f32, y: f32, mode: u32) -> (f32, f32) {
        if x0 <= 0.0 && x1 >= self.width {
            return (0.0, self.width);
        }
        let half_w = (self.width as f64 / 2.0) as f32;
        let half_h = (self.height as f64 / 2.0) as f32;
        let cx = ((x0 as f64 + x1 as f64) * 0.5) as f32;
        let ratio = cx as f64 / self.width as f64;
        let straddles_mid = x0 < half_w && x1 > half_w;
        let centred = mode == 4
            || (mode == 1 && straddles_mid)
            || (half_h <= y && mode == 1 && (0.4375..=0.5625).contains(&ratio));
        if centred {
            let map = |x: f32| {
                let v = (x as f64 - half_w as f64) as f32;
                let v = (v as f64 * self.k as f64) as f32;
                (v as f64 + half_w as f64) as f32
            };
            (map(x0), map(x1))
        } else if (cx as f64) < (half_w as f64) || mode == 2 {
            ((x0 as f64 * self.k as f64) as f32, (x1 as f64 * self.k as f64) as f32)
        } else {
            let map = |x: f32| {
                let t = (self.width as f64 - x as f64) as f32;
                let t = (t as f64 * self.k as f64) as f32;
                (self.width as f64 - t as f64) as f32
            };
            (map(x0), map(x1))
        }
    }

    /// (y): toward an edge with k = 1 (y stays where it is but for rounding).
    pub fn y(&self, y: f32, mode: u32) -> f32 {
        Anchor::toward_edge(y, self.height, self.one, mode)
    }
}

/// The extent LoadControl gives a control loaded with extent `e`: scaled from 800x600 when
/// `scale` (by the manager's size, if any), then with an anchor mode, anchored.
pub fn control_extent(e: Extent, scale_it: bool, gui: Option<(i16, i16)>, design: (u32, u32), mode: u32) -> Extent {
    let (mut sx, mut sy) = (1.0f32, 1.0f32);
    if scale_it && let Some((gw, gh)) = gui {
        sx = scale(gw as i32, design.0);
        sy = scale(gh as i32, design.1);
    }
    let mut out = Extent::new(scaled(e.left, sx), scaled(e.top, sy), scaled(e.width, sx), scaled(e.height, sy));
    if mode != 0 && scale_it && let Some((gw, gh)) = gui {
        let x0 = out.left as f32;
        let x1 = (out.width as f64 + x0 as f64) as f32;
        let y0 = out.top as f32;
        let y1 = (out.height as f64 + y0 as f64) as f32;
        let g = Anchor::new(gw, gh);
        let ay0 = g.y(y0, mode);
        let (ax0, ax1) = g.x_range(x0, x1, ay0, mode);
        let ay1 = g.y(y1, mode);
        out = Extent::new(ftol(ax0 as f64), ftol(ay0 as f64), ftol(ax1 as f64 - ax0 as f64), ftol(ay1 as f64 - ay0 as f64));
    }
    out
}

/// (control, CExoString *tag, add to the list, scale): loads a control from the
/// open layout by its TAG, scales and anchors it, SetExtent; an "LBL_BAR" label's border is
/// stretched (fill style 2); added to the controls at its ID (the list grown with nulls).
pub fn panel_load_control(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (c, tag, add, scale_it) = (a(args, 0), a(args, 1), a(args, 2), a(args, 3));
    let gff = w.r32(this + panel::GFF)?;
    w.tcall(F_LOAD_TAGGED, c, &[this, gff, this + panel::CONTROL_LIST, tag])?;
    let e = w.rext(c + 4)?;
    let gui = if scale_it != 0 { gui_size(w)? } else { None };
    let mode = w.r32(addr::ANCHOR_MODE)?;
    let d = design(w)?;
    let out = control_extent(e, scale_it != 0, gui, d, mode);
    let at = w.scratch(16)?;
    w.wext(at, out)?;
    w.vcall(c, 0x04, &[at])?;
    let name = w.exo_get(tag)?;
    if name.windows(7).any(|s| s == b"LBL_BAR") {
        let l = w.vcall(c, 0x50, &[])?;
        if l != 0 {
            w.wbits(l + label::BORDER + border::FLAGS, 3, 2)?;
        }
    }
    if add != 0 {
        let id = w.ri32(c + control::ID)?;
        if id >= 0 {
            if id < w.ri32(this + panel::CONTROL_COUNT)? {
                let data = w.r32(this + panel::CONTROLS)?;
                w.w32(data + 4 * id as u32, c)?;
            } else {
                while w.ri32(this + panel::CONTROL_COUNT)? < id {
                    w.tcall(addr::PTR_LIST_ADD, this + panel::CONTROLS, &[0])?;
                }
                w.tcall(addr::PTR_LIST_ADD, this + panel::CONTROLS, &[c])?;
            }
        }
    }
    Ok(0)
}

/// CSWGuiPanel::virtual method: OnPanelAdded. Fonts reset, the manager
/// re-checks the mouse; if the control under it is one of the panel's and enabled, it hears
/// the mouse is over it, and a button there takes the highlight from the active control.
pub fn panel_added(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    w.vcall(this, 0x6c, &[])?;
    let g = w.r32(addr::MANAGER)?;
    w.tcall(F_MANAGER_RECHECK_HOVER, g, &[])?;
    let m = w.r32(this + panel::MANAGER)?;
    let hover = w.r32(m + manager::HOVER)?;
    if hover == 0 {
        return Ok(0);
    }
    let n = w.ri32(this + panel::CONTROL_COUNT)?;
    for i in 0..n.max(0) {
        if w.elem(this + panel::CONTROLS, i)? != hover {
            continue;
        }
        if w.r32(hover + control::FLAGS)? & control::ENABLED == 0 {
            return Ok(0);
        }
        let m = w.r32(this + panel::MANAGER)?;
        w.w32(m + manager::HOVER, hover)?;
        w.vcall(hover, 0x0c, &[1])?;
        let active = w.r32(this + panel::ACTIVE)?;
        if active == 0 || hover == active || w.vcall(hover, 0x58, &[])? == 0 || w.r32(hover + control::FLAGS)? & control::HIGHLIGHTS == 0 {
            return Ok(0);
        }
        let active = w.r32(this + panel::ACTIVE)?;
        w.vcall(active, 0x3c, &[1, 1])?;
        return Ok(0);
    }
    Ok(0)
}

/// CSWGuiPanel::virtual method: OnPanelRemoved. The tooltip goes; an edit box with
/// focus that is the panel's active control loses it; the control under the mouse, if it's
/// the panel's, hears the mouse left.
pub fn panel_removed(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let g = w.r32(addr::MANAGER)?;
    w.tcall(super::core::F_REMOVE_TOOLTIP, g, &[])?;
    let g = w.r32(addr::MANAGER)?;
    let focus = w.r32(g + manager::EDIT_FOCUS)?;
    if focus != 0 && focus == w.vcall(this, 0x44, &[])? {
        let g = w.r32(addr::MANAGER)?;
        let focus = w.r32(g + manager::EDIT_FOCUS)?;
        w.vcall(focus, 0x7c, &[0])?;
    }
    let m = w.r32(this + panel::MANAGER)?;
    let hover = w.r32(m + manager::HOVER)?;
    if hover == 0 {
        return Ok(0);
    }
    let n = w.ri32(this + panel::CONTROL_COUNT)?;
    for i in 0..n.max(0) {
        if w.elem(this + panel::CONTROLS, i)? == hover {
            let m = w.r32(this + panel::MANAGER)?;
            w.w32(m + manager::HOVER, 0)?;
            w.vcall(hover, 0x0c, &[0])?;
            return Ok(0);
        }
    }
    Ok(0)
}

pub const CRESGFF_CTOR: u32 = 0x0071_6fd0;
pub const CRES_DEMAND: u32 = 0x0071_11e0;
pub const CRES_RELEASE: u32 = 0x0071_12b0;
pub const F_LOAD_TAGGED: u32 = 0x0041_8df0;
pub const F_PANEL_RESOLVE_MOVES: u32 = 0x0040_fb70;
pub const F_MANAGER_RECHECK_HOVER: u32 = 0x0041_3c50;
#[allow(dead_code)]
const _NAV: u32 = F_NAV_GET;
