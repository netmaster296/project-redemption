/// The functions the handlers call, by the game's address.
pub mod fun {
    /// CSWGuiListBox::GetSelectedControl: the selected item, 0 for none.
    pub const SELECTED_CONTROL: u32 = 0x0041_ffb0;
    /// : the feat under the point.
    pub const FEAT_AT: u32 = 0x0089_a570;
    pub const SELECT: u32 = 0x0089_c070;
    pub const SELECTED: u32 = 0x0090_8a80;
    pub const SET_STATES: u32 = 0x0089_c220;
    pub const FIRST: u32 = 0x0089_c290;
    pub const ARROW: u32 = 0x0089_c350;
    /// and CSWGuiSkillFlowChart::CreatePowerChart ( on the
    /// chart: the server stats, the level-up flag).
    pub const FEAT_ROWS: u32 = 0x0089_b320;
    pub const POWER_CHART: u32 = 0x0089_aaa0;
    /// CSWCCreature::GetServerCreature.
    pub const SERVER_CREATURE: u32 = 0x0077_d800;
    pub const IN_GAME_GUI: u32 = 0x0073_f750;
    /// SetColor.
    pub const SET_COLOR: u32 = 0x0041_7010;
    pub const POWERS_SHOW: u32 = 0x0090_8f70;
    pub const POWERS_TOGGLE: u32 = 0x0090_8e30;
    pub const FEATS_SHOW: u32 = 0x0090_b9b0;
    pub const FEATS_TOGGLE: u32 = 0x0090_b890;
    pub const POWER_INFO: u32 = 0x008a_49d0;
    pub const FEAT_INFO: u32 = 0x008a_5330;

    pub const LIST_NEW: u32 = 0x0059_33b0;
    pub const CLEAR_ROWS: u32 = 0x0089_a6e0;
    pub const TIERS: u32 = 0x0089_b100;
    pub const GET_FEAT: u32 = 0x006a_20f0;
    pub const HAS_FEAT: u32 = 0x006b_83f0;
    pub const CLASS_FEAT: u32 = 0x006f_2830;
    pub const ADD_ROW: u32 = 0x0089_bed0;
    pub const FREE: u32 = 0x0064_ddb0;

    // The screens' input handlers'.
    pub const PLAY_GUI_SOUND: u32 = 0x0041_22a0;
    /// CSWGuiPanel::HandleInputEvent.
    pub const PANEL_INPUT: u32 = 0x0040_eaa0;
    pub const FEATS_ACCEPT: u32 = 0x0090_b430;
    pub const FEATS_BACK: u32 = 0x0090_b360;
    pub const FEATS_RECOMMENDED: u32 = 0x0090_b6b0;
    pub const POWERS_ACCEPT: u32 = 0x0090_8b50;
    pub const POWERS_BACK: u32 = 0x0090_8ae0;
    pub const POWERS_RECOMMENDED: u32 = 0x0090_8cc0;
    /// : whether the close keys close the menu.
    pub const MENU_CLOSE: u32 = 0x007c_a060;
    /// CClientExoApp::SetInputClass (on the client: the class, the flag).
    pub const SET_INPUT_CLASS: u32 = 0x0073_fee0;
    /// CClientExoApp::ChangeCharacterToNextLivingPartyMember (on the client, three arguments), GetSWParty (on the client)
    /// and CSWParty::GetCharacter (on the party, one argument).
    pub const NEXT_MEMBER: u32 = 0x0074_0b80;
    pub const SW_PARTY: u32 = 0x0073_fb90;
    pub const GET_CHARACTER: u32 = 0x007e_5da0;
    pub const SET_MEMBER: u32 = 0x008a_3a80;
    pub const HAS_POWERS: u32 = 0x008a_5620;
    pub const FILL_PANE: u32 = 0x008a_3c60;
    pub const SKILL_ROWS: u32 = 0x008a_48a0;
    pub const FEATS_CHART: u32 = 0x008a_47c0;
    pub const POWERS_CHART: u32 = 0x008a_4830;
    pub const VOID_RETURN: u32 = 0x0062_3320;
    pub const LIST_CLEAR: u32 = 0x0041_d290;
    /// CSWCCreatureStats::GetClass and CSWClass::IsJedi (the
    /// class id).
    pub const GET_CLASS: u32 = 0x0084_4e40;
    pub const IS_JEDI: u32 = 0x006f_2a30;

    // The popups' gates and the show and draw functions'.
    /// CSWGuiPanel::virtual method (the base OnPanelAdded) and CSWGuiPanel::Draw (one argument), on the screen.
    pub const PANEL_ADDED: u32 = 0x0040_f3c0;
    pub const PANEL_DRAW: u32 = 0x0040_ec90;
    /// (on the client: the tutorial, two volumes, 0): whether the tutorial box was shown (hud_callbacks.rs
    /// `queue_tutorial`).
    pub const CLIENT_TUTORIAL: u32 = 0x0074_0a20;
    /// CSWGuiMessageBox::SetCallback (on the box: the target, the function, its argument).
    pub const SET_CALLBACK: u32 = 0x0075_ca30;
    /// The feats screen's popup and the powers screen's, on the screen with one argument.
    pub const FEATS_POPUP: u32 = 0x0090_ae20;
    pub const POWERS_POPUP: u32 = 0x0090_84f0;
    /// CClientExoApp::SetPausedByCombat (on the client: three arguments) and CSWGuiManager::AddPanel (the panel, the
    /// layer, modal).
    pub const SET_PAUSED_BY_COMBAT: u32 = 0x0074_0350;
    pub const ADD_PANEL: u32 = 0x0041_0530;
    /// CSWGuiTextParams::SetText (a CExoString *) and SetStrRef, on a control's text params.
    pub const SET_TEXT: u32 = 0x0041_6e30;
    pub const SET_STRREF: u32 = 0x0041_6ea0;
    pub const ADD_GLYPH: u32 = 0x0076_0ea0;
    /// (on the powers screen: the power, the state byte's address): the power's state; CSWSpellArray::GetSpell
    /// (on the powers screen: the description's strref).
    pub const POWER_STATE: u32 = 0x0090_92d0;
    pub const GET_SPELL: u32 = 0x006c_1450;
    pub const POWERS_DESC_BOX: u32 = 0x0090_9b80;
}

pub const HIGHLIGHT: u32 = 0x00a7_fdac;

/// What a call is made on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum On {
    /// The screen itself.
    Screen,
    /// The screen's member at this offset (its list, its chart, a label's text params).
    Member(u32),
    /// The object held in the screen's dword at this offset.
    Held(u32),
    /// An object a call answered (the list's selected row, the server creature).
    Object(u32),
    /// The client's internal.
    Client,
    /// No object.
    Static,
}

/// What the handlers call out to, and the memory they read.
pub trait Host {
    fn call(&mut self, function: u32, on: On, args: &[u32]) -> u32;
    /// The screen's dword at `at`.
    fn word(&mut self, at: u32) -> u32;
    /// The dword at an address an answer gave.
    fn read(&mut self, address: u32) -> u32;
    /// The byte at an address an answer gave.
    fn byte(&mut self, address: u32) -> u8;
    /// A virtual call through `on`'s dispatch table at `slot`.
    fn vcall(&mut self, on: On, slot: u32, args: &[u32]) -> u32;
    /// The screen's dword at `at` written.
    fn store(&mut self, at: u32, value: u32);
    /// The byte at an address an answer gave written.
    fn write_byte(&mut self, address: u32, value: u8);
    /// The screen's own address (a callback's target, a member passed by address).
    fn screen(&mut self) -> u32;
}

/// A screen's list of chart rows and its chart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub list: u32,
    pub chart: u32,
}

pub const POWERS: Layout = Layout { list: 0xbf8, chart: 0x1bf8 };
pub const FEATS: Layout = Layout { list: 0x15c8, chart: 0x1bf4 };
/// CSWGuiInGameAbilities' list (LB_ABILITY), its powers chart and its feats chart; its creature.
pub const ABILITY_LIST: u32 = 0x40bc;
pub const ABILITY_POWERS: u32 = 0x4874;
pub const ABILITY_FEATS: u32 = 0x4884;
pub const ABILITY_CREATURE: u32 = 0x4870;
/// The in-game GUI's pane byte and the server creature's stats pointer.
pub const PANE: u32 = 0xfc0;
pub const STATS: u32 = 0x1198;
pub const FEATS_DESC: u32 = 0x18b8;
pub const POWERS_DESC: u32 = 0xee8;
pub const ABILITY_DESC: u32 = 0x43ac;
pub const MANAGER: u32 = 0x1c;
pub const BTN_POWERS_FLAGS: u32 = 0x2d5c + 0x48;
pub const LOCAL_X: u32 = 0x84;
pub const LOCAL_Y: u32 = 0x88;

/// The feat under the press in the list's selected row: GetSelectedControl, then on it with the point the
/// list noted.
fn feat_pressed(h: &mut impl Host, list: u32) -> u32 {
    let item = h.call(fun::SELECTED_CONTROL, On::Member(list), &[]);
    let y = h.word(list + LOCAL_Y);
    let x = h.word(list + LOCAL_X);
    h.call(fun::FEAT_AT, On::Object(item), &[x, y])
}

pub fn pressed(h: &mut impl Host, l: Layout, show: u32) {
    let feat = feat_pressed(h, l.list);
    h.call(fun::SELECT, On::Member(l.chart), &[feat]);
    h.call(show, On::Screen, &[feat & 0xffff]);
}

pub fn double_clicked(h: &mut impl Host, l: Layout, act: u32) {
    let selected = h.call(fun::SELECTED, On::Member(l.chart), &[]);
    let feat = feat_pressed(h, l.list);
    if feat == selected {
        h.call(act, On::Screen, &[feat & 0xffff]);
    }
}

/// The in-game GUI's pane byte, through GetInGameGui.
fn pane(h: &mut impl Host) -> u8 {
    let gui = h.call(fun::IN_GAME_GUI, On::Client, &[]);
    h.byte(gui.wrapping_add(PANE))
}

pub fn abilities_pressed(h: &mut impl Host) {
    let item = h.call(fun::SELECTED_CONTROL, On::Member(ABILITY_LIST), &[]);
    for (want, chart, show) in [(1u8, ABILITY_POWERS, fun::POWER_INFO), (2, ABILITY_FEATS, fun::FEAT_INFO)] {
        if pane(h) != want {
            continue;
        }
        let y = h.word(ABILITY_LIST + LOCAL_Y);
        let x = h.word(ABILITY_LIST + LOCAL_X);
        let feat = h.call(fun::FEAT_AT, On::Object(item), &[x, y]);
        h.call(fun::SELECT, On::Member(chart), &[feat]);
        h.call(show, On::Screen, &[feat & 0xffff]);
        return;
    }
}

pub fn abilities_colour(h: &mut impl Host) {
    let at = match pane(h) {
        0 => 0x30a4,
        1 => 0x2ed4,
        2 => 0x2d04,
        _ => return,
    };
    h.call(fun::SET_COLOR, On::Member(at), &[HIGHLIGHT]);
}

pub fn abilities_chart(h: &mut impl Host, powers: bool) {
    if h.word(ABILITY_CREATURE) == 0 {
        return;
    }
    let creature = h.call(fun::SERVER_CREATURE, On::Held(ABILITY_CREATURE), &[]);
    let stats = h.read(creature.wrapping_add(STATS));
    if powers {
        h.call(fun::POWER_CHART, On::Member(ABILITY_POWERS), &[stats, 0]);
    } else {
        h.call(fun::FEAT_ROWS, On::Member(ABILITY_FEATS), &[stats]);
    }
    let chart = if powers { ABILITY_POWERS } else { ABILITY_FEATS };
    h.call(fun::SET_STATES, On::Member(chart), &[6]);
    h.call(fun::FIRST, On::Member(chart), &[]);
}

fn sound(h: &mut impl Host, n: u32) {
    h.call(fun::PLAY_GUI_SOUND, On::Held(MANAGER), &[n]);
}

/// A chart screen's handler's own functions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChartScreen {
    pub chart: u32,
    pub desc: u32,
    pub accept: u32,
    pub back: u32,
    pub recommended: u32,
    pub toggle: u32,
    pub show: u32,
    /// The feats screen sounds before its 0x29 picks, the powers screen after.
    pub sound_first: bool,
}

/// CSWGuiFeatsCharGen's.
pub const FEATS_SCREEN: ChartScreen = ChartScreen {
    chart: FEATS.chart,
    desc: FEATS_DESC,
    accept: fun::FEATS_ACCEPT,
    back: fun::FEATS_BACK,
    recommended: fun::FEATS_RECOMMENDED,
    toggle: fun::FEATS_TOGGLE,
    show: fun::FEATS_SHOW,
    sound_first: true,
};
/// CSWGuiPowersLevelUp's.
pub const POWERS_SCREEN: ChartScreen = ChartScreen {
    chart: POWERS.chart,
    desc: POWERS_DESC,
    accept: fun::POWERS_ACCEPT,
    back: fun::POWERS_BACK,
    recommended: fun::POWERS_RECOMMENDED,
    toggle: fun::POWERS_TOGGLE,
    show: fun::POWERS_SHOW,
    sound_first: false,
};

pub fn chart_input(h: &mut impl Host, s: ChartScreen, event: u32, value: u32) {
    if value != 0 {
        match event {
            0x27 | 0x2d => {
                sound(h, 0);
                h.call(s.accept, On::Screen, &[]);
            }
            0x28 | 0x2e => {
                sound(h, 0);
                h.call(s.back, On::Screen, &[]);
            }
            0x29 => {
                if s.sound_first {
                    sound(h, 0);
                }
                let feat = h.call(fun::SELECTED, On::Member(s.chart), &[]);
                h.call(s.toggle, On::Screen, &[feat]);
                if !s.sound_first {
                    sound(h, 0);
                }
            }
            0x2a => {
                sound(h, 0);
                h.call(s.recommended, On::Screen, &[]);
            }
            0x2f | 0x30 | 0x31 | 0x32 | 0x3d | 0x3e | 0x3f | 0x40 => {
                let feat = h.call(fun::ARROW, On::Member(s.chart), &[event]);
                h.call(s.show, On::Screen, &[feat]);
            }
            0x39 => {
                h.vcall(On::Member(s.desc), 0x3c, &[0x31, 1]);
            }
            0x3a => {
                h.vcall(On::Member(s.desc), 0x3c, &[0x32, 1]);
            }
            _ => {}
        }
    }
    h.call(fun::PANEL_INPUT, On::Screen, &[event, value]);
}

/// The next living party member made the client's character, then the screen's member set to it.
fn next_member(h: &mut impl Host) {
    sound(h, 1);
    h.call(fun::NEXT_MEMBER, On::Client, &[0, 0, 1]);
    let party = h.call(fun::SW_PARTY, On::Client, &[]);
    let character = h.call(fun::GET_CHARACTER, On::Object(party), &[0]);
    h.call(fun::SET_MEMBER, On::Screen, &[character]);
}

pub fn abilities_input(h: &mut impl Host, event: u32, value: u32) {
    if value != 0 {
        match event {
            0x28 | 0x2d | 0x2e | 0xdf => {
                let gui = h.call(fun::IN_GAME_GUI, On::Client, &[]);
                if h.call(fun::MENU_CLOSE, On::Object(gui), &[0]) != 0 {
                    h.call(fun::SET_INPUT_CLASS, On::Client, &[0, 1]);
                }
            }
            0x29 => {
                sound(h, 1);
                let next = match pane(h) {
                    0 => Some(if h.call(fun::HAS_POWERS, On::Screen, &[]) == 0 { 2 } else { 1 }),
                    1 => Some(2),
                    2 => Some(0),
                    _ => None,
                };
                if let Some(next) = next {
                    let gui = h.call(fun::IN_GAME_GUI, On::Client, &[]);
                    h.write_byte(gui.wrapping_add(PANE), next);
                }
                h.call(fun::FILL_PANE, On::Screen, &[]);
            }
            0x2a => next_member(h),
            0xce => {
                next_member(h);
                h.call(fun::VOID_RETURN, On::Screen, &[]);
            }
            0x2f | 0x30 | 0x3f | 0x40 | 0x31 | 0x32 | 0x3d | 0x3e => {
                if matches!(event, 0x2f | 0x30 | 0x3f | 0x40) && pane(h) != 0 {
                    sound(h, 1);
                }
                if pane(h) == 1 {
                    let power = h.call(fun::ARROW, On::Member(ABILITY_POWERS), &[event]);
                    h.call(fun::POWER_INFO, On::Screen, &[power]);
                } else if pane(h) == 2 {
                    let feat = h.call(fun::ARROW, On::Member(ABILITY_FEATS), &[event]);
                    h.call(fun::FEAT_INFO, On::Screen, &[feat]);
                }
            }
            0x39 => {
                h.vcall(On::Member(ABILITY_DESC), 0x3c, &[0x31, 1]);
            }
            0x3a => {
                h.vcall(On::Member(ABILITY_DESC), 0x3c, &[0x32, 1]);
            }
            _ => {}
        }
    }
    h.call(fun::PANEL_INPUT, On::Screen, &[event, value]);
}

pub fn abilities_member(h: &mut impl Host, creature: u32) {
    h.store(ABILITY_CREATURE, creature);
    if h.word(ABILITY_CREATURE) == 0 {
        return;
    }
    h.call(fun::LIST_CLEAR, On::Member(ABILITY_LIST), &[]);
    h.call(fun::FEATS_CHART, On::Screen, &[]);
    h.call(fun::SKILL_ROWS, On::Screen, &[]);
    let stats = h.read(creature.wrapping_add(0x310));
    let count = h.byte(stats.wrapping_add(0x32));
    let class = h.call(fun::GET_CLASS, On::Object(stats), &[(count as u32).wrapping_sub(1)]);
    if h.call(fun::IS_JEDI, On::Static, &[class & 0xff]) != 0 {
        h.call(fun::POWERS_CHART, On::Screen, &[]);
        let f = h.word(BTN_POWERS_FLAGS);
        h.store(BTN_POWERS_FLAGS, (f & !2) | 2);
    } else {
        let f = h.word(BTN_POWERS_FLAGS);
        h.store(BTN_POWERS_FLAGS, f & !2);
        if pane(h) == 1 {
            let gui = h.call(fun::IN_GAME_GUI, On::Client, &[]);
            h.write_byte(gui.wrapping_add(PANE), 0);
        }
    }
    h.call(fun::FILL_PANE, On::Screen, &[]);
}

/// Abilities screen refresh: sets the client party's active character as the screen's member
/// (GetSWParty, GetCharacter(0)).
pub fn abilities_refresh(h: &mut impl Host) {
    let party = h.call(fun::SW_PARTY, On::Client, &[]);
    let character = h.call(fun::GET_CHARACTER, On::Object(party), &[0]);
    h.call(fun::SET_MEMBER, On::Screen, &[character]);
}

pub fn abilities_removed(h: &mut impl Host) {
    h.call(fun::LIST_CLEAR, On::Member(ABILITY_LIST), &[]);
    h.call(fun::CLEAR_ROWS, On::Member(ABILITY_POWERS), &[]);
    h.call(fun::CLEAR_ROWS, On::Member(ABILITY_FEATS), &[]);
}

pub const RULES: u32 = 0x00a1_b4d0;
/// The colour globals the screens copy and name: the normal green, the dark green and the
/// 0.35 grey.
pub const NORMAL_GLOBAL: u32 = 0x00a7_fe24;
pub const DARK_GLOBAL: u32 = 0x00a7_fde8;
pub const GREY_GLOBAL: u32 = 0x00a7_fd70;
/// The pad glyph puts on a button (0x78).
pub const GLYPH: u32 = 0x78;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SelectButton {
    pub button: u32,
    pub text: u32,
    pub colour: u32,
    pub add: u32,
    pub remove: u32,
    pub mode: u32,
}

pub const FEATS_SELECT: SelectButton = SelectButton { button: 0x1168, text: 0x12e0, colour: 0x1200, add: 0x1be4, remove: 0x1bec, mode: 0x1c04 };
pub const POWERS_SELECT: SelectButton = SelectButton { button: 0x13a8, text: 0x1520, colour: 0x1440, add: 0x1bb8, remove: 0x1bc0, mode: 0x1c08 };

/// The three colour dwords copied from a global to the screen's `at`.
fn copy_colour(h: &mut impl Host, at: u32, global: u32) {
    for k in 0..3 {
        let v = h.read(global + 4 * k);
        h.store(at + 4 * k, v);
    }
}

/// BTN_SELECT's text from the screen's member `text`, its colour from the global `colour`.
fn select_text(h: &mut impl Host, b: SelectButton, text: u32, colour: u32) {
    let s = h.screen();
    h.call(fun::SET_TEXT, On::Member(b.text), &[s.wrapping_add(text)]);
    h.call(fun::SET_COLOR, On::Member(b.text), &[colour]);
}

pub fn popup_added(h: &mut impl Host, powers: bool) {
    h.call(fun::PANEL_ADDED, On::Screen, &[]);
    let (flag, bit, tutorial, popup) = if powers { (0x1bb4, 0, 0x13, fun::POWERS_POPUP) } else { (0x1be0, 2, 0x12, fun::FEATS_POPUP) };
    if (h.word(flag) >> bit) & 1 == 0 {
        return;
    }
    if h.call(fun::CLIENT_TUTORIAL, On::Client, &[tutorial, 0x7f00_0000, 0x7f00_0000, 0]) == 0 {
        h.call(popup, On::Screen, &[0]);
    } else {
        let gui = h.call(fun::IN_GAME_GUI, On::Client, &[]);
        let tutorial_box = h.read(gui.wrapping_add(0xb0));
        let s = h.screen();
        h.call(fun::SET_CALLBACK, On::Object(tutorial_box), &[s, popup, 0]);
    }
}

pub fn feats_popup(h: &mut impl Host) {
    if h.word(0x1be0) & 1 == 0 {
        h.call(fun::SET_PAUSED_BY_COMBAT, On::Client, &[0, 2, 0]);
    }
    let gui = h.call(fun::IN_GAME_GUI, On::Client, &[]);
    let skill_info = h.read(gui.wrapping_add(0xac));
    h.call(fun::ADD_PANEL, On::Held(MANAGER), &[skill_info, 1, 1]);
}

pub fn power_shown(h: &mut impl Host, power: u32) {
    let b = POWERS_SELECT;
    let s = h.screen();
    h.call(fun::POWER_STATE, On::Screen, &[power, s.wrapping_add(b.mode)]);
    h.store(0x1bb0, power);
    let rules = h.read(RULES);
    let spells = h.read(rules.wrapping_add(0x104));
    let spell = h.call(fun::GET_SPELL, On::Object(spells), &[power]);
    match h.word(b.mode) & 0xff {
        0 | 1 => {
            let text = if h.word(b.mode) & 0xff == 0 { b.add } else { b.remove };
            select_text(h, b, text, NORMAL_GLOBAL);
            copy_colour(h, b.colour, DARK_GLOBAL);
            h.call(fun::ADD_GLYPH, On::Member(b.button), &[GLYPH]);
        }
        2 | 4 => {
            select_text(h, b, b.remove, NORMAL_GLOBAL);
            copy_colour(h, b.colour, GREY_GLOBAL);
        }
        3 => {
            select_text(h, b, b.add, DARK_GLOBAL);
            copy_colour(h, b.colour, GREY_GLOBAL);
        }
        _ => {}
    }
    let name = h.read(spell.wrapping_add(0xc));
    h.call(fun::SET_STRREF, On::Member(0xba0), &[name]);
    let description = h.read(spell.wrapping_add(0x10));
    h.call(fun::POWERS_DESC_BOX, On::Screen, &[description]);
}

pub fn select_drawn(h: &mut impl Host, powers: bool, arg: u32) {
    let b = if powers { POWERS_SELECT } else { FEATS_SELECT };
    let mode = h.word(b.mode) & 0xff;
    let (text, glyph) = match (powers, mode) {
        (true, 2 | 4) => (Some(b.remove), true),
        (true, 3) => (Some(b.add), false),
        (false, 2 | 3) => (Some(b.remove), true),
        (false, 4) => (Some(b.add), false),
        _ => (None, false),
    };
    if let Some(text) = text {
        select_text(h, b, text, DARK_GLOBAL);
        copy_colour(h, b.colour, GREY_GLOBAL);
        if glyph {
            h.call(fun::ADD_GLYPH, On::Member(b.button), &[GLYPH]);
        }
    }
    h.call(fun::PANEL_DRAW, On::Screen, &[arg]);
}

/// What asks of the creature and the rules.
pub trait RowsHost {
    /// : the local list made.
    fn list_new(&mut self);
    /// : the chart's rows deleted.
    fn clear_rows(&mut self);
    /// : the feats by tiers (no prerequisite first).
    fn tiers(&mut self) -> Vec<u16>;
    fn feat(&mut self, feat: u16) -> Option<[u16; 2]>;
    /// CSWSCreatureStats::HasFeat on the stats.
    fn has_feat(&mut self, feat: u16) -> bool;
    /// on the record of class `class` (the rules' classes + class * 0x238): the class's own feat list holds it.
    fn class_feat(&mut self, class: u8, feat: u16) -> bool;
    /// : a row of three ids.
    fn add_row(&mut self, feats: [u32; 3]);
    /// The local list's Free.
    fn free(&mut self);
}

pub fn feat_rows(h: &mut impl RowsHost, last_class: u8) {
    h.list_new();
    h.clear_rows();
    let tiers = h.tiers();
    for (i, &feat) in tiers.iter().enumerate() {
        let record = h.feat(feat);
        if feat == 0xcf || feat == 0xee {
            continue;
        }
        let Some(record) = record else { continue };
        if record[0] != 0xffff {
            break;
        }
        if !h.has_feat(feat) {
            continue;
        }
        let (mut second, mut third) = (super_none(), super_none());
        let mut k = i;
        loop {
            k += 1;
            if k >= tiers.len() || (second != super_none() && third != super_none()) {
                break;
            }
            let next = tiers[k];
            if !h.has_feat(next) {
                continue;
            }
            let Some(r) = h.feat(next) else { continue };
            if r[0] != feat {
                continue;
            }
            if !(h.class_feat(last_class, next) || h.has_feat(next)) {
                continue;
            }
            if r[1] == 0xffff {
                second = next as u32;
            } else {
                third = next as u32;
            }
        }
        h.add_row([feat as u32, second, third]);
    }
    h.free();
}

const fn super_none() -> u32 {
    crate::flow_chart::NO_FEAT
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A host that logs every call and answers from small tables.
    #[derive(Default)]
    struct Log {
        calls: Vec<(u32, On, Vec<u32>)>,
        answers: Vec<(u32, u32)>,
        words: Vec<(u32, u32)>,
        bytes: Vec<(u32, u8)>,
    }

    impl Host for Log {
        fn call(&mut self, function: u32, on: On, args: &[u32]) -> u32 {
            self.calls.push((function, on, args.to_vec()));
            self.answers.iter().find(|a| a.0 == function).map_or(0, |a| a.1)
        }
        fn word(&mut self, at: u32) -> u32 {
            self.words.iter().find(|w| w.0 == at).map_or(0, |w| w.1)
        }
        fn read(&mut self, address: u32) -> u32 {
            self.words.iter().find(|w| w.0 == address).map_or(0, |w| w.1)
        }
        fn byte(&mut self, address: u32) -> u8 {
            self.bytes.iter().find(|b| b.0 == address).map_or(0, |b| b.1)
        }
        fn vcall(&mut self, on: On, slot: u32, args: &[u32]) -> u32 {
            self.calls.push((0xf000_0000 | slot, on, args.to_vec()));
            0
        }
        fn store(&mut self, at: u32, value: u32) {
            self.words.retain(|w| w.0 != at);
            self.words.push((at, value));
            self.calls.push((0xe000_0000, On::Member(at), vec![value]));
        }
        fn write_byte(&mut self, address: u32, value: u8) {
            self.bytes.retain(|b| b.0 != address);
            self.bytes.push((address, value));
            self.calls.push((0xd000_0000, On::Object(address), vec![value as u32]));
        }
        fn screen(&mut self) -> u32 {
            0x10_0000
        }
    }

    #[test]
    fn a_press_selects_and_shows_the_cell() {
        let mut h = Log { answers: vec![(fun::SELECTED_CONTROL, 0x5000), (fun::FEAT_AT, 0x1_0007)], words: vec![(0xc7c, 11), (0xc80, 22)], ..Log::default() };
        pressed(&mut h, POWERS, fun::POWERS_SHOW);
        assert_eq!(
            h.calls,
            vec![
                (fun::SELECTED_CONTROL, On::Member(0xbf8), vec![]),
                (fun::FEAT_AT, On::Object(0x5000), vec![11, 22]),
                (fun::SELECT, On::Member(0x1bf8), vec![0x1_0007]),
                (fun::POWERS_SHOW, On::Screen, vec![7]),
            ]
        );
    }

    /// : first, then the cell under the press; BTN_SELECT's handler only when they are equal.
    #[test]
    fn a_double_click_acts_on_the_selected_cell_only() {
        for (selected, under, acts) in [(5u32, 5u32, true), (5, 6, false), (0xffff_ffff, 0xffff_ffff, true)] {
            let mut h = Log { answers: vec![(fun::SELECTED, selected), (fun::SELECTED_CONTROL, 0x6000), (fun::FEAT_AT, under)], ..Log::default() };
            double_clicked(&mut h, FEATS, fun::FEATS_TOGGLE);
            assert_eq!(h.calls[0], (fun::SELECTED, On::Member(0x1bf4), vec![]));
            assert_eq!(h.calls[1], (fun::SELECTED_CONTROL, On::Member(0x15c8), vec![]));
            assert_eq!(h.calls.len(), if acts { 4 } else { 3 });
            if acts {
                assert_eq!(h.calls[3], (fun::FEATS_TOGGLE, On::Screen, vec![under & 0xffff]));
            }
        }
    }

    /// : pane 1 the powers chart and, pane 2 the feats chart and, the in-game GUI
    /// asked once for pane 1 and twice otherwise; the skills pane nothing after the selected row and the two asks.
    #[test]
    fn the_abilities_press_goes_by_the_pane() {
        for (p, chart, show, asks) in [(1u8, Some(ABILITY_POWERS), fun::POWER_INFO, 1), (2, Some(ABILITY_FEATS), fun::FEAT_INFO, 2), (0, None, 0, 2), (7, None, 0, 2)] {
            let mut h = Log { answers: vec![(fun::IN_GAME_GUI, 0x9000), (fun::SELECTED_CONTROL, 0x7000), (fun::FEAT_AT, 0x33)], bytes: vec![(0x9fc0, p)], ..Log::default() };
            abilities_pressed(&mut h);
            assert_eq!(h.calls[0], (fun::SELECTED_CONTROL, On::Member(0x40bc), vec![]));
            assert_eq!(h.calls.iter().filter(|c| c.0 == fun::IN_GAME_GUI).count(), asks, "pane {p}");
            match chart {
                Some(chart) => {
                    let n = h.calls.len();
                    assert_eq!(h.calls[n - 2], (fun::SELECT, On::Member(chart), vec![0x33]));
                    assert_eq!(h.calls[n - 1], (show, On::Screen, vec![0x33]));
                }
                None => assert_eq!(h.calls.len(), 1 + asks),
            }
        }
    }

    /// : the highlight colour on the pane's button text, nothing for another pane byte.
    #[test]
    fn the_pane_button_takes_the_highlight() {
        for (p, at) in [(0u8, Some(0x30a4)), (1, Some(0x2ed4)), (2, Some(0x2d04)), (3, None)] {
            let mut h = Log { answers: vec![(fun::IN_GAME_GUI, 0x9000)], bytes: vec![(0x9fc0, p)], ..Log::default() };
            abilities_colour(&mut h);
            assert_eq!(h.calls.len(), 1 + usize::from(at.is_some()));
            if let Some(at) = at {
                assert_eq!(h.calls[1], (fun::SET_COLOR, On::Member(at), vec![0xa7fdac]));
            }
        }
    }

    #[test]
    fn the_panes_charts_are_built_from_the_server_stats() {
        let mut h = Log::default();
        abilities_chart(&mut h, false);
        assert!(h.calls.is_empty());
        for powers in [false, true] {
            let mut h = Log { answers: vec![(fun::SERVER_CREATURE, 0x8000)], words: vec![(0x4870, 0x4444), (0x8000 + 0x1198, 0x5555)], ..Log::default() };
            abilities_chart(&mut h, powers);
            let chart = if powers { 0x4874 } else { 0x4884 };
            let build = if powers { (fun::POWER_CHART, On::Member(chart), vec![0x5555, 0]) } else { (fun::FEAT_ROWS, On::Member(chart), vec![0x5555]) };
            assert_eq!(h.calls, vec![(fun::SERVER_CREATURE, On::Held(0x4870), vec![]), build, (fun::SET_STATES, On::Member(chart), vec![6]), (fun::FIRST, On::Member(chart), vec![])]);
        }
    }

    fn functions(h: &Log) -> Vec<u32> {
        h.calls.iter().map(|c| c.0).collect()
    }

    #[test]
    fn the_chart_screens_take_the_games_events() {
        let sound = fun::PLAY_GUI_SOUND;
        let input = fun::PANEL_INPUT;
        let mut h = Log { answers: vec![(fun::SELECTED, 9)], ..Log::default() };
        chart_input(&mut h, FEATS_SCREEN, 0x29, 1);
        assert_eq!(functions(&h), vec![sound, fun::SELECTED, fun::FEATS_TOGGLE, input]);
        assert_eq!(h.calls[2].2, vec![9]);
        let mut h = Log { answers: vec![(fun::SELECTED, 9)], ..Log::default() };
        chart_input(&mut h, POWERS_SCREEN, 0x29, 1);
        assert_eq!(functions(&h), vec![fun::SELECTED, fun::POWERS_TOGGLE, sound, input]);
        for (event, own) in [(0x27, fun::FEATS_ACCEPT), (0x2d, fun::FEATS_ACCEPT), (0x28, fun::FEATS_BACK), (0x2e, fun::FEATS_BACK), (0x2a, fun::FEATS_RECOMMENDED)] {
            let mut h = Log::default();
            chart_input(&mut h, FEATS_SCREEN, event, 1);
            assert_eq!(functions(&h), vec![sound, own, input], "{event:#x}");
            assert_eq!(h.calls[0], (sound, On::Held(0x1c), vec![0]));
        }
        for event in [0x2f, 0x30, 0x31, 0x32, 0x3d, 0x3e, 0x3f, 0x40] {
            let mut h = Log { answers: vec![(fun::ARROW, 0x1_0004)], ..Log::default() };
            chart_input(&mut h, POWERS_SCREEN, event, 1);
            assert_eq!(h.calls, vec![(fun::ARROW, On::Member(0x1bf8), vec![event]), (fun::POWERS_SHOW, On::Screen, vec![0x1_0004]), (input, On::Screen, vec![event, 1])]);
        }
        let mut h = Log::default();
        chart_input(&mut h, FEATS_SCREEN, 0x3a, 1);
        assert_eq!(h.calls[0], (0xf000_003c, On::Member(0x18b8), vec![0x32, 1]));
        let mut h = Log::default();
        chart_input(&mut h, POWERS_SCREEN, 0x39, 1);
        assert_eq!(h.calls[0], (0xf000_003c, On::Member(0xee8), vec![0x31, 1]));
        let mut h = Log::default();
        chart_input(&mut h, FEATS_SCREEN, 0x29, 0);
        assert_eq!(h.calls, vec![(input, On::Screen, vec![0x29, 0])]);
    }

    #[test]
    fn the_abilities_screen_takes_the_games_events() {
        let gui = |p: u8| Log { answers: vec![(fun::IN_GAME_GUI, 0x9000), (fun::HAS_POWERS, 1)], bytes: vec![(0x9fc0, p)], ..Log::default() };
        for (p, powers, next) in [(0u8, true, 1u8), (0, false, 2), (1, true, 2), (2, true, 0)] {
            let mut h = gui(p);
            if !powers {
                h.answers.retain(|a| a.0 != fun::HAS_POWERS);
            }
            abilities_input(&mut h, 0x29, 1);
            assert_eq!(h.bytes.iter().find(|b| b.0 == 0x9fc0).map(|b| b.1), Some(next), "pane {p}");
            let f = functions(&h);
            assert_eq!(f[0], fun::PLAY_GUI_SOUND);
            assert_eq!(&f[f.len() - 2..], &[fun::FILL_PANE, fun::PANEL_INPUT]);
            assert_eq!(f.contains(&fun::HAS_POWERS), p == 0);
        }
        // A pane byte of another value: no write, the fill still.
        let mut h = gui(5);
        abilities_input(&mut h, 0x29, 1);
        assert!(!h.calls.iter().any(|c| c.0 == 0xd000_0000));
        for event in [0x2a, 0xce] {
            let mut h = Log { answers: vec![(fun::SW_PARTY, 0x7700), (fun::GET_CHARACTER, 0x6600)], ..Log::default() };
            abilities_input(&mut h, event, 1);
            let mut want = vec![
                (fun::PLAY_GUI_SOUND, On::Held(0x1c), vec![1]),
                (fun::NEXT_MEMBER, On::Client, vec![0, 0, 1]),
                (fun::SW_PARTY, On::Client, vec![]),
                (fun::GET_CHARACTER, On::Object(0x7700), vec![0]),
                (fun::SET_MEMBER, On::Screen, vec![0x6600]),
            ];
            if event == 0xce {
                want.push((fun::VOID_RETURN, On::Screen, vec![]));
            }
            want.push((fun::PANEL_INPUT, On::Screen, vec![event, 1]));
            assert_eq!(h.calls, want, "{event:#x}");
        }
        // Left on the powers pane: sound 1, the powers chart, up on the skills pane: nothing but the asks.
        let mut h = gui(1);
        h.answers.push((fun::ARROW, 0x44));
        abilities_input(&mut h, 0x2f, 1);
        let f = functions(&h);
        assert_eq!(f, vec![fun::IN_GAME_GUI, fun::PLAY_GUI_SOUND, fun::IN_GAME_GUI, fun::ARROW, fun::POWER_INFO, fun::PANEL_INPUT]);
        assert_eq!(h.calls[3].1, On::Member(0x4874));
        let mut h = gui(2);
        h.answers.push((fun::ARROW, 0x45));
        abilities_input(&mut h, 0x32, 1);
        assert_eq!(functions(&h), vec![fun::IN_GAME_GUI, fun::IN_GAME_GUI, fun::ARROW, fun::FEAT_INFO, fun::PANEL_INPUT]);
        let mut h = gui(0);
        abilities_input(&mut h, 0x30, 1);
        assert_eq!(functions(&h), vec![fun::IN_GAME_GUI, fun::IN_GAME_GUI, fun::IN_GAME_GUI, fun::PANEL_INPUT]);
        // The close keys: on the in-game GUI, SetInputClass(0, 1) when it answers nonzero.
        for (agrees, n) in [(1u32, 4usize), (0, 3)] {
            let mut h = gui(0);
            h.answers.push((fun::MENU_CLOSE, agrees));
            abilities_input(&mut h, 0xdf, 1);
            assert_eq!(h.calls.len(), n);
            assert_eq!(h.calls[1], (fun::MENU_CLOSE, On::Object(0x9000), vec![0]));
        }
        let mut h = gui(0);
        abilities_input(&mut h, 0x39, 1);
        assert_eq!(h.calls[0], (0xf000_003c, On::Member(0x43ac), vec![0x31, 1]));
    }

    #[test]
    fn the_abilities_member_refresh_and_close() {
        let mut h = Log::default();
        abilities_member(&mut h, 0);
        assert_eq!(h.calls, vec![(0xe000_0000, On::Member(0x4870), vec![0])]);
        for jedi in [true, false] {
            let mut h = Log {
                answers: vec![(fun::GET_CLASS, 0x1_0003), (fun::IN_GAME_GUI, 0x9000)],
                words: vec![(0x5000 + 0x310, 0x6000), (0x2da4, 0xffff_ffff)],
                bytes: vec![(0x6032, 2), (0x9fc0, 1)],
                ..Log::default()
            };
            if jedi {
                h.answers.push((fun::IS_JEDI, 1));
            }
            abilities_member(&mut h, 0x5000);
            let f = functions(&h);
            assert_eq!(&f[..5], &[0xe000_0000, fun::LIST_CLEAR, fun::FEATS_CHART, fun::SKILL_ROWS, fun::GET_CLASS]);
            assert_eq!(h.calls[4], (fun::GET_CLASS, On::Object(0x6000), vec![1]));
            assert_eq!(h.calls[5], (fun::IS_JEDI, On::Static, vec![3]));
            assert_eq!(*f.last().unwrap(), fun::FILL_PANE);
            assert_eq!(f.contains(&fun::POWERS_CHART), jedi);
            let flags = h.words.iter().find(|w| w.0 == 0x2da4).unwrap().1;
            assert_eq!(flags & 2 != 0, jedi);
            // Not a Jedi on the powers pane: back to the skills.
            assert_eq!(h.bytes.iter().find(|b| b.0 == 0x9fc0).unwrap().1, if jedi { 1 } else { 0 });
        }
        let mut h = Log { answers: vec![(fun::SW_PARTY, 0x7700), (fun::GET_CHARACTER, 0x6600)], ..Log::default() };
        abilities_refresh(&mut h);
        assert_eq!(h.calls, vec![(fun::SW_PARTY, On::Client, vec![]), (fun::GET_CHARACTER, On::Object(0x7700), vec![0]), (fun::SET_MEMBER, On::Screen, vec![0x6600])]);
        let mut h = Log::default();
        abilities_removed(&mut h);
        assert_eq!(h.calls, vec![(fun::LIST_CLEAR, On::Member(0x40bc), vec![]), (fun::CLEAR_ROWS, On::Member(0x4874), vec![]), (fun::CLEAR_ROWS, On::Member(0x4884), vec![])]);
    }

    #[test]
    fn the_popups_wait_for_the_tutorial() {
        for powers in [false, true] {
            let (flag, bit, tutorial, popup) = if powers { (0x1bb4, 0, 0x13, fun::POWERS_POPUP) } else { (0x1be0, 2, 0x12, fun::FEATS_POPUP) };
            let mut h = Log::default();
            popup_added(&mut h, powers);
            assert_eq!(functions(&h), vec![fun::PANEL_ADDED]);
            let mut h = Log { words: vec![(flag, 1 << bit)], ..Log::default() };
            popup_added(&mut h, powers);
            assert_eq!(h.calls[1], (fun::CLIENT_TUTORIAL, On::Client, vec![tutorial, 0x7f00_0000, 0x7f00_0000, 0]));
            assert_eq!(h.calls[2], (popup, On::Screen, vec![0]));
            let mut h = Log { words: vec![(flag, 1 << bit), (0x9000 + 0xb0, 0x7700)], answers: vec![(fun::CLIENT_TUTORIAL, 1), (fun::IN_GAME_GUI, 0x9000)], ..Log::default() };
            popup_added(&mut h, powers);
            assert_eq!(*h.calls.last().unwrap(), (fun::SET_CALLBACK, On::Object(0x7700), vec![0x10_0000, popup, 0]));
        }
    }

    #[test]
    fn the_feats_popup_pauses_outside_a_level_up() {
        for (flags, pauses) in [(0u32, true), (1, false), (4, true), (5, false)] {
            let mut h = Log { words: vec![(0x1be0, flags), (0x9000 + 0xac, 0x5500)], answers: vec![(fun::IN_GAME_GUI, 0x9000)], ..Log::default() };
            feats_popup(&mut h);
            assert_eq!(h.calls.iter().any(|c| c == &(fun::SET_PAUSED_BY_COMBAT, On::Client, vec![0, 2, 0])), pauses);
            assert_eq!(*h.calls.last().unwrap(), (fun::ADD_PANEL, On::Held(0x1c), vec![0x5500, 1, 1]));
        }
    }

    #[test]
    fn the_select_button_follows_the_state() {
        let words = |state: u32| vec![(0x1c08, state), (RULES, 0x4000), (0x4000 + 0x104, 0x4100), (0x6000 + 0xc, 0x77), (0x6000 + 0x10, 0x88), (GREY_GLOBAL, 1), (DARK_GLOBAL, 2), (NORMAL_GLOBAL, 3)];
        for (state, text, colour, border, glyph) in [(0u32, 0x1bb8, NORMAL_GLOBAL, 2, true), (1, 0x1bc0, NORMAL_GLOBAL, 2, true), (2, 0x1bc0, NORMAL_GLOBAL, 1, false), (3, 0x1bb8, DARK_GLOBAL, 1, false), (4, 0x1bc0, NORMAL_GLOBAL, 1, false)] {
            let mut h = Log { words: words(state), answers: vec![(fun::GET_SPELL, 0x6000)], ..Log::default() };
            power_shown(&mut h, 0x2a);
            assert_eq!(h.calls[0], (fun::POWER_STATE, On::Screen, vec![0x2a, 0x10_0000 + 0x1c08]));
            assert!(h.calls.contains(&(fun::SET_TEXT, On::Member(0x1520), vec![0x10_0000 + text])), "state {state}");
            assert!(h.calls.contains(&(fun::SET_COLOR, On::Member(0x1520), vec![colour])), "state {state}");
            assert_eq!(h.words.iter().find(|w| w.0 == 0x1440).map(|w| w.1), Some(border), "state {state}");
            assert_eq!(h.calls.iter().any(|c| c.0 == fun::ADD_GLYPH), glyph, "state {state}");
            let n = h.calls.len();
            assert_eq!(h.calls[n - 2], (fun::SET_STRREF, On::Member(0xba0), vec![0x77]));
            assert_eq!(h.calls[n - 1], (fun::POWERS_DESC_BOX, On::Screen, vec![0x88]));
        }
        for (powers, mode, text, glyph) in [(true, 2u32, Some(0x1bc0), true), (true, 4, Some(0x1bc0), true), (true, 3, Some(0x1bb8), false), (true, 1, None, false), (false, 2, Some(0x1bec), true), (false, 3, Some(0x1bec), true), (false, 4, Some(0x1be4), false), (false, 1, None, false)] {
            let b = if powers { POWERS_SELECT } else { FEATS_SELECT };
            let mut h = Log { words: vec![(b.mode, mode), (GREY_GLOBAL, 1)], ..Log::default() };
            select_drawn(&mut h, powers, 0x3f80_0000);
            assert_eq!(*h.calls.last().unwrap(), (fun::PANEL_DRAW, On::Screen, vec![0x3f80_0000]));
            match text {
                Some(t) => {
                    assert_eq!(h.calls[0], (fun::SET_TEXT, On::Member(b.text), vec![0x10_0000 + t]));
                    assert_eq!(h.calls[1], (fun::SET_COLOR, On::Member(b.text), vec![DARK_GLOBAL]));
                    assert_eq!(h.words.iter().find(|w| w.0 == b.colour).map(|w| w.1), Some(1));
                }
                None => assert_eq!(h.calls.len(), 1),
            }
            assert_eq!(h.calls.iter().any(|c| c == &(fun::ADD_GLYPH, On::Member(b.button), vec![0x78])), glyph, "{powers} {mode}");
        }
    }

    #[derive(Default)]
    struct Rows {
        tiers: Vec<u16>,
        records: Vec<(u16, [u16; 2])>,
        had: Vec<u16>,
        granted: Vec<u16>,
        calls: Vec<String>,
        rows: Vec<[u32; 3]>,
    }

    impl RowsHost for Rows {
        fn list_new(&mut self) {
            self.calls.push("new".into());
        }
        fn clear_rows(&mut self) {
            self.calls.push("clear".into());
        }
        fn tiers(&mut self) -> Vec<u16> {
            self.calls.push("tiers".into());
            self.tiers.clone()
        }
        fn feat(&mut self, feat: u16) -> Option<[u16; 2]> {
            self.calls.push(format!("get {feat}"));
            self.records.iter().find(|r| r.0 == feat).map(|r| r.1)
        }
        fn has_feat(&mut self, feat: u16) -> bool {
            self.calls.push(format!("has {feat}"));
            self.had.contains(&feat)
        }
        fn class_feat(&mut self, class: u8, feat: u16) -> bool {
            self.calls.push(format!("class {class} {feat}"));
            self.granted.contains(&feat)
        }
        fn add_row(&mut self, feats: [u32; 3]) {
            self.calls.push("row".into());
            self.rows.push(feats);
        }
        fn free(&mut self) {
            self.calls.push("free".into());
        }
    }

    #[test]
    fn the_feats_rows_ask_in_order() {
        let mut h = Rows {
            tiers: vec![1, 0xcf, 3, 4, 2, 5],
            records: vec![(1, [0xffff; 2]), (0xcf, [0xffff; 2]), (2, [0xffff; 2]), (3, [1, 0xffff]), (4, [1, 2]), (5, [3, 0xffff])],
            had: vec![1, 3, 4],
            granted: vec![3],
            ..Rows::default()
        };
        feat_rows(&mut h, 7);
        assert_eq!(h.rows, vec![[1, 3, 4]]);
        assert_eq!(&h.calls[..5], &["new", "clear", "tiers", "get 1", "has 1"]);
        // 0xcf (207) is not had: no GetFeat after its HasFeat; 3 is: GetFeat, the class grants it (no second HasFeat).
        assert_eq!(&h.calls[5..9], &["has 207", "has 3", "get 3", "class 7 3"]);
        // 4: had, needs 1 and 2, the class does not grant it: HasFeat again. Both places are filled: the scan stops.
        assert_eq!(&h.calls[9..13], &["has 4", "get 4", "class 7 4", "has 4"]);
        assert_eq!(h.calls[13], "row");
        // Then 0xcf: GetFeat, skipped; 3: GetFeat, a prerequisite: the list ends.
        assert_eq!(&h.calls[14..], &["get 207", "get 3", "free"]);
        // The same rows as abilities_text.rs's model.
        let rec = |f: u16| h.records.iter().find(|r| r.0 == f).map(|r| crate::abilities_text::FeatRow { prerequisite: r.1 });
        let has = |f: u16| [1u16, 3, 4].contains(&f);
        assert_eq!(crate::abilities_text::abilities_feat_rows(&h.tiers, &rec, &has), h.rows);
    }
}
