//! The flag word : bit 0 the answer (set: OK), bit 1 Cancel is allowed, bit 2 OK is shown, bit 3 the buttons are
//! taken away, bit 4 the icon label is shown.

/// The talk table strings virtual method puts back on the two buttons: 0x62c ("OK") and 0x62d ("Cancel").
pub const OK_STRREF: u32 = 0x62c;
pub const CANCEL_STRREF: u32 = 0x62d;

/// The GUI sound a box's answer plays (PlayGuiSound(0)).
pub const ANSWER_SOUND: u32 = 0;

/// The datapad box's panel fill, and the font virtual method puts back on the text.
pub const DATAPAD_FILL: &str = "pnl_datapad";
pub const TEXT_FONT: &str = "dialogfont16x16";
/// The alignment virtual method puts back on the text.
pub const TEXT_ALIGNMENT: u32 = 10;

/// The events the box acts on.
pub const EV_BACK: u32 = 0x28;
pub const EV_ESCAPE_KEY: u32 = 0x2e;
/// The list's up and down keys (0x39, 0x3a) go on to the message list as 0x31 and 0x32.
pub const EV_LIST_UP_KEY: u32 = 0x39;
pub const EV_LIST_DOWN_KEY: u32 = 0x3a;
pub const EV_OK_BUTTON: u32 = 0x1f6;
pub const EV_CANCEL_BUTTON: u32 = 0x1f7;

/// What the engine does, in its order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    ListEvent(u32, u32),
    /// virtual method's: both buttons shown again, the two texts SetStrRef'd back (0x62c, 0x62d).
    ButtonsRestored,
    /// CSWGuiPanel::setToDestroy_(0) on the box: bit 7 of the panel's flags cleared, bits 8-9 made 1 unless they read 2.
    SetToDestroy,
    /// CSWGuiManager::PopModalPanel.
    PopModal,
    PlayGuiSound(u32),
    Callback { target: u32, function: u32, argument: u32 },
    /// CClientExoApp::SetPausedByCombat(0, 0, 0).
    Unpause,
    /// CClientExoApp::SetInputClass(class, restore).
    SetInputClass(u32, u32),
    /// The panel's dispatch table with (control, 0), a null control for the first.
    Focus(Option<Control>),
    /// CSWGuiManager::StoreCurrentMousePosition, then : the pointer put on a button.
    StoreMouseAndMove(i32, i32),
    /// CSWGuiManager::RestoreOldMousePosition.
    RestoreMouse,
    /// CSWGuiBorderParams::SetFillImage on the panel's border: the datapad picture (both OnPanelAdded and OnPanelRemoved
    /// set it; None is not one the game's box makes).
    PanelFill(Option<&'static str>),
    /// CSWGuiTextParams::SetAlignment(10) on the message text, then the font `dialogfont16x16`.
    ResetText,
    /// with the six colours the start-up left in..: the box recoloured to the defaults.
    ResetColours,
}

/// A control of the box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Ok,
    Cancel,
}

/// result: which of the box's three optional controls are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shown {
    pub ok: bool,
    pub cancel: bool,
    pub icon: bool,
}

/// The extents OnPanelAdded reads (left, top, width, height) when it puts the pointer on a button.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rects {
    /// The panel's own left and top (+4, +8).
    pub panel: (i32, i32),
    pub ok: (i32, i32, i32, i32),
    pub cancel: (i32, i32, i32, i32),
}

/// What OnPanelAdded reads of the client.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Client {
    /// CClientExoApp::GetInputClass.
    pub input_class: u32,
    /// : a controller is in use (the pointer is not moved to a button then).
    pub controller: bool,
}

/// The box's fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MessageBox {
    pub flags: u32,
    pub function: u32,
    pub target: u32,
    pub argument: u32,
    /// and its stand-in at the time the box went up: the input class to give back, -1 for none.
    pub saved_input_class: i32,
    /// : the tutorial (datapad) box.
    pub datapad: bool,
    /// : the pointer goes to OK rather than Cancel (set by the owner for a box that must be answered).
    pub ok_default: bool,
    /// : a pause the box asked for (SetPausedByCombat), to be let go when it comes down.
    pub paused: bool,
    /// The byte SetAllowCancel writes (the panel's input flags).
    pub input_flags: u8,
}

impl Default for MessageBox {
    /// A box as the constructor leaves it, before its owner sets it up: Cancel and OK both allowed, no callback.
    fn default() -> MessageBox {
        MessageBox { flags: 0b110, function: 0, target: 0, argument: 0, saved_input_class: -1, datapad: false, ok_default: false, paused: false, input_flags: 0xf }
    }
}

impl MessageBox {
    /// : OK shown by bit 2, Cancel by bits 1 and 2, the icon by bit 4.
    pub fn shown(&self) -> Shown {
        Shown { ok: self.flags >> 2 & 1 != 0, cancel: self.flags >> 1 & 1 != 0 && self.flags >> 2 & 1 != 0, icon: self.flags >> 4 & 1 != 0 }
    }

    /// CSWGuiMessageBox::SetAllowCancel(on): bit 1 is `on & 1`, becomes 0xf (Cancel allowed, tested by the argument as
    /// a whole) or 2, then.
    pub fn set_allow_cancel(&mut self, on: u32) -> Shown {
        self.flags = self.flags & !2 | (on & 1) << 1;
        self.input_flags = if on != 0 { 0xf } else { 2 };
        self.shown()
    }

    /// CSWGuiMessageBox::SetCallback(target, function, argument).
    pub fn set_callback(&mut self, target: u32, function: u32, argument: u32) {
        self.target = target;
        self.function = function;
        self.argument = argument;
    }

    /// : an icon with a valid resref shows the label (bit 4) and its fill; without one the label goes. Both end
    /// in.
    pub fn set_icon(&mut self, valid: bool) -> Shown {
        self.flags = if valid { self.flags | 0x10 } else { self.flags & !0x10 };
        self.shown()
    }

    /// virtual method: the buttons taken away (bit 3 set, both buttons' visible bit cleared). Returns whether they show.
    pub fn take_buttons_away(&mut self) -> bool {
        self.flags |= 8;
        false
    }

    /// virtual method: both buttons shown, bit 3 clear, their texts 0x62c and 0x62d.
    fn restore_buttons(&mut self) -> Effect {
        self.flags &= !8;
        Effect::ButtonsRestored
    }

    /// The answer's flags: the decision (`ok`) in bit 0, then bits 1 and 2 set and bit 4 cleared.
    fn answered(&mut self, ok: bool) -> Vec<Effect> {
        self.flags = if ok { self.flags | 1 } else { self.flags & !1 };
        self.flags |= 2;
        self.flags |= 4;
        self.flags &= !0x10;
        let mut out = vec![self.restore_buttons(), Effect::SetToDestroy, Effect::PopModal, Effect::PlayGuiSound(ANSWER_SOUND)];
        if self.target != 0 && self.function != 0 {
            out.push(Effect::Callback { target: self.target, function: self.function, argument: self.argument });
        }
        if self.datapad {
            out.push(Effect::Unpause);
        }
        out
    }

    /// virtual method(event, value): a release (value 0) does nothing here; 0x3a and 0x39 pass the list's down and up (0x32 and
    /// 0x31) to it; 0x28, 0x2e and the Cancel button's 0x1f7 answer with what Back means (OK when Cancel is not allowed
    /// else Cancel); 0x1f6 answers OK. The effects come in the game's order; the panel's own HandleInputEvent follows them.
    pub fn input(&mut self, event: u32, value: u32) -> Vec<Effect> {
        if value == 0 {
            return Vec::new();
        }
        match event {
            EV_LIST_DOWN_KEY => vec![Effect::ListEvent(0x32, 1)],
            EV_LIST_UP_KEY => vec![Effect::ListEvent(0x31, 1)],
            EV_BACK | EV_ESCAPE_KEY | EV_CANCEL_BUTTON => {
                let ok = self.flags >> 1 & 1 == 0;
                self.answered(ok)
            }
            EV_OK_BUTTON => self.answered(true),
            _ => Vec::new(),
        }
    }

    /// virtual method, the box put on the screen: the datapad fill, the panel's own, the input class made 2 (the old one kept
    /// unless it was 2 already), both focus calls, and unless a controller is in use the pointer to the middle of the button
    /// the answer is expected on: OK when Cancel is not allowed, else Cancel (OK when `ok_default`).
    pub fn panel_added(&mut self, client: Client, rects: Rects) -> Vec<Effect> {
        let mut out = Vec::new();
        if self.datapad {
            out.push(Effect::PanelFill(Some(DATAPAD_FILL)));
        }
        self.saved_input_class = -1;
        if client.input_class != 2 {
            self.saved_input_class = client.input_class as i32;
            out.push(Effect::SetInputClass(2, 0));
        }
        out.push(Effect::Focus(None));
        out.push(Effect::Focus(Some(Control::Ok)));
        if !client.controller {
            let rect = if self.flags >> 1 & 1 == 0 {
                rects.ok
            } else if !self.ok_default {
                rects.cancel
            } else {
                rects.ok
            };
            out.push(Effect::StoreMouseAndMove(rect.2 / 2 + rects.panel.0 + rect.0, rect.3 / 2 + rects.panel.1 + rect.1));
        }
        out
    }

    /// virtual method, the box taken off: the callback forgotten, the datapad box's fill set to `pnl_datapad` again (
    /// pushes the same name as virtual method: the fill is not taken off), the text's alignment and font put back, the input
    /// class given back, the pointer back, cleared, the colours reset (a plain box), a pause let go.
    pub fn panel_removed(&mut self) -> Vec<Effect> {
        self.function = 0;
        self.target = 0;
        self.argument = 0;
        let mut out = Vec::new();
        if self.datapad {
            out.push(Effect::PanelFill(Some(DATAPAD_FILL)));
        }
        out.push(Effect::ResetText);
        if self.saved_input_class >= 0 {
            out.push(Effect::SetInputClass(self.saved_input_class as u32, 1));
        }
        out.push(Effect::RestoreMouse);
        self.ok_default = false;
        if !self.datapad {
            out.push(Effect::ResetColours);
        }
        if self.paused {
            out.push(Effect::Unpause);
            self.paused = false;
        }
        out
    }
}

pub mod object {
    use tsl_gui::world::{Mem, Res, World};

    /// The object's size.
    pub const SIZE: u32 = 0x9c8;
    pub const VTABLE: u32 = 0x0099_e6a4;

    /// The panel's border object.
    pub const PANEL_BORDER: u32 = 0x60;
    pub const FLAGS: u32 = 0x68;
    pub const FUNCTION: u32 = 0x6c;
    pub const TARGET: u32 = 0x70;
    pub const ARGUMENT: u32 = 0x74;
    /// The message text's label and its text params.
    pub const TEXT_LABEL: u32 = 0x78;
    pub const TEXT: u32 = 0x168;
    /// The icon label, its border's params and those params' fill flags.
    pub const ICON: u32 = 0x1c0;
    pub const ICON_PARAMS: u32 = 0x234;
    pub const ICON_FILL_FLAGS: u32 = 0x254;
    /// OK and Cancel, their border colours and their text params.
    pub const OK: u32 = 0x308;
    pub const OK_COLOR: u32 = 0x3a0;
    pub const OK_TEXT: u32 = 0x480;
    pub const CANCEL: u32 = 0x4d8;
    pub const CANCEL_COLOR: u32 = 0x570;
    pub const CANCEL_TEXT: u32 = 0x650;
    pub const LIST: u32 = 0x6a8;
    /// The input class to give back (-1 none), the datapad flag, the pointer to OK, the pause the box holds.
    pub const SAVED_CLASS: u32 = 0x9b8;
    pub const DATAPAD: u32 = 0x9bc;
    pub const OK_DEFAULT: u32 = 0x9c0;
    pub const PAUSED: u32 = 0x9c4;

    const CONTROL_FLAGS: u32 = 0x48;
    const VISIBLE: u32 = 2;

    pub mod callee {
        pub const SET_STR_REF: u32 = 0x0041_6ea0;
        pub const SET_TEXT: u32 = 0x0041_6e30;
        pub const SET_FONT_RENAME: u32 = 0x0041_6e10;
        pub const SET_ALIGNMENT: u32 = 0x0041_6fa0;
        pub const SET_FONT: u32 = 0x0041_6cc0;
        pub const SET_DEFAULT_COLOR: u32 = 0x0041_7140;
        pub const SET_COLOR: u32 = 0x0041_7010;
        pub const SET_FILL: u32 = 0x0041_4840;
        pub const IS_VALID: u32 = 0x0071_0a10;
        pub const PARSE_STR: u32 = 0x0071_ebd0;
        pub const GET_SIMPLE_STRING: u32 = 0x0071_dee0;
        pub const EXO_DTOR: u32 = 0x0073_3780;
        /// : the box fitted to its text (gui_chargen.rs `message_layout`).
        pub const FIT: u32 = 0x0075_c080;
        /// CSWGuiPanel::virtual method and virtual method.
        pub const PANEL_ADDED: u32 = 0x0040_f3c0;
        pub const PANEL_REMOVED: u32 = 0x0040_f4c0;
        pub const GET_INPUT_CLASS: u32 = 0x0073_ff00;
        pub const SET_INPUT_CLASS: u32 = 0x0073_fee0;
        pub const SET_PAUSED: u32 = 0x0074_0350;
        pub const PAD_IN_USE: u32 = 0x0073_eee0;
        pub const STORE_MOUSE: u32 = 0x0041_4150;
        pub const RESTORE_MOUSE: u32 = 0x0041_4180;
        pub const MOVE_MOUSE: u32 = 0x0041_4230;
    }
    use callee::*;

    /// g_pAppManager (+4 the client app), the GUI manager, the GUI's talk table.
    pub const APP_MANAGER: u32 = 0x00a1_b4a4;
    pub const MANAGER: u32 = 0x00a1_b49c;
    pub const TLK_TABLE: u32 = 0x00a1_b4b0;
    /// The defaults virtual method recolours a plain box with: (the edges) and (the texts).
    pub const DEFAULT_EDGE: u32 = 0x00a7_fde8;
    pub const DEFAULT_TEXT: u32 = 0x00a7_fdac;

    fn client(w: &mut dyn World) -> Res<u32> {
        let a = w.r32(APP_MANAGER)?;
        w.r32(a + 4)
    }

    fn visible(w: &mut dyn World, control: u32, on: bool) -> Res<()> {
        w.wbits(control + CONTROL_FLAGS, VISIBLE, if on { VISIBLE } else { 0 })
    }

    /// A CResRef of `name` in scratch (CResRef::CResRef(char const *)).
    fn resref(w: &mut dyn World, name: &str) -> Res<u32> {
        let r = w.scratch(16)?;
        w.write(r, &tsl_gui::funcs::draw::resref_of(name.as_bytes()))?;
        Ok(r)
    }

    pub fn set_to_destroy(w: &mut dyn World, panel: u32, flag: u32) -> Res<()> {
        let f = w.r32(panel + CONTROL_FLAGS)? & !0x80 | (flag & 1) << 7;
        w.w32(panel + CONTROL_FLAGS, f)?;
        let f = w.r32(panel + CONTROL_FLAGS)?;
        if f >> 8 & 3 != 2 {
            w.w32(panel + CONTROL_FLAGS, f & !0x300 | 0x100)?;
        }
        Ok(())
    }

    pub fn buttons(w: &mut dyn World, this: u32) -> Res<()> {
        let f = w.r32(this + FLAGS)?;
        visible(w, this + OK, f >> 2 & 1 != 0)?;
        let f = w.r32(this + FLAGS)?;
        visible(w, this + CANCEL, f >> 1 & 1 != 0 && f >> 2 & 1 != 0)?;
        let f = w.r32(this + FLAGS)?;
        visible(w, this + ICON, f >> 4 & 1 != 0)
    }

    pub fn icon(w: &mut dyn World, this: u32, resref: u32) -> Res<()> {
        if w.tcall(IS_VALID, resref, &[])? != 0 {
            let f = w.r32(this + FLAGS)?;
            w.w32(this + FLAGS, f | 0x10)?;
            w.tcall(SET_FILL, this + ICON_PARAMS, &[resref, 0])?;
            w.wbits(this + ICON_FILL_FLAGS, 3, 2)?;
        } else {
            let f = w.r32(this + FLAGS)?;
            w.w32(this + FLAGS, f & !0x10)?;
        }
        buttons(w, this)
    }

    pub fn recolour(w: &mut dyn World, this: u32, edge: [u32; 3], text: [u32; 3]) -> Res<()> {
        let border = w.r32(this + PANEL_BORDER)?;
        for (i, c) in edge.iter().enumerate() {
            w.w32(border.wrapping_add(0x28 + 4 * i as u32), *c)?;
        }
        for (i, c) in edge.iter().enumerate() {
            w.w32(this + OK_COLOR + 4 * i as u32, *c)?;
        }
        let t = w.scratch(12)?;
        for (i, c) in text.iter().enumerate() {
            w.w32(t + 4 * i as u32, *c)?;
        }
        w.tcall(SET_DEFAULT_COLOR, this + OK_TEXT, &[t])?;
        for (i, c) in edge.iter().enumerate() {
            w.w32(this + CANCEL_COLOR + 4 * i as u32, *c)?;
        }
        w.tcall(SET_DEFAULT_COLOR, this + CANCEL_TEXT, &[t])?;
        w.tcall(SET_COLOR, this + TEXT, &[t])?;
        Ok(())
    }

    pub fn dialog_set_reply_count(w: &mut dyn World, this: u32, strref: u32) -> Res<()> {
        let arg = w.scratch(8)?;
        let tlk = w.r32(TLK_TABLE)?;
        w.tcall(GET_SIMPLE_STRING, tlk, &[arg, strref])?;
        let (p, n) = (w.r32(arg)?, w.r32(arg + 4)?);
        w.vcall(this, 0x74, &[p, n])?;
        Ok(())
    }

    pub fn panel_set_text_arg(w: &mut dyn World, this: u32, arg: u32) -> Res<()> {
        let tlk = w.r32(TLK_TABLE)?;
        w.tcall(PARSE_STR, tlk, &[arg])?;
        w.tcall(SET_TEXT, this + TEXT, &[arg])?;
        w.tcall(SET_FONT_RENAME, this + TEXT, &[])?;
        w.tcall(FIT, this, &[])?;
        w.tcall(EXO_DTOR, arg, &[])?;
        Ok(())
    }

    pub fn panel_set_strref_arg(w: &mut dyn World, this: u32, strref: u32) -> Res<()> {
        w.tcall(SET_STR_REF, this + OK_TEXT, &[strref])?;
        Ok(())
    }

    pub fn dialog_set_mode(w: &mut dyn World, this: u32, strref: u32) -> Res<()> {
        w.tcall(SET_STR_REF, this + CANCEL_TEXT, &[strref])?;
        Ok(())
    }

    pub fn dialog_set_entry_text(w: &mut dyn World, this: u32) -> Res<()> {
        let f = w.r32(this + FLAGS)?;
        w.w32(this + FLAGS, f | 8)?;
        visible(w, this + OK, false)?;
        visible(w, this + CANCEL, false)
    }

    pub fn dialog_refresh_view(w: &mut dyn World, this: u32) -> Res<()> {
        visible(w, this + OK, true)?;
        visible(w, this + CANCEL, true)?;
        let f = w.r32(this + FLAGS)?;
        w.w32(this + FLAGS, f & !8)?;
        w.tcall(SET_STR_REF, this + OK_TEXT, &[super::OK_STRREF])?;
        w.tcall(SET_STR_REF, this + CANCEL_TEXT, &[super::CANCEL_STRREF])?;
        Ok(())
    }

    pub fn panel_on_added(w: &mut dyn World, this: u32) -> Res<()> {
        if w.r32(this + DATAPAD)? != 0 {
            let r = resref(w, super::DATAPAD_FILL)?;
            let border = w.r32(this + PANEL_BORDER)?;
            w.tcall(SET_FILL, border.wrapping_add(0x14), &[r, 0])?;
        }
        let c = client(w)?;
        let class = w.tcall(GET_INPUT_CLASS, c, &[])?;
        w.tcall(PANEL_ADDED, this, &[])?;
        w.w32(this + SAVED_CLASS, u32::MAX)?;
        if class != 2 {
            w.w32(this + SAVED_CLASS, class)?;
            let c = client(w)?;
            w.tcall(SET_INPUT_CLASS, c, &[2, 0])?;
        }
        w.vcall(this, 8, &[0, 0])?;
        w.vcall(this, 8, &[this + OK, 0])?;
        if w.ccall(PAD_IN_USE, &[])? & 0xff != 0 {
            return Ok(());
        }
        let panel = [w.ri32(this + 4)?, w.ri32(this + 8)?];
        let button = if w.r32(this + FLAGS)? >> 1 & 1 == 0 || w.r32(this + OK_DEFAULT)? != 0 { OK } else { CANCEL };
        let r = [w.ri32(this + button + 4)?, w.ri32(this + button + 8)?, w.ri32(this + button + 12)?, w.ri32(this + button + 16)?];
        let x = panel[0].wrapping_add(r[0]).wrapping_add(r[0].wrapping_add(r[2]).wrapping_sub(r[0]) / 2);
        let y = panel[1].wrapping_add(r[1]).wrapping_add(r[1].wrapping_add(r[3]).wrapping_sub(r[1]) / 2);
        let m = w.r32(MANAGER)?;
        w.tcall(STORE_MOUSE, m, &[])?;
        let m = w.r32(MANAGER)?;
        w.tcall(MOVE_MOUSE, m, &[x as u32, y as u32])?;
        Ok(())
    }

    pub fn panel_on_removed(w: &mut dyn World, this: u32) -> Res<()> {
        w.tcall(PANEL_REMOVED, this, &[])?;
        w.w32(this + FUNCTION, 0)?;
        w.w32(this + TARGET, 0)?;
        w.w32(this + ARGUMENT, 0)?;
        if w.r32(this + DATAPAD)? != 0 {
            let r = resref(w, super::DATAPAD_FILL)?;
            let border = w.r32(this + PANEL_BORDER)?;
            w.tcall(SET_FILL, border.wrapping_add(0x14), &[r, 0])?;
        }
        w.tcall(SET_ALIGNMENT, this + TEXT, &[super::TEXT_ALIGNMENT])?;
        let r = resref(w, super::TEXT_FONT)?;
        w.tcall(SET_FONT, this + TEXT, &[r])?;
        let kept = w.ri32(this + SAVED_CLASS)?;
        if kept >= 0 {
            let c = client(w)?;
            w.tcall(SET_INPUT_CLASS, c, &[kept as u32, 1])?;
        }
        let m = w.r32(MANAGER)?;
        w.tcall(RESTORE_MOUSE, m, &[])?;
        w.w32(this + OK_DEFAULT, 0)?;
        if w.r32(this + DATAPAD)? == 0 {
            let mut edge = [0u32; 3];
            let mut text = [0u32; 3];
            for (i, t) in text.iter_mut().enumerate() {
                *t = w.r32(DEFAULT_TEXT + 4 * i as u32)?;
            }
            for (i, e) in edge.iter_mut().enumerate() {
                *e = w.r32(DEFAULT_EDGE + 4 * i as u32)?;
            }
            recolour(w, this, edge, text)?;
        }
        if w.r32(this + PAUSED)? != 0 {
            let c = client(w)?;
            w.tcall(SET_PAUSED, c, &[0, 0, 0])?;
            w.w32(this + PAUSED, 0)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rects() -> Rects {
        Rects { panel: (100, 50), ok: (10, 20, 40, 16), cancel: (60, 20, 40, 16) }
    }

    /// : the flags of OK (bit 2), Cancel (bits 1 and 2) and the icon (bit 4).
    #[test]
    fn the_buttons_follow_the_flags() {
        let mut b = MessageBox { flags: 0, ..MessageBox::default() };
        assert_eq!(b.shown(), Shown { ok: false, cancel: false, icon: false });
        b.flags = 0b100;
        assert_eq!(b.shown(), Shown { ok: true, cancel: false, icon: false });
        b.flags = 0b110;
        assert_eq!(b.shown(), Shown { ok: true, cancel: true, icon: false });
        b.flags = 0b010;
        assert!(!b.shown().cancel, "Cancel needs OK's bit too");
        b.flags = 0x14;
        assert_eq!(b.shown(), Shown { ok: true, cancel: false, icon: true });
    }

    /// : bit 1 is the argument's bit 0, is 0xf for any non-zero argument (even one whose bit 0 is clear) and 2 for 0.
    #[test]
    fn set_allow_cancel_writes_two_fields() {
        let mut b = MessageBox { flags: 0b100, ..MessageBox::default() };
        assert_eq!(b.set_allow_cancel(1), Shown { ok: true, cancel: true, icon: false });
        assert_eq!((b.flags, b.input_flags), (0b110, 0xf));
        assert_eq!(b.set_allow_cancel(0), Shown { ok: true, cancel: false, icon: false });
        assert_eq!((b.flags, b.input_flags), (0b100, 2));
        b.set_allow_cancel(2);
        assert_eq!((b.flags, b.input_flags), (0b100, 0xf), "bit 1 from bit 0 of 2, the byte from the non-zero test");
    }

    #[test]
    fn the_callback_is_three_fields() {
        let mut b = MessageBox::default();
        b.set_callback(1, 0x8a2010, 7);
        assert_eq!((b.target, b.function, b.argument), (1, 0x8a2010, 7));
    }

    /// : Back (0x28), 0x2e and the Cancel button answer Cancel when it is allowed and OK when it is not; the OK
    /// button answers OK; both end the same way, in the game's order, with the callback only for a target and a function.
    #[test]
    fn the_keys_and_buttons_answer() {
        let mut b = MessageBox::default();
        b.set_allow_cancel(1);
        b.set_callback(1, 0x8a2010, 7);
        let out = b.input(0x28, 1);
        assert_eq!(out, [Effect::ButtonsRestored, Effect::SetToDestroy, Effect::PopModal, Effect::PlayGuiSound(0), Effect::Callback { target: 1, function: 0x8a2010, argument: 7 }]);
        assert_eq!(b.flags & 1, 0, "Cancel");
        assert_eq!(b.flags & 0b110, 0b110, "the box ends allowing both");
        let mut b = MessageBox::default();
        b.set_allow_cancel(0);
        let out = b.input(0x2e, 1);
        assert_eq!(out, [Effect::ButtonsRestored, Effect::SetToDestroy, Effect::PopModal, Effect::PlayGuiSound(0)], "no callback was set");
        assert_eq!(b.flags & 1, 1, "OK: Cancel is not allowed");
        let mut b = MessageBox::default();
        b.set_allow_cancel(1);
        b.input(0x1f6, 1);
        assert_eq!(b.flags & 1, 1);
        let mut b = MessageBox::default();
        b.set_allow_cancel(1);
        b.input(0x1f7, 1);
        assert_eq!(b.flags & 1, 0);
        // The datapad box lets its pause go after the callback.
        let mut b = MessageBox { datapad: true, ..MessageBox::default() };
        b.set_callback(1, 2, 3);
        let out = b.input(0x1f6, 1);
        assert_eq!(out.last(), Some(&Effect::Unpause));
        assert_eq!(out[out.len() - 2], Effect::Callback { target: 1, function: 2, argument: 3 });
        // Only the target alone, or the function alone, calls nothing.
        let mut b = MessageBox::default();
        b.set_callback(0, 2, 3);
        assert!(!b.input(0x1f6, 1).iter().any(|e| matches!(e, Effect::Callback { .. })));
        b.set_callback(1, 0, 3);
        assert!(!b.input(0x1f6, 1).iter().any(|e| matches!(e, Effect::Callback { .. })));
    }

    /// A release does nothing; the list's keys pass 0x32 and 0x31; other keys nothing.
    #[test]
    fn a_release_and_the_list_keys() {
        let mut b = MessageBox::default();
        assert!(b.input(0x28, 0).is_empty());
        assert!(b.input(0x1f6, 0).is_empty());
        assert_eq!(b.input(0x3a, 1), [Effect::ListEvent(0x32, 1)]);
        assert_eq!(b.input(0x39, 1), [Effect::ListEvent(0x31, 1)]);
        assert!(b.input(0x27, 1).is_empty());
        assert!(b.input(0xdf, 1).is_empty(), "Escape is not the box's: the panel takes it");
        assert_eq!(b.flags, MessageBox::default().flags);
    }

    /// virtual method and virtual method.
    #[test]
    fn the_buttons_come_away_and_back() {
        let mut b = MessageBox::default();
        assert!(!b.take_buttons_away());
        assert_eq!(b.flags & 8, 8);
        let out = b.input(0x1f6, 1);
        assert_eq!(out[0], Effect::ButtonsRestored);
        assert_eq!(b.flags & 8, 0);
    }

    #[test]
    fn the_icon_label() {
        let mut b = MessageBox::default();
        assert!(b.set_icon(true).icon);
        assert_eq!(b.flags & 0x10, 0x10);
        assert!(!b.set_icon(false).icon);
        // An answer clears it.
        b.set_icon(true);
        b.input(0x1f6, 1);
        assert_eq!(b.flags & 0x10, 0);
    }

    /// : the input class made 2 (the old one kept), the two focus calls, the pointer to the middle of the button the
    /// answer is on: OK without Cancel, else Cancel, else OK when is set; none with a controller.
    #[test]
    fn the_pointer_goes_to_a_button() {
        let mut b = MessageBox::default();
        b.set_allow_cancel(1);
        let out = b.panel_added(Client { input_class: 0, controller: false }, rects());
        assert_eq!(out, [Effect::SetInputClass(2, 0), Effect::Focus(None), Effect::Focus(Some(Control::Ok)), Effect::StoreMouseAndMove(60 + 20 + 100, 8 + 20 + 50)]);
        assert_eq!(b.saved_input_class, 0);
        b.set_allow_cancel(0);
        let out = b.panel_added(Client { input_class: 2, controller: false }, rects());
        assert_eq!(out, [Effect::Focus(None), Effect::Focus(Some(Control::Ok)), Effect::StoreMouseAndMove(20 + 10 + 100, 8 + 20 + 50)]);
        assert_eq!(b.saved_input_class, -1, "it was 2 already");
        b.set_allow_cancel(1);
        b.ok_default = true;
        let out = b.panel_added(Client { input_class: 3, controller: false }, rects());
        assert_eq!(out.last(), Some(&Effect::StoreMouseAndMove(20 + 10 + 100, 8 + 20 + 50)));
        let out = b.panel_added(Client { input_class: 3, controller: true }, rects());
        assert!(!out.iter().any(|e| matches!(e, Effect::StoreMouseAndMove(..))));
        // The tutorial box puts its fill on first.
        let mut t = MessageBox { datapad: true, ..MessageBox::default() };
        assert_eq!(t.panel_added(Client { input_class: 2, controller: true }, rects())[0], Effect::PanelFill(Some("pnl_datapad")));
    }

    /// : the callback forgotten, the text's alignment and font back, the old input class restored (restore flag 1)
    /// the pointer restored, the colours reset for a plain box, a pause let go once.
    #[test]
    fn taking_the_box_off_puts_things_back() {
        let mut b = MessageBox::default();
        b.set_callback(1, 2, 3);
        b.panel_added(Client { input_class: 4, controller: true }, rects());
        b.ok_default = true;
        b.paused = true;
        let out = b.panel_removed();
        assert_eq!(out, [Effect::ResetText, Effect::SetInputClass(4, 1), Effect::RestoreMouse, Effect::ResetColours, Effect::Unpause]);
        assert_eq!((b.function, b.target, b.argument), (0, 0, 0));
        assert!(!b.ok_default && !b.paused);
        let out = b.panel_removed();
        assert_eq!(out[0], Effect::ResetText);
        assert!(!out.contains(&Effect::Unpause), "the pause was let go once");
        let mut t = MessageBox { datapad: true, saved_input_class: -1, ..MessageBox::default() };
        assert_eq!(t.panel_removed(), [Effect::PanelFill(Some(DATAPAD_FILL)), Effect::ResetText, Effect::RestoreMouse]);
    }
}

#[cfg(test)]
mod object_tests {
    use super::object::{self, callee::*};
    use super::*;
    use std::collections::HashMap;
    use tsl_gui::world::{Conv, GffList, Mem, Res, Stop, World};

    /// Memory by byte (unwritten bytes read as 0), every call recorded and answered by `answer`.
    struct Spy {
        mem: HashMap<u32, u8>,
        calls: Vec<(u32, u32, Vec<u32>)>,
        answer: fn(&Spy, u32, &[u32]) -> u32,
        next: u32,
        /// The case's input class and pad.
        class: u32,
        pad: bool,
    }

    impl World for Spy {
        fn read(&mut self, at: u32, out: &mut [u8]) -> Res<()> {
            for (i, b) in out.iter_mut().enumerate() {
                *b = self.mem.get(&(at.wrapping_add(i as u32))).copied().unwrap_or(0);
            }
            Ok(())
        }
        fn write(&mut self, at: u32, data: &[u8]) -> Res<()> {
            for (i, b) in data.iter().enumerate() {
                self.mem.insert(at.wrapping_add(i as u32), *b);
            }
            Ok(())
        }
        fn call(&mut self, f: u32, _conv: Conv, this: u32, args: &[u32]) -> Res<u32> {
            self.calls.push((f, this, args.to_vec()));
            Ok((self.answer)(self, f, args))
        }
        fn gff_top(&mut self, _: u32) -> Res<Option<u32>> {
            Ok(None)
        }
        fn gff_struct(&mut self, _: u32, _: u32, _: &[u8]) -> Res<Option<u32>> {
            Ok(None)
        }
        fn gff_list(&mut self, _: u32, _: u32, _: &[u8]) -> Res<Option<GffList>> {
            Ok(None)
        }
        fn gff_list_count(&mut self, _: u32, _: &GffList) -> Res<u32> {
            Ok(0)
        }
        fn gff_list_element(&mut self, _: u32, _: &GffList, _: u32) -> Res<Option<u32>> {
            Ok(None)
        }
        fn gff_scalar(&mut self, _: u32, _: u32, _: &[u8], _: u32) -> Res<Option<u32>> {
            Ok(None)
        }
        fn gff_resref(&mut self, _: u32, _: u32, _: &[u8]) -> Res<Option<[u8; 16]>> {
            Ok(None)
        }
        fn gff_string(&mut self, _: u32, _: u32, _: &[u8]) -> Res<Option<Vec<u8>>> {
            Ok(None)
        }
        fn gff_vector(&mut self, _: u32, _: u32, _: &[u8]) -> Res<Option<[u32; 3]>> {
            Ok(None)
        }
        fn exo_set(&mut self, _: u32, _: Option<&[u8]>) -> Res<()> {
            Err(Stop::Fault(0))
        }
        fn exo_init(&mut self, _: u32, _: &[u8]) -> Res<()> {
            Err(Stop::Fault(0))
        }
        fn exo_drop(&mut self, _: u32) -> Res<()> {
            Ok(())
        }
        fn tlk(&mut self, _: u32) -> Res<Vec<u8>> {
            Ok(Vec::new())
        }
        fn alloc(&mut self, size: u32) -> Res<u32> {
            self.scratch(size)
        }
        fn scratch(&mut self, size: u32) -> Res<u32> {
            let at = self.next;
            self.next += (size + 15) & !15;
            Ok(at)
        }
    }

    const BOX: u32 = 0x3000_0000;
    const CLIENT: u32 = 0x2000_0100;
    const MANAGER: u32 = 0x2000_0200;
    const BORDER: u32 = 0x2000_0300;
    const BOX_VTABLE: u32 = 0x2000_0400;
    /// The pseudo-address the box's dispatch table +8 answers under.
    const V_ACTIVE: u32 = 0xf000_0008;

    struct Case {
        flags: u32,
        class: u32,
        pad: bool,
        datapad: bool,
        ok_default: bool,
    }

    fn answer(w: &Spy, f: u32, _: &[u32]) -> u32 {
        match f {
            GET_INPUT_CLASS => w.class,
            PAD_IN_USE => 0x1234_5600 | u32::from(w.pad),
            _ => 0,
        }
    }

    fn spy() -> Spy {
        let mut w = Spy { mem: HashMap::new(), calls: Vec::new(), answer, next: 0x1000_0000, class: 0, pad: false };
        w.w32(object::APP_MANAGER, 0x2000_0000).unwrap();
        w.w32(0x2000_0004, CLIENT).unwrap();
        w.w32(object::MANAGER, MANAGER).unwrap();
        w.w32(BOX, BOX_VTABLE).unwrap();
        w.w32(BOX_VTABLE + 8, V_ACTIVE).unwrap();
        w.w32(BOX + object::PANEL_BORDER, BORDER).unwrap();
        // The panel at (100, 50), OK at (10, 20) 41 x 16, Cancel at (60, 20) 40 x 17.
        for (at, v) in [(4u32, 100i32), (8, 50), (object::OK + 4, 10), (object::OK + 8, 20), (object::OK + 12, 41), (object::OK + 16, 16), (object::CANCEL + 4, 60), (object::CANCEL + 8, 20), (object::CANCEL + 12, 40), (object::CANCEL + 16, 17)] {
            w.wi32(BOX + at, v).unwrap();
        }
        w
    }

    fn set(w: &mut Spy, c: &Case) {
        w.class = c.class;
        w.pad = c.pad;
        w.w32(BOX + object::FLAGS, c.flags).unwrap();
        w.w32(BOX + object::DATAPAD, u32::from(c.datapad)).unwrap();
        w.w32(BOX + object::OK_DEFAULT, u32::from(c.ok_default)).unwrap();
    }

    fn cases() -> Vec<Case> {
        let mut out = Vec::new();
        for flags in [0u32, 2, 4, 6, 0x16, 0xffff_fffd, 0xffff_ffff] {
            for class in [0u32, 1, 2, 3, 0xffff_ffff] {
                for pad in [false, true] {
                    for datapad in [false, true] {
                        for ok_default in [false, true] {
                            out.push(Case { flags, class, pad, datapad, ok_default });
                        }
                    }
                }
            }
        }
        out
    }

    /// The calls a model's effect stands for, as the port makes them.
    fn calls_of(effects: &[Effect]) -> Vec<(u32, u32, Vec<u32>)> {
        let mut out = Vec::new();
        for e in effects {
            match e {
                Effect::PanelFill(Some(_)) => out.push((SET_FILL, BORDER + 0x14, vec![0])),
                Effect::SetInputClass(c, f) => out.push((SET_INPUT_CLASS, CLIENT, vec![*c, *f])),
                Effect::Focus(None) => out.push((V_ACTIVE, BOX, vec![0, 0])),
                Effect::Focus(Some(_)) => out.push((V_ACTIVE, BOX, vec![BOX + object::OK, 0])),
                Effect::StoreMouseAndMove(x, y) => {
                    out.push((STORE_MOUSE, MANAGER, vec![]));
                    out.push((MOVE_MOUSE, MANAGER, vec![*x as u32, *y as u32]));
                }
                Effect::RestoreMouse => out.push((RESTORE_MOUSE, MANAGER, vec![])),
                Effect::ResetText => {
                    out.push((SET_ALIGNMENT, BOX + object::TEXT, vec![TEXT_ALIGNMENT]));
                    out.push((SET_FONT, BOX + object::TEXT, vec![0]));
                }
                Effect::ResetColours => {
                    out.push((SET_DEFAULT_COLOR, BOX + object::OK_TEXT, vec![0]));
                    out.push((SET_DEFAULT_COLOR, BOX + object::CANCEL_TEXT, vec![0]));
                    out.push((SET_COLOR, BOX + object::TEXT, vec![0]));
                }
                Effect::Unpause => out.push((SET_PAUSED, CLIENT, vec![0, 0, 0])),
                other => panic!("{other:?} is not one of the panel functions' effects"),
            }
        }
        out
    }

    /// The port's calls but the reads the model has as its inputs and the panel's own
    /// OnPanelAdded/OnPanelRemoved, with the pointer arguments (a CResRef, a colour) blanked to 0.
    fn port_calls(w: &Spy) -> Vec<(u32, u32, Vec<u32>)> {
        w.calls
            .iter()
            .filter(|c| ![GET_INPUT_CLASS, PAD_IN_USE, PANEL_ADDED, PANEL_REMOVED].contains(&c.0))
            .map(|c| {
                let mut args = c.2.clone();
                match c.0 {
                    SET_FILL | SET_FONT | SET_DEFAULT_COLOR | SET_COLOR => args.truncate(1),
                    _ => {}
                }
                if matches!(c.0, SET_FILL | SET_FONT | SET_DEFAULT_COLOR | SET_COLOR) {
                    args[0] = 0;
                }
                (c.0, c.1, args)
            })
            .collect()
    }

    /// virtual method over the game's object makes the calls `MessageBox::panel_added`'s effects stand for, in their order, and
    /// keeps the same input class to give back, for every flag word, input class, pad, datapad box and OK default.
    #[test]
    fn panel_on_added_matches_panel_added() {
        for c in cases() {
            let mut w = spy();
            set(&mut w, &c);
            object::panel_on_added(&mut w, BOX).unwrap();
            let mut b = MessageBox { flags: c.flags, datapad: c.datapad, ok_default: c.ok_default, ..MessageBox::default() };
            let rects = Rects { panel: (100, 50), ok: (10, 20, 41, 16), cancel: (60, 20, 40, 17) };
            let effects = b.panel_added(Client { input_class: c.class, controller: c.pad }, rects);
            assert_eq!(port_calls(&w), calls_of(&effects), "flags {:#x} class {} pad {} datapad {} ok {}", c.flags, c.class, c.pad, c.datapad, c.ok_default);
            assert_eq!(w.ri32(BOX + object::SAVED_CLASS).unwrap(), b.saved_input_class);
        }
    }

    /// virtual method over the game's object makes the calls `MessageBox::panel_removed`'s effects stand for, forgets the
    /// callback and the OK default, and lets the pause go once.
    #[test]
    fn panel_on_removed_matches_panel_removed() {
        for c in cases() {
            for (saved, paused) in [(-1i32, false), (0, true), (3, false), (i32::MIN, true)] {
                let mut w = spy();
                set(&mut w, &c);
                w.wi32(BOX + object::SAVED_CLASS, saved).unwrap();
                w.w32(BOX + object::PAUSED, u32::from(paused)).unwrap();
                for at in [object::FUNCTION, object::TARGET, object::ARGUMENT] {
                    w.w32(BOX + at, 0x55).unwrap();
                }
                object::panel_on_removed(&mut w, BOX).unwrap();
                let mut b = MessageBox { flags: c.flags, datapad: c.datapad, ok_default: c.ok_default, saved_input_class: saved, paused, function: 0x55, target: 0x55, argument: 0x55, ..MessageBox::default() };
                let effects = b.panel_removed();
                assert_eq!(port_calls(&w), calls_of(&effects), "saved {saved} paused {paused} datapad {}", c.datapad);
                for at in [object::FUNCTION, object::TARGET, object::ARGUMENT, object::OK_DEFAULT, object::PAUSED] {
                    assert_eq!(w.r32(BOX + at).unwrap(), 0, "+{at:#x}");
                }
                assert_eq!((b.function, b.target, b.argument, b.ok_default, b.paused), (0, 0, 0, false, false));
            }
        }
    }

    /// (no valid resref here: IsValid answers 0), virtual method and virtual method over the object
    /// against `shown`, `set_icon`, `take_buttons_away` and the answer's restore, for every flag word's low five bits and
    /// with every other bit set.
    #[test]
    fn the_buttons_and_the_icon_are_the_models() {
        for low in 0..32u32 {
            for high in [0u32, 0xffff_ffe0] {
                let flags = low | high;
                let visible = |w: &mut Spy, at: u32| w.r32(BOX + at + 0x48).unwrap() & 2 != 0;
                let mut w = spy();
                // Every other bit of the controls' flag words set: only bit 1 may change.
                for at in [object::OK, object::CANCEL, object::ICON] {
                    w.w32(BOX + at + 0x48, !2).unwrap();
                }
                w.w32(BOX + object::FLAGS, flags).unwrap();
                object::buttons(&mut w, BOX).unwrap();
                let s = MessageBox { flags, ..MessageBox::default() }.shown();
                assert_eq!((visible(&mut w, object::OK), visible(&mut w, object::CANCEL), visible(&mut w, object::ICON)), (s.ok, s.cancel, s.icon), "{flags:#x}");
                for at in [object::OK, object::CANCEL, object::ICON] {
                    assert_eq!(w.r32(BOX + at + 0x48).unwrap() | 2, !0);
                }
                let r = w.scratch(16).unwrap();
                object::icon(&mut w, BOX, r).unwrap();
                let mut m = MessageBox { flags, ..MessageBox::default() };
                let s = m.set_icon(false);
                assert_eq!(w.r32(BOX + object::FLAGS).unwrap(), m.flags);
                assert_eq!(visible(&mut w, object::ICON), s.icon);
                object::dialog_set_entry_text(&mut w, BOX).unwrap();
                m.take_buttons_away();
                assert_eq!(w.r32(BOX + object::FLAGS).unwrap(), m.flags);
                assert!(!visible(&mut w, object::OK) && !visible(&mut w, object::CANCEL));
                object::dialog_refresh_view(&mut w, BOX).unwrap();
                assert_eq!(w.r32(BOX + object::FLAGS).unwrap(), m.flags & !8);
                assert!(visible(&mut w, object::OK) && visible(&mut w, object::CANCEL));
                let strrefs: Vec<(u32, Vec<u32>)> = w.calls.iter().filter(|c| c.0 == SET_STR_REF).map(|c| (c.1, c.2.clone())).collect();
                assert_eq!(strrefs, [(BOX + object::OK_TEXT, vec![OK_STRREF]), (BOX + object::CANCEL_TEXT, vec![CANCEL_STRREF])]);
            }
        }
    }

    /// setToDestroy against messages_screen.rs' close_flags (the inlined copy with the flag 0) and with the flag 1.
    #[test]
    fn set_to_destroy_is_close_flags() {
        for flags in [0u32, 0x80, 0x100, 0x200, 0x280, 0x300, 0x380, 0xffff_ffff, 0xffff_fe7f] {
            let mut w = spy();
            w.w32(BOX + 0x48, flags).unwrap();
            object::set_to_destroy(&mut w, BOX, 0).unwrap();
            assert_eq!(w.r32(BOX + 0x48).unwrap(), crate::messages_screen::close_flags(flags), "{flags:#x}");
            w.w32(BOX + 0x48, flags).unwrap();
            object::set_to_destroy(&mut w, BOX, 3).unwrap();
            assert_eq!(w.r32(BOX + 0x48).unwrap(), crate::messages_screen::close_flags(flags) | 0x80, "{flags:#x} with the flag");
        }
    }

    #[test]
    fn the_setters_call_in_order() {
        let mut w = spy();
        object::recolour(&mut w, BOX, [1, 2, 3], [4, 5, 6]).unwrap();
        assert_eq!([w.r32(BORDER + 0x28).unwrap(), w.r32(BORDER + 0x30).unwrap(), w.r32(BOX + object::OK_COLOR + 4).unwrap(), w.r32(BOX + object::CANCEL_COLOR + 8).unwrap()], [1, 3, 2, 3]);
        let order: Vec<(u32, u32)> = w.calls.iter().map(|c| (c.0, c.1)).collect();
        assert_eq!(order, [(SET_DEFAULT_COLOR, BOX + object::OK_TEXT), (SET_DEFAULT_COLOR, BOX + object::CANCEL_TEXT), (SET_COLOR, BOX + object::TEXT)]);
        let t = w.calls[0].2[0];
        assert_eq!([w.r32(t).unwrap(), w.r32(t + 8).unwrap()], [4, 6]);
        let mut w = spy();
        w.w32(object::TLK_TABLE, 0x7777).unwrap();
        w.w32(BOX_VTABLE + 0x74, 0x0075_bd50).unwrap();
        w.answer = |_, f, args| if f == GET_SIMPLE_STRING { args[0] } else { 0 };
        object::dialog_set_reply_count(&mut w, BOX, 0x1d45f).unwrap();
        assert_eq!(w.calls[0].0, GET_SIMPLE_STRING);
        assert_eq!((w.calls[0].1, w.calls[0].2[1]), (0x7777, 0x1d45f));
        assert_eq!((w.calls[1].0, w.calls[1].1, w.calls[1].2.len()), (0x0075_bd50, BOX, 2), "the CExoString's two words by value");
        let mut w = spy();
        w.w32(object::TLK_TABLE, 0x7777).unwrap();
        object::panel_set_text_arg(&mut w, BOX, 0x5000).unwrap();
        let order: Vec<(u32, u32, Vec<u32>)> = w.calls.clone();
        assert_eq!(
            order,
            [(PARSE_STR, 0x7777, vec![0x5000]), (SET_TEXT, BOX + object::TEXT, vec![0x5000]), (SET_FONT_RENAME, BOX + object::TEXT, vec![]), (FIT, BOX, vec![]), (EXO_DTOR, 0x5000, vec![])]
        );
        let mut w = spy();
        object::panel_set_strref_arg(&mut w, BOX, 0x96df).unwrap();
        object::dialog_set_mode(&mut w, BOX, 0x62d).unwrap();
        assert_eq!(w.calls, [(SET_STR_REF, BOX + object::OK_TEXT, vec![0x96df]), (SET_STR_REF, BOX + object::CANCEL_TEXT, vec![0x62d])]);
    }
}
