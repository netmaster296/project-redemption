//! What the constructor calls outside the HUD's package (ShowActionQueue(0), the target menu's
//! SetNameLabel, the action bar's name label, the gamepad's custom panel) is left here to the
//! per-frame update below and to gui_pad.rs; what is hidden afterwards (HIDDEN) stands for the
//! first frames of the update: the target menu, the combat messages, the queue, level-up and
//! status markers.

use tsl_gui::addr;
use tsl_gui::mem::MemWorld;
use tsl_gui::obj::control;
use tsl_gui::snapshot::Class;
use tsl_gui::world::{Mem, Res, World};
use tsl_render::hud_ctor;

use crate::gui::{Controls, ResHost};

const F_ADD_PANEL: u32 = 0x0041_0530;
const F_PROGRESS_SET_MAX: u32 = 0x0041_bcb0;
const F_PROGRESS_SET_CUR: u32 = 0x0041_bcf0;
/// CSWGuiButton::Draw.
const F_BUTTON_DRAW: u32 = 0x0041_a0a0;
pub(crate) const CHAR_BUTTON_DRAW: u32 = 0x0074_4b90;
pub(crate) const CHAR_BUTTON_DISPLAY_TIP: u32 = 0x0074_4b40;

const HUD_RESET_FONTS: u32 = tsl_render::target_menu::F_HUD_RESET_FONTS;
const MENU_RESET_FONTS: u32 = tsl_render::target_menu::F_RESET_FONTS;

fn hud_reset_fonts(w: &mut MemWorld<ResHost>, this: u32, _args: &[u32]) -> Res<u32> {
    tsl_render::target_menu::hud_reset_fonts(w, this)?;
    Ok(0)
}

fn menu_reset_fonts(w: &mut MemWorld<ResHost>, this: u32, _args: &[u32]) -> Res<u32> {
    tsl_render::target_menu::reset_fonts(w, this)?;
    Ok(0)
}

/// CSWGuiMainInterface::virtual method: hud_input.rs.
const HUD_HIT_CHECK: u32 = 0x0074_b3a0;

fn hud_hit_check(w: &mut MemWorld<ResHost>, this: u32, args: &[u32]) -> Res<u32> {
    let a = |i: usize| args.get(i).copied().unwrap_or(0);
    tsl_render::hud_input::hit_check(w, this, a(0), a(1))
}

/// (the target menu's hit test): target_menu.rs's `menu_hit` for the path the standalone
/// runs, the menu's shown bit clear: the hold's 0.5 s when the mouse leaves ( with
/// bit 1), bit 1 cleared, nothing hit. redemption keeps the menu in State (`menu_hit`), so with the bit set
/// the function declines (its slots' and labels' hit tests would need the menu's own controls placed).
fn target_menu_hit(w: &mut MemWorld<ResHost>, this: u32, args: &[u32]) -> Res<u32> {
    if w.r32(this + tsl_render::target_menu::FLAGS)? & 1 != 0 {
        return Err(tsl_gui::world::Stop::Unmodelled(tsl_render::hud_input::F_MENU_HIT));
    }
    let a = |i: usize| args.get(i).copied().unwrap_or(0);
    tsl_render::target_menu::menu_hit(w, this, a(0), a(1))
}

/// CSWGuiCharButton::Draw: the tooltip's text made again while it is up (bit 6 and the
/// cell's dirty flag; here State::update_tooltip's, tooltip.rs), then CSWGuiButton::Draw.
pub(crate) fn char_button_draw(w: &mut MemWorld<ResHost>, this: u32, args: &[u32]) -> Res<u32> {
    w.tcall(F_BUTTON_DRAW, this, args)
}

/// CSWGuiCharButton::DisplayToolTip: with the button visible, its bit 6 set and 1
/// (the manager's tooltip panel is State's, tooltip.rs, not the manager's here).
pub(crate) fn char_button_display_tip(w: &mut MemWorld<ResHost>, this: u32, _args: &[u32]) -> Res<u32> {
    let flags = w.r32(this + control::FLAGS)?;
    if flags & control::VISIBLE == 0 {
        return Ok(0);
    }
    w.w32(this + control::FLAGS, flags | 0x40)?;
    Ok(1)
}

/// What the game's update leaves hidden with no target, no combat and nothing to report (the
/// indicators' Initialize hides those itself).
const HIDDEN: &[&str] = &[
    "LBL_JOURNAL",
    "LBL_CASH",
    "LBL_PLOTXP",
    "LBL_STEALTHXP",
    "LBL_DARKSHIFT",
    "LBL_LIGHTSHIFT",
    "LBL_ITEMRCVD",
    "LBL_ITEMLOST",
    "LBL_LEVELUP",
    "LBL_DEBILATATED",
    "LBL_DISABLED",
    "LBL_QUEUE",
    // The target menu's slots stay as loaded (drawn only by, clipped to the
    // menu's viewport); shows their arrows.
    "BTN_TARGETUP",
    "BTN_TARGETDOWN",
    "LBL_NAME",
    "LBL_HEALTHBG",
    "PB_HEALTH",
    "LBL_COMBATBG",
    "BTN_CLEAR",
    "LBL_ACTIONDESC",
    "LBL_CMBTMODEMSG",
    "LBL_CMBTMSGBG",
    "LBL_ARROW_MARGIN",
    "BTN_ACTIONUP",
    "BTN_ACTIONDOWN",
];

/// The party shown when no save says: the Exile (TSLRCM's test saves' po_pfhc06), Atton and
/// Kreia.
pub const PARTY: [&str; 3] = ["po_pfhc06", "po_patton", "po_pkreia"];
/// Their vitality and Force as (current, max): the bars' lengths (the save's creatures aren't
/// read here).
const BARS: [((u32, u32), (u32, u32)); 3] = [((60, 60), (40, 40)), ((45, 52), (0, 0)), ((38, 38), (55, 70))];

/// One party slot of the HUD: the portrait texture, vitality and Force as (current, max).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub portrait: String,
    pub vitality: (u32, u32),
    pub force: (u32, u32),
}

/// Party slot `slot` (0: the leader) shown as `member`, or hidden (CSWGuiMainInterfaceChar's
/// portrait label, its vitality and Force bars, its back and button).
pub fn set_member(w: &mut MemWorld<ResHost>, controls: &Controls, slot: usize, member: Option<&Member>) -> Res<()> {
    let n = slot + 1;
    let find = |tag: &str| controls.iter().find(|c| c.0 == tag).map(|c| c.2);
    for tag in ["LBL_CHAR", "PB_VIT", "PB_FORCE", "LBL_BACK", "BTN_CHAR"] {
        if let Some(c) = find(&format!("{tag}{n}")) {
            w.wbits(c + control::FLAGS, control::VISIBLE, if member.is_some() { control::VISIBLE } else { 0 })?;
        }
    }
    let Some(m) = member else { return Ok(()) };
    if let Some(l) = find(&format!("LBL_CHAR{n}")) {
        set_fill(w, l, &m.portrait)?;
    }
    for (tag, (cur, max)) in [(format!("PB_VIT{n}"), m.vitality), (format!("PB_FORCE{n}"), m.force)] {
        if let Some(b) = find(&tag) {
            w.tcall(F_PROGRESS_SET_MAX, b, &[max])?;
            w.tcall(F_PROGRESS_SET_CUR, b, &[cur.min(max)])?;
        }
    }
    w.reset_scratch();
    Ok(())
}

/// The selected target's name and health (LBL_NAME over LBL_NAMEBG, PB_HEALTH over
/// LBL_HEALTHBG), or none of them. The bar takes the hit points as hands them to it:
/// SetMaxValue((short)maximum) and SetCurValue((short)current), the bar's own clamps the only
/// ones; a maximum of 0 stays 0 and the bar draws full (CSWGuiProgressBar::SetExtent does not
/// scale for it).
pub fn set_target(w: &mut MemWorld<ResHost>, controls: &Controls, target: Option<(&[u8], u32, u32)>) -> Res<()> {
    let find = |tag: &str| controls.iter().find(|c| c.0 == tag).map(|c| c.2);
    set_target_shown(w, controls, target.is_some())?;
    let Some((name, cur, max)) = target else { return Ok(()) };
    if let Some(l) = find("LBL_NAME") {
        crate::gui_dialog::set_text(w, l, name)?;
    }
    set_health(w, controls, Some((max as i32, cur as i32)))
}

/// LBL_NAME, LBL_NAMEBG, LBL_HEALTHBG and PB_HEALTH shown or hidden.
fn set_target_shown(w: &mut MemWorld<ResHost>, controls: &Controls, on: bool) -> Res<()> {
    let find = |tag: &str| controls.iter().find(|c| c.0 == tag).map(|c| c.2);
    for tag in ["LBL_NAME", "LBL_NAMEBG", "LBL_HEALTHBG", "PB_HEALTH"] {
        if let Some(c) = find(tag) {
            w.wbits(c + control::FLAGS, control::VISIBLE, if on { control::VISIBLE } else { 0 })?;
        }
    }
    Ok(())
}

/// two calls on PB_HEALTH: SetMaxValue((short)max), SetCurValue((short)current).
fn set_health(w: &mut MemWorld<ResHost>, controls: &Controls, bar: Option<(i32, i32)>) -> Res<()> {
    let (Some((max, cur)), Some(b)) = (bar, controls.iter().find(|c| c.0 == "PB_HEALTH").map(|c| c.2)) else { return Ok(()) };
    w.tcall(F_PROGRESS_SET_MAX, b, &[max as i16 as i32 as u32])?;
    w.tcall(F_PROGRESS_SET_CUR, b, &[cur as i16 as i32 as u32])?;
    w.reset_scratch();
    Ok(())
}

/// The party's portraits a save shows (savenfo.res PORTRAIT0-2: leader first).
pub fn party_of(save: &std::path::Path) -> Option<Vec<String>> {
    let data = std::fs::read(save.join("savenfo.res")).ok()?;
    let gff = tsl_formats::gff::Gff::parse(&data).ok()?;
    let p: Vec<String> = (0..3)
        .filter_map(|i| match gff.root.get(&format!("PORTRAIT{i}")) {
            Some(tsl_formats::gff::Value::ResRef(r)) if !r.as_str().is_empty() => Some(r.as_str().to_ascii_lowercase()),
            _ => None,
        })
        .collect();
    Some(p)
}

/// mipc28x6_p built by CSWGuiMainInterface's constructor (hud_ctor.rs), the idle state set with
/// `party`'s portraits (leader first; the slots of members not there hidden), the panel added.
/// The controls are the constructor's loads, by tag, where it built them.
pub fn build(w: &mut MemWorld<ResHost>, party: &[String]) -> Res<(Vec<u32>, Controls)> {
    let m = w.manager;
    hud_ctor::prepare(w, true)?;
    w.extra.insert(CHAR_BUTTON_DRAW, char_button_draw);
    w.extra.insert(CHAR_BUTTON_DISPLAY_TIP, char_button_display_tip);
    w.extra.insert(HUD_RESET_FONTS, hud_reset_fonts);
    w.extra.insert(MENU_RESET_FONTS, menu_reset_fonts);
    w.extra.insert(HUD_HIT_CHECK, hud_hit_check);
    w.extra.insert(tsl_render::hud_input::F_MENU_HIT, target_menu_hit);
    let p = w.ccall(addr::OPERATOR_NEW, &[hud_ctor::SIZE])?;
    let built = hud_ctor::construct(w, p, m, &mut |_, _| Ok(()))?;
    // The constructor's own ShowActionQueue(0) (hud_ctor's Outside call, skipped above): the combat panel hidden.
    run_show_action_queue(w, p, 0)?;
    let controls: Controls = built.loads.iter().filter_map(|l| l.offset.map(|o| (l.tag.clone(), l.class, p + o))).collect();
    // The target's name and health are loaded without joining the panel: the target menu
    // draws them itself in its own viewport, hidden until
    // `set_target` shows them.
    for (tag, _, c) in &controls {
        if HIDDEN.iter().any(|h| tag.starts_with(h)) {
            w.wbits(c + control::FLAGS, control::VISIBLE, 0)?;
        }
    }
    // virtual method's first frame with the "use this item on a party member" prompt down (
    // clear, its timer at 0): the prompt's button hidden.
    w.wbits(p + hud_ctor::HELP_BUTTONS[5] + control::FLAGS, control::VISIBLE, 0)?;
    align_action_desc(w, &controls)?;
    // The party: portraits and bars mapped through `hud_rules::slot_of` (a party of 2 uses
    // slots 0 and 2 and hides slot 1, matching `State::update_slots` and vanilla mipc28x6_p.gui).
    let party_count = party.len().min(3) as i32;
    let mut slotted: [Option<Member>; 3] = [None, None, None];
    for (i, portrait) in party.iter().take(3).enumerate() {
        let (slot, _) = hud_rules::slot_of(i, party_count);
        let (vitality, force) = BARS[i];
        slotted[slot] = Some(Member { portrait: portrait.clone(), vitality, force });
    }
    for (slot, member) in slotted.iter().enumerate() {
        set_member(w, &controls, slot, member.as_ref())?;
    }
    w.tcall(F_ADD_PANEL, m, &[p, 2, 0])?;
    w.reset_scratch();
    Ok((vec![p], controls))
}

/// A label's border fill image (CSWGuiBorderParams::SetFillImage on its border).
fn set_fill(w: &mut MemWorld<ResHost>, label: u32, texture: &str) -> Res<()> {
    let r = w.scratch(16)?;
    w.write(r, &tsl_gui::funcs::draw::resref_of(texture.as_bytes()))?;
    w.tcall(F_BORDER_SET_FILL, label + tsl_gui::obj::label::BORDER + tsl_gui::obj::border::PARAMS, &[r, 0])?;
    w.reset_scratch();
    Ok(())
}

const F_BORDER_SET_FILL: u32 = 0x0041_4840;

/// CSWGuiToolTipPanel's constructor: the panel from tooltip8X6_p with its one label
/// "tooltip" (CSWGuiPanel::StartLoadFromLayout(1, 1), the label's LoadControl, StopLoadFromLayout).
/// The manager doesn't hold it; the HUD draws it over everything while a tooltip is up.
fn build_tooltip(w: &mut MemWorld<ResHost>) -> Res<ToolTip> {
    let p = w.new_panel()?;
    w.start_load(p, "tooltip8X6_p", 1, 1)?;
    w.wbits(p + panel::FLAGS, 1, 1)?;
    let label = w.new_control(Class::Label)?;
    w.load_control(p, label, "tooltip", 1, 1)?;
    w.stop_load(p)?;
    w.reset_scratch();
    Ok(ToolTip { panel: p, label, hover: None, up: None, labels: None })
}


use tsl_gui::obj::{border, button, label, panel, progress};
use tsl_render::hud_rules::{self, CombatMessage, Projected, TargetKind};
use tsl_render::action_lists::{self, Entry};
use tsl_render::indicators::{self, Indicator, SlotFlash};
use tsl_render::tooltip::{self, CharTip};
use tsl_render::hud_names;
use tsl_render::minimap::{self, AreaMap};

const F_TEXT_SET_TEXT: u32 = 0x0041_6e30;
const F_TEXT_SET_COLOR: u32 = 0x0041_7010;
const F_PANEL_DRAW: u32 = 0x0040_ec90;
const AUR_OPEN_VIEWPORT: u32 = 0x0047_9460;
const AUR_CLOSE_VIEWPORT: u32 = 0x0047_99c0;
const V_SET_EXTENT: u32 = 0x04;
const V_DRAW: u32 = 0x38;

/// CSWGuiMainInterface::ShowActionQueue(on) with and (action_queue.rs `show_action_queue`) on the
/// HUD block at `hud`: the flag words and controls it names. True when it
/// made the combat message's timer idle.
fn run_show_action_queue(w: &mut MemWorld<ResHost>, hud: u32, on: u32) -> Res<bool> {
    use tsl_render::action_queue::{Show, ShowIn, show_action_queue};
    let input = ShowIn { f_a904: w.r32(hud + 0xa904)?, f_6e54: w.r32(hud + 0x6e54)?, f_732c: w.r32(hud + 0x732c)?, height: w.r8(hud + 0xa900)? };
    let shift = |w: &mut MemWorld<ResHost>, at: u32, dy: i32| -> Res<()> {
        let e = extent_of(w, at)?;
        set_extent(w, at, (e.0, e.1.wrapping_add(dy), e.2, e.3))
    };
    let mut idle = false;
    for step in show_action_queue(on, &input) {
        match step {
            Show::Flag { at, on } => w.wbits(hud + at, 2, if on { 2 } else { 0 })?,
            Show::MessageTimerIdle => idle = true,
            Show::Move { at, dy } => shift(w, hud + at, dy)?,
            Show::Add5d48 { dy } => {
                let v = w.r32(hud + 0x5d48)?.wrapping_add(dy as u32);
                w.w32(hud + 0x5d48, v)?;
            }
            Show::MoveIndicator { index, dy } => shift(w, hud + 0xa908 + index * 0x154, dy)?,
        }
    }
    Ok(idle)
}

/// A save's explored bits for the module's map (the GIT's AreaMap: the dwords, AreaMapResX,
/// AreaMapResY).
pub type Explored = (Vec<u32>, i32, i32);

/// One party member as the per-frame update reads it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MemberIn {
    pub portrait: String,
    pub rules: hud_rules::Member,
}

/// The selected target as UpdateIndicator and the target menu read it.
#[derive(Clone, Debug, PartialEq)]
pub struct TargetIn {
    /// Its id.
    pub id: u32,
    /// CSWCCreature::GetName as the game's bytes.
    pub name: Vec<u8>,
    /// The server object's GetCurrentHitPoints(0) and GetMaxHitPoints(1).
    pub hp: (i32, i32),
    pub kind: TargetKind,
    /// Creatures: not hostile; objects: see UpdateIndicator.
    pub friendly: bool,
    /// A creature's.
    pub poisoned: bool,
    /// |player - target|^2 as dotProd gives it (f32).
    pub d2: f32,
    /// GetReticlePoint's answer (the head's "head_g", else "rootdummy", projected).
    pub reticle: Projected,
    /// (the creature 1.75 m up, projected) or, for objects, GetReticlePoint's.
    pub menu: Projected,
    /// A placeable's inputs to name suffix: whether it has an inventory, the items
    /// it holds and placeables.2da's UseSearch for its appearance; None otherwise.
    pub placeable: Option<(bool, u32, i32)>,
}

/// One action slot's content: PopulateMenus' list entry for it (the remembered choice, else
/// the list's first): its icon, whether it can be used now (the entry's bit 0 and the
/// leader able to act) and whether the list has more than one entry (the scroll arrows).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ActionSlot {
    pub icon: String,
    pub usable: bool,
    pub several: bool,
}

/// What one frame of the HUD reads from the game.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrameIn {
    /// CSWParty::GetCharacter(0..3).
    pub members: [Option<MemberIn>; 3],
    /// CSWParty +0, the party's count.
    pub party_count: i32,
    /// CClientExoApp::GetPausedByCombat: TB_PAUSE lit.
    pub paused: bool,
    /// CClientExoApp::GetCombatMode.
    pub combat: bool,
    /// The party table's count above 0 (TB_SOLO shown) and its bit 0 (lit).
    pub solo_shown: bool,
    pub solo: bool,
    /// The player creature's bit 0 (TB_STEALTH lit).
    pub stealth: bool,
    pub target: Option<TargetIn>,
    /// The leader's position (UpdateMapData feeds the map with it).
    pub leader: Option<[f32; 3]>,
    /// Every party member's position (UpdateMapData marks the map explored about each).
    pub party_positions: Vec<[f32; 3]>,
    /// The module camera's forward (-zdir of its orientation): the minimap arrow's yaw.
    pub camera_forward: [f32; 3],
    /// The party leader's action lists as PopulateMenus reads them (hud_actions.rs); None
    /// without a player character (PopulateMenus then leaves the slots as they are).
    pub leader_actions: Option<crate::hud_actions::Leader>,
    /// The sticky target (the object the client's mouse-over / soft-target code keeps
    /// while the selection is elsewhere, CClientExoAppInternal's input update; None when it is
    /// 0x7f000000 or the sticky reticle is off: XOR the client option +8 bit 1
    /// set). Its reticle point and distance as for the target.
    pub sticky: Option<TargetIn>,
    /// The target menu's kind and its three lists ( for
    /// the target: hud_target.rs).
    pub target_menu: Option<crate::hud_target::TargetMenu>,
    /// writes to the four queue labels (action_queue.rs `fill`), empty without a
    /// player character; applied while combat mode shows the queue.
    pub queue: Vec<tsl_render::action_queue::Write>,
}

/// What a slot's activation came to ( for a personal slot, for a target
/// slot): the caller runs the entry's callback (and the clears and combat mode around it).
#[derive(Clone, Debug, PartialEq)]
pub enum Activated {
    /// An empty list, no entry or no player character: nothing.
    Nothing,
    /// The entry can't be used: GUI sound 2, and with a reason the message ( /
    /// shown 5 s).
    Unusable { entry: Entry, message: Option<u32> },
    /// The entry's callback runs (GUI sound 6 first).
    Run(Entry),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuPart {
    Slot(usize),
    Up(usize),
    Down(usize),
    /// LBL_NAME or PB_HEALTH (the hold, no click).
    Label,
}

/// The HUD's state between frames (the constructor's extra controls and the members the
/// update keeps).
pub struct State {
    panel: u32,
    /// The reticle label: built and added to the panel as the constructor does.
    reticle: u32,
    /// The sticky target's reticle label, built after it.
    sticky: u32,
    area_name: String,
    base_map_texture: String,
    base_map: AreaMap,
    m074_map_active: bool,
    map: AreaMap,
    map_frame: Option<minimap::Frame>,
    /// The hider's picture.
    hider: u32,
    map_size: (i32, i32),
    /// Dynamic green area transition bars drawn directly on the minimap below fog-of-war.
    map_transitions: Vec<crate::map_hider::MapTransition>,
    message: CombatMessage,
    message_shown: Option<u32>,
    /// ShowActionQueue's last combat mode.
    combat: Option<bool>,
    pulse: f32,
    pulse_target: u32,
    menu_at: (i32, i32),
    menu_on: bool,
    /// The reticle's bar picture last set (friendly, poisoned) and the target's name (GetName) and hit points
    /// (current, maximum) reads; `name_written` is what it last gave the label and the bar.
    shown_target: Option<(bool, bool)>,
    target_text: Option<(Vec<u8>, (i32, i32))>,
    /// The target's TargetIn::placeable, for suffix.
    target_placeable: Option<(bool, u32, i32)>,
    /// The target's feedback info as reads it: the text and the milliseconds left.
    target_popup: (Vec<u8>, u32),
    name_written: Option<NameWritten>,
    shown_members: Vec<Option<MemberIn>>,
    shown_actions: Option<[Option<ActionSlot>; 6]>,
    /// The slots' remembered entries and the player
    /// character they were set for.
    remembered: [u32; 6],
    action_leader: Option<u32>,
    /// The lists PopulateMenus built last, for the arrows.
    lists: [Vec<Entry>; 6],
    target_lists: [Vec<Entry>; 3],
    target_kind: i8,
    target_remembered: [[u32; 3]; 4],
    menu_hold: bool,
    hold_timer: f32,
    menu_message: u32,
    message_timer: f32,
    bar_message: u32,
    bar_timer: f32,
    name_slot: usize,
    /// The target menu's slot the mouse last entered (the constructor's 0, then on entering one of a
    /// slot's controls), whose entry names while one of its controls is lit.
    menu_slot: usize,
    name_label: hud_names::NameLabel,
    /// LBL_ACTIONDESC's y plus its height as loaded: the name grows upward from it.
    name_baseline: i32,
    /// The text last set on the name label.
    name_shown: Option<String>,
    menu_height: i32,
    shown_target_slots: Option<[Option<ActionSlot>; 3]>,
    flash: [SlotFlash; 6],
    target_flash: [SlotFlash; 3],
    /// The 13 notification indicators and their labels' controls.
    indicators: [Indicator; indicators::INDICATORS],
    icons: [(u8, u8); 3],
    /// The GUI sounds (guisounds.2da rows) the HUD's handlers asked for since the host last took
    /// them (CSWGuiManager::PlayGuiSound): 2 an entry that can't be used, 6 a run, 7 a scroll,
    /// 0xd an indicator's first frame.
    sounds: Vec<u32>,
    /// The party member (index in the party) each slot shows, from the last update of the slots.
    slot_member: [Option<usize>; 3],
    /// The party buttons' tooltip (CSWGuiToolTipPanel, tooltip8X6_p), when the layout loads.
    tip: Option<ToolTip>,
    /// Controller HUD slot focus (`0..6` personal action bar, `6..9` target menu slots 0..2).
    pad_focus: Option<usize>,
    /// Last controller slot whose `control::ACTIVE` highlight was applied to the GUI controls.
    pad_focus_drawn: Option<usize>,
    /// Hides ONLY the vanilla bottom-left 6-slot action bar (`LBL_MOULDING3`, `BTN_ACTION0..5`,
    /// `LBL_ACTION0..5`, `BTN_ACTIONUP0..5`, `BTN_ACTIONDOWN0..5`, `LBL_ACTIONDESC`,
    /// `LBL_ACTIONDESCBG`) while keeping all other vanilla KOTOR II HUD widgets visible.
    hide_action_bar: bool,
    /// Tracks whether action-bar widgets are currently cleared in `MemWorld` so toggling
    /// `hide_action_bar` back to `false` restores visibility cleanly without mutating vanilla mode.
    action_bar_applied_hidden: std::cell::Cell<bool>,
    /// When Redeemed Action Combat is live, suppresses vanilla bottom-center turn-based combat
    /// queue (`ShowActionQueue`, `LBL_CMBTMODEMSG`, `LBL_QUEUE0..3`, `BTN_CLEARALL`) so it never
    /// collides with Redeemed's Posture/Form pill.
    suppress_combat_queue: bool,
    /// When Redeemed Action Combat is actively engaged, suppresses vanilla hostile target reticle
    /// and 3-slot hostile `TARGET_MENU` (while keeping doors, containers, mines, and friendly NPCs intact).
    suppress_hostile_target: bool,
}

/// What last gave the name label and the bar: the text and (maximum, current).
type NameWritten = (Vec<u8>, Option<(i32, i32)>);

/// CSWGuiToolTipPanel as the HUD keeps it: the panel, its "tooltip" label, and what the
/// mouse has done over a party button.
struct ToolTip {
    panel: u32,
    label: u32,
    /// The slot under the mouse, the mouse position it was seen at and the seconds it has rested.
    hover: Option<(usize, (i32, i32), f32)>,
    /// The slot whose tooltip is up and the text it shows.
    up: Option<(usize, String)>,
    labels: Option<tooltip::Labels>,
}

/// The rest of a slot's tooltip: what reads from the creature (GetLevel, the
/// experience still needed, the names).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TipExtra {
    pub level: i32,
    pub xp_needed: i32,
    pub first: String,
    pub last: String,
}

/// A slot's vitality and Force as (current, maximum) pairs.
type SlotNumbers = ((i16, i16), (i16, i16));

/// What the viewer tells the HUD about the mouse and the tooltips each frame.
#[derive(Clone, Debug, Default)]
pub struct MouseIn {
    /// The party slot (0..3) whose BTN_CHAR the mouse is on, shown.
    pub char_button: Option<usize>,
    /// The mouse in GUI pixels.
    pub at: (i32, i32),
    /// The client option "Enable Tooltips".
    pub tooltips: bool,
}

/// The guisounds.2da row the status summary plays for an indicator's first frame (
/// the flag raised by plays PlayGuiSound(0xd)).
const INDICATOR_SOUND_ROW: u32 = 0xd;

/// CSWGuiManager::PlayGuiSound(row): the world records it for the host to play.
pub fn play_gui_sound(w: &mut MemWorld<ResHost>, row: u32) {
    let m = w.manager;
    let _ = w.tcall(0x0041_22a0, m, &[row]);
    w.reset_scratch();
}

pub fn set_action(w: &mut MemWorld<ResHost>, controls: &Controls, i: usize, slot: Option<&ActionSlot>) -> Res<()> {
    set_slot(w, controls, "ACTION", i, slot)
}

/// The same on one of the target menu's slots (CSWGuiMainInterfaceAction with "TARGET": BTN_TARGETi
/// + i x 0x750 of the menu): calls the same two functions.
pub fn set_slot(w: &mut MemWorld<ResHost>, controls: &Controls, kind: &str, i: usize, slot: Option<&ActionSlot>) -> Res<()> {
    let (Some(button), Some(icon)) = (find(controls, &format!("BTN_{kind}{i}")), find(controls, &format!("LBL_{kind}{i}"))) else { return Ok(()) };
    let half = if slot.is_none() { 0.5f32 } else { 1.0 };
    w.wf32(button + button::BORDER + border::ALPHA, half)?;
    w.wf32(button + button::HILIGHT + border::ALPHA, half)?;
    for tag in [format!("BTN_{kind}UP{i}"), format!("BTN_{kind}DOWN{i}")] {
        set_visible(w, controls, &tag, slot.is_some_and(|s| s.several))?;
    }
    let (name, alpha) = match slot {
        Some(s) => (s.icon.as_str(), if s.usable { 1.0f32 } else { 0.25 }),
        None => ("", 1.0),
    };
    fill(w, icon + button::BORDER + border::PARAMS, name)?;
    fill(w, icon + button::HILIGHT + border::PARAMS, name)?;
    w.wf32(icon + button::BORDER + border::ALPHA, alpha)?;
    w.wf32(icon + button::HILIGHT + border::ALPHA, alpha)?;
    Ok(())
}

fn find(controls: &Controls, tag: &str) -> Option<u32> {
    controls.iter().find(|c| c.0 == tag).map(|c| c.2)
}

fn extent_of(w: &mut MemWorld<ResHost>, c: u32) -> Res<(i32, i32, i32, i32)> {
    Ok((w.ri32(c + 4)?, w.ri32(c + 8)?, w.ri32(c + 0xc)?, w.ri32(c + 0x10)?))
}

fn set_extent(w: &mut MemWorld<ResHost>, c: u32, e: (i32, i32, i32, i32)) -> Res<()> {
    let at = w.scratch(16)?;
    for (i, v) in [e.0, e.1, e.2, e.3].iter().enumerate() {
        w.wi32(at + 4 * i as u32, *v)?;
    }
    w.vcall(c, V_SET_EXTENT, &[at])?;
    w.reset_scratch();
    Ok(())
}

fn visible(w: &mut MemWorld<ResHost>, c: u32, on: bool) -> Res<()> {
    w.wbits(c + control::FLAGS, control::VISIBLE, if on { control::VISIBLE } else { 0 })
}

fn set_visible(w: &mut MemWorld<ResHost>, controls: &Controls, tag: &str, on: bool) -> Res<()> {
    match find(controls, tag) {
        Some(c) => visible(w, c, on),
        None => Ok(()),
    }
}

/// Re-anchor `LBL_ACTIONDESC` and `LBL_ACTIONDESCBG` flush with the bottom-left action bar.
/// `hud_ctor` loads them under widescreen anchor mode 4 (centred), matching the original
/// executable's grouping bug that shifts them right on widescreen displays (`+half_w * (1 - k)`).
/// Align them edge-to-edge with `LBL_MOULDING3` (falling back to the union of `BTN_ACTION0..5`)
/// directly above its top edge.
fn align_action_desc(w: &mut MemWorld<ResHost>, controls: &Controls) -> Res<()> {
    let bar = match find(controls, "LBL_MOULDING3") {
        Some(m) => Some(extent_of(w, m)?),
        None => {
            let mut left = i32::MAX;
            let mut top = i32::MAX;
            let mut right = i32::MIN;
            let mut bottom = i32::MIN;
            for i in 0..6 {
                if let Some(b) = find(controls, &format!("BTN_ACTION{i}")) {
                    let e = extent_of(w, b)?;
                    left = left.min(e.0);
                    top = top.min(e.1);
                    right = right.max(e.0 + e.2);
                    bottom = bottom.max(e.1 + e.3);
                }
            }
            (left < right).then_some((left, top, right - left, bottom - top))
        }
    };
    let Some(bar) = bar else { return Ok(()) };
    for tag in ["LBL_ACTIONDESC", "LBL_ACTIONDESCBG"] {
        if let Some(c) = find(controls, tag) {
            let cur = extent_of(w, c)?;
            let h = cur.3.max(1);
            set_extent(w, c, (bar.0, bar.1 - h, bar.2, h))?;
        }
    }
    Ok(())
}

/// A border's fill picture (CSWGuiBorderParams::SetFillImage on the border's params).
fn fill(w: &mut MemWorld<ResHost>, params: u32, texture: &str) -> Res<()> {
    let r = w.scratch(16)?;
    w.write(r, &tsl_gui::funcs::draw::resref_of(texture.as_bytes()))?;
    w.tcall(F_BORDER_SET_FILL, params, &[r, 0])?;
    w.reset_scratch();
    Ok(())
}

pub fn gui_size(w: &mut MemWorld<ResHost>) -> Res<(i32, i32)> {
    let m = w.manager;
    Ok((w.r16(m + tsl_gui::obj::manager::WIDTH)? as i16 as i32, w.r16(m + tsl_gui::obj::manager::HEIGHT)? as i16 as i32))
}

impl State {
    /// The state over the HUD `panel` the constructor built (build: its reticle label
    /// the sticky one and the hider's picture; the effect icons were made relative
    /// to LBL_CHAR by CSWGuiMainInterfaceChar::Initialize there) and the module's map
    /// (LoadAreaHeader's set-up when `lbl_map<area>` exists, then InitializeMap).
    pub fn new(w: &mut MemWorld<ResHost>, controls: &Controls, panel: u32, area: &str, are: Option<&tsl_formats::gff::Gff>, saved: Option<&Explored>) -> Res<State> {
        let reticle = panel + hud_ctor::RETICLE;
        let sticky = panel + hud_ctor::STICKY;
        let hider = w.r32(panel + hud_ctor::BLACKDOT)?;
        let mut s = State {
            panel,
            reticle,
            sticky,
            area_name: String::new(),
            base_map_texture: String::new(),
            base_map: AreaMap::new(),
            m074_map_active: false,
            map: AreaMap::new(),
            map_frame: None,
            hider,
            map_size: (0, 0),
            map_transitions: Vec::new(),
            message: CombatMessage::default(),
            message_shown: None,
            combat: None,
            pulse: -1.0,
            pulse_target: u32::MAX,
            menu_at: (0, 0),
            menu_on: false,
            shown_target: None,
            target_text: None,
            target_placeable: None,
            target_popup: (Vec::new(), 0),
            name_written: None,
            shown_members: vec![None, None, None],
            shown_actions: None,
            remembered: [u32::MAX; 6],
            action_leader: None,
            lists: Default::default(),
            target_lists: Default::default(),
            target_kind: -1,
            target_remembered: [[u32::MAX; 3]; 4],
            menu_hold: false,
            hold_timer: -1.0,
            menu_message: 0,
            message_timer: -1.0,
            bar_message: 0,
            bar_timer: -1.0,
            name_slot: 0,
            menu_slot: 0,
            name_label: hud_names::NameLabel { text: String::new(), alpha: 1.0 },
            name_baseline: match find(controls, "LBL_ACTIONDESC") {
                Some(c) => {
                    let e = extent_of(w, c)?;
                    e.1 + e.3
                }
                None => 0,
            },
            name_shown: None,
            menu_height: 0,
            shown_target_slots: None,
            flash: [SlotFlash::default(); 6],
            target_flash: [SlotFlash::default(); 3],
            indicators: std::array::from_fn(|i| Indicator::new(i as u8)),
            icons: [(0, 0); 3],
            sounds: Vec::new(),
            slot_member: [None; 3],
            tip: build_tooltip(w).ok(),
            pad_focus: None,
            pad_focus_drawn: None,
            hide_action_bar: false,
            action_bar_applied_hidden: std::cell::Cell::new(false),
            suppress_combat_queue: false,
            suppress_hostile_target: false,
        };
        s.enter_area(w, controls, area, are, saved)?;
        Ok(s)
    }

    /// A new module's map: CSWSAreaMap set up from the.are's Map struct when `lbl_map<area>`
    /// exists (LoadAreaHeader), then InitializeMap: LBL_MAP's picture stretched to
    /// its.gui size times the zoom scale; LBL_MAPBORDER and LBL_ARROW shown with a map (the
    /// options' minimap bit, bit 3, taken as set).
    pub fn enter_area(&mut self, w: &mut MemWorld<ResHost>, controls: &Controls, area: &str, are: Option<&tsl_formats::gff::Gff>, saved: Option<&Explored>) -> Res<()> {
        let texture = format!("lbl_map{}", area.to_ascii_lowercase());
        self.area_name = area.to_ascii_lowercase();
        self.base_map_texture = texture.clone();
        self.m074_map_active = false;
        crate::map_hider::ensure_207tel_minimap_overlay(w, area);
        let fields = if w.host.texture_exists(&texture) { are.and_then(|g| minimap::map_fields(&g.root)) } else { None };
        self.map = AreaMap::of(fields.as_ref());
        self.map_transitions = crate::map_hider::area_transitions_for_module(area, None);
        // The module's loader: the save's explored bits (LoadSavedAreaMapData).
        if let Some((data, rx, ry)) = saved {
            self.map.load_saved(data, *rx, *ry);
        }
        self.base_map = self.map.clone();
        let (Some(map), Some(arrow)) = (find(controls, "LBL_MAP"), find(controls, "LBL_ARROW")) else { return Ok(()) };
        // The constructor keeps LBL_MAPVIEW's extent and LBL_MAP's.gui size (
        // ) before anything resizes it.
        if self.map_frame.is_none() {
            let v = extent_of(w, self.panel + hud_ctor::MAPVIEW_EXTENT - 4)?;
            let l = (w.ri32(self.panel + 0x5d54)?, w.ri32(self.panel + 0x5d58)?);
            let a = extent_of(w, arrow)?;
            self.map_frame = Some(minimap::Frame { view: v, label: l, arrow: (a.2, a.3) });
        }
        let Some(frame) = self.map_frame else { return Ok(()) };
        let (ax, ay) = frame.arrow_origin();
        set_extent(w, arrow, (ax, ay, frame.arrow.0, frame.arrow.1))?;
        let has = self.map.has_map();
        if has {
            fill(w, map + label::BORDER + border::PARAMS, &texture)?;
            w.wbits(map + label::BORDER + border::FLAGS, 3, 2)?;
            self.map_size = frame.map_size(self.map.zoom_scale);
            set_extent(w, map, (0, 0, self.map_size.0, self.map_size.1))?;
        }
        set_visible(w, controls, "LBL_MAPBORDER", has)?;
        visible(w, arrow, has)?;
        visible(w, map, has)?;
        set_visible(w, controls, "BTN_MINIMAP", has)?;
        match has {
            true => {
                let explored: u32 = self.map.map_data().map_or(0, |(b, _)| b.iter().map(|x| x.count_ones()).sum());
                println!(
                    "ui: minimap {texture}: zoom scale {}, the map {}x{} in a {}x{} view ({explored} explored cells)",
                    self.map.zoom_scale, self.map_size.0, self.map_size.1, frame.view.2, frame.view.3
                );
            }
            false => println!("ui: minimap: none ({texture} or the .are's Map struct missing)"),
        }
        Ok(())
    }

    /// Hides ONLY the vanilla bottom-left 6-slot action bar (`LBL_MOULDING3`, `BTN_ACTION0..5`,
    /// `LBL_ACTION0..5`, `BTN_ACTIONUP0..5`, `BTN_ACTIONDOWN0..5`, `LBL_ACTIONDESC`,
    /// `LBL_ACTIONDESCBG`) while keeping the entire rest of the vanilla KOTOR II HUD visible.
    pub fn set_hide_action_bar(&mut self, hide: bool) {
        if self.hide_action_bar != hide {
            self.hide_action_bar = hide;
            self.shown_actions = None;
        }
    }

    /// Whether the vanilla bottom-left 6-slot action bar is currently hidden.
    #[allow(dead_code)]
    pub fn hide_action_bar(&self) -> bool {
        self.hide_action_bar
    }

    /// Configures Redeemed Action Combat chrome suppression so vanilla turn-based combat queue
    /// and duplicate hostile reticles never collide with Redeemed HUD elements.
    pub fn set_redeemed_chrome(&mut self, suppress_queue: bool, suppress_hostile_target: bool) {
        if self.suppress_combat_queue != suppress_queue {
            self.suppress_combat_queue = suppress_queue;
            self.combat = None;
        }
        if self.suppress_hostile_target != suppress_hostile_target {
            self.suppress_hostile_target = suppress_hostile_target;
        }
    }

    /// Applies or cleanly restores `control::VISIBLE` on ONLY the bottom-left 6-slot action bar
    /// widgets (`LBL_MOULDING3`, `BTN_ACTION0..5`, `LBL_ACTION0..5`, `BTN_ACTIONUP0..5`,
    /// `BTN_ACTIONDOWN0..5`, `LBL_ACTIONDESC`, `LBL_ACTIONDESCBG`).
    pub fn sync_action_bar_visibility(&self, w: &mut MemWorld<ResHost>, controls: &Controls) -> Res<()> {
        if self.hide_action_bar {
            for tag in ["LBL_MOULDING3", "LBL_ACTIONDESC", "LBL_ACTIONDESCBG"] {
                if let Some(c) = find(controls, tag) {
                    w.wbits(c + control::FLAGS, control::VISIBLE | control::ACTIVE, 0)?;
                }
            }
            for i in 0..6 {
                for prefix in ["BTN_ACTION", "LBL_ACTION", "BTN_ACTIONUP", "BTN_ACTIONDOWN"] {
                    if let Some(c) = find(controls, &format!("{prefix}{i}")) {
                        w.wbits(c + control::FLAGS, control::VISIBLE | control::ACTIVE, 0)?;
                    }
                }
            }
            self.action_bar_applied_hidden.set(true);
        } else if self.action_bar_applied_hidden.get() {
            set_visible(w, controls, "LBL_MOULDING3", true)?;
            for i in 0..6 {
                set_visible(w, controls, &format!("BTN_ACTION{i}"), true)?;
                set_visible(w, controls, &format!("LBL_ACTION{i}"), true)?;
                let several = self
                    .shown_actions
                    .as_ref()
                    .and_then(|s| s[i].as_ref())
                    .map_or(self.lists[i].len() > 1, |s| s.several);
                set_visible(w, controls, &format!("BTN_ACTIONUP{i}"), several)?;
                set_visible(w, controls, &format!("BTN_ACTIONDOWN{i}"), several)?;
            }
            let desc_on = !self.name_label.text.is_empty();
            set_visible(w, controls, "LBL_ACTIONDESC", desc_on)?;
            set_visible(w, controls, "LBL_ACTIONDESCBG", desc_on)?;
            self.action_bar_applied_hidden.set(false);
        }
        Ok(())
    }

    /// One frame of CSWGuiMainInterface's update: the party slots, the
    /// reticle and target menu (UpdateIndicator, the menu's name and bar), the combat message
    /// ShowActionQueue's combat
    /// mode, the toggles and the minimap.
    pub fn update(&mut self, w: &mut MemWorld<ResHost>, controls: &Controls, f: &FrameIn, dt: f32) -> Res<()> {
        // : the menu's two timers count down to
        // -1.
        hud_rules::menu_timers(&mut self.message_timer, &mut self.hold_timer, dt);
        self.bar_timer = hud_names::bar_timer_step(self.bar_timer, dt);
        self.update_slots(w, controls, f)?;
        self.update_toggles(w, controls, f)?;
        self.update_combat(w, controls, f, dt)?;
        self.update_target(w, controls, f, dt, true)?;
        self.update_sticky(w, controls, f)?;
        self.update_map(w, controls, f)?;
        self.update_actions(w, controls, f)?;
        self.sync_pad_focus(w, controls)?;
        self.update_flashes(w, controls, dt)?;
        self.update_indicators(w, controls, dt)?;
        Ok(())
    }

    /// Re-projects the selected reticle, target menu, sticky reticle, and minimap arrow using the
    /// current frame's final camera & scene poses without advancing timers or emitting side effects.
    /// Passes `refresh_slots = false` because `gather_projections` leaves `target_menu`/`leader_actions`
    /// as `None`, so the slots populated by `update` must stay intact.
    pub fn refresh_projections(&mut self, w: &mut MemWorld<ResHost>, controls: &Controls, f: &FrameIn) -> Res<()> {
        self.update_target(w, controls, f, 0.0, false)?;
        self.update_sticky(w, controls, f)?;
        self.update_map(w, controls, f)?;
        Ok(())
    }

    /// virtual method's last steps before the queue: on the seven action slots (the
    /// target menu's own three step in the same way): a flash running writes its alpha into the
    /// slot's label, and when it ends the slot is set again.
    fn update_flashes(&mut self, w: &mut MemWorld<ResHost>, controls: &Controls, dt: f32) -> Res<()> {
        for (kind, n) in [("ACTION", 6usize), ("TARGET", 3)] {
            for i in 0..n {
                let flash = if kind == "ACTION" { &mut self.flash[i] } else { &mut self.target_flash[i] };
                let before = flash.phase;
                flash.step(dt);
                let alpha = flash.alpha;
                let ended = before != 0 && flash.phase == 0;
                if before == 0 {
                    continue;
                }
                if let Some(icon) = find(controls, &format!("LBL_{kind}{i}")) {
                    w.wf32(icon + button::BORDER + border::ALPHA, alpha)?;
                    w.wf32(icon + button::HILIGHT + border::ALPHA, alpha)?;
                }
                if ended {
                    // PopulateMenus sets the slot again every frame in the game.
                    if kind == "ACTION" {
                        let slot = self.shown_actions.as_ref().and_then(|s| s[i].clone());
                        set_slot(w, controls, kind, i, slot.as_ref())?;
                    } else {
                        let slot = self.shown_target_slots.as_ref().and_then(|s| s[i].clone());
                        set_slot(w, controls, kind, i, slot.as_ref())?;
                    }
                }
            }
        }
        self.sync_action_bar_visibility(w, controls)?;
        Ok(())
    }

    /// virtual method's loop over the 13 indicators: the four seconds, the sound on
    /// the first frame, and the label's visibility.
    fn update_indicators(&mut self, w: &mut MemWorld<ResHost>, controls: &Controls, dt: f32) -> Res<()> {
        for i in 0..indicators::INDICATORS {
            if self.indicators[i].step(dt) {
                self.sounds.push(INDICATOR_SOUND_ROW);
            }
            if let Some(tag) = indicators::INDICATOR_TAGS[i] {
                set_visible(w, controls, tag, self.indicators[i].shown)?;
            }
        }
        Ok(())
    }

    /// (PopulateMenus' last step) and : the text of the name label above
    /// the action bar (LBL_ACTIONDESC) and where it sits. The mouse entering one of a slot's four
    /// controls selects the slot; the name is the selected slot's entry while one of
    /// its controls is lit, or the bar's message while it runs. `hover` is the control under the
    /// mouse (0 none); `resolve` gives an entry's text (its Name made into text).
    pub fn update_name(&mut self, w: &mut MemWorld<ResHost>, controls: &Controls, hover: u32, resolve: &mut dyn FnMut(&mut MemWorld<ResHost>, &Entry) -> String) -> Res<()> {
        if self.hide_action_bar {
            self.sync_action_bar_visibility(w, controls)?;
            return Ok(());
        }
        if hover != 0
            && let Some((tag, _, _)) = controls.iter().find(|c| c.2 == hover)
        {
            for prefix in ["BTN_ACTIONUP", "BTN_ACTIONDOWN", "BTN_ACTION", "LBL_ACTION"] {
                if let Some(n) = tag.strip_prefix(prefix).and_then(|n| n.parse::<usize>().ok()).filter(|&n| n < 6) {
                    self.name_slot = n;
                }
            }
        }
        let slot = self.name_slot;
        // The slot is "selected" for the name when one of its four controls is lit.
        let mut lit = false;
        for kind in ["BTN_ACTION", "LBL_ACTION", "BTN_ACTIONUP", "BTN_ACTIONDOWN"] {
            if let Some(c) = find(controls, &format!("{kind}{slot}")) {
                lit |= w.r32(c + control::FLAGS)? & control::ACTIVE != 0;
            }
        }
        let named = if lit {
            let list = &self.lists[slot];
            hud_names::named_entry(list, self.remembered[slot] as i32, |e| e.id).map(|e| (resolve(w, e), e.count))
        } else {
            None
        };
        let message = if self.bar_timer > 0.0 { String::from_utf8_lossy(&w.host.talk(self.bar_message)).into_owned() } else { String::new() };
        let label = hud_names::name_label(self.bar_timer, &message, named.as_ref().map(|(n, c)| (n.as_str(), *c)));
        let Some(l) = find(controls, "LBL_ACTIONDESC") else { return Ok(()) };
        if self.name_shown.as_deref() != Some(label.text.as_str()) {
            let s = w.scratch(8)?;
            w.exo_init(s, label.text.as_bytes())?;
            w.tcall(F_TEXT_SET_TEXT, l + label::TEXT + 0x18, &[s])?;
            w.reset_scratch();
            // : the height of the text, the label and its background set to it.
            let ideal = w.vcall(l + label::TEXT, 8, &[])? as i32;
            let at = extent_of(w, l)?;
            let extent = hud_names::name_extent(at, self.name_baseline, ideal);
            set_extent(w, l, extent)?;
            if let Some(bg) = find(controls, "LBL_ACTIONDESCBG") {
                set_extent(w, bg, extent)?;
            }
            if !label.text.is_empty() {
                println!("ui: action name {:?} (slot {slot})", label.text);
            }
            self.name_shown = Some(label.text.clone());
        }
        // The label shows while it has text (the loaded flag isn't traced).
        let on = !label.text.is_empty();
        visible(w, l, on)?;
        set_visible(w, controls, "LBL_ACTIONDESCBG", on)?;
        w.wf32(l + label::TEXT + tsl_gui::obj::text::ALPHA, label.alpha)?;
        self.name_label = label;
        Ok(())
    }

    /// The party member (index in the party) the slot shows.
    pub fn member_in_slot(&self, slot: usize) -> Option<usize> {
        self.slot_member.get(slot).copied().flatten()
    }

    /// The party buttons' tooltips: a button the mouse rests on for the manager's tooltip delay
    /// shows CSWGuiCharButton::DisplayToolTip's text in the tooltip panel
    /// at PositionToolTip's place; moving the mouse, leaving the button or the option off takes it
    /// down. `tip_for(member)` gives the slot object's numbers and names.
    pub fn update_tooltip(&mut self, w: &mut MemWorld<ResHost>, controls: &Controls, mouse: &MouseIn, tip_for: &mut dyn FnMut(usize) -> Option<TipExtra>, dt: f32) -> Res<()> {
        let m = w.manager;
        let delay = w.rf32(m + tsl_gui::obj::manager::TOOLTIP_DELAY)?;
        let gui = gui_size(w)?;
        let slot_member = self.slot_member;
        let numbers: Vec<Option<SlotNumbers>> = self.shown_members.iter().map(|m| m.as_ref().map(|m| (m.rules.hp, m.rules.force))).collect();
        let Some(t) = self.tip.as_mut() else { return Ok(()) };
        let hovered = if mouse.tooltips { mouse.char_button } else { None };
        t.hover = match (hovered, t.hover) {
            (Some(s), Some((h, at, secs))) if h == s && at == mouse.at => Some((s, at, secs + dt)),
            (Some(s), _) => Some((s, mouse.at, 0.0)),
            (None, _) => None,
        };
        let Some((slot, _, secs)) = t.hover else {
            t.up = None;
            return Ok(());
        };
        if secs < delay {
            t.up = None;
            return Ok(());
        }
        let Some(button) = find(controls, &format!("BTN_CHAR{}", slot + 1)) else { return Ok(()) };
        let tip = slot_member[slot].and_then(|member| {
            let ((hp, max_hp), (fp, max_fp)) = numbers.get(member).copied().flatten()?;
            let extra = tip_for(member)?;
            Some(CharTip { vitality: (hp as i32, max_hp as i32), force: (fp as i32, max_fp as i32), level: extra.level, xp_needed: extra.xp_needed, first: extra.first, last: extra.last })
        });
        if t.labels.is_none() {
            let text = |w: &mut MemWorld<ResHost>, strref| String::from_utf8_lossy(&w.host.talk(strref)).into_owned();
            t.labels = Some(tooltip::Labels { xp_needed: text(w, tooltip::STR_XP_NEEDED), level: text(w, tooltip::STR_LEVEL), force: text(w, tooltip::STR_FORCE), vitality: text(w, tooltip::STR_VITALITY) });
        }
        let labels = t.labels.clone().expect("set above");
        // DisplayToolTip's flag test and its bit 6 afterwards.
        let mut flags = w.r32(button + control::FLAGS)?;
        let (shown, text) = tooltip::display_tool_tip(&mut flags, tip.as_ref(), &labels);
        w.w32(button + control::FLAGS, flags)?;
        let Some(text) = text.filter(|_| shown) else {
            t.up = None;
            return Ok(());
        };
        if t.up.as_ref().is_some_and(|(s, shown)| *s == slot && *shown == text) {
            return Ok(());
        }
        // CSWGuiToolTipPanel::SetToolTipText, then PositionToolTip from the text's ideal size.
        let label = t.label;
        let params = label + label::TEXT + 0x18;
        let s = w.scratch(8)?;
        w.exo_init(s, text.as_bytes())?;
        w.tcall(F_TEXT_SET_TEXT, params, &[s])?;
        w.reset_scratch();
        let text_obj = label + label::TEXT;
        let string = w.r32(text_obj + tsl_gui::obj::text::GUI_STRING)?;
        let prop = w.ri32(text_obj + 0x6c)?;
        let scale = indicators::gui_scale(gui.0);
        let font = w.vcall(string, tsl_gui::addr::gui_string::FONT_HEIGHT, &[])? as i32;
        let mut failed = None;
        let (width, height) = tooltip::ideal_size(prop, scale, font, &mut |width| match w.vcall(string, tsl_gui::addr::gui_string::IDEAL_HEIGHT, &[width as u32]) {
            Ok(h) => h as i32,
            Err(e) => {
                failed = Some(e);
                0
            }
        });
        if let Some(e) = failed {
            return Err(e);
        }
        if let Some(extent) = tooltip::position_tool_tip(Some((width, height)), mouse.at, gui) {
            set_extent(w, label, extent)?;
        }
        println!("ui: tooltip over party slot {slot}: {:?}", text);
        t.up = Some((slot, text));
        Ok(())
    }

    /// : shows indicator `kind` (0 journal, 1 credits, 2 plot XP, 3 stealth XP, 4 dark
    /// side, 5 light side, 7 item received, 8 item lost) for four seconds; the XP and shift pairs
    /// hide each other. The caller is the status summary, which redemption doesn't
    /// have: `--drive indicate=N` stands in for it.
    pub fn indicate(&mut self, kind: u8) {
        indicators::show_indicator(&mut self.indicators, kind);
    }

    /// The indicators as they stand (for the tests and the log).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn indicator(&self, kind: usize) -> Indicator {
        self.indicators[kind]
    }

    /// The GUI sounds asked for since the last call, as guisounds.2da rows.
    pub fn take_sounds(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.sounds)
    }

    pub fn cancel_pressed(&mut self) {
        self.sounds.push(0);
        self.pulse = -1.0;
        self.bar_timer = -1.0;
    }

    /// Show a talk-table notice string (such as AI combat style or lightsaber form descriptions)
    /// above the action bar (`LBL_ACTIONDESC` / `LBL_ACTIONDESCBG`) for `seconds`.
    pub fn show_notice(&mut self, strref: u32, seconds: f32) {
        self.bar_message = strref;
        self.bar_timer = seconds.max(0.0);
        self.name_shown = None;
    }

    /// PopulateMenus' slots: a new player character first takes remembered
    /// entries; each slot shows its list's remembered entry, else the first (
    /// ), drawn unusable while the leader can't act.
    fn update_actions(&mut self, w: &mut MemWorld<ResHost>, controls: &Controls, f: &FrameIn) -> Res<()> {
        let Some(l) = &f.leader_actions else {
            return self.sync_action_bar_visibility(w, controls);
        };
        if self.action_leader != Some(l.id) {
            self.action_leader = Some(l.id);
            for (i, d) in l.defaults.iter().enumerate() {
                if let Some(d) = d {
                    self.remembered[i] = *d;
                }
            }
        }
        let slots: [Option<ActionSlot>; 6] = std::array::from_fn(|i| {
            let list = &l.lists[i];
            let e = &list[action_lists::pick(list, self.remembered[i])?];
            Some(ActionSlot { icon: e.icon.clone(), usable: e.usable() && !l.disabled, several: list.len() > 1 })
        });
        self.lists = l.lists.clone();
        if self.shown_actions.as_ref() != Some(&slots) {
            for (i, a) in slots.iter().enumerate() {
                set_action(w, controls, i, a.as_ref())?;
            }
            let shown: Vec<String> = slots.iter().zip(&l.lists).map(|(a, list)| a.as_ref().map_or("-".into(), |a| format!("{}{} of {}", a.icon, if a.usable { "" } else { " (unusable)" }, list.len()))).collect();
            println!("ui: action slots: {}", shown.join(", "));
            self.shown_actions = Some(slots);
        }
        self.sync_action_bar_visibility(w, controls)?;
        Ok(())
    }

    /// An action slot's arrows (`slot` 0-5): BTN_ACTIONUP (and the mouse wheel up over its
    /// LBL_ACTION) is, the entry before the remembered one; BTN_ACTIONDOWN (the
    /// wheel down), the one after; both wrap and need a list of more than one.
    /// The slot shows the new entry from the next update on. False when nothing changed.
    pub fn scroll_action(&mut self, slot: usize, up: bool) -> bool {
        let Some(list) = self.lists.get(slot) else { return false };
        let new = if up { action_lists::previous(list, self.remembered[slot]) } else { action_lists::next(list, self.remembered[slot]) };
        match new {
            Some(id) => {
                self.remembered[slot] = id;
                self.sounds.push(7);
                true
            }
            None => false,
        }
    }

    /// The entry an action slot shows (PopulateMenus' choice), for what a click on it uses.
    pub fn action_entry(&self, slot: usize) -> Option<&Entry> {
        let list = self.lists.get(slot)?;
        list.get(action_lists::pick(list, self.remembered[slot])?)
    }

    fn update_slots(&mut self, w: &mut MemWorld<ResHost>, controls: &Controls, f: &FrameIn) -> Res<()> {
        if self.shown_members == f.members {
            return Ok(());
        }
        self.icons = [(0, 0); 3];
        self.slot_member = [None; 3];
        for i in 0..3 {
            // : member i goes to `slot`; slot i is hidden at the end unless the
            // member is there (a party of two: slot 1 hidden, slot 2 kept for member 1).
            let (slot, keep) = hud_rules::slot_of(i, f.party_count);
            let keep = keep && (f.members[i].is_some() || (f.party_count == 2 && i == 2));
            if let Some(m) = &f.members[i] {
                let n = slot + 1;
                let flags = hud_rules::member_flags(&m.rules);
                self.icons[slot] = hud_rules::member_icons(&m.rules, flags);
                if self.icons[slot] != (0, 0) {
                    println!("ui: party slot {slot} effect icons: good {}, bad {}", self.icons[slot].0, self.icons[slot].1);
                }
                self.slot_member[slot] = Some(i);
                if let Some(l) = find(controls, &format!("LBL_CHAR{n}")) {
                    set_fill(w, l, &m.portrait)?;
                }
                if let Some(b) = find(controls, &format!("PB_VIT{n}")) {
                    // : SetMaxValue, SetCurValue, the colour by poison.
                    let (cur, max) = m.rules.hp;
                    w.tcall(F_PROGRESS_SET_MAX, b, &[max as i32 as u32])?;
                    w.tcall(F_PROGRESS_SET_CUR, b, &[cur as i32 as u32])?;
                    let colour = if m.rules.poisoned { hud_rules::POISONED_COLOR } else { hud_rules::VITALITY_COLOR };
                    for (k, c) in colour.iter().enumerate() {
                        w.w32(b + progress::PROGRESS + border::COLOR + 4 * k as u32, *c)?;
                    }
                }
                if let Some(b) = find(controls, &format!("PB_FORCE{n}")) {
                    let (max, cur) = hud_rules::force_bar(m.rules.force.0, m.rules.force.1);
                    w.tcall(F_PROGRESS_SET_MAX, b, &[max as u32])?;
                    w.tcall(F_PROGRESS_SET_CUR, b, &[cur as u32])?;
                }
                for (tag, on) in hud_rules::slot_controls(true, flags) {
                    set_visible(w, controls, &format!("{tag}{n}"), on)?;
                }
            }
            if !keep {
                for (tag, on) in hud_rules::slot_controls(false, 0) {
                    set_visible(w, controls, &format!("{tag}{}", i + 1), on)?;
                }
            }
        }
        w.reset_scratch();
        self.shown_members = f.members.to_vec();
        Ok(())
    }

    fn update_toggles(&mut self, w: &mut MemWorld<ResHost>, controls: &Controls, f: &FrameIn) -> Res<()> {
        // virtual method: TB_PAUSE lit while paused, TB_SOLO shown with a party and lit in solo mode
        // TB_STEALTH lit in stealth mode
        // BTN_SWAPWEAPONS shown.
        for (tag, on) in [("TB_PAUSE", f.paused), ("TB_SOLO", f.solo), ("TB_STEALTH", f.stealth)] {
            if let Some(c) = find(controls, tag) {
                w.wbits(c + button::TOGGLE_FLAGS, 1, u32::from(on))?;
            }
        }
        set_visible(w, controls, "TB_SOLO", f.solo_shown)?;
        set_visible(w, controls, "BTN_SWAPWEAPONS", true)?;
        Ok(())
    }

    fn update_combat(&mut self, w: &mut MemWorld<ResHost>, controls: &Controls, f: &FrameIn, dt: f32) -> Res<()> {
        if self.suppress_combat_queue {
            if self.combat != Some(false) {
                self.show_action_queue(w, 0)?;
                self.combat = Some(false);
            }
            if let Some(l) = find(controls, "LBL_CMBTMODEMSG") {
                w.wf32(l + label::TEXT + tsl_gui::obj::text::ALPHA, 0.0)?;
            }
            return Ok(());
        }
        // ShowActionQueue(GetCombatMode) (action_queue.rs `show_action_queue`, on the HUD's own words): on a change,
        // the combat panel's backgrounds and buttons, the message and its background and the queue show with combat
        // mode; leaving it makes the message's timer idle.
        if self.combat != Some(f.combat) {
            self.show_action_queue(w, u32::from(f.combat))?;
            if f.combat && self.message.strref == 0 {
                // The leader's party data message UpdateCombatMode replays (CSWPartyMemberData
                // its first value isn't read here): "Combat mode engaged.", as the timer's
                // end and the recovery from debilitation leave it.
                self.message.set(hud_rules::MSG_COMBAT_ENGAGED, false);
            }
            self.combat = Some(f.combat);
        }
        // virtual method runs while bit 1 is set (the combat mode ShowActionQueue
        // keeps): the queue labels' pictures, alphas and flags.
        if self.combat == Some(true) {
            self.apply_queue(w, controls, &f.queue)?;
        }
        // two calls: "Player debilitated." for member 0, the recovery for every
        // member against its own IsDebilitated.
        self.message.party_update(std::array::from_fn(|i| f.members[i].as_ref().map(|m| &m.rules)));
        if let Some(next) = self.message.step(dt) {
            self.message.set(next, false);
        }
        let Some(l) = find(controls, "LBL_CMBTMODEMSG") else { return Ok(()) };
        let params = l + label::TEXT + 0x18;
        if self.message_shown != Some(self.message.strref) && self.message.strref != 0 {
            let text = w.host.talk(self.message.strref);
            let s = w.scratch(8)?;
            w.exo_init(s, &text)?;
            w.tcall(F_TEXT_SET_TEXT, params, &[s])?;
            // SetColor, the highlight colour.
            w.tcall(F_TEXT_SET_COLOR, params, &[tsl_gui::addr::HIGHLIGHT_COLOR])?;
            w.reset_scratch();
            println!("ui: combat message {:?}", String::from_utf8_lossy(&text));
            self.message_shown = Some(self.message.strref);
        }
        w.wf32(l + label::TEXT + tsl_gui::obj::text::ALPHA, self.message.alpha)?;
        Ok(())
    }

    /// ShowActionQueue(on) (below), and the combat message's timer idle when it says so.
    fn show_action_queue(&mut self, w: &mut MemWorld<ResHost>, on: u32) -> Res<()> {
        if run_show_action_queue(w, self.panel, on)? {
            self.message.clear_timer();
        }
        Ok(())
    }

    /// and writes on LBL_QUEUE0..3 (the picture on the label's border
    /// parameters, its alpha, the visible bit).
    fn apply_queue(&mut self, w: &mut MemWorld<ResHost>, controls: &Controls, writes: &[tsl_render::action_queue::Write]) -> Res<()> {
        use tsl_render::action_queue::Write;
        for write in writes {
            let slot = match write {
                Write::Image { slot, .. } | Write::Alpha { slot, .. } | Write::Visible { slot, .. } => *slot,
            };
            let Some(l) = find(controls, &format!("LBL_QUEUE{slot}")) else { continue };
            match write {
                Write::Image { image, .. } => fill(w, l + label::BORDER + border::PARAMS, image)?,
                Write::Alpha { alpha, .. } => w.wf32(l + label::BORDER + border::ALPHA, *alpha)?,
                Write::Visible { on, .. } => visible(w, l, *on)?,
            }
        }
        Ok(())
    }

    /// UpdateStickyTarget: the sticky target's reticle, its size
    /// as the reticle's by distance, "friendlyreticle" or "hostilereticle" at half alpha, shown
    /// only well inside LBL_ARROW_MARGIN in front of the camera; hidden without one.
    fn update_sticky(&mut self, w: &mut MemWorld<ResHost>, controls: &Controls, f: &FrameIn) -> Res<()> {
        let Some(t) = &f.sticky else { return visible(w, self.sticky, false) };
        if self.suppress_hostile_target && t.kind == TargetKind::Creature && !t.friendly {
            return visible(w, self.sticky, false);
        }
        let size = match t.kind {
            TargetKind::Creature => hud_rules::creature_reticle_size(t.d2),
            TargetKind::Object => hud_rules::object_reticle_size(t.d2),
        };
        let gui = gui_size(w)?;
        let margin = match find(controls, "LBL_ARROW_MARGIN") {
            Some(c) => extent_of(w, c)?,
            None => (0, 0, gui.0, gui.1),
        };
        match hud_rules::place_sticky(t.reticle, size, margin) {
            None => Ok(()),
            Some(None) => visible(w, self.sticky, false),
            Some(Some(extent)) => {
                visible(w, self.sticky, true)?;
                set_extent(w, self.sticky, extent)?;
                fill(w, self.sticky + label::BORDER + border::PARAMS, hud_rules::sticky_image(t.friendly))?;
                w.wf32(self.sticky + label::BORDER + border::ALPHA, 0.5)
            }
        }
    }

    fn update_target(&mut self, w: &mut MemWorld<ResHost>, controls: &Controls, f: &FrameIn, dt: f32, refresh_slots: bool) -> Res<()> {
        let gui = gui_size(w)?;
        let suppressed_hostile = f.target.as_ref().is_some_and(|t| {
            self.suppress_hostile_target && t.kind == TargetKind::Creature && !t.friendly
        });
        let Some(t) = f.target.as_ref().filter(|_| !suppressed_hostile) else {
            visible(w, self.reticle, false)?;
            self.menu_on = false;
            self.target_lists = Default::default();
            self.target_kind = -1;
            self.target_text = None;
            if self.shown_target.take().is_some() {
                set_target_shown(w, controls, false)?;
            }
            return Ok(());
        };
        // : a new target restarts the pulse.
        if t.id != self.pulse_target {
            self.pulse_target = t.id;
            self.pulse = -1.0;
        }
        // UpdateIndicator: the reticle's size, picture and place.
        let combat_reticle = t.kind == TargetKind::Creature && !t.friendly && f.combat;
        let mut size = match t.kind {
            TargetKind::Creature => hud_rules::creature_reticle_size(t.d2),
            TargetKind::Object => hud_rules::object_reticle_size(t.d2),
        };
        if combat_reticle {
            size += hud_rules::combat_pulse(&mut self.pulse, dt);
        }
        let images = hud_rules::reticle_images(t.friendly, combat_reticle);
        let margin = match find(controls, "LBL_ARROW_MARGIN") {
            Some(c) => extent_of(w, c)?,
            None => (0, 0, gui.0, gui.1),
        };
        match hud_rules::place_reticle(t.reticle, size, images, margin, gui) {
            Some(r) => {
                set_extent(w, self.reticle, r.extent)?;
                w.wf32(self.reticle + label::BORDER + border::FILL_ANGLE, r.angle)?;
                fill(w, self.reticle + label::BORDER + border::PARAMS, r.image)?;
                visible(w, self.reticle, true)?;
            }
            None => visible(w, self.reticle, false)?,
        }
        if refresh_slots {
            let disabled = f.leader_actions.as_ref().is_some_and(|l| l.disabled);
            self.update_target_slots(w, controls, f.target_menu.as_ref(), disabled)?;
        }
        // (update_target_name) writes the name and the bar's values; here the menu's own
        // parts: the labels shown and the bar's picture (SetFriend).
        self.target_text = Some((t.name.clone(), t.hp));
        self.target_placeable = t.placeable;
        self.target_popup = crate::feedback_play::feedback_info(t.id);
        let shown = (t.friendly, t.poisoned);
        if self.shown_target != Some(shown) {
            set_target_shown(w, controls, true)?;
            if let Some(pb) = find(controls, "PB_HEALTH") {
                fill(w, pb + progress::PROGRESS + border::PARAMS, hud_rules::health_bar_image(t.friendly, t.poisoned))?;
            }
            self.shown_target = Some(shown);
        }
        self.menu_on = true;
        let (Some(name), Some(bar)) = (find(controls, "LBL_NAME"), find(controls, "PB_HEALTH")) else { return Ok(()) };
        let n = extent_of(w, name)?;
        let b = extent_of(w, bar)?;
        let old = self.menu_height;
        let any = self.target_lists.iter().any(|l| !l.is_empty());
        let height = match (any, find(controls, "BTN_TARGET0")) {
            (true, Some(slot)) => {
                let e = extent_of(w, slot)?;
                e.1 + e.3
            }
            _ => b.1 + b.3,
        };
        self.menu_height = height;
        if self.menu_hold || self.hold_timer > 0.0 {
            self.menu_at.1 += old - height;
        } else {
            self.menu_at = hud_rules::place_target_menu(t.menu, (n.2, height), self.menu_at, margin, gui);
        }
        Ok(())
    }

    fn update_target_slots(&mut self, w: &mut MemWorld<ResHost>, controls: &Controls, menu: Option<&crate::hud_target::TargetMenu>, disabled: bool) -> Res<()> {
        match menu {
            Some(m) => {
                self.target_lists = m.lists.clone();
                self.target_kind = m.kind;
            }
            None => {
                self.target_lists = Default::default();
                self.target_kind = -1;
            }
        }
        let row = tsl_render::target_lists::remembered_row(self.target_kind);
        let slots: [Option<ActionSlot>; 3] = std::array::from_fn(|i| {
            let list = &self.target_lists[i];
            let remembered = row.map_or(u32::MAX, |r| self.target_remembered[r][i]);
            let e = &list[action_lists::pick(list, remembered)?];
            Some(ActionSlot { icon: e.icon.clone(), usable: e.usable() && !disabled, several: list.len() > 1 })
        });
        if self.shown_target_slots.as_ref() != Some(&slots) {
            for (i, a) in slots.iter().enumerate() {
                set_slot(w, controls, "TARGET", i, a.as_ref())?;
            }
            let shown: Vec<String> = slots.iter().zip(&self.target_lists).map(|(a, list)| a.as_ref().map_or("-".into(), |a| format!("{}{} of {}", a.icon, if a.usable { "" } else { " (unusable)" }, list.len()))).collect();
            println!("ui: target menu (kind {}): {}", self.target_kind, shown.join(", "));
            self.shown_target_slots = Some(slots);
        }
        Ok(())
    }

    /// The target menu's kind.
    pub fn menu_kind(&self) -> i8 {
        self.target_kind
    }

    /// ` = -1; SetCombatMessage(strref)`: the timer cleared first, so the
    /// message replaces whatever timed one runs.
    pub fn force_combat_message(&mut self, strref: u32) {
        self.message.clear_timer();
        self.message.set(strref, false);
    }

    /// The entry a target slot shows, what keys 1-3 and a click run.
    pub fn target_entry(&self, i: usize) -> Option<&Entry> {
        let list = self.target_lists.get(i)?;
        let remembered = tsl_render::target_lists::remembered_row(self.target_kind).map_or(u32::MAX, |r| self.target_remembered[r][i]);
        list.get(action_lists::pick(list, remembered)?)
    }

    /// The target menu's arrows: Shift+1-3 and BTN_TARGETDOWNi are (the entry
    /// after the remembered one, wrapping; the second when none), BTN_TARGETUPi (the
    /// one before; the last when none); a list of more than one only.
    pub fn scroll_target(&mut self, i: usize, up: bool) -> bool {
        let (Some(list), Some(row)) = (self.target_lists.get(i), tsl_render::target_lists::remembered_row(self.target_kind)) else { return false };
        let remembered = self.target_remembered[row][i];
        match if up { action_lists::previous(list, remembered) } else { action_lists::next(list, remembered) } {
            Some(id) => {
                self.target_remembered[row][i] = id;
                self.sounds.push(7);
                true
            }
            None => false,
        }
    }

    /// : the target menu's name and health bar (hud_target_name.rs), after `update`
    /// has read the target: the popup, the unusable entry's message while its timer runs, the name of
    /// the entry of the slot the mouse last entered while one of its controls is lit, else the object's own name; the bar's
    /// maximum and current as shorts, a maximum of 0 left at 0 (the bar draws full). `resolve` makes
    /// an entry's name (as `update_name`'s). Nothing is written while it is what was last written.
    ///
    /// The name goes to the label through SetNameLabel: a name holding '<' or '{' is first run through
    /// CTlkTable::ParseStr with the player character as the tokens' object, which
    /// replaces a token (`<FullName>`) and drops a brace tag (`{Skirmisher}`); `player` stands for that creature
    /// (menu_data.rs `parsed`). The label showed "<FullName>'s Kolto Tank" and "I{Skirmisher}" (the Peragus scout).
    pub fn update_target_name(&mut self, w: &mut MemWorld<ResHost>, controls: &Controls, player: &crate::gui_dialog::Player, resolve: &mut dyn FnMut(&mut MemWorld<ResHost>, &Entry) -> String) -> Res<()> {
        use tsl_render::hud_target_name::{Entry as NameEntry, Game, In, target_name};
        // The placeable's count of items and UseSearch, read by hud_frame.rs `object_in`.
        struct Host<'a>(&'a ResHost, Option<(bool, u32, i32)>);
        impl Game for Host<'_> {
            fn gui(&self, strref: u32) -> Vec<u8> {
                crate::menu_data::gui_string(self.0, strref)
            }
            fn items(&self) -> u32 {
                self.1.map_or(0, |p| p.1)
            }
            fn use_search(&self) -> i32 {
                self.1.map_or(0, |p| p.2)
            }
        }
        let mut lit = false;
        let slot = self.menu_slot.min(2);
        for tag in ["BTN_TARGET", "LBL_TARGET", "BTN_TARGETUP", "BTN_TARGETDOWN"] {
            if let Some(c) = find(controls, &format!("{tag}{slot}")) {
                lit |= w.r32(c + control::FLAGS)? & control::ACTIVE != 0;
            }
        }
        let list: Vec<Entry> = self.target_lists[slot].clone();
        let entries: Vec<NameEntry> = if lit { list.iter().map(|e| NameEntry { name: resolve(w, e).into_bytes(), id: e.id, stack: e.count }).collect() } else { Vec::new() };
        let remembered = tsl_render::target_lists::remembered_row(self.target_kind).map_or(-1, |row| self.target_remembered[row][slot] as i32);
        let out = {
            let input = self.target_text.as_ref().map(|(name, hp)| In {
                server: true,
                popup_name: &self.target_popup.0,
                popup: self.target_popup.1,
                message_timer: self.message_timer,
                message: self.menu_message,
                lit,
                list: &entries,
                remembered,
                name,
                placeable: self.target_placeable.map(|p| p.0),
                max: hp.1,
                current: hp.0,
            });
            target_name(&Host(&w.host, self.target_placeable), input.as_ref())
        };
        let written = (out.name.clone(), out.bar);
        if self.name_written.as_ref() != Some(&written) {
            if let Some(l) = find(controls, "LBL_NAME") {
                // SetNameLabel's Find(0x3c) / Find(0x7b), then ParseStr.
                let name = crate::menu_data::parsed(&mut w.host, &out.name, player);
                crate::gui_dialog::set_text(w, l, &name)?;
                self.name_label_layout(w)?;
            }
            set_health(w, controls, out.bar)?;
            self.name_written = Some(written);
        }
        Ok(())
    }

    fn name_label_layout(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let m = self.panel + hud_ctor::TARGET_MENU;
        let (left, top, width, _) = extent_of(w, m + 0x1668)?;
        let height = w.vcall(m + 0x1740, 8, &[])? as i32;
        w.reset_scratch();
        for at in [0x1668, 0x17b0] {
            set_extent(w, m + at, (left, top, width, height))?;
        }
        let bottom = top + height;
        let (bar_left, _, bar_width, bar_height) = extent_of(w, m + 0x1a40)?;
        let bar_top = i32::from(w.r8(m + 0x1ba8)?) + bottom;
        for at in [0x1a40, 0x18f8] {
            set_extent(w, m + at, (bar_left, bar_top, bar_width, bar_height))?;
        }
        let dy = i32::from(w.r8(m + 0x1ba9)?) + bottom - w.ri32(m + 0x5c)?;
        for slot in 0..3u32 {
            for at in [0x224, 0x54, 0x3f4, 0x5c4] {
                let c = m + at + slot * 0x750;
                let (l, t, wd, h) = extent_of(w, c)?;
                set_extent(w, c, (l, t + dy, wd, h))?;
            }
        }
        Ok(())
    }

    /// (a personal slot 0-6: keys 4-7, a click on LBL_ACTIONi) and (a
    /// target slot: keys 1-3, a click on BTN_TARGETi / LBL_TARGETi), as hud_entries.rs lists what
    /// they do: the slot's entry, run when it is usable and has a callback; else GUI sound 2 and, with
    /// a reason, the message (the target menu's shows on its name label for 5 s). The effects this
    /// state owns are applied here: the selected slot, the sounds, the message and its timer, the
    /// flash; the rest (the round cleared, the combat message, combat mode, the server creature's
    /// actions) are the caller's, with the entry's callback ([`Activated::Run`]; play_input.rs
    /// `run_entry`).
    pub fn activate(&mut self, target: bool, slot: usize) -> Activated {
        use tsl_render::hud_entries::{self as entries, Effect};
        let (list, remembered): (&[Entry], u32) = if target {
            (self.target_lists.get(slot).map_or(&[][..], |l| &l[..]), tsl_render::target_lists::remembered_row(self.target_kind).map_or(u32::MAX, |r| self.target_remembered[r][slot.min(2)]))
        } else {
            (self.lists.get(slot).map_or(&[][..], |l| &l[..]), self.remembered.get(slot).copied().unwrap_or(u32::MAX))
        };
        let items: Vec<entries::Entry> = list.iter().map(|e| entries::Entry { id: e.id, flags: e.flags, callback: e.act != action_lists::Act::None, object: true }).collect();
        let combat = self.combat == Some(true);
        // The auto-pause (GetAutoPaused) and the player character's own server creature are the caller's.
        let ctx = entries::Context { list: &items, remembered: remembered as i32, player: true, combat, combat_mode: combat, auto_paused: false, kind: self.target_kind, server: true, prompt: false, linked: true };
        let effects = if target { entries::target(&ctx) } else { entries::personal(slot as i32, &ctx) };
        let picked = action_lists::pick(list, remembered).and_then(|i| list.get(i)).cloned();
        let (mut run, mut refused, mut message) = (false, false, None);
        for effect in effects {
            match effect {
                Effect::Select(s) if (s as usize) < self.lists.len() => self.name_slot = s as usize,
                Effect::Sound(row) => {
                    self.sounds.push(row);
                    refused |= row == 2;
                }
                Effect::Message(m) => {
                    message = m;
                    if target {
                        if let Some(m) = m {
                            self.menu_message = m;
                        }
                        self.message_timer = 5.0;
                    } else {
                        if let Some(m) = m {
                            self.bar_message = m;
                        }
                        self.bar_timer = hud_names::MESSAGE_SECONDS;
                    }
                }
                Effect::Flash => {
                    let flash = if target { self.target_flash.get_mut(slot) } else { self.flash.get_mut(slot) };
                    if let Some(f) = flash {
                        f.start(1);
                    }
                }
                Effect::Callback { .. } => run = true,
                _ => {}
            }
        }
        match (picked, run, refused) {
            (Some(e), true, _) => Activated::Run(e),
            (Some(entry), false, true) => Activated::Unusable { entry, message },
            _ => Activated::Nothing,
        }
    }

    /// Controller HUD slot navigation order: target menu slots (6..=8) first so D-Pad immediately
    /// navigates mine/door/enemy actions (`Disable Mine` <-> `Recover Mine`, `Bash` <-> `Security`,
    /// `Attack` <-> `Powers` <-> `Grenades`), followed by personal action bar slots (0..=5).
    pub fn pad_focus(&self) -> Option<usize> {
        self.pad_focus
    }

    pub fn clear_pad_focus(&mut self) {
        self.pad_focus = None;
    }

    fn pad_visible_slots(&self) -> [bool; 9] {
        std::array::from_fn(|i| if i < 6 { !self.hide_action_bar && !self.lists[i].is_empty() } else { self.menu_on && !self.target_lists[i - 6].is_empty() })
    }

    /// Moves controller HUD slot focus left or right across visible target/personal slots.
    pub fn pad_move_horizontal(&mut self, right: bool) -> Option<usize> {
        let visible = self.pad_visible_slots();
        let next = step_pad_focus(self.pad_focus, &visible, right);
        if next.is_some() {
            self.pad_focus = next;
            self.sounds.push(7);
        }
        next
    }

    /// Cycles the entry inside the focused HUD slot (or focuses the first visible slot when
    /// unfocused, so D-Pad Up/Down cycles target feats/powers immediately).
    pub fn pad_scroll_vertical(&mut self, up: bool) -> Option<(usize, bool)> {
        let visible = self.pad_visible_slots();
        let slot = pad_vertical_slot(self.pad_focus, &visible)?;
        let newly_focused = self.pad_focus != Some(slot);
        self.pad_focus = Some(slot);
        let moved = if slot >= 6 { self.scroll_target(slot - 6, up) } else { self.scroll_action(slot, up) };
        if newly_focused && !moved {
            self.sounds.push(7);
        }
        Some((slot, moved))
    }

    /// Applies `pad_focus` to the GUI controls' `control::ACTIVE` highlight bits and updates
    /// `menu_slot` / `name_slot` so `LBL_NAME` / `LBL_ACTIONDESC` display the focused slot's name.
    /// Does nothing when no controller focus is active or being cleared, preserving mouse hover.
    pub fn sync_pad_focus(&mut self, w: &mut MemWorld<ResHost>, controls: &Controls) -> Res<()> {
        let visible = self.pad_visible_slots();
        if self.pad_focus.is_some_and(|s| !visible[s]) {
            self.pad_focus = None;
        }
        if self.pad_focus.is_none() && self.pad_focus_drawn.is_none() {
            return Ok(());
        }
        let set_slot_active = |w: &mut MemWorld<ResHost>, slot: usize, active: bool| -> Res<()> {
            let (btn_tag, lbl_tag) = if slot < 6 {
                (format!("BTN_ACTION{slot}"), format!("LBL_ACTION{slot}"))
            } else {
                let t = slot - 6;
                (format!("BTN_TARGET{t}"), format!("LBL_TARGET{t}"))
            };
            for tag in [&btn_tag, &lbl_tag] {
                if let Some(c) = find(controls, tag) {
                    let flags = w.r32(c + control::FLAGS)?;
                    let want = if active { flags | control::ACTIVE } else { flags & !control::ACTIVE };
                    if want != flags {
                        w.w32(c + control::FLAGS, want)?;
                    }
                }
            }
            Ok(())
        };
        if let Some(slot) = self.pad_focus {
            for i in 0..9 {
                set_slot_active(w, i, i == slot)?;
            }
            if slot >= 6 {
                self.menu_slot = slot - 6;
            } else {
                self.name_slot = slot;
            }
        } else if let Some(old) = self.pad_focus_drawn {
            set_slot_active(w, old, false)?;
        }
        self.pad_focus_drawn = self.pad_focus;
        Ok(())
    }

    /// : the target menu's control under the mouse (GUI pixels): LBL_NAME, PB_HEALTH
    /// then (with an entry in some list) each slot's arrows, its label and its button, measured
    /// from the menu's corner. Over one the menu holds still; leaving it starts
    /// the 0.5 s.
    pub fn menu_hit(&mut self, w: &mut MemWorld<ResHost>, controls: &Controls, x: i32, y: i32) -> Res<Option<MenuPart>> {
        let mut hit = None;
        if self.menu_on {
            let (px, py) = (x - self.menu_at.0, y - self.menu_at.1);
            let inside = |e: (i32, i32, i32, i32)| px >= e.0 && py >= e.1 && px < e.0 + e.2 && py < e.1 + e.3;
            for tag in ["LBL_NAME", "LBL_NAMEBG", "PB_HEALTH", "LBL_HEALTHBG"] {
                if hit.is_none()
                    && let Some(c) = find(controls, tag)
                    && inside(extent_of(w, c)?)
                {
                    hit = Some(MenuPart::Label);
                }
            }
            if hit.is_none() && self.target_lists.iter().any(|l| !l.is_empty()) {
                let mut strip: Option<(i32, i32, i32, i32)> = None;
                for i in 0..3 {
                    if hit.is_some() {
                        break;
                    }
                    for (tag, part) in [(format!("BTN_TARGETUP{i}"), MenuPart::Up(i)), (format!("BTN_TARGETDOWN{i}"), MenuPart::Down(i)), (format!("LBL_TARGET{i}"), MenuPart::Slot(i)), (format!("BTN_TARGET{i}"), MenuPart::Slot(i))] {
                        // The control's own hit test answers for a visible control.
                        if let Some(c) = find(controls, &tag)
                            && w.r32(c + control::FLAGS)? & control::VISIBLE != 0
                        {
                            let e = extent_of(w, c)?;
                            strip = Some(match strip {
                                None => (e.0, e.1, e.0 + e.2, e.1 + e.3),
                                Some((x0, y0, x1, y1)) => (x0.min(e.0), y0.min(e.1), x1.max(e.0 + e.2), y1.max(e.1 + e.3)),
                            });
                            if inside(e) {
                                hit = Some(part);
                                break;
                            }
                        }
                    }
                }
                // Treat narrow gaps between visible target-menu buttons/arrows as part of the menu
                // so slightly off-center clicks never leak through into a 3D scene default attack.
                if hit.is_none()
                    && let Some((x0, y0, x1, y1)) = strip
                    && px >= x0
                    && py >= y0
                    && px < x1
                    && py < y1
                {
                    hit = Some(MenuPart::Label);
                }
            }
        }
        // Keep control::ACTIVE synced with hover on target-menu arrows & buttons so hovering highlights them white.
        // Note: LBL_TARGET{i} sits inside BTN_TARGET{i}, so Slot(i) activates BTN_TARGET{i} (the highlightable button).
        for i in 0..3 {
            for (tag, active) in [
                (format!("BTN_TARGETUP{i}"), hit == Some(MenuPart::Up(i))),
                (format!("BTN_TARGETDOWN{i}"), hit == Some(MenuPart::Down(i))),
                (format!("BTN_TARGET{i}"), hit == Some(MenuPart::Slot(i))),
                (format!("LBL_TARGET{i}"), hit == Some(MenuPart::Slot(i))),
            ] {
                if let Some(c) = find(controls, &tag) {
                    let flags = w.r32(c + control::FLAGS)?;
                    let want = if active { flags | control::ACTIVE } else { flags & !control::ACTIVE };
                    if want != flags {
                        w.w32(c + control::FLAGS, want)?;
                    }
                }
            }
        }
        if self.menu_hold && hit.is_none() {
            self.hold_timer = 0.5;
        }
        if let Some(MenuPart::Slot(i) | MenuPart::Up(i) | MenuPart::Down(i)) = hit {
            self.menu_slot = i;
        }
        self.menu_hold = hit.is_some();
        Ok(hit)
    }

    fn sync_m074_minimap(&mut self, w: &mut MemWorld<ResHost>, controls: &Controls, frame: minimap::Frame, map_ctrl: u32, leader_xy: Option<[f32; 2]>) -> Res<()> {
        let want_m074 = leader_xy.is_some_and(|[x, y]| crate::map_hider::is_in_module_074_area(&self.area_name, x, y));
        if want_m074 == self.m074_map_active {
            return Ok(());
        }
        if want_m074 {
            // Stash the live retail 201tel/202tel explored state before switching to Module 074.
            self.base_map = self.map.clone();
            crate::map_hider::ensure_m074_minimap_texture(w);
            let mut m = AreaMap::of(Some(&crate::map_hider::m074_map_fields()));
            m.explore_all();
            self.map = m;
            self.m074_map_active = true;
            fill(w, map_ctrl + label::BORDER + border::PARAMS, crate::map_hider::M074_MAP_TEXTURE)?;
            w.wbits(map_ctrl + label::BORDER + border::FLAGS, 3, 2)?;
            self.map_size = frame.map_size(self.map.zoom_scale);
            set_extent(w, map_ctrl, (0, 0, self.map_size.0, self.map_size.1))?;
            set_visible(w, controls, "LBL_MAPBORDER", true)?;
            set_visible(w, controls, "LBL_ARROW", true)?;
            visible(w, map_ctrl, true)?;
            set_visible(w, controls, "BTN_MINIMAP", true)?;
        } else {
            // Exiting Module 074: immediately restore retail 201tel/202tel texture & explored cells.
            self.map = self.base_map.clone();
            self.m074_map_active = false;
            let has = self.map.has_map();
            if has {
                fill(w, map_ctrl + label::BORDER + border::PARAMS, &self.base_map_texture)?;
                w.wbits(map_ctrl + label::BORDER + border::FLAGS, 3, 2)?;
                self.map_size = frame.map_size(self.map.zoom_scale);
                set_extent(w, map_ctrl, (0, 0, self.map_size.0, self.map_size.1))?;
            }
            set_visible(w, controls, "LBL_MAPBORDER", has)?;
            set_visible(w, controls, "LBL_ARROW", has)?;
            visible(w, map_ctrl, has)?;
            set_visible(w, controls, "BTN_MINIMAP", has)?;
        }
        Ok(())
    }

    fn update_map(&mut self, w: &mut MemWorld<ResHost>, controls: &Controls, f: &FrameIn) -> Res<()> {
        let (Some(frame), Some(map)) = (self.map_frame, find(controls, "LBL_MAP")) else { return Ok(()) };
        let leader_xy = f.leader.or_else(|| f.party_positions.first().copied()).map(|p| [p[0], p[1]]);
        self.sync_m074_minimap(w, controls, frame, map, leader_xy)?;
        if !self.map.has_map() {
            return Ok(());
        }
        // UpdateMapData: each party member's surroundings explored, and its map pixel (the HUD
        // draws the leader's only).
        for (i, p) in f.party_positions.iter().enumerate() {
            self.map.set_world_point_explored(p[0], p[1], 1);
            self.map.set_member_location(i, p[0], p[1]);
        }
        if let Some(p) = f.leader {
            self.map.set_member_location(0, p[0], p[1]);
        }
        if let Some(pixel) = self.map.member(0) {
            let (x, y) = frame.map_origin(pixel, self.map.zoom_scale);
            set_extent(w, map, (x, y, self.map_size.0, self.map_size.1))?;
        }
        if let Some(arrow) = find(controls, "LBL_ARROW") {
            w.wf32(arrow + label::BORDER + border::FILL_ANGLE, self.map.map_yaw(f.camera_forward))?;
        }
        Ok(())
    }

    /// virtual method's drawing: the minimap in its viewport (LBL_MAP
    /// then LBL_ARROW, over black at the panel's alpha), the panel, then the target menu in its
    /// own viewport.
    pub fn draw(&self, w: &mut MemWorld<ResHost>, controls: &Controls, dt_seconds: f32) -> Res<()> {
        let dt = dt_seconds.to_bits();
        if let (Some(frame), true) = (self.map_frame, self.map.has_map()) {
            let alpha = w.r32(self.panel + panel::ALPHA)?;
            let black = w.scratch(12)?;
            for i in 0..3 {
                w.wf32(black + 4 * i, 0.0)?;
            }
            let (x, y, vw, vh) = frame.view;
            if w.ccall(AUR_OPEN_VIEWPORT, &[x as u32, y as u32, vw as u32, vh as u32, black, 0, alpha])? != 0 {
                for tag in ["LBL_MAP", "LBL_ARROW"] {
                    if tag == "LBL_ARROW" {
                        self.draw_map_transitions(w, controls, frame)?;
                        self.draw_hider(w, controls, frame)?;
                    }
                    if let Some(c) = find(controls, tag)
                        && w.r32(c + control::FLAGS)? & control::VISIBLE != 0
                    {
                        w.vcall(c, V_DRAW, &[dt])?;
                    }
                }
                w.ccall(AUR_CLOSE_VIEWPORT, &[])?;
            }
            w.reset_scratch();
        }
        self.sync_action_bar_visibility(w, controls)?;
        w.tcall(F_PANEL_DRAW, self.panel, &[dt])?;
        w.reset_scratch();
        self.draw_target_menu(w, controls, dt_seconds)?;
        // The slots' effect icons.
        for slot in 0..3 {
            self.draw_effect_icons(w, controls, slot, dt_seconds)?;
        }
        // The tooltip panel, over everything while one is up.
        if let Some(t) = self.tip.as_ref().filter(|t| t.up.is_some()) {
            w.tcall(F_PANEL_DRAW, t.panel, &[dt])?;
            w.reset_scratch();
        }
        Ok(())
    }

    fn draw_effect_icons(&self, w: &mut MemWorld<ResHost>, controls: &Controls, slot: usize, dt: f32) -> Res<()> {
        let n = slot + 1;
        let Some(back) = find(controls, &format!("LBL_CHAR{n}")) else { return Ok(()) };
        if w.r32(back + control::FLAGS)? & control::VISIBLE == 0 {
            return Ok(());
        }
        let (good, bad) = self.icons[slot];
        let scale = indicators::gui_scale(gui_size(w)?.0);
        let view = extent_of(w, back)?;
        for (count, is_good, tag) in [(good, true, "LBL_CMBTEFCTINC"), (bad, false, "LBL_CMBTEFCTRED")] {
            if count == 0 {
                continue;
            }
            let Some(icon) = find(controls, &format!("{tag}{n}")) else { continue };
            let base = extent_of(w, icon)?;
            // : (-1, -1, -1), no fill.
            let none = w.scratch(12)?;
            for i in 0..3 {
                w.wf32(none + 4 * i, -1.0)?;
            }
            if w.ccall(AUR_OPEN_VIEWPORT, &[view.0 as u32, view.1 as u32, view.2 as u32, view.3 as u32, none, 0, 1f32.to_bits()])? != 0 {
                for y in indicators::effect_icon_ys(count, slot == 0, is_good, view.3, base.1, scale) {
                    set_extent(w, icon, (base.0, y, base.2, base.3))?;
                    w.vcall(icon, V_DRAW, &[dt.to_bits()])?;
                }
                set_extent(w, icon, base)?;
                w.ccall(AUR_CLOSE_VIEWPORT, &[])?;
            }
            w.reset_scratch();
        }
        Ok(())
    }

    /// : the target menu in its viewport.
    fn draw_target_menu(&self, w: &mut MemWorld<ResHost>, controls: &Controls, dt: f32) -> Res<()> {
        let dt = dt.to_bits();
        if self.menu_on
            && let (Some(name), Some(bar)) = (find(controls, "LBL_NAME"), find(controls, "PB_HEALTH"))
        {
            let n = extent_of(w, name)?;
            let b = extent_of(w, bar)?;
            // : (-1, -1, -1), no fill.
            let none = w.scratch(12)?;
            for i in 0..3 {
                w.wf32(none + 4 * i, -1.0)?;
            }
            let height = if self.menu_height > 0 { self.menu_height } else { b.1 + b.3 };
            if w.ccall(AUR_OPEN_VIEWPORT, &[self.menu_at.0 as u32, self.menu_at.1 as u32, n.2 as u32, height as u32, none, 0, 1f32.to_bits()])? != 0 {
                for tag in ["LBL_HEALTHBG", "LBL_NAMEBG", "LBL_NAME", "PB_HEALTH"] {
                    if let Some(c) = find(controls, tag) {
                        w.vcall(c, V_DRAW, &[dt])?;
                    }
                }
                // for each slot: BTN, the up and down arrows, LBL, each if visible.
                for i in 0..3 {
                    for tag in [format!("BTN_TARGET{i}"), format!("BTN_TARGETUP{i}"), format!("BTN_TARGETDOWN{i}"), format!("LBL_TARGET{i}")] {
                        if let Some(c) = find(controls, &tag)
                            && w.r32(c + control::FLAGS)? & control::VISIBLE != 0
                        {
                            w.vcall(c, V_DRAW, &[dt])?;
                        }
                    }
                }
                w.ccall(AUR_CLOSE_VIEWPORT, &[])?;
            }
            w.reset_scratch();
        }
        Ok(())
    }

    /// Draws dynamic green area transition bars (such as `207tel`'s Telos Dueling Ring doorway)
    /// inside the minimap viewport directly over `LBL_MAP` and underneath `draw_hider` fog-of-war.
    fn draw_map_transitions(&self, w: &mut MemWorld<ResHost>, controls: &Controls, frame: minimap::Frame) -> Res<()> {
        if self.map_transitions.is_empty() || !self.map.has_map() {
            return Ok(());
        }
        let Some(map) = find(controls, "LBL_MAP") else { return Ok(()) };
        let e = extent_of(w, map)?;
        let green = w.scratch(12)?;
        for (i, c) in crate::map_hider::TRANSITION_LINE_GREEN.iter().enumerate() {
            w.wf32(green + 4 * i as u32, *c)?;
        }
        let one = 1f32.to_bits();
        let clip = (frame.view.2, frame.view.3);
        for tr in &self.map_transitions {
            if let Some([rx, ry, rw, rh]) = tr.rect_in_viewport(&self.map, (e.0, e.1), (e.2, e.3), clip)
                && w.ccall(AUR_OPEN_VIEWPORT, &[rx as u32, ry as u32, rw as u32, rh as u32, green, 0, one])? != 0
            {
                w.ccall(AUR_CLOSE_VIEWPORT, &[])?;
            }
        }
        w.reset_scratch();
        Ok(())
    }

    /// : `blackdot` over every unexplored cell the view shows (the image's dispatch table
    /// with the quad in the view's 0..1 coordinates, here turned into the view's pixels
    /// rounded; the flush draws them white at the GUI's alpha).
    fn draw_hider(&self, w: &mut MemWorld<ResHost>, controls: &Controls, frame: minimap::Frame) -> Res<()> {
        let Some(map) = find(controls, "LBL_MAP") else { return Ok(()) };
        let e = extent_of(w, map)?;
        let white = w.scratch(12)?;
        for i in 0..3 {
            w.wf32(white + 4 * i, 1.0)?;
        }
        let (vw, vh) = (frame.view.2 as f32, frame.view.3 as f32);
        let px = |v: f32, size: f32| (v * size).round() as i32 as u32;
        for [x, y, qw, qh] in frame.hider(&self.map, (e.0, e.1)) {
            w.vcall(self.hider, 0x20, &[px(x, vw), px(y, vh), px(qw, vw), px(qh, vh), 0, 0, white, 1f32.to_bits()])?;
        }
        w.reset_scratch();
        Ok(())
    }

    /// The module's canonical map object (returns the stashed `201tel`/`202tel` base map while
    /// Module 074's off-grid minimap overlay is active so `sync_area_map_to_server` always
    /// persists the module's native `res_x` fog-of-war bitmap rather than M074's `res_x = 16`).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn map(&self) -> &AreaMap {
        if self.m074_map_active {
            &self.base_map
        } else {
            &self.map
        }
    }

    /// Mutable access to the module's canonical map (for NWScript `RevealMap` presentation
    /// requests; targets `base_map` while Module 074's overlay is active).
    pub fn map_mut(&mut self) -> &mut AreaMap {
        if self.m074_map_active {
            &mut self.base_map
        } else {
            &mut self.map
        }
    }

    /// The currently displayed HUD minimap (Module 074 overlay while inside M074, else `map`).
    #[cfg(test)]
    pub fn active_map(&self) -> &AreaMap {
        &self.map
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn target_menu(&self) -> Option<(i32, i32)> {
        self.menu_on.then_some(self.menu_at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_gui::mem::Draw;

    /// The HUD over the install at 1280x720 with 201TEL's map (Modules/201tel.mod's .are).
    fn hud() -> Option<(MemWorld<ResHost>, Controls, State)> {
        // Without the install the tests skip; with it, every step must work.
        let game = tsl_render::steam_install()?;
        let mut w = crate::gui::Gui::world(&game, Some("201tel"), 1280, 720).expect("the GUI world");
        let (panels, controls) = build(&mut w, &[]).expect("the HUD");
        let archive = tsl_formats::archive::Archive::open(game.join("Modules").join("201tel.mod")).expect("201tel.mod");
        let entry = archive.find("201tel", tsl_formats::ResType::from_extension("are").expect("are")).expect("201tel.are").clone();
        let are = tsl_formats::gff::Gff::parse(&archive.read(&entry).expect("read")).expect("the .are");
        let state = State::new(&mut w, &controls, panels[0], "201tel", Some(&are), None).expect("the HUD's state");
        Some((w, controls, state))
    }

    fn member(portrait: &str, hp: (i16, i16)) -> MemberIn {
        MemberIn { portrait: portrait.into(), rules: hud_rules::Member { hp, force: (10, 20), party_member: true, ..Default::default() } }
    }

    fn flags(w: &mut MemWorld<ResHost>, controls: &Controls, tag: &str) -> u32 {
        w.r32(find(controls, tag).expect(tag) + control::FLAGS).unwrap()
    }

    fn shown(w: &mut MemWorld<ResHost>, controls: &Controls, tag: &str) -> bool {
        flags(w, controls, tag) & control::VISIBLE != 0
    }

    #[test]
    fn the_hud_is_the_constructors_object() {
        let Some((mut w, controls, state)) = hud() else { return };
        let p = state.panel;
        assert_eq!(find(&controls, "TB_PAUSE"), Some(p + 0xcb5c));
        assert_eq!(find(&controls, "BTN_CHAR"), Some(p + 0xbdec));
        assert_eq!(find(&controls, "LBL_CHAR2"), Some(p + 0x1f34 + 0xde4 + 0x548));
        assert_eq!(find(&controls, "BTN_CHAR3"), Some(p + 0x1f34 + 2 * 0xde4 + 0xbf8));
        assert_eq!(find(&controls, "LBL_NAME"), Some(p + 0xcc + 0x1668));
        assert_eq!(state.reticle, p + 0x56c8);
        assert_eq!(w.r32(p).unwrap(), hud_ctor::VTABLE);
        assert_eq!(w.r32(p + 0x1523c + control::FLAGS).unwrap() & control::VISIBLE, 0);
        // The 13 indicators' kinds as their Initialize stores them.
        for i in 0..13 {
            assert_eq!(w.r8(p + 0xa908 + i * 0x154 + 0x150).unwrap(), i as u8);
        }
    }

    /// and InitializeMap over 201TEL's map: the leader at (0, 0) is map pixel
    /// (223, 183), so LBL_MAP sits at the view's half less that pixel scaled to the label's
    /// .gui size, its picture lbl_map201tel stretched over it, drawn in the view's viewport over
    /// black, with the arrow turned to the camera's yaw on the map.
    #[test]
    fn the_minimap_follows_the_leader() {
        let Some((mut w, controls, mut state)) = hud() else { return };
        assert!(state.map().has_map());
        let frame = state.map_frame.expect("frame");
        let f = FrameIn { leader: Some([0.0, 0.0, 0.0]), camera_forward: [1.0, 0.0, 0.0], ..Default::default() };
        state.update(&mut w, &controls, &f, 0.0).unwrap();
        assert_eq!(state.map().member(0), Some((223, 183)));
        let map = find(&controls, "LBL_MAP").unwrap();
        let (x, y) = frame.map_origin((223, 183), 1.0);
        let e = extent_of(&mut w, map).unwrap();
        assert_eq!((e.0, e.1), (x, y));
        assert_eq!((e.2, e.3), frame.map_size(1.0));
        // ftol(223 x Lw / 588) and the view's half: the arithmetic minimap.rs pins, on the real sizes.
        assert_eq!(x, frame.view.2 / 2 - (223.0 * frame.label.0 as f64 / 588.0) as i32);
        w.take_draws();
        state.draw(&mut w, &controls, 0.0).unwrap();
        let draws = w.take_draws();
        let (vx, vy, vw, vh) = frame.view;
        let open = draws.iter().position(|d| matches!(d, Draw::Viewport { x, y, w, h, color, .. } if (*x, *y, *w, *h) == (vx, vy, vw, vh) && *color == [0.0; 3])).expect("the map's viewport");
        let picture = draws.iter().position(|d| matches!(d, Draw::Image { name, .. } if name == b"lbl_map201tel")).expect("the map");
        let arrow_angle = state.map().map_yaw([1.0, 0.0, 0.0]);
        let arrow = draws.iter().position(|d| matches!(d, Draw::Image { angle, .. } if *angle == arrow_angle)).expect("the arrow");
        assert!(open < picture && picture < arrow, "{draws:?}");
        // Yaw of +X is -90 (atan2(-1, 0) in degrees), north axis 0.
        assert!((arrow_angle + 90.0).abs() < 1e-4, "{arrow_angle}");
        assert!(
            !draws.iter().any(|d| matches!(d, Draw::Viewport { color, .. } if *color == crate::map_hider::TRANSITION_LINE_GREEN)),
            "201tel minimap must not emit 207tel Dueling Ring green bars"
        );
    }

    #[test]
    fn round10_207tel_minimap_renders_adjoining_dueling_ring_area_and_tracks_leader_inside() {
        let Some((mut w, controls, mut state)) = hud() else { return };
        let Some(game) = tsl_render::steam_install() else { return };
        let res = tsl_render::resources::Resources::new(&game, Some("207tel"), tsl_render::resources::DEFAULT_TEXTURE_PACK).expect("207tel res");
        let are = tsl_formats::gff::Gff::parse(&res.read("207tel", "are").unwrap().unwrap()).unwrap();
        state.enter_area(&mut w, &controls, "207tel", Some(&are), None).unwrap();
        assert!(state.map().has_map());
        // Walk from the Swoop Lounge through the flush doorway straight into the Octagon center!
        let ring_ctr = tsl_sim::phase_a::TEL_RING_CENTER;
        let f = FrameIn {
            leader: Some(ring_ctr),
            party_positions: vec![ring_ctr],
            camera_forward: [0.0, 1.0, 0.0],
            ..Default::default()
        };
        state.update(&mut w, &controls, &f, 0.0).unwrap();
        assert!(
            state.map().member(0).is_some(),
            "leader inside the Octagon Dueling Ring center must project cleanly onto 207tel minimap!"
        );
        assert!(
            state.map().is_world_point_explored(ring_ctr[0], ring_ctr[1]),
            "standing inside the Dueling Ring must uncover its fog-of-war cell"
        );
        w.take_draws();
        state.draw(&mut w, &controls, 0.0).unwrap();
        let draws = w.take_draws();
        let picture = draws.iter().position(|d| matches!(d, Draw::Image { name, .. } if name == b"lbl_map207tel")).expect("lbl_map207tel");
        let arrow_angle = state.map().map_yaw([0.0, 1.0, 0.0]);
        let arrow = draws.iter().rposition(|d| matches!(d, Draw::Image { angle, .. } if *angle == arrow_angle)).expect("minimap arrow");
        assert!(picture < arrow, "composited lbl_map207tel must draw under the player arrow");
        // Verify the in-memory `lbl_map207tel` texture carries BOTH Chamber 1 Lobby and Chamber 2 UFC Octagon floor!
        let tex = w.host.texture("lbl_map207tel").expect("lbl_map207tel");
        let (tw, th) = (tex.texture.width as usize, tex.texture.height as usize);
        let rgba = tex.texture.rgba(0, 0).expect("rgba");
        for [wx, wy] in [
            [ring_ctr[0], ring_ctr[1]],
            crate::map_hider::TEL207_DOJO_LOBBY_CENTER,
            crate::map_hider::TEL207_DOJO_OCT_CENTER,
        ] {
            let (ok, px, py) = state.map().map_pixel(wx, wy);
            assert!(ok);
            let ix = ((px as usize) * tw / 588).min(tw - 1);
            let iy_bot = th - 1 - ((py as usize) * th / 294).min(th - 1);
            let idx = (iy_bot * tw + ix) * 4;
            assert!(
                rgba[idx] >= 65 && rgba[idx + 1] >= 65,
                "HUD minimap lbl_map207tel must contain painted 2-chamber dojo floor at ({wx},{wy}) -> ({ix},{iy_bot}), got {:?}",
                &rgba[idx..idx + 4]
            );
        }
    }

    #[test]
    fn m074_minimap_switches_automatically_on_enter_and_restores_on_exit() {
        let Some((mut w, controls, mut state)) = hud() else { return };
        assert!(state.map().has_map());
        // Walk inside retail 201tel first and verify explored bit at (0, 0).
        let retail_f = FrameIn {
            leader: Some([0.0, 0.0, 0.0]),
            party_positions: vec![[0.0, 0.0, 0.0]],
            camera_forward: [0.0, 1.0, 0.0],
            ..Default::default()
        };
        state.update(&mut w, &controls, &retail_f, 0.0).unwrap();
        assert!(state.map().is_world_point_explored(0.0, 0.0));
        w.take_draws();
        state.draw(&mut w, &controls, 0.0).unwrap();
        let d0 = w.take_draws();
        assert!(d0.iter().any(|d| matches!(d, Draw::Image { name, .. } if name == b"lbl_map201tel")));

        // Enter Module 074 Outer Trade Concourse: HUD minimap must switch cleanly to `lbl_map_m074`
        // with full exploration (no fog-of-war blacking out the apron) and live arrow tracking.
        let m074_pos = tsl_sim::citadel_hangar_shop::YARD_ENTRY_POS;
        let m074_f = FrameIn {
            leader: Some(m074_pos),
            party_positions: vec![m074_pos],
            camera_forward: [0.0, 1.0, 0.0],
            ..Default::default()
        };
        state.update(&mut w, &controls, &m074_f, 0.0).unwrap();
        assert!(state.m074_map_active);
        assert!(state.active_map().member(0).is_some(), "leader inside Module 074 must project cleanly onto M074 minimap");
        assert!(state.active_map().is_world_point_explored(234.0, -124.5), "Module 074 minimap must be fully explored");
        w.take_draws();
        state.draw(&mut w, &controls, 0.0).unwrap();
        let d1 = w.take_draws();
        assert!(
            d1.iter().any(|d| matches!(d, Draw::Image { name, .. } if name == crate::map_hider::M074_MAP_TEXTURE.as_bytes())),
            "HUD minimap must draw lbl_map_m074 when inside Module 074"
        );

        // Exit Module 074 back to retail 201tel: must immediately restore `lbl_map201tel` AND keep
        // previously explored retail cells intact!
        state.update(&mut w, &controls, &retail_f, 0.0).unwrap();
        assert!(!state.m074_map_active);
        assert!(state.map().is_world_point_explored(0.0, 0.0), "retail 201tel explored cells must survive M074 round-trip");
        w.take_draws();
        state.draw(&mut w, &controls, 0.0).unwrap();
        let d2 = w.take_draws();
        assert!(
            d2.iter().any(|d| matches!(d, Draw::Image { name, .. } if name == b"lbl_map201tel")),
            "HUD minimap must restore lbl_map201tel immediately upon exiting Module 074"
        );
    }

    #[test]
    fn m074_overlay_preserves_201tel_native_fog_of_war_persistence_bitmap() {
        let Some((mut w, controls, mut state)) = hud() else { return };
        let retail_f = FrameIn {
            leader: Some([0.0, 0.0, 0.0]),
            party_positions: vec![[0.0, 0.0, 0.0]],
            camera_forward: [0.0, 1.0, 0.0],
            ..Default::default()
        };
        state.update(&mut w, &controls, &retail_f, 0.0).unwrap();
        let (base_bits, (_, base_res_x, base_res_y)) = state
            .map()
            .map_data()
            .expect("201tel must expose native AreaMapData");
        let base_bits = base_bits.to_vec();
        assert_eq!(base_res_x, 24, "201tel native fog-of-war grid must have res_x == 24");

        // Enter Module 074: active_map() switches to M074 (res_x == 16), while map() / map_mut()
        // keep returning 201tel's native res_x == 24 bitmap so sync_area_map_to_server never
        // corrupts save-state fog-of-war!
        let m074_pos = tsl_sim::citadel_hangar_shop::YARD_ENTRY_POS;
        let m074_f = FrameIn {
            leader: Some(m074_pos),
            party_positions: vec![m074_pos],
            camera_forward: [0.0, 1.0, 0.0],
            ..Default::default()
        };
        state.update(&mut w, &controls, &m074_f, 0.0).unwrap();
        assert!(state.m074_map_active);

        let (m074_bits, (_, m074_res_x, _)) = state
            .active_map()
            .map_data()
            .expect("active_map must expose M074 overlay bitmap");
        assert_eq!(m074_res_x, 16, "Module 074 display overlay uses res_x == 16");
        assert!(!m074_bits.is_empty());

        let (persisted_bits, (_, persisted_res_x, persisted_res_y)) = state
            .map()
            .map_data()
            .expect("state.map() must still expose 201tel canonical bitmap inside M074");
        assert_eq!(persisted_res_x, 24, "persisted res_x must remain 201tel's native 24, not M074's 16");
        assert_eq!(persisted_res_y, base_res_y);
        assert_eq!(persisted_bits, base_bits.as_slice());

        // map_mut() must also target 201tel's canonical base_map while inside Module 074.
        let (_, (_, mut_res_x, _)) = state
            .map_mut()
            .map_data()
            .expect("state.map_mut() must target 201tel canonical bitmap inside M074");
        assert_eq!(mut_res_x, 24);
    }

    /// The party button's tooltip: after the manager's delay of resting on BTN_CHAR1 the panel
    /// shows the text tooltip.rs builds at PositionToolTip's place (15 pixels from the mouse, the
    /// panel's extent the text's ideal size plus 8), and moving the mouse takes it down.
    #[test]
    fn a_party_button_shows_its_tooltip_after_the_delay() {
        let Some((mut w, controls, mut state)) = hud() else { return };
        let f = FrameIn { members: [Some(member("po_pfhc06", (60, 60))), None, None], party_count: 1, ..Default::default() };
        state.update(&mut w, &controls, &f, 0.0).unwrap();
        let extra = || Some(TipExtra { level: 7, xp_needed: 1250, first: "Atton".into(), last: "Rand".into() });
        let mouse = MouseIn { char_button: Some(0), at: (300, 200), tooltips: true };
        let delay = w.rf32(w.manager + tsl_gui::obj::manager::TOOLTIP_DELAY).unwrap();
        assert_eq!(delay, 0.5);
        // The first frame on the button starts the count; each later one adds its time.
        for _ in 0..2 {
            state.update_tooltip(&mut w, &controls, &mouse, &mut |_| extra(), 0.3).unwrap();
            assert!(state.tip.as_ref().unwrap().up.is_none(), "before the delay");
        }
        state.update_tooltip(&mut w, &controls, &mouse, &mut |_| extra(), 0.3).unwrap();
        let (slot, text) = state.tip.as_ref().unwrap().up.clone().expect("up after 0.6 s");
        assert_eq!(slot, 0);
        assert_eq!(text, "Atton Rand
Vitality: 60/60
Force: 10/20
Level: 7
XP Needed to Level: 1250");
        // BTN_CHAR1's bit 6 (the tooltip is up) as DisplayToolTip sets it.
        assert!(flags(&mut w, &controls, "BTN_CHAR1") & tooltip::TIP_UP != 0);
        let label = state.tip.as_ref().unwrap().label;
        let e = extent_of(&mut w, label).unwrap();
        assert_eq!((e.0, e.1), (315, 215), "15 pixels from the mouse");
        assert!(e.2 > 8 && e.3 > 8, "{e:?}");
        w.take_draws();
        state.draw(&mut w, &controls, 0.0).unwrap();
        assert!(w.take_draws().iter().any(|d| matches!(d, Draw::Text { .. })), "the panel draws its text");
        // Moving the mouse, or the option off, takes it down.
        state.update_tooltip(&mut w, &controls, &MouseIn { at: (301, 200), ..mouse.clone() }, &mut |_| extra(), 0.1).unwrap();
        assert!(state.tip.as_ref().unwrap().up.is_none());
        let off = MouseIn { tooltips: false, ..mouse };
        state.update_tooltip(&mut w, &controls, &off, &mut |_| extra(), 1.0).unwrap();
        assert!(state.tip.as_ref().unwrap().up.is_none());
    }

    /// label: a lit slot shows its entry's name (with the stack after it above
    /// one), a refused entry's message takes over for five seconds with the alpha fading in the
    /// last 2.5 s, and the label's extent grows up from its loaded bottom edge.
    #[test]
    fn the_action_bar_names_its_entry() {
        let Some((mut w, controls, mut state)) = hud() else { return };
        let mut e = Entry::new(5, "ip_heal");
        e.name = action_lists::Name::Strref(0x1ea6f);
        e.count = 3;
        state.lists[2] = vec![Entry::new(4, ""), e];
        state.remembered[2] = 5;
        let mut resolve = |w: &mut MemWorld<ResHost>, e: &Entry| String::from_utf8_lossy(&w.host.talk(match e.name { action_lists::Name::Strref(r) => r, _ => 0 })).into_owned();
        // Not lit: no name.
        state.name_slot = 2;
        state.update_name(&mut w, &controls, 0, &mut resolve).unwrap();
        assert_eq!(state.name_label.text, "");
        assert!(!shown(&mut w, &controls, "LBL_ACTIONDESC"));
        // Lit (the mouse on LBL_ACTION2): the name and the stack.
        let lbl = find(&controls, "LBL_ACTION2").unwrap();
        w.wbits(lbl + control::FLAGS, control::ACTIVE, control::ACTIVE).unwrap();
        state.update_name(&mut w, &controls, lbl, &mut resolve).unwrap();
        assert_eq!(state.name_label.text, "Nothing (3)");
        assert!(shown(&mut w, &controls, "LBL_ACTIONDESC"));
        let desc = find(&controls, "LBL_ACTIONDESC").unwrap();
        let e = extent_of(&mut w, desc).unwrap();
        assert_eq!(e.1 + e.3, state.name_baseline, "the label hangs from its baseline");
        // A refused entry's message for five seconds, the bar's timer running down.
        state.bar_message = 0x96d5;
        state.bar_timer = 5.0;
        state.update_name(&mut w, &controls, lbl, &mut resolve).unwrap();
        assert_eq!(state.name_label.text, String::from_utf8_lossy(&w.host.talk(0x96d5)));
        assert_eq!(state.name_label.alpha, 1.0);
        state.bar_timer = hud_names::bar_timer_step(state.bar_timer, 4.0);
        state.update_name(&mut w, &controls, lbl, &mut resolve).unwrap();
        assert_eq!(state.name_label.alpha, 0.4);
        state.bar_timer = hud_names::bar_timer_step(state.bar_timer, 4.0);
        assert_eq!(state.bar_timer, -1.0);
        state.update_name(&mut w, &controls, lbl, &mut resolve).unwrap();
        assert_eq!(state.name_label.text, "Nothing (3)");
    }

    /// A slot's effect icons: Initialize moved the two icon labels to LBL_CHAR's own
    /// coordinates, and with LBL_CHAR shown the good icons and then the bad ones are drawn as
    /// labels in a viewport of LBL_CHAR's extent, the good arrow (lbl_micomeff02) and the bad
    /// (lbl_micomeff01) each as many times as the list holds.
    #[test]
    fn the_action_queue_labels_follow_the_fills_writes_in_combat_mode() {
        use tsl_render::action_queue::Write;
        let Some((mut w, controls, mut state)) = hud() else { return };
        let writes = vec![
            Write::Image { slot: 0, image: "i_attack".into() },
            Write::Alpha { slot: 0, alpha: 0.25 },
            Write::Visible { slot: 0, on: true },
            Write::Visible { slot: 1, on: false },
        ];
        // Out of combat mode the labels are hidden and the queue is not run.
        state.update(&mut w, &controls, &FrameIn { combat: false, queue: writes.clone(), ..Default::default() }, 0.1).unwrap();
        assert!(!shown(&mut w, &controls, "LBL_QUEUE0"));
        state.update(&mut w, &controls, &FrameIn { combat: true, queue: writes, ..Default::default() }, 0.1).unwrap();
        let q0 = find(&controls, "LBL_QUEUE0").unwrap();
        assert!(shown(&mut w, &controls, "LBL_QUEUE0") && !shown(&mut w, &controls, "LBL_QUEUE1"));
        assert_eq!(w.rf32(q0 + label::BORDER + border::ALPHA).unwrap(), 0.25);
    }

    /// bar: SetMaxValue((short)maximum) and SetCurValue((short)current) as they come, so a maximum of 0
    /// stays 0 (the bar draws full: CSWGuiProgressBar::SetExtent does not scale for it) and a current past the
    /// maximum is the bar's own clamp.
    #[test]
    fn the_health_bar_takes_the_hit_points_as_shorts() {
        let Some((mut w, controls, mut state)) = hud() else { return };
        let mut target = TargetIn {
            id: 7,
            name: b"Technician".to_vec(),
            hp: (19, 0),
            kind: TargetKind::Creature,
            friendly: false,
            poisoned: false,
            d2: 100.0,
            reticle: Projected::Front(640.0, 300.0),
            menu: Projected::Front(640.0, 260.0),
            placeable: None,
        };
        let bar = find(&controls, "PB_HEALTH").unwrap();
        let mut at = |state: &mut State, w: &mut MemWorld<ResHost>, hp: (i32, i32)| {
            target.hp = hp;
            state.update(w, &controls, &FrameIn { target: Some(target.clone()), ..Default::default() }, 0.0).unwrap();
            state.update_target_name(w, &controls, &crate::gui_dialog::Player::default(), &mut |_, _| String::new()).unwrap();
            (w.r32(bar + progress::MAX).unwrap() as i32, w.r32(bar + progress::CUR).unwrap() as i32)
        };
        // A maximum of 0: the maximum stays 0 and the current is clamped to it by SetCurValue.
        assert_eq!(at(&mut state, &mut w, (19, 0)), (0, 0));
        assert_eq!(at(&mut state, &mut w, (19, 40)), (40, 19));
        // 16 bits: 0x10028 reads as 0x28, and a negative current as 0.
        assert_eq!(at(&mut state, &mut w, (-5, 0x1_0028)), (0x28, 0));
        // A current above the maximum is cut to it.
        assert_eq!(at(&mut state, &mut w, (900, 40)), (40, 40));
    }

    #[test]
    fn a_target_s_hit_points_reach_the_bar_as_the_low_sixteen_bits() {
        let Some((mut w, controls, _)) = hud() else { return };
        let bar = find(&controls, "PB_HEALTH").unwrap();
        let mut at = |cur: u32, max: u32| {
            set_target(&mut w, &controls, Some((b"Technician", cur, max))).unwrap();
            (w.r32(bar + progress::MAX).unwrap() as i32, w.r32(bar + progress::CUR).unwrap() as i32)
        };
        assert_eq!(at(9, 9), (9, 9));
        assert_eq!(at((-11i32) as u32, 9), (9, 0), "a negative current: the bar's own clamp, not the unsigned 4294967285 cut to the maximum");
        assert_eq!(at(40000, 50), (50, 0), "a sum past 32767 is a negative short");
        assert_eq!(at(0x1_0005, 50), (50, 5), "and the low sixteen bits when they are small");
    }

    /// UpdateIndicator case 9 (a placeable; 10, a door, the same): the reticle label shows at
    /// the object's size by distance (32 from 10 m, 64 within 5 m) with "friendlyreticle2", the target menu's name
    /// and bar show (SetFriend), and adds " (" + GUI string 0x1ea6e + ")" to the name of a placeable
    /// with an inventory that holds nothing (0x1ea6f when UseSearch is set). redemption drew none of it for a door or
    /// a placeable (the user's 15a: T3-M4 targets only placeables and doors in 001EBO).
    #[test]
    fn a_placeable_target_shows_its_reticle_and_menu() {
        let Some((mut w, controls, mut state)) = hud() else { return };
        let mut target = TargetIn {
            id: 0x8a,
            name: b"Footlocker".to_vec(),
            hp: (15, 15),
            kind: TargetKind::Object,
            friendly: true,
            poisoned: false,
            d2: 49.0,
            reticle: Projected::Front(640.0, 300.0),
            menu: Projected::Front(640.0, 300.0),
            placeable: Some((true, 0, 0)),
        };
        state.update(&mut w, &controls, &FrameIn { target: Some(target.clone()), ..Default::default() }, 0.0).unwrap();
        let reticle = state.reticle;
        assert!(w.r32(reticle + control::FLAGS).unwrap() & control::VISIBLE != 0, "the reticle shows");
        let e = extent_of(&mut w, reticle).unwrap();
        assert_eq!((e.2, e.3), (hud_rules::object_reticle_size(49.0), hud_rules::object_reticle_size(49.0)));
        assert_eq!((e.0 + e.2 / 2, e.1 + e.3 / 2), (640, 300), "centred on GetReticlePoint's point");
        assert!(shown(&mut w, &controls, "LBL_NAME") && shown(&mut w, &controls, "PB_HEALTH"));
        state.update_target_name(&mut w, &controls, &crate::gui_dialog::Player::default(), &mut |_, _| String::new()).unwrap();
        let empty = crate::menu_data::gui_string(&w.host, 0x1ea6e);
        assert_eq!(state.name_written.as_ref().map(|n| n.0.clone()), Some([&b"Footlocker ("[..], &empty, b")"].concat()));
        // An item in it: the plain name; a placeable without an inventory: the plain name too.
        target.placeable = Some((true, 1, 0));
        state.update(&mut w, &controls, &FrameIn { target: Some(target.clone()), ..Default::default() }, 0.0).unwrap();
        state.update_target_name(&mut w, &controls, &crate::gui_dialog::Player::default(), &mut |_, _| String::new()).unwrap();
        assert_eq!(state.name_written.as_ref().map(|n| n.0.clone()), Some(b"Footlocker".to_vec()));
    }

    /// SetNameLabel: a name with '<' or '{' goes through CTlkTable::ParseStr about the player
    /// character before the label takes it: the token is the player's name and a brace tag is dropped with its braces
    /// (ParseStr copies up to the '{' and goes on after the '}'). The Peragus scout's label read "<FullName>'s Kolto Tank"
    /// and "I{Skirmisher}" (talk table row 125923, "Mining Droid Mark I{Skirmisher}", its left part cut off).
    #[test]
    fn the_target_name_goes_through_parse_str() {
        let Some((mut w, controls, mut state)) = hud() else { return };
        let player = crate::gui_dialog::Player { first_name: "Vynar".into(), last_name: "Hano".into(), ..Default::default() };
        let label = find(&controls, "LBL_NAME").unwrap();
        let mut shown = |state: &mut State, w: &mut MemWorld<ResHost>, name: &[u8], placeable: Option<(bool, u32, i32)>| {
            let kind = if placeable.is_some() { TargetKind::Object } else { TargetKind::Creature };
            let target = TargetIn { id: 0x8a, name: name.to_vec(), hp: (15, 15), kind, friendly: placeable.is_some(), poisoned: false, d2: 49.0, reticle: Projected::Front(640.0, 300.0), menu: Projected::Front(640.0, 300.0), placeable };
            state.update(w, &controls, &FrameIn { target: Some(target), ..Default::default() }, 0.0).unwrap();
            state.update_target_name(w, &controls, &player, &mut |_, _| String::new()).unwrap();
            crate::gui_menu::text_of(w, tsl_gui::snapshot::Class::Label, label)
        };
        assert_eq!(shown(&mut state, &mut w, b"Mining Droid Mark I{Skirmisher}", None), "Mining Droid Mark I");
        assert_eq!(shown(&mut state, &mut w, b"<FullName>'s Kolto Tank", Some((false, 0, 0))), "Vynar Hano's Kolto Tank");
        // A plain name is left as it is.
        assert_eq!(shown(&mut state, &mut w, b"Footlocker", Some((false, 0, 0))), "Footlocker");
        let m = state.panel + hud_ctor::TARGET_MENU;
        assert_eq!(Some(m + 0x1668), find(&controls, "LBL_NAME"));
        assert_eq!(Some(m + 0x1a40), find(&controls, "PB_HEALTH"));
        let one = extent_of(&mut w, label).unwrap();
        let gap = i32::from(w.r8(m + 0x1ba8).unwrap());
        let bar = |w: &mut MemWorld<ResHost>| extent_of(w, m + 0x1a40).unwrap();
        assert_eq!(bar(&mut w).1, one.1 + one.3 + gap, "the bar under the name");
        // A name the label's width wraps: the label grows by its lines, the bar and the slots go down with it.
        let slot = |w: &mut MemWorld<ResHost>| extent_of(w, m + 0x54).unwrap();
        let slot_before = slot(&mut w);
        let long = b"A name far too long for the target menu's one line of text to hold";
        shown(&mut state, &mut w, long, None);
        let two = extent_of(&mut w, label).unwrap();
        assert!(two.3 > one.3, "{one:?} -> {two:?}");
        assert_eq!((two.0, two.1, two.2), (one.0, one.1, one.2));
        assert_eq!(bar(&mut w).1, two.1 + two.3 + gap);
        assert_eq!(slot(&mut w).1 - slot_before.1, two.3 - one.3, "the slots move down by the growth");
        // And back to one line.
        shown(&mut state, &mut w, b"Footlocker", None);
        assert_eq!(extent_of(&mut w, label).unwrap(), one);
        assert_eq!(slot(&mut w), slot_before);
    }

    /// SetNameLabel runs CTlkTable::ParseStr over a name with a '<' or a '{' before the label takes it: a looted
    /// corpse of 101PER (LocName 127169, "Corpse{Morgue}") reads "Corpse (Nothing)", its {comment} dropped. The viewer set
    /// the raw text, which wrapped in the label and showed "(Nothing)" alone (fix4-leftovers-view, over the gui lane's
    /// SetNameLabel: the same parse, the label's layout with it).
    #[test]
    fn a_target_name_with_a_comment_is_parsed_as_set_name_label_does() {
        let Some((mut w, controls, mut state)) = hud() else { return };
        let target = TargetIn {
            id: 0x8b,
            name: b"Corpse{Morgue}".to_vec(),
            hp: (15, 15),
            kind: TargetKind::Object,
            friendly: true,
            poisoned: false,
            d2: 4.0,
            reticle: Projected::Front(640.0, 300.0),
            menu: Projected::Front(640.0, 300.0),
            placeable: Some((true, 0, 0)),
        };
        state.update(&mut w, &controls, &FrameIn { target: Some(target), ..Default::default() }, 0.0).unwrap();
        state.update_target_name(&mut w, &controls, &crate::gui_dialog::Player::default(), &mut |_, _| String::new()).unwrap();
        let empty = crate::menu_data::gui_string(&w.host, 0x1ea6e);
        let label = find(&controls, "LBL_NAME").unwrap();
        let expected = format!("Corpse ({})", String::from_utf8_lossy(&empty));
        assert_eq!(crate::gui_menu::text_of(&mut w, tsl_gui::snapshot::Class::Label, label), expected, "ParseStr dropped the comment");
    }

    /// A door's name goes through the same SetNameLabel as a creature's or a placeable's: 106PER's
    /// Door_to_103PER2 is named "Door {103PER2}" (its LocName), and ParseStr drops the braced note. The
    /// t3m4 lane's screenshot (t3-lower-door, "Door {103PER2}") was made on its branch, before the gui lane's
    /// SetNameLabel reached master.
    #[test]
    fn a_door_s_name_with_an_editor_note_is_parsed_too() {
        let Some((mut w, controls, mut state)) = hud() else { return };
        let target = TargetIn {
            id: 0x9a,
            name: b"Door {103PER2}".to_vec(),
            hp: (10, 10),
            kind: TargetKind::Object,
            friendly: true,
            poisoned: false,
            d2: 9.0,
            reticle: Projected::Front(640.0, 300.0),
            menu: Projected::Front(640.0, 300.0),
            placeable: None,
        };
        state.update(&mut w, &controls, &FrameIn { target: Some(target), ..Default::default() }, 0.0).unwrap();
        state.update_target_name(&mut w, &controls, &crate::gui_dialog::Player::default(), &mut |_, _| String::new()).unwrap();
        let label = find(&controls, "LBL_NAME").unwrap();
        let shown = crate::gui_menu::text_of(&mut w, tsl_gui::snapshot::Class::Label, label);
        assert!(!shown.contains('{') && shown.trim_end() == "Door", "{shown:?}");
    }

    #[test]
    fn a_locked_door_shows_its_feedback_text_for_five_seconds() {
        let Some((mut w, controls, mut state)) = hud() else { return };
        let id = 0x4d1;
        let target = TargetIn {
            id,
            name: b"Engine Room Door".to_vec(),
            hp: (1, 1),
            kind: TargetKind::Object,
            friendly: true,
            poisoned: false,
            d2: 4.0,
            reticle: Projected::Front(640.0, 300.0),
            menu: Projected::Front(640.0, 300.0),
            placeable: None,
        };
        let label = find(&controls, "LBL_NAME").unwrap();
        let frame = |w: &mut MemWorld<ResHost>, state: &mut State| {
            state.update(w, &controls, &FrameIn { target: Some(target.clone()), ..Default::default() }, 0.0).unwrap();
            state.update_target_name(w, &controls, &crate::gui_dialog::Player::default(), &mut |_, _| String::new()).unwrap();
            crate::gui_menu::text_of(w, tsl_gui::snapshot::Class::Label, label)
        };
        // SubtractWorldTimes within one day.
        let subtract = |a: (u32, u32), b: (u32, u32)| Some((a.0 - b.0, a.1 - b.1));
        crate::feedback_play::feedback_info_frame(Some((1, 1000)), subtract);
        assert_eq!(frame(&mut w, &mut state), "Engine Room Door");
        crate::feedback_play::set_feedback_info(id, b"Locked");
        crate::feedback_play::feedback_info_frame(Some((1, 1000)), subtract);
        assert_eq!(frame(&mut w, &mut state), "Locked");
        crate::feedback_play::feedback_info_frame(Some((1, 5999)), subtract);
        assert_eq!(crate::feedback_play::feedback_info(id), (b"Locked".to_vec(), 1));
        assert_eq!(frame(&mut w, &mut state), "Locked", "1 ms left");
        crate::feedback_play::feedback_info_frame(Some((1, 6033)), subtract);
        assert_eq!(crate::feedback_play::feedback_info(id).1, 0, "an elapsed time past what is left gives 0, not less");
        assert_eq!(frame(&mut w, &mut state), "Engine Room Door");
    }

    #[test]
    fn a_slot_draws_its_effect_icons_inside_its_portrait() {
        let Some((mut w, controls, mut state)) = hud() else { return };
        let back = extent_of(&mut w, find(&controls, "LBL_CHAR1").unwrap()).unwrap();
        let inc = extent_of(&mut w, find(&controls, "LBL_CMBTEFCTINC1").unwrap()).unwrap();
        // The .gui's INC1 sits at (1174, 660) over LBL_CHAR1 at (1168, 627): relative (6, 33).
        assert_eq!((inc.0, inc.1), (1174 - back.0, 660 - back.1), "{inc:?} {back:?}");
        let mut m = member("po_pfhc06", (60, 60));
        m.rules.good_icons = 2;
        m.rules.bad_icons = 1;
        let f = FrameIn { members: [Some(m), None, None], party_count: 1, ..Default::default() };
        state.update(&mut w, &controls, &f, 0.0).unwrap();
        assert_eq!(state.icons[0], (2, 1));
        w.take_draws();
        state.draw(&mut w, &controls, 0.0).unwrap();
        let draws = w.take_draws();
        let at = draws.iter().position(|d| matches!(d, Draw::Viewport { x, y, w, h, .. } if (*x, *y, *w, *h) == back)).expect("the icons' viewport");
        let after: Vec<&Draw> = draws[at..].iter().collect();
        let count = |name: &[u8]| after.iter().filter(|d| matches!(d, Draw::Image { name: n, .. } if n == name)).count();
        assert_eq!((count(b"lbl_micomeff02"), count(b"lbl_micomeff01")), (2, 1));
        // The icons come back to their place afterwards.
        assert_eq!(extent_of(&mut w, find(&controls, "LBL_CMBTEFCTINC1").unwrap()).unwrap(), inc);
    }

    /// slots: a party of two puts member 1 in slot 3 (index 2) and hides slot 2
    /// a poisoned member's vitality bar takes the poison colour; a level up shows LBL_LEVELUP; a
    /// member without Force shows the bar as 0 of 1.
    #[test]
    fn party_slots_follow_game_rules() {
        let Some((mut w, controls, mut state)) = hud() else { return };
        let mut second = member("po_patton", (5, 50));
        second.rules.poisoned = true;
        second.rules.can_level_up = true;
        second.rules.force = (0, 0);
        let f = FrameIn { members: [Some(member("po_pfhc06", (60, 60))), Some(second), None], party_count: 2, ..Default::default() };
        state.update(&mut w, &controls, &f, 0.0).unwrap();
        assert!(shown(&mut w, &controls, "LBL_CHAR1") && shown(&mut w, &controls, "LBL_CHAR3"));
        assert!(!shown(&mut w, &controls, "LBL_CHAR2") && !shown(&mut w, &controls, "PB_VIT2"));
        assert!(shown(&mut w, &controls, "LBL_LEVELUP3") && !shown(&mut w, &controls, "LBL_LEVELUP1"));
        let vit = find(&controls, "PB_VIT3").unwrap();
        let colour: Vec<u32> = (0..3).map(|k| w.r32(vit + progress::PROGRESS + border::COLOR + 4 * k).unwrap()).collect();
        assert_eq!(colour, hud_rules::POISONED_COLOR);
        assert_eq!((w.ri32(vit + progress::MAX).unwrap(), w.ri32(vit + progress::CUR).unwrap()), (50, 5));
        let vit1 = find(&controls, "PB_VIT1").unwrap();
        assert_eq!(w.r32(vit1 + progress::PROGRESS + border::COLOR).unwrap(), hud_rules::VITALITY_COLOR[0]);
        let force = find(&controls, "PB_FORCE3").unwrap();
        assert_eq!((w.ri32(force + progress::MAX).unwrap(), w.ri32(force + progress::CUR).unwrap()), (1, 0));
        // A member at 0 hit points: LBL_DISABLED.
        let f = FrameIn { members: [Some(member("po_pfhc06", (0, 60))), None, None], party_count: 1, ..Default::default() };
        state.update(&mut w, &controls, &f, 0.0).unwrap();
        assert!(shown(&mut w, &controls, "LBL_DISABLED1"));
        assert!(!shown(&mut w, &controls, "LBL_CHAR3"));
    }

    /// virtual method's toggles and ShowActionQueue: TB_PAUSE lit while paused; in combat mode the
    /// combat panel and the message ("Combat mode engaged.") show; the empty action slots at
    /// half alpha.
    #[test]
    fn pause_combat_mode_and_the_action_bar() {
        let Some((mut w, controls, mut state)) = hud() else { return };
        let pause = find(&controls, "TB_PAUSE").unwrap();
        state.update(&mut w, &controls, &FrameIn { paused: true, ..Default::default() }, 0.0).unwrap();
        assert_eq!(w.r32(pause + button::TOGGLE_FLAGS).unwrap() & 1, 1);
        assert!(!shown(&mut w, &controls, "LBL_CMBTMODEMSG"));
        let button0 = find(&controls, "BTN_ACTION0").unwrap();
        state.update(&mut w, &controls, &FrameIn { combat: true, ..Default::default() }, 0.1).unwrap();
        assert_eq!(w.r32(pause + button::TOGGLE_FLAGS).unwrap() & 1, 0);
        assert!(shown(&mut w, &controls, "LBL_CMBTMODEMSG") && shown(&mut w, &controls, "BTN_CLEARALL"));
        w.take_draws();
        state.draw(&mut w, &controls, 0.0).unwrap();
        let texts = crate::gui_dialog::texts(&w.take_draws());
        assert!(texts.iter().any(|t| t == "Combat mode engaged."), "{texts:?}");
        // A leader with an unusable medpac and a second entry in list 0.
        let mut medpac = Entry::new(7 | action_lists::ITEM_ENTRY, "i_medpac");
        medpac.flags = 0;
        let mut leader = crate::hud_actions::Leader { id: 1, ..Default::default() };
        leader.lists[0] = vec![medpac, Entry::new(8 | action_lists::ITEM_ENTRY, "i_adrenl_001")];
        let f = FrameIn { combat: true, leader_actions: Some(leader.clone()), ..Default::default() };
        state.update(&mut w, &controls, &f, 0.1).unwrap();
        assert_eq!(w.rf32(button0 + button::BORDER + border::ALPHA).unwrap(), 1.0);
        let icon = find(&controls, "LBL_ACTION0").unwrap();
        assert_eq!(w.rf32(icon + button::BORDER + border::ALPHA).unwrap(), 0.25);
        assert!(shown(&mut w, &controls, "BTN_ACTIONUP0"));
        // An empty list: the button at half alpha, no arrows.
        let button1 = find(&controls, "BTN_ACTION1").unwrap();
        assert_eq!(w.rf32(button1 + button::BORDER + border::ALPHA).unwrap(), 0.5);
        assert!(!shown(&mut w, &controls, "BTN_ACTIONUP1"));
        // BTN_ACTIONDOWN0: the next entry, usable, from the next update on; up wraps back.
        assert!(state.scroll_action(0, false));
        assert_eq!(state.action_entry(0).map(|e| e.id), Some(8 | action_lists::ITEM_ENTRY));
        state.update(&mut w, &controls, &f, 0.1).unwrap();
        assert_eq!(w.rf32(icon + button::BORDER + border::ALPHA).unwrap(), 1.0);
        assert!(state.scroll_action(0, true));
        assert_eq!(state.action_entry(0).map(|e| e.id), Some(7 | action_lists::ITEM_ENTRY));
        assert!(!state.scroll_action(1, true));
        // The leader dead: every icon unusable.
        leader.disabled = true;
        assert!(state.scroll_action(0, false));
        state.update(&mut w, &controls, &FrameIn { combat: true, leader_actions: Some(leader), ..Default::default() }, 0.1).unwrap();
        assert_eq!(w.rf32(icon + button::BORDER + border::ALPHA).unwrap(), 0.25);
    }

    /// combat messages on the label: a debilitated leader alone shows "Player
    /// debilitated."; with a companion who isn't, member 1's recovery check leaves "Combat mode
    /// engaged." in the same frame.
    #[test]
    fn a_healthy_companion_ends_the_debilitated_message() {
        let Some((mut w, controls, mut state)) = hud() else { return };
        let mut leader = member("po_pfhc06", (60, 60));
        leader.rules.debilitated = true;
        let text = |w: &mut MemWorld<ResHost>, state: &mut State| {
            w.take_draws();
            state.draw(w, &controls, 0.0).unwrap();
            crate::gui_dialog::texts(&w.take_draws())
        };
        let alone = FrameIn { combat: true, members: [Some(leader.clone()), None, None], party_count: 1, ..Default::default() };
        state.update(&mut w, &controls, &alone, 0.1).unwrap();
        let texts = text(&mut w, &mut state);
        assert!(texts.iter().any(|t| t.starts_with("Player debilitated")), "{texts:?}");
        let two = FrameIn { combat: true, members: [Some(leader), Some(member("po_patton", (50, 50))), None], party_count: 2, ..Default::default() };
        state.update(&mut w, &controls, &two, 0.1).unwrap();
        let texts = text(&mut w, &mut state);
        assert!(texts.iter().any(|t| t == "Combat mode engaged."), "{texts:?}");
        assert!(!texts.iter().any(|t| t.starts_with("Player debilitated")), "{texts:?}");
    }

    /// UpdateIndicator and the target menu: a hostile creature on screen 10 m away gets the
    /// 55-pixel hostile reticle centred on its head point; the menu (name, ENEMY_BAR) sits over
    /// the point gives, drawn in its own viewport.
    #[test]
    fn the_target_gets_its_reticle_and_menu() {
        let Some((mut w, controls, mut state)) = hud() else { return };
        let target = TargetIn {
            id: 7,
            name: b"Technician".to_vec(),
            hp: (19, 40),
            kind: TargetKind::Creature,
            friendly: false,
            poisoned: false,
            d2: 100.0,
            reticle: Projected::Front(640.0, 300.0),
            menu: Projected::Front(640.0, 260.0),
            placeable: None,
        };
        // Two frames: the engine names the target before
        // it places the menu; here the place is `update`'s and the name comes after
        // it, so the first frame's place has the label's old height.
        for _ in 0..2 {
            state.update(&mut w, &controls, &FrameIn { target: Some(target.clone()), ..Default::default() }, 0.0).unwrap();
            state.update_target_name(&mut w, &controls, &crate::gui_dialog::Player::default(), &mut |_, _| String::new()).unwrap();
        }
        let e = extent_of(&mut w, state.reticle).unwrap();
        assert_eq!(e, (640 - 27, 300 - 27, 55, 55));
        let name = find(&controls, "LBL_NAME").unwrap();
        let bar = find(&controls, "PB_HEALTH").unwrap();
        let (n, b) = (extent_of(&mut w, name).unwrap(), extent_of(&mut w, bar).unwrap());
        let at = state.target_menu().expect("the menu");
        let margin = extent_of(&mut w, find(&controls, "LBL_ARROW_MARGIN").unwrap()).unwrap();
        assert_eq!(at, hud_rules::place_target_menu(Projected::Front(640.0, 260.0), (n.2, b.1 + b.3), (0, 0), margin, (1280, 720)));
        w.take_draws();
        state.draw(&mut w, &controls, 0.0).unwrap();
        let draws = w.take_draws();
        assert!(draws.iter().any(|d| matches!(d, Draw::Viewport { x, y, .. } if (*x, *y) == at)), "{draws:?}");
        assert!(draws.iter().any(|d| matches!(d, Draw::Image { name, .. } if name.eq_ignore_ascii_case(b"enemy_bar"))));
        assert!(draws.iter().any(|d| matches!(d, Draw::Image { name, .. } if name == b"hostilereticle2")));
        assert!(crate::gui_dialog::texts(&draws).iter().any(|t| t == "Technician"));
        // No target: the reticle and the menu go.
        state.update(&mut w, &controls, &FrameIn::default(), 0.0).unwrap();
        assert!(state.target_menu().is_none());
        assert_eq!(w.r32(state.reticle + control::FLAGS).unwrap() & control::VISIBLE, 0);
    }

    #[test]
    fn the_target_menu_slots() {
        use tsl_render::action_lists::{Act, Entry};
        let Some((mut w, controls, mut state)) = hud() else { return };
        let target = TargetIn {
            id: 7,
            name: b"Technician".to_vec(),
            hp: (19, 40),
            kind: TargetKind::Creature,
            friendly: false,
            poisoned: false,
            d2: 100.0,
            reticle: Projected::Front(640.0, 400.0),
            menu: Projected::Front(640.0, 380.0),
            placeable: None,
        };
        let attack = Entry::with(0x3eb, "i_attack", Act::Attack, 7);
        let feat = Entry::with(8 | tsl_render::target_lists::FEAT_ENTRY, "if_crtstrk01", Act::FeatAttack, 7);
        let mut sleep = Entry::with(0x2000_0010, "ip_sleep", Act::HostileCast, 7);
        sleep.flags = tsl_render::action_lists::WHY_FORCE_POINTS;
        let menu = crate::hud_target::TargetMenu { kind: 3, lists: [vec![feat.clone(), attack.clone()], vec![sleep.clone()], vec![]] };
        let f = FrameIn { target: Some(target.clone()), target_menu: Some(menu.clone()), ..Default::default() };
        state.update(&mut w, &controls, &f, 0.0).unwrap();
        let alpha = |w: &mut MemWorld<ResHost>, tag: &str| w.rf32(find(&controls, tag).unwrap() + button::BORDER + border::ALPHA).unwrap();
        assert_eq!((alpha(&mut w, "BTN_TARGET0"), alpha(&mut w, "BTN_TARGET1"), alpha(&mut w, "BTN_TARGET2")), (1.0, 1.0, 0.5));
        assert!(shown(&mut w, &controls, "BTN_TARGETUP0") && !shown(&mut w, &controls, "BTN_TARGETUP1"));
        // The unusable power's icon at 0.25.
        assert_eq!(alpha(&mut w, "LBL_TARGET1"), 0.25);
        let slot = extent_of(&mut w, find(&controls, "BTN_TARGET0").unwrap()).unwrap();
        assert_eq!(state.menu_height, slot.1 + slot.3);
        let at = state.target_menu().unwrap();
        w.take_draws();
        state.draw(&mut w, &controls, 0.0).unwrap();
        let draws = w.take_draws();
        assert!(draws.iter().any(|d| matches!(d, Draw::Viewport { x, y, h, .. } if (*x, *y) == at && *h == slot.1 + slot.3)), "{draws:?}");
        assert!(draws.iter().any(|d| matches!(d, Draw::Image { name, .. } if name == b"if_crtstrk01")));
        assert!(draws.iter().any(|d| matches!(d, Draw::Image { name, .. } if name == b"ip_sleep")));
        // : slot 0's controls lit, the label shows the entry the slot remembers (the first here; its
        // stack above 1 after it), else the target's own name.
        let name_of = |state: &mut State, w: &mut MemWorld<ResHost>| {
            state.update_target_name(w, &controls, &crate::gui_dialog::Player::default(), &mut |_, e| format!("n{:x}", e.id)).unwrap();
            w.take_draws();
            state.draw(w, &controls, 0.0).unwrap();
            crate::gui_dialog::texts(&w.take_draws())
        };
        assert!(name_of(&mut state, &mut w).iter().any(|t| t == "Technician"));
        let b0 = find(&controls, "BTN_TARGET0").unwrap();
        w.wbits(b0 + control::FLAGS, control::ACTIVE, control::ACTIVE).unwrap();
        let texts = name_of(&mut state, &mut w);
        let first = format!("n{:x}", 8 | tsl_render::target_lists::FEAT_ENTRY);
        assert!(texts.contains(&first), "{texts:?}");
        assert!(!texts.iter().any(|t| t == "Technician"), "{texts:?}");
        w.wbits(b0 + control::FLAGS, control::ACTIVE, 0).unwrap();
        // The mouse over slot 0's label: the menu holds still and highlights BTN_TARGET0 white.
        let lbl = extent_of(&mut w, find(&controls, "LBL_TARGET0").unwrap()).unwrap();
        let hit = state.menu_hit(&mut w, &controls, at.0 + lbl.0 + 2, at.1 + lbl.1 + 2).unwrap();
        assert_eq!(hit, Some(MenuPart::Slot(0)));
        assert!(state.menu_hold);
        assert_ne!(w.r32(b0 + control::FLAGS).unwrap() & control::ACTIVE, 0, "hovering slot icon highlights BTN_TARGET0");
        // Hovering BTN_TARGETUP0 highlights the cycle arrow white and clears BTN_TARGET0.
        let up0 = find(&controls, "BTN_TARGETUP0").unwrap();
        let up0_ext = extent_of(&mut w, up0).unwrap();
        let hit_up = state.menu_hit(&mut w, &controls, at.0 + up0_ext.0 + 1, at.1 + up0_ext.1 + 1).unwrap();
        assert_eq!(hit_up, Some(MenuPart::Up(0)));
        assert_ne!(w.r32(up0 + control::FLAGS).unwrap() & control::ACTIVE, 0, "hovering up arrow highlights BTN_TARGETUP0");
        assert_eq!(w.r32(b0 + control::FLAGS).unwrap() & control::ACTIVE, 0, "BTN_TARGET0 clears when moving to up arrow");
        assert_eq!(state.activate(true, 0), Activated::Run(feat.clone()));
        // Shift+1: the next entry, remembered for kind 3.
        assert!(state.scroll_target(0, false));
        assert_eq!(state.target_entry(0), Some(&attack));
        assert_eq!(state.target_remembered[3][0], 0x3eb);
        assert!(!state.scroll_target(1, false));
        // The power can't be used: "not enough Force points" (0x96d5) on the label for 5 s.
        let Activated::Unusable { message, .. } = state.activate(true, 1) else { panic!("usable?") };
        assert_eq!(message, Some(0x96d5));
        state.update(&mut w, &controls, &f, 0.1).unwrap();
        state.update_target_name(&mut w, &controls, &crate::gui_dialog::Player::default(), &mut |_, _| String::new()).unwrap();
        w.take_draws();
        state.draw(&mut w, &controls, 0.0).unwrap();
        let texts = crate::gui_dialog::texts(&w.take_draws());
        let expected = String::from_utf8_lossy(&crate::menu_data::gui_string(&w.host, 0x96d5)).into_owned();
        assert!(texts.contains(&expected), "{texts:?}");
        // Leaving the menu: 0.5 s more where it is, and arrow/button highlights clear.
        assert_eq!(state.menu_hit(&mut w, &controls, 0, 0).unwrap(), None);
        assert_eq!(w.r32(up0 + control::FLAGS).unwrap() & control::ACTIVE, 0);
        assert_eq!(state.hold_timer, 0.5);
    }

    /// UpdateStickyTarget: a friendly sticky target 10 m away gets the 55-pixel
    /// "friendlyreticle" at half alpha, centred on its point; behind the camera or without one
    /// it goes.
    #[test]
    fn the_sticky_target_gets_its_half_alpha_reticle() {
        let Some((mut w, controls, mut state)) = hud() else { return };
        let sticky = TargetIn { id: 9, name: Vec::new(), hp: (1, 1), kind: TargetKind::Creature, friendly: true, poisoned: false, d2: 100.0, reticle: Projected::Front(500.5, 400.0), menu: Projected::Nothing, placeable: None };
        state.update(&mut w, &controls, &FrameIn { sticky: Some(sticky.clone()), ..Default::default() }, 0.0).unwrap();
        assert_ne!(w.r32(state.sticky + control::FLAGS).unwrap() & control::VISIBLE, 0);
        assert_eq!(extent_of(&mut w, state.sticky).unwrap(), (473, 373, 55, 55));
        assert_eq!(w.rf32(state.sticky + label::BORDER + border::ALPHA).unwrap(), 0.5);
        w.take_draws();
        state.draw(&mut w, &controls, 0.0).unwrap();
        assert!(w.take_draws().iter().any(|d| matches!(d, Draw::Image { name, .. } if name == b"friendlyreticle")));
        let behind = TargetIn { reticle: Projected::Behind(500.0, 400.0), ..sticky };
        state.update(&mut w, &controls, &FrameIn { sticky: Some(behind), ..Default::default() }, 0.0).unwrap();
        assert_eq!(w.r32(state.sticky + control::FLAGS).unwrap() & control::VISIBLE, 0);
    }

    #[test]
    fn controller_dpad_navigates_mine_recover_and_all_hud_slots() {
        // Hostile mine: Target Slot 0 = Disable Mine (6), Target Slot 1 = Recover Mine (7), plus personal slots 0 & 1.
        let mut vis = [false; 9];
        vis[0] = true;
        vis[1] = true;
        vis[6] = true;
        vis[7] = true;
        // First D-Pad Right jumps straight to Slot 1 (Recover Mine, 7) since A already runs Slot 0 (Disable Mine).
        assert_eq!(step_pad_focus(None, &vis, true), Some(7));
        // D-Pad Left from Recover Mine moves to Disable Mine (6).
        assert_eq!(step_pad_focus(Some(7), &vis, false), Some(6));
        // D-Pad Left from unfocused selects Disable Mine (6).
        assert_eq!(step_pad_focus(None, &vis, false), Some(6));
        // Continuing Right from Recover Mine cycles into Personal Action Bar (0 -> 1 -> wraps back to 6).
        assert_eq!(step_pad_focus(Some(7), &vis, true), Some(0));
        assert_eq!(step_pad_focus(Some(0), &vis, true), Some(1));
        assert_eq!(step_pad_focus(Some(1), &vis, true), Some(6));

        // Own mine: only Target Slot 1 (Recover Mine, 7) exists; both Left and Right select 7.
        let mut own_mine = [false; 9];
        own_mine[1] = true;
        own_mine[7] = true;
        assert_eq!(step_pad_focus(None, &own_mine, true), Some(7));
        assert_eq!(step_pad_focus(None, &own_mine, false), Some(7));
        assert_eq!(pad_vertical_slot(None, &own_mine), Some(7));

        // No target menu visible: D-Pad navigates personal action slots directly.
        let mut no_target = [false; 9];
        no_target[0] = true;
        no_target[2] = true;
        assert_eq!(step_pad_focus(None, &no_target, true), Some(0));
        assert_eq!(step_pad_focus(None, &no_target, false), Some(2));
        assert_eq!(pad_vertical_slot(None, &no_target), Some(0));
    }

    #[test]
    fn action_desc_aligns_with_bottom_left_action_bar() {
        let Some((mut w, controls, mut state)) = hud() else { return };
        let bar = extent_of(&mut w, find(&controls, "LBL_MOULDING3").expect("LBL_MOULDING3")).unwrap();
        let desc_c = find(&controls, "LBL_ACTIONDESC").expect("LBL_ACTIONDESC");
        let bg_c = find(&controls, "LBL_ACTIONDESCBG").expect("LBL_ACTIONDESCBG");
        for (tag, c) in [("LBL_ACTIONDESC", desc_c), ("LBL_ACTIONDESCBG", bg_c)] {
            let e = extent_of(&mut w, c).unwrap();
            assert_eq!(e.0, bar.0, "{tag} left edge must align with bottom-left action bar");
            assert_eq!(e.2, bar.2, "{tag} width must match bottom-left action bar");
            assert_eq!(e.1 + e.3, bar.1, "{tag} bottom edge must sit flush above bottom-left action bar");
        }
        // Trigger a notice (e.g. Force depleted / AI strategy description) and verify alignment holds.
        state.show_notice(0x96d5, 5.0);
        let mut resolve = |_: &mut MemWorld<ResHost>, _: &Entry| String::new();
        state.update_name(&mut w, &controls, 0, &mut resolve).unwrap();
        let desc = extent_of(&mut w, desc_c).unwrap();
        let bg = extent_of(&mut w, bg_c).unwrap();
        assert_eq!(desc.0, bar.0);
        assert_eq!(desc.2, bar.2);
        assert_eq!(desc.1 + desc.3, bar.1);
        assert_eq!(bg, desc);
    }

    /// Regression test: `refresh_projections` receives a lightweight projection-only `FrameIn`
    /// with `target_menu: None` and `leader_actions: None` (from `hud_frame::gather_projections`
    /// via `sync_hud` every frame). It must re-project reticle/menu coordinates while preserving
    /// `target_lists`, `target_kind`, `menu_height`, and visible target slot buttons/icons.
    #[test]
    fn refresh_projections_preserves_target_slots() {
        use tsl_render::action_lists::{Act, Entry};
        let Some((mut w, controls, mut state)) = hud() else { return };
        let target = TargetIn {
            id: 0x4e,
            name: b"Low Security Door".to_vec(),
            hp: (100, 100),
            kind: TargetKind::Object,
            friendly: true,
            poisoned: false,
            d2: 3.24,
            reticle: Projected::Front(640.0, 360.0),
            menu: Projected::Front(640.0, 260.0),
            placeable: None,
        };
        let bash = Entry::with(0x3ec, "ia_bash", Act::Bash, 0x4e);
        let security = Entry::with(0x3ed, "ia_security", Act::Security, 0x4e);
        let spike = Entry::with(0x4000_0099, "ii_secspike", Act::SecurityItem, 0x4e);
        let mine = Entry::with(0x4000_00aa, "ii_mine", Act::SetMine, 0x4e);
        let menu = crate::hud_target::TargetMenu {
            kind: 1,
            lists: [vec![bash.clone()], vec![security.clone(), spike], vec![mine.clone()]],
        };
        let full = FrameIn { target: Some(target.clone()), target_menu: Some(menu), ..Default::default() };
        state.update(&mut w, &controls, &full, 0.0).unwrap();

        let slot0 = extent_of(&mut w, find(&controls, "BTN_TARGET0").unwrap()).unwrap();
        let expected_height = slot0.1 + slot0.3;
        assert_eq!(state.menu_height, expected_height);
        assert_eq!(state.target_kind, 1);
        assert_eq!(state.target_entry(0).map(|e| e.act), Some(Act::Bash));
        assert_eq!(state.target_entry(1).map(|e| e.act), Some(Act::Security));
        assert_eq!(state.target_entry(2).map(|e| e.act), Some(Act::SetMine));
        assert!(shown(&mut w, &controls, "BTN_TARGET1"));
        assert!(shown(&mut w, &controls, "LBL_TARGET1"));
        assert!(shown(&mut w, &controls, "BTN_TARGETUP1"));

        // Now run `refresh_projections` with a moved target and `target_menu: None` (exact `sync_hud` path).
        let mut moved = target;
        moved.reticle = Projected::Front(660.0, 350.0);
        moved.menu = Projected::Front(660.0, 250.0);
        let proj = FrameIn { target: Some(moved), target_menu: None, leader_actions: None, ..Default::default() };
        state.refresh_projections(&mut w, &controls, &proj).unwrap();

        // Slots, menu height, visibility, and hit-testing must all remain intact!
        assert_eq!(state.target_kind, 1, "refresh_projections must not reset target_kind");
        assert_eq!(state.menu_height, expected_height, "refresh_projections must not collapse menu_height");
        assert_eq!(state.target_entry(0).map(|e| e.act), Some(Act::Bash));
        assert_eq!(state.target_entry(1).map(|e| e.act), Some(Act::Security));
        assert_eq!(state.target_entry(2).map(|e| e.act), Some(Act::SetMine));
        assert!(shown(&mut w, &controls, "BTN_TARGET0"));
        assert!(shown(&mut w, &controls, "BTN_TARGET1"));
        assert!(shown(&mut w, &controls, "LBL_TARGET1"));
        assert!(shown(&mut w, &controls, "BTN_TARGETUP1"));
        assert!(shown(&mut w, &controls, "BTN_TARGET2"));
        let at = state.target_menu().expect("target menu remains active");
        let lbl1 = extent_of(&mut w, find(&controls, "LBL_TARGET1").unwrap()).unwrap();
        assert_eq!(
            state.menu_hit(&mut w, &controls, at.0 + lbl1.0 + 2, at.1 + lbl1.1 + 2).unwrap(),
            Some(MenuPart::Slot(1)),
            "clicking Security slot must still hit Slot(1) after refresh_projections"
        );
    }

    #[test]
    fn hide_action_bar_hides_only_bottom_left_bar_and_restores_cleanly() {
        let Some((mut w, controls, mut state)) = hud() else { return };
        let mut leader = crate::hud_actions::Leader { id: 1, ..Default::default() };
        leader.lists[0] = vec![
            Entry::new(7 | action_lists::ITEM_ENTRY, "i_medpac"),
            Entry::new(8 | action_lists::ITEM_ENTRY, "i_adrenl_001"),
        ];
        let f = FrameIn {
            members: [Some(member("po_pfhc06", (60, 60))), None, None],
            party_count: 1,
            leader_actions: Some(leader),
            ..Default::default()
        };
        state.update(&mut w, &controls, &f, 0.1).unwrap();
        assert!(shown(&mut w, &controls, "LBL_MOULDING3"));
        assert!(shown(&mut w, &controls, "BTN_ACTION0"));
        assert!(shown(&mut w, &controls, "LBL_ACTION0"));
        assert!(shown(&mut w, &controls, "BTN_ACTIONUP0"));
        assert!(shown(&mut w, &controls, "BTN_ACTIONDOWN0"));

        state.set_hide_action_bar(true);
        state.update(&mut w, &controls, &f, 0.1).unwrap();
        state.update_name(&mut w, &controls, find(&controls, "LBL_ACTION0").unwrap(), &mut |_, _| "Medpac".into()).unwrap();
        state.draw(&mut w, &controls, 0.0).unwrap();

        // Bottom-left action bar widgets must ALL be hidden.
        for tag in ["LBL_MOULDING3", "LBL_ACTIONDESC", "LBL_ACTIONDESCBG"] {
            assert!(!shown(&mut w, &controls, tag), "{tag} must be hidden when hide_action_bar=true");
        }
        for i in 0..6 {
            for prefix in ["BTN_ACTION", "LBL_ACTION", "BTN_ACTIONUP", "BTN_ACTIONDOWN"] {
                let tag = format!("{prefix}{i}");
                assert!(!shown(&mut w, &controls, &tag), "{tag} must be hidden when hide_action_bar=true");
            }
        }
        // Rest of vanilla KOTOR II HUD stays 100% visible!
        for keep in [
            "LBL_MAPBORDER",
            "BTN_MINIMAP",
            "BTN_EQU",
            "BTN_INV",
            "BTN_CHAR",
            "BTN_ABI",
            "BTN_JOU",
            "BTN_MAP",
            "BTN_OPT",
            "LBL_CHAR1",
            "PB_VIT1",
            "PB_FORCE1",
            "TB_PAUSE",
            "TB_STEALTH",
            "BTN_SWAPWEAPONS",
        ] {
            assert!(shown(&mut w, &controls, keep), "{keep} must remain visible when hide_action_bar=true");
        }

        // Toggling back to false cleanly restores the bottom-left action bar!
        state.set_hide_action_bar(false);
        state.draw(&mut w, &controls, 0.0).unwrap();
        assert!(shown(&mut w, &controls, "LBL_MOULDING3"));
        for i in 0..6 {
            assert!(shown(&mut w, &controls, &format!("BTN_ACTION{i}")));
            assert!(shown(&mut w, &controls, &format!("LBL_ACTION{i}")));
        }
        assert!(shown(&mut w, &controls, "BTN_ACTIONUP0"));
        assert!(shown(&mut w, &controls, "BTN_ACTIONDOWN0"));
        assert!(!shown(&mut w, &controls, "BTN_ACTIONUP1"));
    }
}

/// Canonical controller navigation order across HUD slots: target menu (6..=8) then personal action bar (0..=5).
const PAD_SLOT_ORDER: [usize; 9] = [6, 7, 8, 0, 1, 2, 3, 4, 5];

/// Computes the next controller-focused HUD slot for D-Pad Left (`right == false`) or Right (`right == true`).
pub fn step_pad_focus(current: Option<usize>, visible: &[bool; 9], right: bool) -> Option<usize> {
    if let Some(cur) = current
        && let Some(pos) = PAD_SLOT_ORDER.iter().position(|&s| s == cur)
    {
        for step in 1..=9 {
            let idx = if right { (pos + step) % 9 } else { (pos + 9 - step) % 9 };
            let slot = PAD_SLOT_ORDER[idx];
            if visible[slot] {
                return Some(slot);
            }
        }
        return None;
    }
    // Entering focus from unfocused: prioritize the floating target menu when visible.
    if right {
        if visible[6] && (visible[7] || visible[8]) {
            return Some(if visible[7] { 7 } else { 8 });
        }
        PAD_SLOT_ORDER.iter().copied().find(|&s| visible[s])
    } else if visible[6] {
        Some(6)
    } else if let Some(t) = [8usize, 7].into_iter().find(|&s| visible[s]) {
        Some(t)
    } else {
        (0..6).rev().find(|&s| visible[s])
    }
}

/// Picks the slot that D-Pad Up/Down scrolls: the currently focused visible slot, or the first visible slot.
pub fn pad_vertical_slot(current: Option<usize>, visible: &[bool; 9]) -> Option<usize> {
    if let Some(cur) = current
        && visible[cur]
    {
        return Some(cur);
    }
    PAD_SLOT_ORDER.iter().copied().find(|&s| visible[s])
}
