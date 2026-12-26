use tsl_gui::mem::MemWorld;
use tsl_render::dialog_flow::{CloseHost, EntryHost, InputHost, OpenHost, PanelCalls, PartyHost, PlacedHost, ReplyHost, TlkHost};
use tsl_render::dialog_look::INVALID;
use tsl_render::dialog_orient::LookHost;
use tsl_render::dialog_panels::PanelHost;
use tsl_render::dialog_update::SelectionHost;
use tsl_render::ingame_dialog::{CameraHost, InGameDialog, ReplySlot};
use tsl_render::ingame_dialog_anim::DialogAnimTables;
use tsl_render::scene::Scene;
use tsl_render::window::Play;
use tsl_sim::dialogue::{self, PLAYER};

use crate::dialog_camera_host::{CameraWorld, ConversationCamera, describe};
use crate::gui::ResHost;
use crate::gui_dialog::{self, Dialog, Player, StandaloneTokens, TokenTable};
use crate::playsim::PlaySim;

pub const MANAGER: u32 = 0x38;
pub const CINEMATIC: u32 = 0x40;
pub const COMPUTER: u32 = 0x44;
pub const PLACED_PANEL: u32 = 0x48;
pub const BARS: [u32; 3] = [0x60, 0x64, 0x68];

#[derive(Clone, Debug, Default)]
pub struct Panel {
    pub count: i32,
    pub links: Vec<i32>,
    pub f68: u32,
    pub f275c: u32,
    /// The line virtual method last kept: the replies' top text.
    pub kept: Vec<u8>,
    /// The live rows shown (flag 1), their texts as the log and `--drive reply=` read them.
    pub texts: Vec<String>,
    /// The row GetReplyIndex was last asked for (the log's "picked reply N").
    pub row: i32,
}

/// The standalone conversation code's host over the viewer.
pub struct DialogHost<'a> {
    pub sim: &'a mut PlaySim,
    pub dialog: &'a mut Dialog,
    pub world: &'a mut MemWorld<ResHost>,
    pub scene: &'a mut Scene,
    pub play: Option<&'a mut Play>,
    pub player: &'a Player,
    pub tokens: &'a TokenTable,
    pub tables: Option<&'a DialogAnimTables>,
    pub panel: &'a mut Panel,
    pub subtitles: bool,
    /// The module camera's object and its dialogue behaviour (dialog_camera_host.rs).
    pub camera: &'a mut ConversationCamera,
    /// The camera animation on the DLG's camera model and the resources it loads
    /// the model from.
    pub cam_anim: &'a mut Option<tsl_render::camera_anim::CameraAnim>,
    pub resources: Option<&'a mut tsl_render::resources::Resources>,
    /// The calls made with nothing behind them yet, in order (printed by the caller).
    pub calls: Vec<String>,
    /// holds of input events (the event, the milliseconds), for play_ui to keep (`PlayUi::input_blocks`).
    pub holds: Vec<(u32, u32)>,
    /// Lines to print now (the harness reads some of them).
    pub lines: Vec<String>,
    /// The first window error.
    pub err: Option<String>,
}

impl DialogHost<'_> {
    fn note(&mut self, s: impl Into<String>) {
        self.calls.push(s.into());
    }

    fn exists(&self, id: u32) -> bool {
        id != INVALID && self.sim.runner.server.area.as_ref().is_some_and(|a| a.get(tsl_world::ObjectId(id)).is_some())
    }

    fn is_creature(&self, id: u32) -> bool {
        id != INVALID && matches!(self.sim.runner.server.area.as_ref().and_then(|a| a.get(tsl_world::ObjectId(id))), Some(tsl_sim::Thing::Creature(_)))
    }

    fn instance(&self, id: u32) -> Option<usize> {
        if id == INVALID { None } else { self.sim.instance_of(id) }
    }

    /// The behaviour over the viewer's world for one call (`talkers` the speaker's and the listener's ids); None without
    /// a behaviour on the camera object.
    fn with_behaviour<R>(&mut self, talkers: (u32, u32), f: impl FnOnce(&mut tsl_render::camera_dialog_ctl::CameraDialog, &mut CameraWorld) -> R) -> Option<(R, u32, u32)> {
        let ConversationCamera { behaviour, object, .. } = &mut *self.camera;
        let b = behaviour.as_mut()?;
        let mut w = CameraWorld::new(self.sim, self.scene, self.play.as_deref(), object, talkers);
        let r = f(b, &mut w);
        Some((r, w.rays, w.blocked))
    }

    fn ok(&mut self, r: Result<(), tsl_gui::world::Stop>) {
        if let Err(e) = r {
            self.err.get_or_insert(e.to_string());
        }
    }

    /// The window's virtual method with a line: the line alone on LBL_MESSAGE (gui_dialog.rs `show_message`).
    fn show_line(&mut self, text: &[u8]) {
        self.panel.kept = text.to_vec();
        self.panel.texts.clear();
        self.dialog.subtitles = self.subtitles;
        let r = self.dialog.show_message(self.world, text);
        self.ok(r);
    }
}

impl LookHost for DialogHost<'_> {
    /// Client and server objects are the simulation's ids (its client has the server's objects).
    type Obj = u32;
    type Server = u32;

    fn object(&mut self, id: u32) -> Option<u32> {
        self.exists(id).then_some(id)
    }
    fn client_object(&mut self, o: u32) -> Option<u32> {
        self.exists(o).then_some(o)
    }
    fn creature(&mut self, o: u32) -> Option<u32> {
        self.is_creature(o).then_some(o)
    }
    fn id(&self, o: u32) -> u32 {
        o
    }
    /// The player's position is --play's (the simulation follows it each frame).
    fn position(&self, o: u32) -> [f32; 3] {
        match &self.play {
            Some(p) if o == self.sim.pc => p.player.pos.to_array(),
            _ => self.sim.position(o).map_or([0.0; 3], |v| v.to_array()),
        }
    }
    fn facing(&self, o: u32) -> [f32; 3] {
        self.sim.runner.creature_of(o).map(|c| c.data.object.orientation()).or_else(|| self.sim.runner.server.area.as_ref().and_then(|a| a.get(tsl_world::ObjectId(o))).map(|t| t.object().orientation())).unwrap_or([1.0, 0.0, 0.0])
    }
    /// CSWCCreature : the walking speed gives (the quick feat's +0.1 aside); a creature without
    /// the simulation's rates walks.
    fn walk_speed(&self, c: u32) -> f32 {
        self.sim.runner.server.state(c).and_then(|s| s.motion.rates).map_or(1.0, |r| tsl_walkmesh::walk::walk_speed(r.walk, 1.0, || None))
    }
    /// CSWCCreature::LookAt on the scene's head turns (head_turn.rs).
    fn look_at(&mut self, c: u32, id: u32, distance: f32) -> bool {
        let Some(i) = self.instance(c) else { return false };
        let target = self.instance(id);
        self.scene.look_at(i, target, distance)
    }
    fn head_turn_horizontal(&mut self, c: u32) -> f32 {
        self.instance(c).and_then(|i| self.scene.head_turns.tracks.get(&i)).map_or(tsl_render::head_turn::DEFAULT_ARC_H, |h| h.arc_h)
    }
    /// The orientation locks (SetLockOrientationToObject) are not kept by the client creatures or tsl-sim.
    fn lock_orientation(&mut self, c: u32, id: u32, flag: u32) {
        self.note(format!("client lock orientation {c:#x} to {id:#x} ({flag}): no lock kept"));
    }
    fn client_to_server(&mut self, id: u32) -> u32 {
        id
    }
    fn server_object(&mut self, id: u32) -> Option<u32> {
        self.exists(id).then_some(id)
    }
    fn server_creature(&mut self, s: u32) -> Option<u32> {
        self.is_creature(s).then_some(s)
    }
    fn server_lock_orientation(&mut self, s: u32, id: u32, flag: u32) {
        self.note(format!("server lock orientation {s:#x} to {id:#x} ({flag}): no lock kept"));
    }
    /// CSWSObject::SetOrientation on the simulation's object.
    fn server_set_orientation(&mut self, s: u32, v: [f32; 3]) {
        if crate::play_input::creature_disabled(self.sim, s) {
            return;
        }
        if let Some(o) = self.sim.runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&tsl_world::ObjectId(s))) {
            o.object_mut().set_orientation(v.map(f32::to_bits));
        }
        let who = crate::play_input::describe(self.sim, s);
        self.lines.push(format!("ui: dialogue look: {who} turns to {:.3},{:.3},{:.3}", v[0], v[1], v[2]));
    }
    /// CSWCCreature::SetStandingFacing / SetOrientation: snap both the driven player and NPC/party
    /// scene creatures immediately to the facing computed by so dialogue cuts never
    /// leave party followers (e.g. Atton & Kreia on the Harbinger) facing away from the camera.
    fn set_standing_facing(&mut self, c: u32, v: [f32; 3]) {
        if crate::play_input::creature_disabled(self.sim, c) {
            return;
        }
        if let Some(i) = self.instance(c) {
            self.scene.snap_creature_facing(i, v);
        }
    }
    fn set_orientation(&mut self, c: u32, v: [f32; 3]) {
        if v[0] == 0.0 && v[1] == 0.0 || crate::play_input::creature_disabled(self.sim, c) {
            return;
        }
        if c == self.sim.pc
            && let Some(p) = self.play.as_deref_mut()
        {
            p.player.facing = v[1].atan2(v[0]);
        }
        if let Some(i) = self.instance(c) {
            self.scene.snap_creature_facing(i, v);
        }
    }
    fn animated_cut(&mut self) -> bool {
        self.sim.runner.server.dialogue.gui_animated_cut != 0
    }
    /// The module camera object's virtual method(0x106d): the dialogue behaviour is on it.
    fn dialog_camera(&mut self) -> bool {
        self.camera.behaviour.is_some()
    }
    fn in_game_gui(&mut self) {}
    fn is_fire_and_forget(&mut self, animation: u16) -> bool {
        self.tables.is_some_and(|t| t.is_fire_and_forget(animation))
    }
    fn is_looping(&mut self, animation: u16) -> bool {
        self.tables.is_some_and(|t| t.is_looping(animation))
    }
    /// C2DA::GetFLOATEntry(row, "CU_PB_Range") on DialogAnimations.2da: angle 1's close-up range (
    /// distance), None when the cell does not read.
    fn close_up_range(&mut self, row: i32) -> Option<f32> {
        let row = usize::try_from(row).ok()?;
        let table = self.resources.as_deref_mut()?.table("dialoganimations")?;
        let value = table.get(row, "cu_pb_range")?.trim().parse::<f32>().ok();
        self.lines.push(format!("ui: camera: CU_PB_Range of DialogAnimations.2da row {row}: {value:?}"));
        value
    }
    fn appearance(&mut self, id: u32) -> Option<u16> {
        self.sim.runner.creature_of(id).map(|c| c.data.stats.appearance_type)
    }
    fn is_dialog_camera_active(&mut self) -> bool {
        false
    }
    fn carth(&self) -> bool {
        false
    }
    fn set_carth_offsets(&mut self, _v: [u32; 3]) {}
    /// on the behaviour: the shot set up (the talkers' heights, the pair's side by rays, the
    /// shot's own rays) and placed once (Control without the base); Control places it each frame after. A camera
    /// animation playing stops (the camera object leaves the hook).
    fn camera_setup(&mut self, speaker: u32, listener: u32, angle: i32, camera_height: u32, target_height: u32, range: u32) {
        let (ch, th, r) = (f32::from_bits(camera_height), f32::from_bits(target_height), f32::from_bits(range));
        let overrides = tsl_render::camera_dialog_ctl::Overrides::default();
        let done = self.with_behaviour((speaker, listener), |b, w| {
            b.set_up(w, speaker, listener, angle, ch, th, r, &overrides);
            (b.side_of(speaker, listener), b.blocked, b.angle)
        });
        let Some(((side, blocked, held), rays, hits)) = done else {
            self.lines.push(format!("ui: camera: angle {angle} ({speaker:#x} to {listener:#x}): no dialogue behaviour on the camera (nothing placed)"));
            return;
        };
        if self.cam_anim.take().is_some() {
            self.sim.runner.server.cutscene.camera_animated = false;
        }
        let at = describe(&self.camera.object);
        // The harness reads "ui: camera angle N side M".
        self.lines.push(format!(
            "ui: camera angle {angle} side {side} ({speaker:#x} to {listener:#x}): heights {ch:.2} {th:.2} range {r:.2}, {hits} of {rays} rays blocked, {blocked}, {held}: {at}"
        ));
    }
    /// on the behaviour: the placed camera (angle 6) kept with its field of view; Control puts the camera
    /// object there each frame.
    fn place_camera(&mut self, angle: i32, position: [u32; 3], orientation: [u32; 4], fov: u32) {
        let (p, q, f) = (position.map(f32::from_bits), orientation.map(f32::from_bits), f32::from_bits(fov));
        let talkers = (INVALID, INVALID);
        let done = self.with_behaviour(talkers, |b, w| b.set_placed(w, angle, p, q, Some(f)));
        if done.is_none() {
            self.lines.push(format!("ui: camera angle {angle}: no dialogue behaviour on the camera (nothing placed)"));
            return;
        }
        if self.cam_anim.take().is_some() {
            self.sim.runner.server.cutscene.camera_animated = false;
        }
        let view = tsl_render::head_turn::to_quat(q) * glam::Vec3::NEG_Z;
        self.lines.push(format!("ui: camera angle {angle} at ({:.2}, {:.2}, {:.2}) -> ({:.2}, {:.2}, {:.2})", p[0], p[1], p[2], view.x, view.y, view.z));
    }
    /// (the line's video effect) and DisableVideoEffect: play_ui carries them out (`script_video_effect`).
    fn video_effect(&mut self, effect: i32) {
        self.camera.effects.push(Some(effect));
    }
    fn disable_video_effect(&mut self) {
        self.camera.effects.push(None);
    }
}

impl PanelHost for DialogHost<'_> {
    /// call: the window's virtual method, the line it held.
    fn panel_vf84(&mut self, _panel: u32) {
        let kept = tsl_dialogue::text::display(&self.dialog.window.kept);
        let r = self.dialog.show_kept(self.world);
        self.ok(r);
        self.lines.push(format!("ui: letterbox: the bottom bar arrived: sets and runs the window's virtual method: the line it held is shown: {:?}", kept.trim()));
    }
    fn panel_present(&mut self, _manager: u32, panel: u32) -> bool {
        match panel {
            CINEMATIC => self.dialog.window_in_manager(),
            COMPUTER => true,
            PLACED_PANEL => self.dialog.camera_up(),
            _ => BARS.iter().position(|&b| b == panel).is_some_and(|i| self.dialog.bars.added[i]),
        }
    }
    fn remove_panel(&mut self, _manager: u32, panel: u32) {
        if panel == PLACED_PANEL && self.dialog.set_camera_up(false) {
            self.lines.push("dialog: the computer camera dialog (computercam_p) taken down, the terminal back".to_string());
            return;
        }
        self.note(format!("RemovePanel {panel:#x}"));
    }
    /// AddPanel of the cinematic window or a bar: into the viewer's GUI manager; the placed camera's
    /// panel is the computer camera dialog, up in the terminal's place (`Dialog::set_camera_up`).
    fn add_panel(&mut self, _manager: u32, panel: u32, layer: u32, _flag: u32) {
        match panel {
            CINEMATIC | 0x60 | 0x64 | 0x68 if self.dialog.camera_dialog => {
                let r = self.dialog.add_panel(self.world, panel, layer);
                self.ok(r);
                return;
            }
            PLACED_PANEL if self.dialog.set_camera_up(true) => {
                self.lines.push(format!("dialog: the computer camera dialog (computercam_p) up in the terminal's place, layer {layer}"));
                return;
            }
            _ => {}
        }
        self.note(format!("AddPanel {panel:#x} layer {layer}"));
    }
    /// CClientExoApp::DisableVideoEffect from (the placed camera's panel giving way to the window, when
    /// does not hold the effect): play_ui carries it out (`script_video_effect`).
    fn disable_video_effect(&mut self) {
        self.camera.effects.push(None);
    }
    fn reset_panel_alpha(&mut self, _panel: u32) {}
    fn free_reply_arrays(&mut self) {}
    fn hold_input(&mut self, event: u32, ms: u32) {
        self.holds.push((event, ms));
    }
    fn new_computer_panel(&mut self, _manager: u32) -> u32 {
        COMPUTER
    }
    fn computer_panel_setup(&mut self, _panel: u32, _flag: u8) {}
    fn restore_camera(&mut self) {
        self.note("RestoreCamera: the camera stays play_ui's");
    }
    fn set_in_conversation(&mut self, _on: bool) {}
    fn ignore_conversation_start_range(&mut self, _on: u32) {}
    fn set_global_unpauseable(&mut self, _on: u32) {}
    fn start_global_fade(&mut self, kind: u32, _delay: f32, _length: f32, _colour: [f32; 3]) {
        self.note(format!("StartGlobalFade {kind}: the simulation's cutscene fades"));
    }
    fn show_mouse(&mut self, _flags: u32) {}
}

impl PanelCalls for DialogHost<'_> {
    fn panel_vf74(&mut self, _panel: u32) {}
    /// virtual method:.
    fn panel_vf7c(&mut self, _panel: u32, value: u32) {
        self.panel.f275c = value;
        self.dialog.window.f275c = value;
    }
    /// virtual method: the line alone.
    fn panel_vf80(&mut self, _panel: u32, text: &[u8]) {
        self.show_line(text);
    }
    fn bars_off(&mut self) -> bool {
        false
    }
}

impl InputHost for DialogHost<'_> {
    fn set_input_class(&mut self, _class: u32, _flag: u32) {}
    fn reset_drive_acceleration(&mut self) {}
}

impl PlacedHost for DialogHost<'_> {
    /// on the computer camera dialog: LBL_RETURN shown unless the entry's video effect is -2 or 10.
    fn cinematic_panel_flag(&mut self, _panel: u32, flag: u32) {
        match self.dialog.set_camera_return(self.world, flag) {
            Ok(shown) => self.lines.push(format!("dialog: the computer camera dialog's LBL_RETURN {}", if shown { "shown" } else { "hidden" })),
            Err(e) => self.err = Some(format!("the computer camera dialog: {e:?}")),
        }
    }
    fn panel_275c(&mut self, _panel: u32) -> u32 {
        self.panel.f275c
    }
}

impl OpenHost for DialogHost<'_> {
    fn hide_mouse(&mut self, _flags: u32) {}
    fn panel_4c_on(&mut self, _panel: u32, _on: u32) {}
    fn bar_setup(&mut self, which: u32, panel: u32) {
        let r = self.dialog.bar_setup(self.world, which);
        self.ok(r);
        let b = &self.dialog.bars;
        let (mode, extent, target) = match panel {
            0x60 => (b.top.mode, b.top.extent, b.top.target),
            0x64 => (b.bottom.mode, b.bottom.extent, b.bottom.target),
            _ => (b.whole.mode, b.whole.extent, b.whole.target),
        };
        self.lines.push(format!("ui: letterbox: FUN_{which:08x} sets up the bar {panel:#x} (mode {}): extent {extent:?}, sliding to {target:?}", mode.word()));
    }
    fn set_gui_status(&mut self, _status: u32, _flag: u32) {}
}

impl CameraHost for DialogHost<'_> {
    fn module(&mut self) -> bool {
        true
    }
    fn prepare_camera(&mut self, arg: u32) {
        self.camera.behaviour = Some(tsl_render::camera_dialog_ctl::CameraDialog::new(arg, (0, INVALID, INVALID)));
        self.lines.push(format!("ui: camera: : the dialogue behaviour on the camera (OldHitCheck {arg})"));
    }
    /// : the hook object made from the DLG's CameraModel (its model is read when an animation plays).
    fn load_camera_model(&mut self, resref: &str) {
        self.camera.model = resref.to_ascii_lowercase();
        self.lines.push(format!("ui: camera: : the camera model {resref} for the camera animations"));
    }
    /// on the owner's server object: IsCameraAnimated's wait (camera_animation_length sets it).
    fn owner_camera_started(&mut self, _owner: u32) {}
    /// (the hook, follow_module.rs `place_dialog_hook`): the camera model's animation played on the hook
    /// and the camera on its camerahook (camera_anim.rs); the length, 0 for none. Without the speaker's object: 0.
    fn camera_animation_length(&mut self, animation: u16, _time: u32, speaker: u32) -> f32 {
        if speaker == INVALID || !self.exists(speaker) {
            self.lines.push(format!("ui: camera animation {animation}: no speaker object {speaker:#x}"));
            return 0.0;
        }
        let model = self.camera.model.clone();
        let loaded = self.resources.as_deref_mut().and_then(|r| r.model(&model));
        match loaded.and_then(|m| tsl_render::camera_anim::CameraAnim::new(m, animation)) {
            Some(a) => {
                let length = a.length().max(0.0);
                self.lines.push(format!("ui: camera animation {animation} ({}) on {model}: {length:.2} s{}", a.name, if a.looping { ", looping" } else { "" }));
                // IsCameraAnimated holds the wait flag 1 from the start (a one-shot).
                self.sim.runner.server.cutscene.camera_animated = !a.looping;
                *self.cam_anim = Some(a);
                length
            }
            None => {
                self.lines.push(format!("ui: camera animation {animation}: {model} has no such animation"));
                0.0
            }
        }
    }
}

impl TlkHost for DialogHost<'_> {
    fn player_creature_id(&mut self) -> u32 {
        self.sim.pc
    }
    fn client_object_by_id(&mut self, id: u32) -> u32 {
        id
    }
    fn server_to_client(&mut self, id: u32) -> u32 {
        id
    }
    /// The talk table's speaker and gender are the viewer's token table's (gui_dialog.rs `Player`).
    fn set_tlk_object(&mut self, _o: Option<u32>) {}
    fn object_gender(&mut self) -> u8 {
        u8::from(self.player.female)
    }
    fn set_tlk_gender(&mut self, _gender: u8) {}
    fn clear_tlk_bit0(&mut self) {
        self.player.skip.set(0);
    }
    /// CTlkTable::ParseStr: the talk table's tokens (gui_dialog.rs `substitute`).
    fn parse_str(&mut self, text: &mut Vec<u8>) {
        let host = &self.world.host;
        let talk = |s: u32| host.talk(s);
        let mut tokens = StandaloneTokens { player: self.player, table: self.tokens, tlk: &talk };
        *text = gui_dialog::substitute(text, &mut tokens);
    }
}

impl EntryHost for DialogHost<'_> {
    /// The dialogue buffer (the message log's conversation history) is not kept.
    fn append_to_dialog_buffer(&mut self, _text: &[u8], _speaker: u32) {}
    fn options_no_reading(&mut self) -> bool {
        self.subtitles
    }
    fn forced_reading(&mut self) -> bool {
        false
    }
    /// SetDialogAnimations over the scene's client creatures (ingame_dialog_scene.rs).
    fn set_dialog_animations(&mut self, gui: &mut InGameDialog) {
        let Some(tables) = self.tables else {
            self.note("SetDialogAnimations: no animation tables");
            return;
        };
        let party = &self.sim.runner.server.party.creatures;
        let party = [0, 1, 2].map(|i| party.get(i).copied());
        // The scene's client creatures and the area's client placeables (SetDialogAnimations' placeable branch).
        let lines = self.sim.with_dialog_objects(self.scene, party, |objects| {
            gui.set_dialog_animations(objects, tables);
            let list = gui.anim_now.iter().map(|(id, a)| format!("{id:#x}:{a}")).collect::<Vec<_>>().join(" ");
            let mut lines = vec![format!("ui: dialogue animations: {list}")];
            // A participant the node asked an animation of that does not show it says why (the node before held the same
            // number: nothing was asked again).
            for &(id, a) in &gui.anim_now {
                if gui.anim_before.iter().any(|&(b, ba)| b == id && ba == a) {
                    continue;
                }
                if let Some(why) = objects.not_shown(id, a) {
                    lines.push(format!("ui: dialogue animation {a} of {id:#x} not shown: {why}"));
                }
            }
            lines
        });
        self.lines.extend(lines);
    }
    fn node_fade(&mut self, hold: u32, _a: u32, _b: u32, _c: u32) {
        self.note(format!("fade (hold {hold}): the simulation's cutscene fades"));
    }
    /// : the camera object to the placed camera at once.
    fn dialog_camera_behaviour(&mut self) {
        let placed = self.with_behaviour((INVALID, INVALID), |b, w| b.apply_placed(w));
        if placed.is_some() {
            let at = describe(&self.camera.object);
            self.lines.push(format!("ui: camera: : the camera to the placed camera: {at}"));
        }
    }
}

impl PartyHost for DialogHost<'_> {
    fn party_count(&mut self) -> i32 {
        self.sim.runner.server.party.creatures.len() as i32
    }
    fn first_character(&mut self) -> Option<u32> {
        self.sim.runner.server.party.creatures.first().copied()
    }
    fn change_character(&mut self, which: i32, flag: u32) {
        self.note(format!("ChangeCharacter({which}, {flag}): not made"));
    }
}

impl CloseHost for DialogHost<'_> {
    fn reset_dialog_animations(&mut self, _gui: &InGameDialog) {}
    fn reset_talk_animations(&mut self, _gui: &InGameDialog) {}
    fn destroy_panels(&mut self) -> bool {
        false
    }
    fn panel_flags(&mut self, _panel: u32) -> u32 {
        0
    }
    fn set_panel_flags(&mut self, _panel: u32, _flags: u32) {}
    fn set_to_destroy(&mut self, _panel: u32, _flag: u32) {}
    fn set_panel_8c(&mut self, _panel: u32, _value: u32) {}
    /// on the window: it waits.
    fn panel_closed(&mut self, _panel: u32) {
        self.dialog.close_wait(self.world);
    }
    fn reset_non_dependent(&mut self, _gui: &mut InGameDialog) {}
    fn input_class(&mut self) -> i32 {
        3
    }
    fn mini_game(&mut self) -> bool {
        false
    }
    fn audio_pause_stack(&mut self) {}
    fn show_bark_bubble(&mut self, _id: u32, _text: &[u8], _flag: u32) {}
    fn clear_bark_text(&mut self) {}
    fn client_dialog_notify(&mut self, _id: u32) {}
}

impl ReplyHost for DialogHost<'_> {
    /// The window's virtual method: SetReplies with every row (the links at
    /// for GetReplyIndex); with flag 1 the entry's line on the top panel and the list up. `arg` is the
    /// inactive count: the greyed rows (the last `arg`) are not drawn by the viewer's window yet.
    fn show_replies(&mut self, _panel: u32, rows: &[ReplySlot], arg: u32, flag: u32) {
        self.panel.count = rows.len() as i32;
        self.panel.links = rows.iter().map(|r| r.dwords_a[0] as i32).collect();
        self.dialog.window.replies = rows.len() as i32;
        if flag == 0 {
            self.panel.texts.clear();
            self.lines.push("ui: replies: 1. ".to_string());
            self.lines.push("ui: the lone reply has no text (the player's continue): the client takes it by itself".to_string());
            return;
        }
        let live = rows.len().saturating_sub(arg as usize);
        let texts: Vec<Vec<u8>> = rows[..live].iter().map(|r| r.text.clone()).collect();
        self.panel.texts = texts.iter().map(|t| tsl_dialogue::text::display(t)).collect();
        let listed: Vec<String> = self.panel.texts.iter().enumerate().map(|(i, t)| format!("{}. {}", i + 1, t.trim())).collect();
        self.lines.push(format!("ui: replies: {}", listed.join(" | ")));
        if arg != 0 {
            self.lines.push(format!("ui: {arg} greyed-out (inactive) replies are not drawn"));
        }
        let entry = self.panel.kept.clone();
        let r = self.dialog.show_replies(self.world, &entry, &texts);
        self.ok(r);
        match self.dialog.reply_rects(self.world) {
            Ok(rects) => {
                let rects: Vec<String> = rects.iter().enumerate().map(|(i, r)| format!("{} at {},{} {}x{}", i + 1, r[0], r[1], r[2], r[3])).collect();
                self.lines.push(format!("ui: reply labels: {}", rects.join("; ")));
            }
            Err(e) => {
                self.err.get_or_insert(e.to_string());
            }
        }
    }
    fn set_panel_68(&mut self, _panel: u32, value: u32) {
        self.panel.f68 = value;
    }
    fn panel_vf08(&mut self, _panel: u32, _a: u32, _b: u32) {}
    fn update_dialog(&mut self, gui: &mut InGameDialog) {
        gui.update_dialog(self);
    }
    /// The creature's : a member of the party (SetInParty).
    fn creature_3bc(&mut self, id: u32) -> bool {
        self.sim.runner.server.party.creatures.contains(&id)
    }
}

impl SelectionHost for DialogHost<'_> {
    /// CSWGuiDialog::GetReplyIndex: the row's link below the count SetReplies left, else -1.
    fn reply_index(&mut self, _panel: u32, row: i32) -> i32 {
        self.panel.row = row;
        if row >= 0 && row < self.panel.count { self.panel.links.get(row as usize).copied().unwrap_or(-1) } else { -1 }
    }
    /// The player's record: the simulation's one player.
    fn player_record_id(&mut self, _player: u32) -> Option<u32> {
        Some(PLAYER)
    }
    fn reply_fade(&mut self, hold: u32, _delay: u32, _length: u32, _colour: [u32; 3]) {
        self.note(format!("the reply's fade (hold {hold}): not applied"));
    }
    fn server_vf10(&mut self, s: u32) -> Option<u32> {
        self.exists(s).then_some(s)
    }
    /// CSWSObject::ReplyDialog on the simulation's conversation (tsl-sim `dialogue::reply_dialog`).
    fn reply_dialog(&mut self, s: u32, player: u32, reply: i32, end: u32, value: u32, flag: u32) {
        let row = self.panel.row;
        self.lines.push(format!("ui: picked reply {} (link {reply})", row + 1));
        let r = dialogue::reply_dialog(&mut self.sim.runner, &mut self.sim.lenient, s, player, reply, end, value, flag);
        if r == 0 {
            self.lines.push(format!("ui: ReplyDialog on {s:#x} (reply {reply}, entry {value}): the server has no conversation there"));
        }
    }
    fn panel_68(&mut self, _panel: u32) -> u32 {
        self.panel.f68
    }
    /// No camera animation waits on the module's camera object.
    fn module_camera_start(&mut self, _start: u32) -> bool {
        false
    }
}

/// arguments from what the server handed (tsl-dialogue's `RepliesGui`): each row's columns in the
/// game's order, the inactive count and the entry.
pub fn reply_arrival(g: &tsl_dialogue::RepliesGui) -> tsl_render::dialog_flow::ReplyArrival {
    let rows = g
        .rows
        .iter()
        .map(|r| ReplySlot {
            text: r.text.clone(),
            dwords_a: [r.link as u32, r.listener, r.angle, r.camera_id, r.cam_height, r.target_height, r.wait_flags],
            word: r.animation,
            dwords_b: [r.fov, r.video_effect],
            byte: r.fade_type,
            vector: r.fade_color,
            dwords_c: [r.fade_delay, r.fade_length],
            participants: r.ids.iter().copied().zip(r.anims.iter().copied()).collect(),
            participant_args: [r.ids.len() as u32, 0, 0],
        })
        .collect();
    tsl_render::dialog_flow::ReplyArrival { rows, second: g.inactive, value: g.entry }
}

#[cfg(test)]
#[path = "dialog_host_panel_tests.rs"]
mod panel_tests;

#[cfg(test)]
mod tests {
    use super::*;

    /// rows carry the server's columns in the game's order, the inactive count is first
    /// argument and the entry its second.
    #[test]
    fn a_reply_list_arrives_with_the_servers_columns_in_order() {
        let g = tsl_dialogue::RepliesGui {
            rows: vec![tsl_dialogue::GuiRow { text: b"Hi".to_vec(), link: 3, listener: 7, angle: 2, camera_id: 4, wait_flags: 1, ids: vec![9], anims: vec![10001], ..Default::default() }],
            active: 1,
            inactive: 0,
            entry: 12,
            ..Default::default()
        };
        let a = reply_arrival(&g);
        assert_eq!((a.second, a.value), (0, 12));
        assert_eq!(a.rows[0].dwords_a, [3, 7, 2, 4, 0, 0, 1]);
        assert_eq!(a.rows[0].participants, vec![(9, 10001)]);
        assert_eq!(a.rows[0].text, b"Hi");
    }
}
