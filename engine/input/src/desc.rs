#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    /// CExoInputEventDesc: kinds 0, 1, 2 and 5.
    Plain,
    /// CExoInputEventDescDetailed: kind 3 (an axis), and a plain one once SetEventScale gave it a scale.
    Detailed,
    /// CExoInputeventDesc2ButtonAxis: kind 4 (an axis of two keys).
    TwoControl,
}

/// The kinds: what GetEvents does with a device record and PollInput with the value.
pub mod kind {
    pub const BUTTON_0: u32 = 0;
    /// A button that repeats (SetEventRepeatable accepts only this kind) and that the pad's axes drive
    /// as a threshold (GetEvents' case 1).
    pub const BUTTON: u32 = 1;
    pub const BUTTON_2: u32 = 2;
    /// An axis read as a running total (the mouse's x and y).
    pub const AXIS: u32 = 3;
    /// An axis of two controls.
    pub const TWO_CONTROL: u32 = 4;
    pub const BUTTON_5: u32 = 5;
}

/// The device number "any device": the description goes to the class' own list.
pub const ANY_DEVICE: i32 = -1;

#[derive(Clone, Debug, PartialEq)]
pub struct EventDesc {
    pub variant: Variant,
    /// +4: the current value (a key's 0x80 / 0, a mouse button's 1 / 0 / -1, an axis' reading).
    pub value: i32,
    /// +8: how many classes AddEvent put it in.
    pub added: i32,
    pub blocked_ms: u32,
    /// : the event number.
    pub event: u32,
    /// : the kind ([`kind`]).
    pub kind: u32,
    /// : the device (0 keyboard, 1 mouse, 2 and up the pads; -1 any).
    pub device: i32,
    /// : the logical control ([`crate::bindings`]).
    pub control: u32,
    /// (detailed): SetEventScale has set the scale and exponent.
    pub has_scale: bool,
    /// (detailed): the running total of a kind 3 axis, or a kind 4 axis' first control's reading.
    pub accum: i32,
    /// (detailed): the scale (ScaleMag).
    pub scale: f32,
    /// (detailed): the exponent (ScaleExp).
    pub power: f32,
    /// (two controls): the second control.
    pub control2: u32,
    /// (two controls): the second control's reading.
    pub value2: i32,
}

impl EventDesc {
    /// The base class' fields as sets them (all the rest zero).
    pub fn plain(event: u32, kind: u32, device: i32, control: u32) -> EventDesc {
        EventDesc {
            variant: Variant::Plain,
            value: 0,
            added: 0,
            blocked_ms: 0,
            event,
            kind,
            device,
            control,
            has_scale: false,
            accum: 0,
            scale: 0.0,
            power: 0.0,
            control2: 0,
            value2: 0,
        }
    }

    /// CExoInputEventDescDetailed's constructor: scale and exponent 1.0, no total.
    pub fn detailed(event: u32, kind: u32, device: i32, control: u32) -> EventDesc {
        EventDesc { variant: Variant::Detailed, scale: 1.0, power: 1.0, ..EventDesc::plain(event, kind, device, control) }
    }

    pub fn two_control(event: u32, kind: u32, device: i32, control: u32, control2: u32) -> EventDesc {
        EventDesc { variant: Variant::TwoControl, control2, ..EventDesc::detailed(event, kind, device, control) }
    }

    /// CExoInputEventDesc::CExoInputEventDesc(const &): the seven fields the base class has
    /// as a plain description (SetEventScale makes the detailed one from it).
    pub fn copy_base(&self) -> EventDesc {
        EventDesc {
            variant: Variant::Plain,
            value: self.value,
            added: self.added,
            blocked_ms: self.blocked_ms,
            event: self.event,
            kind: self.kind,
            device: self.device,
            control: self.control,
            ..EventDesc::plain(0, 0, 0, 0)
        }
    }

    /// Virtual slot 0.
    pub fn is_detailed(&self) -> bool {
        self.variant != Variant::Plain
    }

    /// Virtual slot 1.
    pub fn is_two_control(&self) -> bool {
        self.variant == Variant::TwoControl
    }
}
