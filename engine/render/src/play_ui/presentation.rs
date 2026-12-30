//! The script requests redemption shows beyond the store, the container and the movies: ShowTutorialWindow's box
//! DisplayMessageBox's and DisplayDatapad's boxes (script_box.rs). Each is
//! put on the screen with the game's own panel, text, button and icon, and each request prints one line with what was
//! done with it and why. The boxes' pauses are the game's one pause, asked for and carried out as the client does it

use std::rc::Rc;

use tsl_gui::world::Mem;
use tsl_nwscript::commands::presentation::Request;
use winit::keyboard::KeyCode;

use super::PlayUi;
use crate::pause_by_combat::{self as client_pause, PauseRequests};
use crate::gui;
use crate::gui_dialog::{self, StandaloneTokens};
use crate::gui_menu;
use crate::script_box::{self, ScriptBox, Which};
use crate::tutorial_window::{self, Act, Table, TutorialWindow};

/// The client's objects as a tutorial box's callback finds them (CClientExoApp::GetCreatureByGameObjectID, the placeable's
/// and the door's lookups): the simulation's, which the client mirrors.
struct SimBoxWorld<'a> {
    sim: &'a crate::playsim::PlaySim,
    paused: bool,
}

impl crate::gui_tutorial::BoxWorld for SimBoxWorld<'_> {
    fn paused_by_combat(&self) -> u32 {
        u32::from(self.paused)
    }
    fn creature(&self, id: u32) -> bool {
        id != tutorial_window::INVALID && self.sim.runner.creature_of(id).is_some()
    }
    fn placeable(&self, id: u32) -> bool {
        matches!(self.sim.runner.thing(id), Some(tsl_sim::Thing::Placeable(_)))
    }
    fn door(&self, id: u32) -> bool {
        matches!(self.sim.runner.thing(id), Some(tsl_sim::Thing::Door(_)))
    }
}

/// The three boxes, by the in-game GUI's member.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    /// CSWGuiTutorialBox.
    Tutorial,
    /// the message box.
    Message,
    /// the datapad box.
    Datapad,
}

impl Slot {
    fn name(self) -> &'static str {
        match self {
            Slot::Tutorial => "tutorial window",
            Slot::Message => "message box",
            Slot::Datapad => "datapad",
        }
    }

    fn pause_kind(self, on: bool) -> u8 {
        match self {
            Slot::Tutorial => 2,
            _ if on => 0xc,
            _ => 0,
        }
    }
}

/// What the script requests left on the screen.
pub struct Shown {
    /// CGuiInGame state.
    pub tutorial: TutorialWindow,
    message: ScriptBox,
    datapad: ScriptBox,
    /// The panels in the GUI manager (panel, OK, Cancel) by box, in the order they were added.
    panels: Vec<(Slot, (u32, u32, u32))>,
    pub pause: PauseRequests,
    /// GetPausedByCombat: the server's pause state 2, the game's one pause: the window's (or the drive's)
    /// `paused` given each frame, flipped by the toggles made here that the owner has not taken yet.
    pub(super) game_paused: bool,
    /// The viewer's other stand-still (the window's focus pause): no game pause, the scene stands still for it all the same.
    other_paused: bool,
    /// The toggles (TogglePauseRequest) made since the owner last took them.
    untaken: u32,
    /// The dialog state of the script call being handled (DisplayMessageBox and DisplayDatapad call
    /// SetPausedByCombat inside the handler, on the server's frame); None: a box's own call, which reads it now.
    call_state: Option<u32>,
    tutorial_table: Option<Option<Rc<tsl_world::c2da::C2da>>>,
    /// The seen bits when the simulation has no party table (a module started without a save's).
    own_bits: Vec<u8>,
    /// EnableRendering's calls since the last frame (object, hidden), carried out on the scene in their order.
    render_calls: Vec<(u32, bool)>,
    /// The scene instances whose render byte this cleared, by object (the model's parts, the items' models).
    unrendered: std::collections::BTreeMap<u32, Vec<usize>>,
    /// PlayOverlayAnimation's calls waiting for the scene (creature, server animation number).
    overlays: Vec<(u32, u16)>,
    /// Optional literal custom text override for clean-room modal message boxes (e.g., Malachor V aftermath).
    custom_message_text: Option<Vec<u8>>,
    /// The client's GUI clock while the game is paused, in microseconds, and
    /// the whole milliseconds the fade last read of it.
    client_us: u64,
    client_ms: u64,
}

impl Default for Shown {
    fn default() -> Shown {
        Shown {
            tutorial: TutorialWindow::default(),
            message: ScriptBox::new(Which::Message),
            datapad: ScriptBox::new(Which::Datapad),
            panels: Vec::new(),
            pause: PauseRequests::default(),
            game_paused: false,
            other_paused: false,
            untaken: 0,
            call_state: None,
            tutorial_table: None,
            own_bits: Vec::new(),
            render_calls: Vec::new(),
            unrendered: Default::default(),
            overlays: Vec::new(),
            custom_message_text: None,
            client_us: 0,
            client_ms: 0,
        }
    }
}

impl Shown {
    pub fn captures(&self) -> bool {
        !self.panels.is_empty()
    }

    /// The owner's pause for this frame (the window's `paused` and its focus pause, or the drive's): the game's pause
    /// is the owner's flipped by the toggles it has not taken yet.
    pub fn pause_state(&mut self, game: bool, other: bool) {
        self.game_paused = game != (self.untaken % 2 == 1);
        self.other_paused = other;
    }

    /// The toggles made since the last call, as one flip or none (the owner flips its own pause with it).
    pub fn take_toggle(&mut self) -> bool {
        let flip = self.untaken % 2 == 1;
        self.untaken = 0;
        flip
    }

    /// The panels to draw over the rest, in the order they were added.
    pub fn panels(&self) -> Vec<u32> {
        self.panels.iter().map(|p| p.1.0).collect()
    }
}

/// : the GUI manager hands Escape's 0xdf to a panel as back (0x28).
fn manager_event(event: u32) -> u32 {
    if event == gui_menu::EV_ESCAPE { gui_menu::EV_BACK } else { event }
}

impl PlayUi {
    fn tutorial_table(&mut self) -> Option<Rc<tsl_world::c2da::C2da>> {
        if self.shown.tutorial_table.is_none() {
            if self.cam_res.is_none() {
                self.cam_res = tsl_render::resources::Resources::new(&self.game, None, tsl_render::resources::DEFAULT_TEXTURE_PACK).ok();
            }
            let table = self.cam_res.as_mut().and_then(|r| r.c2da("tutorial"));
            if table.is_none() {
                println!("ui: tutorial window: tutorial.2da is not readable; no tutorial window can be shown");
            }
            self.shown.tutorial_table = Some(table);
        }
        self.shown.tutorial_table.clone().flatten()
    }

    /// CClientOptions bit 1 (swkotor2.ini's [Game Options] Tutorial Popups, the options screen's toggle).
    fn tutorial_option(&self) -> bool {
        self.menu.options.feedback_bit(crate::client_options::feedback::TUTORIAL_POPUPS)
    }

    /// The in-game GUI's : kept in the party table the save writes it from (PT_TUT_WND_SHOWN).
    fn tutorial_bits(&mut self) -> &mut Vec<u8> {
        match self.sim.runner.server.party.table.as_mut() {
            Some(t) => &mut t.tutorials_shown,
            None => &mut self.shown.own_bits,
        }
    }

    /// from a menu screen (the map's OnPanelAdded asks for 0xd): as the script's
    /// ShowTutorialWindow calls reach it, with the screen's three ids, with the dialog state as it stands.
    pub(super) fn ask_tutorial(&mut self, id: u8, args: [u32; 3]) {
        let Some(table) = self.tutorial_table() else {
            println!("ui: tutorial window: : not shown: tutorial.2da is not readable");
            return;
        };
        let option = self.tutorial_option();
        let bits = self.tutorial_bits().clone();
        let state = self.sim.runner.server.dialogue.gui_state;
        let (_, acts) = self.shown.tutorial.ask(i32::from(id), args, option, &bits, state, &Table(&table));
        self.box_acts(Slot::Tutorial, acts);
    }

    /// CClientExoAppInternal::SetPausedByCombat with the dialog state `dialog_state` and the game's
    /// pause: one line with what became of it; world audio pause transitions are synced in a single balanced LIFO
    /// layer by `PlayUi::frame` so `SoundSystem::pause` never leaks stacked entries across pause/menu transitions.
    pub(super) fn set_paused_by_combat(&mut self, on: bool, kind: u8, fourth: u32, dialog_state: u32, who: &str) {
        // If a modal closes before its own opening pause request has been applied on the next
        // client frame, cancel the stale pending pause so the game cannot silently freeze with
        // no modal or pause banner visible.
        if !on && self.shown.pause.pending() && self.shown.pause.fields.asked != 0 && !self.shown.game_paused {
            self.shown.pause.fields.flags_37c &= !4;
            println!("ui: pause: {who}: cancelled stale pending pause request before next frame");
            return;
        }
        let (asked, _sound) = self.shown.pause.ask(on, kind, fourth, dialog_state, self.shown.game_paused);
        println!("ui: pause: {who}: {}", client_pause::asked_line(on, kind, fourth, dialog_state, asked));
    }

    /// The client frame's pause block: a pending request toggles the game's pause unless
    /// the area has a transition pending. True when it toggled.
    fn client_pause_block(&mut self) -> bool {
        let transition = self.sim.runner.server.area.as_ref().is_some_and(|a| a.header.trans_pending != 0);
        let Some(done) = self.shown.pause.frame(self.shown.game_paused, transition) else { return false };
        if done.toggled {
            self.shown.game_paused = done.paused;
            self.shown.untaken += 1;
        }
        let why = if done.transition {
            "not toggled: the area has a transition pending".to_string()
        } else if done.toggled {
            format!("TogglePauseRequest: the game {}", if done.paused { "paused" } else { "goes on" })
        } else {
            format!("nothing to toggle: the game is {} already", if done.paused { "paused" } else { "running" })
        };
        let panel = if client_pause::shows_pause_panel(done.kind) && done.paused { "the pause panel shown" } else { "no pause panel" };
        println!("ui: pause: the client frame's request (kind {:#x}): {why}; {panel}", done.kind);
        done.toggled
    }

    /// Opens an authentic KOTOR II modal message box with custom literal text (used after reliving
    /// the Malachor V Force Echo back on the Ebon Hawk).
    pub(super) fn show_custom_message_box(&mut self, text: &str) {
        self.shown.custom_message_text = Some(text.as_bytes().to_vec());
        let acts = self.shown.message.show_message(0, "");
        self.shown.call_state = Some(0);
        self.box_acts(Slot::Message, acts);
        self.shown.call_state = None;
    }

    /// A request the boxes take (the message box and the datapad), EnableRendering's, PlayOverlayAnimation's and
    /// PauseGame's: true when it was one of theirs. `dialog_state` is the in-game GUI's when the script made it.
    pub(super) fn presentation_request(&mut self, request: &Request, dialog_state: u32) -> bool {
        match request {
            Request::MessageBox { strref, icon } => {
                println!("ui: message box: DisplayMessageBox({strref}, {icon:?}), the dialog state {dialog_state} at the call");
                let acts = self.shown.message.show_message(*strref, icon);
                self.shown.call_state = Some(dialog_state);
                self.box_acts(Slot::Message, acts);
                self.shown.call_state = None;
                true
            }
            Request::Datapad { placeable } => {
                // The item's, DescIdentified: CExoLocString::GetString(0, 0) (its string for language 0, else the
                // talk table's text of its strref).
                let item = tsl_sim::host::find_item(&self.sim.runner.server, *placeable).map(|i| i.desc_identified.clone());
                let Some(loc) = item else {
                    println!("ui: datapad: DisplayDatapad({placeable:#x}): not shown: no item with that id here");
                    return true;
                };
                let text = loc.strings.iter().find(|(k, _)| *k == 0).map(|(_, t)| t.clone()).unwrap_or_else(|| self.world.host.talk(loc.strref));
                let text = self.parsed_text(&text);
                println!("ui: datapad: DisplayDatapad({placeable:#x}): its local boolean 94 set, the item's DescIdentified shown; the dialog state {dialog_state} at the call");
                let acts = self.shown.datapad.show_datapad(text);
                self.shown.call_state = Some(dialog_state);
                self.box_acts(Slot::Datapad, acts);
                self.shown.call_state = None;
                true
            }
            Request::OverlayAnimation { creature, animation } => {
                self.shown.overlays.push((*creature, *animation));
                true
            }
            Request::Rendering { object, hidden } => {
                self.shown.render_calls.push((*object, *hidden));
                true
            }
            Request::Music { .. } | Request::Ambient { .. } | Request::MusicVolume { .. } => {
                self.area_sound_request(request);
                true
            }
            Request::Paused { paused } => {
                // PauseGame: CClientExoApp::SetPausedByCombat(paused, 0, 0).
                self.set_paused_by_combat(*paused != 0, 0, 0, dialog_state, &format!("PauseGame({paused})"));
                true
            }
            Request::RevealWholeMap => {
                // RevealMap(point, -1) (e.g., Peragus "Download Area Schematics" terminals):
                // clear fog of war across the entire area map and persist into `server.area_map`.
                self.hud_state.map_mut().explore_all();
                self.sync_area_map_to_server();
                println!("ui: map: RevealMap(-1) cleared fog of war for the whole area");
                true
            }
            Request::RevealMapPoint { point, radius } => {
                self.hud_state.map_mut().set_world_point_explored(point[0], point[1], *radius);
                self.sync_area_map_to_server();
                println!("ui: map: RevealMap({:.2},{:.2}, r={radius}) revealed map cells", point[0], point[1]);
                true
            }
            Request::EndGame { flag, .. } => {
                // Persist campaign completion (GBL_GAME_COMPLETE & swkotor2.ini GameCompleted) and
                // queue the Endgame Credits roll once any queued ending movies finish playing.
                let movies = &mut self.sim.runner.server.movies;
                if movies.game_complete == 0 {
                    movies.game_complete = 1;
                }
                let completed = movies.game_complete;
                self.sim.runner.server.globals.set(
                    b"GBL_GAME_COMPLETE",
                    tsl_nwscript::commands::globals::Kind::Number,
                    i32::from(completed),
                );
                if self.options.game_completed < completed {
                    self.options.game_completed = completed;
                }
                if self.menu.options.game_completed < completed {
                    self.menu.options.game_completed = completed;
                }
                self.menu.save_options();
                self.end_game_queued = Some(true);
                println!("ui: endgame: EndGame({flag}) queued Credits -> MainMenu (GameCompleted={completed})");
                true
            }
            Request::CreditSequence { .. } => {
                self.end_game_queued = Some(false);
                println!("ui: credits: StartCreditSequence queued Credits overlay");
                true
            }
            _ => false,
        }
    }

    pub(super) fn poll_presentation(&mut self, paused: bool) -> bool {
        let toggled = self.client_pause_block();
        let paused = if toggled { self.shown.game_paused || self.shown.other_paused } else { paused || self.shown.game_paused };
        // The play-sound action's 9/7 messages: the client's chat handler's minor 7 plays the
        // name as a resref: with a client object for the speaker Play3DOneShotSound(res, its position, 0.0, group 10, 0
        // 0, 0.0, 0.0), without one PlayOneShotSound(res, 10, 0, 0, 0.0, 0.0).
        for (id, sound) in tsl_sim::presentation::take_sounds(&mut self.sim.runner) {
            let name = String::from_utf8_lossy(&sound).into_owned();
            let at = self.sim.position(id);
            if tsl_render::sound_calls::enabled() {
                match at {
                    Some(p) => {
                        tsl_render::sound_calls::push(tsl_render::sound_calls::Call::OneShot { sound: name.clone(), at: p.to_array(), group: 10, pitch: 0.0 });
                        println!("ui: sound: PlaySound \"{name}\" from {id:#x} played (9/7: Play3DOneShotSound at it, group 10)");
                    }
                    None => {
                        tsl_render::sound_calls::push(tsl_render::sound_calls::Call::OneShot2d { sound: name.clone(), group: 10, volume: 0 });
                        println!("ui: sound: PlaySound \"{name}\" from {id:#x} played without a position (9/7: no client object for it, PlayOneShotSound(res, 10,..) )");
                    }
                }
            } else {
                println!("ui: sound: PlaySound \"{name}\" from {id:#x}: the viewer's sound is off (no --sound), not played");
            }
        }
        // The sound objects' setters' traffic to the client (SoundObjectPlay, Stop, FadeAndStop): the 0x17 frames for
        // the client's handler and the in-process fade, played by sound.rs.
        for t in tsl_sim::presentation::take_sound_traffic(&mut self.sim.runner) {
            use tsl_render::sound_calls::{Call, enabled, push};
            use tsl_sim::presentation::SoundTraffic;
            let line = match &t {
                SoundTraffic::Frame(f) => format!("the frame {:#x}/{} ({} bytes)", f.get(1).copied().unwrap_or(0), f.get(2).copied().unwrap_or(0), f.len()),
                other => format!("{other:?}"),
            };
            if !enabled() {
                println!("ui: sound: a sound object's {line}: the viewer's sound is off (no --sound), not played");
                continue;
            }
            match t {
                SoundTraffic::Frame(f) => push(Call::SoundMessage(f)),
                SoundTraffic::FadeAndStop { sound, argument } => push(Call::SoundFadeAndStop { object: sound, argument }),
                other => println!("ui: sound: a sound object's {other:?}: the client's setter has no model in tsl-audio yet: not applied"),
            }
        }
        // The client's own asks, with the dialog state now.
        for (kind, who) in std::mem::take(&mut self.input.tutorials) {
            let Some(table) = self.tutorial_table() else {
                println!("ui: tutorial window: {kind:#x} asked by {who}: not shown: tutorial.2da is not readable");
                continue;
            };
            let option = self.tutorial_option();
            let bits = self.tutorial_bits().clone();
            let state = self.sim.runner.server.dialogue.gui_state;
            println!("ui: tutorial window: {kind:#x} asked by {who}");
            let (_, acts) = self.shown.tutorial.ask(i32::from(kind), [tutorial_window::INVALID, tutorial_window::INVALID, 0], option, &bits, state, &Table(&table));
            self.box_acts(Slot::Tutorial, acts);
        }
        // The client's own asks with their objects (a screen's on its panel added, a flow's that sends only when the
        // window does not take it: tutorial_window.rs `queue_ask`), with the dialog state now.
        for (row, ids, who) in tutorial_window::take_asks() {
            let Some(table) = self.tutorial_table() else {
                println!("ui: tutorial window: {row:#x} asked by {who}: not shown: tutorial.2da is not readable");
                continue;
            };
            let option = self.tutorial_option();
            let bits = self.tutorial_bits().clone();
            let state = self.sim.runner.server.dialogue.gui_state;
            println!("ui: tutorial window: {row:#x} asked by {who} with {:#x}, {:#x}, {:#x}", ids[0], ids[1], ids[2]);
            let (_, acts) = self.shown.tutorial.ask(i32::from(row), ids, option, &bits, state, &Table(&table));
            self.box_acts(Slot::Tutorial, acts);
        }
        let asked = tsl_sim::presentation::take_tutorials(&mut self.sim.runner);
        if !asked.is_empty() {
            let table = self.tutorial_table();
            for call in asked {
                let Some(table) = table.as_ref() else {
                    println!("ui: tutorial window: ShowTutorialWindow({}): not shown: tutorial.2da is not readable", call.number);
                    continue;
                };
                let option = self.tutorial_option();
                let bits = self.tutorial_bits().clone();
                let (_, acts) = self.shown.tutorial.ask(call.number, [tutorial_window::INVALID, tutorial_window::INVALID, 0], option, &bits, call.dialog_state, &Table(table));
                self.box_acts(Slot::Tutorial, acts);
            }
        }
        if self.shown.tutorial.pending != 0xff {
            let option = self.tutorial_option();
            let mut bits = std::mem::take(self.tutorial_bits());
            // reads GetPausedByCombat: the game's pause, not the viewer's focus pause.
            let acts = self.shown.tutorial.frame(option, &mut bits, self.shown.game_paused);
            *self.tutorial_bits() = bits;
            self.box_acts(Slot::Tutorial, acts);
        }
        // What would answer the client's flows until the next frame (play_input.rs `tutorial_gate`).
        let gate = tutorial_window::Gate { option: self.tutorial_option(), bits: self.tutorial_bits().clone(), dialog_state: self.sim.runner.server.dialogue.gui_state, table: self.tutorial_table() };
        self.input.tutorial_gate = gate;
        paused
    }

    /// A script's call on the area's music or ambience, or SetMusicVolume: handed to the viewer's sound (sound.rs runs the
    /// server's CSWSAmbientSound setter and the client's 0x28 handler), one line each.
    fn area_sound_request(&mut self, request: &Request) {
        use tsl_nwscript::commands::presentation::{AmbientOp, MusicOp};
        use tsl_render::sound_calls::{AreaCall, Call};
        let call = match request {
            Request::Music { op, .. } => Call::Area(match *op {
                MusicOp::BackgroundPlaying(on) => AreaCall::Music(on),
                MusicOp::BackgroundDelay(ms) => AreaCall::MusicDelay(ms),
                MusicOp::BackgroundDay(row, b) => AreaCall::MusicDay(row, b),
                MusicOp::BackgroundNight(row, b) => AreaCall::MusicNight(row, b),
                MusicOp::BattlePlaying(on) => AreaCall::Battle(on),
                MusicOp::BattleChange(row) => AreaCall::BattleTrack(row),
            }),
            Request::Ambient { op, .. } => Call::Area(match *op {
                AmbientOp::Playing(on) => AreaCall::Ambience(on),
                AmbientOp::ChangeDay(row) => AreaCall::AmbienceDay(row),
                AmbientOp::ChangeNight(row) => AreaCall::AmbienceNight(row),
                AmbientOp::DayVolume(v) => AreaCall::AmbienceDayVolume(v),
                AmbientOp::NightVolume(v) => AreaCall::AmbienceNightVolume(v),
            }),
            Request::MusicVolume { volume } => Call::MusicVolume(*volume),
            _ => return,
        };
        if tsl_render::sound_calls::enabled() {
            println!("ui: sound: {request:?}: to the area's sound ({call:?})");
            tsl_render::sound_calls::push(call);
        } else {
            println!("ui: sound: {request:?}: the viewer's sound is off (no --sound), not played");
        }
    }

    /// CTlkTable::ParseStr on a text (the tokens substituted).
    pub(super) fn parsed_text(&self, text: &[u8]) -> Vec<u8> {
        let host = &self.world.host;
        let talk = |s: u32| host.talk(s);
        let mut tokens = StandaloneTokens { player: &self.player, table: &self.tokens, tlk: &talk };
        gui_dialog::substitute(text, &mut tokens)
    }

    /// Displays a modal vanilla message box by TLK strref (e.g. game-over no-last-save 0xa5fb, R2-39b).
    pub(super) fn show_message_strref(&mut self, strref: u32) {
        let dialog_state = self.sim.runner.server.dialogue.gui_state;
        let acts = self.shown.message.show_message(strref as i32, "");
        self.shown.call_state = Some(dialog_state);
        self.box_acts(Slot::Message, acts);
        self.shown.call_state = None;
    }

    fn box_acts(&mut self, slot: Slot, acts: Vec<Act>) {
        for act in acts {
            match act {
                Act::Note(line) => {
                    let line = line.trim_start_matches("tutorial window: ");
                    println!("ui: {}: {line}", slot.name());
                }
                Act::Add | Act::Refresh => {
                    if let Err(e) = self.build_box(slot) {
                        println!("ui: {}: the box could not be built: {e}", slot.name());
                    }
                }
                Act::Remove => {
                    if let Some(i) = self.shown.panels.iter().position(|p| p.0 == slot) {
                        let (_, (panel, _, _)) = self.shown.panels.remove(i);
                        let m = self.world.manager;
                        if let Err(e) = self.world.tcall(gui_menu::F_REMOVE_PANEL, m, &[panel]) {
                            println!("ui: {}: RemovePanel: {e}", slot.name());
                        }
                        self.world.reset_scratch();
                        println!("ui: {}: closed (the panel taken off)", slot.name());
                    }
                }
                Act::Pause(on) => {
                    // The script's call reads the dialog state of its own frame; a box's own call reads it now.
                    let state = self.shown.call_state.unwrap_or(self.sim.runner.server.dialogue.gui_state);
                    let by = match (slot, on) {
                        (Slot::Tutorial, true) => "the tutorial box added",
                        (Slot::Tutorial, false) => "the tutorial box's callback",
                        (Slot::Message, true) => "DisplayMessageBox",
                        (Slot::Message, false) => "the message box taken off",
                        (Slot::Datapad, true) => "DisplayDatapad",
                        (Slot::Datapad, false) => "the datapad answered",
                    };
                    self.set_paused_by_combat(on, slot.pause_kind(on), 0, state, by);
                }
                Act::Sound(row) => crate::gui_hud::play_gui_sound(&mut self.world, row),
                Act::Callback(a) => {
                    for line in self.input.tutorial_callback(&mut self.sim, a) {
                        println!("{line}");
                    }
                }
            }
        }
    }

    fn build_box(&mut self, slot: Slot) -> Result<(), String> {
        let m = self.world.manager;
        let mut kept_place = None;
        if let Some(i) = self.shown.panels.iter().position(|p| p.0 == slot) {
            let (_, (old, _, _)) = self.shown.panels.remove(i);
            self.world.tcall(gui_menu::F_REMOVE_PANEL, m, &[old]).map_err(super::stop)?;
            self.world.reset_scratch();
            kept_place = Some(i);
        }
        let (built, sound, line) = match slot {
            Slot::Tutorial => {
                let t = &self.shown.tutorial;
                let (text_ref, ok_ref) = (t.text, t.ok_text);
                let icon = t.icon.clone().filter(|_| t.mbox.shown().icon);
                let text = self.parsed_text(&self.world.host.talk(text_ref));
                let ok = self.world.host.talk(ok_ref);
                let built = crate::gui_chargen::build_message_box_full(&mut self.world, &text, false, Some(&ok), None, Some(tutorial_window::BASE_FONT), icon.as_deref().map(str::as_bytes)).map_err(super::stop)?;
                let line = format!("up: \"{}\" [{}]{}", String::from_utf8_lossy(&text), String::from_utf8_lossy(&ok), icon.map(|i| format!(" icon {i}")).unwrap_or_default());
                println!("ui: tutorial {:#x} shown: {}", self.shown.tutorial.tbox.kind(), String::from_utf8_lossy(&text));
                (built, 1, line)
            }
            Slot::Message => {
                let b = &self.shown.message;
                let icon = (b.mbox.shown().icon && !b.icon.is_empty()).then(|| b.icon.clone());
                let text = if let Some(custom) = self.shown.custom_message_text.take() {
                    custom
                } else {
                    self.parsed_text(&self.world.host.talk(b.strref.unwrap_or(u32::MAX)))
                };
                let built = crate::gui_chargen::build_message_box_full(&mut self.world, &text, false, None, None, None, icon.as_deref().map(str::as_bytes)).map_err(super::stop)?;
                let line = format!("up: \"{}\"{}", String::from_utf8_lossy(&text), icon.map(|i| format!(" icon {i}")).unwrap_or_default());
                (built, 0, line)
            }
            Slot::Datapad => {
                let text = self.shown.datapad.text.clone();
                let built = crate::gui_chargen::build_datapad_box_with(&mut self.world, &text, false, Some((script_box::DATAPAD_ALIGNMENT, script_box::DATAPAD_FONT))).map_err(super::stop)?;
                (built, 1, format!("up: \"{}\"", String::from_utf8_lossy(&text)))
            }
        };
        self.world.tcall(gui_menu::F_ADD_PANEL, m, &[built.0, 1, sound]).map_err(super::stop)?;
        self.world.reset_scratch();
        if slot == Slot::Datapad {
            crate::gui_chargen::datapad_added(&mut self.world, built.0).map_err(super::stop)?;
        }
        match kept_place {
            Some(i) => self.shown.panels.insert(i, (slot, built)),
            None => self.shown.panels.push((slot, built)),
        }
        println!("ui: {}: {line}", slot.name());
        Ok(())
    }

    /// The box the keys go to: the last one added, the top of the modal stack.
    fn front_box(&self) -> Option<Slot> {
        self.shown.panels.last().map(|p| p.0)
    }

    fn box_event(&mut self, slot: Slot, event: u32) {
        let event = manager_event(event);
        let acts = match slot {
            Slot::Tutorial => {
                let Some(table) = self.tutorial_table() else { return };
                let paused = self.shown.game_paused;
                // The callback looks its ids up among the client's objects (GetCreatureByGameObjectID and the rest).
                let world = SimBoxWorld { sim: &self.sim, paused };
                self.shown.tutorial.input_in(event, &Table(&table), &world)
            }
            Slot::Message => self.shown.message.input(event),
            Slot::Datapad => self.shown.datapad.input(event),
        };
        self.box_acts(slot, acts);
    }

    /// A key while a script's box is up: its input event (gui_menu's map) through the GUI manager to the top modal box
    /// . The input class is the GUI's (2), so the play's keys are not read.
    pub(super) fn presentation_key(&mut self, key: KeyCode) {
        let Some(slot) = self.front_box() else { return };
        match gui_menu::menu_event(key) {
            Some(event) => self.box_event(slot, event),
            None => println!("ui: {}: key {key:?} has no input event of the box (Enter, Escape or a click on its button answer it; the input class is the GUI's, so the play's keys are not read)", slot.name()),
        }
    }

    /// A click while a script's box is up: the control under the mouse (the modal box's: the manager's mouse reaches no
    /// other) gets the button (its LMouseDown / LMouseUp); a release on a box's OK button is its 0x27 event, which
    /// hands the box as 0x1f6. A click off its controls is the scene's, which the GUI's input class does
    /// not read.
    pub(super) fn presentation_click(&mut self, down: bool) {
        let m = self.world.manager;
        let hover = self.world.r32(m + tsl_gui::obj::manager::HOVER).unwrap_or(0);
        if hover == 0 {
            if !down {
                println!("ui: a script's box is up: a click off its button does nothing (the box is modal and the input class the GUI's)");
            }
            return;
        }
        let slot = if down { gui::V_LMOUSE_DOWN } else { gui::V_LMOUSE_UP };
        let _ = self.world.vcall(hover, slot, &[]);
        self.world.reset_scratch();
        if down {
            return;
        }
        let ok_of = self.shown.panels.iter().find(|p| p.1.1 == hover).map(|p| p.0);
        match ok_of {
            Some(s) => self.box_event(s, tsl_render::message_box::EV_OK_BUTTON),
            None => println!("ui: a script's box is up: a click on {hover:#x}, not its OK button, does nothing"),
        }
    }

    pub(super) fn fades_while_paused(&mut self, dt: f32) {
        self.shown.client_us += (f64::from(dt.max(0.0)) * 1e6) as u64;
        let ms = self.shown.client_us / 1000;
        let step = ((ms - self.shown.client_ms) as f64 / 1000.0) as f32;
        self.shown.client_ms = ms;
        let c = &mut self.sim.runner.server.cutscene;
        let moving = (c.fade_panel && !c.fade.is_done()) || (c.dialog_fade_panel && !c.dialog_fade.is_done());
        if c.fade_panel {
            c.fade.advance(step);
        }
        if c.dialog_fade_panel {
            c.dialog_fade.advance(dt);
        }
        if moving && std::env::var_os("TSL_FADE_TRACE").is_some() {
            println!("ui: fade while paused: alpha {:.3} timer {:.3}", c.fade.alpha, c.fade.elapsed);
        }
    }

    /// The parts EnableRendering's calls reach on an object's client object: the anim base's model
    /// parts 0xff (the body: the object's instance) and 0xfe (the head on its headhook), and for a creature the 0xff
    /// part of the items in slots 0x10, 0x20 and 1 (the models of the items it wields on its hands and wears on its
    /// head: the Item instances attached to the body or the head). A visual effect's model on it is no part of these.
    fn render_parts(&self, scene: &tsl_render::scene::Scene, id: u32, root: usize) -> Vec<usize> {
        let mut parts = vec![root];
        let head = scene.head_of(root);
        parts.extend(head);
        if self.sim.runner.creature_of(id).is_some() {
            for (i, inst) in scene.instances.iter().enumerate() {
                if inst.placed.kind == tsl_render::area::ObjectKind::Item && inst.attach.is_some_and(|(b, _)| b == root || Some(b) == head) {
                    parts.push(i);
                }
            }
        }
        parts
    }

    pub(super) fn rendering_frame(&mut self, scene: &mut tsl_render::scene::Scene) {
        // The trap triggers a door or placeable deleted with SetFadeOutTime(1): the trigger's 'D' BYTE 1. The
        // messages client gets the record itself (client_doors.rs `trigger_delete`); the default client, which has no
        // client trigger, is handed the delete here (trap_fx.rs: the explosion's sound).
        for d in tsl_sim::presentation::take_trap_triggers_deleted(&mut self.sim.runner) {
            if self.sim.client.is_some() {
                println!("ui: trap: trigger {:#x} deleted with SetFadeOutTime({}): its 'D' record carries it to the messages client", d.trigger, d.mode);
            } else if d.mode == 1 {
                scene.trap_explodes(d.trigger, d.trap_type, d.position);
            } else if d.mode == 2 {
                scene.trap_disarmed(d.trigger);
            } else {
                scene.trap_model_delete(d.trigger);
            }
        }
        // PlayOverlayAnimation: the client creature's overlay layer.
        for (creature, id) in std::mem::take(&mut self.shown.overlays) {
            let name = scene.animations.as_deref().and_then(|t| {
                let set = self.sim.instance_of_object(creature).and_then(|i| scene.instances.get(i)).and_then(|inst| inst.client.as_ref()).map(|c| c.anim.set)?;
                tsl_render::client_anim::animation_name(t, id, &set)
            });
            match self.sim.instance_of_object(creature).map(|i| scene.client_script_overlay(i, id)) {
                Some(Some(())) => println!("ui: overlay animation: PlayOverlayAnimation on {creature:#x}: {id:#x} ({}) on its overlay layer (SetOverlayAnimation)", name.unwrap_or_default()),
                Some(None) => println!("ui: overlay animation: PlayOverlayAnimation on {creature:#x} ({id:#x}) not played: its scene instance has no client creature"),
                None => println!("ui: overlay animation: PlayOverlayAnimation on {creature:#x} ({id:#x}) not played: the scene has no instance of it (GetClientCreature answered nothing)"),
            }
        }
        for (id, hidden) in std::mem::take(&mut self.shown.render_calls) {
            let Some(root) = self.sim.instance_of_object(id) else {
                println!(
                    "ui: rendering: EnableRendering({id:#x}, {}): the scene has no instance of it (GetClientObject answered nothing): no part {}",
                    u32::from(!hidden),
                    if hidden { "hidden now; a creature's model loaded later is (CSWCCreature::LoadModel)" } else { "to show" }
                );
                if hidden {
                    self.shown.unrendered.insert(id, Vec::new());
                } else {
                    self.shown.unrendered.remove(&id);
                }
                continue;
            };
            let parts = self.render_parts(scene, id, root);
            for &i in &parts {
                if let Some(inst) = scene.instances.get_mut(i) {
                    inst.unrendered = hidden;
                }
            }
            if hidden {
                self.shown.unrendered.insert(id, parts.clone());
            } else {
                self.shown.unrendered.remove(&id);
            }
            println!("ui: rendering: EnableRendering({id:#x}, {}): ({}) on its parts, scene instances {parts:?}", u32::from(!hidden), u32::from(!hidden));
        }
        // A hidden creature's parts made since its call was carried out and its items no longer
        // held: the creatures whose the server has set and whose call the client has carried out.
        let server = &self.sim.runner.server.presentation.hidden;
        let hidden: Vec<u32> = self.shown.unrendered.keys().copied().filter(|id| server.contains(id) && self.sim.runner.creature_of(*id).is_some()).collect();
        for id in hidden {
            let Some(root) = self.sim.instance_of_object(id) else { continue };
            let parts = self.render_parts(scene, id, root);
            let before = self.shown.unrendered.get(&id).cloned().unwrap_or_default();
            if before == parts {
                continue;
            }
            for &i in before.iter().filter(|i| !parts.contains(i)) {
                if let Some(inst) = scene.instances.get_mut(i) {
                    inst.unrendered = false;
                }
            }
            let added: Vec<usize> = parts.iter().copied().filter(|i| !before.contains(i)).collect();
            for &i in &added {
                if let Some(inst) = scene.instances.get_mut(i) {
                    inst.unrendered = true;
                }
            }
            println!("ui: rendering: creature {id:#x} has set: its parts made since take it {added:?}; scene instances now {parts:?}");
            self.shown.unrendered.insert(id, parts);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// : Escape's 0xdf reaches a panel as back (0x28); other events pass as they are.
    #[test]
    fn escape_reaches_the_box_as_back() {
        assert_eq!(manager_event(0xdf), 0x28);
        assert_eq!(manager_event(0x27), 0x27);
    }

    /// The kinds the boxes hand SetPausedByCombat: the tutorial box 2 both ways; a script's box 0xc for its pause and
    /// 0 for its release.
    #[test]
    fn the_boxes_pause_kinds() {
        assert_eq!((Slot::Tutorial.pause_kind(true), Slot::Tutorial.pause_kind(false)), (2, 2));
        assert_eq!((Slot::Message.pause_kind(true), Slot::Message.pause_kind(false)), (0xc, 0));
        assert_eq!((Slot::Datapad.pause_kind(true), Slot::Datapad.pause_kind(false)), (0xc, 0));
    }

    /// The owner's pause and the toggles it has not taken: the game's pause is the owner's flipped by an odd count.
    #[test]
    fn the_owner_takes_the_toggles() {
        let mut s = Shown::default();
        s.pause_state(false, false);
        s.untaken = 1;
        s.pause_state(false, false);
        assert!(s.game_paused);
        s.untaken = 2;
        s.pause_state(false, true);
        assert!(!s.game_paused);
        assert!(!s.take_toggle());
        s.untaken = 3;
        assert!(s.take_toggle());
        assert_eq!(s.untaken, 0);
    }
}
