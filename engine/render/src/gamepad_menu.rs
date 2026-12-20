//! The pad's menus on the in-game interface (CSWGuiMainInterface, the game):

use crate::gamepad_help::Rect;

/// The input events the pad's menu keys are (GetEvents turns the buttons and the hat into them).
pub mod ev {
    /// Esc / the pad's Start in the radial menu.
    pub const BACK_MENU: u32 = 0xb;
    /// A.
    pub const ACCEPT: u32 = 0x27;
    /// B.
    pub const BACK: u32 = 0x28;
    /// X.
    pub const X: u32 = 0x29;
    /// Y.
    pub const Y: u32 = 0x2a;
    /// The hat or stick left, right, up, down.
    pub const LEFT: u32 = 0x2f;
    pub const RIGHT: u32 = 0x30;
    pub const UP: u32 = 0x31;
    pub const DOWN: u32 = 0x32;
}

/// What the pad's menus ask of the game.
pub trait PadHost {
    // --- the app ---------------------------------------------------------------------------------
    /// CClientExoApp::GetPausedByCombat.
    fn paused_by_combat(&self) -> bool;
    /// CClientExoApp::SetPausedByCombat(on, reason, 0).
    fn set_paused_by_combat(&mut self, on: bool, reason: u32);
    /// CClientExoApp::SetInputClass(class, flag).
    fn set_input_class(&mut self, class: u32, flag: u32);
    /// CClientExoApp::GetPlayerCreature.
    fn player_creature(&self) -> Option<u32>;
    /// on the player's creature: may it go into stealth.
    fn can_stealth(&self) -> bool;
    /// CSWParty::GetPlayerCharacter through CClientExoApp::GetSWParty.
    fn party_player_character(&self) -> Option<u32>;
    /// : stealth toggled.
    fn stealth(&mut self, character: u32);
    /// : CClientExoAppInternal::TogglePartyFollow (the solo / party toggle).
    fn toggle_party_follow(&mut self);
    /// CClientExoApp::ChangeCharacter(steps, 1).
    fn change_character(&mut self, steps: u32);
    /// The quick save.
    fn quicksave(&mut self);
    /// The player control's virtual method (free look).
    fn player_control_free_look(&mut self);
    /// on the player's creature: switch weapons.
    fn switch_weapons(&mut self, creature: u32);
    /// : the help overlay opened.
    fn open_help(&mut self, page: i32);
    /// = was.
    fn set_help_was_paused(&mut self, was: bool);
    /// = value (2: the in-game menu is to open).
    fn set_menus_request(&mut self, value: u32);
    /// = 1 (the next Esc only clears the menu) and = 1 (ProcessInput hands event 1 first).
    fn set_swallow_escape(&mut self);
    fn set_pad_event(&mut self);
    // --- the panel -------------------------------------------------------------------------------
    /// : the stealth row's pictures (cus_gpad_ste / ste2 when `can`, ste3 twice else).
    fn panel_stealth_images(&mut self, can: bool);
    /// : lay the rows out again.
    fn panel_relayout(&mut self);
    /// CSWGuiManager::RemovePanel(this).
    fn panel_remove(&mut self);
}

/// The custom panel's own members: `offset_0x0` is of the object, then the party scroll, the
/// pause it found, and the stealth flag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PadPanel {
    /// : the row selected (0.. 7).
    pub sel: i32,
    /// : the party member column selected in the Party Leader row (0.. party_max).
    pub party: i32,
    /// : the highest member column present (set by the opening).
    pub party_max: i32,
    /// : whether the game was already paused by combat when the panel opened.
    pub paused_before: bool,
    pub can_stealth: bool,
}

impl Default for PadPanel {
    /// CSWGamepadMenuIos::CSWGamepadMenuIos: the selection -1 and the pause flag 0; the rest zero
    /// (the object comes from the game's allocator: it was cleared by the HUD's own constructor).
    fn default() -> PadPanel {
        PadPanel { sel: -1, party: 0, party_max: 0, paused_before: false, can_stealth: false }
    }
}

/// The eight rows' order (the labels of gamepad.txt are in this order too).
pub const ROWS: [&str; 8] = ["Menus", "Party Leader", "Solo/Party", "Stealth", "Quick Save", "Free Look", "Switch Weapons", "Help"];
/// The picture pair (normal, highlighted) of each row; row 1 (the party) uses `cus_gpad_gen`, and the
/// solo and stealth rows change with the game (see [`row_pictures`]).
const PICTURES: [(&str, &str); 8] = [
    ("cus_gpad_map", "cus_gpad_map2"),
    ("cus_gpad_gen", "cus_gpad_gen2"),
    ("cus_gpad_solo", "cus_gpad_solo2"),
    ("cus_gpad_ste", "cus_gpad_ste2"),
    ("cus_gpad_save", "cus_gpad_save2"),
    ("cus_gpad_fper", "cus_gpad_fper2"),
    ("cus_gpad_hand", "cus_gpad_hand2"),
    ("cus_gpad_help", "cus_gpad_help2"),
];

/// The two pictures of a row now: the solo row is `cus_gpad_solox` and `solox2` when the party table's
/// is set, the stealth row `cus_gpad_ste3` twice when
/// the player cannot go into stealth.
pub fn row_pictures(row: usize, solo_flag: bool, can_stealth: bool) -> (&'static str, &'static str) {
    match row {
        2 if solo_flag => ("cus_gpad_solox", "cus_gpad_solox2"),
        3 if !can_stealth => ("cus_gpad_ste3", "cus_gpad_ste3"),
        _ => PICTURES[row],
    }
}

pub fn may_open(gui_busy: u32, menus_request: u32, panel_up: bool) -> bool {
    gui_busy == 0 && menus_request == 0 && !panel_up
}

/// What reads: the party table's and, for each of the three columns, the party's
/// character.
pub trait OpenEnv {
    fn solo_flag(&self) -> bool;
    /// `*GetSWParty`: how many party members there are.
    fn party_len(&self) -> i32;
    /// CSWParty::GetCharacter(i) is not null.
    fn member(&self, i: i32) -> bool;
}

/// : the opening. The pause is taken (when not paused) and remembered, the selection and the
/// column are 0, the stealth row's pictures follow the player, the highest present column is
/// found (`party_max`), and the layout runs. Returns the
/// panel and which of the three columns are shown (index < the party length and a character there).
pub fn open<H: PadHost + ?Sized, E: OpenEnv + ?Sized>(h: &mut H, env: &E) -> (PadPanel, [bool; 3]) {
    let mut panel = PadPanel { paused_before: h.paused_by_combat(), ..PadPanel::default() };
    if !panel.paused_before {
        h.set_paused_by_combat(true, 0);
    }
    panel.sel = 0;
    panel.party = 0;
    panel.can_stealth = h.player_creature().is_some() && h.can_stealth();
    h.panel_stealth_images(panel.can_stealth);
    panel.party_max = 0;
    let mut shown = [false; 3];
    for i in 0..3 {
        if i < env.party_len() && env.member(i) {
            panel.party_max = i;
            shown[i as usize] = true;
        }
    }
    h.panel_relayout();
    (panel, shown)
}

impl PadPanel {
    /// : the stealth flag and pictures, after the party has changed.
    pub fn refresh_stealth<H: PadHost + ?Sized>(&mut self, h: &mut H) {
        self.can_stealth = h.player_creature().is_some() && h.can_stealth();
        h.panel_stealth_images(self.can_stealth);
    }

    pub fn handle_event<H: PadHost + ?Sized>(&mut self, h: &mut H, event: u32) {
        let mut close_pause = true; // local_14
        let mut close = false; // local_13
        let mut relayout = false; // local_12
        let mut menus = false; // local_11
        let mut step = 0i32; // local_18
        match event {
            0xb => {
                menus = true;
                h.set_swallow_escape();
            }
            ev::ACCEPT => match self.sel {
                0 => menus = true,
                1 => close = true,
                2 => {
                    let _ = h.player_creature();
                    h.toggle_party_follow();
                    close = true;
                }
                3 => {
                    h.player_creature();
                    if h.can_stealth()
                        && let Some(pc) = h.party_player_character()
                    {
                        h.stealth(pc);
                    }
                    close = true;
                }
                4 => {
                    h.quicksave();
                    close = true;
                }
                5 => {
                    h.player_control_free_look();
                    h.set_pad_event();
                    close = true;
                }
                6 => {
                    if let Some(c) = h.player_creature() {
                        h.switch_weapons(c);
                    }
                    close = true;
                }
                7 => {
                    close_pause = false;
                    h.open_help(0);
                    h.set_help_was_paused(self.paused_before);
                    close = true;
                }
                _ => {}
            },
            ev::BACK | ev::Y => close = true,
            0x2f | 0x3f => {
                if 0 < self.party {
                    self.party -= 1;
                    h.change_character(if self.party_max == 2 { 2 } else { 1 });
                    relayout = true;
                    self.refresh_stealth(h);
                }
            }
            0x30 | 0x40 => {
                if self.party < self.party_max {
                    self.party += 1;
                    h.change_character(1);
                    relayout = true;
                    self.refresh_stealth(h);
                }
            }
            0x31 | 0x3d => step = -1,
            0x32 | 0x3e => step = 1,
            _ => {}
        }
        if step != 0 {
            let before = self.sel;
            self.sel += step;
            if !self.can_stealth && self.sel == 3 {
                self.sel += step;
            }
            // (sel + 8) & 0x80000007, with the signed fix-up: the remainder by 8.
            self.sel = (self.sel + 8).rem_euclid(8);
            if before != self.sel {
                relayout = true;
            }
        }
        if menus {
            h.set_menus_request(2);
            close = true;
        }
        if relayout {
            h.panel_relayout();
        }
        if close {
            if close_pause && !self.paused_before {
                h.set_paused_by_combat(false, 0);
            }
            h.set_input_class(0, 0);
            h.panel_remove();
        }
    }
}

/// One of the eight rows as places it. The Party Leader row's `members` are its three columns:
/// the frame and the portrait with its offset inside.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowLayout {
    /// The row's button, or for the party row the first column's frame.
    pub button: Rect,
    pub hilight: bool,
    /// The text control to the left.
    pub label: Rect,
    /// The party row's three columns: (frame, portrait, hilight).
    pub members: Vec<(Rect, Rect, bool)>,
}

pub fn layout(gui: (i32, i32), sel: i32, party: i32) -> (Rect, [RowLayout; 8]) {
    let fx = (f64::from(gui.0) / 1024.0) as f32;
    let fy = (f64::from(gui.1) / 768.0) as f32;
    let t = |v: f64| v as i32;
    let x0 = t(f64::from(fx) * 500.0);
    let mut y = t(f64::from(fy) * 87.0);
    let background = Rect {
        x: t(f64::from(x0) - f64::from(fx) * 225.0),
        y: t(f64::from(y) - f64::from(fy) * 2.0),
        w: t(f64::from(fx) * 600.0),
        h: t(f64::from(fy) * 597.0),
    };
    // Then both scales are cut to three quarters, each stored as an f32.
    let fx = (f64::from(fx) * f64::from(0.75f32)) as f32;
    let fy = (f64::from(fy) * f64::from(0.75f32)) as f32;
    let mut rows: Vec<RowLayout> = Vec::with_capacity(8);
    for i in 0..8i32 {
        let w = t(f64::from(fx) * 86.0);
        let h = t(f64::from(fy) * 98.0);
        let (button, members) = if i == 1 {
            let mut members = Vec::new();
            for j in 0..3i32 {
                let frame = Rect { x: t((f64::from(fx) * 15.0 + f64::from(w)) * f64::from(j) + f64::from(x0)), y, w, h };
                let portrait = Rect { x: frame.x + t(f64::from(fx) * 11.0), y: frame.y + t(f64::from(fy) * 20.0), w: t(f64::from(fx) * 66.0), h: t(f64::from(fy) * 66.0) };
                members.push((frame, portrait, i == sel && j == party));
            }
            (members[0].0, members)
        } else {
            (Rect { x: x0, y, w, h }, Vec::new())
        };
        // The label: to the left of the button, 250 wide and 40 high, a little lower the higher the row.
        let label_w = t(f64::from(fx) * 250.0);
        let label = Rect {
            x: t(f64::from(button.x) - (f64::from(label_w) + f64::from(fx) * 7.0)),
            y: t((f64::from(3 - i) * 2.5 + 40.0) * f64::from(fy) + f64::from(button.y)),
            w: label_w,
            h: t(f64::from(fy) * 40.0),
        };
        rows.push(RowLayout { button, hilight: i == sel && i != 1, label, members });
        y += h;
    }
    (background, rows.try_into().unwrap_or_else(|_| unreachable!()))
}

/// The menus request's tick, in CSWGuiMainInterface::virtual method:, set to 2 by the panel's
/// Menus row, is counted down each frame; when it reaches 0 the in-game GUI shows its screen 6 (ShowSWInGameGui(6))
/// and when that shows (a nonzero answer) the input class is set to 2 with its flag 1. Returns Some(6) the frame it
/// is time to show the screen (the caller answers with [`menus_shown`]).
pub fn menus_request_tick(request: &mut u32) -> Option<u32> {
    if *request != 0 {
        *request -= 1;
        if *request == 0 {
            return Some(6);
        }
    }
    None
}

/// What follows a shown screen: SetInputClass(2, 1).
pub fn menus_shown<H: PadHost + ?Sized>(h: &mut H, shown: bool) {
    if shown {
        h.set_input_class(2, 1);
    }
}

// --- the HUD's pad branches -------------------------------------------------------------------------

/// What the HUD's pad branches ask of the game.
pub trait HudPadHost {
    /// : is there a slot there (0.. 5 the action slots, 6.. 8 the target menu's)
    /// and its (focus colour on) and (hidden).
    fn slot(&self, slot: i32) -> Option<SlotFlags>;
    /// on the slot: the focus colour.
    fn set_slot_focus(&mut self, slot: i32, on: bool);
    /// CSWGuiManager::PlayGuiSound(7) (the menu click) and (the refusal).
    fn play_click(&mut self);
    fn play_refusal(&mut self);
    /// an action slot runs, a target slot (`target`, with the
    /// slot's number inside the target menu), with = 1 around it.
    fn run_slot(&mut self, target: bool, slot: i32);
    fn slot_entry(&mut self, target: bool, slot: i32, back: bool);
    /// B with no focus: the player character's server creature has set (it is in a fight that has ≥2 of something);.
    fn fight_count(&self) -> Option<u32>;
    /// CClientExoApp::SetCombatMode(0), CSWSCreature::SetCombatMode(0, 0), ClearAllActions(1) and the two floats -1.0.
    fn cancel_fight(&mut self);
    /// alone (the action queue's step back).
    fn step_back(&mut self);
    /// ChangeCharacter(1, 1).
    fn change_character(&mut self);
    /// The HUD's virtual method(this, control, 0): the focus moved to the slot's control (or none).
    fn focus_control(&mut self, slot: Option<i32>);
    /// : the custom panel's gate and opening.
    fn open_custom_panel(&mut self);
    /// The player character exists.
    fn has_player_character(&self) -> bool;
    /// The player character's server creature exists:
    /// B with no focus does nothing without one. True unless a host says.
    fn has_server_creature(&self) -> bool {
        true
    }
}

/// A slot's two flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlotFlags {
    /// : the focus colour is on.
    pub focused: bool,
    /// : the slot is hidden.
    pub hidden: bool,
}

/// : the slot with the pad's focus (-1 none).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HudFocus(pub i32);

impl Default for HudFocus {
    fn default() -> HudFocus {
        HudFocus(-1)
    }
}

impl HudFocus {
    /// : no focus; every slot that exists loses its colour.
    pub fn reset<H: HudPadHost + ?Sized>(&mut self, h: &mut H) {
        self.0 = -1;
        for slot in 0..9 {
            if h.slot(slot).is_some() {
                h.set_slot_focus(slot, false);
            }
        }
    }

    pub fn handle_event<H: HudPadHost + ?Sized>(&mut self, h: &mut H, event: u32) -> bool {
        if !h.has_player_character() {
            return false;
        }
        let in_fight = h.fight_count().is_some();
        let mut leave = false; // bVar2
        let mut horizontal = 0i32; // local_20
        let mut vertical = 0i32; // local_24
        match event {
            ev::ACCEPT => {
                if self.0 < 0 {
                    h.play_refusal();
                } else {
                    let slot = h.slot(self.0);
                    let usable = slot.is_some_and(|s| s.focused && !s.hidden);
                    if !usable {
                        self.reset(h);
                        h.play_refusal();
                    } else {
                        h.run_slot(5 < self.0, if 5 < self.0 { self.0 - 6 } else { self.0 });
                    }
                }
            }
            ev::BACK => {
                if self.0 == -1 {
                    if h.has_server_creature() {
                        let mut cancel = true;
                        if in_fight && h.fight_count().is_some_and(|n| 1 < n) {
                            h.step_back();
                            cancel = false;
                        }
                        if cancel {
                            h.cancel_fight();
                        }
                    }
                } else {
                    leave = true;
                    horizontal = 1;
                }
            }
            ev::X => h.change_character(),
            ev::Y => h.open_custom_panel(),
            ev::LEFT => horizontal = -1,
            ev::RIGHT => horizontal = 1,
            ev::UP => vertical = -1,
            ev::DOWN => vertical = 1,
            _ => return false,
        }
        if horizontal != 0 {
            h.play_click();
            if h.slot(self.0).is_some() {
                h.set_slot_focus(self.0, false);
            }
            if leave {
                self.reset(h);
                h.focus_control(None);
            } else {
                if self.0 == -1 && horizontal == -1 {
                    self.0 = 0;
                }
                let mut found = None;
                for _ in 0..9 {
                    self.0 = (self.0 + 9 + horizontal) % 9;
                    found = h.slot(self.0);
                    if found.is_some_and(|s| !s.hidden) {
                        break;
                    }
                }
                if found.is_some_and(|s| !s.hidden) {
                    h.set_slot_focus(self.0, true);
                    h.focus_control(Some(self.0));
                }
            }
        }
        if vertical != 0 {
            h.play_click();
            let _ = h.slot(self.0);
            if self.0 < 6 {
                h.slot_entry(false, self.0, vertical < 0);
            } else {
                h.slot_entry(true, self.0 - 6, vertical < 0);
            }
        }
        true
    }
}

/// : which block of the HUD a slot number is in: 0.. 5 the action slots (this + 0x733c, 0x750
/// apart), 6.. 8 the target menu's (this + 0x120, 0x750 apart), else none. Returns the offset.
pub fn slot_offset(slot: i32) -> Option<u32> {
    match slot {
        0..=5 => Some(0x733c + slot as u32 * 0x750),
        6..=8 => Some(0x120 + (slot as u32 - 6) * 0x750),
        _ => None,
    }
}


/// The HUD offsets of the menu bar's buttons compares the control's parent with, and the screen
/// each opens (ShowSWInGameGui's argument): 0xba4c 0, 0xbc1c 1, 0xbdec 2, 0xbfbc 3, 0xc18c 4, 0xc35c 5
/// 0xc52c and 0x5d5c 6, anything else 7.
pub fn screen_for_button(parent: u32) -> u32 {
    match parent {
        0xba4c => 0,
        0xbc1c => 1,
        0xbdec => 2,
        0xbfbc => 3,
        0xc18c => 4,
        0xc35c => 5,
        0xc52c | 0x5d5c => 6,
        _ => 7,
    }
}

/// What asks of the in-game GUI.
pub trait ScreenHost {
    /// CGuiInGame::ShowSWInGameGui(screen): nonzero when it showed.
    fn show_in_game_gui(&mut self, screen: u32) -> bool;
    /// CClientExoApp::SetInputClass(class, flag).
    fn set_input_class(&mut self, class: u32, flag: u32);
}

pub fn open_screen<H: ScreenHost + ?Sized>(h: &mut H, armed: bool, parent: u32) -> Option<u32> {
    if !armed {
        return None;
    }
    let screen = screen_for_button(parent);
    if h.show_in_game_gui(screen) {
        h.set_input_class(2, 1);
    }
    Some(screen)
}

pub fn glyph_text_position(display_width: i32, gui_width: i16, control_y: i32, control_h: i32, text_w: i32, options_bit9: Option<bool>) -> (i32, i32) {
    let base = if display_width - 0x3fe < 0 { 0 } else { display_width - 0x3fe };
    let scale = ((base + ((base >> 31) & 0x3ff)) >> 10) as f32 * 0.5 + 1.0;
    let mut y = (f64::from(scale) * 11.0) as i32;
    if options_bit9.is_none_or(|bit| !bit) {
        y += control_h + control_y - 1;
    }
    (i32::from(gui_width) - text_w, y)
}

// --- the action menu (dead in this build) -------------------------------------------------------------

/// One entry of a slot's list as reads it: the name (+0), the stack count and the id (+8).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActionEntry {
    pub id: u32,
    pub name: String,
    pub count: i32,
    pub icon: String,
}

/// The label of an entry: the name, with " (count)" after it when the count is above 1 ("%s (%d)").
pub fn entry_label(e: &ActionEntry) -> String {
    if 1 < e.count { format!("{} ({})", e.name, e.count) } else { e.name.clone() }
}

/// : the list of a category (0.. 5 the action slots, 6.. 8 the target menu's three)
/// and the remembered entry. `lists` are the HUD's six action lists, `target` the target menu's three for the
/// kind in use; Some((entries, remembered id)) when the list is not empty, None otherwise.
pub fn list_for<'a>(category: i32, lists: &'a [Vec<ActionEntry>; 6], remembered: &[u32; 6], target: &'a [Vec<ActionEntry>; 3], target_remembered: &[u32; 3]) -> Option<(&'a [ActionEntry], u32)> {
    if !(0..9).contains(&category) {
        return None;
    }
    let (list, id) = if category < 6 {
        (&lists[category as usize], remembered[category as usize])
    } else {
        (&target[category as usize - 6], target_remembered[category as usize - 6])
    };
    if list.is_empty() { None } else { Some((list.as_slice(), id)) }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActionMenu {
    pub count: usize,
    pub category: i32,
    pub paused_before: bool,
    pub up: bool,
    /// The 32 buttons' labels as shown (empty for hidden ones).
    pub labels: Vec<Option<String>>,
    /// Which of the 32 buttons the cursor is on, -1 none.
    pub hover: i32,
    /// The two tab marks: the first shown for an action slot, the second for a target slot.
    pub tabs: [bool; 2],
}

impl ActionMenu {
    pub fn hovered(&self) -> i32 {
        self.hover
    }

    /// : open the menu on a category's list. With an empty list only (the
    /// count, 0) and the HUD's (= 2) are written. Otherwise: the slot's focus moves to the category if
    /// it is not there and the slot is not hidden, the panel goes up (taking the pause when it was not paused)
    /// each of the 32 buttons gets its label or is hidden and loses its highlight, and the tab mark follows the
    /// kind. Returns None for an empty list, else whether the caller is to take the pause
    /// (SetPausedByCombat(1, 0, 0)).
    pub fn open<H: HudPadHost + ?Sized>(&mut self, h: &mut H, focus: &mut HudFocus, category: i32, entries: &[ActionEntry], paused: bool) -> Option<bool> {
        self.count = entries.len();
        if entries.is_empty() {
            return None;
        }
        if category != focus.0 && h.slot(category).is_some_and(|s| !s.hidden) {
            focus.reset(h);
            focus.0 = category;
            h.set_slot_focus(category, true);
        }
        self.category = category;
        // The panel not up yet: AddPanel, the pause found and taken when it was not paused.
        let take_pause = !self.up;
        if take_pause {
            self.paused_before = paused;
        }
        self.labels = (0..32).map(|i| entries.get(i).map(entry_label)).collect();
        self.hover = -1;
        self.tabs = [category <= 5, category > 5];
        self.up = true;
        Some(take_pause && !paused)
    }

    /// : the panel removed, the up flag cleared. then gives the pause back when the
    /// menu did not find one: returns whether to unpause.
    pub fn close(&mut self) -> bool {
        self.up = false;
        !self.paused_before
    }

    /// : clear every highlight and move the cursor to
    /// `(count + step + current) % count`; with none current the step is +1, so the first. Returns the new index.
    pub fn step(&mut self, step: i32) -> Option<i32> {
        if self.count == 0 {
            return None;
        }
        let current = self.hovered();
        let step = if current == -1 { 1 } else { step };
        let count = self.count as i32;
        let next = (count + step + current).rem_euclid(count);
        self.hover = next;
        Some(next)
    }

    /// CSWGuiActionMenuIos::virtual method: A (0x27) picks the hovered entry
    /// B (0x28) closes without picking, up and down (0x31, 0x32) step the cursor. Returns the picked index.
    pub fn handle_event(&mut self, event: u32) -> ActionMenuOutcome {
        let mut step = 0;
        match event {
            ev::ACCEPT => {
                let hovered = self.hovered();
                if -1 < hovered {
                    return ActionMenuOutcome::Pick(hovered);
                }
            }
            ev::BACK => return ActionMenuOutcome::Close,
            ev::UP => step = -1,
            ev::DOWN => step = 1,
            _ => {}
        }
        if self.count != 0 && step != 0 {
            self.step(step);
        }
        ActionMenuOutcome::None
    }
}

/// What the action menu's event did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionMenuOutcome {
    None,
    Pick(i32),
    Close,
}

pub fn pick(category: i32, index: i32, entries: &[ActionEntry]) -> Option<(u32, i32)> {
    if category < 0 || index < 0 || entries.len() as i32 <= index {
        return None;
    }
    Some((entries[index as usize].id, category))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Host {
        calls: Vec<String>,
        paused: bool,
        creature: Option<u32>,
        stealth_ok: bool,
        pc: Option<u32>,
    }
    impl Host {
        fn log(&mut self, s: impl Into<String>) {
            self.calls.push(s.into());
        }
    }
    impl PadHost for Host {
        fn paused_by_combat(&self) -> bool {
            self.paused
        }
        fn set_paused_by_combat(&mut self, on: bool, reason: u32) {
            self.log(format!("pause {on} {reason}"));
        }
        fn set_input_class(&mut self, class: u32, flag: u32) {
            self.log(format!("class {class} {flag}"));
        }
        fn player_creature(&self) -> Option<u32> {
            self.creature
        }
        fn can_stealth(&self) -> bool {
            self.stealth_ok
        }
        fn party_player_character(&self) -> Option<u32> {
            self.pc
        }
        fn stealth(&mut self, character: u32) {
            self.log(format!("stealth {character}"));
        }
        fn toggle_party_follow(&mut self) {
            self.log("follow");
        }
        fn change_character(&mut self, steps: u32) {
            self.log(format!("change {steps}"));
        }
        fn quicksave(&mut self) {
            self.log("quicksave");
        }
        fn player_control_free_look(&mut self) {
            self.log("freelook");
        }
        fn switch_weapons(&mut self, creature: u32) {
            self.log(format!("weapons {creature}"));
        }
        fn open_help(&mut self, page: i32) {
            self.log(format!("help {page}"));
        }
        fn set_help_was_paused(&mut self, was: bool) {
            self.log(format!("help_was {was}"));
        }
        fn set_menus_request(&mut self, value: u32) {
            self.log(format!("menus {value}"));
        }
        fn set_swallow_escape(&mut self) {
            self.log("swallow");
        }
        fn set_pad_event(&mut self) {
            self.log("padevent");
        }
        fn panel_stealth_images(&mut self, can: bool) {
            self.log(format!("ste {can}"));
        }
        fn panel_relayout(&mut self) {
            self.log("layout");
        }
        fn panel_remove(&mut self) {
            self.log("remove");
        }
    }

    fn panel(sel: i32) -> PadPanel {
        PadPanel { sel, party: 0, party_max: 2, paused_before: false, can_stealth: true }
    }

    #[test]
    fn the_constructor_starts_unselected() {
        let p = PadPanel::default();
        assert_eq!((p.sel, p.paused_before), (-1, false));
    }

    /// : up and down move by one around eight rows; the stealth row is skipped when it
    /// cannot be used; the layout runs when the row changed.
    #[test]
    fn up_and_down_wrap_around_the_rows_and_skip_a_dead_stealth_row() {
        let mut h = Host::default();
        let mut p = panel(0);
        p.handle_event(&mut h, ev::UP);
        assert_eq!(p.sel, 7);
        assert_eq!(h.calls, ["layout"]);
        p.handle_event(&mut h, ev::DOWN);
        assert_eq!(p.sel, 0);
        let mut p = PadPanel { can_stealth: false, ..panel(2) };
        p.handle_event(&mut h, 0x32);
        assert_eq!(p.sel, 4, "3 skipped");
        p.handle_event(&mut h, 0x3d);
        assert_eq!(p.sel, 2, "and again going back");
        let mut p = PadPanel { can_stealth: true, ..panel(2) };
        p.handle_event(&mut h, 0x3e);
        assert_eq!(p.sel, 3);
    }

    /// The chosen row's action (case 0x27), each followed by the close: the pause given back unless it was paused
    /// before, input class 0, the panel removed.
    #[test]
    fn a_runs_the_row_and_closes() {
        let close = ["pause false 0", "class 0 0", "remove"];
        let mut h = Host { creature: Some(5), stealth_ok: true, pc: Some(9), ..Host::default() };
        panel(2).handle_event(&mut h, ev::ACCEPT);
        assert_eq!(h.calls[..1], ["follow"]);
        assert_eq!(h.calls[1..], close);
        let mut h = Host { creature: Some(5), stealth_ok: true, pc: Some(9), ..Host::default() };
        panel(3).handle_event(&mut h, ev::ACCEPT);
        assert_eq!(h.calls[0], "stealth 9");
        let mut h = Host { creature: Some(5), stealth_ok: false, pc: Some(9), ..Host::default() };
        panel(3).handle_event(&mut h, ev::ACCEPT);
        assert_eq!(h.calls, close, "no stealth for a player who cannot");
        let mut h = Host::default();
        panel(4).handle_event(&mut h, ev::ACCEPT);
        assert_eq!(h.calls[0], "quicksave");
        let mut h = Host::default();
        panel(5).handle_event(&mut h, ev::ACCEPT);
        assert_eq!(h.calls[..2], ["freelook", "padevent"]);
        let mut h = Host { creature: Some(5), ..Host::default() };
        panel(6).handle_event(&mut h, ev::ACCEPT);
        assert_eq!(h.calls[0], "weapons 5");
        let mut h = Host::default();
        panel(6).handle_event(&mut h, ev::ACCEPT);
        assert_eq!(h.calls, close, "no creature, no weapons");
        let mut h = Host::default();
        panel(1).handle_event(&mut h, ev::ACCEPT);
        assert_eq!(h.calls, close);
        // A paused game stays paused.
        let mut h = Host::default();
        PadPanel { paused_before: true, ..panel(4) }.handle_event(&mut h, ev::ACCEPT);
        assert_eq!(h.calls, ["quicksave", "class 0 0", "remove"]);
    }

    /// Help (row 7): the overlay takes over the pause (the panel does not give it back) and is told the panel's.
    #[test]
    fn help_takes_the_pause_over() {
        let mut h = Host::default();
        PadPanel { paused_before: true, ..panel(7) }.handle_event(&mut h, ev::ACCEPT);
        assert_eq!(h.calls, ["help 0", "help_was true", "class 0 0", "remove"]);
        let mut h = Host::default();
        panel(7).handle_event(&mut h, ev::ACCEPT);
        assert_eq!(h.calls, ["help 0", "help_was false", "class 0 0", "remove"]);
    }

    /// Row 0 and Start (0xb): the menus request and the swallowed Esc; B, Y and the unused 0x2a close.
    #[test]
    fn menus_and_back_close() {
        let mut h = Host::default();
        panel(0).handle_event(&mut h, ev::ACCEPT);
        assert_eq!(h.calls, ["menus 2", "pause false 0", "class 0 0", "remove"]);
        let mut h = Host::default();
        panel(4).handle_event(&mut h, 0xb);
        assert_eq!(h.calls, ["swallow", "menus 2", "pause false 0", "class 0 0", "remove"]);
        for e in [ev::BACK, ev::Y] {
            let mut h = Host::default();
            panel(4).handle_event(&mut h, e);
            assert_eq!(h.calls, ["pause false 0", "class 0 0", "remove"]);
        }
        let mut h = Host::default();
        panel(4).handle_event(&mut h, 0x99);
        assert!(h.calls.is_empty());
    }

    /// : left changes back by one (two with three members), right forward by one, each
    /// refreshing the stealth row and laying out again; at the ends nothing.
    #[test]
    fn left_and_right_change_the_leader() {
        let mut h = Host { creature: Some(1), stealth_ok: true, ..Host::default() };
        let mut p = PadPanel { party: 1, party_max: 2, ..panel(1) };
        p.handle_event(&mut h, ev::LEFT);
        assert_eq!((p.party, h.calls.as_slice()), (0, ["change 2".to_string(), "ste true".to_string(), "layout".to_string()].as_slice()));
        h.calls.clear();
        p.handle_event(&mut h, 0x2f);
        assert!(h.calls.is_empty());
        p.handle_event(&mut h, 0x40);
        assert_eq!((p.party, h.calls[0].as_str()), (1, "change 1"));
        let mut p = PadPanel { party: 1, party_max: 1, ..panel(1) };
        h.calls.clear();
        p.handle_event(&mut h, ev::LEFT);
        assert_eq!(h.calls[0], "change 1", "two members: one step back is one forward");
        let mut p = PadPanel { party: 2, party_max: 2, ..panel(1) };
        h.calls.clear();
        p.handle_event(&mut h, ev::RIGHT);
        assert!(h.calls.is_empty());
    }

    struct Env(i32, [bool; 3], bool);
    impl OpenEnv for Env {
        fn solo_flag(&self) -> bool {
            self.2
        }
        fn party_len(&self) -> i32 {
            self.0
        }
        fn member(&self, i: i32) -> bool {
            self.1[i as usize]
        }
    }

    #[test]
    fn the_panel_opens_when_nothing_else_is_up_and_takes_the_pause() {
        assert!(may_open(0, 0, false));
        assert!(!may_open(1, 0, false));
        assert!(!may_open(0, 2, false));
        assert!(!may_open(0, 0, true));
        let mut h = Host { creature: Some(1), stealth_ok: false, ..Host::default() };
        let (p, shown) = open(&mut h, &Env(2, [true, true, true], false));
        assert_eq!((p.sel, p.party, p.party_max, p.paused_before, p.can_stealth), (0, 0, 1, false, false));
        assert_eq!(shown, [true, true, false], "a third column only for a third member");
        assert_eq!(h.calls, ["pause true 0", "ste false", "layout"]);
        let mut h = Host { paused: true, creature: Some(1), stealth_ok: true, ..Host::default() };
        let (p, _) = open(&mut h, &Env(3, [true, false, true], true));
        assert!(p.paused_before && p.can_stealth);
        assert_eq!(p.party_max, 2, "the highest present column");
        assert_eq!(h.calls, ["ste true", "layout"]);
        assert_eq!(row_pictures(2, true, true), ("cus_gpad_solox", "cus_gpad_solox2"));
        assert_eq!(row_pictures(2, false, true), ("cus_gpad_solo", "cus_gpad_solo2"));
        assert_eq!(row_pictures(3, false, false), ("cus_gpad_ste3", "cus_gpad_ste3"));
        assert_eq!(row_pictures(3, false, true), ("cus_gpad_ste", "cus_gpad_ste2"));
        assert_eq!(row_pictures(7, false, true), ("cus_gpad_help", "cus_gpad_help2"));
    }

    /// at 1024 by 768 (a scale of 1.0): the background at (275, 85) 600 by 597; the rows 64 by 73
    /// (0.75 of 86 and 98, truncated) from y 87 down; the party row's columns 64 + 11 apart (0.75 x 15 = 11.25
    /// + 64 = 75.25, times the column, from 500); the label 187 wide (0.75 x 250 = 187.5) and 30 high, to the left
    /// by its width and 5 (0.75 x 7 = 5.25).
    #[test]
    fn the_layout_at_the_design_size() {
        let (bg, rows) = layout((1024, 768), 1, 1);
        assert_eq!(bg, Rect { x: 275, y: 85, w: 600, h: 597 });
        assert_eq!(rows[0].button, Rect { x: 500, y: 87, w: 64, h: 73 });
        assert_eq!(rows[1].button.y, 160);
        assert_eq!(rows[2].button.y, 233);
        assert_eq!(rows[7].button.y, 87 + 7 * 73);
        let m = &rows[1].members;
        assert_eq!(m.len(), 3);
        assert_eq!(m[0].0.x, 500);
        assert_eq!(m[1].0.x, 575, "75.25 truncated");
        assert_eq!(m[2].0.x, 650, "150.5 truncated");
        assert_eq!(m[1].1, Rect { x: 575 + 8, y: 160 + 15, w: 49, h: 49 });
        assert_eq!(m.iter().map(|c| c.2).collect::<Vec<_>>(), [false, true, false]);
        assert!(!rows[3].hilight);
        let (_, rows) = layout((1024, 768), 3, 1);
        assert!(rows[3].hilight);
        assert_eq!(rows[1].hilight, false, "the party row lights its column, not itself");
        // Row 0's label: 187 wide, 500 - (187 + 5.25) = 307.75 -> 307; y = (3 x 2.5 + 40) x 0.75 + 87 = 122.625 -> 122.
        assert_eq!(rows[0].label, Rect { x: 307, y: 122, w: 187, h: 30 });
        // A larger GUI scales: 2048 x 1536 doubles the background.
        let (bg, _) = layout((2048, 1536), 0, 0);
        assert_eq!(bg, Rect { x: 550, y: 170, w: 1200, h: 1194 });
    }

    // --- the HUD's pad branches ---

    #[derive(Default)]
    struct Hud {
        calls: Vec<String>,
        slots: Vec<Option<SlotFlags>>,
        fight: Option<u32>,
        player: bool,
    }
    impl Hud {
        fn new() -> Hud {
            let on = Some(SlotFlags { focused: true, hidden: false });
            Hud { slots: vec![on; 9], player: true, ..Hud::default() }
        }
    }
    impl HudPadHost for Hud {
        fn slot(&self, slot: i32) -> Option<SlotFlags> {
            usize::try_from(slot).ok().and_then(|s| self.slots.get(s).copied().flatten())
        }
        fn set_slot_focus(&mut self, slot: i32, on: bool) {
            self.calls.push(format!("focus {slot} {on}"));
            if let Some(Some(s)) = self.slots.get_mut(slot as usize) {
                s.focused = on;
            }
        }
        fn play_click(&mut self) {
            self.calls.push("click".into());
        }
        fn play_refusal(&mut self) {
            self.calls.push("refuse".into());
        }
        fn run_slot(&mut self, target: bool, slot: i32) {
            self.calls.push(format!("run {target} {slot}"));
        }
        fn slot_entry(&mut self, target: bool, slot: i32, back: bool) {
            self.calls.push(format!("entry {target} {slot} {back}"));
        }
        fn fight_count(&self) -> Option<u32> {
            self.fight
        }
        fn cancel_fight(&mut self) {
            self.calls.push("cancel".into());
        }
        fn step_back(&mut self) {
            self.calls.push("stepback".into());
        }
        fn change_character(&mut self) {
            self.calls.push("change".into());
        }
        fn focus_control(&mut self, slot: Option<i32>) {
            self.calls.push(format!("control {slot:?}"));
        }
        fn open_custom_panel(&mut self) {
            self.calls.push("panel".into());
        }
        fn has_player_character(&self) -> bool {
            self.player
        }
    }

    /// : left from no focus starts at slot 0 and steps to 8 (nine slots around), right
    /// goes 0; the loop passes hidden slots; the slot found takes the colour and the control.
    #[test]
    fn left_and_right_move_the_focus_around_the_nine_slots() {
        let mut h = Hud::new();
        let mut f = HudFocus::default();
        f.handle_event(&mut h, ev::RIGHT);
        assert_eq!(f.0, 0);
        assert_eq!(h.calls, ["click", "focus 0 true", "control Some(0)"]);
        h.calls.clear();
        f.handle_event(&mut h, ev::RIGHT);
        assert_eq!(f.0, 1);
        assert_eq!(h.calls, ["click", "focus 0 false", "focus 1 true", "control Some(1)"]);
        let mut f = HudFocus::default();
        let mut h = Hud::new();
        f.handle_event(&mut h, ev::LEFT);
        assert_eq!(f.0, 8, "from none, left starts at 0 and goes back around to 8");
        // A hidden slot is passed.
        let mut h = Hud::new();
        h.slots[1] = Some(SlotFlags { focused: false, hidden: true });
        let mut f = HudFocus(0);
        f.handle_event(&mut h, ev::RIGHT);
        assert_eq!(f.0, 2);
        // Nothing but hidden: after nine tries the focus is back where it began and nothing is lit.
        let mut h = Hud::new();
        h.slots = vec![Some(SlotFlags { focused: false, hidden: true }); 9];
        let mut f = HudFocus(4);
        f.handle_event(&mut h, ev::RIGHT);
        assert_eq!(f.0, 4);
        assert!(!h.calls.iter().any(|c| c.starts_with("control")));
    }

    /// A: the refusal sound with no focus; a focused usable slot runs (action slot below 6, target
    /// slot above); a slot without its colour (or hidden) is refused and the focus reset.
    #[test]
    fn a_runs_the_focused_slot_or_is_refused() {
        let mut h = Hud::new();
        let mut f = HudFocus(-1);
        f.handle_event(&mut h, ev::ACCEPT);
        assert_eq!(h.calls, ["refuse"]);
        let mut h = Hud::new();
        let mut f = HudFocus(7);
        f.handle_event(&mut h, ev::ACCEPT);
        assert_eq!(h.calls, ["run true 1"]);
        let mut h = Hud::new();
        h.slots[2] = Some(SlotFlags { focused: false, hidden: false });
        let mut f = HudFocus(2);
        f.handle_event(&mut h, ev::ACCEPT);
        assert_eq!(f.0, -1);
        assert_eq!(h.calls.last().map(String::as_str), Some("refuse"));
        assert!(h.calls.iter().any(|c| c == "focus 0 false"));
    }

    /// B: with a focus it leaves it (the click, the colour off, the reset, the control none); with
    /// none it cancels the fight, or steps the queue back when the creature is in a fight with more than one.
    #[test]
    fn b_leaves_the_focus_or_cancels_the_fight() {
        let mut h = Hud::new();
        let mut f = HudFocus(3);
        f.handle_event(&mut h, ev::BACK);
        assert_eq!(f.0, -1);
        assert_eq!(h.calls[..2], ["click", "focus 3 false"]);
        assert_eq!(h.calls.last().map(String::as_str), Some("control None"));
        let mut h = Hud::new();
        HudFocus(-1).handle_event(&mut h, ev::BACK);
        assert_eq!(h.calls, ["cancel"]);
        let mut h = Hud { fight: Some(2), ..Hud::new() };
        HudFocus(-1).handle_event(&mut h, ev::BACK);
        assert_eq!(h.calls, ["stepback"]);
        let mut h = Hud { fight: Some(1), ..Hud::new() };
        HudFocus(-1).handle_event(&mut h, ev::BACK);
        assert_eq!(h.calls, ["cancel"]);
        let mut h = Hud { player: false, ..Hud::new() };
        assert!(!HudFocus(-1).handle_event(&mut h, ev::BACK));
        assert!(h.calls.is_empty());
    }

    /// X changes character, Y opens the custom panel, up and down change the focused slot's entry.
    #[test]
    fn x_y_and_the_vertical_keys() {
        let mut h = Hud::new();
        let mut f = HudFocus(4);
        f.handle_event(&mut h, ev::X);
        f.handle_event(&mut h, ev::Y);
        f.handle_event(&mut h, ev::UP);
        f.handle_event(&mut h, ev::DOWN);
        assert_eq!(h.calls, ["change", "panel", "click", "entry false 4 true", "click", "entry false 4 false"]);
        assert!(!f.handle_event(&mut h, 0x99));
    }

    #[test]
    fn slots_and_screens() {
        assert_eq!(slot_offset(0), Some(0x733c));
        assert_eq!(slot_offset(5), Some(0x733c + 5 * 0x750));
        assert_eq!(slot_offset(6), Some(0x120));
        assert_eq!(slot_offset(8), Some(0x120 + 2 * 0x750));
        assert_eq!(slot_offset(9), None);
        assert_eq!(slot_offset(-1), None);
        let screens: Vec<_> = [0xba4c, 0xbc1c, 0xbdec, 0xbfbc, 0xc18c, 0xc35c, 0xc52c, 0x5d5c, 0x1234].iter().map(|&p| screen_for_button(p)).collect();
        assert_eq!(screens, [0, 1, 2, 3, 4, 5, 6, 6, 7]);
    }

    /// : a width of 1022 or less 1.0; every further 1024 half a unit more; the y is that scale times 11.0
    /// truncated.
    #[test]
    fn the_glyph_text_sits_under_the_control_and_against_the_right_edge() {
        assert_eq!(glyph_text_position(1280, 1280, 100, 20, 200, None), (1080, 100 + 20 - 1 + 11));
        // 1022 + 1024 = 2046: n = 1, 1.5 * 11 = 16.5 -> 16; 3070: n = 2, 2.0 * 11 = 22.
        assert_eq!(glyph_text_position(2046, 800, 0, 10, 0, Some(false)).1, 10 - 1 + 16);
        assert_eq!(glyph_text_position(3070, 800, 0, 10, 0, Some(false)).1, 10 - 1 + 22);
        // Bit 9 of the options set: the y is the scale alone.
        assert_eq!(glyph_text_position(3070, 800, 50, 10, 30, Some(true)), (770, 22));
        assert_eq!(glyph_text_position(500, 800, 50, 10, 30, Some(true)).1, 11);
    }

    // --- the action menu ---

    fn entries(n: usize) -> Vec<ActionEntry> {
        (0..n).map(|i| ActionEntry { id: 100 + i as u32, name: format!("Power {i}"), count: if i == 1 { 3 } else { 1 }, icon: String::new() }).collect()
    }

    #[test]
    fn the_action_menu_labels_stacks_and_hides_the_rest() {
        let mut h = Hud::new();
        let mut f = HudFocus::default();
        let mut m = ActionMenu::default();
        assert_eq!(m.open(&mut h, &mut f, 2, &[], false), None);
        assert_eq!(m.count, 0);
        assert_eq!(m.open(&mut h, &mut f, 2, &entries(3), false), Some(true));
        assert_eq!(m.labels.len(), 32);
        assert_eq!(m.labels[0].as_deref(), Some("Power 0"));
        assert_eq!(m.labels[1].as_deref(), Some("Power 1 (3)"));
        assert_eq!(m.labels[3], None);
        assert_eq!(f.0, 2, "the focus moved to the category's slot");
        assert_eq!(m.tabs, [true, false]);
        assert!(m.up);
        assert!(m.close(), "the pause it took goes back");
        assert!(!m.up);
        let mut m = ActionMenu::default();
        assert_eq!(m.open(&mut h, &mut f, 7, &entries(1), true), Some(false));
        assert_eq!(m.tabs, [false, true]);
        assert!(!m.close());
    }

    /// : with nothing under the cursor the step is +1, so the first; then (count + step + current) % count.
    #[test]
    fn the_action_menu_cursor_wraps() {
        let mut h = Hud::new();
        let mut f = HudFocus::default();
        let mut m = ActionMenu::default();
        m.open(&mut h, &mut f, 0, &entries(3), false);
        assert_eq!(m.handle_event(ev::UP), ActionMenuOutcome::None);
        assert_eq!(m.hover, 0, "from none up still goes to the first");
        m.handle_event(ev::UP);
        assert_eq!(m.hover, 2);
        m.handle_event(ev::DOWN);
        assert_eq!(m.hover, 0);
        assert_eq!(m.handle_event(ev::ACCEPT), ActionMenuOutcome::Pick(0));
        m.hover = -1;
        assert_eq!(m.handle_event(ev::ACCEPT), ActionMenuOutcome::None);
        assert_eq!(m.handle_event(ev::BACK), ActionMenuOutcome::Close);
    }

    #[test]
    fn a_pick_remembers_the_entry() {
        let e = entries(3);
        assert_eq!(pick(2, 1, &e), Some((101, 2)));
        assert_eq!(pick(2, 3, &e), None);
        assert_eq!(pick(-1, 0, &e), None);
        let lists: [Vec<ActionEntry>; 6] = [vec![], entries(2), vec![], vec![], vec![], vec![]];
        let target: [Vec<ActionEntry>; 3] = [vec![], vec![], entries(1)];
        assert_eq!(list_for(0, &lists, &[0; 6], &target, &[0; 3]), None);
        assert_eq!(list_for(1, &lists, &[7, 8, 0, 0, 0, 0], &target, &[0; 3]).map(|(l, id)| (l.len(), id)), Some((2, 8)));
        assert_eq!(list_for(8, &lists, &[0; 6], &target, &[0, 0, 4]).map(|(l, id)| (l.len(), id)), Some((1, 4)));
        assert_eq!(list_for(9, &lists, &[0; 6], &target, &[0; 3]), None);
    }

    /// : the Menus row's request of 2 opens screen 6 on the second frame; a shown screen takes input class 2.
    #[test]
    fn the_menus_request_opens_a_screen_two_frames_later() {
        let mut request = 2;
        assert_eq!(menus_request_tick(&mut request), None);
        assert_eq!(menus_request_tick(&mut request), Some(6));
        assert_eq!(menus_request_tick(&mut request), None);
        assert_eq!(request, 0);
        let mut h = Host::default();
        menus_shown(&mut h, false);
        assert!(h.calls.is_empty());
        menus_shown(&mut h, true);
        assert_eq!(h.calls, ["class 2 1"]);
    }

    struct Screens(Vec<String>, bool);
    impl ScreenHost for Screens {
        fn show_in_game_gui(&mut self, screen: u32) -> bool {
            self.0.push(format!("show {screen}"));
            self.1
        }
        fn set_input_class(&mut self, class: u32, flag: u32) {
            self.0.push(format!("class {class} {flag}"));
        }
    }

    /// : an unarmed control does nothing; the screen is shown, and the input class taken only when it showed.
    #[test]
    fn a_menu_bar_press_shows_its_screen() {
        let mut h = Screens(vec![], true);
        assert_eq!(open_screen(&mut h, false, 0xba4c), None);
        assert!(h.0.is_empty());
        assert_eq!(open_screen(&mut h, true, 0xbdec), Some(2));
        assert_eq!(h.0, ["show 2", "class 2 1"]);
        let mut h = Screens(vec![], false);
        assert_eq!(open_screen(&mut h, true, 0x99), Some(7));
        assert_eq!(h.0, ["show 7"]);
    }
}
