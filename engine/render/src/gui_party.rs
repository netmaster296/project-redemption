//! The 3D model of the NPC under the mouse (LBL_3D) is OnEnter's view creature posed by
//! CSWCCreature::Setup3DScene (gui_scene.rs `show_member`, `Member::Party`), drawn every frame.
//!
//! The constructor's pad glyphs go into the
//! buttons' texts as the engine puts them; the string draw (CAurGUIStringInternal::Draw, tsl-gui's aurdraw) skips a
//! glyph and its space while no pad is in use, so the viewer shows the plain texts. The 180.0 the
//! constructor stores lands in a label no load reaches and nothing reads (`UNLOADED_LABEL_FILL_ANGLE`).
//!
//! Not here: the message boxes, the script-opened mode
//! beyond its flags, and the glyph SetAddRemoveLabel puts before Add / Remove.

use tsl_gui::mem::MemWorld;
use tsl_gui::obj::{border, button, control, label};
use tsl_gui::snapshot::Class;
use tsl_gui::world::{Mem, Res};
use tsl_nwscript::commands::INVALID;
use tsl_sim::script::Runner;

use crate::gui::ResHost;
use crate::gui_menu::{self, Act, Ctx, Message, Panel, Screen};
use crate::menu_data;

/// The NPC numbers (NPC_ATTON .. NPC_DISCIPLE).
const NPCS: usize = 12;
/// Companion slots for Handmaiden (Brianna) and Disciple (Mikal).
const NPC_HANDMAIDEN: usize = 4;
const NPC_DISCIPLE: usize = 11;
/// The slots two NPCs share in vanilla: Hanharr (10) shows in Mira's (7) when he is
/// available, and Disciple (11) shares Handmaiden's (4) when only one of them is available.
/// When BOTH Handmaiden (4) and Disciple (11) are available simultaneously, Disciple moves
/// cleanly into the open center of the 10-portrait ring so both are selectable together.
const PAIRS: [(usize, usize); 2] = [(10, 7), (11, 4)];
/// An entry's flags: it can be picked or dropped, its creature was there before the
/// screen made one, the script forces it.
const CAN_TOGGLE: u32 = 1;
const EXISTED: u32 = 2;
const FORCED: u32 = 4;
/// How many the player picks besides the player's own character.
const PICKS: i32 = 2;
/// Strrefs: Add, Remove, "Level", "Available Slots", the refusals.
const ADD: u32 = 0x9637;
const REMOVE: u32 = 0x9638;
const LEVEL: u32 = 0x7d9a;
const SLOTS_LEFT: u32 = 0x61c;
const CANT_CHANGE: u32 = 0x1a78a;
const UNCONSCIOUS: u32 = 0x1eee5;
const CANT_CANCEL: u32 = 0xa5a5;
const CANT_JOIN: u32 = 0xa588;
const CANT_LEAVE: u32 = 0x1a789;
const MUST_STAY: u32 = 0xa5a6;
/// A portrait the party table won't let be picked is drawn at a quarter alpha.
const UNSELECTABLE_ALPHA: f32 = 0.25;
/// virtual method's refusal while the party (the player or a member) fights.
const IN_COMBAT: u32 = 0x1eee4;
/// The tutorial virtual method asks for.
const TUTORIAL: u32 = 0x29;
/// The Steam achievement virtual method unlocks when more than nine NPCs are available.
const ACHIEVEMENT_MANY: i32 = 0x24;
/// CSWParty::SetLeader's code for the first slot whose server creature is a PC.
const LEADER_PC: i32 = -3;
const JOIN_SAFE_RANGE: f32 = 5.0;
const KEY_HINTS: [(&str, u8); 2] = [("BTN_DONE", 0x78), ("BTN_BACK", 0x62)];

/// Exit-script prefix used when RPG mode opens vanilla KOTOR II's `partyselect_p.gui`
/// to pick the 2-companion boarding squad before launching a boarding-capable space sortie.
pub const SPACE_BOARDING_PARTY_PREFIX: &str = "pr_spc_brd:";

/// Canonical CLI / exit-script slug for each `StarfighterMission`.
pub fn space_mission_cli_slug(mission: tsl_sim::phase_d::StarfighterMission) -> &'static str {
    use tsl_sim::phase_d::StarfighterMission as M;
    match mission {
        M::TelosExchangeAmbush => "telos",
        M::OnderonBlockade => "onderon",
        M::PeragusDebris => "peragus",
        M::RepublicConvoyEscort => "republic",
        M::DxunMandalorianRaid => "dxun",
        M::NarShaddaaConvoy => "nar",
        M::NalHuttaYachtHeist => "hutt",
        M::ExchangeShadowFleet => "exchange",
        M::UnknownRegionsVanguard => "unknown",
    }
}

/// Maps vanilla KOTOR II `NPC_*` indices (`0..=11`) into a distinct 2-companion boarding squad.
pub fn selected_boarding_pair_from_npcs(
    npcs: &[i32],
) -> Option<[tsl_render::space_boarding::CompanionId; 2]> {
    use tsl_render::space_boarding::CompanionId;
    let mut picked: Vec<CompanionId> = Vec::with_capacity(2);
    for &npc_id in npcs {
        if let Some(cid) = tsl_render::space_quests::companion_from_npc_id(npc_id)
            && !picked.contains(&cid)
        {
            picked.push(cid);
            if picked.len() == 2 {
                return Some([picked[0], picked[1]]);
            }
        }
    }
    if picked.len() == 1 {
        let fallback = if picked[0] == CompanionId::Hk47 {
            CompanionId::Atton
        } else {
            CompanionId::Hk47
        };
        return Some([picked[0], fallback]);
    }
    None
}

/// Reads the currently active vanilla RPG party companions (`runner.server.party.npcs`) as a
/// boarding squad pair when at least one companion is in the party.
pub fn selected_boarding_pair_from_runner(
    runner: &Runner,
) -> Option<[tsl_render::space_boarding::CompanionId; 2]> {
    selected_boarding_pair_from_npcs(&runner.server.party.npcs)
}
/// External UI/simulation actions requested by the party selection screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientCall {
    /// : a tutorial pop-up asked for (not shown in the viewer).
    Tutorial(u32),
    /// : the menu bar's (1 while the screen is up: its member buttons
    /// answer 0x1d45f).
    MemberChangeLocked(bool),
    /// CServerExoAppInternal::UpdateClientGameObjects(1).
    UpdateClientObjects,
    /// (the in-game menu closed) and, when it was up, SetInputClass(0, 1).
    CloseMenu,
    /// CSWCMessage::SendPlayerToServerInput_TogglePauseRequest.
    TogglePause,
    /// CSWGuiManager::PlayGuiSound(row).
    GuiSound(u32),
    /// : the sound engine's pause stack (0, 0: the top popped).
    SoundStack(u32, u32),
    /// CClientExoApp::SetInputClass(class, 1).
    InputClass(i32),
}

pub const BUTTON_SLOTS: [(u32, u32); 4] = [(0x0c, 0x0041_aaa0), (0x18, 0x0042_1630), (0x1c, 0x0041_aac0), (0x60, 0x0045_8940)];
/// The radio button's own selection word.
const RADIO_SELECTED: u32 = 0x1d0;

/// The party button's dispatch table in the GUI world: CSWGuiButton's slots (tsl-gui's table) with `BUTTON_SLOTS`.
fn button_vtable(w: &mut MemWorld<ResHost>) -> Res<u32> {
    let slots = tsl_gui::vtables::VTABLES.iter().find(|v| v.0 == tsl_gui::funcs::controls::BUTTON_VTABLE).map(|v| v.1).unwrap_or(&[]);
    let n = slots.len().max(42) as u32;
    let vt = w.ccall(tsl_gui::addr::OPERATOR_NEW, &[4 * n])?;
    for i in 0..n {
        let f = BUTTON_SLOTS.iter().find(|s| s.0 == 4 * i).map(|s| s.1).unwrap_or_else(|| slots.get(i as usize).copied().unwrap_or(0x0045_58a0));
        w.w32(vt + 4 * i, f)?;
    }
    Ok(vt)
}

/// The constructor's loads after the twelve entries' (LBL_NA, LBL_CHAR, BTN_NPC each).
const LOADS: [&str; 17] = [
    "LBL_COUNT", "LBL_NPC_NAME", "LBL_NPC_LEVEL", "LBL_3D", "LBL_TITLE", "LBL_AVAILABLE", "LBL_BEVEL_L", "LBL_BEVEL_M", "BTN_DONE", "BTN_BACK", "BTN_ACCEPT", "LBL_BAR1", "LBL_BAR2", "LBL_BAR3", "LBL_BAR4",
    "LBL_BAR5", "LBL_NAMEBACK",
];

/// One NPC's entry: its button, "no NPC" label and portrait label.
#[derive(Clone, Debug, Default)]
struct Entry {
    button: u32,
    na: u32,
    portrait: u32,
    flags: u32,
    /// Its creature's place in the client's party.
    party_index: i32,
    selected: bool,
    /// Its slot shows the other NPC of its pair.
    replaced: bool,
}

pub struct PartySelection {
    p: Panel,
    entries: Vec<Entry>,
    /// How many are picked.
    count: i32,
    /// Opened by ShowPartySelectionGUI with forced members, from a script, with
    /// a cancel allowed.
    forced_mode: bool,
    from_script: bool,
    can_cancel: bool,
    can_change: bool,
    refusal: u32,
    /// The entry currently focused/selected (set only by clicking or keyboard/gamepad navigation, never hover).
    current: Option<usize>,
    /// Last portrait click `(entry_index, time)` so double-clicking a portrait toggles it in/out of the party.
    last_portrait_click: Option<(usize, std::time::Instant)>,
    /// The script a script-opened screen runs when it is left.
    exit_script: String,
    /// The message box the last call asked for (script-opened only: the menu's are logged).
    message: Option<Message>,
    /// GetPausedByCombat as the script-opened screen's apply asks it (the host sets it: the pause its opening asked).
    pub paused_by_combat: bool,
    /// What the screen asked of the client since the host last took it (`take_calls`).
    calls: Vec<ClientCall>,
    /// Vanilla loaded extent of `BTN_NPC11` (Disciple, overlapping Handmaiden's ring slot).
    disciple_default_extent: [i32; 4],
    /// Scale-independent open center slot inside the portrait ring used for Disciple when BOTH
    /// Handmaiden (`4`) and Disciple (`11`) are available simultaneously.
    disciple_center_extent: [i32; 4],
}

/// The confirmation's callback, the one token a message box of this screen has.
const CONFIRM: u32 = 1;
/// Strrefs of the confirmation: more than one slot to fill or both picks chosen / one pick left unfilled.
const CONFIRM_PICKS: u32 = 0x95b8;
const CONFIRM_ONE: u32 = 0x95b9;

impl PartySelection {
    pub fn new(w: &mut MemWorld<ResHost>) -> Res<PartySelection> {
        let mut loads: Vec<(String, u32)> = Vec::new();
        for i in 0..NPCS {
            loads.push((format!("LBL_NA{i}"), 1));
            loads.push((format!("LBL_CHAR{i}"), 1));
            loads.push((format!("BTN_NPC{i}"), 1));
        }
        loads.extend(LOADS.iter().map(|t| (t.to_string(), 1)));
        let loads: Vec<(&str, u32)> = loads.iter().map(|(t, a)| (t.as_str(), *a)).collect();
        // BTN_NPCn are CSWGuiPartySelectionButtons (CSWGuiRadioButton: a CSWGuiButton) loaded
        // from the .gui's toggles.
        let p = gui_menu::build_as(w, "partyselect_p", &loads, &|tag, class| if tag.starts_with("BTN_NPC") { Class::Button } else { class })?;
        let vtable = button_vtable(w)?;
        let mut entries = Vec::new();
        for i in 0..NPCS {
            let button = p.get(&format!("BTN_NPC{i}")).unwrap_or(0);
            if button != 0 {
                w.w32(button, vtable)?;
                w.w32(button + RADIO_SELECTED, 0)?;
                // The highlight in the highlight colour, pulsing.
                put_colour(w, button + button::HILIGHT + border::COLOR, gui_menu::HIGHLIGHT)?;
                w.tcall(gui_menu::F_BORDER_SET_PULSING, button + button::HILIGHT + border::PARAMS, &[1, 1, 0])?;
                w.wi32(button + control::CUSTOM, i as i32)?;
            }
            entries.push(Entry { button, na: p.get(&format!("LBL_NA{i}")).unwrap_or(0), portrait: p.get(&format!("LBL_CHAR{i}")).unwrap_or(0), party_index: -1, ..Entry::default() });
        }
        for (tag, key) in KEY_HINTS {
            crate::gui_options::hint(w, &p, tag, key)?;
        }
        // Done, Back and Add take no highlight of their own.
        for t in ["BTN_DONE", "BTN_BACK", "BTN_ACCEPT"] {
            if let Some(c) = p.get(t) {
                w.wbits(c + control::FLAGS, control::HIGHLIGHTS, 0)?;
            }
        }
        let disciple_default_extent = if entries[NPC_DISCIPLE].button != 0 {
            read_extent(w, entries[NPC_DISCIPLE].button)?
        } else {
            [325, 218, 80, 80]
        };
        let disciple_center_extent = if entries[1].button != 0 && entries[8].button != 0 {
            let top = read_extent(w, entries[1].button)?;
            let bot = read_extent(w, entries[8].button)?;
            let cx = top[0];
            let cy = (top[1] + top[3] + bot[1] - disciple_default_extent[3]) / 2;
            [cx, cy, disciple_default_extent[2], disciple_default_extent[3]]
        } else {
            [201, 259, disciple_default_extent[2], disciple_default_extent[3]]
        };
        w.reset_scratch();
        Ok(PartySelection {
            p,
            entries,
            count: 0,
            forced_mode: false,
            from_script: false,
            can_cancel: false,
            can_change: true,
            refusal: CANT_CHANGE,
            current: None,
            last_portrait_click: None,
            exit_script: String::new(),
            message: None,
            calls: Vec::new(),
            paused_by_combat: false,
            disciple_default_extent,
            disciple_center_extent,
        })
    }

    pub fn target(&mut self, open: &tsl_sim::galaxy::PartySelectionOpen) {
        for e in &mut self.entries {
            e.flags = 0;
        }
        self.forced_mode = false;
        self.from_script = true;
        self.exit_script = open.exit_script.clone();
        self.can_cancel = open.can_cancel;
        self.last_portrait_click = None;
        for &n in &open.forced {
            if (0..NPCS as i32).contains(&n) {
                self.forced_mode = true;
                self.entries[n as usize].flags |= FORCED;
            }
        }
        self.message = None;
    }

    /// The client calls since the last take (the host applies the pause and input class it keeps).
    pub fn take_calls(&mut self) -> Vec<ClientCall> {
        std::mem::take(&mut self.calls)
    }

    fn call(&mut self, cx: &mut Ctx, c: ClientCall) {
        cx.log.push(format!("party: client: {c:?}"));
        self.calls.push(c);
    }

    #[cfg(test)]
    pub fn forced(&self) -> Vec<usize> {
        (0..NPCS).filter(|&i| self.entries[i].flags & FORCED != 0).collect()
    }

    #[cfg(test)]
    pub fn picked(&self) -> Vec<usize> {
        (0..NPCS).filter(|&i| self.entries[i].selected).collect()
    }

    fn finish(&mut self, cx: &mut Ctx, done: bool, paused: bool) {
        let chosen_npcs: Vec<i32> = (0..NPCS)
            .filter(|&i| self.entries[i].selected)
            .map(|i| i as i32)
            .collect();
        for e in &mut self.entries {
            e.flags &= !FORCED;
        }
        self.call(cx, ClientCall::UpdateClientObjects);
        self.forced_mode = false;
        self.call(cx, ClientCall::CloseMenu);
        if let Some(slug) = self.exit_script.strip_prefix(SPACE_BOARDING_PARTY_PREFIX).map(str::to_string) {
            self.exit_script.clear();
            cx.runner.server.run_script_var = done as i32;
            if done {
                let pair = selected_boarding_pair_from_npcs(&chosen_npcs)
                    .or_else(|| selected_boarding_pair_from_runner(cx.runner))
                    .unwrap_or([
                        tsl_render::space_boarding::CompanionId::Atton,
                        tsl_render::space_boarding::CompanionId::Hk47,
                    ]);
                tsl_render::space_quests::set_arcade_preselected_party(Some(pair));
                let umbilical = tsl_render::space_quests::has_umbilical_installed(cx.runner);
                let force_sight = tsl_sim::disturbances::has_force_sight(cx.runner);
                tsl_render::space_quests::set_arcade_rpg_context(umbilical, force_sight);
                if let Some(mission) = tsl_sim::phase_d::StarfighterMission::from_name(&slug) {
                    tsl_sim::phase_d::launch_space_mission_from_galaxy(cx.runner, mission);
                    cx.log.push(format!(
                        "party: vanilla boarding squad {:?} confirmed; launching {:?}",
                        pair, mission
                    ));
                } else {
                    cx.log.push(format!("party: vanilla boarding squad {:?} confirmed", pair));
                }
            } else {
                tsl_render::space_quests::set_arcade_preselected_party(None);
                cx.log.push(format!("party: boarding sortie ({slug}) cancelled"));
            }
        } else if !self.exit_script.is_empty() {
            let name = std::mem::take(&mut self.exit_script);
            // = (param_2 == 0): 1 when was called with 0 (Done and its confirmation)
            // 0 for the Back's call with 1; GetRunScriptVar answers it to the exit script, and it stays set.
            cx.runner.server.run_script_var = done as i32;
            let mut lenient = tsl_sim::script::Lenient::new(&cx.runner.scripts.defs);
            let ran = cx.runner.run_script(name.as_bytes(), 0, &mut lenient);
            cx.log.push(format!("party: exit script {name} {}", if ran.is_some() { "ran" } else { "is not in the install" }));
        }
        if self.from_script {
            if paused {
                self.call(cx, ClientCall::TogglePause);
            }
            self.call(cx, ClientCall::GuiSound(5));
            self.call(cx, ClientCall::SoundStack(0, 0));
            self.call(cx, ClientCall::InputClass(0));
            self.from_script = false;
        }
    }

    fn visible(&self, w: &mut MemWorld<ResHost>, c: u32, on: bool) -> Res<()> {
        if c != 0 {
            crate::gui_dialog::flag(w, c, control::VISIBLE, on)?;
        }
        Ok(())
    }

    /// : an entry picked or not: the button's border (alpha 1) and highlight
    /// colours, the highlight pulsing.
    fn set_selected(&mut self, w: &mut MemWorld<ResHost>, i: usize, on: bool) -> Res<()> {
        self.entries[i].selected = on;
        let b = self.entries[i].button;
        if b == 0 {
            return Ok(());
        }
        w.wf32(b + button::BORDER + border::ALPHA, 1.0)?;
        // Bright gold border when picked in the active party so chosen members stand out clearly
        // even when another portrait is focused; unpicked portraits stay dark teal until focused.
        let (edge, hilight) = if on { ([0.85, 0.80, 0.35], [1.0, 0.96, 0.55]) } else { (gui_menu::DARK, gui_menu::NORMAL) };
        put_colour(w, b + button::BORDER + border::COLOR, edge)?;
        put_colour(w, b + button::HILIGHT + border::COLOR, hilight)?;
        w.tcall(gui_menu::F_BORDER_SET_PULSING, b + button::HILIGHT + border::PARAMS, &[1, 1, 0])?;
        w.reset_scratch();
        Ok(())
    }

    /// : LBL_COUNT is "N Available Slots".
    fn show_count(&self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let mut text = (PICKS - self.count).to_string().into_bytes();
        text.push(b' ');
        text.extend_from_slice(&w.host.talk(SLOTS_LEFT));
        gui_menu::set_text(w, &self.p, "LBL_COUNT", &text)
    }

    /// SetAddRemoveLabel: BTN_ACCEPT says Add or Remove, in the normal colours while it can do
    /// it (a removal, or an addition with a slot left, and the party may change), greyed else.
    fn set_add_remove(&self, w: &mut MemWorld<ResHost>, add: bool) -> Res<()> {
        gui_menu::set_strref(w, &self.p, "BTN_ACCEPT", if add { ADD } else { REMOVE })?;
        let enabled = (!add || self.count < PICKS) && self.can_change;
        let (text, edge) = if enabled { (gui_menu::NORMAL, gui_menu::DARK) } else { (gui_menu::DARK, gui_menu::GREY) };
        gui_menu::set_default_color(w, &self.p, "BTN_ACCEPT", text)?;
        if let Some(b) = self.p.get("BTN_ACCEPT") {
            put_colour(w, b + button::BORDER + border::COLOR, edge)?;
        }
        Ok(())
    }

    /// Repositions an entry's button, portrait label, and N/A label together via `V_SET_EXTENT`.
    fn set_entry_extent(&self, w: &mut MemWorld<ResHost>, i: usize, extent: [i32; 4]) -> Res<()> {
        let e = &self.entries[i];
        for c in [e.button, e.portrait, e.na] {
            if c != 0 {
                let at = gui_menu::put_extent(w, extent)?;
                w.vcall(c, gui_menu::V_SET_EXTENT, &[at])?;
                w.reset_scratch();
            }
        }
        Ok(())
    }

    /// Resolves vanilla shared portrait slots (`PAIRS`):
    /// - When BOTH Handmaiden (`4`) and Disciple (`11`) are available simultaneously (outside
    ///   `classic_vanilla_only`), keeps Handmaiden in her outer-ring slot and moves Disciple into
    ///   the open center of the 10-portrait ring so both are visible and selectable together via
    ///   mouse and keyboard/gamepad.
    /// - Otherwise preserves exact vanilla pair replacement (the unavailable partner is hidden
    ///   and marked `replaced`, restoring Disciple to its default slot).
    fn pairs(&mut self, w: &mut MemWorld<ResHost>, cx: &Ctx) -> Res<()> {
        for (late, early) in PAIRS {
            let late_avail = menu_data::npc_flags(cx.runner, late as i32).0;
            let early_avail = menu_data::npc_flags(cx.runner, early as i32).0;
            if late == NPC_DISCIPLE
                && early == NPC_HANDMAIDEN
                && late_avail
                && early_avail
                && !cx.runner.server.classic_vanilla_only
            {
                self.set_entry_extent(w, NPC_DISCIPLE, self.disciple_center_extent)?;
                for i in [early, late] {
                    let e = self.entries[i].clone();
                    for c in [e.button, e.portrait, e.na] {
                        self.visible(w, c, true)?;
                    }
                    self.entries[i].replaced = false;
                }
                continue;
            }
            if late == NPC_DISCIPLE {
                self.set_entry_extent(w, NPC_DISCIPLE, self.disciple_default_extent)?;
            }
            let (shown, hidden) = if late_avail { (late, early) } else { (early, late) };
            for (i, on) in [(hidden, false), (shown, true)] {
                let e = self.entries[i].clone();
                for c in [e.button, e.portrait, e.na] {
                    self.visible(w, c, on)?;
                }
                self.entries[i].replaced = !on;
            }
        }
        Ok(())
    }

    /// Whether the party may change now: not in an unescapable area
    /// unless a script opened it, the player playing its own character (the player
    /// made flag), everyone conscious. In combat isn't checked here.
    fn may_change(&mut self, cx: &Ctx) -> (bool, u32) {
        let r = &*cx.runner;
        let unescapable = r.server.area_header.unescapable != 0;
        let mut ok = !unescapable || self.from_script;
        let pc = r.server.party.controlled.or_else(|| r.server.party.creatures.first().copied()).unwrap_or(INVALID);
        if menu_data::creature(r, pc).is_some_and(|c| c.player_created == 0) {
            ok = false;
        }
        let mut why = CANT_CHANGE;
        // CSWParty::IsPartyTogether: the player and every slot's creature above 0 hit points.
        if ok && r.server.party.creatures.iter().any(|&id| menu_data::creature(r, id).is_some_and(|c| (c.object.current_hit_points() as i32) <= 0)) {
            ok = false;
            why = UNCONSCIOUS;
        }
        // : the player's creature, else any slot's, in combat with the combat state byte 1.
        let fighting = |id: u32| tsl_sim::combat::field(r, id, tsl_combat::creature_field::IN_COMBAT) != 0 && tsl_sim::combat::field(r, id, tsl_sim::combat::COMBAT_STATE_BYTE) & 0xff == 1;
        if ok && (fighting(pc) || r.server.party.creatures.iter().any(|&id| fighting(id))) {
            ok = false;
            why = IN_COMBAT;
        }
        if self.from_script {
            (true, CANT_CHANGE)
        } else {
            (ok, why)
        }
    }

    /// OnEnter, the mouse on an entry's button (or the first available one when the
    /// screen opens): an unavailable NPC hides the name, level and model and offers Add; else
    /// the NPC's full name, "Level N class" (GetLevel(0), its last class), Add or Remove, the
    /// button active.
    fn enter(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, i: usize) -> Res<()> {
        let (available, _) = menu_data::npc_flags(cx.runner, i as i32);
        if !available {
            for t in ["LBL_3D", "LBL_NPC_NAME", "LBL_NPC_LEVEL"] {
                gui_menu::set_visible(w, &self.p, t, false)?;
            }
            self.set_add_remove(w, true)?;
            if let Some(c) = self.current.take() {
                w.vcall(self.entries[c].button, gui_menu::V_SET_ACTIVE, &[0])?;
            }
            w.reset_scratch();
            return Ok(());
        }
        match menu_data::npc_creature(cx.runner, i as i32) {
            None => {
                gui_menu::set_text(w, &self.p, "LBL_NPC_NAME", b"I am broken")?;
                gui_menu::set_text(w, &self.p, "LBL_NPC_LEVEL", b"So very very broken")?;
                gui_menu::set_visible(w, &self.p, "LBL_NPC_NAME", true)?;
                gui_menu::set_visible(w, &self.p, "LBL_NPC_LEVEL", true)?;
                gui_menu::set_visible(w, &self.p, "LBL_3D", false)?;
                self.set_add_remove(w, true)?;
            }
            Some(c) => {
                let name = menu_data::full_name(&w.host, &c);
                let name = menu_data::parsed(&mut w.host, &name, cx.player);
                let last = (c.stats.rules.class_count as usize).saturating_sub(1);
                let class = menu_data::class_name(&w.host, cx.tables, &c, last);
                let mut level = w.host.talk(LEVEL);
                level.extend_from_slice(format!(" {} ", menu_data::level(&c)).as_bytes());
                level.extend_from_slice(&class);
                gui_menu::set_text(w, &self.p, "LBL_NPC_NAME", &name)?;
                gui_menu::set_text(w, &self.p, "LBL_NPC_LEVEL", &level)?;
                for t in ["LBL_3D", "LBL_NPC_NAME", "LBL_NPC_LEVEL"] {
                    gui_menu::set_visible(w, &self.p, t, true)?;
                }
                // LBL_3D (a CSWGui3DSceneView): the member in charrec_light, dressed and posed as OnEnter's
                // and Setup3DScene(view, 0, server, 1) do (gui_scene.rs `Member::Party`), preserving Undivided aura.
                let und_tier = tsl_sim::undivided::undivided_tier(&cx.runner.server, c.object.id.0);
                if !cx.tables.views_off
                    && let Some(line) = crate::gui_scene::show_member_undivided(w, &self.p, "LBL_3D", &c, crate::gui_scene::Member::Party, und_tier)?
                {
                    cx.log.push(format!("party: 3D view of {}: {line}", String::from_utf8_lossy(&c.object.tag)));
                }
                let selected = self.entries[i].selected;
                self.set_add_remove(w, !selected)?;
            }
        }
        if let Some(c) = self.current
            && c != i
        {
            w.vcall(self.entries[c].button, gui_menu::V_SET_ACTIVE, &[0])?;
        }
        self.current = Some(i);
        w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, self.p.panel, &[self.entries[i].button, 0])?;
        w.vcall(self.entries[i].button, gui_menu::V_SET_ACTIVE, &[1])?;
        w.reset_scratch();
        Ok(())
    }

    /// A message box the game would put up, logged.
    fn message(&mut self, w: &MemWorld<ResHost>, cx: &mut Ctx, strref: u32) {
        let text = w.host.talk(strref);
        cx.log.push(format!("party: message: {}", String::from_utf8_lossy(&text)));
        if self.from_script {
            self.message = Some(Message { text, cancel: false, token: 0 });
        }
    }

    /// : an entry's button (or Add / Remove, for the entry the mouse was last on)
    /// picks or drops the NPC: refused while the party may not change, for an NPC that can't
    /// join or leave (or must stay), and past two picks.
    fn toggle(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, i: Option<usize>) -> Res<()> {
        if !self.can_change {
            self.message(w, cx, self.refusal);
            return Ok(());
        }
        let Some(i) = i.or(self.current) else { return Ok(()) };
        let e = self.entries[i].clone();
        if e.flags & CAN_TOGGLE == 0 {
            let why = if e.flags & FORCED != 0 {
                MUST_STAY
            } else if e.selected {
                CANT_LEAVE
            } else {
                CANT_JOIN
            };
            self.message(w, cx, why);
            return Ok(());
        }
        if !e.selected {
            if self.count < PICKS {
                self.count += 1;
                self.set_selected(w, i, true)?;
            }
        } else {
            self.count -= 1;
            self.set_selected(w, i, false)?;
        }
        let selected = self.entries[i].selected;
        self.set_add_remove(w, !selected)?;
        self.show_count(w)?;
        let name = npc_name(&w.host, cx, i);
        cx.log.push(format!("party: {} {name} ({} picked)", if selected { "picked" } else { "dropped" }, self.count));
        Ok(())
    }

    /// The picks back to the party as it is (virtual method's cancel and Done when the party may
    /// not change: for each).
    fn reset_picks(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        for i in 0..NPCS {
            let member = self.entries[i].party_index != -1;
            self.set_selected(w, i, member)?;
        }
        Ok(())
    }

    /// The leader is the server's player creature as the apply finds it first (GetPlayerCreatureId: the controlled
    /// creature, read before anyone leaves). The first one to leave makes the client party's first PC its leader again
    /// (CSWParty::SetLeader(-3), tsl-sim's `client_set_leader`: a member the player had taken over hands the party
    /// back). The placement (tsl-party `selection`, step by step): when the simulation's client party keeps its
    /// follow data (`ClientFollow::on`), RecaulateFollowPoint and each new member's spot from the follow point of the
    /// slot the client party's count names (its formation offset turned by the trail's yaw there, or
    /// spot when that point is (0, 0, 0)), the line from the client leader and the trail's point when it is blocked
    /// (`tsl_sim::party_world::selection_place`); without it (redemption --play keeps it off) the spot is
    /// (`selection_spot`) made safe within 5 m, and a blocked one
    /// stays. Each one leaving clears its entry's flag 2, each one joining sets it.
    fn apply(&mut self, w: &MemWorld<ResHost>, cx: &mut Ctx) -> Vec<String> {
        let mut said = Vec::new();
        let leader = cx.runner.server.party.controlled_creature();
        let (at, facing) = menu_data::creature(cx.runner, leader).map_or(([0.0; 3], [1.0, 0.0, 0.0]), |c| (c.object.position(), c.object.orientation()));
        let mut first_leave = true;
        for i in 0..NPCS {
            let e = &self.entries[i];
            if e.party_index != -1 && !e.selected {
                if first_leave {
                    first_leave = false;
                    match tsl_sim::party_world::client_set_leader(cx.runner, LEADER_PC) {
                        Ok(set) if set.after != set.before => {
                            if let Some(c) = menu_data::creature(cx.runner, set.after) {
                                let p = c.object.position();
                                let f = c.object.orientation();
                                let _ = tsl_sim::party_world::reset_all_follow_data(cx.runner, p, tsl_party::position::yaw(f));
                            }
                            said.push(format!("the client party's first PC {:#x} leads again (SetLeader(-3), was {:#x})", set.after, set.before));
                        }
                        Ok(_) => {}
                        Err(_) => said.push("SetLeader(-3) declined".into()),
                    }
                }
                let name = npc_name(&w.host, cx, i);
                let ok = cx.runner.remove_party_member(i as i32, true);
                self.entries[i].flags &= !EXISTED;
                said.push(format!("{name} leaves{}", if ok { "" } else { " (refused)" }));
            }
        }
        let follow = match tsl_sim::party_world::selection_begin(cx.runner) {
            Some(Ok(())) => true,
            Some(Err(_)) => {
                said.push("RecaulateFollowPoint declined: the spots are".into());
                false
            }
            None => false,
        };
        let lead = tsl_party::selection::Leader { creature: leader, position: at, orientation: facing };
        let mut k = 1;
        for i in 0..NPCS {
            let e = &self.entries[i];
            if e.party_index == -1 && e.selected {
                let name = npc_name(&w.host, cx, i);
                let resolved = if follow { Some(tsl_sim::party_world::selection_place(cx.runner, &lead, i as i32, k)) } else { None };
                match resolved {
                    Some(Ok(p)) => {
                        let ok = cx.runner.server.party.creature_of_npc(i as i32) == Some(p.id);
                        let target = if p.target.followed { format!("the follow point of slot {}", p.target.slot) } else { format!("the follow point of slot {} is 0", p.target.slot) };
                        let from = if p.fallback { format!("{target}; the trail's point: TestDirectLine {} from the leader", p.line) } else { target };
                        said.push(format!("{name} joins as {:#x} at ({:.2}, {:.2}) ({from}){}", p.id, p.at[0], p.at[1], if ok { "" } else { " (refused)" }));
                    }
                    Some(Err(_)) => said.push(format!("{name} not placed: the placement declined (a creature or the client leader missing)")),
                    None => {
                        let spot = selection_spot(cx.runner, at, facing, k);
                        let id = cx.runner.spawn_available_npc(i as i32, [0.0; 3], [0.0; 3]);
                        let placed = place_member(cx.runner, id, spot, facing);
                        let ok = id != INVALID && cx.runner.add_party_member(i as i32, id);
                        if ok
                            && cx.runner.creature_of(leader).is_some()
                            && !cx.runner.server.state(leader).is_some_and(|s| s.perception.entry(id).is_some())
                        {
                            cx.runner.server.state_mut(leader).perception.with_self(leader).add(id, true, true, 0, false);
                        }
                        said.push(format!("{name} joins as {id:#x} at ({:.2}, {:.2}){}", placed[0], placed[1], if ok { "" } else { " (refused)" }));
                    }
                }
                self.entries[i].flags |= EXISTED;
                k += 1;
            }
        }
        said
    }

    /// (Done): from the menu, the picks applied (or, when the party may not
    /// change, put back first) and the menu closed; a script's screen asks first (the
    /// confirmation 0x95b8 / 0x95b9) unless nothing can be picked or both are forced.
    fn done(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<Act> {
        if self.from_script {
            // script branch: the entries that can be toggled (flag 1), the forced ones (flag 4) and
            // the picked; nothing to pick or both forced ends at once, else the confirmation asks first.
            let can: usize = self.entries.iter().filter(|e| e.flags & CAN_TOGGLE != 0).count();
            let forced = self.entries.iter().filter(|e| e.flags & FORCED != 0).count();
            let picked = self.entries.iter().filter(|e| e.selected).count();
            if can == 0 || forced == 2 {
                return self.end_script(w, cx);
            }
            let strref = if can < 2 || picked > 1 { CONFIRM_PICKS } else { CONFIRM_ONE };
            let text = w.host.talk(strref);
            cx.log.push(format!("party: confirm: {}", String::from_utf8_lossy(&text)));
            self.message = Some(Message { text, cancel: true, token: CONFIRM });
            return Ok(Act::Done);
        }
        if !self.can_change {
            self.reset_picks(w)?;
        }
        let said = self.apply(w, cx);
        cx.log.push(format!("party: done: {}", if said.is_empty() { "no change".to_string() } else { said.join(", ") }));
        self.finish(cx, true, false);
        Ok(Act::Close)
    }

    /// The party applied, the exit script run, the screen closed ( and what follows it).
    fn end_script(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<Act> {
        let said = self.apply(w, cx);
        cx.log.push(format!("party: done: {}", if said.is_empty() { "no change".to_string() } else { said.join(", ") }));
        let paused = self.paused_by_combat;
        self.finish(cx, true, paused);
        Ok(Act::Close)
    }

    /// virtual method's back (0x28, 0x2e): the picks put back and the menu closed, unless a
    /// script's screen won't be cancelled (0xa5a5).
    fn back(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<Act> {
        if (!self.from_script && !self.forced_mode) || self.can_cancel {
            self.reset_picks(w)?;
            cx.log.push("party: back (no change)".into());
            // : nothing changes, the exit script still runs.
            if self.from_script {
                let said = self.apply(w, cx);
                debug_assert!(said.is_empty());
                let paused = self.paused_by_combat;
                self.finish(cx, false, paused);
            }
            return Ok(Act::Close);
        }
        self.message(w, cx, CANT_CANCEL);
        Ok(Act::Done)
    }

    fn entry_of(&self, c: u32) -> Option<usize> {
        self.entries.iter().position(|e| e.button == c && c != 0)
    }
}

pub fn selection_spot(r: &Runner, position: [f32; 3], direction: [f32; 3], k: i32) -> [f32; 3] {
    match k {
        0 => position,
        1 | 2 => {
            let q = tsl_party::client_party::rotation_arc([0.0, 1.0, 0.0], direction);
            let offset = r.server.party.formation.offsets[(k - 1) as usize];
            tsl_party::follow_data::add(position, tsl_party::follow_data::turn(q, offset, true))
        }
        _ => [0.0; 3],
    }
}

/// The new member put at its spot: ComputeSafeLocation(spot, 5.0, its walker, 1) (the spot itself when none is
/// found), SetPosition, SetOrientation(the leader's). Where it stands.
fn place_member(r: &mut Runner, id: u32, spot: [f32; 3], facing: [f32; 3]) -> [f32; 3] {
    let s = &mut r.server;
    let rules = &s.rules;
    let Some(area) = s.area.as_mut() else { return spot };
    let Some(walker) = area.creature(tsl_world::ObjectId(id)).map(|c| tsl_sim::place::walker(&c.data, rules)) else { return spot };
    let at = area.compute_safe_location(spot, JOIN_SAFE_RANGE, &walker, true).ok().flatten().unwrap_or(spot);
    area.set_position(tsl_world::ObjectId(id), at.map(f32::to_bits), true);
    if let Some(tsl_sim::area::Thing::Creature(c)) = area.objects.get_mut(&tsl_world::ObjectId(id)) {
        c.data.object.set_orientation(facing.map(f32::to_bits));
    }
    at
}

/// An NPC's name for the log.
fn npc_name(host: &ResHost, cx: &Ctx, i: usize) -> String {
    menu_data::npc_creature(cx.runner, i as i32).map(|c| String::from_utf8_lossy(&menu_data::full_name(host, &c)).into_owned()).unwrap_or_else(|| format!("NPC {i}"))
}

fn put_colour(w: &mut MemWorld<ResHost>, at: u32, c: [f32; 3]) -> Res<()> {
    for (k, v) in c.iter().enumerate() {
        w.wf32(at + 4 * k as u32, *v)?;
    }
    Ok(())
}

fn read_extent(w: &mut MemWorld<ResHost>, c: u32) -> Res<[i32; 4]> {
    Ok([
        w.ri32(c + control::EXTENT)?,
        w.ri32(c + control::EXTENT + 4)?,
        w.ri32(c + control::EXTENT + 8)?,
        w.ri32(c + control::EXTENT + 12)?,
    ])
}

impl Screen for PartySelection {
    fn panel(&self) -> &Panel {
        &self.p
    }

    fn take_message(&mut self) -> Option<Message> {
        self.message.take()
    }

    /// : the confirmation's OK applies and ends the screen; Cancel leaves it as it is.
    fn answered(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, token: u32, ok: bool) -> Res<Act> {
        if token == CONFIRM && ok {
            return self.end_script(w, cx);
        }
        Ok(Act::Done)
    }

    /// virtual method.
    fn opened(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        self.calls.clear();
        let (ok, why) = self.may_change(cx);
        self.can_change = ok;
        self.refusal = why;
        // Back in the normal colours unless a script's screen won't be cancelled.
        let cancellable = (!self.forced_mode && !self.from_script) || self.can_cancel;
        let (text, edge) = if cancellable { (gui_menu::NORMAL, gui_menu::DARK) } else { (gui_menu::DARK, gui_menu::GREY) };
        gui_menu::set_default_color(w, &self.p, "BTN_BACK", text)?;
        if let Some(b) = self.p.get("BTN_BACK") {
            put_colour(w, b + button::BORDER + border::COLOR, edge)?;
        }
        self.count = 0;
        self.current = None;
        self.last_portrait_click = None;
        tsl_sim::party_world::run(cx.runner, |pw| {
            tsl_party::table::add_game_in_progress(pw);
        });
        self.pairs(w, cx)?;
        tsl_sim::party_world::run(cx.runner, |pw| {
            for puppet in 0..3 {
                tsl_party::World::save_puppet(pw, puppet);
            }
        });
        // : the available NPCs; more than nine unlock the achievement.
        let available = (0..NPCS).filter(|&i| menu_data::npc_flags(cx.runner, i as i32).0).count();
        if available > 9 {
            cx.log.push(format!("party: achievement_{ACHIEVEMENT_MANY}"));
        }
        let mut first = None;
        let mut listed = Vec::new();
        for i in 0..NPCS {
            self.set_selected(w, i, false)?;
            let (available, selectable) = menu_data::npc_flags(cx.runner, i as i32);
            let replaced = self.entries[i].replaced;
            let (na, portrait) = (self.entries[i].na, self.entries[i].portrait);
            if !available {
                let e = &mut self.entries[i];
                e.flags = (e.flags & !CAN_TOGGLE) | EXISTED;
                e.party_index = -1;
                if !replaced {
                    self.visible(w, na, true)?;
                    self.visible(w, portrait, false)?;
                }
                continue;
            }
            first.get_or_insert(i);
            let p = &cx.runner.server.party;
            let existed = p.creature_of_npc(i as i32).or_else(|| p.npc_objects.get(&(i as i32)).copied()).is_some_and(|id| menu_data::creature(cx.runner, id).is_some());
            if existed {
                // : the NPC's creature written to GAMEINPROGRESS:AVAILNPC<i>.
                tsl_sim::party_world::run(cx.runner, |pw| tsl_party::World::save_npc(pw, i as i32));
            }
            let creature = menu_data::npc_creature(cx.runner, i as i32);
            let picture = creature.as_ref().map(|c| menu_data::alignment_portrait(cx.runner, c)).unwrap_or_default();
            let member = menu_data::npc_member(cx.runner, i as i32);
            {
                let e = &mut self.entries[i];
                e.flags = if existed { e.flags | EXISTED } else { e.flags & !EXISTED };
                e.flags |= CAN_TOGGLE;
                e.party_index = if member { cx.runner.server.party.npcs.iter().position(|&n| n == i as i32).map_or(0, |k| k as i32) } else { -1 };
            }
            if !self.forced_mode {
                if member {
                    self.set_selected(w, i, true)?;
                }
            } else if self.entries[i].flags & FORCED != 0 {
                self.set_selected(w, i, true)?;
                self.entries[i].flags &= !CAN_TOGGLE;
            }
            let alpha = if selectable {
                1.0
            } else {
                self.entries[i].flags &= !CAN_TOGGLE;
                UNSELECTABLE_ALPHA
            };
            if portrait != 0 {
                w.wf32(portrait + label::BORDER + border::ALPHA, alpha)?;
                if !replaced {
                    self.visible(w, portrait, true)?;
                    self.visible(w, na, false)?;
                }
                gui_menu::set_fill_at(w, portrait + label::BORDER + border::PARAMS, &picture)?;
            }
            let name = creature.as_ref().map(|c| String::from_utf8_lossy(&menu_data::full_name(&w.host, c)).into_owned()).unwrap_or_default();
            listed.push(format!("{i} {name} ({picture}{}{}{})", if member { ", member" } else { "" }, if selectable { "" } else { ", not selectable" }, if replaced { ", hidden by its pair" } else { "" }));
        }
        self.count = self.entries.iter().filter(|e| e.selected).count() as i32;
        self.show_count(w)?;
        tsl_sim::party_world::run(cx.runner, |pw| tsl_party::table::remove_game_in_progress(pw));
        match first {
            Some(i) => {
                self.enter(w, cx, i)?;
            }
            None => {
                if let Some(b) = self.p.get("BTN_BACK") {
                    w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, self.p.panel, &[b, 0])?;
                }
            }
        }
        // The panel's own OnPanelAdded, the tutorial 0x29 asked for, the menu bar's member buttons refused while the
        // screen is up.
        self.call(cx, ClientCall::Tutorial(TUTORIAL));
        self.call(cx, ClientCall::MemberChangeLocked(true));
        w.reset_scratch();
        cx.log.push(format!(
            "party: {} picked of {}{}; available: {}",
            self.count,
            PICKS,
            if self.can_change { String::new() } else { format!(" (may not change: {})", String::from_utf8_lossy(&w.host.talk(self.refusal))) },
            listed.join(", ")
        ));
        Ok(())
    }

    /// virtual method: back (0x28, 0x2e), done (0x29, 0x2d), accept/toggle (0x27), and directional navigation.
    fn input(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, event: u32) -> Res<Act> {
        match event {
            0x28 | 0x2e | gui_menu::EV_ESCAPE => {
                self.last_portrait_click = None;
                self.back(w, cx)
            }
            0x29 | 0x2d => {
                self.last_portrait_click = None;
                self.done(w, cx)
            }
            gui_menu::EV_ACCEPT => {
                self.last_portrait_click = None;
                self.toggle(w, cx, None)?;
                Ok(Act::Done)
            }
            gui_menu::EV_LEFT | gui_menu::EV_RIGHT | gui_menu::EV_UP | gui_menu::EV_DOWN | 0x2f | 0x30 => {
                self.last_portrait_click = None;
                let avail: Vec<usize> = (0..NPCS)
                    .filter(|&i| !self.entries[i].replaced && menu_data::npc_flags(cx.runner, i as i32).0)
                    .collect();
                if !avail.is_empty() {
                    let forward = matches!(event, gui_menu::EV_RIGHT | gui_menu::EV_DOWN | 0x30);
                    let pos = self.current.and_then(|c| avail.iter().position(|&i| i == c)).unwrap_or(0);
                    let next = if forward { (pos + 1) % avail.len() } else { (pos + avail.len() - 1) % avail.len() };
                    self.enter(w, cx, avail[next])?;
                }
                Ok(Act::Done)
            }
            _ => Ok(Act::Pass),
        }
    }

    fn clicked(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, c: u32) -> Res<Act> {
        if let Some(i) = self.entry_of(c) {
            if self.entries[i].replaced || !menu_data::npc_flags(cx.runner, i as i32).0 {
                return Ok(Act::Done);
            }
            let now = std::time::Instant::now();
            let double_click = self.current == Some(i)
                && self
                    .last_portrait_click
                    .is_some_and(|(prev, at)| prev == i && now.duration_since(at) <= std::time::Duration::from_millis(450));
            self.enter(w, cx, i)?;
            if double_click {
                self.last_portrait_click = None;
                self.toggle(w, cx, Some(i))?;
            } else {
                self.last_portrait_click = Some((i, now));
                let m = w.manager;
                let _ = w.tcall(0x0041_22a0, m, &[0]);
                w.reset_scratch();
            }
            return Ok(Act::Done);
        }
        match self.p.tag(c).unwrap_or("") {
            "BTN_ACCEPT" => {
                self.last_portrait_click = None;
                self.toggle(w, cx, None)?;
                Ok(Act::Done)
            }
            "BTN_DONE" => {
                self.last_portrait_click = None;
                self.done(w, cx)
            }
            "BTN_BACK" => {
                self.last_portrait_click = None;
                self.back(w, cx)
            }
            _ => Ok(Act::Done),
        }
    }

    /// Passive mouse hover never steals `self.current` away from the portrait the player clicked
    /// (moving the pointer across other portraits on the way to Add/Remove keeps the clicked NPC locked).
    fn hovered(&mut self, _w: &mut MemWorld<ResHost>, _cx: &mut Ctx, _c: u32) -> Res<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_party::client_party::layout;

    /// Formation placement helper: k=0 leader position, 1 and 2 formation offsets rotated toward facing.
    #[test]
    fn the_selection_spot_turns_the_formation_offset() {
        let Some((_w, r, _player, _menu)) = crate::gui_menu::tests::setup_at("__REDEMPTION_TEST_SAVES__/201TEL", "201tel") else { return };
        let at = [10.0, 20.0, 1.0];
        assert_eq!(selection_spot(&r, at, [0.0, 1.0, 0.0], 0), at);
        let o = r.server.party.formation.offsets;
        assert_eq!(selection_spot(&r, at, [0.0, 1.0, 0.0], 1), [at[0] + o[0][0], at[1] + o[0][1], at[2] + o[0][2]]);
        assert_eq!(selection_spot(&r, at, [0.0, 1.0, 0.0], 2), [at[0] + o[1][0], at[1] + o[1][1], at[2] + o[1][2]]);
        // Facing +x: the offset turned a quarter round (its length kept, the height kept).
        let turned = selection_spot(&r, at, [1.0, 0.0, 0.0], 1);
        let len = |v: [f32; 3]| (v[0] * v[0] + v[1] * v[1]).sqrt();
        assert!((len([turned[0] - at[0], turned[1] - at[1], 0.0]) - len(o[0])).abs() < 1e-4 && turned[2] == at[2] + o[0][2], "{turned:?}");
        assert!((turned[0] - at[0] - o[0][0]).abs() > 1e-3, "turned: {turned:?}");
        // Facing exactly -y: RotationArc's opposite case (d <= -1) answers (0, 1, 0, 0), half a turn about x: the
        // offset's y and z change sign, its x stays.
        assert_eq!(selection_spot(&r, at, [0.0, -1.0, 0.0], 1), [at[0] + o[0][0], at[1] - o[0][1], at[2] - o[0][2]]);
        assert_eq!(selection_spot(&r, at, [0.0, 1.0, 0.0], 3), [0.0; 3]);
    }

    /// The 201TEL party with the client party's follow movement on: the
    /// followers moved well off to the side, the leader walking 6 m along the `heading`-th clear heading (of sixteen) in
    /// 0.25 m steps, a frame of the follow movement each step (CSWParty::Update, ProcessPoint), then the party screen
    /// open. None without the install, the save or such a heading.
    fn followed_party(heading: usize) -> Option<(MemWorld<ResHost>, Runner, crate::gui_dialog::Player, crate::gui_menu::InGameMenu)> {
        let (mut w, mut r, player, mut menu) = crate::gui_menu::tests::setup_at("__REDEMPTION_TEST_SAVES__/201TEL", "201tel")?;
        r.server.party.client_follow.on = true;
        tsl_sim::party_world::client_party_frame(&mut r, 0.05).expect("the first frame");
        let slots = r.server.party.client_slots.clone();
        let leader = slots[0];
        let start = r.thing(leader).unwrap().object().position();
        for (k, &id) in slots.iter().enumerate().skip(1) {
            let side = [start[0] + 40.0 * k as f32, start[1] - 40.0 * k as f32, start[2]];
            r.server.area.as_mut().unwrap().set_position(tsl_world::ObjectId(id), side.map(f32::to_bits), true);
        }
        let facing = {
            let area = r.server.area.as_ref().unwrap();
            let walker = tsl_sim::place::walker(&r.creature_of(leader).unwrap().data, &r.server.rules);
            (0..16)
                .map(|k| {
                    let a = k as f32 * std::f32::consts::PI / 8.0;
                    [a.cos(), a.sin(), 0.0]
                })
                .filter(|f| {
                    let end = [start[0] + f[0] * 6.0, start[1] + f[1] * 6.0, start[2]];
                    let mut objects = tsl_walkmesh::WalkerObjects { objects: area, walker: &walker };
                    tsl_walkmesh::test_direct_line(&area.walkmesh, start, end, walker.radius, walker.height, &mut objects) == Ok(tsl_walkmesh::DirectLine::Clear)
                })
                .nth(heading)?
        };
        for step in 1..=24 {
            let d = 0.25 * step as f32;
            let to = [start[0] + facing[0] * d, start[1] + facing[1] * d, start[2]];
            r.server.area.as_mut().unwrap().set_position(tsl_world::ObjectId(leader), to.map(f32::to_bits), true);
            tsl_sim::party_world::client_party_frame(&mut r, 0.05).expect("a frame");
        }
        menu.open(&mut w, &mut r, &player, Some(crate::gui_menu::ScreenId::Party)).expect("open");
        crate::gui_menu::tests::log(&mut menu);
        Some((w, r, player, menu))
    }

    fn image_word(r: &Runner, at: usize) -> u32 {
        r.server.party.client_follow.image.as_ref().expect("the follow image").read(at)
    }

    fn image_vec(r: &Runner, at: usize) -> [f32; 3] {
        [0, 1, 2].map(|k| f32::from_bits(image_word(r, at + 4 * k)))
    }

    fn safe(r: &Runner, id: u32, spot: [f32; 3]) -> [f32; 3] {
        let c = menu_data::creature(r, id).expect("in the area");
        let walker = tsl_sim::place::walker(c, &r.server.rules);
        r.server.area.as_ref().unwrap().compute_safe_location(spot, JOIN_SAFE_RANGE, &walker, true).ok().flatten().unwrap_or(spot)
    }

    /// The log, where Bao-Dur stands and the safe spots of his follow target, of the trail point and of spot.
    type Applied = (String, [f32; 3], [f32; 3], [f32; 3], [f32; 3]);

    /// What with the client party's follow data did over 201TEL (Atton and Mira in the party; Atton dropped
    /// Bao-Dur picked; `blocked`: the leader put far off the walkmesh before Done): the log, where Bao-Dur stands, the
    /// safe spots of his follow target, of the trail point at slot 2's index and of spot.
    fn apply_with_follow_data(heading: usize, blocked: bool) -> Option<Applied> {
        let (mut w, mut r, player, mut menu) = followed_party(heading)?;
        let leader = r.server.party.controlled_creature();
        let facing = r.thing(leader).unwrap().object().orientation();
        if blocked {
            let at = r.thing(leader).unwrap().object().position();
            r.server.area.as_mut().unwrap().set_position(tsl_world::ObjectId(leader), [at[0] + 900.0, at[1] + 900.0, at[2]].map(f32::to_bits), true);
        }
        let formation = selection_spot(&r, r.thing(leader).unwrap().object().position(), facing, 1);
        for tag in ["BTN_NPC0", "BTN_ACCEPT", "BTN_NPC1", "BTN_ACCEPT", "BTN_DONE"] {
            assert!(menu.click_control(&mut w, &mut r, &player, tag).expect("click"), "{tag}");
        }
        let l = crate::gui_menu::tests::log(&mut menu);
        let bao = r.server.party.creature_of_npc(1).expect("the creature of Bao-Dur");
        assert_eq!(image_word(&r, layout::COUNT), 2, "Atton out; Bao-Dur has no client creature yet: {l}");
        let point = image_vec(&r, layout::slot(2, layout::FOLLOW_POINT));
        assert!(point != [0.0; 3], "RecaulateFollowPoint put the follow point of slot 2 on the trail");
        let index = image_word(&r, layout::slot(2, layout::FOLLOW_PATH)) as i32;
        let trail = layout::FOLLOW + index as usize * 0x28;
        let yaw = f32::from_bits(image_word(&r, trail + 0xc));
        let offset = image_vec(&r, layout::slot(2, layout::OFFSET));
        let target = tsl_party::follow_data::add(point, tsl_party::follow_data::turn(tsl_party::follow_data::z_turn(yaw), offset, true));
        let c = menu_data::creature(&r, bao).unwrap();
        assert_eq!(c.object.orientation(), facing, "facing the leader's way");
        assert!(r.server.party.client_slots.contains(&bao), "the client party of the sim has him (the client adds him a frame later)");
        assert!(r.server.state(bao).is_some_and(|s| s.actions.has(tsl_party::client_party::FOLLOW_ACTION)), "the follow action after ClearAllActions");
        Some((l, c.object.position(), safe(&r, bao, target), safe(&r, bao, image_vec(&r, trail)), safe(&r, bao, formation)))
    }

    /// with the client party's follow data over 201TEL: Atton's leave leaves the client party two
    /// characters, so the count names slot 2, whose follow point RecaulateFollowPoint has put on the trail behind the
    /// leader (not (0, 0, 0)): Bao-Dur's spot is that point plus slot 2's formation offset turned by the yaw of the trail
    /// point at slot 2's follow-path index, made safe within 5 m; where the line from the leader is clear
    /// (or a creature is in the way) he stays there, else he goes to that trail point. Each clear heading
    /// of the walk is tried: at least one keeps the follow spot, and a leader put far off the walkmesh always sends him
    /// to the trail point.
    #[test]
    fn the_party_apply_takes_the_client_partys_follow_data() {
        let mut kept = 0;
        let mut fell_back = 0;
        for heading in 0..16 {
            let Some((l, at, target, back, formation)) = apply_with_follow_data(heading, false) else { break };
            assert!(l.contains("Bao-Dur joins as") && l.contains("slot 2"), "{l}");
            if l.contains("(the follow point of slot 2)") {
                assert_eq!(at, target, "the follow point of slot 2 plus its turned offset, made safe: {l}");
                assert!(at != formation, "not the spot of");
                kept += 1;
            } else {
                assert!(l.contains("the trail's point: TestDirectLine"), "{l}");
                assert_eq!(at, back, "the trail point at the index of slot 2, made safe: {l}");
                fell_back += 1;
            }
        }
        eprintln!("party apply over 201TEL: {kept} headings kept the follow spot, {fell_back} fell back to the trail point");
        if kept + fell_back == 0 {
            return;
        }
        assert!(kept > 0, "no heading kept the follow spot");
        let (l, at, _, back, _) = apply_with_follow_data(0, true).expect("the first heading");
        assert!(l.contains("the trail's point: TestDirectLine"), "{l}");
        assert_eq!(at, back, "{l}");
    }

    /// Without the follow data (redemption --play keeps `ClientFollow` off) the apply places by as before
    /// and the first one to leave makes the first PC of the client party its leader again (SetLeader(-3)):
    /// with Atton first in the client party and dropped, the player's own character is first again.
    #[test]
    fn the_first_leave_gives_the_lead_back_to_the_pc() {
        let Some((mut w, mut r, player, mut menu)) = crate::gui_menu::tests::setup_at("__REDEMPTION_TEST_SAVES__/201TEL", "201tel") else { return };
        let pc = r.server.party.client_slots[0];
        let atton = r.server.party.creature_of_npc(0).expect("Atton");
        // The client party's slots turned so Atton is first, the player still playing the PC (both screens refuse a
        // party change while another character is played, so this is the state SetLeader(-3) is there for).
        while r.server.party.client_slots[0] != atton {
            r.server.party.client_slots.rotate_left(1);
        }
        menu.open(&mut w, &mut r, &player, Some(crate::gui_menu::ScreenId::Party)).expect("open");
        crate::gui_menu::tests::log(&mut menu);
        for tag in ["BTN_NPC0", "BTN_ACCEPT", "BTN_NPC1", "BTN_ACCEPT", "BTN_DONE"] {
            assert!(menu.click_control(&mut w, &mut r, &player, tag).expect("click"), "{tag}");
        }
        let l = crate::gui_menu::tests::log(&mut menu);
        assert!(l.contains(&format!("the client party's first PC {pc:#x} leads again (SetLeader(-3), was {atton:#x})")), "{l}");
        assert_eq!(r.server.party.client_slots[0], pc);
        assert_eq!(r.server.party.controlled_creature(), pc);
        assert!(l.contains("Bao-Dur joins as") && !l.contains("slot 2"), "{l}");
    }

    #[test]
    fn boarding_party_selection_maps_vanilla_npcs_to_space_boarding_companions() {
        use tsl_render::space_boarding::CompanionId;
        // Atton (0) + HK-47 (5) -> exact vanilla pair
        assert_eq!(
            selected_boarding_pair_from_npcs(&[-1, 0, 5]),
            Some([CompanionId::Atton, CompanionId::Hk47])
        );
        // Visas (9) + Bao-Dur (1) -> exact vanilla pair
        assert_eq!(
            selected_boarding_pair_from_npcs(&[9, 1]),
            Some([CompanionId::Visas, CompanionId::BaoDur])
        );
        // Single companion (Kreia = 6) pairs cleanly with HK-47
        assert_eq!(
            selected_boarding_pair_from_npcs(&[6]),
            Some([CompanionId::Kreia, CompanionId::Hk47])
        );
        // Duplicate mapped slot (Atton = 0 + Mira = 7 -> both map to Atton) deduplicates cleanly
        assert_eq!(
            selected_boarding_pair_from_npcs(&[0, 7]),
            Some([CompanionId::Atton, CompanionId::Hk47])
        );
        // Handmaiden (4) + Disciple (11) map to distinct boarding companions simultaneously!
        assert_eq!(
            selected_boarding_pair_from_npcs(&[-1, 4, 11]),
            Some([CompanionId::Handmaiden, CompanionId::Disciple])
        );
        // Solo Exile (-1 only) returns None so standalone picker opens
        assert_eq!(selected_boarding_pair_from_npcs(&[-1]), None);
        // Every mission slug round-trips cleanly through StarfighterMission::from_name
        for &m in &tsl_sim::phase_d::StarfighterMission::ALL {
            let slug = space_mission_cli_slug(m);
            assert_eq!(tsl_sim::phase_d::StarfighterMission::from_name(slug), Some(m));
        }
    }

    /// Live playtest regression test (Bug #2a & #2b) over real `000101 - Game100` (with fallback to
    /// `301NAR-party`):
    /// - Every visible portrait `BTN_NPC*` hit-tests cleanly at its actual screen center and selects
    ///   that exact NPC (no `LBL_CHAR*`/`LBL_NA*`/`PAIRS` mismatch).
    /// - Clicking a portrait selects it; moving the mouse across other portraits toward `BTN_ACCEPT`
    ///   NEVER steals `self.current` or switches `BTN_ACCEPT` away from the clicked character.
    /// - Removing Bao-Dur + G0-T0 and adding T3-M4 (via click + `BTN_ACCEPT`) and Kreia (via
    ///   double-click), then clicking `BTN_DONE`, produces `[PC, Kreia, T3-M4]` in `party.npcs` and
    ///   removes Bao-Dur + G0-T0 from the area while spawning T3-M4 + Kreia!
    #[test]
    fn party_selection_click_locks_focus_never_hover_steals_and_swaps_exact_members() {
        let Some(game) = tsl_render::steam_install() else { return };
        let game100 = game.join("saves").join("000101 - Game100");
        let save = if game100.is_dir() {
            game100
        } else {
            let fallback = std::path::PathBuf::from("__REDEMPTION_TEST_SAVES__/301NAR-party");
            if !fallback.is_dir() {
                return;
            }
            fallback
        };
        let is_game100 = save.ends_with("000101 - Game100");
        let mut w = crate::gui::Gui::world(&game, Some("301nar"), 1280, 720).expect("gui world");
        let mut r = menu_data::runner_for_save(&game, &save).expect("runner");
        let player = menu_data::player_of(&mut r);
        let mut menu = crate::gui_menu::InGameMenu::new(&mut w).expect("menu");
        menu.open(&mut w, &mut r, &player, Some(crate::gui_menu::ScreenId::Party)).expect("open");
        let _ = crate::gui_menu::tests::log(&mut menu);

        let extent = |w: &mut MemWorld<ResHost>, at: u32| [0, 1, 2, 3].map(|i| w.ri32(at + 4 + 4 * i).expect("extent"));
        let center = |w: &mut MemWorld<ResHost>, menu: &crate::gui_menu::InGameMenu, tag: &str| -> (i32, i32) {
            let p = menu.panels().last().copied().expect("party panel");
            let c = menu.controls().iter().find(|t| t.0 == tag).map(|t| t.2).unwrap_or_else(|| panic!("{tag}"));
            let (pe, ce) = (extent(w, p), extent(w, c));
            (pe[0] + ce[0] + ce[2] / 2, pe[1] + ce[1] + ce[3] / 2)
        };
        let label_text = |w: &mut MemWorld<ResHost>, menu: &crate::gui_menu::InGameMenu, tag: &str| -> String {
            let (_, class, c) = menu.controls().into_iter().find(|t| t.0 == tag).unwrap_or_else(|| panic!("{tag}"));
            gui_menu::text_of(w, class, c)
        };
        let move_to = |w: &mut MemWorld<ResHost>, r: &mut Runner, menu: &mut crate::gui_menu::InGameMenu, (x, y): (i32, i32)| {
            let m = w.manager;
            w.take_events();
            w.tcall(crate::gui::F_MOUSE_MOVE, m, &[x as u32, y as u32]).expect("mouse move");
            w.reset_scratch();
            let ev = w.take_events();
            menu.mouse_moved_with(w, r, &player, ev).expect("mouse_moved_with");
        };
        let click_at = |w: &mut MemWorld<ResHost>, r: &mut Runner, menu: &mut crate::gui_menu::InGameMenu, pt: (i32, i32)| -> Option<String> {
            move_to(w, r, menu, pt);
            menu.click(w, r, &player, true).expect("down");
            menu.click(w, r, &player, false).expect("up")
        };

        // 1. Verify EVERY available, visible portrait hit-tests cleanly at its center and displays its exact NPC name.
        for npc in 0..NPCS {
            let (avail, _) = menu_data::npc_flags(&r, npc as i32);
            let hidden_by_pair = PAIRS.iter().any(|&(late, early)| {
                let late_avail = menu_data::npc_flags(&r, late as i32).0;
                let early_avail = menu_data::npc_flags(&r, early as i32).0;
                if late == NPC_DISCIPLE
                    && early == NPC_HANDMAIDEN
                    && late_avail
                    && early_avail
                    && !r.server.classic_vanilla_only
                {
                    false
                } else {
                    (late_avail && npc == early) || (!late_avail && npc == late)
                }
            });
            if !avail || hidden_by_pair {
                continue;
            }
            let tag = format!("BTN_NPC{npc}");
            let pt = center(&mut w, &menu, &tag);
            assert_eq!(click_at(&mut w, &mut r, &mut menu, pt).as_deref(), Some(tag.as_str()), "portrait {tag} must hit-test cleanly without interception");
            let expected_name = menu_data::npc_creature(&r, npc as i32)
                .map(|c| {
                    let raw = menu_data::full_name(&w.host, &c);
                    String::from_utf8_lossy(&menu_data::parsed(&mut w.host, &raw, &player)).into_owned()
                })
                .unwrap_or_default();
            let shown_name = label_text(&mut w, &menu, "LBL_NPC_NAME");
            assert_eq!(shown_name, expected_name, "{tag} must focus exact NPC {expected_name:?}, got {shown_name:?}");
        }

        if !is_game100 {
            return;
        }
        // 2. Real `000101 - Game100` starts with Bao-Dur (1) and G0-T0 (3).
        assert!(r.server.party.npcs.contains(&1) && r.server.party.npcs.contains(&3), "Game100 starts with Bao-Dur & G0-T0: {:?}", r.server.party.npcs);
        let accept = center(&mut w, &menu, "BTN_ACCEPT");
        let done = center(&mut w, &menu, "BTN_DONE");
        let bao = center(&mut w, &menu, "BTN_NPC1");
        let goto = center(&mut w, &menu, "BTN_NPC3");
        let hk = center(&mut w, &menu, "BTN_NPC5");
        let kreia = center(&mut w, &menu, "BTN_NPC6");
        let t3 = center(&mut w, &menu, "BTN_NPC8");

        // Click Bao-Dur -> hover straight down across G0-T0, HK-47, and T3-M4 toward BTN_ACCEPT!
        assert_eq!(click_at(&mut w, &mut r, &mut menu, bao).as_deref(), Some("BTN_NPC1"));
        assert_eq!(label_text(&mut w, &menu, "LBL_NPC_NAME"), "Bao-Dur");
        assert_eq!(label_text(&mut w, &menu, "BTN_ACCEPT"), "Remove");
        for across in [goto, hk, t3] {
            move_to(&mut w, &mut r, &mut menu, across);
            assert_eq!(label_text(&mut w, &menu, "LBL_NPC_NAME"), "Bao-Dur", "hovering another portrait MUST NOT steal focus from Bao-Dur!");
            assert_eq!(label_text(&mut w, &menu, "BTN_ACCEPT"), "Remove");
        }
        // Click Remove -> removes Bao-Dur (NOT T3-M4)!
        assert_eq!(click_at(&mut w, &mut r, &mut menu, accept).as_deref(), Some("BTN_ACCEPT"));
        assert_eq!(label_text(&mut w, &menu, "BTN_ACCEPT"), "Add");
        let l = crate::gui_menu::tests::log(&mut menu);
        assert!(l.contains("party: dropped Bao-Dur (1 picked)"), "{l}");

        // Click G0-T0 -> hover across Kreia -> click Remove!
        assert_eq!(click_at(&mut w, &mut r, &mut menu, goto).as_deref(), Some("BTN_NPC3"));
        assert_eq!(label_text(&mut w, &menu, "LBL_NPC_NAME"), "G0-T0");
        move_to(&mut w, &mut r, &mut menu, kreia);
        assert_eq!(label_text(&mut w, &menu, "LBL_NPC_NAME"), "G0-T0", "hovering Kreia MUST NOT steal focus from G0-T0!");
        assert_eq!(click_at(&mut w, &mut r, &mut menu, accept).as_deref(), Some("BTN_ACCEPT"));
        let l = crate::gui_menu::tests::log(&mut menu);
        assert!(l.contains("party: dropped G0-T0 (0 picked)"), "{l}");

        // Click T3-M4 -> hover across Bao-Dur -> click Add!
        assert_eq!(click_at(&mut w, &mut r, &mut menu, t3).as_deref(), Some("BTN_NPC8"));
        move_to(&mut w, &mut r, &mut menu, bao);
        assert_eq!(label_text(&mut w, &menu, "LBL_NPC_NAME"), "T3-M4");
        assert_eq!(click_at(&mut w, &mut r, &mut menu, accept).as_deref(), Some("BTN_ACCEPT"));
        let l = crate::gui_menu::tests::log(&mut menu);
        assert!(l.contains("party: picked T3-M4 (1 picked)"), "{l}");

        // Double-click Kreia -> selects AND adds Kreia!
        assert_eq!(click_at(&mut w, &mut r, &mut menu, kreia).as_deref(), Some("BTN_NPC6"));
        assert_eq!(click_at(&mut w, &mut r, &mut menu, kreia).as_deref(), Some("BTN_NPC6"));
        let l = crate::gui_menu::tests::log(&mut menu);
        assert!(l.contains("party: picked Kreia (2 picked)"), "{l}");

        // Confirm with BTN_DONE -> Bao-Dur & G0-T0 leave; T3-M4 & Kreia join!
        assert_eq!(click_at(&mut w, &mut r, &mut menu, done).as_deref(), Some("BTN_DONE"));
        assert!(!menu.is_open());
        let l = crate::gui_menu::tests::log(&mut menu);
        assert!(l.contains("Bao-Dur leaves") && l.contains("G0-T0 leaves") && l.contains("Kreia joins") && l.contains("T3-M4 joins"), "{l}");
        assert!(r.server.party.npcs.contains(&6) && r.server.party.npcs.contains(&8), "party must be Kreia + T3-M4: {:?}", r.server.party.npcs);
        assert!(!r.server.party.npcs.contains(&1) && !r.server.party.npcs.contains(&3), "Bao-Dur & G0-T0 must be gone: {:?}", r.server.party.npcs);
        assert!(r.server.party.creature_of_npc(1).is_none() && r.server.party.creature_of_npc(3).is_none());
        assert!(r.server.party.creature_of_npc(6).is_some() && r.server.party.creature_of_npc(8).is_some());
    }

    /// Universal Dual Companion Party Selection regression test (Handmaiden `4` + Disciple `11`):
    /// - Recruits BOTH Handmaiden (`p_handmaiden`) and Disciple (`p_disciple`) simultaneously via
    ///   `tsl_sim::dual_companions::recruit_companion_by_template`.
    /// - Verifies `BTN_NPC4` stays in its outer-ring slot while `BTN_NPC11` repositions cleanly
    ///   into the dead center of the 10-portrait ring with ZERO bounding-box overlap against ALL
    ///   other portrait buttons and panel controls (`BTN_ACCEPT`, `BTN_DONE`, `BTN_BACK`, `LBL_3D`).
    /// - Verifies MOUSE selection: clicking exact screen centers of `BTN_NPC4` and `BTN_NPC11`
    ///   focuses Handmaiden and Disciple respectively, and confirming places BOTH `[4, 11]` in
    ///   `runner.server.party.npcs` and spawns both creatures.
    /// - Verifies GAMEPAD / KEYBOARD selection: navigating with `EV_RIGHT` / `EV_LEFT` cycles onto
    ///   both Handmaiden and Disciple, toggling both with `EV_ACCEPT` and confirming with `0x29`
    ///   places BOTH `[4, 11]` into the active party.
    /// - Verifies single-companion fallback restores `BTN_NPC11` to its vanilla slot cleanly.
    #[test]
    fn dual_handmaiden_and_disciple_simultaneous_layout_mouse_and_gamepad_selection() {
        let Some(game) = tsl_render::steam_install() else {
            return;
        };
        let game100 = game.join("saves").join("000101 - Game100");
        let save = if game100.is_dir() {
            game100
        } else {
            let fallback = std::path::PathBuf::from("__REDEMPTION_TEST_SAVES__/201TEL");
            if !fallback.is_dir() {
                return;
            }
            fallback
        };
        let mut w = crate::gui::Gui::world(&game, Some("301nar"), 1280, 720).expect("gui world");
        let mut r = menu_data::runner_for_save(&game, &save).expect("runner");
        let player = menu_data::player_of(&mut r);
        let mut menu = crate::gui_menu::InGameMenu::new(&mut w).expect("menu");
        let _ = tsl_sim::dual_companions::recruit_companion_by_template(
            &mut r,
            NPC_HANDMAIDEN as i32,
            tsl_sim::dual_companions::TPL_HANDMAIDEN,
        );
        let _ = tsl_sim::dual_companions::recruit_companion_by_template(
            &mut r,
            NPC_DISCIPLE as i32,
            tsl_sim::dual_companions::TPL_DISCIPLE,
        );
        assert!(menu_data::npc_flags(&r, NPC_HANDMAIDEN as i32).0);
        assert!(menu_data::npc_flags(&r, NPC_DISCIPLE as i32).0);

        // Clear any existing active party companions so both slots are free to pick Handmaiden + Disciple.
        let existing: Vec<i32> = r.server.party.npcs.iter().copied().filter(|&n| n >= 0).collect();
        for npc in existing {
            let _ = r.remove_party_member(npc, true);
        }

        menu.open(&mut w, &mut r, &player, Some(crate::gui_menu::ScreenId::Party)).expect("open");
        let open_log = crate::gui_menu::tests::log(&mut menu);
        assert!(
            !open_log.contains("hidden by its pair"),
            "Handmaiden and Disciple must BOTH be visible, log: {open_log}"
        );

        let extent = |w: &mut MemWorld<ResHost>, at: u32| {
            [0, 1, 2, 3].map(|i| w.ri32(at + control::EXTENT + 4 * i).expect("extent"))
        };
        let ctrl_ext = |w: &mut MemWorld<ResHost>, menu: &crate::gui_menu::InGameMenu, tag: &str| -> [i32; 4] {
            let c = menu.controls().iter().find(|t| t.0 == tag).map(|t| t.2).unwrap_or_else(|| panic!("{tag}"));
            extent(w, c)
        };
        let center = |w: &mut MemWorld<ResHost>, menu: &crate::gui_menu::InGameMenu, tag: &str| -> (i32, i32) {
            let p = menu.panels().last().copied().expect("party panel");
            let pe = extent(w, p);
            let ce = ctrl_ext(w, menu, tag);
            (pe[0] + ce[0] + ce[2] / 2, pe[1] + ce[1] + ce[3] / 2)
        };
        let label_text = |w: &mut MemWorld<ResHost>, menu: &crate::gui_menu::InGameMenu, tag: &str| -> String {
            let (_, class, c) = menu.controls().into_iter().find(|t| t.0 == tag).unwrap_or_else(|| panic!("{tag}"));
            gui_menu::text_of(w, class, c)
        };
        let click_at = |w: &mut MemWorld<ResHost>, r: &mut Runner, menu: &mut crate::gui_menu::InGameMenu, (x, y): (i32, i32)| -> Option<String> {
            let m = w.manager;
            w.take_events();
            w.tcall(crate::gui::F_MOUSE_MOVE, m, &[x as u32, y as u32]).expect("mouse move");
            w.reset_scratch();
            let ev = w.take_events();
            menu.mouse_moved_with(w, r, &player, ev).expect("mouse_moved_with");
            menu.click(w, r, &player, true).expect("down");
            menu.click(w, r, &player, false).expect("up")
        };

        // 1. Verify ZERO bounding-box overlap between BTN_NPC11 (center ring) and EVERY other button/panel control!
        let e4 = ctrl_ext(&mut w, &menu, "BTN_NPC4");
        let e11 = ctrl_ext(&mut w, &menu, "BTN_NPC11");
        let e11_char = ctrl_ext(&mut w, &menu, "LBL_CHAR11");
        assert_eq!(e11, e11_char, "LBL_CHAR11 must move with BTN_NPC11");
        assert_ne!(e4, e11, "BTN_NPC11 must move out of BTN_NPC4's slot into center ring");
        let overlaps = |a: [i32; 4], b: [i32; 4]| {
            a[0] < b[0] + b[2] && a[0] + a[2] > b[0] && a[1] < b[1] + b[3] && a[1] + a[3] > b[1]
        };
        for other in [
            "BTN_NPC0", "BTN_NPC1", "BTN_NPC2", "BTN_NPC3", "BTN_NPC4", "BTN_NPC5", "BTN_NPC6",
            "BTN_NPC7", "BTN_NPC8", "BTN_NPC9", "BTN_ACCEPT", "BTN_DONE", "BTN_BACK", "LBL_3D",
            "LBL_COUNT", "LBL_NPC_NAME",
        ] {
            let eo = ctrl_ext(&mut w, &menu, other);
            assert!(
                !overlaps(e11, eo),
                "BTN_NPC11 {e11:?} must NOT overlap {other} {eo:?}"
            );
        }

        // 2. MOUSE test: click exact centers of BTN_NPC4 (Handmaiden) and BTN_NPC11 (Disciple),
        //    add BOTH via BTN_ACCEPT, and confirm with BTN_DONE.
        let p4 = center(&mut w, &menu, "BTN_NPC4");
        let p11 = center(&mut w, &menu, "BTN_NPC11");
        let p_acc = center(&mut w, &menu, "BTN_ACCEPT");
        let p_done = center(&mut w, &menu, "BTN_DONE");

        assert_eq!(click_at(&mut w, &mut r, &mut menu, p4).as_deref(), Some("BTN_NPC4"));
        let name4 = label_text(&mut w, &menu, "LBL_NPC_NAME");
        assert!(name4.to_ascii_lowercase().contains("handmaiden"), "expected Handmaiden, got {name4:?}");
        assert_eq!(click_at(&mut w, &mut r, &mut menu, p_acc).as_deref(), Some("BTN_ACCEPT"));

        assert_eq!(click_at(&mut w, &mut r, &mut menu, p11).as_deref(), Some("BTN_NPC11"));
        let name11 = label_text(&mut w, &menu, "LBL_NPC_NAME");
        assert!(name11.to_ascii_lowercase().contains("disciple"), "expected Disciple, got {name11:?}");
        assert_eq!(click_at(&mut w, &mut r, &mut menu, p_acc).as_deref(), Some("BTN_ACCEPT"));

        assert_eq!(click_at(&mut w, &mut r, &mut menu, p_done).as_deref(), Some("BTN_DONE"));
        assert!(!menu.is_open());
        assert!(
            r.server.party.npcs.contains(&(NPC_HANDMAIDEN as i32))
                && r.server.party.npcs.contains(&(NPC_DISCIPLE as i32)),
            "Mouse selection must put BOTH Handmaiden (4) and Disciple (11) in active party: {:?}",
            r.server.party.npcs
        );
        assert!(r.server.party.creature_of_npc(NPC_HANDMAIDEN as i32).is_some());
        assert!(r.server.party.creature_of_npc(NPC_DISCIPLE as i32).is_some());

        // 3. GAMEPAD / KEYBOARD test: drop both, re-open, navigate with EV_RIGHT + EV_ACCEPT onto
        //    both Handmaiden and Disciple, and confirm with 0x29 (Done).
        let _ = r.remove_party_member(NPC_HANDMAIDEN as i32, true);
        let _ = r.remove_party_member(NPC_DISCIPLE as i32, true);
        menu.open(&mut w, &mut r, &player, Some(crate::gui_menu::ScreenId::Party)).expect("reopen");
        let _ = crate::gui_menu::tests::log(&mut menu);

        let mut saw_hand = false;
        let mut saw_disc = false;
        for _ in 0..NPCS {
            let cur_name = label_text(&mut w, &menu, "LBL_NPC_NAME").to_ascii_lowercase();
            if cur_name.contains("handmaiden") && !saw_hand {
                saw_hand = true;
                menu.input(&mut w, &mut r, &player, gui_menu::EV_ACCEPT).expect("pick handmaiden");
            } else if cur_name.contains("disciple") && !saw_disc {
                saw_disc = true;
                menu.input(&mut w, &mut r, &player, gui_menu::EV_ACCEPT).expect("pick disciple");
            }
            if saw_hand && saw_disc {
                break;
            }
            menu.input(&mut w, &mut r, &player, gui_menu::EV_RIGHT).expect("next companion");
        }
        assert!(saw_hand && saw_disc, "Gamepad/keyboard nav must reach BOTH Handmaiden and Disciple");
        menu.input(&mut w, &mut r, &player, 0x29).expect("confirm done via gamepad X");
        assert!(!menu.is_open());
        assert!(
            r.server.party.npcs.contains(&(NPC_HANDMAIDEN as i32))
                && r.server.party.npcs.contains(&(NPC_DISCIPLE as i32)),
            "Gamepad selection must put BOTH Handmaiden (4) and Disciple (11) in active party: {:?}",
            r.server.party.npcs
        );

        // 4. Single-companion fallback: when Disciple is unavailable again, BTN_NPC11 restores to
        //    its vanilla default extent matching BTN_NPC4.
        let _ = r.remove_party_member(NPC_DISCIPLE as i32, true);
        r.server.party.table.as_mut().unwrap().npcs[NPC_DISCIPLE].available = false;
        menu.open(&mut w, &mut r, &player, Some(crate::gui_menu::ScreenId::Party)).expect("reopen single");
        let e4_single = ctrl_ext(&mut w, &menu, "BTN_NPC4");
        let e11_single = ctrl_ext(&mut w, &menu, "BTN_NPC11");
        assert_eq!(e11_single, e4_single, "single-companion fallback must restore BTN_NPC11 to vanilla slot");
        eprintln!(
            "gui_party dual-companion VERIFIED LIVE: BTN_NPC4={e4:?}, BTN_NPC11(center)={e11:?}, BTN_NPC11(single)={e11_single:?}, mouse=[4,11] OK, gamepad=[4,11] OK"
        );
    }
}
