/// `CSWGuiManager *` the one GUI manager (set by its constructor).
pub const MANAGER: u32 = 0x00a1_b49c;
/// The app manager: its +4 is the CClientExoApp, whose +4 is CClientExoAppInternal, whose
/// is the GUI manager (CClientExoApp::GetSWGuiManager), +4 the client options
/// (GetClientOptions) and the in-game GUI (GetInGameGui).
pub const APP_MANAGER: u32 = 0x00a1_b4a4;
/// The window's size in pixels (ints).
pub const SCREEN_WIDTH: u32 = 0x009f_42a4;
pub const SCREEN_HEIGHT: u32 = 0x009f_42a8;
/// The size the .gui files are laid out for: 800x600 (ints, never changed).
pub const DESIGN_WIDTH: u32 = 0x009f_4390;
pub const DESIGN_HEIGHT: u32 = 0x009f_4394;
/// How LoadControl anchors controls in a GUI wider than 4:3 (Aspyr's widescreen
/// HUD): 0 plain scaling, 1 to the nearer edge (bottom-centre controls stay centred), 2 to
/// the left, 4 centred. The HUD's constructor sets it around each group of controls.
pub const ANCHOR_MODE: u32 = 0x00a1_b9f0;
/// f32: the pulsing alpha for pulsing borders, images and text, and
/// its timer.
pub const PULSE_ALPHA: u32 = 0x009f_4548;
pub const PULSE_TIMER: u32 = 0x009f_4544;
pub const PULSE_UP: u32 = 0x00a1_ba38;
/// f32: the list boxes' arrow alpha, its timer and direction (u8).
pub const ARROW_ALPHA: u32 = 0x009f_45fc;
pub const ARROW_TIMER: u32 = 0x009f_4600;
pub const ARROW_UP: u32 = 0x00a1_ba48;
/// Vector: the disabled text colour; the highlighted text colour.
pub const DISABLED_COLOR: u32 = 0x00a1_ba20;
pub const HIGHLIGHT_COLOR: u32 = 0x00a7_fdac;
/// The CClientExoApp (`this` of GetSWGuiManager, GetClientOptions, GetInGameGui).
pub fn client_app(w: &mut dyn crate::world::World) -> crate::world::Res<u32> {
    use crate::world::Mem;
    let m = w.r32(APP_MANAGER)?;
    if m == 0 {
        return Ok(0);
    }
    w.r32(m + 4)
}

/// `CTlkTable *`, and the BYTE Fetch is passed.
pub const TLK_TABLE: u32 = 0x00a1_b4b0;
pub const TLK_FETCH_FLAG: u32 = 0x0099_c4a2;

// --- The game's functions the GUI code calls (not GUI code itself) ----------------------------

pub const OPERATOR_NEW: u32 = 0x0091_9723;
pub const OPERATOR_DELETE: u32 = 0x0091_96fd;
pub const PTR_LIST_ADD: u32 = 0x0083_ea60;
pub const PTR_LIST_DEL_INDEX: u32 = 0x0049_b840;
pub const EVENT_LIST_ADD: u32 = 0x008a_5fb0;
pub const EVENT_LIST_DELETE_AT: u32 = 0x007a_1940;
/// CExoSoundSource::Play.
pub const SOUND_PLAY: u32 = 0x0070_ad50;
/// CTlkTable::Fetch.
pub const TLK_FETCH: u32 = 0x0071_df90;
/// NewCAurGUIString: the renderer's
/// text object.
pub const NEW_GUI_STRING: u32 = 0x0047_ec30;
pub const NEW_GUI_IMAGE: u32 = 0x0047_eb60;
/// AurMakeCurrent: makes the GL context current.
pub const AUR_MAKE_CURRENT: u32 = 0x0047_8a20;

/// CAurGUIImageInternal's dispatch table slots.
pub mod gui_image {
    pub const DELETE: u32 = 0x04;
    pub const GET_HEIGHT: u32 = 0x0c;
    pub const GET_WIDTH: u32 = 0x10;
    /// `Draw(int x, int y, int w, int h, int flip, float angle, Vector *colour, float alpha)`.
    pub const DRAW: u32 = 0x18;
    /// `DrawBuffered(int x, int y, int w, int h, int flip, float angle, Vector *colour, float
    /// alpha)`: the border's corner and edge pieces.
    pub const DRAW_BUFFERED: u32 = 0x24;
}

/// CAurGUIStringInternal's dispatch table slots.
pub mod gui_string {
    pub const DELETE: u32 = 0x04;
    pub const SET_COLOR: u32 = 0x0c;
    pub const SET_STRING: u32 = 0x18;
    pub const SET_ALIGNMENT: u32 = 0x1c;
    pub const SET_FONT: u32 = 0x44;
    pub const FONT_HEIGHT: u32 = 0x48;
    /// `WrapStrings(int width)` (-1: the bounding rectangle's).
    pub const WRAP: u32 = 0x4c;
    /// `GetIdealPixelHeight(int width)`.
    pub const IDEAL_HEIGHT: u32 = 0x50;
    pub const SET_POSITION: u32 = 0x64;
    pub const SET_SIZE: u32 = 0x74;
    /// `Draw(float alpha)`.
    pub const DRAW: u32 = 0x7c;
}
