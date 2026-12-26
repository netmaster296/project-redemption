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
/// The slots two NPCs share: Hanharr (10) shows in Mira's (7) when he is
/// available, the Disciple (11) in the Handmaiden's (4).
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
    /// The entry the mouse was last on.
    current: Option<usize>,
    /// The script a script-opened screen runs when it is left.
    exit_script: String,
    /// The message box the last call asked for (script-opened only: the menu's are logged).
    message: Option<Message>,
    /// GetPausedByCombat as the script-opened screen's apply asks it (the host sets it: the pause its opening asked).
    pub paused_by_combat: bool,
    /// What the screen asked of the client since the host last took it (`take_calls`).
    calls: Vec<ClientCall>,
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
        w.reset_scratch();
        Ok(PartySelection { p, entries, count: 0, forced_mode: false, from_script: false, can_cancel: false, can_change: true, refusal: CANT_CHANGE, current: None, exit_script: String::new(), message: None, calls: Vec::new(), paused_by_combat: false })
    }

    pub fn target(&mut self, open: &tsl_sim::galaxy::PartySelectionOpen) {
        for e in &mut self.entries {
            e.flags = 0;
        }
        self.forced_mode = false;
        self.from_script = true;
        self.exit_script = open.exit_script.clone();
        self.can_cancel = open.can_cancel;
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
        for e in &mut self.entries {
            e.flags &= !FORCED;
        }
        self.call(cx, ClientCall::UpdateClientObjects);
        self.forced_mode = false;
        self.call(cx, ClientCall::CloseMenu);
        if !self.exit_script.is_empty() {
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
        let (edge, hilight) = if on { (gui_menu::GREY, gui_menu::HIGHLIGHT) } else { (gui_menu::DARK, gui_menu::NORMAL) };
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

    /// : Hanharr's and the Disciple's slots are Mira's and the Handmaiden's; the one
    /// of each pair that isn't available is hidden (its button, labels) and marked replaced.
    fn pairs(&mut self, w: &mut MemWorld<ResHost>, cx: &Ctx) -> Res<()> {
        for (late, early) in PAIRS {
            let (shown, hidden) = if menu_data::npc_flags(cx.runner, late as i32).0 { (late, early) } else { (early, late) };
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
                // and Setup3DScene(view, 0, server, 1) do (gui_scene.rs `Member::Party`).
                if !cx.tables.views_off
                    && let Some(line) = crate::gui_scene::show_member(w, &self.p, "LBL_3D", &c, crate::gui_scene::Member::Party)?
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
        self.count = if self.forced_mode { 0 } else { cx.runner.server.party.table.as_ref().map_or(0, |t| t.members.len() as i32) };
        self.current = None;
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
                self.count += 1;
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
        self.show_count(w)?;
        tsl_sim::party_world::run(cx.runner, |pw| tsl_party::table::remove_game_in_progress(pw));
        match first {
            Some(i) => {
                w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, self.p.panel, &[self.entries[i].button, 0])?;
                self.enter(w, cx, i)?;
            }
            None => {
                if let Some(b) = self.p.get("BTN_BACK") {
                    w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, self.p.panel, &[b, 0])?;
                }
            }
        }
        // The panel's own OnPanelAdded, the tutorial 0x29 asked for, the menu bar's member buttons refused while the
        // screen is up, then BTN_NPC0 active (virtual method(this + 0x88)).
        self.call(cx, ClientCall::Tutorial(TUTORIAL));
        self.call(cx, ClientCall::MemberChangeLocked(true));
        let b0 = self.entries[0].button;
        if b0 != 0 {
            w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, self.p.panel, &[b0, 0])?;
        }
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

    /// virtual method: back (0x28, 0x2e), done (0x29, 0x2d), the next member (0x2a).
    fn input(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, event: u32) -> Res<Act> {
        match event {
            0x28 | 0x2e | gui_menu::EV_ESCAPE => self.back(w, cx),
            0x29 | 0x2d => self.done(w, cx),
            _ => Ok(Act::Pass),
        }
    }

    fn clicked(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, c: u32) -> Res<Act> {
        if let Some(i) = self.entry_of(c) {
            self.toggle(w, cx, Some(i))?;
            return Ok(Act::Done);
        }
        match self.p.tag(c).unwrap_or("") {
            "BTN_ACCEPT" => {
                self.toggle(w, cx, None)?;
                Ok(Act::Done)
            }
            "BTN_DONE" => self.done(w, cx),
            "BTN_BACK" => self.back(w, cx),
            _ => Ok(Act::Done),
        }
    }

    /// Event 0 on an entry's button: OnEnter.
    fn hovered(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, c: u32) -> Res<()> {
        if let Some(i) = self.entry_of(c) {
            self.enter(w, cx, i)?;
        }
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
        for tag in ["BTN_NPC0", "BTN_NPC1", "BTN_DONE"] {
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
        for tag in ["BTN_NPC0", "BTN_NPC1", "BTN_DONE"] {
            assert!(menu.click_control(&mut w, &mut r, &player, tag).expect("click"), "{tag}");
        }
        let l = crate::gui_menu::tests::log(&mut menu);
        assert!(l.contains(&format!("the client party's first PC {pc:#x} leads again (SetLeader(-3), was {atton:#x})")), "{l}");
        assert_eq!(r.server.party.client_slots[0], pc);
        assert_eq!(r.server.party.controlled_creature(), pc);
        assert!(l.contains("Bao-Dur joins as") && !l.contains("slot 2"), "{l}");
    }
}
