//! Applies the effects of tsl-render's `hud_callbacks` to tsl-sim and reads what the callbacks ask
//! of it (the globals, the party's items, the server creatures), so the viewer's HUD entries run
//! the game's callbacks (play_input.rs `run_entry`, play_ui.rs's party buttons).

use tsl_nwscript::commands::globals::{self, Kind};
use tsl_render::action_lists::{Act, Entry};
use tsl_render::hud_callbacks::{self as cb, Effect, MedicalIn, Who};
use tsl_sim::Thing;
use tsl_world::ObjectId;

use crate::menu_data;
use crate::play_input::{PLAYER, PlayInput, describe};
use crate::playsim::PlaySim;

/// A global number as a signed char.
pub fn global(sim: &PlaySim, name: &str) -> i8 {
    globals::name_arg(name).map_or(0, |n| sim.runner.server.globals.get(&n, Kind::Number) as i8)
}

pub(crate) fn creature_mut(sim: &mut PlaySim, id: u32) -> Option<&mut tsl_world::Creature> {
    match sim.runner.server.area.as_mut()?.objects.get_mut(&ObjectId(id))? {
        Thing::Creature(c) => Some(&mut c.data),
        _ => None,
    }
}

/// Whether CSWClass::IsJedi holds for the creature's last class.
fn last_class_jedi(sim: &PlaySim, id: u32) -> bool {
    menu_data::creature(&sim.runner, id).is_some_and(|c| {
        let r = &c.stats.rules;
        let n = (r.class_count as usize).min(r.classes.len());
        n > 0 && tsl_world::chargen::is_jedi(r.classes[n - 1].class)
    })
}

/// (strict) for the party character in a slot, or for `this`.
fn can_use(sim: &PlaySim, who: Who, this: u32, item: u32) -> bool {
    let id = match who {
        Who::This => this,
        Who::Slot(s) => match menu_data::party(&sim.runner).get(s) {
            Some(&c) => c,
            None => return false,
        },
    };
    let Some(c) = menu_data::creature(&sim.runner, id) else { return false };
    let hp = (c.object.current_hit_points() as i16, c.object.max_hp as i16);
    tsl_sim::equip_rules::can_use(&sim.runner.server, id, item, hp).unwrap_or(false)
}

impl PlayInput {
    /// The effects of the entry's callback, for the callbacks that have an effect list.
    pub fn callback_effects(&mut self, sim: &mut PlaySim, e: &Entry) -> Vec<Effect> {
        match e.act {
            Act::Form => cb::form_select(e.id as i32, menu_data::creature(&sim.runner, e.target).is_some()),
            Act::Implant => cb::implant_swap(e.id, global(sim, cb::IMPLANT_CURRENT), e.target),
            Act::AiScript => cb::ai_script_select(e.id, menu_data::creature(&sim.runner, e.target).is_some(), last_class_jedi(sim, e.target)),
            Act::Medical => {
                let party = menu_data::party(&sim.runner);
                let base = |item: u32| menu_data::find_item(&sim.runner, e.target, item).map(|i| menu_data::base_int(&sim.runner, i.base_item, "itemtype"));
                let usable = |who: Who, item: u32| can_use(sim, who, e.target, item);
                let character = |s: usize| party.get(s).and_then(|&id| sim.position(id).map(|p| (id, p.to_array())));
                let this = (e.target, sim.position(e.target).map_or([0.0; 3], |p| p.to_array()));
                let w = MedicalIn { gamepad: false, party_count: party.len(), base_type: &base, can_use: &usable, character: &character, this };
                cb::medical_choice(&mut self.prompt, &w, e.id, 0)
            }
            _ => Vec::new(),
        }
    }

    /// Applies the effects to the simulation; the log lines.
    pub fn apply_effects(&mut self, sim: &mut PlaySim, creature: u32, effects: Vec<Effect>) -> Vec<String> {
        let mut lines = Vec::new();
        for effect in effects {
            match effect {
                Effect::SetGlobal { name, value } => {
                    if let Some(n) = globals::name_arg(name) {
                        sim.runner.server.globals.set(&n, Kind::Number, i32::from(value));
                    }
                    lines.push(format!("ui: global {name} = {value}"));
                }
                Effect::RunScript { name, object } => {
                    let mut lenient = tsl_sim::script::Lenient::new(&sim.runner.scripts.defs);
                    let ran = sim.runner.run_script(name.as_bytes(), object, &mut lenient);
                    lines.push(format!("ui: script {name} on {}: {}", describe(sim, object), if ran.is_some() { "ran" } else { "not found" }));
                }
                Effect::Notice(strref) => {
                    if strref > 0 {
                        self.pending_notice = Some((strref as u32, cb::NOTICE_SECONDS));
                    }
                    lines.push(format!("ui: notice {strref:#x} for {} s", cb::NOTICE_SECONDS));
                }
                Effect::Tutorial(id) => lines.push(queue_tutorial(&mut sim.runner, id)),
                Effect::SetAiState(state) => {
                    apply_explicit_hud_ai_state(&mut sim.runner, creature, state);
                    lines.push(format!("ui: AI state {state} on {}", describe(sim, creature)));
                }
                Effect::SetForm(form) => {
                    if let Some(c) = creature_mut(sim, creature) {
                        c.current_form = form as _;
                    }
                    lines.push(format!("ui: form {form:#x} on {}", describe(sim, creature)));
                }
                Effect::Send(frame) => lines.push(self.send(sim, &frame)),
                Effect::UseItem { item, target, location } => {
                    let frame = tsl_render::input::use_item_frame(item, target, location);
                    lines.push(self.send(sim, &frame));
                }
                Effect::UseItemEntry { item, target } => {
                    let location = if target == creature { [0.0; 3] } else { sim.position(creature).map_or([0.0; 3], |p| p.to_array()) };
                    let frame = tsl_render::input::use_item_frame(item, creature, location);
                    lines.push(self.send(sim, &frame));
                }
                Effect::ClearActions(object) => sim.runner.clear_all_actions(object, true),
                // CSWSObject::SetOrientation: the vector as given, not normalized.
                Effect::Orient { object, direction } => {
                    if !crate::play_input::creature_disabled(sim, object) {
                        if let Some(thing) = sim.runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&tsl_world::ObjectId(object))) {
                            thing.object_mut().set_orientation(direction.map(f32::to_bits));
                        }
                        lines.push(format!("ui: {} turned to face the party's first character", describe(sim, object)));
                    }
                }
                // CGuiInGame::SetGlobalDialogState from a client callback.
                Effect::DialogState(state) => {
                    tsl_sim::dialogue::set_gui_state(&mut sim.runner, state, "the talk callback".into());
                }
                Effect::SoloMode(on) => {
                    // TogglePartyFollow's CSWPartyTable::SetSoloMode(on, 1): the simulation's party table
                    // (tsl-party's set_solo_mode over the party's World; 1 unstealths the party).
                    let was = sim.runner.server.party.table.as_ref().map(|t| t.solo_mode);
                    sim.runner.engine_call("SetSoloMode", &[tsl_nwscript::vm::Value::Int(on as i32)], tsl_render::hud_callbacks::INVALID);
                    let now = sim.runner.server.party.table.as_ref().map(|t| t.solo_mode);
                    lines.push(format!("ui: solo mode {was:?} -> {now:?} (SetSoloMode({}, 1) in the simulation's party table)", on as i32));
                }
                other => lines.push(format!("ui: {other:?} (not modelled in redemption)")),
            }
        }
        lines
    }

    fn send(&mut self, sim: &mut PlaySim, frame: &[u8]) -> String {
        let hex: String = frame.iter().map(|b| format!("{b:02x}")).collect();
        let pc = menu_data::party(&sim.runner).first().copied().unwrap_or(sim.pc);
        let out = sim.send_input(PLAYER, pc, frame);
        let queued = sim.runner.server.state(pc).map_or(0, |s| s.actions.nodes.len());
        format!(
            "ui: sent {hex} (6/{:#x}), the server's handler {}; {queued} actions queued on the player, {} unmodelled calls",
            frame[2],
            match &out.handled {
                Ok(h) => format!("returned {:?}", h.ret),
                Err(e) => format!("declined: {e:?}"),
            },
            out.unmodelled.len()
        )
    }
}

pub(crate) fn queue_tutorial(runner: &mut tsl_sim::script::Runner, id: u8) -> String {
    let dialog_state = runner.server.dialogue.gui_state;
    let list = &mut runner.server.presentation.tutorials;
    if list.len() >= tsl_sim::presentation::KEEP {
        list.remove(0);
    }
    list.push(tsl_sim::presentation::TutorialAsked { number: i32::from(id), dialog_state });
    format!("ui: tutorial {id:#x} asked by the HUD; the tutorial window decides at its next poll")
}

/// The party as ChangeCharacter's code reads it, over tsl-sim's server creatures.
pub struct SimCrew<'a>(pub &'a PlaySim);

impl tsl_render::party_control::Characters for SimCrew<'_> {
    fn dead(&self, id: u32) -> bool {
        menu_data::creature(&self.0.runner, id).is_some_and(|c| (c.object.current_hit_points() as i32) <= 0)
    }
    fn party_member_down(&self, id: u32) -> bool {
        menu_data::creature(&self.0.runner, id).is_some_and(|c| (c.object.current_hit_points() as i32) < 1)
    }
    fn exists(&self, id: u32) -> bool {
        menu_data::creature(&self.0.runner, id).is_some()
    }
    fn controllable(&self, id: u32) -> bool {
        menu_data::creature(&self.0.runner, id).is_some()
            && self.0.runner.commandable(id)
            && !crate::play_input::creature_disabled(self.0, id)
    }
    fn placement(&self, id: u32) -> ([f32; 3], f32) {
        let o = menu_data::creature(&self.0.runner, id).map(|c| c.object.orientation()).unwrap_or([0.0; 3]);
        (self.0.position(id).map_or([0.0; 3], |p| p.to_array()), o[1].atan2(o[0]))
    }
}

/// The client party's slots as the viewer has them: tsl-sim's client slots, else the server
/// party's order.
pub fn slots_of(sim: &PlaySim) -> tsl_render::party_control::Slots {
    let p = &sim.runner.server.party;
    let ids = if p.client_slots.is_empty() { p.creatures.clone() } else { p.client_slots.clone() };
    tsl_render::party_control::Slots::new(&ids)
}

impl PlayInput {
    /// Tab (CClientExoApp::ChangeCharacterToNextLivingPartyMember(1, 1, 1)) and the party
    /// buttons' ChangeCharacter. In the one-process exe the client's party (CSWParty) and the
    /// server's player are the same game's, so a change of character changes the simulation: tsl-render's
    /// party_control decides on the client party's slots (the simulation's, read before), and each thing it
    /// does is done to the simulation in its order: CSWParty::SetLeader (tsl-party's lift over the
    /// simulation's client party: the slots turn, the server's player plays the new leader, the table's
    /// leader is set, k_hen_leadchng runs), ResetAllFollowData at the new leader, the new leader's
    /// follow-leader action removed, the select sound (sound set entry 7, 8 or 9 by the client's
    /// rand % 3). The viewer's driven body, camera and HUD follow from the simulation's controlled
    /// creature (control_follows_party.rs: SetCameraFollow, ResetDriveAcceleration).
    pub fn party_switch(&mut self, sim: &mut PlaySim, slot: Option<usize>) -> Vec<String> {
        use tsl_render::party_control as pc;
        let mut slots = slots_of(sim);
        let before = slots.ids.clone();
        let mut effects = Vec::new();
        let who_before = slots.player();
        let answer = {
            let crew = SimCrew(sim);
            match slot {
                None => {
                    let i = pc::NextIn { server: true, player_object: who_before.is_some(), keep: false };
                    Some(pc::change_to_next_living(&mut slots, &crew, i, true, 1, who_before, &mut effects))
                }
                Some(s) => {
                    effects.extend(pc::change_character(&mut slots, s as i32, true, &crew));
                    None
                }
            }
        };
        let mut lines = vec![format!(
            "ui: change of character ({}): client slots {before:?} -> {:?}{}",
            match slot {
                None => "ChangeCharacterToNextLivingPartyMember(1, 1, 1)".to_string(),
                Some(s) => format!("ChangeCharacter({s}, 1)"),
            },
            slots.ids,
            answer.map_or(String::new(), |a| format!(", answered {a}"))
        )];
        for e in effects {
            match e {
                pc::Effect::SetLeader(code) => match tsl_sim::party_world::client_set_leader(&mut sim.runner, code) {
                    Ok(set) => {
                        lines.push(format!(
                            "ui: CSWParty::SetLeader({code}) in the simulation: slots -> {:x?}, leader {:#x} -> {:#x}, the player controls {:#x}{}",
                            set.slots,
                            set.before,
                            set.after,
                            sim.runner.server.party.controlled_creature(),
                            set.scripts.iter().map(|(s, id)| format!(", ran {s} on {id:#x}")).collect::<String>()
                        ));
                        for note in set.notes {
                            if let Some(l) = crate::control_follows_party::once(format!("ui: CSWParty::SetLeader asked, not modelled: {}", note.split(" of ").next().unwrap_or(&note))) {
                                lines.push(l);
                            }
                        }
                    }
                    Err(_) => lines.push(format!("ui: CSWParty::SetLeader({code}): the lift reached what the simulation does not hold (Left); the party is as it was")),
                },
                pc::Effect::ResetFollow { position, .. } => {
                    // Yaw of the new leader, the game's degrees (tsl-party position::yaw).
                    let leader = sim.runner.server.party.controlled_creature();
                    let yaw = menu_data::creature(&sim.runner, leader).map_or(0.0, |c| tsl_party::position::yaw(c.object.orientation()));
                    let done = tsl_sim::party_world::reset_all_follow_data(&mut sim.runner, position, yaw);
                    lines.push(format!("ui: CSWParty::ResetAllFollowData at {:.3},{:.3},{:.3} yaw {yaw:.1}: {}", position[0], position[1], position[2], if done.is_ok() { "done" } else { "Left" }));
                }
                pc::Effect::DropFollowAction(id) => {
                    let removed = tsl_sim::party_world::drop_follow_action(&mut sim.runner, id);
                    lines.push(format!("ui: {}: RemoveAction(0x3d) {}", describe(sim, id), if removed { "removed its follow-leader action" } else { "found no follow-leader action" }));
                    if let Some(l) = crate::control_follows_party::once("ui: ChangeCharacter's -> = OBJECT_INVALID on the new leader: a field the simulation does not keep (not modelled)".to_string()) {
                        lines.push(l);
                    }
                }
                pc::Effect::SelectSound(id) => {
                    let entry = pc::select_sound_entry(self.rand.rand());
                    tsl_render::sound_calls::push(tsl_render::sound_calls::Call::SoundSet { object: id, entry, server: None });
                    lines.push(format!("ui: {} says sound set entry {entry} (PlayCharacterSelectSound)", describe(sim, id)));
                }
                // SetCameraFollow and ResetDriveAcceleration: the viewer's, when it follows the controlled
                // creature at its next frame (control_follows_party.rs).
                pc::Effect::CameraFollow(_) | pc::Effect::ResetDrive => {}
                other => lines.push(format!("ui: change of character: {other:?} (not done by redemption)")),
            }
        }
        if slots.ids != sim.runner.server.party.client_slots {
            lines.push(format!("ui: change of character: the client's decision {:x?} and the simulation's slots {:x?} differ", slots.ids, sim.runner.server.party.client_slots));
        }
        // Swap client combat mode between outgoing and incoming leaders so each party member's
        // action queue persists visually and functionally when switching characters.
        let who_after = sim.runner.server.party.controlled_creature();
        if let Some(old) = who_before
            && old != who_after
        {
            self.member_combat.insert(old, self.combat_mode);
            let stored = self.member_combat.get(&who_after).copied().unwrap_or(false);
            let server_active = sim.runner.creature_of(who_after).is_some_and(|c| {
                !c.data.combat_round.actions.is_empty() || c.data.combat_round.get(0xa84, 4) != 0
            }) || tsl_sim::combat::in_combat(&sim.runner, who_after);
            self.combat_mode = stored || server_active;
        }
        lines
    }

    /// Cycles backwards to the previous living party member (e.g. controller LT trigger).
    pub fn party_switch_prev(&mut self, sim: &mut PlaySim) -> Vec<String> {
        use tsl_render::party_control::Characters;
        let slots = slots_of(sim);
        let n = slots.ids.len();
        if n < 2 {
            return Vec::new();
        }
        let crew = SimCrew(sim);
        for s in (1..n).rev() {
            let id = slots.ids[s];
            if crew.exists(id) && !crew.dead(id) && !crew.party_member_down(id) {
                return self.party_switch(sim, Some(s));
            }
        }
        Vec::new()
    }

    /// A party button's click: the prompt's medical choice, the character or level
    /// up screen, a change of character.
    pub fn party_button_click(&mut self, sim: &mut PlaySim, number: i32) -> (cb::ButtonClick, Vec<String>) {
        let party = menu_data::party(&sim.runner);
        let leader = party.first().map(|&id| tsl_sim::levelup::can_level_up(&sim.runner, id).unwrap_or(false));
        let this = party.first().copied().unwrap_or(0);
        let base = |item: u32| menu_data::find_item(&sim.runner, this, item).map(|i| menu_data::base_int(&sim.runner, i.base_item, "itemtype"));
        let usable = |who: Who, item: u32| can_use(sim, who, this, item);
        let character = |s: usize| party.get(s).and_then(|&id| sim.position(id).map(|p| (id, p.to_array())));
        let medical = MedicalIn { gamepad: false, party_count: party.len(), base_type: &base, can_use: &usable, character: &character, this: (this, sim.position(this).map_or([0.0; 3], |p| p.to_array())) };
        let can_take = |s: usize| party.get(s).is_some_and(|&id| menu_data::creature(&sim.runner, id).is_some_and(|c| (c.object.current_hit_points() as i32) >= 1));
        let click = cb::party_button(&mut self.prompt, &cb::ButtonIn { pressed: true, number, party_count: party.len(), leader, can_take: &can_take, medical: &medical });
        let mut lines = Vec::new();
        match click.clone() {
            cb::ButtonClick::Chose(_, effects) => lines.extend(self.apply_effects(sim, this, effects)),
            cb::ButtonClick::ChangeCharacter(slot) => lines.extend(self.party_switch(sim, Some(slot))),
            other => lines.push(format!("ui: party button {number}: {other:?}")),
        }
        (click, lines)
    }
}

/// Entry #132 / #155: applies an explicit player HUD dropdown `Effect::SetAiState(state)`
/// selection and latches `LOCAL_BOOL_AI_STYLE_OVERRIDE` (`159`) so explicit picks (including
/// Aggressive `9`) persist across save-loads, transitions, and frame-1 HUD updates.
fn apply_explicit_hud_ai_state(runner: &mut tsl_sim::script::Runner, creature: u32, state: u16) {
    if let Some(tsl_sim::area::Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&tsl_world::ObjectId(creature)))
    {
        c.data.stats.ai_state = state;
        tsl_sim::party_world::mark_explicit_ai_style_override(runner, creature);
    }
}

#[cfg(test)]
mod tests {
    use super::{apply_explicit_hud_ai_state, queue_tutorial};
    use crate::tutorial_window::{self as tw, Act, Table, TutorialWindow};
    use tsl_render::hud_callbacks::{self as cb, Effect};

    #[test]
    fn explicit_hud_set_ai_state_latches_override_and_survives_jedi_support_recheck() {
        use tsl_nwscript::commands::{globals, locals};
        use tsl_sim::party_world::{
            CLASS_JEDI_CONSULAR, LOCAL_BOOL_AI_STYLE_OVERRIDE, NPC_AISTYLE_JEDI_SUPPORT,
            NPC_AISTYLE_PARTY_AGGRO, NPC_KREIA, apply_default_jedi_support_ai_to_creature,
            ensure_default_jedi_support_ai,
        };

        let mut server = tsl_sim::server::Server::blank_for_test();
        let masks = tsl_walkmesh::MaterialMasks { walkable: 0, walk_check: 0, line_of_sight: 0, all: 0 };
        let walkmesh = tsl_walkmesh::Area::new(
            &tsl_formats::lyt::Layout::default(),
            tsl_walkmesh::SurfaceMaterials::from_masks(masks),
            |_| Ok(None),
        )
        .unwrap();
        let mut area = tsl_sim::area::Area::new(tsl_world::Area::new(tsl_world::ObjectId(1)), walkmesh);
        let kreia_id = 0x100u32;
        let mut kreia = tsl_world::Creature::new(tsl_world::ObjectId(kreia_id));
        kreia.object.tag = b"Kreia".to_vec();
        kreia.party_member = 1;
        kreia.stats.ai_state = NPC_AISTYLE_JEDI_SUPPORT;
        kreia.stats.abilities = [10, 16, 14, 16, 12, 12];
        kreia.stats.rules.class_count = 1;
        kreia.stats.rules.classes[0].class = CLASS_JEDI_CONSULAR;
        kreia.stats.rules.classes[0].level = 6;
        area.objects.insert(tsl_world::ObjectId(kreia_id), tsl_sim::area::Thing::Creature(Box::new(tsl_sim::area::Creature {
            data: kreia,
            pathfind: tsl_walkmesh::Walker::new(kreia_id, 0.4, 0.4, 1.8),
        })));
        area.list.push(tsl_world::ObjectId(kreia_id));
        server.area = Some(area);
        server.party.creatures = vec![kreia_id];
        server.party.npcs = vec![NPC_KREIA];
        let mut runner = tsl_sim::script::Runner::new(server, tsl_nwscript::nss::Definitions::parse("").unwrap());

        // Player clicks Aggressive (9) in HUD dropdown -> writes 9 + latches LocalBool 159 = 1.
        apply_explicit_hud_ai_state(&mut runner, kreia_id, NPC_AISTYLE_PARTY_AGGRO);
        assert_eq!(runner.creature_of(kreia_id).unwrap().data.stats.ai_state, NPC_AISTYLE_PARTY_AGGRO);
        let vars = runner.server.state(kreia_id).unwrap().locals;
        assert_ne!(locals::value(&vars, LOCAL_BOOL_AI_STYLE_OVERRIDE, globals::Kind::Boolean), 0);

        // Subsequent ensure_default_jedi_support_ai AND simulated save-load must preserve 9!
        assert!(!ensure_default_jedi_support_ai(&mut runner, kreia_id));
        assert_eq!(runner.creature_of(kreia_id).unwrap().data.stats.ai_state, NPC_AISTYLE_PARTY_AGGRO);
        let mut saved_clone = runner.creature_of(kreia_id).unwrap().data.clone();
        assert!(!apply_default_jedi_support_ai_to_creature(
            &mut saved_clone,
            Some(&vars),
            Some(NPC_KREIA),
            0,
            false
        ));
        assert_eq!(saved_clone.stats.ai_state, NPC_AISTYLE_PARTY_AGGRO);
    }

    #[test]
    fn the_huds_queued_tutorial_opens_the_box() {
        let Some(game) = tsl_render::steam_install() else { return };
        let save = std::path::Path::new("__REDEMPTION_TEST_SAVES__/201TEL");
        if !save.is_dir() {
            return;
        }
        let mut runner = crate::menu_data::runner_for_save(&game, save).expect("the save's simulation");
        let id = cb::ai_script_select(0x410, true, false).into_iter().find_map(|e| if let Effect::Tutorial(id) = e { Some(id) } else { None }).expect("the behaviour's tutorial");
        assert_eq!(id, 0x3d);
        let line = queue_tutorial(&mut runner, id);
        assert!(line.starts_with("ui: tutorial 0x3d asked by the HUD"), "{line}");
        let asked = tsl_sim::presentation::take_tutorials(&mut runner);
        assert_eq!(asked, [tsl_sim::presentation::TutorialAsked { number: 0x3d, dialog_state: 0 }]);
        let mut res = tsl_render::resources::Resources::new(&game, None, "").expect("the install's resources");
        let table = res.c2da("tutorial").expect("tutorial.2da");
        // C2DA::GetINTEntry's found flag: a cell that is not there answers the default and false.
        let pages: Vec<u32> = (0..8)
            .map_while(|n| match table.int_entry(0x3d, format!("Message_PC{n}").as_bytes()) {
                (Some(s), true) => Some(s as u32),
                _ => None,
            })
            .collect();
        assert!(!pages.is_empty(), "row 0x3d has a Message_PC0");
        let mut w = TutorialWindow::default();
        let (taken, _) = w.ask(asked[0].number, [tw::INVALID, tw::INVALID, 0], true, &[], asked[0].dialog_state, &Table(&table));
        assert!(taken);
        assert!(!w.up, "nothing is shown before the next frame");
        let mut bits = Vec::new();
        let acts = w.frame(true, &mut bits, false);
        assert_eq!(acts[..2], [Act::Add, Act::Pause(true)]);
        assert!(tw::seen(&bits, 0x3d));
        for (i, &page) in pages.iter().enumerate() {
            let last = i + 1 == pages.len();
            assert_eq!((w.text, w.ok_text), (page, if last { crate::gui_tutorial::OK } else { crate::gui_tutorial::CONTINUE }), "page {i}");
            let acts = w.input_in(0x27, &Table(&table), &tw::Client { paused: true });
            if last {
                assert!(acts.contains(&Act::Remove) && acts.contains(&Act::Pause(false)), "{acts:?}");
            } else {
                assert!(acts.contains(&Act::Refresh), "{acts:?}");
            }
        }
        assert!(!w.up);
    }
}
