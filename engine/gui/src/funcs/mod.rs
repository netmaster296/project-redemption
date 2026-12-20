pub mod aurdraw;
pub mod aurstring;
pub mod chrome;
pub mod controls;
pub mod core;
pub mod dispatch;
pub mod draw;
pub mod fontinfo;
pub mod lists;
pub mod manager;
pub mod panel;
pub mod slots;

use crate::overlay::{Model, Models};
use crate::world::Conv;

/// An argument (0 when the caller passed fewer).
pub fn a(args: &[u32], i: usize) -> u32 {
    args.get(i).copied().unwrap_or(0)
}

/// One function: where it is, how it's called, Rust's model of it.
pub struct Func {
    pub address: u32,
    pub name: &'static str,
    pub conv: Conv,
    pub args: u8,
    pub run: Model,
    /// Whether return value means something to the callers.
    pub returns: bool,
    pub hooked: bool,
}

#[allow(clippy::too_many_arguments)]
const fn f(address: u32, name: &'static str, conv: Conv, args: u8, run: Model, returns: bool, hooked: bool) -> Func {
    Func { address, name, conv, args, run, returns, hooked }
}

/// The table, in the order of the map in.
pub static FUNCS: &[Func] = &[
    f(0x0040e2c0, "::Load (EXTENT)", Conv::This, 2, core::extent_load, false, true),
    f(0x0040e360, "CSWGuiExtent::Intersection", Conv::Cdecl, 3, core::intersection, true, true),
    f(0x0040e480, "(extent union)", Conv::Cdecl, 3, core::union, true, true),
    f(0x004185d0, "CSWGuiControl::SetActive", Conv::This, 1, core::control_set_active, false, true),
    f(0x00414b70, "SetExtent (CSWGuiControl, CSWGuiBorder)", Conv::This, 1, core::set_rect, false, true),
    f(0x00414ba0, "GetProperty0x10 (height)", Conv::This, 0, core::get_height, true, true),
    f(0x00418d20, "CSWGuiControl::HitCheckMouse", Conv::This, 2, core::control_hit, true, true),
    f(0x00418f20, "CSWGuiControl::Load", Conv::This, 2, core::control_load, false, true),
    f(0x00418da0, "CSWGuiControl::Load (named struct)", Conv::This, 4, core::control_load_named, false, true),
    f(0x00418df0, "(load by TAG)", Conv::This, 4, core::control_load_tagged, false, true),
    f(0x00418af0, "CSWGuiControl::AddEvent", Conv::This, 3, core::control_add_event, false, true),
    f(0x00418bb0, "(get event)", Conv::This, 3, core::control_get_event, true, true),
    f(0x00418c50, "CSWGuiControl::HandleInputEvent", Conv::This, 2, core::control_handle_input, false, true),
    f(0x00418fe0, "CSWGuiControl::HandleFocusChange", Conv::This, 1, core::control_focus_change, false, true),
    f(0x00419060, "CSWGuiControl::HandleMouseOver", Conv::This, 1, core::control_mouse_over, false, true),
    f(0x004190a0, "CSWGuiControl::GetIsSelectable", Conv::This, 0, core::control_is_selectable, true, true),
    f(0x00419130, "CSWGuiControl::HandleLMouseDown", Conv::This, 0, core::control_lmouse_down, false, true),
    f(0x00419240, "CSWGuiControl::HandleRMouseDown", Conv::This, 0, core::control_rmouse_down, false, true),
    f(0x00419190, "CSWGuiControl::HandleLMouseUp", Conv::This, 0, core::control_lmouse_up, false, true),
    f(0x004192a0, "CSWGuiControl::HandleRMouseUp", Conv::This, 0, core::control_rmouse_up, false, true),
    f(0x00419330, "CSWGuiControl::AddChildControl", Conv::This, 1, core::control_add_child, false, true),
    f(0x00419350, "CSWGuiControl::GetIsChild", Conv::This, 1, core::control_is_child, true, true),
    f(0x004193a0, "CSWGuiControl::GetSelectableParent", Conv::This, 0, core::control_selectable_parent, true, true),
    f(0x004193f0, "CSWGuiControl::SetEnabled", Conv::This, 1, core::control_set_enabled, false, true),
    f(0x00419710, "CSWGuiControl remove tooltip", Conv::This, 0, core::control_remove_tooltip, false, true),
    f(0x004186f0, "(navigation target set)", Conv::This, 2, core::nav_set, false, true),
    f(0x00418720, "(navigation target)", Conv::This, 1, core::nav_get, true, true),
    f(0x00418750, "CSWGuiNavigable::HandleMouseOver", Conv::This, 1, core::nav_mouse_over, false, true),
    f(0x004187b0, "CSWGuiNavigable::HandleInputEvent", Conv::This, 2, core::nav_handle_input, false, true),
    f(0x004188e0, "CSWGuiNavigable::Load", Conv::This, 2, core::nav_load, false, true),
    f(0x0040e7b0, "CSWGuiPanel::GetActiveControl (virtual method)", Conv::This, 0, core::panel_active, true, true),
    f(0x0040e7e0, "CSWGuiPanel::OnAButtonPressed (virtual method)", Conv::This, 1, core::panel_button_a, false, true),
    f(0x008878d0, "CSWGuiPanel::OnBButtonPressed (virtual method)", Conv::This, 1, core::panel_button_b, false, true),
    f(0x0040e800, "CSWGuiPanel::OnXButtonPressed (virtual method)", Conv::This, 1, core::panel_button_x, false, true),
    f(0x0040e820, "CSWGuiPanel::OnYButtonPressed (virtual method)", Conv::This, 1, core::panel_button_y, false, true),
    f(0x0040e840, "CSWGuiPanel::OnBlackButtonPressed (virtual method)", Conv::This, 1, core::panel_button_black, false, true),
    f(0x0040eaa0, "CSWGuiPanel::HandleInputEvent", Conv::This, 2, core::panel_handle_input, false, true),
    f(0x00410020, "CSWGuiPanel::GetExtentAccountingForPanelOffset", Conv::This, 1, core::panel_offset_extent, false, true),
    f(0x0040eae0, "CSWGuiPanel::HitCheckMouse (virtual method)", Conv::This, 2, core::panel_hit, true, true),
    f(0x0040fed0, "CSWGuiPanel::GetLocalMouseCoords", Conv::This, 2, core::panel_local_mouse, false, true),
    f(0x0040fea0, "CSWGuiPanel::GetControl", Conv::This, 1, core::panel_get_control, true, true),
    f(0x0040fd80, "CSWGuiPanel::AddControl", Conv::This, 1, core::panel_add_control, false, true),
    f(0x0040fdc0, "(control to front)", Conv::This, 1, core::panel_control_to_front, false, true),
    f(0x0040fe10, "(control to back)", Conv::This, 1, core::panel_control_to_back, false, true),
    f(0x0040fe60, "CSWGuiPanel::SetVisible", Conv::This, 1, core::panel_set_visible, false, true),
    f(0x0040ffb0, "CSWGuiPanel::ResetFont (virtual method)", Conv::This, 0, core::panel_reset_fonts, false, true),
    f(0x0040fb70, "(navigation IDs to controls)", Conv::This, 0, core::panel_resolve_moves, false, true),
    f(0x004142e0, "CExoArrayList<int>::indexOf", Conv::This, 1, core::list_index_of, true, true),
    f(0x00414280, "CExoArrayList<pointer>::Insert", Conv::This, 2, core::list_insert, false, true),
    f(0x00421720, "(CExoArrayList<CSWGuiExtent>::Add)", Conv::This, 4, core::extent_list_add, false, true),
    f(0x004217a0, "CExoArrayList<CSWGuiExtent>::Allocate", Conv::This, 1, core::extent_list_allocate, false, true),
    f(0x00410830, "CSWGuiManager::GetPosInModalStack", Conv::This, 1, core::manager_modal_pos, true, true),
    f(0x00410890, "CSWGuiManager::GetPosInPanelList", Conv::This, 1, core::manager_panel_pos, true, true),
    f(0x00410800, "CSWGuiManager::IsPanelAdded", Conv::This, 1, core::manager_has_panel, true, true),
    f(0x00411030, "CSWGuiManager::HitCheckMouse", Conv::This, 5, core::manager_hit, true, true),
    f(0x00412c00, "CSWGuiManager::HandleMouseMove", Conv::This, 2, manager::manager_mouse_move, false, true),
    f(0x00412300, "(front panel)", Conv::This, 1, core::manager_is_front, true, true),
    f(0x004122a0, "CSWGuiManager::PlayGuiSound", Conv::This, 1, core::manager_play_sound, false, true),
    f(0x00413420, "CSWGuiManager::CaptureMouse", Conv::This, 2, core::manager_capture, false, true),
    f(0x00413460, "CSWGuiManager::ReleaseMouse", Conv::This, 1, core::manager_release, false, true),
    f(0x00411f30, "GetSafeMargin", Conv::This, 2, core::safe_margin, false, true),
    f(0x00414150, "CSWGuiManager::StoreCurrentMousePosition", Conv::This, 0, core::manager_store_mouse, false, true),
    f(0x0083ea60, "CExoArrayList<T*>::Add", Conv::This, 1, core::ptr_list_add, false, false),
    f(0x0049b840, "CExoArrayList<T*>::DelIndex", Conv::This, 1, core::ptr_list_del_index, false, false),
    f(0x008a5fb0, "CExoArrayList<CSWGuiControlEvent>::Add", Conv::This, 3, core::event_list_add, false, false),
    f(0x007a1940, "CExoArrayList<12 bytes>::deleteAt", Conv::This, 1, core::event_list_delete_at, false, false),
    f(0x004143d0, "CSWGuiBorderParams::CSWGuiBorderParams", Conv::This, 9, draw::border_params_ctor, true, true),
    f(0x004144f0, "CSWGuiBorderParams::operator=", Conv::This, 1, draw::border_params_assign, true, true),
    f(0x00414680, "CSWGuiBorderParams::SetCornerImage", Conv::This, 2, draw::border_set_corner, false, true),
    f(0x00414760, "CSWGuiBorderParams::SetEdgeImage", Conv::This, 2, draw::border_set_edge, false, true),
    f(0x00414840, "CSWGuiBorderParams::SetFillImage", Conv::This, 2, draw::border_set_fill, false, true),
    f(0x00414920, "CSWGuiBorderParams::SetBorder", Conv::This, 1, draw::border_params_set_border, false, true),
    f(0x00414980, "CSWGuiBorderParams::GetBorderDim", Conv::This, 0, draw::border_dim, true, true),
    f(0x004149f0, "CSWGuiBorderParams::SetPulsingAlpha", Conv::This, 3, draw::border_set_pulsing, false, true),
    f(0x00414a50, "CSWGuiBorder::CSWGuiBorder", Conv::This, 0, draw::border_ctor, true, true),
    f(0x00414c20, "CSWGuiBorder::Initialize", Conv::This, 2, draw::border_initialize, false, true),
    f(0x00414d80, "CSWGuiBorder::GetInnerExtent", Conv::This, 1, draw::border_inner, true, true),
    f(0x00415080, "CSWGuiBorder::Load", Conv::This, 3, draw::border_load, false, true),
    f(0x00415300, "CSWGuiBorder::Draw", Conv::This, 1, draw::border_draw, false, true),
    f(0x00415a60, "CSWGuiBorder::FillCenter", Conv::This, 6, draw::border_fill_center, false, true),
    f(0x00415d20, "CSWGuiBorder::FillTile", Conv::This, 6, draw::border_fill_tile, false, true),
    f(0x00415ea0, "CSWGuiImageParams::CSWGuiImageParams", Conv::This, 7, draw::image_params_ctor, true, true),
    f(0x00415f80, "CSWGuiImageParams::operator=", Conv::This, 1, draw::image_params_assign, true, true),
    f(0x00416090, "CSWGuiImageParams::SetImage", Conv::This, 2, draw::image_set_image, false, true),
    f(0x00416190, "CSWGuiImageParams::SetAlignment", Conv::This, 1, draw::image_set_alignment, false, true),
    f(0x004161e0, "CSWGuiImageParams::SetDrawStyle", Conv::This, 1, draw::image_set_draw_style, false, true),
    f(0x00416230, "CSWGuiImageParams::SetImageObject", Conv::This, 1, draw::image_set_object, false, true),
    f(0x00416290, "CSWGuiImage::CSWGuiImage", Conv::This, 0, draw::image_ctor, true, true),
    f(0x004163d0, "CSWGuiImage::Initialize", Conv::This, 2, draw::image_initialize, false, true),
    f(0x004164b0, "CSWGuiImage::GetImageExtent", Conv::This, 1, draw::image_extent, true, true),
    f(0x00416530, "CSWGuiImage::SetExtent", Conv::This, 1, draw::image_set_extent, false, true),
    f(0x00416720, "CSWGuiImage::Load", Conv::This, 3, draw::image_load, false, true),
    f(0x004168b0, "CSWGuiImage::Draw", Conv::This, 1, draw::image_draw, false, true),
    f(0x00416960, "CSWGuiTextParams::CSWGuiTextParams()", Conv::This, 0, draw::text_params_ctor, true, true),
    f(0x00416aa0, "CSWGuiTextParams::CSWGuiTextParams(...)", Conv::This, 5, draw::text_params_ctor_with, true, true),
    f(0x00416bd0, "CSWGuiTextParams::operator=", Conv::This, 1, draw::text_params_assign, true, true),
    f(0x00416cc0, "(set font)", Conv::This, 1, draw::text_set_font, false, true),
    f(0x00416d60, "(update font)", Conv::This, 0, draw::text_update_font, false, true),
    f(0x00416de0, "CSWGuiTextParams::SetBaseFont", Conv::This, 1, draw::text_set_base_font, false, true),
    f(0x00416e10, "CSWGuiTextParams::SetFontRename", Conv::This, 0, draw::text_set_font_rename, false, true),
    f(0x00416e30, "CSWGuiTextParams::SetText", Conv::This, 1, draw::text_set_text, false, true),
    f(0x00416ea0, "CSWGuiTextParams::SetStrRef", Conv::This, 1, draw::text_set_strref, false, true),
    f(0x00416fa0, "CSWGuiTextParams::SetAlignment", Conv::This, 1, draw::text_set_alignment, false, true),
    f(0x00417010, "CSWGuiTextParams::SetColor", Conv::This, 1, draw::text_set_color, false, true),
    f(0x00417070, "CSWGuiTextParams::SetTextObject", Conv::This, 1, draw::text_set_object, false, true),
    f(0x00417140, "CSWGuiTextParams::SetDefaultColor", Conv::This, 1, draw::text_set_default_color, false, true),
    f(0x00417180, "CSWGuiTextParams::RestoreDefaultColor", Conv::This, 0, draw::text_restore_color, false, true),
    f(0x004171a0, "CSWGuiText::CSWGuiText", Conv::This, 0, draw::text_ctor, true, true),
    f(0x00417340, "CSWGuiText::Initialize", Conv::This, 3, draw::text_initialize, false, true),
    f(0x00417480, "CSWGuiText::Load", Conv::This, 3, draw::text_load, false, true),
    f(0x00417720, "CSWGuiText::Draw", Conv::This, 1, draw::text_draw, false, true),
    f(0x00417780, "CSWGuiText::SetExtent", Conv::This, 1, draw::text_set_extent, false, true),
    f(0x00417800, "CSWGuiText::wrapText", Conv::This, 0, draw::text_wrap, false, true),
    f(0x00417840, "CSWGuiText::GetIdealHeight", Conv::This, 0, draw::text_ideal_height, true, true),
    f(0x004178b0, "(line height)", Conv::This, 0, draw::text_line_height, true, true),
    f(0x00417b30, "CSWGuiEditText::RemoveLastChar", Conv::This, 0, draw::edit_remove_last, false, true),
    f(0x00417c80, "CSWGuiEditText::AddNewChar", Conv::This, 1, draw::edit_add_char, false, true),
    f(0x00417dd0, "(edit text value)", Conv::This, 1, draw::edit_set_value, false, true),
    f(0x00417e80, "(edit text cursor)", Conv::This, 1, draw::edit_set_cursor, false, true),
    f(0x00418990, "CSWGuiControl::CSWGuiControl", Conv::This, 0, controls::control_ctor, true, true),
    f(0x00418570, "CSWGuiNavigable::CSWGuiNavigable", Conv::This, 0, controls::navigable_ctor, true, true),
    f(0x00419740, "CSWGuiLabel::CSWGuiLabel", Conv::This, 0, controls::label_ctor, true, true),
    f(0x0041a510, "CSWGuiButton::CSWGuiButton", Conv::This, 0, controls::button_ctor, true, true),
    f(0x0041a330, "CSWGuiButtonToggle::CSWGuiButtonToggle", Conv::This, 0, controls::toggle_ctor, true, true),
    f(0x0041ab60, "CSWGuiSlider::CSWGuiSlider", Conv::This, 0, controls::slider_ctor, true, true),
    f(0x0041b7f0, "CSWGuiProgressBar::CSWGuiProgressBar", Conv::This, 0, controls::progress_ctor, true, true),
    f(0x0041bfd0, "CSWGuiScrollBar::CSWGuiScrollBar", Conv::This, 0, controls::scrollbar_ctor, true, true),
    f(0x0041ce90, "CSWGuiListBox::CSWGuiListBox", Conv::This, 0, controls::listbox_ctor, true, true),
    f(0x00420fa0, "CSWGuiEditbox::CSWGuiEditbox", Conv::This, 0, controls::editbox_ctor, true, true),
    f(0x00417a30, "CSWGuiEditText::CSWGuiEditText", Conv::This, 0, controls::edit_text_ctor, true, true),
    f(0x004199a0, "CSWGuiLabel::SetExtent", Conv::This, 1, controls::label_set_extent, false, true),
    f(0x00419c80, "CSWGuiLabelHilight::SetExtent", Conv::This, 1, controls::label_hilight_set_extent, false, true),
    f(0x00419ed0, "CSWGuiButton::SetExtent", Conv::This, 1, controls::button_set_extent, false, true),
    f(0x0041a670, "CSWGuiButtonToggle::SetExtent", Conv::This, 1, controls::toggle_set_extent, false, true),
    f(0x00421290, "CSWGuiEditbox::SetExtent", Conv::This, 1, controls::editbox_set_extent, false, true),
    f(0x00420f50, "CSWGui3DSceneView::SetExtent", Conv::This, 1, controls::scene_view_set_extent, false, true),
    f(0x0041ada0, "CSWGuiSlider::SetExtent", Conv::This, 1, controls::slider_set_extent, false, true),
    f(0x0041b9e0, "CSWGuiProgressBar::SetExtent", Conv::This, 1, controls::progress_set_extent, false, true),
    f(0x0041bda0, "CSWGuiProgressBarReveal::SetExtent", Conv::This, 1, controls::progress_reveal_set_extent, false, true),
    f(0x0041c150, "CSWGuiScrollBar::SetExtent", Conv::This, 1, controls::scrollbar_set_extent, false, true),
    f(0x0041d710, "CSWGuiListBox::SetExtent", Conv::This, 1, controls::listbox_set_extent, false, true),
    f(0x0041d810, "CSWGuiListBox::SetScrollBarExtent", Conv::This, 2, controls::listbox_set_bar_extent, false, true),
    f(0x0041d8e0, "CSWGuiListBox::SetScrollBarOnLeft", Conv::This, 1, controls::listbox_bar_on_left, false, true),
    f(0x004197d0, "CSWGuiLabel::Initialize", Conv::This, 4, controls::label_initialize, false, true),
    f(0x00419840, "CSWGuiLabel::Initialize (like)", Conv::This, 3, controls::label_initialize_like, false, true),
    f(0x00419dc0, "CSWGuiButton::Initialize", Conv::This, 4, controls::button_initialize, false, true),
    f(0x00419e90, "CSWGuiButton::Initialize (like)", Conv::This, 2, controls::button_initialize_like, false, true),
    f(0x00421100, "CSWGuiEditbox::Initialize", Conv::This, 3, controls::editbox_initialize, false, true),
    f(0x0041b930, "CSWGuiProgressBar::Initialize", Conv::This, 3, controls::progress_initialize, false, true),
    f(0x0041b9a0, "CSWGuiProgressBar::Initialize (like)", Conv::This, 2, controls::progress_initialize_like, false, true),
    f(0x0041ca20, "CSWGuiScrollBar::Initialize", Conv::This, 4, controls::scrollbar_initialize, false, true),
    f(0x0041cb10, "CSWGuiScrollBar::Initialize (like)", Conv::This, 2, controls::scrollbar_initialize_like, false, true),
    f(0x0041aca0, "CSWGuiSlider::Initialize", Conv::This, 4, controls::slider_initialize, false, true),
    f(0x0041ad60, "CSWGuiSlider::Initialize (like)", Conv::This, 2, controls::slider_initialize_like, false, true),
    f(0x004198d0, "CSWGuiLabel::Load", Conv::This, 2, controls::label_load, false, true),
    f(0x00419d30, "CSWGuiLabelHilight::Load", Conv::This, 2, controls::label_hilight_load, false, true),
    f(0x00419f80, "CSWGuiButton::Load", Conv::This, 2, controls::button_load, false, true),
    f(0x0041a7a0, "CSWGuiButtonToggle::Load", Conv::This, 2, controls::toggle_load, false, true),
    f(0x0041b030, "CSWGuiSlider::Load", Conv::This, 2, controls::slider_load, false, true),
    f(0x0041bb70, "CSWGuiProgressBar::Load", Conv::This, 2, controls::progress_load, false, true),
    f(0x0041c870, "CSWGuiScrollBar::Load", Conv::This, 2, controls::scrollbar_load, false, true),
    f(0x0041ffd0, "CSWGuiListBox::Load", Conv::This, 2, controls::listbox_load, false, true),
    f(0x00420180, "CSWGuiListBox::LoadProtoItem", Conv::This, 2, controls::listbox_load_proto, false, true),
    f(0x004211c0, "CSWGuiEditbox::Load", Conv::This, 2, controls::editbox_load, false, true),
    f(0x00419a10, "CSWGuiLabel::SetEnabled", Conv::This, 1, controls::label_set_enabled, false, true),
    f(0x00421300, "CSWGuiEditbox::SetEnabled", Conv::This, 1, controls::editbox_set_enabled, false, true),
    f(0x0041a210, "CSWGuiButton::SetEnabled", Conv::This, 1, controls::button_set_enabled, false, true),
    f(0x0041a290, "CSWGuiButton::SetActive", Conv::This, 1, controls::button_set_active, false, true),
    f(0x00419be0, "CSWGuiLabelHilight::SetActive", Conv::This, 1, controls::label_hilight_set_active, false, true),
    f(0x00419a60, "CSWGuiLabel::ReSetFont", Conv::This, 0, controls::label_reset_font, false, true),
    f(0x0041a270, "CSWGuiButton::ReSetFont", Conv::This, 0, controls::button_reset_font, false, true),
    f(0x004216c0, "CSWGuiEditbox::ReSetFont", Conv::This, 0, controls::editbox_reset_font, false, true),
    f(0x00420e90, "CSWGuiListBox::ReSetFont", Conv::This, 0, controls::listbox_reset_font, false, true),
    f(0x0041aa40, "CSWGuiButtonToggle::HandleInputEvent", Conv::This, 2, controls::toggle_handle_input, false, true),
    f(0x0041a110, "CSWGuiButton::HandleInputEvent", Conv::This, 2, controls::button_handle_input, false, true),
    f(0x0041b190, "CSWGuiSlider::SetMaxValue", Conv::This, 1, controls::slider_set_max, false, true),
    f(0x0041b1d0, "CSWGuiSlider::SetCurValue", Conv::This, 1, controls::slider_set_cur, false, true),
    f(0x0041b440, "(slider part)", Conv::This, 2, controls::slider_hit_part, true, true),
    f(0x0041b6f0, "CSWGuiSlider::HandleMouseCapturedMovement", Conv::This, 2, controls::slider_drag, true, true),
    f(0x0041bcb0, "CSWGuiProgressBar::SetMaxValue", Conv::This, 1, controls::progress_set_max, false, true),
    f(0x0041bcf0, "CSWGuiProgressBar::SetCurValue", Conv::This, 1, controls::progress_set_cur, false, true),
    f(0x0041bd50, "CSWGuiProgressBar::SetStartFromLeft", Conv::This, 1, controls::progress_set_from_left, false, true),
    f(0x0041c480, "CSWGuiScrollBar::CanScrollUp", Conv::This, 0, controls::scrollbar_can_up, true, true),
    f(0x0041c4c0, "CSWGuiScrollBar::CanScrollDown", Conv::This, 0, controls::scrollbar_can_down, true, true),
    f(0x0041c760, "CSWGuiScrollBar::setMaxValue", Conv::This, 2, controls::scrollbar_set_max, false, true),
    f(0x0041c7c0, "CSWGuiScrollBar::setCurValue", Conv::This, 1, controls::scrollbar_set_cur, false, true),
    f(0x0041c810, "CSWGuiScrollBar::setVisibleValue", Conv::This, 1, controls::scrollbar_set_visible, false, true),
    f(0x0041cb50, "CSWGuiScrollBar::HitCheckScrollbar", Conv::This, 2, controls::scrollbar_hit, true, true),
    f(0x0041e790, "(list box text mode)", Conv::This, 0, controls::listbox_text_mode, true, true),
    f(0x0041e800, "(list box last line)", Conv::This, 0, controls::listbox_last_line, true, true),
    f(0x0041f7f0, "(list box text layout)", Conv::This, 0, controls::listbox_place_text, false, true),
    f(0x0041ea50, "CSWGuiListBox::OrganizeControls", Conv::This, 0, controls::listbox_organize, false, true),
    f(0x0041f170, "CSWGuiListBox::OrganizeUnequal", Conv::This, 0, controls::listbox_organize_unequal, false, true),
    f(0x0041e9d0, "(list box padding)", Conv::This, 1, controls::listbox_set_padding, false, true),
    f(0x0041e870, "CSWGuiListBox::SetSelectedControl", Conv::This, 2, controls::listbox_select, false, true),
    f(0x0041e9a0, "(select by control)", Conv::This, 2, controls::listbox_select_control, false, true),
    f(0x0041fee0, "CSWGuiListBox::virtual method (select by control)", Conv::This, 2, controls::listbox_select_control, false, true),
    f(0x0041ff00, "CSWGuiListBox::SetActive", Conv::This, 1, controls::listbox_set_active, false, true),
    f(0x0041d290, "(list box clear items)", Conv::This, 0, controls::listbox_clear, false, true),
    f(0x0041fc30, "(list box set items)", Conv::This, 4, controls::listbox_set_items, false, true),
    f(0x0041fd90, "(list box set items, array)", Conv::This, 5, controls::listbox_set_items_array, false, true),
    f(0x0041d130, "CSWGuiListBox::SetSelectOnLeftClick", Conv::This, 1, controls::listbox_set_select_on_click, false, true),
    f(0x0041ff70, "CSWGuiListBox::GetControl", Conv::This, 1, controls::listbox_get_control, true, true),
    f(0x0041ffb0, "CSWGuiListBox::GetSelectedControl", Conv::This, 0, controls::listbox_get_selected, true, true),
    f(0x00420690, "CSWGuiListBox::HitCheckMouseLocal", Conv::This, 1, controls::listbox_hit_local, true, true),
    f(0x0041d940, "CSWGuiListBox::HandleInputEvent", Conv::This, 2, lists::listbox_handle_input, false, true),
    f(0x0041f980, "CSWGuiListBox::Draw", Conv::This, 1, lists::listbox_draw, false, true),
    f(0x00420590, "(list box item under the mouse)", Conv::This, 0, lists::listbox_hover, false, true),
    f(0x00420850, "CSWGuiListBox::HandleLMouseDown", Conv::This, 0, lists::listbox_lmouse_down, false, true),
    f(0x00420b00, "CSWGuiListBox::HandleLMouseUp", Conv::This, 0, lists::listbox_lmouse_up, false, true),
    f(0x00420c00, "CSWGuiListBox::HandleMouseCapturedMovement", Conv::This, 2, lists::listbox_drag, true, true),
    f(0x0041c540, "CSWGuiScrollBar::Draw", Conv::This, 1, lists::scrollbar_draw, false, true),
    f(0x0041b220, "CSWGuiSlider::HandleInputEvent", Conv::This, 2, lists::slider_handle_input, false, true),
    f(0x0041b660, "CSWGuiSlider::HandleLMouseDown", Conv::This, 0, lists::slider_lmouse_down, false, true),
    f(0x004207e0, "CSWGuiListBox::GetIsSelectable", Conv::This, 0, controls::listbox_is_selectable, true, true),
    f(0x00419880, "CSWGuiLabel::Draw", Conv::This, 1, controls::label_draw, false, true),
    f(0x00419b70, "CSWGuiLabelHilight::Draw", Conv::This, 1, controls::label_hilight_draw, false, true),
    f(0x0041a0a0, "CSWGuiButton::Draw", Conv::This, 1, controls::button_draw, false, true),
    f(0x0041a5a0, "CSWGuiButtonToggle::Draw", Conv::This, 1, controls::toggle_draw, false, true),
    f(0x0041afb0, "CSWGuiSlider::Draw", Conv::This, 1, controls::slider_draw, false, true),
    f(0x0041bb20, "CSWGuiProgressBar::Draw", Conv::This, 1, controls::progress_draw, false, true),
    f(0x00421170, "CSWGuiEditbox::Draw", Conv::This, 1, controls::editbox_draw, false, true),
    f(0x0040e5a0, "CSWGuiPanel::CSWGuiPanel", Conv::This, 1, panel::panel_ctor, true, true),
    f(0x0040e980, "CSWGuiPanel::SetExtent", Conv::This, 1, panel::panel_set_extent, false, true),
    f(0x0040ec90, "CSWGuiPanel::Draw", Conv::This, 1, panel::panel_draw, false, true),
    f(0x0040ea00, "CSWGuiPanel::CenterPanel", Conv::This, 0, panel::panel_center, false, true),
    f(0x0040ec00, "CSWGuiPanel::SetActiveControl", Conv::This, 2, panel::panel_set_active, false, true),
    f(0x0040ee40, "CSWGuiPanel::StartLoadFromLayout", Conv::This, 3, panel::panel_start_load, false, true),
    f(0x0040f390, "CSWGuiPanel::SetBackground", Conv::This, 1, panel::panel_set_background, false, true),
    f(0x0040f5a0, "CSWGuiPanel::StopLoadFromLayout", Conv::This, 0, panel::panel_stop_load, false, true),
    f(0x0040f620, "(CSWGuiPanel load control)", Conv::This, 4, panel::panel_load_control, false, true),
    f(0x0040f3c0, "CSWGuiPanel::OnPanelAdded (virtual method)", Conv::This, 0, panel::panel_added, false, true),
    f(0x0040f4c0, "CSWGuiPanel::OnPanelRemoved (virtual method)", Conv::This, 0, panel::panel_removed, false, true),
    f(0x0040fc50, "CSWGuiPanel::virtual method (resolution name)", Conv::This, 1, manager::panel_resolution, true, true),
    f(0x00410530, "CSWGuiManager::AddPanel", Conv::This, 3, manager::manager_add_panel, false, true),
    f(0x00410670, "CSWGuiManager::RemovePanel", Conv::This, 1, manager::manager_remove_panel, true, true),
    f(0x00410780, "CSWGuiManager::SendPanelToBack", Conv::This, 1, manager::manager_to_back, false, true),
    f(0x00410900, "(push modal)", Conv::This, 1, manager::manager_push_modal, true, true),
    f(0x004109c0, "CSWGuiManager::PopModalPanel", Conv::This, 0, manager::manager_pop_modal, true, true),
    f(0x00411170, "CSWGuiManager::DetermineNeedToDraw", Conv::This, 0, manager::manager_determine_draw, false, true),
    f(0x00411870, "CSWGuiManager::Update", Conv::This, 1, manager::manager_update, false, true),
    f(0x00411a80, "CSWGuiManager::SetSize", Conv::This, 2, manager::manager_set_size, false, true),
    f(0x00411ee0, "(hide all panels)", Conv::This, 0, manager::manager_hide_all, false, true),
    f(0x00412400, "(stretch all panels)", Conv::This, 2, manager::manager_stretch_all, false, true),
    f(0x00413f00, "CSWGuiManager::RemoveToolTip", Conv::This, 0, manager::manager_remove_tooltip, false, true),
    f(0x00413f90, "CSWGuiManager::ResetToolTipTimer", Conv::This, 0, manager::manager_reset_tooltip_timer, false, true),
    f(0x00413fe0, "CSWGuiManager::SetTemporarilyDisableToolTip", Conv::This, 1, manager::manager_disable_tooltip, false, true),
    f(0x00413c50, "(re-check hover)", Conv::This, 0, manager::manager_recheck_hover, false, true),
    f(0x00414330, "(pulse alpha)", Conv::Cdecl, 1, manager::pulse, false, true),
    f(0x004204f0, "(arrow pulse alpha)", Conv::Cdecl, 1, manager::arrow_pulse, false, true),
    f(0x00413dd0, "CSWGuiManager::UpdateAllFonts", Conv::This, 0, manager::manager_update_fonts, false, true),
    // The manager's input dispatch (funcs/dispatch.rs).
    f(0x004131e0, "(manager left button down)", Conv::This, 1, dispatch::manager_lmouse_down, true, true),
    f(0x004132e0, "(manager left button up)", Conv::This, 0, dispatch::manager_lmouse_up, true, true),
    f(0x00413350, "(manager right button down)", Conv::This, 0, dispatch::manager_rmouse_down, true, true),
    f(0x004133c0, "(manager right button up)", Conv::This, 0, dispatch::manager_rmouse_up, true, true),
    f(0x004134a0, "(manager wheel)", Conv::This, 1, dispatch::manager_wheel, true, true),
    f(0x00413ba0, "(manager key press)", Conv::This, 1, dispatch::manager_key_press, true, true),
    f(0x00410aa0, "(CSWGuiManager::HandleInputEvent)", Conv::This, 2, dispatch::manager_handle_input, false, true),
    f(0x0084a640, "CExoArrayList<T*>::CExoArrayList", Conv::This, 1, dispatch::ptr_list_ctor, true, false),
    f(0x0084a680, "CExoArrayList<T*>::Allocate", Conv::This, 1, dispatch::ptr_list_allocate, false, false),
    f(0x00840ef0, "CExoArrayList<T*>::SetSize", Conv::This, 1, dispatch::ptr_list_set_size, false, false),
    f(0x0064ddb0, "CExoArrayList<T*>::Free", Conv::This, 0, dispatch::ptr_list_free, false, false),
    // The controls' remaining slots (funcs/slots.rs).
    f(0x00421350, "CSWGuiEditbox::HandleFocusChange", Conv::This, 1, slots::editbox_focus_change, false, true),
    f(0x004213d0, "CSWGuiEditbox::HandleKeyPress", Conv::This, 1, slots::editbox_key_press, false, true),
    f(0x004215e0, "(edit box takes the focus)", Conv::This, 0, slots::editbox_take_focus, false, true),
    f(0x00421600, "CSWGuiEditbox::GetIsSelectable", Conv::This, 0, slots::editbox_is_selectable, true, true),
    f(0x00421630, "CSWGuiEditbox::HandleLMouseDown", Conv::This, 0, slots::editbox_lmouse_down, false, true),
    f(0x00421690, "CSWGuiEditbox::HandleLMouseUp", Conv::This, 0, slots::editbox_lmouse_up, false, true),
    f(0x0041aaa0, "CSWGuiRadioButton::HandleMouseOver (virtual method)", Conv::This, 1, slots::radio_mouse_over, false, true),
    f(0x0041aac0, "CSWGuiRadioButton::HandleLMouseUp", Conv::This, 0, slots::radio_lmouse_up, false, true),
    f(0x0041a8b0, "CSWGuiButtonToggle::Initialize", Conv::This, 6, slots::toggle_initialize, false, true),
    f(0x0041a9e0, "CSWGuiButtonToggle::Initialize (like)", Conv::This, 2, slots::toggle_initialize_like, false, true),
    f(0x00419a80, "CSWGuiLabelHilight::Initialize (virtual method)", Conv::This, 4, slots::label_hilight_initialize, false, true),
    f(0x00419b30, "CSWGuiLabelHilight::Initialize (like, virtual method)", Conv::This, 2, slots::label_hilight_initialize_like, false, true),
    f(0x0041d430, "CSWGuiListBox::Initialize", Conv::This, 3, slots::listbox_initialize, false, true),
    f(0x0041d520, "CSWGuiListBox::Initialize (like)", Conv::This, 2, slots::listbox_initialize_like, false, true),
    f(0x0041d590, "CSWGuiListBox scroll bar placement", Conv::This, 5, slots::listbox_place_scrollbar, false, true),
    f(0x0041bf40, "CSWGuiProgressBarReveal::Draw (virtual method)", Conv::This, 1, slots::reveal_draw, false, true),
    f(0x00417910, "CSWGuiText::GetIdealWidthAndHeight", Conv::This, 1, slots::text_ideal_size, true, true),
    // The renderer's text object and what it calls (funcs/aurstring.rs): not hooked; the twin runs
    // them on the game's strings, the standalone world and the replace mode for real.
    f(0x00479f20, "CAurGUIStringInternal::GetColor", Conv::This, 1, aurstring::get_color, true, false),
    f(0x00479f50, "CAurGUIStringInternal::SetColor", Conv::This, 1, aurstring::set_color, false, false),
    f(0x00479f80, "CAurGUIStringInternal::GetStringSize", Conv::This, 0, aurstring::get_string_size, true, false),
    f(0x0047a570, "CAurGUIStringInternal::SetStringSize", Conv::This, 1, aurstring::set_string_size, false, false),
    f(0x0047a600, "CAurGUIStringInternal::SetString", Conv::This, 1, aurstring::set_string, false, false),
    f(0x00479fa0, "CAurGUIStringInternal::SetAlignment", Conv::This, 1, aurstring::set_alignment, false, false),
    f(0x00479fc0, "CAurGUIStringInternal GetProperty0x46 (alignment)", Conv::This, 0, aurstring::get_alignment, true, false),
    f(0x00479fe0, "CAurGUIStringInternal::SetAlignmentVertical", Conv::This, 1, aurstring::set_alignment_vertical, false, false),
    f(0x0047a010, "CAurGUIStringInternal::GetAlignmentVertical", Conv::This, 0, aurstring::get_alignment_vertical, true, false),
    f(0x0047a030, "CAurGUIStringInternal::SetAlignmentHorizontal", Conv::This, 1, aurstring::set_alignment_horizontal, false, false),
    f(0x0047a060, "CAurGUIStringInternal::GetAlignmentHorizontal", Conv::This, 0, aurstring::get_alignment_horizontal, true, false),
    f(0x0047a080, "CAurGUIStringInternal::SetCursorIndex", Conv::This, 1, aurstring::set_cursor_index, false, false),
    f(0x007ed980, "CAurGUIStringInternal::GetCursorIndex", Conv::This, 0, aurstring::get_cursor_index, true, false),
    f(0x0047a0a0, "CAurGUIStringInternal::DisableCursor", Conv::This, 0, aurstring::disable_cursor, false, false),
    f(0x0047a0c0, "CAurGUIStringInternal::GetFontTexture", Conv::This, 0, aurstring::get_font_texture, true, false),
    f(0x0047a510, "CAurGUIStringInternal::GetFontPixelHeight", Conv::This, 0, aurstring::font_pixel_height, true, false),
    f(0x0047af30, "CAurGUIStringInternal::WrapStrings", Conv::This, 1, aurstring::wrap_strings, false, false),
    f(0x0047aca0, "CAurGUIStringInternal::GetIdealPixelHeight", Conv::This, 1, aurstring::ideal_pixel_height, true, false),
    f(0x0047a110, "CAurGUIStringInternal GetProperty0x38 (line count)", Conv::This, 0, aurstring::get_line_count, true, false),
    f(0x0047a150, "CAurGUIStringInternal::GetPositionBoundingRect (int)", Conv::This, 2, aurstring::get_position, false, false),
    f(0x0047a180, "CAurGUIStringInternal::SetPositionBoundingRect (int)", Conv::This, 2, aurstring::set_position, false, false),
    f(0x0047a1a0, "CAurGUIStringInternal::GetSizeBoundingRect (int)", Conv::This, 2, aurstring::get_size, false, false),
    f(0x0047a1d0, "CAurGUIStringInternal::SetSizeBoundingRect (int)", Conv::This, 2, aurstring::set_size, false, false),
    f(0x0047a680, "CAurGUIStringInternal::GetPositionBoundingRect (float)", Conv::This, 2, aurstring::get_position_f, false, false),
    f(0x0047a6e0, "CAurGUIStringInternal::SetPositionBoundingRect (float)", Conv::This, 2, aurstring::set_position_f, false, false),
    f(0x0047a740, "CAurGUIStringInternal::GetSizeBoundingRect (float)", Conv::This, 2, aurstring::get_size_f, false, false),
    f(0x0047a7a0, "CAurGUIStringInternal::SetSizeBoundingRect (float)", Conv::This, 2, aurstring::set_size_f, false, false),
    f(0x00449320, "CExoArrayList<int>::Allocate", Conv::This, 1, aurstring::int_list_allocate, false, false),
    f(0x004491c0, "CExoArrayList<int>::Add", Conv::This, 1, aurstring::int_list_add, false, false),
    f(0x00449230, "CExoArrayList<int>::CExoArrayList", Conv::This, 1, aurstring::int_list_ctor, true, false),
    f(0x0049b760, "CExoArrayList<int> copy", Conv::This, 1, aurstring::int_list_copy, true, false),
    f(0x00428fc0, "CExoArrayList<int>::operator=", Conv::This, 1, aurstring::int_list_assign, true, false),
    f(0x00473e50, "CExoArrayList<int>::~CExoArrayList", Conv::This, 0, aurstring::int_list_dtor, false, false),
    f(0x00479b60, "(a string's special fonts)", Conv::This, 1, aurstring::special_fonts, false, false),
    f(0x00421f00, "CAurTexture::virtual method (the texture a handle stands for)", Conv::This, 0, aurstring::texture_target, true, false),
    f(0x00422600, "CAurTexture::virtual method (font info)", Conv::This, 0, aurstring::texture_font_info, true, false),
    f(0x00422680, "CAurTexture::virtual method (name)", Conv::This, 0, aurstring::texture_name, true, false),
    f(0x004100c0, "CSWGuiManager::CSWGuiManager", Conv::This, 0, chrome::manager_ctor, true, false),
    f(0x00414090, "(tooltip panel made again)", Conv::This, 0, chrome::new_tooltip_panel, false, false),
    f(0x00411f50, "CSWGuiManager::LoadGuiSounds", Conv::This, 0, chrome::load_gui_sounds, true, false),
    f(0x004113a0, "(CSWGuiManager's draw loop)", Conv::This, 1, chrome::manager_draw, false, false),
    f(0x00413e90, "CSWGuiManager::DisplayToolTip", Conv::This, 1, chrome::manager_display_tooltip, false, false),
    f(0x00413f60, "CSWGuiManager::ChangeToolTipText", Conv::This, 1, chrome::manager_change_tooltip_text, false, false),
    f(0x00419420, "CSWGuiControl::DisplayToolTip", Conv::This, 0, chrome::control_display_tooltip, true, false),
    f(0x00420f10, "CSWGuiListBox::DisplayToolTip", Conv::This, 0, chrome::listbox_display_tooltip, true, false),
    f(0x00413650, "CSWGuiManager::ActivateSoftwareMouse", Conv::This, 0, chrome::activate_software_mouse, true, false),
    f(0x004139d0, "(the software cursor freed)", Conv::This, 0, chrome::free_software_mouse, false, false),
    f(0x00413a40, "CSWGuiManager::HideSoftwareMouse", Conv::This, 0, chrome::hide_software_mouse, false, false),
    f(0x00413a60, "CSWGuiManager::ShowSoftwareMouse", Conv::This, 0, chrome::show_software_mouse, false, false),
    f(0x00413a80, "CSWGuiManager::SetSoftwareMouseCursor", Conv::This, 3, chrome::set_software_mouse_cursor, false, false),
    f(0x00417f40, "CSWGuiScene::CSWGuiScene", Conv::This, 0, chrome::scene_ctor, true, false),
    f(0x00418360, "CSWGuiScene::AddModel (by name)", Conv::This, 2, chrome::scene_add_named, true, false),
    f(0x004183b0, "CSWGuiScene::AddModel", Conv::This, 3, chrome::scene_add_model, true, false),
    f(0x00418430, "CSWGuiScene::RemoveModel", Conv::This, 2, chrome::scene_remove_model, true, false),
    f(0x004184b0, "CSWGuiScene::GetModel", Conv::This, 1, chrome::scene_get_model, true, false),
    f(0x004184f0, "CSWGuiScene::Draw", Conv::This, 1, chrome::scene_draw, false, false),
];

/// The table's entry for a function address.
pub fn find(address: u32) -> Option<&'static Func> {
    FUNCS.iter().find(|f| f.address == address)
}

pub static COUNTING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static RAN: std::sync::Mutex<std::collections::BTreeMap<u32, u64>> = std::sync::Mutex::new(std::collections::BTreeMap::new());

/// Notes that Rust's model of `address` ran (when counting).
pub fn note(address: u32) {
    if COUNTING.load(std::sync::atomic::Ordering::Relaxed)
        && let Ok(mut ran) = RAN.lock()
    {
        *ran.entry(address).or_default() += 1;
    }
}

/// How often each model ran since counting started.
pub fn ran() -> std::collections::BTreeMap<u32, u64> {
    RAN.lock().map(|r| r.clone()).unwrap_or_default()
}

/// Game functions the twin may run for real: getters that change nothing.
pub const PURE: &[u32] = &[
    // CClientExoApp::GetClientOptions, GetInGameGui, GetSWGuiManager.
    0x0072_fb00,
    0x0073_f750,
    0x0073_fea0,
    0x0062_3320,
    0x0040_e770,
    0x0042_a470,
    0x0045_58a0,
    0x0068_1880,
    0x0045_8940,
    0x0040_e7d0,
    // AurMakeCurrent: the GL context current and every pending texture built
    // (AurTextureMakeCurrent). The game's own function makes the same call at the same point,
    // and a fresh image's size is 0 until its texture is built: the twin must call it too (in
    // the first live tour it only recorded it, and the store's and the computer's list box
    // scroll bars came out 14 px taller at each end at module loads).
    crate::addr::AUR_MAKE_CURRENT,
    // _isalpha (WrapStrings' hyphen rule): the C runtime's, with the game's locale.
    aurstring::F_ISALPHA,
    // CClientExoApp::GetInputClass and CExoTimers::GetLowResolutionTimer (the manager's input
    // dispatch: getters; the timer is the clock's, read again by the game's own run).
    dispatch::F_GET_INPUT_CLASS,
    dispatch::F_LOW_RES_TIMER,
];

/// Game functions whose effects are outside the GUI's objects: a twin records them.
pub const RECORDABLE: &[u32] = &[
    crate::addr::SOUND_PLAY,
    // on the client object at : what a looping list's wrap-around does
    // outside the GUI.
    lists::F_WRAP_FEEDBACK,
    // CExoInput's text entry on and off (the edit box's focus), on the client object at.
    slots::F_TEXT_INPUT_ON,
    slots::F_TEXT_INPUT_OFF,
    panel::CRES_RELEASE,
    // CResGFF's scalar deleting destructor (StopLoadFromLayout deletes the layout's file).
    0x0071_6fa0,
    // The renderer's layers and viewports, and the buffered quads' flush (the draw path).
    0x0047_92c0,
    0x0047_93f0,
    0x0047_9460,
    0x0047_99c0,
    0x0047_ea60,
];

/// The models every world uses: the table, PURE and RECORDABLE.
pub struct Table;

impl Models for Table {
    fn model(&self, f: u32) -> Option<Model> {
        let e = find(f)?;
        note(f);
        Some(e.run)
    }

    fn pure(&self, f: u32) -> bool {
        PURE.contains(&f)
    }

    fn recordable(&self, f: u32) -> bool {
        RECORDABLE.contains(&f)
    }
}
