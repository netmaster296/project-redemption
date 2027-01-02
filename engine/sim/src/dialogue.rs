//! Conversations in the simulation: tsl-dialogue's steps (CSWSDialog's and CSWSObject's
//! dialogue functions, the same code the runtime runs in the game) over tsl-sim's world and script
//! host.
//!
//! - `Dialogues` (in `Server::dialogue`) holds what the game keeps in CSWSObject's dialogue
//! fields (per object) and in each CSWSDialog (per conversation: the loaded `Dlg`, its
//! dynamic fields, the player list, the speaker cache), the VM's sticky return value, the
//! conversation the GUI shows, and the notes a UI or a test reads (`Note`).
//! - `SimHost` is the steps' `Host`: fields from `Dialogues`, the world from the server's
//! area, scripts through the script host (a conditional's int result as
//! CVirtualMachine::RunScript leaves it), and each `Call` performed: the nested steps run
//! tsl-dialogue's code again; what the game's client does (the GUI, the voice-over, lip sync
//! the camera) becomes a `Note`.
//! - The conversation's life: `start`, `begin`
//! (BeginConversation's handler), `dialogue_event` (what ActionStartConversation's action
//! posts once in range, and the target's EventHandler records), `talk` (that chain at once
//! for tools), `reply` (the player picks: CSWSObject::ReplyDialog, as the GUI's
//! HandleDialogSelection calls it), `skip`, `update` (the client's main loop: UpdateDialog
//! for the conversation the GUI shows, DeleteDialog for finished ones), `advance` (update
//! moving the clock to the next deadline, until there is something to show), `view` (what a
//! dialogue window shows).
//! - `answer`: the engine functions conversations own (GetScriptParameter
//! GetScriptStringParameter, BeginConversation, GetIsInConversation, GetLastSpeaker
//! GetListenPatternNumber, ActionPauseConversation,...), from host.rs.
//!
//! Who picks a reply is the caller's (`reply` takes the player id): co-op voting decides
//! before it calls.
//!
//! Not modelled: the client (speakers appear at once; no sound, animation, camera or fade
//! waits), the voice-over (every line is timed by its text: `voiced` false), a line's reading
//! time is approximate, plot XP isn't given, the action queue
//! (ActionStartConversation's walk into range, ActionResumeConversation: `update` resumes a
//! paused conversation whose owner has one queued, as if its actions before it were done).

use std::collections::HashMap;
use std::rc::Rc;

use tsl_dialogue::entry::{self, Row};
use tsl_dialogue::flow::{self as steps, At, Call, Class, Field, Host, NodeAt, Nodes, Params, Player, Ret};
use tsl_dialogue::{speaker, timing};
use tsl_dialogue::model::{Dlg, INVALID_OBJECT, Res, res_from_text, res_text};
use tsl_formats::ResType;
use tsl_nwscript::commands::kind;
use tsl_nwscript::vm::{Value, Vm};
use tsl_world::ObjectId;
use tsl_world::loc::{NoTalk, Talk};
use tsl_world::talk::TalkTable;

use crate::area::Thing;
use crate::script::{Answer, Observer, RunInfo, Runner};

/// The DLG resource type.
pub const DLG: ResType = ResType(2029);
/// The single player's id in a conversation's player list.
pub const PLAYER: u32 = 1;
/// Nested steps deeper than this stop (an NPC-only conversation without delays recurses).
const MAX_DEPTH: u32 = 64;

/// CSWSObject's dialogue fields, and what the dialogue event left on the object
/// (CSWSCreature's last speaker, listen number, conversation resref and argument).
#[derive(Clone, Debug)]
pub struct ObjectFields {
    /// : the conversation's handle (0: none).
    pub dialog: u32,
    pub delay_end: u32,
    pub delay_end_ms: u32,
    pub pending: u32,
    pub pending_entry: u32,
    pub paused: u32,
    /// : the conversation the object belongs to (its owner's id).
    pub conversation: u32,
    pub wait_flags: u32,
    pub skip: u32,
    pub delete: u32,
    pub wait_sound: u32,
    pub last_speaker: u32,
    pub listen_number: i32,
    pub conversation_resref: Vec<u8>,
    pub dialog_arg: u32,
    /// A broadcast reached the object in a way listen.rs doesn't model (a freed expression
    /// chain, a listener that isn't a creature): its last speaker and listen number aren't
    /// known until the next dialogue event the simulation delivers to it.
    pub listen_unknown: bool,
    /// : the matched strings the last dialogue event left (ClearMatchedExpressionStrings
    /// AddMatchedExpressionString: its strings 1 to integer 0 less one).
    pub matched: Vec<Vec<u8>>,
    /// (a byte): the AI level ActionStartConversation saw below 3 before it raised the
    /// caller's to 3, which Cleanup puts back and resets to 0xff.
    pub ai_byte: u8,
}

impl Default for ObjectFields {
    fn default() -> ObjectFields {
        ObjectFields {
            dialog: 0,
            delay_end: 0,
            delay_end_ms: 0,
            pending: 0,
            pending_entry: 0,
            paused: 0,
            conversation: INVALID_OBJECT,
            wait_flags: 0,
            skip: 0,
            delete: 0,
            wait_sound: 0,
            last_speaker: INVALID_OBJECT,
            listen_number: 0,
            conversation_resref: Vec::new(),
            dialog_arg: 0,
            listen_unknown: false,
            matched: Vec::new(),
            ai_byte: 0xff,
        }
    }
}

/// What a player's dialogue window was last handed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub entry: u32,
    pub speaker: u32,
    pub listener: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShownReplies {
    pub player: u32,
    pub entry: u32,
    /// The entry's reply links in the window's order: `active` live ones, then greyed out
    /// (-1: the "[continue]" slot of a conversation that ends).
    pub links: Vec<i32>,
    pub active: u32,
    pub inactive: u32,
    pub ended: u32,
}

/// A CSWSDialog.
#[derive(Clone, Debug)]
pub struct Dialog {
    pub resref: String,
    pub dlg: Rc<Dlg>,
    /// Its fields (the constructor's values until a step writes them).
    pub fields: HashMap<Field, u32>,
    pub players: Vec<Player>,
    /// GetSpeaker's cache: object, tag.
    pub speakers: Vec<(u32, Vec<u8>)>,
    /// The entries' camera angles wrote (one that loaded as 0 keeps the
    /// first it is given) and their second angles.
    pub angles: HashMap<u32, u32>,
    pub second_angles: HashMap<u32, u32>,
    pub cycles: [tsl_dialogue::model::AngleCycle; 2],
    /// The entry the window shows and its replies, while the conversation runs.
    pub shown: Option<Shown>,
    pub replies: Option<ShownReplies>,
}

impl Dialog {
    fn new(resref: &str, dlg: Dlg) -> Dialog {
        // The constructor's values (life.rs), then LoadDialog's.
        let mut fields: HashMap<Field, u32> = tsl_dialogue::life::CONSTRUCTED.into_iter().collect();
        fields.insert(Field::Cutscene, (dlg.conversation_type == 2) as u32);
        fields.insert(Field::Computer, (dlg.conversation_type == 1) as u32);
        // LoadDialog: the first entry and the first replies take camera angle 2.
        fields.insert(Field::FirstEntry, 1);
        fields.insert(Field::FirstReply, 1);
        let mut res = [0u8; 16];
        for (i, b) in resref.bytes().take(16).enumerate() {
            res[i] = b;
        }
        let cycle = tsl_dialogue::model::angle_cycle(&res);
        Dialog {
            resref: resref.to_string(),
            dlg: Rc::new(dlg),
            fields,
            players: Vec::new(),
            speakers: Vec::new(),
            angles: HashMap::new(),
            second_angles: HashMap::new(),
            cycles: [cycle; 2],
            shown: None,
            replies: None,
        }
    }

    pub fn get(&self, f: Field) -> u32 {
        self.fields.get(&f).copied().unwrap_or(0)
    }
}

/// What a conversation did, in order, for a UI or a test.
#[derive(Clone, Debug, PartialEq)]
pub enum Note {
    Started { owner: u32, speaker: u32, resref: String },
    /// A player's window shows an entry, with its text for the player.
    Entry { owner: u32, player: u32, entry: u32, speaker: u32, listener: u32, text: String },
    Replies { owner: u32, replies: ShownReplies },
    /// The other players are shown the reply chosen (HandleDialogReplyChosen).
    Chosen { owner: u32, player: u32, link: u32, entry: u32 },
    /// A one-liner barked instead of a conversation.
    Bark { owner: u32, entry: u32 },
    /// A script the conversation ran (a node's, a conditional, the end scripts): its name,
    /// for whom, and its result (1: ran; 0: missing or failed), and for a conditional the
    /// int it returned.
    Script { name: String, object: u32, ran: u32, result: Option<i32> },
    Journal { quest: Vec<u8>, entry: u32 },
    PlotXp { plot: i32, percent: u32 },
    /// DeleteDialog freed a conversation.
    Ended { owner: u32, resref: String },
    /// Something the game can't do, or that the simulation stopped (a nested step too deep).
    Problem(String),
    /// A step the engine takes that passes something over, with its reason: a link whose speaker
    /// is not there (HandleReply's last loop), which ends the conversation when it was the reply's last link.
    Passed(String),
}

#[derive(Clone, Debug, Default)]
pub struct Stats {
    pub started: u64,
    pub entries: u64,
    pub replies_shown: u64,
    pub replies_chosen: u64,
    pub conditionals: u64,
    pub scripts: u64,
    pub problems: u64,
    /// ActionStartConversation calls that queued action 0x18 (dialogue_start.rs).
    pub actions_queued: u64,
    /// Dialogue events posted (`dialogue_event`), and the last one's speaker and target.
    pub dialogue_events: u64,
    pub last_event: (u32, u32),
}

/// What the host's client answers IsDialogDelay (the sim has no client: by default every object
/// is there at once and no line's sound plays). A test sets these to hold a line the way a live
/// client can.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SimClient {
    /// ClientReady answers 0: paused by combat, auto-paused, or a speaker missing.
    pub not_ready: bool,
    /// Each line's voice-over plays until StopSoundPlayingInDialog stops it: a
    /// stream that never ends.
    pub voice_never_ends: bool,
    /// A voice-over plays now: started with
    /// `voice_never_ends`, stopped by StopSoundPlayingInDialog.
    pub voice_playing: bool,
    /// A fire-and-forget dialogue participant animation (`WaitFlags & 4`, e.g. Sion's `10499`
    /// `Cut_Hands` or `10500` `L_Hand_Chop`) is currently queued or playing on the client.
    pub anim_playing: bool,
    /// True when a live viewer (`PlayUi`) is draining `gui_feed` and updating `anim_playing`,
    /// so an undrained `WaitFlags & 4` entry in `gui_feed` must hold `Wait::Animation` until
    /// the viewer delivers and queues the entry's animations.
    pub tracks_anims: bool,
}

/// What the client's voice-over did for a viewer that plays it (redemption --sound): a line's
/// voice-over started or cut
/// (StopSoundPlayingInDialog). Taken with `take_voice_events`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VoiceEvent {
    /// `speaker`'s entry `entry` starts `resref` (the node's VO_ResRef, or the alien voice-over
    /// with its camera angle appended).
    Start { speaker: u32, entry: u32, resref: String },
    Stop,
}

/// The entry's voice-over resref as the client plays it: the node's sound (VO_ResRef, or the
/// alien voice-over) with the second camera angle appended when it is an alien one
/// (SoundExists bit 2, not yet suffixed: CSWSDialog::SendDialogEntry's operator+=).
fn voice_in(d: &Dialog, entry: u32) -> String {
    let Some(node) = d.dlg.entries.get(entry as usize) else { return String::new() };
    let mut name = res_text(&node.sound);
    if !name.is_empty() && node.sound_exists & 2 != 0 && node.sound_exists & 4 == 0 {
        let second = d.second_angles.get(&entry).copied().unwrap_or(0);
        name.push_str(&(second as i32).to_string());
    }
    name
}

/// The voice-over resref of entry `entry` of the conversation `owner` holds ("" for none).
pub fn entry_voice(runner: &Runner, owner: u32, entry: u32) -> String {
    runner.server.dialogue.owned(owner).map_or_else(String::new, |d| voice_in(d, entry))
}

/// External runtime dialogue script callback registered by higher crates (`tsl-render`), matching
/// `tsl_sim::dialogue::run_vm`'s return contract (`Some(Some(int))` for `StartingConditional`,
/// `Some(None)` for handled void action script, `None` if unrecognized).
pub type CustomDialogueScriptHook = fn(&mut Runner, &str, u32) -> Option<Option<i32>>;

/// The server's conversations.
#[derive(Default)]
pub struct Dialogues {
    /// A viewer with sound sets this: whether a voice-over resref has a StreamVoice file (the
    /// client's probe, `Host::voice_over`). With it, a line that has one is timed by it
    /// (its delay is the node's, the wait flags' sound holds the next line until it ends, as
    /// the viewer reports in `client.voice_playing`) and `voice_events` are recorded. None
    /// (the default): no line has a voice-over and each is timed by its text.
    pub voice_exists: Option<Rc<dyn Fn(&str) -> bool>>,
    pub voice_events: Vec<VoiceEvent>,
    /// The client's answers to IsDialogDelay (`SimClient`).
    pub client: SimClient,
    pub objects: HashMap<u32, ObjectFields>,
    pub dialogs: HashMap<u32, Dialog>,
    next: u32,
    /// The VM's return value: set when a run leaves one int
    /// kept otherwise (a conditional that leaves nothing reads the last one).
    pub vm_result: (u32, u32),
    /// The conversation the GUI shows and the
    /// dialogue's AnimatedCut it was given.
    pub gui_owner: u32,
    pub gui_animated_cut: u32,
    /// CServerExoApp::SetLastConversation (GetLastConversation).
    pub last_conversation: Vec<u8>,
    /// Last valid PC speaker recorded when a conversation started (GetPCSpeaker fallback for
    /// delayed follow-up scripts such as `a_medlogdlg_fire` / `a_atrend3` that call
    /// `ActionStartConversation(GetPCSpeaker(), ...)` right after the first dialog closes).
    pub last_pc_speaker: Option<u32>,
    /// CGuiInGame, the global dialog state: 1 from
    /// ActionStartConversation's queueing, AIActionDialogObject and
    /// StartConversation until the conversation's window closes (CloseDialog), its start fails
    /// BeginConversation fails, ResetDialogState runs or a queued conversation action is
    /// cleared (ClearAction). While it is set ActionStartConversation queues nothing
    /// (dialogue_start.rs). A new module starts it at 0 (StartNewModule).
    pub gui_state: u32,
    /// Who took `gui_state` from 0 to 1 and since which frame (`set_gui_state`): the answer a refused
    /// ActionStartConversation and the watchdog give to "what holds the dialog state".
    pub hold: Option<StateHold>,
    /// Server frames run (`Runner::frame` and `frame_paused` count them): the frame numbers the state's
    /// log lines carry.
    pub frames: u64,
    /// CServerExoApp (SetActionConversation): set by the dialogue event's handler, taken
    /// (and cleared) by BeginConversation.
    pub action_conversation: bool,
    /// The objects the client has: ids below this (the next object id when the server's frame
    /// last updated its clients, `SimMaster::update_clients`). An object made since isn't on
    /// the client yet, so a line it speaks, hears or is shown to waits ( status
    /// 10: the entry stays pending and UpdateDialog tries again). 0 after a module's load until
    /// its first frame.
    pub client_known_below: u32,
    /// A viewer with a client of its own (redemption `--client messages`) sets this each frame: the ids its client
    /// has an object for. With it, the client's readiness is the client's own
    /// answer instead of `client_known_below`'s age rule: a creature a script made waits for the client's 'A'
    /// before a line it speaks goes out (101kreia's stuntman: the client drew it 300 ms after the server made it
    /// and its entry's animation, 1201 "Kreia gets up", found no client object). None (the default): the age rule.
    pub client_objects: Option<std::collections::HashSet<u32>>,
    /// The creature whose dialogue event is running its OnDialogue (listen.rs).
    pub delivering: Option<u32>,
    /// The speaker of the conversation `start` is starting (for its note).
    pub starting_speaker: u32,
    /// The entry is showing (for the note its GUI call makes).
    pub showing: u32,
    /// Top-level script runs so far, and each queued broadcast event's (listener, speaker, due
    /// day and time) with the count when it was queued (listen.rs).
    pub top_runs: u64,
    pub broadcasts: Vec<((u32, u32, u32, u32), u64)>,
    /// What happened, in order (a UI takes them with `take_notes`).
    pub notes: Vec<Note>,
    /// The speaker tags (lower case) no object answered to, said once per conversation owner (`Note::Passed`).
    said_missing: std::collections::BTreeSet<(u32, String)>,
    /// What the server handed the client's GUI, in order, for a
    /// viewer that runs CGuiInGame's own conversation code (redemption dialog_host.rs). None (the default): not
    /// recorded. The viewer takes them with `take_gui_arrivals`; the render client's dialogue messages replace this
    /// feed later.
    pub gui_feed: Option<std::collections::VecDeque<GuiArrival>>,
    pub stats: Stats,
    /// In-memory custom dialogues keyed by lowercased resref, checked before `resman` in [`load`].
    pub custom_dlgs: HashMap<String, Dlg>,
    /// External custom dialogue script hooks checked inside [`run_vm`] (e.g. speeder & Tank Golem DLGs).
    pub custom_script_hooks: Vec<CustomDialogueScriptHook>,
    /// What GetStartingEntry and the entry send met, for the line that says why a start ended (`unsent_reason`).
    pub start_trace: StartTrace,
    depth: u32,
    pub(crate) talk: Option<Rc<TalkTable>>,
}

/// What the start of a conversation met, recorded as it happened so that the line saying why the start ended
/// names what did happen and not what could have.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StartTrace {
    /// Each entry whose Speaker tag GetSpeaker found no object for: (the entry, the tag).
    pub speaker_misses: Vec<(u32, Vec<u8>)>,
    /// The entry GetStartingEntry barked as a one-liner, when it did.
    pub barked: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StateHold {
    /// The writer that took the state to 1.
    pub by: String,
    /// The server frame (`Dialogues::frames`) and the world time (day, ms) it did.
    pub frame: u64,
    pub at: (u32, u32),
    /// The writer of the latest 1 while it was held (the same call's later steps: the action's start, StartConversation).
    pub stage: String,
    /// The watchdog has said (once per hold) that nothing visible holds it.
    pub told: bool,
}

/// One call the server made on the client's GUI for a conversation (`Dialogues::gui_feed`). `handle` is the owner's
/// dialog handle at the call: one owner can run two conversations one after the other, and a call of
/// the first must not reach the second's window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GuiArrival {
    Entry { owner: u32, handle: u32, entry: u32, gui: Box<tsl_dialogue::EntryGui> },
    /// (SendDialogReplyNode): `owner`'s reply list.
    Replies { owner: u32, handle: u32, gui: Box<tsl_dialogue::RepliesGui> },
    LockDialog { head: bool, object: u32, lock: i32 },
    /// Server `SetFacing` / `SetFacingPoint` / `ActionJumpToLocation` orientation change sequenced
    /// in exact FIFO order with dialogue entries so an entry's `Script`/`Script2` (e.g. `003Atton`
    /// Entry 3's `a_atton_cs` facing `WP_atton_facing` + locking orientation) takes effect AFTER
    /// `EntryGui`'s dialogue look, matching synchronous `SendDialogEntry` in vanilla.
    SetFacing { object: u32, orientation: [u32; 3] },
    /// `SetDialogPlaceableCamera` sequenced in exact FIFO order
    /// with dialogue entries so an entry's `Script`/`Script2` sets its placeable camera *after*
    /// `EntryGui` arrives rather than being dropped on Entry 0 or clobbered by `restore_dialog_panel`.
    PlaceableCamera { id: i32, effect: i32 },
    /// `EnableVideoEffect` (`Some(row)`) / `DisableVideoEffect` (`None`) sequenced in exact FIFO
    /// order with dialogue entries and replies (`a_disvid`, `a_camera_sec`, `a_camera_clear`).
    VideoEffect(Option<i32>),
}

impl GuiArrival {
    /// The conversation the call was for: its owner and the owner's dialog handle (`None` for
    /// conversation-independent GUI lock/facing/camera/effect calls).
    pub fn conversation(&self) -> Option<(u32, u32)> {
        match self {
            GuiArrival::Entry { owner, handle, .. } | GuiArrival::Replies { owner, handle, .. } => Some((*owner, *handle)),
            GuiArrival::LockDialog { .. }
            | GuiArrival::SetFacing { .. }
            | GuiArrival::PlaceableCamera { .. }
            | GuiArrival::VideoEffect(_) => None,
        }
    }
}

impl Dialogues {
    /// The GUI calls since the last call (`gui_feed`; empty when it is not recorded).
    pub fn take_gui_arrivals(&mut self) -> Vec<GuiArrival> {
        self.gui_feed.as_mut().map(|q| q.drain(..).collect()).unwrap_or_default()
    }

    /// The voice-over events since the last call.
    pub fn take_voice_events(&mut self) -> Vec<VoiceEvent> {
        std::mem::take(&mut self.voice_events)
    }

    pub fn object(&self, id: u32) -> ObjectFields {
        self.objects.get(&id).cloned().unwrap_or_default()
    }

    pub fn object_mut(&mut self, id: u32) -> &mut ObjectFields {
        self.objects.entry(id).or_default()
    }

    /// The conversation an object owns.
    pub fn owned(&self, owner: u32) -> Option<&Dialog> {
        self.dialogs.get(&self.objects.get(&owner)?.dialog)
    }

    pub fn take_notes(&mut self) -> Vec<Note> {
        std::mem::take(&mut self.notes)
    }

    /// Registers an in-memory custom dialogue for `resref` (case-insensitive), served before `resman`.
    pub fn register_custom_dlg(&mut self, resref: &str, dlg: Dlg) {
        self.custom_dlgs.insert(resref.to_ascii_lowercase(), dlg);
    }

    /// Registers an external custom dialogue script dispatcher (idempotent by function pointer).
    pub fn register_script_hook(&mut self, hook: CustomDialogueScriptHook) {
        if !self
            .custom_script_hooks
            .iter()
            .any(|&h| std::ptr::fn_addr_eq(h, hook))
        {
            self.custom_script_hooks.push(hook);
        }
    }

    fn problem(&mut self, text: String) {
        self.stats.problems += 1;
        self.notes.push(Note::Problem(text));
    }
}

// --- the world -------------------------------------------------------------------------------------

/// Why `SendDialogEntry` sent nothing for a start (`player` -1), from what the lookups did (`StartTrace`), or None
/// when the entry went out and its own scripts ended the conversation (not a fault of the start). The speakers and the
/// one-liner are what GetStartingEntry and SendDialogEntry did; a start node left over is one whose
/// conditions did not pass (a node with a speaker found, or none needed, is tested by them and taken when they pass).
fn unsent_reason(trace: &StartTrace, d: &dyn Nodes, entry: u32) -> Option<String> {
    let missed = |e: u32| trace.speaker_misses.iter().find(|(m, _)| *m == e).map(|(_, tag)| String::from_utf8_lossy(tag).into_owned());
    if entry == u32::MAX {
        if let Some(barked) = trace.barked {
            return Some(format!("the start was a one-liner (entry {barked}), so no window opens and the conversation ends"));
        }
        let nodes: Vec<String> = (0..d.start_count())
            .map(|i| {
                let e = d.link_index(tsl_dialogue::LinkAt::Start(i));
                match missed(e) {
                    Some(tag) => format!("start node {i} (entry {e}): GetSpeaker found no object tagged \"{tag}\""),
                    None => format!("start node {i} (entry {e}): its conditions did not pass"),
                }
            })
            .collect();
        let nodes = if nodes.is_empty() { "the conversation has no start node".to_string() } else { nodes.join("; ") };
        return Some(format!("GetStartingEntry answered -1, no entry was sent, so the conversation ends: {nodes}"));
    }
    if entry >= d.entry_count() {
        return Some(format!("entry {entry} was not sent, so the conversation ends: the conversation has {} entries", d.entry_count()));
    }
    missed(entry).map(|tag| format!("entry {entry} was not sent, so the conversation ends: its speaker \"{tag}\" is no object of the area (GetSpeaker found none)"))
}

fn kind_class(k: Option<u8>) -> Class {
    match k {
        None => Class::Missing,
        Some(kind::CREATURE) => Class::Creature,
        Some(kind::PLACEABLE) => Class::Placeable,
        Some(_) => Class::Other,
    }
}

/// An object's tag (the module's, the area's, an item's, or one of the area's objects').
pub fn tag_of(runner: &Runner, id: u32) -> Option<Vec<u8>> {
    let s = &runner.server;
    match runner.object_kind(id)? {
        kind::MODULE => Some(s.module.tag.clone()),
        kind::AREA => Some(s.area_header.tag.clone()),
        kind::ITEM => crate::host::find_item(s, id).map(|i| i.object.tag.clone()),
        _ => s.area.as_ref()?.get(ObjectId(id)).map(|t| t.object().tag.clone()),
    }
}

fn position(runner: &Runner, id: u32) -> Option<(ObjectId, [f32; 3])> {
    let t = runner.server.area.as_ref()?.get(ObjectId(id))?;
    Some((t.object().area, t.object().position()))
}

/// The player's creature (GetPlayerCreatureId): the party's first.
pub fn player_creature(runner: &Runner) -> u32 {
    runner.server.party.creatures.first().copied().unwrap_or(INVALID_OBJECT)
}

/// The object's own conversation: a creature's, door's or
/// placeable's Conversation.
pub fn own_conversation(runner: &Runner, id: u32) -> Option<String> {
    let thing = runner.server.area.as_ref()?.get(ObjectId(id))?;
    let res = match thing {
        Thing::Creature(c) => c.data.stats.conversation,
        Thing::Door(d) => d.conversation,
        Thing::Placeable(p) => p.conversation,
        _ => return None,
    };
    Some(res_text(&res))
}

/// The talk table (the install's dialog.tlk), loaded once.
pub(crate) fn talk_table(runner: &mut Runner) -> Option<Rc<TalkTable>> {
    runner.server.talk_table()
}

/// A creature's first and last name (the talk table's, English) and whether it is female;
/// None for anything else.
pub fn creature_names(runner: &mut Runner, id: u32) -> Option<(String, String, bool)> {
    let c = runner.server.area.as_ref()?.creature(ObjectId(id))?;
    let (mut first, mut last, gender) = (c.data.stats.first_name.clone(), c.data.stats.last_name.clone(), c.data.stats.gender);
    let talk = talk_table(runner);
    let talk: &dyn Talk = match &talk {
        Some(t) => &**t,
        None => &NoTalk,
    };
    let text = |loc: &mut tsl_world::loc::Loc| tsl_dialogue::text::display(&loc.get_string(0, 0, talk));
    Some((text(&mut first), text(&mut last), gender == 1))
}

/// An object's name for a transcript/HUD: a creature's full name (first + last), else its tag, else its id.
pub fn display_name(runner: &mut Runner, id: u32) -> String {
    if let Some((first, last, _)) = creature_names(runner, id) {
        let first_t = first.trim();
        let last_t = last.trim();
        if !first_t.is_empty() && !last_t.is_empty() {
            return format!("{first_t} {last_t}");
        }
        if !first_t.is_empty() {
            return first;
        }
        if !last_t.is_empty() {
            return last;
        }
    }
    match tag_of(runner, id).filter(|t| !t.is_empty()) {
        Some(tag) => tsl_dialogue::text::display(&tag),
        None => format!("{id:#x}"),
    }
}

/// A node's text for the dialogue's language byte (GetExoStringFromLocString, English).
pub fn node_text(runner: &mut Runner, dlg: &Dlg, n: NodeAt, gender: u8) -> Vec<u8> {
    let talk = talk_table(runner);
    let talk: &dyn Talk = match &talk {
        Some(t) => &**t,
        None => &NoTalk,
    };
    tsl_dialogue::text::get(dlg.node(n).and_then(|n| n.text.as_ref()), 0, gender, talk)
}

/// AlienVO.2da and Emotion.2da through the module's resources.
struct Voice {
    emotion: Option<tsl_formats::twoda::TwoDA>,
    alien: Option<tsl_formats::twoda::TwoDA>,
}

impl tsl_dialogue::AlienVoice for Voice {
    fn emotion_label(&mut self, emotion: i32) -> Option<Vec<u8>> {
        let v = self.emotion.as_ref()?.get(usize::try_from(emotion).ok()?, "LABEL")?;
        (!v.is_empty() && v != "****").then(|| v.as_bytes().to_vec())
    }
    fn voice(&mut self, race: i32, label: &[u8]) -> Option<Vec<u8>> {
        let v = self.alien.as_ref()?.get(usize::try_from(race).ok()?, std::str::from_utf8(label).ok()?)?;
        (!v.is_empty() && v != "****").then(|| v.as_bytes().to_vec())
    }
}

/// LoadDialog on the DLG as the module's resources have it (None: no such resource, or the
/// load fails). Checks [`Dialogues::custom_dlgs`] first (lowercased key) for in-memory dialogues.
pub fn load(runner: &Runner, resref: &str) -> Option<Dlg> {
    let key = resref.to_ascii_lowercase();
    if let Some(dlg) = runner.server.dialogue.custom_dlgs.get(&key) {
        return dlg.ok.then(|| dlg.clone());
    }
    let resman = &runner.server.resman;
    let bytes = resman.read(resref, DLG).ok().flatten()?;
    let file = tsl_world::gff::File::new(&bytes)?;
    let table = |name: &str| resman.read(name, ResType(2017)).ok().flatten().and_then(|b| tsl_formats::twoda::TwoDA::parse(&b).ok());
    let mut voice = Voice { emotion: table("emotion"), alien: table("alienvo") };
    let mut d = Dlg::load(&file, &tsl_dialogue::res_from_text(resref.as_bytes()), true, &mut voice);
    if !d.ok {
        return None;
    }
    if key == "851medit" && crate::undivided::is_visas_undivided(&runner.server) {
        d = crate::undivided::patch_visas_meditation_dlg(&d);
    }
    if let Some(patched) = crate::torment_philosophy::patch_dialogue_if_needed(&key, &d) {
        d = patched;
    }
    if let Some(patched) = crate::telos_palindrome::patch_dialogue_if_needed(&key, &d) {
        d = patched;
    }
    if let Some(patched) = crate::citadel_hangar_shop::patch_dialogue_if_needed(&key, &d) {
        d = patched;
    }
    if let Some(patched) = crate::dual_companions::patch_dialogue_if_needed(&key, &d, runner) {
        d = patched;
    }
    if let Some(patched) = crate::companion_cycles::patch_dialogue_if_needed(&key, &d) {
        d = patched;
    }
    if let Some(patched) = crate::undivided_prestige::patch_dialogue_if_needed(&key, &d) {
        d = patched;
    }
    if let Some(patched) = crate::early_wisint_checks::patch_dialogue_if_needed(&key, &d) {
        d = patched;
    }
    if let Some(patched) = crate::oppose_force::patch_dialogue_if_needed(&key, &d) {
        d = patched;
    }
    if let Some(patched) = crate::kreia_telepathy::patch_dialogue_if_needed(&key, &d) {
        d = patched;
    }
    if let Some(patched) = crate::alignment_choices::patch_dialogue_if_needed(&key, &d) {
        return Some(patched);
    }
    Some(d)
}

// --- running scripts --------------------------------------------------------------------------------

/// CVirtualMachine::RunScript(name, object, 1) as answers it: 0 for a script that
/// isn't there or fails, or leaves more than one value; 1 otherwise, and a run that leaves one
/// int sets the VM's return value (`Dialogues::vm_result`). Runs as `Runner::run_script` does
/// (the observer told, the stats counted), keeping the VM to read what it left.
pub fn run_vm(runner: &mut Runner, observer: &mut dyn Observer, name: &[u8], object: u32) -> u32 {
    let name = String::from_utf8_lossy(&name[..name.iter().position(|&b| b == 0).unwrap_or(name.len())]).to_ascii_lowercase();
    if name.is_empty() {
        return 0;
    }
    if let Some(custom) = crate::disturbances::run_custom_script(runner, &name, object)
        .or_else(|| crate::phase_a::run_custom_dialogue_script(runner, &name, object))
        .or_else(|| crate::phase_b::run_custom_dialogue_script(runner, &name, object))
        .or_else(|| crate::phase_c::run_custom_dialogue_script(runner, &name, object))
        .or_else(|| crate::phase_d::run_custom_dialogue_script(runner, &name, object))
        .or_else(|| crate::telos_ambush::run_custom_dialogue_script(runner, &name, object))
        .or_else(|| crate::telos_tsf_dispatch::run_custom_dialogue_script(runner, &name, object))
        .or_else(|| crate::citadel_hangar_shop::run_custom_dialogue_script(runner, &name, object))
        .or_else(|| crate::citadel_offgrid_rooms::run_custom_dialogue_script(runner, &name, object))
        .or_else(|| crate::onderon_diplomat::run_custom_dialogue_script(runner, &name, object))
        .or_else(|| crate::polar_vision::run_custom_dialogue_script(runner, &name, object))
        .or_else(|| crate::torment_philosophy::run_custom_dialogue_script(runner, &name, object))
        .or_else(|| crate::telos_palindrome::run_custom_dialogue_script(runner, &name, object))
        .or_else(|| crate::undivided::run_custom_dialogue_script(runner, &name, object))
        .or_else(|| crate::kreia_telepathy::run_custom_dialogue_script(runner, &name, object))
        .or_else(|| crate::undivided_prestige::run_custom_dialogue_script(runner, &name, object))
        .or_else(|| crate::alignment_choices::run_custom_dialogue_script(runner, &name, object))
        .or_else(|| crate::faction_bridge::run_custom_dialogue_script(runner, &name, object))
        .or_else(|| crate::telos_surface_politics::run_custom_dialogue_script(runner, &name, object))
        .or_else(|| crate::midgame_factions::run_custom_dialogue_script(runner, &name, object))
        .or_else(|| crate::korriban_echoes::run_custom_dialogue_script(runner, &name, object))
        .or_else(|| crate::onderon_politics::run_custom_dialogue_script(runner, &name, object))
        .or_else(|| crate::dantooine_politics::run_custom_dialogue_script(runner, &name, object))
        .or_else(|| crate::resonance_cascades::run_custom_dialogue_script(runner, &name, object))
        .or_else(|| crate::cycles_echoes::run_custom_dialogue_script(runner, &name, object))
        .or_else(|| crate::dual_companions::run_custom_dialogue_script(runner, &name, object))
        .or_else(|| crate::planetary_whispers::run_custom_dialogue_script(runner, &name, object))
        .or_else(|| crate::companion_cycles::run_custom_dialogue_script(runner, &name, object))
        .or_else(|| crate::early_wisint_checks::run_custom_dialogue_script(runner, &name, object))
        .or_else(|| crate::oppose_force::run_custom_dialogue_script(runner, &name, object))
        .or_else(|| crate::peragus_cafeteria::run_custom_dialogue_script(runner, &name, object))
        .or_else(|| {
            let hooks = runner.server.dialogue.custom_script_hooks.clone();
            for hook in hooks {
                if let Some(res) = hook(runner, &name, object) {
                    return Some(res);
                }
            }
            None
        })
    {
        if let Some(v) = custom {
            runner.server.dialogue.vm_result = (3, v as u32);
        }
        runner.server.dialogue.notes.push(Note::Script { name, object, ran: 1, result: custom });
        return 1;
    }
    if crate::disturbances::run_custom_object_script(runner, &name, object, observer)
        || crate::phase_a::run_custom_object_script(runner, &name, object)
        || crate::phase_b::run_custom_object_script(runner, &name, object)
        || crate::phase_c::run_custom_object_script(runner, &name, object)
        || crate::phase_d::run_custom_object_script(runner, &name, object)
        || crate::telos_ambush::run_custom_object_script(runner, &name, object)
        || crate::telos_tsf_dispatch::run_custom_object_script(runner, &name, object)
        || crate::citadel_hangar_shop::run_custom_object_script(runner, &name, object)
        || crate::citadel_offgrid_rooms::run_custom_object_script(runner, &name, object)
        || crate::onderon_diplomat::run_custom_object_script(runner, &name, object)
        || crate::polar_vision::run_custom_object_script(runner, &name, object)
        || crate::telos_surface_politics::run_custom_object_script(runner, &name, object)
        || crate::midgame_factions::run_custom_object_script(runner, &name, object)
        || crate::korriban_echoes::run_custom_object_script(runner, &name, object)
        || crate::dantooine_politics::run_custom_object_script(runner, &name, object)
        || crate::resonance_cascades::run_custom_object_script(runner, &name, object)
        || crate::telos_palindrome::run_custom_object_script(runner, &name, object)
        || crate::kreia_telepathy::run_custom_object_script(runner, &name, object)
        || crate::cycles_echoes::run_custom_object_script(runner, &name, object)
        || crate::dual_companions::run_custom_object_script(runner, &name, object)
        || crate::peragus_cafeteria::run_custom_object_script(runner, &name, object)
    {
        runner.server.dialogue.notes.push(Note::Script { name, object, ran: 1, result: None });
        return 1;
    }
    let Some(ncs) = runner.scripts.get(&runner.server, &name) else {
        *runner.stats.missing_scripts.entry(name.clone()).or_default() += 1;
        runner.server.dialogue.notes.push(Note::Script { name, object, ran: 0, result: None });
        return 0;
    };
    let info = RunInfo { script: name.clone(), self_object: object, start: 0, depth: runner.depth };
    // TSL_SCRIPT_TRACE: a conversation's node, link and Active scripts too, as script.rs's run_script prints its own.
    if std::env::var_os("TSL_SCRIPT_TRACE").is_some() {
        eprintln!("script {name} on {object:#x} at {:?} (depth {}) (dialogue)", runner.server.clock.world_time(), runner.depth);
    }
    observer.run_started(&info);
    runner.stats.runs += 1;
    if let Some(log) = runner.log.as_mut() {
        log.push(format!("{}{} for {object:#x} (dialogue)", "  ".repeat(info.depth as usize), info.script));
    }
    if (runner.depth as usize) >= tsl_nwscript::vm::MAX_RETURNS {
        let err = tsl_nwscript::vm::VmError::Overflow;
        *runner.stats.errors.entry(err.code()).or_default() += 1;
        runner.stats.note_error_script(err.code(), &name, object);
        observer.run_ended(&info, &Err(err));
        runner.server.dialogue.notes.push(Note::Script { name, object, ran: 0, result: None });
        return 0;
    }
    let mut vm = Vm::new(&ncs).with_self(object).with_return_depth(runner.depth as usize);
    runner.depth += 1;
    runner.stats.scripts_running.push((name.clone(), object));
    let result = {
        let mut host = crate::host::Host { runner: &mut *runner, observer: &mut *observer, script: name.clone(), self_object: object, ncs: ncs.clone() };
        vm.run(&mut host)
    };
    runner.stats.scripts_running.pop();
    runner.depth -= 1;
    if let Err(e) = result {
        *runner.stats.errors.entry(e.code()).or_default() += 1;
        runner.stats.note_error_script(e.code(), &name, object);
    }
    observer.run_ended(&info, &result);
    // BioWare's nwnnsscomp compiler leaks 1-4 stack slots on switch/while break/continue
    // in 31+ retail dialogue scripts (a_nihilus, a_dxun_cs, a_sion, etc.). Matching
    // CVirtualMachine::RunScript + StackPopInteger, read the top slot on Ok(()).
    let (ran, int) = match result {
        Err(_) => (0, None),
        Ok(()) => match vm.stack().last() {
            Some(Value::Int(v)) => (1, Some(*v)),
            _ => (1, None),
        },
    };
    if let Some(v) = int {
        runner.server.dialogue.vm_result = (3, v as u32);
    }
    runner.server.dialogue.notes.push(Note::Script { name, object, ran, result: int });
    ran
}

// --- the host ---------------------------------------------------------------------------------------

/// The steps' host: one step's object and the conversation it began on.
pub struct SimHost<'a> {
    pub runner: &'a mut Runner,
    pub observer: &'a mut dyn Observer,
    pub obj: u32,
    /// The conversation's handle when the step began.
    pub dialog: u32,
}

impl SimHost<'_> {
    fn d(&mut self) -> &mut Dialogues {
        &mut self.runner.server.dialogue
    }

    /// The conversation a step works on, for a log line: its resref and its owner's id and tag.
    fn conversation_name(&self) -> String {
        let resref = self.dialog().map_or_else(|| "?".to_string(), |d| d.resref.clone());
        format!("{resref} (owner {})", crate::dialogue_start::describe(self.runner, self.obj))
    }

    /// The conversation the step's dialogue fields are (Live's rule: the step's while the
    /// object still holds it; the object's own when the step began without one).
    fn current(&self) -> u32 {
        let now = self.runner.server.dialogue.objects.get(&self.obj).map_or(0, |o| o.dialog);
        if self.dialog != 0 && now == self.dialog {
            self.dialog
        } else if self.dialog == 0 {
            now
        } else {
            0
        }
    }

    fn dialog(&self) -> Option<&Dialog> {
        self.runner.server.dialogue.dialogs.get(&self.current())
    }

    fn dialog_mut(&mut self) -> Option<&mut Dialog> {
        let c = self.current();
        self.runner.server.dialogue.dialogs.get_mut(&c)
    }

    /// The loaded dialogue of a conversation (kept while a step runs, even if freed in it).
    fn nodes(&self, handle: u32) -> Rc<Dlg> {
        self.runner.server.dialogue.dialogs.get(&handle).map_or_else(|| Rc::new(empty_dlg()), |d| d.dlg.clone())
    }

    /// A nested step on another object (or this one): a host for it, its conversation the
    /// object's own.
    fn nested<T>(&mut self, obj: u32, f: impl FnOnce(&mut dyn Host, &dyn Nodes) -> T) -> Option<T> {
        if self.runner.server.dialogue.depth >= MAX_DEPTH {
            self.runner.server.dialogue.problem(format!("nested dialogue steps deeper than {MAX_DEPTH} (object {obj:#x})"));
            return None;
        }
        let handle = self.runner.server.dialogue.object(obj).dialog;
        let dlg = self.nodes(handle);
        self.runner.server.dialogue.depth += 1;
        let r = {
            let mut h = SimHost { runner: &mut *self.runner, observer: &mut *self.observer, obj, dialog: handle };
            f(&mut h, &*dlg)
        };
        self.runner.server.dialogue.depth -= 1;
        Some(r)
    }

    fn now(&self) -> (u32, u32) {
        self.runner.server.clock.world_time().unwrap_or((0, 0))
    }

    /// GetNearestObjectByName's candidates: the area's objects in its list's order (the game's
    /// GetFirstObjectInArea / GetNextObjectInArea), those the simulation has.
    fn candidates(&self) -> Vec<speaker::Candidate> {
        let Some(area) = self.runner.server.area.as_ref() else { return Vec::new() };
        area.list
            .iter()
            .filter(|id| self.runner.object_kind(id.0).is_some())
            .filter_map(|&id| {
                let t = area.get(id)?;
                Some(speaker::Candidate { id: id.0, area: t.object().area.0, tag: t.object().tag.clone(), position: t.object().position(), ignores_range: false })
            })
            .collect()
    }

    /// StartConversation's new dialogue (`Call::LoadConversation`): the DLG loaded into a new
    /// conversation on the step's object. 2, or 0 when there is no DLG or it doesn't load.
    fn load_conversation(&mut self, resref: &Res) -> u32 {
        let name = res_text(resref);
        let Some(dlg) = load(self.runner, &name) else {
            self.d().problem(format!("{name}: no such DLG, or LoadDialog fails"));
            return 0;
        };
        let (owner, speaker) = (self.obj, self.runner.server.dialogue.starting_speaker);
        let d = self.d();
        d.next += 1;
        let handle = d.next;
        let dialog = Dialog::new(&name, dlg);
        d.gui_animated_cut = dialog.dlg.animated_cut;
        d.last_conversation = name.as_bytes().to_vec();
        d.dialogs.insert(handle, dialog);
        d.object_mut(owner).dialog = handle;
        d.stats.started += 1;
        d.notes.push(Note::Started { owner, speaker, resref: name });
        2
    }

    /// The entry's voice-over resref as the client plays it (`entry_voice`).
    fn voice_resref(&mut self, entry: u32) -> String {
        self.dialog().map_or_else(String::new, |d| voice_in(d, entry))
    }

    /// The entry's loaded camera angle and SoundExists.
    fn entry_node(&self, entry: u32) -> Option<(u32, u8)> {
        let d = self.dialog()?;
        let node = d.dlg.entries.get(entry as usize)?;
        Some((node.camera.angle, node.sound_exists))
    }

    fn run_object_script(&mut self, obj: u32, slot: usize) {
        let script = match self.runner.server.area.as_ref().and_then(|a| a.get(ObjectId(obj))) {
            Some(Thing::Creature(c)) => c.data.scripts.get(slot).cloned(),
            Some(Thing::Placeable(p)) => p.scripts.get(slot).cloned(),
            _ => None,
        };
        if let Some(script) = script {
            run_vm(self.runner, self.observer, &script, obj);
        }
    }
}

/// A dialogue with nothing in it (a step's conversation already gone).
fn empty_dlg() -> Dlg {
    Dlg::load(&tsl_world::gff::File::new(&[0u8; 0x38]).expect("a header"), &[0; 16], false, &mut tsl_dialogue::NoAlienVoice)
}

impl Host for SimHost<'_> {
    fn get(&mut self, f: Field) -> u32 {
        let o = self.runner.server.dialogue.object(self.obj);
        match f {
            Field::Dialog => o.dialog,
            Field::DelayEnd => o.delay_end,
            Field::DelayEndMs => o.delay_end_ms,
            Field::Pending => o.pending,
            Field::PendingEntry => o.pending_entry,
            Field::Paused => o.paused,
            Field::Conversation => o.conversation,
            Field::WaitFlags => o.wait_flags,
            Field::AiLevel => self.runner.server.ai.levels.get(&self.obj).map_or(0, |&l| l as u32),
            // Not modelled: StartConversation's resets... The byte is 0xff
            // (Cleanup's AI level write is then out of range, dropped) unless
            // ActionStartConversation saved a level there (dialogue_start.rs).
            Field::Obj60 | Field::Obj64 | Field::Obj68 | Field::Obj70 | Field::Obj74 => 0,
            Field::AiByte => o.ai_byte as u32,
            Field::Skip => o.skip,
            Field::DeleteDialog => o.delete,
            Field::WaitSound => o.wait_sound,
            _ => self.dialog().map_or(0, |d| d.get(f)),
        }
    }

    fn set(&mut self, f: Field, value: u32) {
        let obj = self.obj;
        match f {
            Field::AiLevel => {
                // The field alone: the object stays in its AI list.
                if (value as usize) < crate::events::LEVELS {
                    self.runner.server.ai.levels.insert(obj, value as usize);
                }
            }
            Field::AiByte => self.d().object_mut(obj).ai_byte = value as u8,
            Field::Obj60 | Field::Obj64 | Field::Obj68 | Field::Obj70 | Field::Obj74 => {}
            Field::Dialog
            | Field::DelayEnd
            | Field::DelayEndMs
            | Field::Pending
            | Field::PendingEntry
            | Field::Paused
            | Field::Conversation
            | Field::WaitFlags
            | Field::Skip
            | Field::DeleteDialog
            | Field::WaitSound => {
                let o = self.d().object_mut(obj);
                let slot = match f {
                    Field::Dialog => &mut o.dialog,
                    Field::DelayEnd => &mut o.delay_end,
                    Field::DelayEndMs => &mut o.delay_end_ms,
                    Field::Pending => &mut o.pending,
                    Field::PendingEntry => &mut o.pending_entry,
                    Field::Paused => &mut o.paused,
                    Field::Conversation => &mut o.conversation,
                    Field::WaitFlags => &mut o.wait_flags,
                    Field::Skip => &mut o.skip,
                    Field::DeleteDialog => &mut o.delete,
                    _ => &mut o.wait_sound,
                };
                *slot = value;
            }
            _ => {
                if f == Field::PcSpeaker && value != INVALID_OBJECT {
                    self.d().last_pc_speaker = Some(value);
                }
                if let Some(d) = self.dialog_mut() {
                    d.fields.insert(f, value);
                }
            }
        }
    }

    fn players(&mut self) -> Vec<Player> {
        self.dialog().map_or_else(Vec::new, |d| d.players.clone())
    }

    fn clear_players(&mut self) {
        if let Some(d) = self.dialog_mut() {
            d.players.clear();
        }
    }

    fn set_params(&mut self, p: Params) {
        self.runner.server.script_params = p.ints;
        self.runner.server.script_string = p.text;
    }

    fn object_id(&mut self) -> u32 {
        self.obj
    }

    fn object_tag(&mut self) -> Option<Vec<u8>> {
        tag_of(self.runner, self.obj).filter(|t| !t.is_empty())
    }

    fn is_creature(&mut self) -> bool {
        self.runner.object_kind(self.obj) == Some(kind::CREATURE)
    }

    fn object_class(&mut self, id: u32) -> Class {
        kind_class(self.runner.object_kind(id))
    }

    fn as_object(&mut self, id: u32) -> Option<u32> {
        self.runner.object_kind(id).filter(|&k| k != kind::MODULE && k != kind::AREA).map(|_| id)
    }

    fn area_objects(&mut self, owner: u32) -> Option<Vec<u32>> {
        let (area, _) = position(self.runner, owner)?;
        let list = &self.runner.server.area.as_ref()?.list;
        Some(list.iter().map(|id| id.0).filter(|&id| position(self.runner, id).is_some_and(|(a, _)| a == area)).collect())
    }

    fn player_creature(&mut self) -> u32 {
        player_creature(self.runner)
    }

    fn client_id(&mut self, id: u32) -> u32 {
        id
    }

    fn animated_cut(&mut self) -> bool {
        self.runner.server.dialogue.gui_animated_cut != 0
    }

    fn node_text(&mut self, n: NodeAt, language: u8) -> Vec<u8> {
        let dlg = self.nodes(self.dialog);
        node_text(self.runner, &dlg, n, language)
    }

    // ParseStr for the reading time: the talk table's tokens (tokens.rs:
    // StringTokens.2da through CSWTlkTable::GetTokenValue's cases, the custom tokens
    // SetCustomToken and the modules' Mod_Tokens set) on the table as the dialogue's GUI leaves it.
    fn parse_text(&mut self, text: &[u8]) -> Vec<u8> {
        crate::tokens::parse_for_dialogue(self.runner, text)
    }

    /// IsDialogDelay's client waits: the fade (IsFadingInDialog) and the camera (IsCameraAnimated) are
    /// the cutscene runtime's; the participants' animations are not modelled.
    fn client_waits(&mut self, what: tsl_dialogue::Wait) -> u32 {
        let c = &self.runner.server.cutscene;
        match what {
            tsl_dialogue::Wait::Fade => c.is_fading_in_dialog() as u32,
            tsl_dialogue::Wait::Camera => {
                let d = &self.runner.server.dialogue;
                let pending_camera = d.gui_feed.as_ref().is_some_and(|feed| {
                    feed.iter().any(|a| matches!(
                        a,
                        GuiArrival::Entry { gui, .. } if gui.wait_flags & 1 != 0 && gui.animation != 0
                    ))
                });
                u32::from(c.camera_animated || pending_camera)
            }
            tsl_dialogue::Wait::Animation => {
                let d = &self.runner.server.dialogue;
                let pending_entry = d.client.tracks_anims
                    && d.gui_feed.as_ref().is_some_and(|feed| {
                        feed.iter().any(|a| matches!(
                            a,
                            GuiArrival::Entry { gui, .. } if gui.wait_flags & 4 != 0 && !gui.anims.is_empty()
                        ))
                    });
                u32::from(d.client.anim_playing || pending_entry)
            }
        }
    }

    fn party_member(&mut self, slot: u32) -> u32 {
        self.runner.server.party.creatures.get(slot as usize).copied().unwrap_or(INVALID_OBJECT)
    }

    fn nearest_by_name(&mut self, from: u32, tag: &[u8], range: f32) -> u32 {
        let Some((area, at)) = position(self.runner, from) else { return INVALID_OBJECT };
        speaker::nearest_by_name(area.0, at, tag, range, &self.candidates())
    }

    /// and the client object's virtual : the client has an object once the
    /// server's update after the frame that made it has gone out (`Dialogues::client_known_below`)
    /// a player character's from the start.
    fn client_object_ready(&mut self, client: u32) -> bool {
        let d = &self.runner.server.dialogue;
        let kind = self.runner.object_kind(client);
        // The viewer's client holds creatures, doors, and non-static placeables (the render client's waves 1 and 2);
        // static placeables (`Static = 1`, e.g. `invis_reaction`, `GrennPH`, `inviso_sion`), triggers, items, and
        // areas of effect are never sent as dynamic 'A' records and are absent from `d.client_objects`, so they keep
        // the age rule instead of hanging forever in dialogue status 10.
        let held = match self.runner.thing(client) {
            Some(Thing::Creature(_) | Thing::Door(_)) => true,
            Some(Thing::Placeable(p)) => p.is_static == 0,
            _ => false,
        };
        let known = match &d.client_objects {
            Some(objects) if held => objects.contains(&client),
            _ => client < d.client_known_below,
        };
        kind.is_some() && (client >= INVALID_OBJECT || known)
    }

    fn world_time(&mut self) -> (u32, u32) {
        self.now()
    }

    fn add_times(&mut self, a: (u32, u32), b: (u32, u32)) -> Option<(u32, u32)> {
        self.runner.server.clock.add(a, b)
    }

    fn subtract_times(&mut self, a: (u32, u32), b: (u32, u32)) -> Option<(u32, u32)> {
        self.runner.server.clock.subtract(a, b)
    }

    fn compare_times(&mut self, a: (u32, u32), b: (u32, u32)) -> i32 {
        self.runner.server.clock.compare(a, b)
    }

    fn conversation_of(&mut self, id: u32) -> u32 {
        self.runner.server.dialogue.object(id).conversation
    }

    fn position(&mut self, id: u32) -> Option<[f32; 3]> {
        position(self.runner, id).map(|(_, at)| at)
    }

    fn area_of(&mut self, id: u32) -> u32 {
        position(self.runner, id).map_or(0, |(area, _)| area.0)
    }

    fn speakers(&mut self) -> Vec<(u32, Vec<u8>)> {
        self.dialog().map_or_else(Vec::new, |d| d.speakers.clone())
    }

    fn clear_speakers(&mut self) {
        if let Some(d) = self.dialog_mut() {
            d.speakers.clear();
        }
    }

    fn push_speaker(&mut self, id: u32, tag: Vec<u8>) {
        if let Some(d) = self.dialog_mut() {
            d.speakers.push((id, tag));
        }
    }

    fn node_angle(&mut self, entry: u32) -> u32 {
        let loaded = self.entry_node(entry).map_or(0, |(angle, _)| angle);
        self.dialog().and_then(|d| d.angles.get(&entry).copied()).unwrap_or(loaded)
    }

    fn set_node_angle(&mut self, entry: u32, angle: u32) {
        if let Some(d) = self.dialog_mut() {
            d.angles.insert(entry, angle);
        }
    }

    fn second_angle(&mut self, entry: u32) -> u32 {
        self.dialog().and_then(|d| d.second_angles.get(&entry).copied()).unwrap_or(0)
    }

    fn set_second_angle(&mut self, entry: u32, angle: u32) {
        if let Some(d) = self.dialog_mut() {
            d.second_angles.insert(entry, angle);
        }
    }

    fn sound_exists(&mut self, entry: u32) -> u8 {
        self.entry_node(entry).map_or(0, |(_, exists)| exists)
    }

    /// CSWSDialog::SendDialogEntry's probe (`Host::voice_over`): the entry has a StreamVoice
    /// file, for a viewer that plays voice-overs.
    fn voice_over(&mut self, entry: u32) -> bool {
        let Some(exists) = self.runner.server.dialogue.voice_exists.clone() else { return false };
        let name = self.voice_resref(entry);
        !name.is_empty() && exists(&name)
    }

    /// : a text with substrings of its own has no sound length; else the talk
    /// table's for its strref.
    fn text_voice(&mut self, n: NodeAt, language: u8) -> (f32, u32) {
        let dlg = self.nodes(self.dialog);
        let text = node_text(self.runner, &dlg, n, language);
        let loc = dlg.node(n).and_then(|n| n.text.clone());
        let length = match &loc {
            Some(t) if t.strings.is_empty() => talk_table(self.runner).map_or(0.0, |talk| talk.sound_length(t.strref)),
            _ => 0.0,
        };
        (length, text.len() as u32)
    }

    fn player_of(&mut self, creature: u32) -> Option<(u32, u32)> {
        // The one player: its controlled creature (party leader after Tab / SetLeader) or player creature.
        let controlled = self.runner.server.party.controlled_creature();
        ((creature == controlled || creature == player_creature(self.runner)) && self.runner.object_kind(creature).is_some()).then_some((PLAYER, creature))
    }

    fn gender(&mut self, creature: u32) -> Option<u8> {
        self.runner.server.area.as_ref().and_then(|a| a.creature(ObjectId(creature))).map(|c| c.data.stats.gender)
    }

    fn own_conversation(&mut self) -> Res {
        own_conversation(self.runner, self.obj).map_or([0; 16], |n| res_from_text(n.as_bytes()))
    }

    fn remove_first_player(&mut self) {
        if let Some(d) = self.dialog_mut()
            && !d.players.is_empty()
        {
            d.players.remove(0);
        }
    }

    fn call(&mut self, c: Call, at: At) -> Ret {
        let owner = self.obj;
        match c {
            Call::VmRun { name, obj, .. } => {
                let value = run_vm(self.runner, self.observer, &name, obj);
                let (kind, v) = self.runner.server.dialogue.vm_result;
                Ret { value, extra: if value == 1 { [if kind == 3 { kind } else { kind | 1 << 31 }, v] } else { [0; 2] } }
            }
            Call::CheckScript { script, .. } => {
                self.runner.server.dialogue.stats.conditionals += 1;
                Ret::of(steps::check_script(self, script))
            }
            Call::RunScript { script, .. } => {
                if !tsl_dialogue::res_empty(&script) {
                    self.runner.server.dialogue.stats.scripts += 1;
                }
                steps::run_script(self, script);
                Ret::default()
            }
            Call::GetSpeaker { obj, tag } => {
                let id = self.nested(obj, |h, _| speaker::get_speaker(h, &tag)).unwrap_or(0);
                if id == 0 {
                    // An entry's own Speaker (not a listener's: a missing listener is the invalid object and no fault): the
                    // start's trace keeps the miss for the failed-start line (fix4-t3m4-hangar-episode).
                    if let At::Speaker(entry) = &at {
                        self.d().start_trace.speaker_misses.push((*entry, tag.clone()));
                    }
                    if !tag.is_empty() {
                        // GetSpeaker found nothing: HandleReply's last loop passes the link over, and a reply whose every link is
                        // passed over ends the conversation (107PER's turend without Kreia as an available NPC: E1's speaker is her).
                        let name = String::from_utf8_lossy(&tag).into_owned();
                        let d = self.d();
                        if d.said_missing.insert((owner, name.to_ascii_lowercase())) {
                            let entry = match &at {
                                At::Speaker(entry) => format!("entry {entry}"),
                                other => format!("{other:?}"),
                            };
                            d.notes.push(Note::Passed(format!("no object answers to the speaker tag \"{name}\" of {entry} of the conversation owner {owner:#x}'s dialogue: that link is passed over, and a reply with no other link ends the conversation")));
                        }
                    }
                }
                Ret { value: (id != 0) as u32, extra: [id, 0] }
            }
            Call::Leave { id } => {
                let me = self.obj;
                self.nested(me, |h, _| speaker::leave(h, id));
                Ret::default()
            }
            Call::SetDialogOwner { obj, id } => {
                self.nested(obj, |h, _| steps::set_dialog_owner(h, id));
                Ret::default()
            }
            Call::DialogSendEntry { obj, player, entry } => {
                // The speakers a start met are the trace of GetStartingEntry just before (entry -1); an entry named
                // by a reply or a pending line starts its own.
                if entry != u32::MAX {
                    self.d().start_trace.speaker_misses.clear();
                }
                // The conversation as the send began (its scripts may end it, the nodes stay).
                let handle = self.runner.server.dialogue.object(obj).dialog;
                let dlg = self.nodes(handle);
                let sent = self.nested(obj, |h, d| entry::send_entry(h, d, player, entry)).unwrap_or_default();
                // CSWSDialog::SendDialogEntry answers 0 for an entry the conversation doesn't have, and for
                // one whose speaker GetSpeaker can't find (a Speaker tag no object of the area answers to)
                // GetStartingEntry answers -1 when no start node's speaker is found and conditions
                // pass, or after barking a one-liner. The conversation then ends. Say which, from what the lookups did.
                if sent.value == 0
                    && player == u32::MAX
                    && let Some(why) = unsent_reason(&self.runner.server.dialogue.start_trace, &*dlg, entry)
                {
                    let who = self.conversation_name();
                    crate::dialogue_start::log(self.runner, format!("{who}: {why}"));
                }
                Ret { value: sent.value, extra: [sent.status(), 0] }
            }
            Call::ShowEntry { player, owner, speaker, listener, pc, language, entry } => {
                self.runner.server.dialogue.showing = entry;
                self.nested(owner, |h, d| entry::show_entry(h, d, player, owner, speaker, listener, pc, language, entry)).unwrap_or_default()
            }
            Call::EntryGui(gui) => {
                // : reset prior dialog fade ( SetPanelAlpha(0)), then the pending world fade, then the node's own fade (R2-22).
                {
                    let crate::server::Server { cutscene, clock, .. } = &mut self.runner.server;
                    cutscene.dialog_panel_alpha_reset();
                    cutscene.take_world_fade(clock);
                    cutscene.dialog_fade_for(gui.fade_type, gui.fade_color, gui.fade_delay, gui.fade_length);
                }
                let entry = self.runner.server.dialogue.showing;
                let handle = self.runner.server.dialogue.object(owner).dialog;
                let (speaker, listener) = (gui.speaker, gui.listener);
                let text = tsl_dialogue::text::display(&gui.text);
                let d = self.d();
                d.stats.entries += 1;
                if let Some(dialog) = d.dialogs.get_mut(&handle) {
                    dialog.shown = Some(Shown { entry, speaker, listener });
                    dialog.replies = None;
                }
                d.notes.push(Note::Entry { owner, player: gui.player, entry, speaker, listener, text });
                if let Some(q) = d.gui_feed.as_mut() {
                    q.push_back(GuiArrival::Entry { owner, handle, entry, gui: gui.clone() });
                }
                Ret::of(1)
            }
            Call::ReplyNode { player, obj, language, links, active, inactive, entry, ended } => {
                let me = self.obj;
                self.nested(me, |h, d| {
                    let rows: Vec<Row> = links.iter().map(|&link| Row::of(d, entry, link)).collect();
                    Ret::of(entry::reply_node(h, d, player, obj, language, &rows, active, inactive, entry, ended))
                })
                .unwrap_or_default()
            }
            Call::RepliesGui(gui) => {
                // : clear dialog fade panel when presenting replies (R2-22).
                self.runner.server.cutscene.dialog_panel_alpha_reset();
                let links = gui.rows.iter().map(|r| r.link).collect();
                let replies = ShownReplies { player: gui.player, entry: gui.entry, links, active: gui.active, inactive: gui.inactive, ended: gui.ended };
                let handle = self.dialog;
                // The feed's key is the owner's dialog handle, as the entry's is.
                let owner_handle = self.runner.server.dialogue.object(owner).dialog;
                let d = self.d();
                d.stats.replies_shown += 1;
                if let Some(dialog) = d.dialogs.get_mut(&handle) {
                    dialog.replies = Some(replies.clone());
                }
                d.notes.push(Note::Replies { owner, replies });
                if let Some(q) = d.gui_feed.as_mut() {
                    q.push_back(GuiArrival::Replies { owner, handle: owner_handle, gui: gui.clone() });
                }
                Ret::of(1)
            }
            Call::ReplyListError => {
                self.d().problem(format!("a reply list of {owner:#x} mixes empty and non-empty texts (SendDialogReplyNode's error)"));
                Ret::default()
            }
            Call::ReplyChosen { player, link, entry, .. } => {
                self.d().notes.push(Note::Chosen { owner, player, link, entry });
                Ret::of(1)
            }
            Call::OneLiner { entry } => {
                self.d().start_trace.barked = Some(entry);
                self.d().notes.push(Note::Bark { owner, entry });
                // itself (tsl-dialogue's bark.rs, barks.rs).
                let dlg = self.nodes(self.dialog);
                crate::barks::one_liner(self, &*dlg, entry);
                Ret::of(1)
            }
            Call::Journal { quest, entry, player } => {
                journal(self.runner, &quest, entry, player);
                Ret::default()
            }
            Call::PlotXp { plot, percent } => {
                if plot >= 0 {
                    self.d().notes.push(Note::PlotXp { plot, percent });
                }
                let table = self.runner.server.party.table.is_some();
                if let Some((row, percent)) = tsl_dialogue::helpers::plot_xp(plot, f32::from_bits(percent), table) {
                    let _ = crate::party_world::run(self.runner, |w| tsl_party::xp::plot_xp(w, tsl_party::Row::Index(row), percent));
                }
                Ret::default()
            }
            Call::Delay { obj } => {
                // runs on the step's dialogue (its players, its language byte) and
                // sets the delay on `obj`.
                let me = self.obj;
                let seconds = self.nested(me, |h, d| timing::delay_call(h, d, obj, &at)).unwrap_or(0.0);
                Ret::of(seconds.to_bits())
            }
            Call::SetDelay { obj, seconds } => {
                self.nested(obj, |h, _| timing::set_delay(h, f32::from_bits(seconds)));
                Ret::default()
            }
            Call::SetWaitFlags { obj, flags } => {
                self.nested(obj, |h, _| steps::set_wait_flags(h, flags));
                Ret::default()
            }
            Call::IsDialogDelay { obj } => Ret::of(self.nested(obj, |h, d| timing::is_dialog_delay(h, d)).unwrap_or(0)),
            // The client's: it has every object at once, no line's sound plays (unless a test
            // holds it: `SimClient`).
            Call::ClientReady { .. } => Ret::of(!self.d().client.not_ready as u32),
            Call::StopSound { obj } => {
                self.d().object_mut(obj).wait_sound = 1;
                self.d().client.voice_playing = false;
                if self.d().voice_exists.is_some() {
                    self.d().voice_events.push(VoiceEvent::Stop);
                }
                Ret::default()
            }
            Call::StartVoice { speaker, entry } => {
                if self.d().voice_exists.is_some() {
                    // : the previous line's stream stops, this entry's starts (the
                    // viewer says whether it plays through `client.voice_playing`).
                    let resref = self.voice_resref(entry);
                    let found = self.voice_over(entry);
                    let d = self.d();
                    d.client.voice_playing = found;
                    if !resref.is_empty() {
                        d.voice_events.push(VoiceEvent::Start { speaker, entry, resref });
                    }
                    return Ret::default();
                }
                let client = &mut self.d().client;
                client.voice_playing |= client.voice_never_ends;
                Ret::default()
            }
            Call::ObjSendEntry { obj, entry } => Ret::of(self.nested(obj, |h, _| steps::obj_send_entry(h, entry)).unwrap_or(0)),
            Call::SaveOwnerAi { obj } => {
                self.nested(obj, |h, _| steps::save_owner_ai(h));
                Ret::default()
            }
            Call::StartingEntry { obj } => {
                self.d().start_trace = StartTrace::default();
                Ret::of(self.nested(obj, |h, d| steps::starting_entry(h, d)).unwrap_or(u32::MAX))
            }
            // StartConversation's (life.rs): the new conversation, the player's node, the GUI's
            // conversation; the client's state, the camera and the fade aren't modelled.
            Call::LoadConversation { resref } => Ret::of(self.load_conversation(&resref)),
            Call::AddPlayer { player, object, language } => {
                if let Some(d) = self.dialog_mut() {
                    d.players.push(Player { player, object, language });
                }
                Ret::default()
            }
            Call::GuiOwner { id } => {
                self.d().gui_owner = id;
                Ret::default()
            }
            // CGuiInGame::SetGlobalDialogState (StartConversation's), and CloseDialog's and the
            // failed start's SetGlobalDialogState(0).
            Call::DialogState { on } => {
                let who = format!("StartConversation of {}", self.conversation_name());
                set_gui_state(self.runner, on, who);
                Ret::default()
            }
            Call::CloseDialog => {
                // CGuiInGame::CloseDialog resets dialog panel fade alpha (SetPanelAlpha(0)) and clears dialog state.
                self.runner.server.cutscene.dialog_panel_alpha_reset();
                let who = format!("CloseDialog of {}", self.conversation_name());
                set_gui_state(self.runner, 0, who);
                Ret::default()
            }
            Call::ConversationFailed => {
                // The pending fade starts: StartGlobalFade(1, 0, 1, black).
                {
                    let crate::server::Server { cutscene, clock, .. } = &mut self.runner.server;
                    cutscene.take_world_fade(clock);
                }
                let who = format!("the failed start of {}", self.conversation_name());
                set_gui_state(self.runner, 0, who);
                if self.runner.server.dialogue.gui_owner == owner {
                    self.d().gui_owner = 0;
                }
                Ret::default()
            }
            Call::ObjSendReplies { obj } => Ret::of(self.nested(obj, |h, _| steps::obj_send_replies(h)).unwrap_or(0)),
            Call::SendReplies { obj, player } => Ret::of(self.nested(obj, |h, d| steps::send_replies(h, d, player)).unwrap_or(0)),
            Call::HandleReply { player, obj, link, abort, entry, flag2 } => {
                Ret::of(self.nested(obj, |h, d| steps::handle_reply(h, d, player, link, abort, entry, flag2)).unwrap_or(0))
            }
            Call::ReplyDialog { obj, player, link, abort, entry, flag2 } => {
                Ret::of(self.nested(obj, |h, _| steps::reply_dialog(h, player, link, abort, entry, flag2)).unwrap_or(0))
            }
            Call::EndScript { obj, flag } => {
                self.nested(obj, |h, d| steps::end_script(h, d, flag));
                Ret::default()
            }
            Call::StopDialog { obj } => Ret::of(self.nested(obj, |h, _| steps::stop_dialog(h)).unwrap_or(0)),
            Call::RemoveObject { obj, id } => Ret::of(self.nested(obj, |h, _| steps::remove_object(h, id)).unwrap_or(0)),
            Call::RemovePlayer { player } => Ret::of(self.remove_player(player)),
            Call::FreeDialog => {
                let handle = self.runner.server.dialogue.object(self.obj).dialog;
                // ~CSWSDialog's Cleanup (life.rs) first: everyone in it leaves, the owner's AI
                // level is put back.
                if self.runner.server.dialogue.dialogs.contains_key(&handle) {
                    let me = self.obj;
                    self.nested(me, |h, _| tsl_dialogue::life::cleanup(h));
                }
                if let Some(d) = self.d().dialogs.remove(&handle) {
                    self.d().notes.push(Note::Ended { owner, resref: d.resref });
                    if self.runner.server.dialogue.gui_owner == owner {
                        self.runner.server.dialogue.gui_owner = 0;
                    }
                }
                Ret::default()
            }
            Call::EndDialogCreature { obj, .. } => {
                // : the creature's OnEndDialogue (ScriptEndDialogue).
                self.run_object_script(obj, 13);
                Ret::default()
            }
            Call::EndDialogPlaceable { obj, .. } => {
                let slot = tsl_world::placeable::SCRIPTS.iter().position(|&s| s == "OnEndDialogue").unwrap_or(15);
                self.run_object_script(obj, slot);
                Ret::default()
            }
            // The client's: lip sync, hostile actions, the sound, activities and orientation;
            // unequipping for the dialogue and ActionManager aren't modelled.
            Call::LipSync | Call::SetActivity { .. } | Call::LockOrientation { .. } => Ret::of(1),
            // ClearAllPlayerHostileActions (tsl-dialogue's bark.rs, barks.rs).
            Call::ClearHostile => {
                crate::barks::clear_hostile(self);
                Ret::of(1)
            }
            Call::Unequip { .. } | Call::UnequipHead { .. } => Ret::default(),
            Call::ActionManager { obj, arg } => {
                self.runner.compute_ai_state(obj);
                let state = crate::combat::field(self.runner, obj, crate::heartbeat::AI_STATE) as u8;
                if matches!(arg, 4 | 8) || (matches!(arg, 1 | 2) && tsl_ai::state::below_ten(state)) {
                    self.runner.clear_all_actions(obj, true);
                }
                Ret::default()
            }
            Call::SoundPlaying { .. } => Ret::of(self.d().client.voice_playing as u32),
            // (the node cycle) / (the second angle's): the next angle of the cycle, the cycle
            // stepped. An entry or a reply whose CameraAngle is 0 takes it (tsl-dialogue entry.rs).
            Call::NextAngle { second } => {
                let table = if second { &tsl_dialogue::model::SECOND_ANGLE_TABLE } else { &tsl_dialogue::model::ANGLE_TABLE };
                Ret::of(self.dialog_mut().map_or(0, |d| tsl_dialogue::model::next_angle(&mut d.cycles[usize::from(second)], table)))
            }
            _ => Ret::default(),
        }
    }
}

impl SimHost<'_> {
    /// : tsl-dialogue's `helpers::remove_player` on the conversation's players (the
    /// only one stays, and the conversation stops; a multiplayer conversation keeps its first).
    fn remove_player(&mut self, object: u32) -> u32 {
        use tsl_dialogue::helpers::{Listed, remove_player};
        let Some(d) = self.dialog_mut() else { return 1 };
        let mut list: Vec<Listed> = d.players.iter().map(|p| Listed { player: p.player, object: p.object, language: p.language }).collect();
        let (old_pc, old_language) = (d.get(Field::PcSpeaker), d.get(Field::Language));
        let (mut pc, mut language) = (old_pc, old_language as u8);
        let removed = remove_player(&mut list, object, d.get(Field::Multiplayer) != 0, &mut pc, &mut language);
        d.players = list.iter().map(|l| Player { player: l.player, object: l.object, language: l.language }).collect();
        if pc != old_pc {
            d.fields.insert(Field::PcSpeaker, pc);
            d.fields.insert(Field::Language, (old_language & !0xff) | language as u32);
        }
        removed as u32
    }
}

/// The journal update: tsl-dialogue's `helpers::journal_update` on the party's
/// journal. A node's quest moves to its entry when that is further on than the journal has it -
/// the day and time (now), SetState, and the entry's experience to the party (tsl-journal through
/// journal.rs). The faction members' passes the game makes after the player's find the state
/// already there (every creature's GetJournal is the party's one journal) and change nothing, so
/// the members aren't listed.
fn journal(runner: &mut Runner, quest: &[u8], entry: u32, player: u32) {
    use tsl_dialogue::helpers::{QuestWorld, journal_update};
    struct Quests<'a> {
        runner: &'a mut Runner,
        plot: Option<Vec<u8>>,
    }
    impl QuestWorld for Quests<'_> {
        fn player_creature(&mut self, _: u32) -> Option<u32> {
            let id = player_creature(self.runner);
            (id != INVALID_OBJECT).then_some(id)
        }
        fn world_time(&mut self) -> (u32, u32) {
            self.runner.server.clock.world_time().unwrap_or((0, 0))
        }
        fn state(&mut self, _: u32, _: &[u8]) -> i32 {
            self.runner.server.party.journal.state_of(&self.plot)
        }
        fn set_date(&mut self, _: u32, _: &[u8], day: u32) {
            let _ = crate::journal::step(&mut self.runner.server, &self.plot, crate::journal::Step::Day(day));
        }
        fn set_time(&mut self, _: u32, _: &[u8], time: u32) {
            let _ = crate::journal::step(&mut self.runner.server, &self.plot, crate::journal::Step::Time(time));
        }
        fn set_state(&mut self, _: u32, _: &[u8], entry: i32) {
            let _ = crate::journal::step(&mut self.runner.server, &self.plot, crate::journal::Step::State(entry));
        }
        fn entry_xp(&mut self, _: u32, _: &[u8]) -> i32 {
            self.runner.server.party.journal.xp_of(&self.plot)
        }
        fn has_party_table(&mut self) -> bool {
            self.runner.server.party.table.is_some()
        }
        fn give_party_xp(&mut self, xp: i32) {
            crate::journal::give_xp(&mut self.runner.server, xp);
            crate::party_world::give_journal_xp(self.runner);
        }
        fn notice_xp(&mut self, xp: i32) {
            // When the party table exists, party_world::give_journal_xp -> quest_xp already
            // pushed NOTICE_XP; only push directly when there is no party table.
            if xp > 0 && !self.has_party_table() {
                self.runner.server.summary_events.push((tsl_party::xp::NOTICE_XP as u8, xp as u32));
            }
        }
        fn faction_members(&mut self, _: u32) -> Option<Vec<u32>> {
            None
        }
        fn is_creature(&mut self, _: u32) -> bool {
            false
        }
    }
    if quest.is_empty() {
        return;
    }
    runner.server.dialogue.notes.push(Note::Journal { quest: quest.to_vec(), entry });
    let mut w = Quests { runner, plot: Some(quest.to_vec()) };
    journal_update(&mut w, quest, entry as i32, player);
}

// --- a conversation's life ---------------------------------------------------------------------------

/// StartConversation on `owner`, with `speaker` speaking for the player:
/// tsl-dialogue's `life::start_conversation` (the DLG, `resref` or the owner's own, loaded into
/// a new conversation; the player in it; both pulled in; the owner's AI level raised; the
/// starting entry sent). Its answer: 1 when the owner is in a conversation already (the
/// game's), 0 when there is no DLG, it doesn't load, the speaker is gone or nothing was sent.
pub fn start(runner: &mut Runner, observer: &mut dyn Observer, owner: u32, speaker: u32, resref: &str, arg: u32) -> bool {
    runner.server.dialogue.starting_speaker = speaker;
    let mut h = SimHost { runner, observer, obj: owner, dialog: 0 };
    tsl_dialogue::life::start_conversation(&mut h, speaker, resref.as_bytes(), arg) != 0
}

/// BeginConversation(resref, target) run by `me`, popped from `args`: tsl-nwscript's
/// `conversation::begin_conversation` over [`BeginSim`]. The error code (0 for none) and the
/// answer pushed (1 if a conversation started).
pub fn begin_call(runner: &mut Runner, observer: &mut dyn Observer, me: u32, args: &[Value]) -> (i32, Option<Value>) {
    let mut env = BeginSim { runner, observer, me };
    tsl_nwscript::commands::conversation::begin_conversation(args.len() as i32, &mut tsl_nwscript::commands::presentation::Args::new(args), &mut env)
}

/// BeginConversation(resref, target) run by `me`: 1 if it started.
pub fn begin(runner: &mut Runner, observer: &mut dyn Observer, me: u32, resref: &str, target: u32) -> i32 {
    let args = [Value::String(resref.to_string()), Value::Object(target)];
    match begin_call(runner, observer, me, &args) {
        (0, Some(Value::Int(v))) => v,
        _ => 0,
    }
}

/// The world BeginConversation asks about: the owner of a conversation between the
/// caller and the target is chosen by tsl-nwscript, StartConversation is `start`.
struct BeginSim<'a> {
    runner: &'a mut Runner,
    observer: &'a mut dyn Observer,
    me: u32,
}

impl tsl_nwscript::commands::conversation::BeginEnv for BeginSim<'_> {
    fn dialog_state(&mut self) -> i32 {
        self.runner.server.dialogue.gui_state as i32
    }
    fn take_action_conversation(&mut self) -> bool {
        std::mem::take(&mut self.runner.server.dialogue.action_conversation)
    }
    fn caller(&mut self) -> Option<u32> {
        self.runner.object_kind(self.me).map(|_| self.me)
    }
    fn last_speaker(&mut self, caller: u32) -> u32 {
        self.runner.server.dialogue.object(caller).last_speaker
    }
    fn object_exists(&mut self, id: u32) -> bool {
        self.runner.object_kind(id).is_some()
    }
    fn player_creature(&mut self) -> Option<u32> {
        Some(player_creature(self.runner)).filter(|&p| p != INVALID_OBJECT)
    }
    fn is_creature(&mut self, id: u32) -> bool {
        self.runner.creature_of(id).is_some()
    }
    fn stop(&mut self, id: u32, is_player: bool) -> [f32; 3] {
        // ClearAllActions(1) on the creature unless it is the player's; the player's last update
        // record is the client's bookkeeping, not modelled.
        if !is_player {
            self.runner.clear_all_actions(id, true);
        }
        self.runner.thing(id).map_or([0.0; 3], |t| t.object().orientation())
    }
    fn default_resref(&mut self, caller: u32) -> String {
        String::from_utf8_lossy(&self.runner.server.dialogue.object(caller).conversation_resref).into_owned()
    }
    fn dialog_arg(&mut self, caller: u32) -> u32 {
        self.runner.server.dialogue.object(caller).dialog_arg
    }
    fn party_member(&mut self, id: u32) -> bool {
        self.runner.party_member(id)
    }
    fn start(&mut self, owner: u32, speaker: u32, resref: &str, arg: u32) -> bool {
        start(self.runner, self.observer, owner, speaker, resref, arg)
    }
    fn restore(&mut self, _id: u32, _orientation: [f32; 3]) {
        // SetLockOrientationToObject(INVALID, 0) and SetOrientation(noted): a failed start has not
        // turned the creature, so the noted orientation is what it has.
    }
    fn set_dialog_state(&mut self, state: i32) {
        // Guard against a stray/blocked BeginConversation clobbering gui_state back to 0 while
        // another conversation is already actively running.
        if state == 0 && running(self.runner).is_some() {
            return;
        }
        let who = format!("BeginConversation of {}", crate::dialogue_start::describe(self.runner, self.me));
        set_gui_state(self.runner, state as u32, who);
    }
}

/// What ActionStartConversation's action does once the speaker
/// is in range: a dialogue event (CScriptEvent 7: integers -1, -1, `private`, `ignore_range`
/// string 0 the resref) from `speaker` to `target`, due now. The target's EventHandler records
/// its caller as the last speaker, the listen number (-1), the resref and the argument, then
/// runs its OnDialog script (which calls BeginConversation): recorded here when it's posted.
pub fn dialogue_event(runner: &mut Runner, speaker: u32, target: u32, resref: &str, private: i32, ignore_range: i32) {
    runner.server.dialogue.stats.dialogue_events += 1;
    runner.server.dialogue.stats.last_event = (speaker, target);
    let o = runner.server.dialogue.object_mut(target);
    o.last_speaker = speaker;
    o.listen_number = -1;
    o.conversation_resref = resref.as_bytes().to_vec();
    o.dialog_arg = private as u32;
    // The target's EventHandler: SetActionConversation(1).
    runner.server.dialogue.action_conversation = true;
    let event = crate::events::ScriptEvent {
        integers: vec![-1, -1, private, ignore_range],
        strings: vec![resref.as_bytes().to_vec()],
        ..crate::events::ScriptEvent::new(crate::events::script_event::DIALOGUE)
    };
    runner.signal(speaker, target, event);
}

/// The OnDialog script an object runs for the dialogue event (a creature's ScriptDialogue,
/// "k_hen_dialogue01" when it is empty or "default"; a placeable's or door's OnDialog).
pub fn on_dialog_script(runner: &Runner, id: u32) -> Option<Vec<u8>> {
    let thing = runner.server.area.as_ref()?.get(ObjectId(id))?;
    Some(match thing {
        Thing::Creature(c) => {
            let s = c.data.scripts[7].clone();
            if s.is_empty() || s.eq_ignore_ascii_case(b"default") { b"k_hen_dialogue01".to_vec() } else { s }
        }
        Thing::Placeable(p) => p.scripts.get(14).cloned()?,
        Thing::Door(d) => tsl_world::door::SCRIPTS.iter().position(|&s| s == "OnDialog").and_then(|i| d.scripts.get(i).cloned())?,
        _ => return None,
    })
}

/// The player (`pc`) talks to `target` as the game's chain does once the player is in range:
/// the dialogue event's fields on the target, its OnDialog script run (BeginConversation).
/// With `force`, a target whose script starts nothing has its own conversation started
/// directly. Whether a conversation runs.
pub fn talk(runner: &mut Runner, observer: &mut dyn Observer, pc: u32, target: u32, resref: &str, force: bool) -> bool {
    {
        let o = runner.server.dialogue.object_mut(target);
        o.last_speaker = pc;
        o.listen_number = -1;
        o.conversation_resref = resref.as_bytes().to_vec();
        o.dialog_arg = 0;
    }
    runner.server.dialogue.last_conversation = resref.as_bytes().to_vec();
    if let Some(script) = on_dialog_script(runner, target) {
        run_vm(runner, observer, &script, target);
    }
    if runner.server.dialogue.object(target).dialog == 0 && runner.server.dialogue.object(pc).dialog == 0 && force {
        start(runner, observer, target, pc, resref, 0);
    }
    running(runner).is_some()
}

// --- who holds the dialog state ----------------------------------------------------------------------

/// A write of CGuiInGame : the state, and a log line for a change of it. A change
/// from 0 to 1 says who took it (`who`) and in which frame; from 1 to 0 says who put it back and who had held it, since
/// which frame and for how long; a write of 1 while it is held only notes the writer as the holder's latest stage. Every
/// production write of `Dialogues::gui_state` goes through here (the tests may still assign the field).
pub fn set_gui_state(runner: &mut Runner, state: u32, who: String) {
    let was = runner.server.dialogue.gui_state;
    runner.server.dialogue.gui_state = state;
    let now = runner.server.clock.world_time().unwrap_or((0, 0));
    let frame = runner.server.dialogue.frames;
    match (was != 0, state != 0) {
        (false, true) => {
            crate::dialogue_start::log(runner, format!("dialog state 0 -> 1 by {who} (frame {frame})"));
            runner.server.dialogue.hold = Some(StateHold { by: who.clone(), frame, at: now, stage: who, told: false });
            crate::combat::halt_stale_party_combat_for_dialog(runner);
            crate::party_world::pause_party_follow_for_dialog(runner);
        }
        (true, false) => {
            let held = runner.server.dialogue.hold.take();
            let text = match &held {
                Some(h) => format!("held by {} since frame {} ({} frames, {} ms of game time)", h.by, h.frame, frame.saturating_sub(h.frame), runner.server.clock.since(h.at)),
                None => "no holder was recorded (the state was set outside the writers that record one)".to_string(),
            };
            crate::dialogue_start::log(runner, format!("dialog state 1 -> 0 by {who} (frame {frame}): {text}"));
        }
        (true, true) => {
            if let Some(h) = runner.server.dialogue.hold.as_mut() {
                h.stage = who;
            }
        }
        (false, false) => {}
    }
}

/// What holds the dialog state now, for a refusal's or the watchdog's line: who took it and since which frame, what the
/// holder did last, and what is visibly behind it (the conversation the window shows, or the objects with a conversation
/// action still queued, or nothing).
pub fn hold_text(runner: &Runner) -> String {
    let d = &runner.server.dialogue;
    let held = match &d.hold {
        Some(h) => {
            let stage = if h.stage == h.by { String::new() } else { format!("; its last step: {}", h.stage) };
            format!("held by {} since frame {} ({} frames, {} ms of game time ago{stage})", h.by, h.frame, d.frames.saturating_sub(h.frame), runner.server.clock.since(h.at))
        }
        None => "no holder was recorded".to_string(),
    };
    let behind = match running(runner) {
        Some(owner) => {
            let resref = d.owned(owner).map(|c| c.resref.clone()).unwrap_or_default();
            format!("conversation {resref} of {} is up", crate::dialogue_start::describe(runner, owner))
        }
        None => {
            let queued = queued_conversation_actions(runner);
            if queued.is_empty() {
                "no conversation is up and no conversation action is queued".to_string()
            } else {
                format!("no conversation is up; a conversation action is queued on {}", queued.iter().map(|&id| crate::dialogue_start::describe(runner, id)).collect::<Vec<_>>().join(", "))
            }
        }
    };
    format!("{held}; {behind}")
}

/// The objects with an ActionStartConversation action (0x18) in their queue, in id order.
pub fn queued_conversation_actions(runner: &Runner) -> Vec<u32> {
    // An object that is gone keeps its queue in `states` and runs none of it (the engine frees the nodes in ~CSWSObject
    // without ClearAction): it is not something that will start a conversation.
    let mut ids: Vec<u32> = runner
        .server
        .states
        .iter()
        .filter(|(id, s)| s.actions.nodes.iter().any(|n| n.kind == tsl_nwscript::commands::actions::kind::DIALOG_OBJECT) && runner.object_kind(**id).is_some())
        .map(|(&id, _)| id)
        .collect();
    ids.sort_unstable();
    ids
}

/// How long (ms of game time) the dialog state may stay 1 with no conversation window up before the watchdog says so: a start
/// walks into range and waits for the client (a few seconds at most) and a window stays up as long as the player reads, so
/// a minute with no window is a state held by something that has not started its conversation or is gone.
pub const STUCK_MS: u32 = 60_000;

/// The watchdog (once a server frame, cheap until the state has been held for `STUCK_MS`): the dialog state is 1 and has been
/// for a minute with no conversation up. It says, once per hold, who took it and since which frame, and what is behind it:
/// no queued ActionStartConversation anywhere (the caller was destroyed with it queued, or the state was written by
/// something that never lets go), or an action that is queued and has not started. the engine has no timer for it (CGuiInGame
/// is only written by the calls `set_gui_state` names), so this only says what a player would meet: every later
/// ActionStartConversation refused.
pub fn watch_gui_state(runner: &mut Runner) {
    if runner.server.dialogue.gui_state == 0 {
        return;
    }
    // Looked at in place: the holder (its texts) is not cloned every frame the state is 1.
    let Some(at) = runner.server.dialogue.hold.as_ref().filter(|h| !h.told).map(|h| h.at) else { return };
    if runner.server.clock.since(at) < STUCK_MS || running(runner).is_some() {
        return;
    }
    if let Some(h) = runner.server.dialogue.hold.as_mut() {
        h.told = true;
    }
    let text = hold_text(runner);
    crate::dialogue_start::log(runner, format!("dialog state STUCK at 1 for {} ms with no conversation window up: {text}", runner.server.clock.since(at)));
}

/// Keeps ambient non-participant bystander NPCs (e.g. random-walking Telos citizens) from clipping
/// into and getting stuck inside the player character's or active speaker's model during dialogue.
pub fn separate_dialogue_bystanders(runner: &mut Runner) {
    if runner.server.dialogue.gui_state == 0 && runner.server.dialogue.gui_owner == 0 {
        return;
    }
    let pc = runner.server.party.controlled_creature();
    let owner = runner.server.dialogue.gui_owner;
    let mut protected: Vec<u32> = Vec::with_capacity(8);
    let mut protected_tags: Vec<Vec<u8>> = Vec::new();
    if pc != 0 && pc != INVALID_OBJECT {
        protected.push(pc);
    }
    for &m in &runner.server.party.creatures {
        if m != 0 && m != INVALID_OBJECT && !protected.contains(&m) {
            protected.push(m);
        }
    }
    if owner != 0 && owner != INVALID_OBJECT && !protected.contains(&owner) {
        protected.push(owner);
    }
    if owner != 0
        && let Some(d) = runner.server.dialogue.owned(owner)
    {
        // Never disrupt choreographed multi-NPC cutscenes or stunt dialogues.
        if d.get(Field::Cutscene) != 0 || !d.dlg.stunts.is_empty() {
            return;
        }
        let mut extras = vec![d.get(Field::PcSpeaker), d.get(Field::Owner)];
        if let Some(ref shown) = d.shown {
            extras.push(shown.listener);
            extras.push(shown.speaker);
        }
        for extra in extras {
            if extra != 0 && extra != INVALID_OBJECT && !protected.contains(&extra) {
                protected.push(extra);
            }
        }
        for entry in &d.dlg.entries {
            if !entry.speaker.is_empty() && !protected_tags.iter().any(|t| t.eq_ignore_ascii_case(&entry.speaker)) {
                protected_tags.push(entry.speaker.clone());
            }
        }
    }

    let Some(area) = runner.server.area.as_ref() else { return };
    let mut anchors: Vec<[f32; 3]> = Vec::with_capacity(2);
    if pc != 0 && pc != INVALID_OBJECT
        && let Some(c) = area.creature(ObjectId(pc))
    {
        anchors.push(c.data.object.position());
    }
    if owner != 0 && owner != INVALID_OBJECT && owner != pc
        && let Some(c) = area.creature(ObjectId(owner))
    {
        anchors.push(c.data.object.position());
    }
    if anchors.is_empty() {
        return;
    }

    const MIN_SEP_XY: f32 = 0.95;
    const PUSH_TO_XY: f32 = 1.85;
    let mut moves: Vec<(u32, [f32; 3])> = Vec::new();
    for &oid in &area.list {
        let id = oid.0;
        if protected.contains(&id) {
            continue;
        }
        let Some(c) = area.creature(oid) else { continue };
        if c.data.party_member != 0 || runner.get_dead(id) {
            continue;
        }
        if protected_tags.iter().any(|t| c.data.object.tag.eq_ignore_ascii_case(t)) {
            continue;
        }
        // Only nudge ambient bystanders (idle or RANDOM_WALK); never strip scripted MOVE_TO_POINT.
        let scripted_mover = runner.server.state(id).is_some_and(|st| {
            st.actions.nodes.iter().any(|n| n.kind == tsl_nwscript::commands::actions::kind::MOVE_TO_POINT)
                && !st.actions.nodes.iter().any(|n| n.kind == tsl_nwscript::commands::actions::kind::RANDOM_WALK)
        });
        if scripted_mover {
            continue;
        }
        let pos = c.data.object.position();
        let overlapped = anchors.iter().copied().find(|a| {
            let dx = pos[0] - a[0];
            let dy = pos[1] - a[1];
            let dz = (pos[2] - a[2]).abs();
            dz < 1.5 && (dx * dx + dy * dy) < MIN_SEP_XY * MIN_SEP_XY
        });
        let Some(anchor) = overlapped else { continue };
        let dx = pos[0] - anchor[0];
        let dy = pos[1] - anchor[1];
        let len = (dx * dx + dy * dy).sqrt();
        let (ux, uy) = if len > 0.05 { (dx / len, dy / len) } else { (1.0, 0.0) };
        let diag = std::f32::consts::FRAC_1_SQRT_2;
        let dirs = [
            (ux, uy),
            ((ux - uy) * diag, (uy + ux) * diag),
            ((ux + uy) * diag, (uy - ux) * diag),
            (-uy, ux),
            (uy, -ux),
            ((-ux - uy) * diag, (-uy + ux) * diag),
            ((-ux + uy) * diag, (-uy - ux) * diag),
            (-ux, -uy),
        ];
        let walker = c.pathfind;
        let mut line_walker = walker;
        // Ignore creatures along the slide segment (the bystander starts overlapped with the PC!)
        // while strictly enforcing walkmesh boundaries (bar counters, walls, railings) and solid doors/placeables.
        line_walker.skip_creatures = true;
        let mut chosen: Option<[f32; 3]> = None;
        'search: for push_dist in [1.45f32, PUSH_TO_XY] {
            for (rx, ry) in dirs {
                let cand = [anchor[0] + rx * push_dist, anchor[1] + ry * push_dist, pos[2]];
                if let Ok(Some(safe)) = area.compute_safe_location(cand, 1.0, &walker, true) {
                    if (safe[2] - pos[2]).abs() >= 0.75 {
                        continue;
                    }
                    let clear_all = anchors.iter().all(|a| {
                        let sdx = safe[0] - a[0];
                        let sdy = safe[1] - a[1];
                        sdx * sdx + sdy * sdy >= (MIN_SEP_XY + 0.25) * (MIN_SEP_XY + 0.25)
                    });
                    if !clear_all {
                        continue;
                    }
                    if !area.walkmesh.rooms.is_empty() {
                        let mut objs = tsl_walkmesh::WalkerObjects { objects: area, walker: &line_walker };
                        let clear_line = tsl_walkmesh::test_direct_line(
                            &area.walkmesh,
                            pos,
                            safe,
                            line_walker.radius,
                            line_walker.height,
                            &mut objs,
                        ) == Ok(tsl_walkmesh::DirectLine::Clear);
                        if !clear_line {
                            continue;
                        }
                    }
                    chosen = Some(safe);
                    break 'search;
                }
            }
        }
        // Only relocate when compute_safe_location + walkmesh direct-line confirm a valid reachable spot on the
        // same side of every wall/bar counter — never teleport through bars, railings, or walls.
        // In synthetic walkmesh-less areas (`rooms.is_empty()`), fall back to the unobstructed push vector.
        let dest = chosen.or_else(|| {
            area.walkmesh.rooms.is_empty().then_some([
                anchor[0] + ux * PUSH_TO_XY,
                anchor[1] + uy * PUSH_TO_XY,
                anchor[2],
            ])
        });
        if let Some(dest) = dest {
            moves.push((id, dest));
        }
    }

    for (id, dest) in moves {
        runner.set_position(id, dest);
        // Cancel any in-progress ambient walk so the bystander does not walk straight back in.
        if let Some(st) = runner.server.states.get_mut(&id) {
            st.actions.nodes.retain(|n| n.kind != tsl_nwscript::commands::actions::kind::RANDOM_WALK);
            st.motion.path = None;
        }
    }
}

/// Rescues any pre-fix saved `g_gam_luxa` Gamorrean guard in `207tel` that `separate_dialogue_bystanders`
/// previously teleported across the Cantina bar counter behind `drdbar` (the bartender droid).
pub fn rescue_trapped_207tel_gamorreans(runner: &mut Runner) {
    let Some(area) = runner.server.area.as_ref() else {
        return;
    };
    if area.walkmesh.rooms.is_empty() {
        return;
    }
    let mut luxa_pos: Option<[f32; 3]> = None;
    let mut bar_droid_pos: Option<[f32; 3]> = None;
    let mut guards: Vec<(u32, [f32; 3], tsl_walkmesh::Walker)> = Vec::new();
    for &oid in &area.list {
        let Some(c) = area.creature(oid) else { continue };
        let tag = &c.data.object.tag;
        if tag.eq_ignore_ascii_case(b"207_luxa") {
            luxa_pos = Some(c.data.object.position());
        } else if tag.eq_ignore_ascii_case(b"drdbar") {
            bar_droid_pos = Some(c.data.object.position());
        } else if tag.eq_ignore_ascii_case(b"g_gam_luxa") && !runner.get_dead(oid.0) {
            guards.push((oid.0, c.data.object.position(), c.pathfind));
        }
    }
    let (Some(luxa), Some(bar_droid)) = (luxa_pos, bar_droid_pos) else {
        return;
    };
    const VANILLA_GUARD_POST: [f32; 3] = [8.285, -29.373, 10.2005];
    let mut rescues: Vec<(u32, [f32; 3])> = Vec::new();
    for (gid, pos, walker) in guards {
        let line_to_luxa = area.walkmesh.test_direct_line(pos, luxa, 0.3, walker.height);
        let line_to_bar = area.walkmesh.test_direct_line(pos, bar_droid, 0.3, walker.height);
        if line_to_luxa != Ok(tsl_walkmesh::DirectLine::Clear)
            && line_to_bar == Ok(tsl_walkmesh::DirectLine::Clear)
        {
            let dest = area
                .compute_safe_location(VANILLA_GUARD_POST, 2.0, &walker, true)
                .ok()
                .flatten()
                .filter(|&p| {
                    area.walkmesh.test_direct_line(p, luxa, 0.3, walker.height)
                        == Ok(tsl_walkmesh::DirectLine::Clear)
                })
                .unwrap_or(VANILLA_GUARD_POST);
            rescues.push((gid, dest));
        }
    }
    for (gid, dest) in rescues {
        runner.set_position(gid, dest);
    }
}

/// The owner of the conversation the GUI shows, if one runs.
pub fn running(runner: &Runner) -> Option<u32> {
    let owner = runner.server.dialogue.gui_owner;
    (owner != 0 && runner.server.dialogue.object(owner).dialog != 0).then_some(owner)
}

/// The player picks reply link `link` of the entry shown (CSWSObject::ReplyDialog(player,
/// link, 0, the current entry, 0) on the owner, as the GUI's HandleDialogSelection calls it).
pub fn reply(runner: &mut Runner, observer: &mut dyn Observer, owner: u32, player: u32, link: u32) -> u32 {
    let Some(d) = runner.server.dialogue.owned(owner) else { return 0 };
    let entry = d.get(Field::CurrentEntry);
    runner.server.dialogue.stats.replies_chosen += 1;
    // The window takes its replies down once one is picked.
    let handle = runner.server.dialogue.object(owner).dialog;
    if let Some(d) = runner.server.dialogue.dialogs.get_mut(&handle) {
        d.replies = None;
    }
    let mut h = SimHost { runner, observer, obj: owner, dialog: 0 };
    steps::reply_dialog(&mut h, player, link, 0, entry, 0)
}

/// CSWSObject::ReplyDialog(player, link, end, value, flag) on `owner` as the client's GUI calls it
/// `reply` as the window's GetReplyIndex answered it (-1 for a row past the list: HandleReply then ends the
/// conversation), `value` the panel's (the entry the list was for). The window's replies are taken down.
#[allow(clippy::too_many_arguments)]
pub fn reply_dialog(runner: &mut Runner, observer: &mut dyn Observer, owner: u32, player: u32, reply: i32, end: u32, value: u32, flag: u32) -> u32 {
    if runner.server.dialogue.owned(owner).is_none() {
        return 0;
    }
    runner.server.dialogue.stats.replies_chosen += 1;
    let handle = runner.server.dialogue.object(owner).dialog;
    if let Some(d) = runner.server.dialogue.dialogs.get_mut(&handle) {
        d.replies = None;
    }
    let mut h = SimHost { runner, observer, obj: owner, dialog: 0 };
    steps::reply_dialog(&mut h, player, reply as u32, end, value, flag)
}

/// SetDialogSkip: the player asks to skip the line.
pub fn skip(runner: &mut Runner, owner: u32) {
    runner.server.dialogue.object_mut(owner).skip = 1;
}

/// The client's main loop for conversations: UpdateDialog for the one the GUI shows, then
/// DeleteDialog for each object whose conversation finished.
pub fn update(runner: &mut Runner, observer: &mut dyn Observer) {
    if let Some(owner) = running(runner) {
        let mut h = SimHost { runner: &mut *runner, observer: &mut *observer, obj: owner, dialog: 0 };
        steps::update_dialog(&mut h);
    }
    close_finished(runner, observer);
}

pub fn close_finished(runner: &mut Runner, observer: &mut dyn Observer) {
    let finished: Vec<u32> = runner.server.dialogue.objects.iter().filter(|(_, o)| o.delete != 0).map(|(&id, _)| id).collect();
    for id in finished {
        let mut h = SimHost { runner: &mut *runner, observer: &mut *observer, obj: id, dialog: 0 };
        steps::delete_dialog(&mut h);
    }
}

/// `CSWSObject::~CSWSObject`: when an object that owns a live `CSWSDialog` is
/// destroyed (e.g. `203moza.dlg E27` `a_mozaleaves` calling `DestroyObject(OBJECT_SELF)` mid-node),
/// delete `m_pDialog` (`~CSWSDialog` -> `Cleanup` -> `CloseDialog`, without running `EndConversation`
/// or `EndConverAbort`) before removing the object from the area. Also clears stale `conversation`
/// participation when a non-owner participant is destroyed.
pub fn destroy_object(runner: &mut Runner, id: u32) {
    if runner.server.dialogue.object(id).dialog != 0 {
        let was_gui_owner = runner.server.dialogue.gui_owner == id;
        let mut quiet = crate::script::Quiet;
        let mut h = SimHost { runner: &mut *runner, observer: &mut quiet, obj: id, dialog: 0 };
        steps::delete_dialog(&mut h);
        if was_gui_owner && runner.server.dialogue.gui_state != 0 && running(runner).is_none() {
            set_gui_state(runner, 0, format!("DestroyObject of dialog owner {id:#x}"));
        }
    } else if runner.server.dialogue.object(id).conversation != INVALID_OBJECT {
        runner.server.dialogue.object_mut(id).conversation = INVALID_OBJECT;
    }
}

/// AIActionResumeDialog: the object's conversation goes on, when the
/// ActionResumeConversation action reaches the front of its queue (run.rs).
pub fn resume(runner: &mut Runner, id: u32) {
    runner.server.dialogue.object_mut(id).paused = 0;
}

/// The action queue's conversations (`run::Conversations`): AIActionDialogObject
/// tsl-actions' lift over the simulation (interact.rs): the walk into range, then the dialogue
/// event to the target (`dialogue_event`). The client's side (the GUI's dialog state, a
/// cutscene's fade and its party's places) isn't modelled.
pub struct SimConversations;

impl crate::run::Conversations for SimConversations {
    fn start(&mut self, runner: &mut Runner, speaker: u32, node: &crate::actions::Node, observer: &mut dyn Observer) -> tsl_nwscript::commands::actions::Outcome {
        runner.interact(speaker, node, crate::interact::Handler::DialogObject, observer)
    }
}

/// What a dialogue window would show now.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub owner: u32,
    pub resref: String,
    /// The entry shown: index, speaker and listener (server ids), the speaker's tag, its text.
    pub entry: Option<(u32, u32, u32, String, String)>,
    /// The replies offered: (link, reply index, text, live: false greyed out).
    pub replies: Vec<(u32, u32, String, bool)>,
    /// The conversation ends after the reply (or with none).
    pub ending: bool,
    /// A delay or a pause runs: the next line hasn't gone out yet.
    pub waiting: bool,
}

/// The conversation the GUI shows, as a dialogue window would draw it.
pub fn view(runner: &mut Runner) -> Option<View> {
    let owner = running(runner)?;
    let d = runner.server.dialogue.owned(owner)?.clone();
    let gender = d.get(Field::Language) as u8;
    let entry = d.shown.as_ref().map(|s| {
        let text = tsl_dialogue::text::display(&node_text(runner, &d.dlg, NodeAt::Entry(s.entry), gender));
        let tag = tag_of(runner, s.speaker).map(|t| t.iter().map(|&b| b as char).collect()).unwrap_or_default();
        (s.entry, s.speaker, s.listener, tag, text)
    });
    let mut replies = Vec::new();
    let mut ending = false;
    if let Some(r) = &d.replies {
        ending = r.ended != 0;
        for (i, &link) in r.links.iter().enumerate() {
            if link < 0 {
                continue;
            }
            let reply = d.dlg.link(tsl_dialogue::LinkAt::Entry(r.entry, link as u32)).map_or(u32::MAX, |l| l.index);
            let text = tsl_dialogue::text::display(&node_text(runner, &d.dlg, NodeAt::Reply(reply), gender));
            replies.push((link as u32, reply, text, (i as u32) < r.active));
        }
    }
    let o = runner.server.dialogue.object(owner);
    let waiting = o.pending != 0 || o.paused != 0;
    Some(View { owner, resref: d.resref.clone(), entry, replies, ending, waiting })
}

/// Runs the conversation the GUI shows until there is something for the player (replies
/// offered), it ends, or `limit_ms` of game time pass: the world runs on in frames of 100 ms
/// (events fall due, a DelayCommand'ed ActionResumeConversation arrives), the main loop
/// updates the conversation after each. With `skip`, the player clicks through each line
/// (SetDialogSkip: a Skippable dialogue's line that isn't NodeUnskippable ends at once). The
/// game time it took, in ms.
pub fn advance(runner: &mut Runner, observer: &mut dyn Observer, skip: bool, limit_ms: u32) -> u32 {
    let mut elapsed = 0;
    loop {
        let Some(owner) = running(runner) else {
            update(runner, observer);
            return elapsed;
        };
        if offered(runner, owner) {
            return elapsed;
        }
        if skip {
            self::skip(runner, owner);
        }
        update(runner, observer);
        if running(runner).is_none_or(|o| offered(runner, o)) {
            update(runner, observer);
            return elapsed;
        }
        if elapsed >= limit_ms {
            return elapsed;
        }
        runner.frame(100_000, observer);
        elapsed += 100;
    }
}

impl Dialogues {
    /// Rebinds any active conversation referencing `old` as a player/PC speaker to `new`
    /// after `SwitchPlayerCharacter` replaces the controlled player creature mid-conversation.
    pub fn rebind_player_creature(&mut self, old: u32, new: u32) {
        if old == new || new == INVALID_OBJECT {
            return;
        }
        if self.last_pc_speaker == Some(old) {
            self.last_pc_speaker = Some(new);
        }
        let mut moved_owner = None;
        for dialog in self.dialogs.values_mut() {
            let owner = dialog.get(Field::Owner);
            for p in &mut dialog.players {
                if p.object == old {
                    p.object = new;
                    moved_owner = Some(owner);
                }
            }
            if dialog.get(Field::PcSpeaker) == old {
                dialog.fields.insert(Field::PcSpeaker, new);
            }
            if let Some(s) = dialog.shown.as_mut() {
                if s.speaker == old {
                    s.speaker = new;
                }
                if s.listener == old {
                    s.listener = new;
                }
            }
        }
        let old_conv = self.objects.get(&old).map_or(INVALID_OBJECT, |o| o.conversation);
        if old_conv != INVALID_OBJECT && old_conv != old {
            self.object_mut(old).conversation = INVALID_OBJECT;
            self.object_mut(new).conversation = old_conv;
        } else if let Some(owner) = moved_owner
            && owner != INVALID_OBJECT
            && owner != old
        {
            self.object_mut(new).conversation = owner;
        }
    }
}

/// Rebinds any active conversation referencing `old` as a player/PC speaker to `new`
/// after `SwitchPlayerCharacter` replaces the controlled player creature mid-conversation.
pub fn rebind_player_creature(runner: &mut Runner, old: u32, new: u32) {
    runner.server.dialogue.rebind_player_creature(old, new);
}

/// Diagnostic breakdown of why `owner`'s conversation is currently delayed (`DelayWhy::holding`).
/// Temporarily clears `skip` while querying so inspection has no side effects.
pub fn delay_why(runner: &mut Runner, observer: &mut dyn Observer, owner: u32) -> Option<tsl_dialogue::timing::DelayWhy> {
    let saved_skip = runner.server.dialogue.object(owner).skip;
    runner.server.dialogue.object_mut(owner).skip = 0;
    let mut h = SimHost { runner, observer, obj: owner, dialog: 0 };
    let res = h.nested(owner, |h, d| timing::is_dialog_delay_why(h, d));
    h.runner.server.dialogue.object_mut(owner).skip = saved_skip;
    res
}

/// Replies are offered and nothing waits to go out.
fn offered(runner: &Runner, owner: u32) -> bool {
    runner.server.dialogue.owned(owner).is_some_and(|d| d.replies.is_some()) && runner.server.dialogue.object(owner).pending == 0
}

// --- the engine functions conversations own --------------------------------------------------------

fn int(args: &[Value], i: usize) -> Option<i32> {
    match args.get(i)? {
        Value::Int(v) => Some(*v),
        _ => None,
    }
}

fn object(args: &[Value], i: usize) -> Option<u32> {
    match args.get(i)? {
        Value::Object(v) => Some(*v),
        _ => None,
    }
}

fn ints(v: i32) -> Answer {
    Answer::Push(vec![Value::Int(v)])
}

/// The engine functions this module answers (None: not one of them, or arguments of other
/// types), for the running script's host.
pub fn answer(host: &mut crate::host::Host<'_>, name: &str, args: &[Value]) -> Option<Answer> {
    use tsl_nwscript::commands::conversation::Started;
    let me = host.self_object;
    Some(match name {
        // The VM's parameters, as the last (a dialogue's node or link) set them.
        "GetScriptParameter" => {
            let n = int(args, 0)?;
            let s = &host.runner.server;
            ints(if (1..=5).contains(&n) { s.script_params[n as usize - 1] } else { 0 })
        }
        "GetScriptStringParameter" => Answer::Push(vec![Value::String(host.runner.server.script_string.iter().map(|&b| b as char).collect())]),
        // BeginConversation: tsl-nwscript's conversation lift over this module's world.
        "BeginConversation" => {
            let (code, push) = begin_call(&mut *host.runner, &mut *host.observer, me, args);
            if code != 0 {
                return Some(Answer::Fail(code));
            }
            Answer::Push(push.into_iter().collect())
        }
        // ActionStartConversation: dialogue_start.rs.
        "ActionStartConversation" => match crate::dialogue_start::action_start_conversation(&mut *host.runner, &mut *host.observer, me, args) {
            Started::Failed(code) => Answer::Fail(code),
            // The call adds nothing in these cases and the script goes on: say why.
            refused @ (Started::PartyDown | Started::DialogState | Started::NoCaller | Started::NotCommandable) => {
                let (target, resref) = (object(args, 0).unwrap_or(INVALID_OBJECT), args.get(1).and_then(|v| if let Value::String(s) = v { Some(s.as_str()) } else { None }).unwrap_or(""));
                let why = match refused {
                    Started::PartyDown => "the whole client party is down",
                    Started::DialogState => "the GUI's dialog state is not 0 (a conversation is starting or showing): the game's own end, queues the dialog action only while CGuiInGame is 0, so the script's bark or conversation does not come",
                    Started::NoCaller => "the script's OBJECT_SELF is not an object",
                    _ => "the caller does not take commands",
                };
                host.runner.server.dialogue.notes.push(Note::Problem(format!("ActionStartConversation by {me:#x} with {target:#x} \"{resref}\" in {} queued nothing: {why}", host.script)));
                Answer::Push(Vec::new())
            }
            _ => Answer::Push(Vec::new()),
        },
        // The object's conversation owner is in its own conversation.
        "GetIsInConversation" => {
            let id = object(args, 0)?;
            let owner = host.runner.server.dialogue.object(id).conversation;
            let value = owner != INVALID_OBJECT && host.runner.object_kind(owner).is_some() && host.runner.server.dialogue.object(owner).conversation == owner;
            ints(value as i32)
        }
        "GetIsConversationActive" => ints(running(host.runner).is_some() as i32),
        "GetPCSpeaker" => {
            let active = running(host.runner)
                .and_then(|owner| host.runner.server.dialogue.owned(owner))
                .map(|d| d.get(Field::PcSpeaker))
                .filter(|&id| id != INVALID_OBJECT);
            let speaker = active.unwrap_or_else(|| {
                host.runner
                    .server
                    .dialogue
                    .last_pc_speaker
                    .filter(|&id| id != INVALID_OBJECT && host.runner.object_kind(id).is_some())
                    .unwrap_or(INVALID_OBJECT)
            });
            Answer::Push(vec![Value::Object(speaker)])
        }
        "GetLastSpeaker" | "GetListenPatternNumber" | "GetMatchedSubstring" | "GetMatchedSubstringsCount" if host.runner.server.dialogue.object(me).listen_unknown => {
            Answer::NotModelled("a broadcast the simulation doesn't model reached the object")
        }
        "GetLastSpeaker" => Answer::Push(vec![Value::Object(host.runner.server.dialogue.object(me).last_speaker)]),
        "GetListenPatternNumber" => ints(host.runner.server.dialogue.object(me).listen_number),
        "GetMatchedSubstringsCount" => ints(if host.runner.object_kind(me).is_some() { host.runner.server.dialogue.object(me).matched.len() as i32 } else { 0 }),
        "GetMatchedSubstring" => {
            let n = int(args, 0)?;
            let text = if host.runner.object_kind(me).is_some() { usize::try_from(n).ok().and_then(|k| host.runner.server.dialogue.object(me).matched.get(k).cloned()) } else { None };
            Answer::Push(vec![Value::String(text.unwrap_or_default().iter().map(|&b| b as char).collect())])
        }
        // ActionPauseConversation: at once, for a living caller that takes commands
        // (mirrors AIActionPauseDialog / AIActionResumeDialog's `object_down` guard so dead
        // creatures never deadlock `paused = 1`).
        "ActionPauseConversation" => {
            if host.runner.object_kind(me).is_some()
                && !host.runner.dead_or_dying(me)
                && host.runner.server.state(me).is_none_or(|s| s.commandable)
            {
                host.runner.server.dialogue.object_mut(me).paused = 1;
            }
            Answer::Push(Vec::new())
        }
        // Client-only stealth/character-switch dialog flags (SetDialogPlaceableCamera and
        // HoldWorldFadeInForDialog fall through to host.rs -> cutscene::Cutscene::routine).
        "SetKeepStealthInDialog" | "CancelPostDialogCharacterSwitch" => Answer::Push(Vec::new()),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn object_fields_start_outside_any_conversation() {
        let o = ObjectFields::default();
        assert_eq!((o.dialog, o.conversation, o.last_speaker), (0, INVALID_OBJECT, INVALID_OBJECT));
    }

    #[test]
    fn rebind_player_creature_updates_active_dialog_players_pc_speaker_and_owner_link() {
        let mut d = Dialogues::default();
        let owner = 0x42;
        let old_pc = 0x7fff_ffff;
        let new_pc = 0x1fe;
        let mut dlg = Dialog::new("fuelcon", empty_dlg());
        dlg.fields.insert(Field::Owner, owner);
        dlg.fields.insert(Field::PcSpeaker, old_pc);
        dlg.players.push(Player { player: PLAYER, object: old_pc, language: 0 });
        dlg.shown = Some(Shown { entry: 0, speaker: owner, listener: old_pc });
        d.dialogs.insert(1, dlg);
        d.object_mut(old_pc).conversation = owner;

        d.rebind_player_creature(old_pc, new_pc);

        let after = d.dialogs.get(&1).unwrap();
        assert_eq!(after.players[0].object, new_pc);
        assert_eq!(after.get(Field::PcSpeaker), new_pc);
        assert_eq!(after.shown.as_ref().unwrap().listener, new_pc);
        assert_eq!(d.object(old_pc).conversation, INVALID_OBJECT);
        assert_eq!(d.object(new_pc).conversation, owner);
    }

    #[test]
    fn destroy_object_of_live_dialog_owner_cleans_up_conversation_without_softlock() {
        let mut r = Runner::new(
            crate::server::Server::blank_for_test(),
            tsl_nwscript::nss::Definitions { functions: Vec::new(), constants: Vec::new(), engine_types: Vec::new() },
        );
        let masks = tsl_walkmesh::MaterialMasks { walkable: 0, walk_check: 0, line_of_sight: 0, all: 0 };
        let walkmesh = tsl_walkmesh::Area::new(&tsl_formats::lyt::Layout::default(), tsl_walkmesh::SurfaceMaterials::from_masks(masks), |_| Ok(None)).unwrap();
        let mut area = crate::area::Area::new(tsl_world::Area::new(ObjectId(1)), walkmesh);

        let pc = 0x7fff_ffffu32;
        let moza = 0x2au32;
        let bystander = 0x2bu32;
        for id in [pc, moza, bystander] {
            let mut c = tsl_world::Creature::new(ObjectId(id));
            if id == pc {
                c.stats.is_pc = 1;
            }
            area.objects.insert(ObjectId(id), Thing::Creature(Box::new(crate::area::Creature { data: c, pathfind: tsl_walkmesh::Walker::new(id, 0.4, 0.4, 1.8) })));
            area.list.push(ObjectId(id));
        }
        r.server.area = Some(area);
        r.server.party.creatures = vec![pc];
        r.server.party.npcs = vec![-1];
        r.server.ai.set_level(moza, 4);

        // Live conversation owned by `moza` (as in `203moza.dlg E27` / `207tel/benok.dlg E13`),
        // with `paused = 1`, `gui_state = 1`, `EndConversation`/`EndConverAbort` set.
        let mut raw_dlg = empty_dlg();
        raw_dlg.end_conversation = *b"should_not_run\0\0";
        raw_dlg.end_abort = *b"should_not_run\0\0";
        let mut dlg = Dialog::new("203moza", raw_dlg);
        dlg.fields.insert(Field::Owner, moza);
        dlg.fields.insert(Field::PcSpeaker, pc);
        dlg.fields.insert(Field::OwnerAiLevel, 2);
        dlg.players.push(Player { player: PLAYER, object: pc, language: 0 });
        dlg.speakers.push((bystander, b"bystander".to_vec()));
        r.server.dialogue.dialogs.insert(1, dlg);
        r.server.dialogue.gui_owner = moza;
        r.server.dialogue.gui_state = 1;
        {
            let o = r.server.dialogue.object_mut(moza);
            o.dialog = 1;
            o.conversation = moza;
            o.paused = 1;
        }
        r.server.dialogue.object_mut(pc).conversation = moza;
        r.server.dialogue.object_mut(bystander).conversation = moza;

        // Destroying a non-owner participant clears its participation without closing the owner's dialog.
        r.destroy(bystander);
        assert_eq!(r.server.dialogue.object(bystander).conversation, INVALID_OBJECT);
        assert_eq!(running(&r), Some(moza));
        assert_eq!(r.server.dialogue.gui_state, 1);

        // Destroying the conversation owner (`CSWSObject::~CSWSObject`) must delete `m_pDialog`,
        // run `Cleanup` (`CloseDialog` + `Leave`), restore `gui_state = 0`, and NOT run end scripts.
        r.destroy(moza);
        assert_eq!(running(&r), None, "destroyed owner must not remain running");
        assert_eq!(r.server.dialogue.gui_state, 0, "CloseDialog must clear gui_state");
        assert_eq!(r.server.dialogue.gui_owner, 0, "FreeDialog must clear gui_owner");
        assert_eq!(r.server.dialogue.object(moza).dialog, 0);
        assert_eq!(r.server.dialogue.object(pc).conversation, INVALID_OBJECT, "PC must leave conversation");
        assert!(r.server.dialogue.dialogs.is_empty(), "dialog entry must be freed");
        assert!(r.creature_of(moza).is_none());
        assert_eq!(r.stats.runs, 0, "~CSWSObject deletes m_pDialog without running EndConversation/EndConverAbort");
    }

    #[test]
    fn cutscene_camera_and_fade_routines_are_not_shadowed_and_combat_dialogue_invariants_hold() {
        // Pure-offline check: negative HP stored in u32 (`-11i32 as u32`) must evaluate `< 1` when cast to i32.
        let dead_hp: u32 = (-11i32) as u32;
        assert!((dead_hp as i32) < 1);

        // Full sim checks when the game install is available (also exercised by `redemption --audit-world`).
        let Some((mut r, mut lenient)) = crate::test_world::new_game() else { return };
        let pc = player_creature(&r);
        let npc = crate::test_world::outsider(&r);

        // 1. SetDialogPlaceableCamera & HoldWorldFadeInForDialog reach cutscene::Cutscene::routine.
        r.server.dialogue.gui_state = 1;
        let _ = r.engine_call("SetDialogPlaceableCamera", &[Value::Int(7)], pc);
        assert!(!r.server.cutscene.camera.is_empty(), "SetDialogPlaceableCamera must not be shadowed");
        let _ = r.engine_call("HoldWorldFadeInForDialog", &[], pc);
        assert!(r.server.cutscene.hold_world_fade, "HoldWorldFadeInForDialog must not be shadowed");

        // 2. ClearAllActions resets DIALOG_50 (paused) when clearing a queued ActionResumeConversation.
        let _ = r.engine_call("ActionPauseConversation", &[], npc);
        let _ = r.engine_call("ActionResumeConversation", &[], npc);
        assert_eq!(r.server.dialogue.object(npc).paused, 1);
        r.clear_all_actions(npc, true);
        assert_eq!(r.server.dialogue.object(npc).paused, 0, "ClearAllActions must clear DIALOG_50");

        // 2b. GetPCSpeaker remembers the last valid PC speaker after a conversation closes (needed
        // by delayed follow-ups like Peragus hololog `a_medlogdlg_fire` / `a_atrend3`).
        r.server.dialogue.last_pc_speaker = Some(pc);
        assert_eq!(r.engine_call("GetPCSpeaker", &[], npc), Answer::Push(vec![Value::Object(pc)]));

        // 2c. ActionPauseConversation on a dead creature must not set paused = 1 (AIActionResumeDialog
        // refuses dead creatures, so setting paused = 1 would permanently deadlock).
        if let Some(area) = r.server.area.as_mut()
            && let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(npc))
        {
            c.data.object.current_hp = 0;
        }
        let _ = r.engine_call("ActionPauseConversation", &[], npc);
        assert_eq!(r.server.dialogue.object(npc).paused, 0, "dead creature must not pause conversation");
        if let Some(area) = r.server.area.as_mut()
            && let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(npc))
        {
            c.data.object.current_hp = c.data.object.max_hp.max(10);
        }

        // 3. SurrenderToEnemies, SurrenderByFaction, AdjustReputation, ChangeFaction, CutsceneAttack,
        // CreatureFlourishWeapon, and ResetCreatureAILevel all execute cleanly without NotModelled.
        if let Some(area) = r.server.area.as_mut()
            && let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(npc))
        {
            c.data.stats.faction = 1;
        }
        crate::combat::enter_combat(&mut r, npc, &mut lenient);
        crate::combat::set_combat_state(&mut r, npc, 1, 1, 0, &mut lenient);
        let a1 = r.engine_call("SurrenderToEnemies", &[], npc);
        assert!(!matches!(a1, Answer::NotModelled(_)), "SurrenderToEnemies: {a1:?}");
        assert!(!crate::combat::in_combat(&r, npc), "SurrenderToEnemies must stop combat");

        let a2 = r.engine_call("SurrenderByFaction", &[Value::Int(1), Value::Int(5)], pc);
        assert!(!matches!(a2, Answer::NotModelled(_)), "SurrenderByFaction: {a2:?}");
        let a3 = r.engine_call("AdjustReputation", &[Value::Object(pc), Value::Object(npc), Value::Int(10)], pc);
        assert!(!matches!(a3, Answer::NotModelled(_)), "AdjustReputation: {a3:?}");
        let a4 = r.engine_call("ChangeFaction", &[Value::Object(npc), Value::Object(pc)], pc);
        assert!(!matches!(a4, Answer::NotModelled(_)), "ChangeFaction: {a4:?}");
        let a5 = r.engine_call("CreatureFlourishWeapon", &[Value::Object(pc)], pc);
        assert!(!matches!(a5, Answer::NotModelled(_)), "CreatureFlourishWeapon: {a5:?}");
        let a6 = r.engine_call("ResetCreatureAILevel", &[Value::Object(npc)], pc);
        assert!(!matches!(a6, Answer::NotModelled(_)), "ResetCreatureAILevel: {a6:?}");

        // 4. DestroyObject of caller with queued DIALOG_OBJECT releases gui_state.
        r.server.dialogue.gui_state = 0;
        let _ = r.engine_call("ActionStartConversation", &[Value::Object(pc), Value::String(String::new()), Value::Int(0)], npc);
        assert_eq!(r.server.dialogue.gui_state, 1);
        r.destroy(npc);
        assert_eq!(r.server.dialogue.gui_state, 0);

        // 5. ChangeObjectAppearance updates stats and appearance row (e.g. Kreia row 627 in 153har).
        let a7 = r.engine_call("ChangeObjectAppearance", &[Value::Object(pc), Value::Int(627)], pc);
        assert!(!matches!(a7, Answer::NotModelled(_)), "ChangeObjectAppearance: {a7:?}");
        let pc_c = r.creature_of(pc).expect("pc exists");
        assert_eq!(pc_c.data.stats.appearance_type, 627);
        assert_eq!(pc_c.data.appearance.appearance_type, 627);

        // 6. Wait::Animation tracks dialogue.client.anim_playing independently of voice_playing.
        r.server.dialogue.client.voice_playing = false;
        r.server.dialogue.client.anim_playing = true;
        {
            let mut h = SimHost { runner: &mut r, observer: &mut lenient, obj: pc, dialog: 0 };
            assert_eq!(h.client_waits(tsl_dialogue::Wait::Animation), 1);
        }
        r.server.dialogue.client.voice_playing = true;
        r.server.dialogue.client.anim_playing = false;
        {
            let mut h = SimHost { runner: &mut r, observer: &mut lenient, obj: pc, dialog: 0 };
            assert_eq!(h.client_waits(tsl_dialogue::Wait::Animation), 0);
        }

        // 7. With tracks_anims enabled, an undrained WaitFlags & 4 entry in gui_feed holds Wait::Animation
        // so server-side ObjSendReplies cannot skip a cutscene animation on Frame 0 before PlayUi drains it.
        r.server.dialogue.client.tracks_anims = true;
        let mut entry_gui = tsl_dialogue::EntryGui::default();
        entry_gui.wait_flags = 4;
        r.server.dialogue.gui_feed.get_or_insert_with(Default::default).push_back(GuiArrival::Entry { owner: pc, handle: 0, entry: 12, gui: Box::new(entry_gui) });
        {
            let mut h = SimHost { runner: &mut r, observer: &mut lenient, obj: pc, dialog: 0 };
            assert_eq!(h.client_waits(tsl_dialogue::Wait::Animation), 1);
        }
        r.server.dialogue.gui_feed = None;
        r.server.dialogue.client.tracks_anims = false;

        // 8. CreatureFlourishWeapon emits client_power_items for equipped weapons even on neutral actors.
        if let Some(area) = r.server.area.as_mut()
            && let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(pc))
        {
            c.data.stats.faction = 5;
            c.data.equipment.push((0x10, tsl_world::item::Item::new(ObjectId(0x999))));
        }
        r.server.client_power_items.clear();
        let a8 = r.engine_call("CreatureFlourishWeapon", &[Value::Object(pc)], pc);
        assert!(!matches!(a8, Answer::NotModelled(_)), "CreatureFlourishWeapon neutral: {a8:?}");
        assert!(r.server.client_power_items.contains(&(pc, 0x10, true)), "CreatureFlourishWeapon must emit PowerItem for equipped rhand weapon");

        // 9. Static = 1 placeables (e.g. `invis_reaction` for `000react.dlg`) are never in `d.client_objects`
        // and must be treated as ready via the age rule, while dynamic (`Static = 0`) placeables still wait.
        let static_plc = 0x400u32;
        let dyn_plc = 0x401u32;
        if let Some(area) = r.server.area.as_mut() {
            let mut p_static = tsl_world::Placeable::new(ObjectId(static_plc));
            p_static.is_static = 1;
            let mut p_dyn = tsl_world::Placeable::new(ObjectId(dyn_plc));
            p_dyn.is_static = 0;
            area.objects.insert(ObjectId(static_plc), Thing::Placeable(Box::new(p_static)));
            area.objects.insert(ObjectId(dyn_plc), Thing::Placeable(Box::new(p_dyn)));
        }
        r.server.dialogue.client_known_below = 0x500;
        r.server.dialogue.client_objects = Some(std::collections::HashSet::new());
        {
            let mut h = SimHost { runner: &mut r, observer: &mut lenient, obj: static_plc, dialog: 0 };
            assert!(h.client_object_ready(static_plc), "Static = 1 placeable must not hang in dialogue status 10");
            assert!(!h.client_object_ready(dyn_plc), "Dynamic Static = 0 placeable must still wait for client 'A'");
        }
        r.server.dialogue.client_objects = None;
    }

    #[test]
    fn dialogue_separates_overlapped_bystander_npcs_and_pauses_random_walk() {
        let mut s = crate::server::Server::blank_for_test();
        let pc = 0x10u32;
        let speaker = 0x20u32;
        let bystander = 0x30u32;
        s.party.creatures.push(pc);
        let masks = tsl_walkmesh::MaterialMasks { walkable: 0, walk_check: 0, line_of_sight: 0, all: 0 };
        let walkmesh = tsl_walkmesh::Area::new(
            &tsl_formats::lyt::Layout::default(),
            tsl_walkmesh::SurfaceMaterials::from_masks(masks),
            |_| Ok(None),
        )
        .unwrap();
        let mut area = crate::area::Area::new(tsl_world::Area::new(ObjectId(1)), walkmesh);
        for (id, pos, is_party) in [
            (pc, [5.0f32, 5.0, 0.0], 1u32),
            (speaker, [7.2, 5.0, 0.0], 0),
            (bystander, [5.15, 5.10, 0.0], 0), // clipped right inside PC model!
        ] {
            let mut c = tsl_world::Creature::new(ObjectId(id));
            c.party_member = is_party;
            c.object.set_position(pos.map(f32::to_bits), true);
            c.object.set_current_hp(30);
            area.objects.insert(
                ObjectId(id),
                Thing::Creature(Box::new(crate::area::Creature {
                    data: c,
                    pathfind: tsl_walkmesh::Walker::new(id, 0.4, 0.4, 1.8),
                })),
            );
            area.list.push(ObjectId(id));
        }
        s.area = Some(area);
        let mut r = Runner::new(
            s,
            tsl_nwscript::nss::Definitions { functions: Vec::new(), constants: Vec::new(), engine_types: Vec::new() },
        );
        r.server.dialogue.gui_state = 1;
        r.server.dialogue.gui_owner = speaker;
        r.queue_mut(bystander).add(
            tsl_nwscript::commands::actions::kind::RANDOM_WALK,
            1,
            Vec::new(),
        );

        // Random walk must pause quietly while dialogue is up.
        let rw_node = r.server.state(bystander).unwrap().actions.nodes[0].clone();
        assert_eq!(r.random_walk(bystander, &rw_node), tsl_nwscript::commands::actions::Outcome::InProgress);

        // Bystander guard must push the overlapped Telos NPC clear of PC while leaving speaker untouched.
        separate_dialogue_bystanders(&mut r);
        let pc_pos = r.creature_of(pc).unwrap().data.object.position();
        let sp_pos = r.creature_of(speaker).unwrap().data.object.position();
        let by_pos = r.creature_of(bystander).unwrap().data.object.position();
        let dist_xy = ((by_pos[0] - pc_pos[0]).powi(2) + (by_pos[1] - pc_pos[1]).powi(2)).sqrt();
        assert!(dist_xy >= 1.2, "overlapped bystander must be pushed clear of PC, dist={dist_xy:.2}");
        assert_eq!(sp_pos, [7.2, 5.0, 0.0], "dialogue speaker must remain untouched");
        assert!(
            r.server.state(bystander).unwrap().actions.nodes.is_empty(),
            "bystander ambient random-walk queue must be cleared so it doesn't walk back in"
        );
    }

    #[test]
    fn dialogue_bystander_separation_never_pushes_luxa_gamorrean_behind_207tel_bar_and_rescues_saved_guards() {
        let game = [
            std::env::var_os("REDEMPTION_GAME_DIR").map(std::path::PathBuf::from),
            std::env::var_os("TSL_GAME_DIR").map(std::path::PathBuf::from),
            Some(std::path::PathBuf::from(r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II")),
        ]
        .into_iter()
        .flatten()
        .find(|p| p.join("chitin.key").exists());
        let Some(game) = game else { return };
        let defs = crate::script::definitions(&game).expect("nwscript defs");
        let mut server = crate::server::Server::load_module(&game, "207tel").expect("load 207tel");
        let pc_id = server.ids.allocate(false);
        let mut pc = tsl_world::Creature::new(pc_id);
        pc.object.tag = b"exile_pc".to_vec();
        pc.stats.is_pc = 1;
        pc.player_created = 1;
        pc.party_member = 1;
        pc.object.max_hp = 100;
        pc.object.current_hp = 100;
        // Stand right between Luxa (7.25, -30.32) and her bar-side Gamorrean guard (8.285, -29.373),
        // so the direct push vector points straight toward the bar counter & barback cavity!
        pc.object.set_position([7.85f32, -29.75, 10.2005].map(f32::to_bits), false);
        server.register_creature(pc, None);
        server.party.creatures.push(pc_id.0);
        server.party.controlled = Some(pc_id.0);

        let mut r = Runner::new(server, defs);
        let (luxa_id, drdbar_pos, guard_id) = {
            let area = r.server.area.as_ref().unwrap();
            let mut luxa = None;
            let mut bar = None;
            let mut bar_guard = None;
            for &oid in &area.list {
                let Some(c) = area.creature(oid) else { continue };
                if c.data.object.tag.eq_ignore_ascii_case(b"207_luxa") {
                    luxa = Some(oid.0);
                } else if c.data.object.tag.eq_ignore_ascii_case(b"drdbar") {
                    bar = Some(c.data.object.position());
                } else if c.data.object.tag.eq_ignore_ascii_case(b"g_gam_luxa")
                    && c.data.object.position()[0] > 7.5
                {
                    bar_guard = Some(oid.0);
                }
            }
            (luxa.expect("207_luxa"), bar.expect("drdbar"), bar_guard.expect("bar-side g_gam_luxa"))
        };
        let luxa_pos = r.creature_of(luxa_id).unwrap().data.object.position();
        r.server.dialogue.gui_state = 1;
        r.server.dialogue.gui_owner = luxa_id;

        separate_dialogue_bystanders(&mut r);

        let after = r.creature_of(guard_id).unwrap().data.object.position();
        let area = r.server.area.as_ref().unwrap();
        assert_eq!(
            area.walkmesh.test_direct_line(after, luxa_pos, 0.3, 1.8),
            Ok(tsl_walkmesh::DirectLine::Clear),
            "Gamorrean guard at {after:?} must stay on Luxa's side of the bar counter (direct line to Luxa clear)"
        );
        assert_ne!(
            area.walkmesh.test_direct_line(after, drdbar_pos, 0.3, 1.8),
            Ok(tsl_walkmesh::DirectLine::Clear),
            "Gamorrean guard at {after:?} must NEVER be pushed behind the bar with drdbar"
        );

        // Simulate a pre-fix save where g_gam_luxa was already trapped behind the bar at (8.787, -31.222).
        r.set_position(guard_id, [8.787, -31.222, 10.2005]);
        rescue_trapped_207tel_gamorreans(&mut r);
        let rescued = r.creature_of(guard_id).unwrap().data.object.position();
        let area = r.server.area.as_ref().unwrap();
        assert_eq!(
            area.walkmesh.test_direct_line(rescued, luxa_pos, 0.3, 1.8),
            Ok(tsl_walkmesh::DirectLine::Clear),
            "Rescued Gamorrean guard at {rescued:?} must be back in front of the bar with Luxa"
        );
    }
}
