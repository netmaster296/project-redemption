//! Field offsets of the GUI framework's classes (from their constructors, loaders and users in
//! the game; has the whole map). All offsets are from the object's start.

/// CSWGuiObject (0x14): the base of panels, controls and drawables.
pub mod object {
    pub const VTABLE: u32 = 0x00;
    pub const EXTENT: u32 = 0x04;
}

/// CSWGuiManager.
pub mod manager {
    pub const MOUSE_X: u32 = 0x00;
    pub const MOUSE_Y: u32 = 0x04;
    /// The control under the mouse.
    pub const HOVER: u32 = 0x08;
    /// Which button captured the mouse (1 left, 4 right), and the control that did.
    pub const CAPTURE_KIND: u32 = 0x0c;
    pub const CAPTURE: u32 = 0x10;
    pub const LAST_HOVER: u32 = 0x14;
    /// The edit box with keyboard focus.
    pub const EDIT_FOCUS: u32 = 0x18;
    /// Bit 0: the left button is down; bit 2: the cursor model's "center" animation; bit 3: a
    /// tooltip is up.
    pub const FLAGS: u32 = 0x1c;
    pub const MOUSE_SCENE: u32 = 0x20;
    pub const MOUSE_MODEL: u32 = 0x24;
    pub const CURSOR: u32 = 0x38;
    pub const TOOLTIP_PANEL: u32 = 0x3c;
    pub const TOOLTIP_OWNER: u32 = 0x40;
    /// Seconds the mouse has rested (f32; -1 while tooltips are held off), and how long until
    /// a tooltip shows (the client option).
    pub const TOOLTIP_TIMER: u32 = 0x44;
    pub const TOOLTIP_DELAY: u32 = 0x48;
    pub const TOOLTIP_DISABLED: u32 = 0x4c;
    pub const TOOLTIP_CONTROL: u32 = 0x50;
    /// A control drawn at the mouse: the drag icon.
    pub const DRAGGED: u32 = 0x54;
    pub const STORED_X: u32 = 0x58;
    pub const STORED_Y: u32 = 0x5c;
    /// Low-resolution timer of the last direction key, and the last input event.
    pub const LAST_KEY_TIME: u32 = 0x64;
    pub const LAST_EVENT: u32 = 0x68;
    /// The GUI's size in pixels (i16 each).
    pub const WIDTH: u32 = 0x6c;
    pub const HEIGHT: u32 = 0x6e;
    /// How many full-screen panels are in the list (u8).
    pub const FULL_SCREEN_COUNT: u32 = 0x70;
    /// The last direction key (u8).
    pub const LAST_DIRECTION: u32 = 0x72;
    pub const SAFE_PANEL: u32 = 0x80;
    pub const SAFE_LABEL: u32 = 0x84;
    /// CExoArrayList<CSWGuiPanel*>: every panel up, back to front.
    pub const PANELS: u32 = 0x88;
    /// CExoArrayList<CSWGuiPanel*>: the modal stack, top last.
    pub const MODAL: u32 = 0x94;
    pub const SOUNDS: u32 = 0xa0;
    pub const SOUND_COUNT: u32 = 0xa4;
}

/// CSWGuiPanel (0x68), the base of every screen.
pub mod panel {
    pub const EXTENT: u32 = 0x04;
    /// 1 from the constructor; controls' fonts are reset only while it's set.
    pub const FONTS: u32 = 0x18;
    pub const MANAGER: u32 = 0x1c;
    pub const ACTIVE: u32 = 0x20;
    /// CExoArrayList<CSWGuiControl*> (data, count, capacity), indexed by control ID.
    pub const CONTROLS: u32 = 0x24;
    pub const CONTROL_COUNT: u32 = 0x28;
    /// The .gui's CResGFF while the layout is open, and its CONTROLS list (a CResList).
    pub const GFF: u32 = 0x30;
    pub const CONTROL_LIST: u32 = 0x34;
    pub const FLAGS: u32 = 0x48;
    /// u8: which resolution suffix virtual method appends.
    pub const SUFFIX: u32 = 0x4c;
    pub const ALPHA: u32 = 0x50;
    pub const COLOR: u32 = 0x54;
    /// CSWGuiBorder* (the background).
    pub const BORDER: u32 = 0x60;
    /// u8: the sound AddPanel plays.
    pub const SOUND: u32 = 0x64;
    pub const SIZE: u32 = 0x68;

    /// Positions are already in GUI pixels (set when the layout is loaded or centered). Without
    /// it, mouse positions are shifted by half of (GUI size - 640x480).
    pub const SCALED: u32 = 0x01;
    pub const LAYOUT_OPEN: u32 = 0x02;
    pub const VISIBLE: u32 = 0x04;
    /// Covers everything behind it (AddPanel's flag 2): panels behind aren't drawn, and it gets
    /// no centring offsets.
    pub const FULL_SCREEN: u32 = 0x08;
    /// Centred in a GUI wider (0x10) or taller (0x20) than 640x480.
    pub const CENTER_X: u32 = 0x10;
    pub const CENTER_Y: u32 = 0x20;
    /// Drawn this frame (DetermineNeedToDraw).
    pub const DRAWN: u32 = 0x40;
    /// Not removed by CSWGuiManager::Update even when marked for removal.
    pub const PINNED: u32 = 0x80;
    /// Bits 8-9: marked for removal (1) or removal and deletion (2).
    pub const REMOVE_SHIFT: u32 = 8;
}

/// CSWGuiControl (0x60).
pub mod control {
    pub const EXTENT: u32 = 0x04;
    pub const PARENT_CONTROL: u32 = 0x18;
    /// CExoArrayList<CSWGuiControl*>.
    pub const CHILDREN: u32 = 0x1c;
    pub const TOOLTIP_STRREF: u32 = 0x28;
    pub const TOOLTIP_TEXT: u32 = 0x2c;
    pub const TOOLTIP_KEY: u32 = 0x34;
    /// The panel (or list box) holding it.
    pub const PARENT: u32 = 0x38;
    /// CExoArrayList<CSWGuiControlEvent> { CSWGuiObject *target; handler; DWORD event }.
    pub const EVENTS: u32 = 0x3c;
    pub const FLAGS: u32 = 0x48;
    pub const LAST_EVENT: u32 = 0x4c;
    pub const LAST_EVENT_ARG: u32 = 0x50;
    pub const ID: u32 = 0x54;
    /// u8 sound indices (guisounds.2da): clicked, and hovered/activated.
    pub const CLICK_SOUND: u32 = 0x58;
    pub const HOVER_SOUND: u32 = 0x59;
    pub const CUSTOM: u32 = 0x5c;
    pub const SIZE: u32 = 0x60;

    /// Highlighted (the mouse is on it or it has focus).
    pub const ACTIVE: u32 = 0x01;
    /// Shown and hit-testable.
    pub const VISIBLE: u32 = 0x02;
    /// Takes the highlight on its own (navigables, edit boxes); labels and progress bars don't.
    pub const HIGHLIGHTS: u32 = 0x04;
    pub const ENABLED: u32 = 0x08;
    /// Invisible to the mouse.
    pub const MOUSE_TRANSPARENT: u32 = 0x20;
    pub const TOOLTIP_SHOWN: u32 = 0x40;
}

/// CSWGuiNavigable (0x70): a control the direction keys move between. The four targets are
/// control IDs from the .gui's MOVETO until StopLoadFromLayout turns them into pointers.
pub mod navigable {
    pub const MOVE: u32 = 0x60;
    pub const UP: u32 = 0x60;
    pub const LEFT: u32 = 0x64;
    pub const DOWN: u32 = 0x68;
    pub const RIGHT: u32 = 0x6c;
    pub const SIZE: u32 = 0x70;
}

/// CSWGuiBorder (0x78): a frame of corner and edge images around a fill image.
pub mod border {
    pub const EXTENT: u32 = 0x04;
    /// CSWGuiBorderParams (0x58).
    pub const PARAMS: u32 = 0x14;
    pub const DIMENSION: u32 = 0x14;
    pub const INNER_OFFSET: u32 = 0x18;
    pub const INNER_OFFSET_Y: u32 = 0x1c;
    /// f32: the fill image's rotation (draw style 2).
    pub const FILL_ANGLE: u32 = 0x20;
    pub const ALPHA: u32 = 0x24;
    pub const COLOR: u32 = 0x28;
    /// Bits 0-1 fill style (0 centred tiles, 1 one tile centred, 2 stretched); bit 2 pulsing;
    /// bit 3 the frame pulses, bit 4 the fill does.
    pub const FLAGS: u32 = 0x34;
    pub const CORNER: u32 = 0x38;
    pub const EDGE: u32 = 0x48;
    pub const FILL: u32 = 0x58;
    /// The border the params belong to (images are only made once it's set).
    pub const OWNER: u32 = 0x68;
    /// CAurGUIImage* (null without a valid name).
    pub const CORNER_IMAGE: u32 = 0x6c;
    pub const EDGE_IMAGE: u32 = 0x70;
    pub const FILL_IMAGE: u32 = 0x74;
    pub const SIZE: u32 = 0x78;
    /// CSWGuiBorderParams field offsets (the struct is at internal field).
    pub const P_CORNER: u32 = 0x24;
    pub const P_EDGE: u32 = 0x34;
    pub const P_FILL: u32 = 0x44;
    pub const P_OWNER: u32 = 0x54;
}

/// CSWGuiImage (0x54).
pub mod image {
    pub const EXTENT: u32 = 0x04;
    /// Where the image is drawn within the extent (its alignment).
    pub const DRAW_EXTENT: u32 = 0x14;
    /// CAurGUIImage*.
    pub const GUI_IMAGE: u32 = 0x24;
    /// CSWGuiImageParams (0x2c).
    pub const PARAMS: u32 = 0x28;
    pub const RESREF: u32 = 0x28;
    pub const ANGLE: u32 = 0x38;
    pub const ALPHA: u32 = 0x3c;
    pub const COLOR: u32 = 0x40;
    /// Bit 0 pulsing, bit 1 draw style (1: the image's own size), bits 2-5 flip style, bits
    /// 6-11 alignment (1/2/4 left/centre/right, 8/16/32 top/middle/bottom).
    pub const FLAGS: u32 = 0x4c;
    pub const OWNER: u32 = 0x50;
    pub const SIZE: u32 = 0x54;
}

/// CSWGuiText (0x70).
pub mod text {
    pub const EXTENT: u32 = 0x04;
    /// CAurGUIString* (CAurGUIStringInternal).
    pub const GUI_STRING: u32 = 0x14;
    /// CSWGuiTextParams (0x54).
    pub const PARAMS: u32 = 0x18;
    /// CExoString.
    pub const TEXT: u32 = 0x18;
    pub const STRREF: u32 = 0x20;
    pub const FONT: u32 = 0x24;
    pub const COLOR: u32 = 0x34;
    pub const ALPHA: u32 = 0x40;
    pub const DEFAULT_COLOR: u32 = 0x44;
    /// Bits 0-5 alignment, bit 6 pulsing.
    pub const FLAGS: u32 = 0x50;
    /// char[20]: the font as the .gui names it (the font in use is this plus a size letter).
    pub const BASE_FONT: u32 = 0x54;
    pub const OWNER: u32 = 0x68;
    pub const MAX_LENGTH: u32 = 0x6c;
    pub const SIZE: u32 = 0x70;
    /// CSWGuiTextParams field offsets (the struct is at internal field).
    pub const P_STRREF: u32 = 0x08;
    pub const P_FONT: u32 = 0x0c;
    pub const P_COLOR: u32 = 0x1c;
    pub const P_ALPHA: u32 = 0x28;
    pub const P_DEFAULT_COLOR: u32 = 0x2c;
    pub const P_FLAGS: u32 = 0x38;
    pub const P_BASE_FONT: u32 = 0x3c;
    pub const P_OWNER: u32 = 0x50;
}

/// CSWGuiEditText (0x80): a CSWGuiText with the typed value.
pub mod edit_text {
    pub const MAX_CHARS: u32 = 0x70;
    /// Bit 0: shown with a cursor (the value formatted through "%s_").
    pub const FLAGS: u32 = 0x74;
    pub const VALUE: u32 = 0x78;
    pub const SIZE: u32 = 0x80;
}

/// CSWGuiLabel (0x148), and CSWGuiLabelHilight (0x1c0) after it.
pub mod label {
    pub const BORDER: u32 = 0x60;
    pub const TEXT: u32 = 0xd8;
    pub const SIZE: u32 = 0x148;
    pub const HILIGHT: u32 = 0x148;
    pub const HILIGHT_SIZE: u32 = 0x1c0;
}

/// CSWGuiButton (0x1d0), and CSWGuiButtonToggle (0x2c8) after it.
pub mod button {
    pub const BORDER: u32 = 0x70;
    pub const HILIGHT: u32 = 0xe8;
    pub const TEXT: u32 = 0x160;
    pub const SIZE: u32 = 0x1d0;
    /// The event that toggles it (0x27).
    pub const TOGGLE_EVENT: u32 = 0x1d0;
    /// Bit 0: selected.
    pub const TOGGLE_FLAGS: u32 = 0x1d4;
    pub const SELECTED: u32 = 0x1d8;
    pub const HILIGHT_SELECTED: u32 = 0x250;
    pub const TOGGLE_SIZE: u32 = 0x2c8;
}

/// CSWGuiSlider (0x1c4).
pub mod slider {
    /// The part the left button went down on.
    pub const PART: u32 = 0x70;
    pub const MAX: u32 = 0x74;
    pub const CUR: u32 = 0x78;
    /// u8: the sound index played when the value changes (1).
    pub const SOUND: u32 = 0x7c;
    pub const BORDER: u32 = 0x80;
    pub const HILIGHT: u32 = 0xf8;
    pub const THUMB: u32 = 0x170;
    pub const SIZE: u32 = 0x1c4;
}

/// CSWGuiProgressBar (0x15c), and CSWGuiProgressBarReveal (0x16c) after it.
pub mod progress {
    pub const MAX: u32 = 0x60;
    pub const CUR: u32 = 0x64;
    /// Bit 0: fills from the left (or bottom).
    pub const FLAGS: u32 = 0x68;
    pub const BORDER: u32 = 0x6c;
    pub const PROGRESS: u32 = 0xe4;
    pub const SIZE: u32 = 0x15c;
    pub const REVEAL: u32 = 0x15c;
}

/// CSWGuiScrollBar (0x190).
pub mod scrollbar {
    pub const MAX: u32 = 0x60;
    pub const CUR: u32 = 0x64;
    pub const VISIBLE: u32 = 0x68;
    /// Bit 0 draw mode (arrows only, when they can scroll); bit 1 the last position shows the
    /// last item at the top (setMaxValue's flag).
    pub const FLAGS: u32 = 0x6c;
    pub const BORDER: u32 = 0x70;
    pub const THUMB: u32 = 0xe8;
    /// The arrow image ("DIR"), drawn at both ends.
    pub const DIR: u32 = 0x13c;
    pub const SIZE: u32 = 0x190;
}

/// CSWGuiListBox (0x2f0).
pub mod listbox {
    /// The item the left button went down on (-1).
    pub const PRESSED: u32 = 0x70;
    /// The scroll bar part it went down on (HitCheckScrollbar).
    pub const BAR_PART: u32 = 0x74;
    pub const DRAG_X: u32 = 0x78;
    pub const DRAG_Y: u32 = 0x7c;
    pub const DRAG_VALUE: u32 = 0x80;
    /// HitCheckMouseLocal's mouse position in the item area.
    pub const LOCAL_X: u32 = 0x84;
    pub const LOCAL_Y: u32 = 0x88;
    /// The event repeated while an arrow or the track is held, and its timer (f32).
    pub const REPEAT_EVENT: u32 = 0x8c;
    pub const REPEAT_TIMER: u32 = 0x90;
    pub const BORDER: u32 = 0x94;
    pub const SCROLLBAR: u32 = 0x10c;
    /// The border's inner extent: the item area.
    pub const INNER: u32 = 0x29c;
    pub const INNER_WIDTH: u32 = 0x2a4;
    pub const INNER_HEIGHT: u32 = 0x2a8;
    /// CExoArrayList<CSWGuiControl*>, and CExoArrayList<CSWGuiExtent> of their extents when
    /// added.
    pub const ITEMS: u32 = 0x2ac;
    pub const ITEM_COUNT: u32 = 0x2b0;
    pub const ITEM_EXTENTS: u32 = 0x2b8;
    pub const ITEM_HEIGHT: u32 = 0x2c4;
    /// f32: the item area's height in text lines (one tall text item).
    pub const LINES: u32 = 0x2c8;
    pub const FLAGS: u32 = 0x2cc;
    /// u8 pixels between items; u8 sound index (0xff none).
    pub const PADDING: u32 = 0x2d0;
    pub const SOUND: u32 = 0x2d1;
    /// i16s: the text line at the top (one tall text item), how many items fit, the selected
    /// item (-1), the first and last shown.
    pub const LINE: u32 = 0x2d2;
    pub const VISIBLE: u32 = 0x2d4;
    pub const SELECTED: u32 = 0x2d6;
    pub const TOP: u32 = 0x2d8;
    pub const BOTTOM: u32 = 0x2da;
    /// The PROTOITEM control the screen copies items from.
    pub const PROTO: u32 = 0x2dc;
    pub const COLOR: u32 = 0x2e0;
    pub const TOOLTIP_ITEM: u32 = 0x2ec;
    pub const SIZE: u32 = 0x2f0;

    /// FLAGS bits.
    pub const SELECT_ON_LEFT_CLICK: u32 = 0x01;
    pub const OWNS_ITEMS: u32 = 0x02;
    pub const RESTORE_EXTENTS: u32 = 0x04;
    pub const REMEASURE: u32 = 0x08;
    pub const SCROLLBAR_LEFT: u32 = 0x10;
    pub const DRAW_SCROLLBAR: u32 = 0x20;
    pub const LOOPING: u32 = 0x40;
    /// OrganizeUnequal: laid out from the top item (else from the bottom one).
    pub const FROM_TOP: u32 = 0x80;
    pub const UNEQUAL: u32 = 0x100;
    /// Scrolls without a selection.
    pub const NO_SELECTION: u32 = 0x200;
    pub const CLIP_PARTIAL: u32 = 0x400;
    pub const PULSE_ARROWS: u32 = 0x800;
    pub const KEEP_SELECTED_SHOWN: u32 = 0x1000;
    /// Bits 13-16: PROTOITEM's CONTROLTYPE.
    pub const PROTO_TYPE_SHIFT: u32 = 13;
}

/// CSWGuiEditbox (0x168).
pub mod editbox {
    pub const BORDER: u32 = 0x70;
    pub const TEXT: u32 = 0xe8;
    pub const SIZE: u32 = 0x168;
}
