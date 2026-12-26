//! The conversation's server steps (CSWSDialog's and CSWSObject's dialogue functions), written
//! once over two traits:
//!
//! - `Host`: the step's state (the object's dialogue fields, its CSWSDialog's dynamic fields
//! the conversation's player list, the VM's script parameters), what the step reads of the
//! world (the object's id and tag, whether an object exists and what it is, the player's
//! creature, the area's objects, a node's text) and every function the step calls, as a
//! `Call` the host performs.
//! - `Nodes`: the loaded dialogue (written once by LoadDialog): counts, links, speakers
//! listeners, scripts and their parameters, quests, timing.
//!
//! legacy-hook answers both from the game's memory (its `Live` host runs the game's functions
//! its `Replay` host answers each call from what the game's own run recorded and checks Rust
//! asked for the same one); tsl-sim answers them from its own conversations over tsl-world.

use crate::model::{INVALID_OBJECT, Res, Which, res_empty};

// --- the state a step changes ------------------------------------------------------------------

/// A field a step reads or writes: CSWSObject's dialogue fields, then CSWSDialog's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    /// : the object's CSWSDialog (0: none). Only compared with 0 here.
    Dialog,
    DelayEnd,
    DelayEndMs,
    Pending,
    PendingEntry,
    /// : paused (ActionPauseConversation).
    Paused,
    /// : the conversation the object belongs to (its owner's id).
    Conversation,
    /// : the wait flags (sound 2, animation 4, camera 1, fade 8).
    WaitFlags,
    /// : the AI level.
    AiLevel,
    /// : skip the line (SetDialogSkip).
    Skip,
    /// : delete the dialogue (the client's main loop calls DeleteDialog).
    DeleteDialog,
    /// : wait for the sound.
    WaitSound,
    /// CSWSDialog : ended; stop once the last line's sound is done.
    EndedWaiting,
    /// : the replies went out.
    RepliesSent,
    /// : ended normally (EndConversation, not EndConverAbort).
    Ended,
    CurrentEntry,
    CurrentReply,
    /// : the language byte (the PC speaker's gender).
    Language,
    /// : the PC speaker.
    PcSpeaker,
    /// : the owner.
    Owner,
    /// : multiplayer (later players see every reply greyed out).
    Multiplayer,
    /// : the last reply's speaker.
    LastReplySpeaker,
    /// : EndConversation has run.
    EndRan,
    Cutscene,
    Computer,
    /// : the owner's AI level before the conversation.
    OwnerAiLevel,
    /// : the current entry's NodeUnskippable (CSWSDialog::SendDialogEntry).
    Unskippable,
    /// : the last entry's speaker (CSWSDialog::SendDialogEntry).
    LastEntrySpeaker,
    DelayStart,
    DelayStartMs,
    /// CSWSDialog, : the first entry / the first replies are still to be shown
    /// (their camera angle 0 becomes 2, not the cycle's).
    FirstEntry,
    FirstReply,
    SpawnWait,
    SpawnDay,
    SpawnMs,
    /// CSWSDialog : StartConversation's last argument.
    StartArg,
    Obj60,
    Obj64,
    Obj68,
    Obj70,
    Obj74,
    /// CSWSObject (a byte; the word read whole, the byte changed): Cleanup moves it into
    /// the owner's AI level and resets it to 0xff.
    AiByte,
}

/// A player in the conversation: the player's id, the creature speaking for
/// them and their language byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Player {
    pub player: u32,
    pub object: u32,
    pub language: u8,
}

/// The script parameters a dialogue sets
/// before running a node's or link's script, which GetScriptParameter and
/// GetScriptStringParameter read.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Params {
    pub ints: [i32; 5],
    pub text: Vec<u8>,
}

// --- what a step calls -----------------------------------------------------------------------------

/// A function a step calls, as both the game and Rust can name it (the runtime compares these).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Call {
    /// CVirtualMachine::RunScript, with the script parameters it found.
    VmRun { name: Res, obj: u32, params: Option<Params> },
    CheckScript { obj: u32, script: Res, params: Option<Params> },
    RunScript { obj: u32, script: Res, params: Option<Params> },
    StartingEntry { obj: u32 },
    SendReplies { obj: u32, player: u32 },
    HandleReply { player: u32, obj: u32, link: u32, abort: u32, entry: u32, flag2: u32 },
    EndScript { obj: u32, flag: u32 },
    ObjSendEntry { obj: u32, entry: u32 },
    ObjSendReplies { obj: u32 },
    ReplyDialog { obj: u32, player: u32, link: u32, abort: u32, entry: u32, flag2: u32 },
    UpdateDialog { obj: u32 },
    StopDialog { obj: u32 },
    RemoveObject { obj: u32, id: u32 },
    DeleteDialog { obj: u32 },
    SetDialogOwner { obj: u32, id: u32 },
    NextAngle { second: bool },
    SetWaitFlags { obj: u32, flags: u32 },
    SaveOwnerAi { obj: u32 },
    /// CSWSDialog::SendDialogEntry: extra[0] of the answer is the status (10: a
    /// speaker isn't there yet, wait).
    DialogSendEntry { obj: u32, player: u32, entry: u32 },
    /// CSWSDialog::SendDialogReplyNode: a player's replies to their GUI.
    ReplyNode { player: u32, obj: u32, language: u8, links: Vec<i32>, active: u32, inactive: u32, entry: u32, ended: u32 },
    /// GetSpeaker: the answer's value is non-zero when found, extra[0] its id.
    GetSpeaker { obj: u32, tag: Vec<u8> },
    IsDialogDelay { obj: u32 },
    /// The one-liner bark.
    OneLiner { entry: u32 },
    /// CGuiInGame::HandleDialogReplyChosen: a player is shown the reply chosen.
    ReplyChosen { player: u32, link: u32, entry: u32, text: Vec<u8>, speaker: u32, language: u8, ended: u32 },
    /// The journal update for a node's quest.
    Journal { quest: Vec<u8>, entry: u32, player: u32 },
    /// Plot XP for a node.
    PlotXp { plot: i32, percent: u32 },
    /// The delay setter, seconds as float bits.
    SetDelay { obj: u32, seconds: u32 },
    /// The delay from a node's VO, text or Delay.
    Delay { obj: u32 },
    LipSync,
    ClearHostile,
    SoundPlaying { obj: u32 },
    SetActivity { obj: u32, activity: u32, a: u32, b: u32 },
    LockOrientation { obj: u32, target: u32, flag: u32 },
    FreeDialog,
    RemovePlayer { player: u32 },
    EndDialogCreature { obj: u32, owner: u32 },
    EndDialogPlaceable { obj: u32, owner: u32 },
    /// What CSWSDialog::SendDialogEntry hands each player's GUI: the entry, the
    /// owner, its speaker and listener, the PC speaker and language. extra[0] of the answer
    /// is the status (10: wait for a speaker to appear client-side). standalone (entry.rs:
    /// `show_entry`): every host runs it in place.
    ShowEntry { player: u32, owner: u32, speaker: u32, listener: u32, pc: u32, language: u8, entry: u32 },
    /// : the in-game GUI shows a player an entry (every argument as passed).
    EntryGui(Box<EntryGui>),
    /// : the in-game GUI shows a player their replies.
    RepliesGui(Box<RepliesGui>),
    /// CSWSDialog::UnequipItemsForDialog and UnequipHItemForDialog on an
    /// object id (server or client: SendDialogReplyNode passes client ids).
    Unequip { obj: u32 },
    UnequipHead { obj: u32 },
    /// : an object leaves the conversation (its owner field cleared, a creature
    /// stops talking). standalone (speaker.rs: `leave`).
    Leave { id: u32 },
    /// CSWSCreature::ActionManager on a creature (GetSpeaker passes 2).
    ActionManager { obj: u32, arg: u32 },
    /// The client's readiness for the conversation ( -> : the speakers'
    /// activities, the client's wait for them): IsDialogDelay's first question.
    ClientReady { obj: u32, pc: u32 },
    StopSound { obj: u32 },
    /// SendDialogReplyNode's error for a reply list mixing empty and non-empty texts (the
    /// in-game GUI's and message; inline in the game, so a replay doesn't find it).
    ReplyListError,
    /// The voice-over's start in CSWSDialog::SendDialogEntry: the sound mixer's mode put back
    /// then on the in-game GUI starting the
    /// entry's voice-over. Its answer
    /// is never used (the client's probe decides, `Host::voice_over`).
    StartVoice { speaker: u32, entry: u32 },

    // A conversation's life (life.rs: StartConversation, Cleanup).
    /// StartConversation itself, as a caller records it.
    StartConversation { obj: u32, speaker: u32, resref: Vec<u8>, arg: u32 },
    /// CSWSDialog::Cleanup itself, as a caller records it.
    Cleanup,
    ClientConversationReset,
    /// CGuiInGame::SetGlobalDialogState.
    DialogState { on: u32 },
    /// : the conversation is "carth".
    CarthFlag { on: bool },
    /// StartConversation's CResGFF for the DLG (0x7ed, "DLG "), and when it loaded a new
    /// CSWSDialog at the object's and LoadDialog(gff, 1) (a failure deletes the dialogue
    /// and zeroes ), the CResGFF deleted: 2 loaded, else 0.
    LoadConversation { resref: Res },
    /// A movie playing (the client module's state 5):, CSWCModule::RestoreCamera
    /// CClientExoApp::SetInputClass(0, 1).
    RestoreCamera,
    /// StartConversation's player node { player, speaking creature, language } added at the
    /// tail.
    AddPlayer { player: u32, object: u32, language: u8 },
    /// CGuiInGame : the conversation the GUI shows.
    GuiOwner { id: u32 },
    /// on the in-game GUI once the first entry went out (or didn't).
    GuiConversationStarted,
    /// on the client: the first entry went out.
    ClientConversationStarted,
    /// Nothing went out: the GUI's pending fade started (StartGlobalFade(1, 0, 1
    /// black)) and SetGlobalDialogState(0).
    ConversationFailed,
    /// CGuiInGame::CloseDialog: Cleanup, once per player left in the list.
    CloseDialog,
    /// Cleanup's frees: each entry's and reply's links and AnimList, the entries, replies and
    /// starting links (their counts 0).
    FreeNodes,

    // The one-liners and barks (bark.rs).
    OneLinerChat { speaker: u32, text: tsl_world::loc::Loc, target: u32, language: u8, sound: Res },
    ClientBark { client: u32, text: Vec<u8>, sound: Res },
    BarkBubble { text: Vec<u8>, sound: Res },
    /// CGuiInGame::AppendToMsgBuffer(line, 1, 0): the bark in the message log
    /// ("name: text").
    BarkLog { line: Vec<u8> },
    /// The bark's pending fade: the in-game GUI's cleared and StartGlobalFade(1, 0.0
    /// 1.0, black) when it was set (inline in the game).
    BarkFade,
    /// BarkString's x and y into the GUI manager's / (CGuiInGame, when
    /// there is one; inline in the game).
    BarkPosition { x: i32, y: i32 },
    /// ClearAllPlayerHostileActions: CSWSObject::ClearAllActions(1) on a creature.
    ClearActions { obj: u32 },
    /// ... and CSWCObject::ClearAllActions on its client creature.
    ClientClearActions { obj: u32 },
}

/// arguments (CGuiInGame, an entry for a player): ids are client ids; floats
/// as bits.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct EntryGui {
    pub player: u32,
    pub owner: u32,
    pub speaker: u32,
    pub listener: u32,
    pub pc: u32,
    pub language: u8,
    pub text: Vec<u8>,
    /// The AnimList participants (client ids, the invalid object for one not found) and their
    /// animations.
    pub ids: Vec<u32>,
    pub anims: Vec<u16>,
    pub angle: u32,
    pub camera_id: u32,
    pub cam_height: u32,
    pub target_height: u32,
    pub wait_flags: u32,
    pub animation: u16,
    pub fov: u32,
    pub video_effect: u32,
    pub fade_type: u8,
    pub fade_color: [u32; 3],
    pub fade_delay: u32,
    pub fade_length: u32,
    /// 1: no voice-over to play (the node has none of its own, an alien one, or voice-overs
    /// are off).
    pub no_vo: u32,
}

/// One row of reply list (the arrays' i-th elements).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct GuiRow {
    pub text: Vec<u8>,
    pub link: i32,
    pub listener: u32,
    pub angle: u32,
    pub camera_id: u32,
    pub cam_height: u32,
    pub target_height: u32,
    pub wait_flags: u32,
    pub animation: u16,
    pub fov: u32,
    pub video_effect: u32,
    pub fade_type: u8,
    pub fade_color: [u32; 3],
    pub fade_delay: u32,
    pub fade_length: u32,
    pub ids: Vec<u32>,
    pub anims: Vec<u16>,
}

/// arguments (CGuiInGame, a player's replies).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct RepliesGui {
    pub player: u32,
    /// The client id of the player's creature (SendDialogReplyNode's object).
    pub obj: u32,
    pub language: u8,
    pub rows: Vec<GuiRow>,
    pub active: u32,
    pub inactive: u32,
    pub entry: u32,
    pub ended: u32,
}

/// A client-side wait IsDialogDelay asks about for a wait flag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wait {
    /// Flag 4: the participants' dialogue animations.
    Animation,
    /// Flag 1: the camera's animation (CSWCModule::IsCameraAnimated).
    Camera,
    /// Flag 8: the fade (CGuiInGame::IsFadingInDialog).
    Fade,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct CameraFields {
    pub angle: u32,
    pub id: u32,
    pub cam_height: u32,
    pub target_height: u32,
    pub animation: u16,
    pub fov: u32,
    pub video_effect: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct FadeFields {
    pub kind: u8,
    pub color: [u32; 3],
    pub length: u32,
    pub delay: u32,
}

impl Call {
    /// Whether the game's recorded call is the one Rust makes: equal, but for script
    /// parameters Rust leaves open (None: it didn't set them).
    pub fn matches(&self, rust: &Call) -> bool {
        let open = |c: &Call| -> Call {
            let mut c = c.clone();
            match &mut c {
                Call::VmRun { params, .. } | Call::CheckScript { params, .. } | Call::RunScript { params, .. } => *params = None,
                _ => {}
            }
            c
        };
        let rust_open = matches!(rust, Call::VmRun { params: None, .. } | Call::CheckScript { params: None, .. } | Call::RunScript { params: None, .. });
        if rust_open { open(self) == *rust } else { self == rust }
    }
}

/// What a call returned: its value and, for some, more (SendDialogEntry's status; the script
/// return value's type and value; the speaker's id).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Ret {
    pub value: u32,
    pub extra: [u32; 2],
}

impl Ret {
    pub fn of(value: u32) -> Ret {
        Ret { value, extra: [0; 2] }
    }
}

/// Where in the dialogue a call's arguments live (the game passes pointers into the loaded
/// dialogue; a host over the game's memory needs them, others can ignore them). Not compared.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum At {
    None,
    /// A link's Active or Active2 (CheckScript).
    Link(LinkAt, Which),
    /// A node's Script or Script2 (RunScript).
    Node(NodeAt, Which),
    /// EndConverAbort (true) or EndConversation (RunScript).
    End { abort: bool },
    /// An entry's Speaker (GetSpeaker).
    Speaker(u32),
    /// A node's Listener (GetSpeaker).
    Listener(NodeAt),
    /// A node's Text (HandleDialogReplyChosen).
    Text(NodeAt),
    /// A node's Quest (the journal).
    Quest(NodeAt),
    /// The delay from a reply's text: the minimum (None: the text's reading
    /// time) and whether the reply leads on.
    Delay { reply: u32, minimum: Option<u32>, has_links: bool },
    /// The entry's delay: the minimum (None:
    /// the text's reading time).
    EntryDelay { entry: u32, minimum: Option<u32> },
    /// The reply list SendDialogReplies builds (count + 1 slots, `start` the first shown).
    Replies { entry: u32, slots: Vec<i32>, start: usize },
}

/// A node: an entry or a reply, by index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NodeAt {
    Entry(u32),
    Reply(u32),
}

/// A link: a starting link, an entry's reply link (entry, link), a reply's entry link.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LinkAt {
    Start(u32),
    Entry(u32, u32),
    Reply(u32, u32),
}

/// What an object is (the virtual "As" casts).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// No such object.
    Missing,
    Creature,
    Placeable,
    Other,
}

// --- the traits --------------------------------------------------------------------------------------

/// The loaded dialogue, as LoadDialog wrote it. Indexes past the arrays are the game's
/// out-of-bounds reads (a link Index equal to its list's length loads): a host over the
/// game's memory reads what is there, others answer defaults.
pub trait Nodes {
    fn entry_count(&self) -> u32;
    fn start_count(&self) -> u32;
    fn link_count(&self, n: NodeAt) -> u32;
    fn link_index(&self, at: LinkAt) -> u32;
    fn link_script(&self, at: LinkAt, which: Which) -> Res;
    fn link_params(&self, at: LinkAt, which: Which) -> Params;
    fn link_not(&self, at: LinkAt, which: Which) -> bool;
    fn link_logic(&self, at: LinkAt) -> i32;
    /// A reply link's DisplayInactive.
    fn display_inactive(&self, at: LinkAt) -> bool;
    /// An entry's Speaker (up to its NUL).
    fn speaker(&self, entry: u32) -> Vec<u8>;
    /// A node's camera Listener.
    fn listener(&self, n: NodeAt) -> Vec<u8>;
    fn node_script(&self, n: NodeAt, which: Which) -> Res;
    fn node_params(&self, n: NodeAt, which: Which) -> Params;
    /// Quest and QuestEntry.
    fn quest(&self, n: NodeAt) -> (Vec<u8>, u32);
    /// PlotIndex and PlotXPPercentage (bits).
    fn plot(&self, n: NodeAt) -> (i32, u32);
    fn wait_flags(&self, n: NodeAt) -> u32;
    fn delay(&self, n: NodeAt) -> u32;
    /// : -1, or 0 when the delay came from DelayEntry without a sound.
    fn delay_source(&self, n: NodeAt) -> u32;
    fn unskippable(&self, n: NodeAt) -> u32;
    /// SoundExists (bit 1: a sound of its own).
    fn sound_exists(&self, n: NodeAt) -> u8;
    /// EndConverAbort (true) or EndConversation.
    fn end_script(&self, abort: bool) -> Res;

    // What the GUI calls read.

    /// A node's AnimList: (Participant, Animation).
    fn anims(&self, n: NodeAt) -> Vec<(Vec<u8>, u16)> {
        let _ = n;
        Vec::new()
    }
    /// A node's camera block (its angle as loaded: the steps read an entry's live angle from
    /// the host, `Host::node_angle`).
    fn camera(&self, n: NodeAt) -> CameraFields {
        let _ = n;
        CameraFields { animation: 0x7fff, fov: (-1.0f32).to_bits(), video_effect: u32::MAX, ..CameraFields::default() }
    }
    fn fade(&self, n: NodeAt) -> FadeFields {
        let _ = n;
        FadeFields::default()
    }
    /// : the node has no voice-over of its own.
    fn no_vo(&self, n: NodeAt) -> u32 {
        let _ = n;
        0
    }
    /// The dialogue's Skippable.
    fn skippable(&self) -> u32 {
        1
    }
    fn unequip(&self) -> (u32, u32) {
        (0, 0)
    }

    // What the one-liners and barks read (bark.rs).

    /// A node's Text as ReadFieldCExoLocString read it (None: no Text field).
    fn text(&self, n: NodeAt) -> Option<crate::model::LocText> {
        let _ = n;
        None
    }
    /// The strref of a node's text.
    fn text_strref(&self, n: NodeAt) -> u32 {
        self.text(n).map_or(u32::MAX, |t| t.strref)
    }
    /// A node's sound as loaded.
    fn sound(&self, n: NodeAt) -> Res {
        let _ = n;
        [0; 16]
    }
}

/// Everything a step needs besides the dialogue: its state, the world it reads and the
/// functions it calls. The step's object is the host's (CSWSObject `this`).
pub trait Host {
    fn get(&mut self, f: Field) -> u32;
    fn set(&mut self, f: Field, value: u32);
    fn players(&mut self) -> Vec<Player>;
    /// GetStartingEntry's emptying of the player list.
    fn clear_players(&mut self);
    /// on the VM: the parameters for the next script.
    fn set_params(&mut self, p: Params);
    /// A line for the host's log (the default drops it).
    fn note(&mut self, text: String) {
        let _ = text;
    }

    /// The step's object: its id and tag (None: a null CExoString).
    fn object_id(&mut self) -> u32;
    fn object_tag(&mut self) -> Option<Vec<u8>>;
    /// Whether the step's object is a creature.
    fn is_creature(&mut self) -> bool;
    /// What the object with this id is (CGameObjectArray::GetGameObject, then the casts).
    fn object_class(&mut self, id: u32) -> Class;
    /// The id of the object with this id as a CSWSObject (AsSWSObject), if there is one.
    fn as_object(&mut self, id: u32) -> Option<u32>;
    /// The ids of the objects in the area of `owner`; None
    /// without an area.
    fn area_objects(&mut self, owner: u32) -> Option<Vec<u32>>;
    /// GetPlayerCreatureId.
    fn player_creature(&mut self) -> u32;
    /// The creature speaking for `player` in this conversation, as a reply's "PLAYER" listener
    /// names it. The game always takes server player 0's (GetPlayerCreatureId), which is
    /// right for one player; a co-op host answers each player's own creature.
    fn player_creature_of(&mut self, player: u32) -> u32 {
        let _ = player;
        self.player_creature()
    }
    /// ServerToClientObjectId.
    fn client_id(&mut self, id: u32) -> u32;
    /// The in-game GUI's AnimatedCut flag.
    fn animated_cut(&mut self) -> bool;
    /// GetExoStringFromLocString: a node's text for the language byte.
    fn node_text(&mut self, n: NodeAt, language: u8) -> Vec<u8>;

    /// Runs a function the step calls.
    fn call(&mut self, c: Call, at: At) -> Ret;

    // --- what the standalone CSWSDialog::SendDialogEntry, SendDialogReplyNode
    // GetSpeaker, IsDialogDelay and the delays read and write besides the fields (entry.rs
    // speaker.rs, timing.rs). The defaults are a world without them.

    /// The client party's character in a slot (CClientExoApp::GetSWParty, GetCharacter), as a
    /// server id; the invalid object when the slot is empty (AnimList's NPC1 and NPC2).
    fn party_member(&mut self, slot: u32) -> u32 {
        let _ = slot;
        INVALID_OBJECT
    }
    /// CSWSObject::GetNearestObjectByName on `from`: the nearest object of its area with the tag
    /// (`range` 0: any distance), or the invalid object.
    fn nearest_by_name(&mut self, from: u32, tag: &[u8], range: f32) -> u32 {
        let _ = (from, tag, range);
        INVALID_OBJECT
    }
    /// : the in-game GUI lists the tag: doesn't wait for
    /// such a participant to spawn client-side.
    fn gui_lists_tag(&mut self, tag: &[u8]) -> bool {
        let _ = tag;
        false
    }
    /// and the object's virtual : the client has the object with this client
    /// id.
    fn client_object_ready(&mut self, client: u32) -> bool {
        let _ = client;
        true
    }
    /// CServerExoApp::ClientToServerObjectId.
    fn client_to_server(&mut self, client: u32) -> u32 {
        client
    }
    /// The server's world time (GetWorldTimer, GetWorldTime): day and ms.
    fn world_time(&mut self) -> (u32, u32) {
        (0, 0)
    }
    /// CWorldTimer::AddWorldTimes (None: refused) and SubtractWorldTimes (None: refused, the
    /// game's results left as they were), CompareWorldTimes.
    fn add_times(&mut self, a: (u32, u32), b: (u32, u32)) -> Option<(u32, u32)> {
        let _ = (a, b);
        None
    }
    fn subtract_times(&mut self, a: (u32, u32), b: (u32, u32)) -> Option<(u32, u32)> {
        let _ = (a, b);
        None
    }
    fn compare_times(&mut self, a: (u32, u32), b: (u32, u32)) -> i32 {
        a.cmp(&b) as i32
    }
    /// Another object's CSWSObject : the conversation it belongs to (the invalid object
    /// for none or no such object).
    fn conversation_of(&mut self, id: u32) -> u32 {
        let _ = id;
        INVALID_OBJECT
    }
    /// CSWSObject : GetSpeaker's distance limit doesn't apply to the object.
    fn ignores_range(&mut self, id: u32) -> bool {
        let _ = id;
        false
    }
    /// The object's position and area (GetArea, as an identity: 0 none).
    fn position(&mut self, id: u32) -> Option<[f32; 3]> {
        let _ = id;
        None
    }
    fn area_of(&mut self, id: u32) -> u32 {
        let _ = id;
        0
    }
    /// GetSpeaker's cache: (object, tag) in order; emptied, or one
    /// added at the end (the game makes a new array each time).
    fn speakers(&mut self) -> Vec<(u32, Vec<u8>)> {
        Vec::new()
    }
    fn clear_speakers(&mut self) {}
    fn push_speaker(&mut self, id: u32, tag: Vec<u8>) {
        let _ = (id, tag);
    }
    /// An entry's live camera angle (written by the first time it shows a
    /// node whose angle is 0) and its second angle.
    fn node_angle(&mut self, entry: u32) -> u32 {
        let _ = entry;
        0
    }
    fn set_node_angle(&mut self, entry: u32, angle: u32) {
        let _ = (entry, angle);
    }
    fn second_angle(&mut self, entry: u32) -> u32 {
        let _ = entry;
        0
    }
    fn set_second_angle(&mut self, entry: u32, angle: u32) {
        let _ = (entry, angle);
    }
    /// An entry's SoundExists as it is now (bit 4: the alien voice-over's suffix is on).
    fn sound_exists(&mut self, entry: u32) -> u8 {
        let _ = entry;
        0
    }
    /// The alien voice-over's variant: CResRef::operator+= of `suffix` on the entry's sound
    /// and SoundExists |= 4.
    fn append_sound(&mut self, entry: u32, suffix: Vec<u8>) {
        let _ = (entry, suffix);
    }
    fn voice_over(&mut self, entry: u32) -> bool {
        let _ = entry;
        false
    }
    /// : voice-overs are off (1).
    fn vo_disabled(&mut self) -> u32 {
        0
    }
    /// on a node's text: the talk table's sound length for it (seconds, 0 with
    /// none) and the length of the string it found.
    fn text_voice(&mut self, n: NodeAt, language: u8) -> (f32, u32) {
        let _ = (n, language);
        (0.0, 0)
    }
    /// on a node's text (GetPlayerLanguage, the language byte): its reading time
    /// in seconds (`timing::reading_seconds` of the text, ParseStr'd when it holds a `<` or a
    /// `{` (CExoString::Find): `parse_text`).
    fn reading_time(&mut self, n: NodeAt, language: u8) -> f32 {
        let text = self.node_text(n, language);
        let parsed = if text.contains(&b'<') || text.contains(&b'{') { self.parse_text(&text) } else { text };
        crate::timing::reading_seconds(&parsed)
    }
    /// CTlkTable::ParseStr on a text, on the client's talk table as it stands (its tokens, the
    /// object and gender the GUI last set: `tokens::parse_str`). The default asks `tlk_token` and
    /// `custom_token` for each token (`text::parse_str`, the skip flag never set).
    fn parse_text(&mut self, text: &[u8]) -> Vec<u8> {
        // The token names first (the closures can't borrow the host while ParseStr runs).
        let mut names: Vec<Vec<u8>> = Vec::new();
        let mut numbers: Vec<u32> = Vec::new();
        crate::text::parsed_for_reading(
            text,
            &mut |name| {
                names.push(name.to_vec());
                None
            },
            &mut |c| {
                numbers.push(c);
                None
            },
        );
        let tokens: Vec<(Vec<u8>, Option<Vec<u8>>)> = names.into_iter().map(|name| {
            let v = self.tlk_token(&name);
            (name, v)
        }).collect();
        let customs: Vec<(u32, Option<Vec<u8>>)> = numbers.into_iter().map(|c| (c, self.custom_token(c))).collect();
        crate::text::parsed_for_reading(
            text,
            &mut |name| tokens.iter().find(|(n, _)| n == name).and_then(|(_, v)| v.clone()),
            &mut |c| customs.iter().find(|(n, _)| *n == c).and_then(|(_, v)| v.clone()),
        )
    }
    /// The talk table's token handler for `<name>` (CSWTlkTable::GetTokenValue, 0x7fefb0, the
    /// client's): its value, None for a name it has no handler for ("<UNRECOGNIZED TOKEN>").
    fn tlk_token(&mut self, name: &[u8]) -> Option<Vec<u8>> {
        let _ = name;
        None
    }
    /// Custom token `n`: None when unset.
    fn custom_token(&mut self, n: u32) -> Option<Vec<u8>> {
        let _ = n;
        None
    }
    /// A client-side wait IsDialogDelay asks about (non-zero: still going).
    fn client_waits(&mut self, what: Wait) -> u32 {
        let _ = what;
        0
    }

    // --- what a conversation's life reads and writes (life.rs) -----------------------------------

    /// CServerExoApp::GetClientObjectByObjectId on a creature: its player's id (+4) and the
    /// player's creature; None for no player.
    fn player_of(&mut self, creature: u32) -> Option<(u32, u32)> {
        let _ = creature;
        None
    }
    /// A creature's gender: StartConversation's language byte; None
    /// for an object that isn't a creature (their is CSWSObject::GetGender, which answers
    /// `default_language`).
    fn gender(&mut self, creature: u32) -> Option<u8> {
        let _ = creature;
        None
    }
    /// : the language byte without a creature.
    fn default_language(&mut self) -> u8 {
        0
    }
    /// The step's object's own conversation.
    fn own_conversation(&mut self) -> Res {
        [0; 16]
    }
    /// Cleanup's removal of the first player node.
    fn remove_first_player(&mut self) {}
}

// --- the steps -----------------------------------------------------------------------------------------

/// CheckScript: an empty script passes; otherwise the script runs as the object
/// and passes when it returned an int other than 0.
pub fn check_script(h: &mut dyn Host, name: Res) -> u32 {
    if res_empty(&name) {
        return 1;
    }
    let obj = h.object_id();
    let ret = h.call(Call::VmRun { name, obj, params: None }, At::None);
    if ret.value != 1 {
        return ret.value;
    }
    let (found, kind, value) = (ret.extra[0] >> 31 == 0, ret.extra[0] & 0x7fff_ffff, ret.extra[1]);
    (found && kind == 3 && value != 0) as u32
}

/// CSWSDialog::RunScript: runs the script as the object when there is one.
pub fn run_script(h: &mut dyn Host, name: Res) {
    if res_empty(&name) {
        return;
    }
    let obj = h.object_id();
    h.call(Call::VmRun { name, obj, params: None }, At::None);
}

/// A link's condition, as the three selection loops test it: each script that is set runs
/// (CheckScript, its parameters set first) and Not/Not2 negate it; Logic 0 needs both.
pub fn condition(h: &mut dyn Host, d: &dyn Nodes, at: LinkAt) -> bool {
    let mut results = [None, None];
    for (k, which) in [Which::Active, Which::Active2].into_iter().enumerate() {
        let name = d.link_script(at, which);
        if res_empty(&name) {
            continue;
        }
        let params = d.link_params(at, which);
        h.set_params(params.clone());
        let obj = h.object_id();
        let passed = h.call(Call::CheckScript { obj, script: name, params: Some(params) }, At::Link(at, which));
        let not = d.link_not(at, which);
        results[k] = Some((passed.value != 0) != not);
    }
    match results {
        [None, None] => true,
        [Some(a), None] => a,
        [None, Some(b)] => b,
        [Some(a), Some(b)] => {
            if d.link_logic(at) == 0 {
                a && b
            } else {
                a || b
            }
        }
    }
}

/// The speaker check before a link to an entry is tested: an entry spoken by a tag other than
/// the owner's needs GetSpeaker to find it.
fn speaker_ok(h: &mut dyn Host, d: &dyn Nodes, entry: u32) -> bool {
    let speaker = d.speaker(entry);
    if speaker.is_empty() || h.object_tag().is_some_and(|tag| tag.eq_ignore_ascii_case(&speaker)) {
        return true;
    }
    get_speaker(h, At::Speaker(entry), speaker) != 0
}

/// GetSpeaker: the speaker object's id (at least 1 when found), or 0.
fn get_speaker(h: &mut dyn Host, at: At, tag: Vec<u8>) -> u32 {
    let obj = h.object_id();
    let ret = h.call(Call::GetSpeaker { obj, tag }, at);
    if ret.value == 0 { 0 } else { ret.extra[0].max(1) }
}

/// A node's two scripts, each after its parameters (CSWSDialog::RunScript).
pub(crate) fn node_scripts(h: &mut dyn Host, d: &dyn Nodes, n: NodeAt) {
    for which in [Which::Active, Which::Active2] {
        let params = d.node_params(n, which);
        h.set_params(params.clone());
        let name = d.node_script(n, which);
        let obj = h.object_id();
        h.call(Call::RunScript { obj, script: name, params: Some(params) }, At::Node(n, which));
    }
}

/// GetStartingEntry: the first starting link whose entry's speaker is found and
/// whose conditions pass. A one-liner (no replies, or one reply that ends it, outside
/// cutscenes and computers) is barked instead: its scripts run, the players are dropped, -1.
pub fn starting_entry(h: &mut dyn Host, d: &dyn Nodes) -> u32 {
    let count = d.start_count();
    let entry_count = d.entry_count();
    for i in 0..count {
        let at = LinkAt::Start(i);
        let index = d.link_index(at);
        if index >= entry_count {
            continue;
        }
        if !speaker_ok(h, d, index) {
            continue;
        }
        if !condition(h, d, at) {
            continue;
        }
        let links = d.link_count(NodeAt::Entry(index));
        if links == 0 && !special(h) {
            one_liner(h, d, index, None);
            return u32::MAX;
        }
        if links != 1 {
            return index;
        }
        let reply = d.link_index(LinkAt::Entry(index, 0));
        if d.link_count(NodeAt::Reply(reply)) == 0 && !special(h) {
            one_liner(h, d, index, Some(reply));
            return u32::MAX;
        }
        return index;
    }
    u32::MAX
}

/// A cutscene or computer conversation: no one-liners.
fn special(h: &mut dyn Host) -> bool {
    h.get(Field::Cutscene) != 0 || h.get(Field::Computer) != 0
}

fn one_liner(h: &mut dyn Host, d: &dyn Nodes, index: u32, reply: Option<u32>) {
    h.call(Call::OneLiner { entry: index }, At::None);
    node_scripts(h, d, NodeAt::Entry(index));
    if let Some(reply) = reply {
        node_scripts(h, d, NodeAt::Reply(reply));
    }
    h.clear_players();
}

/// The link indices of the reply array SendDialogReplies builds for one player (`count + 1`
/// slots): slot 0 empty (-1), the passing links from slot 1, the greyed-out ones (failing with
/// DisplayInactive, or every passing one for a later player of a multiplayer conversation)
/// put in from the end, last first, then moved down after the passing ones. Returns the slots,
/// 1 + the passing count, and the greyed-out count.
pub fn reply_slots(h: &mut dyn Host, d: &dyn Nodes, entry: u32, first: bool) -> (Vec<i32>, usize, usize) {
    let size = d.link_count(NodeAt::Entry(entry)) as usize + 1;
    reply_slots_sized(h, d, entry, first, size)
}

/// `reply_slots` for an array already allocated with `size` slots (SendDialogReplies allocates
/// it once, from the entry current at its start, and fills it again for every player from the
/// entry current then). Positions count from `size`. Where the engine would write past its array
/// (the entry now current has more links than the one the array was sized for) the links beyond
/// it are left out, and the answer says so in its fourth value.
pub fn reply_slots_sized(h: &mut dyn Host, d: &dyn Nodes, entry: u32, first: bool, size: usize) -> (Vec<i32>, usize, usize) {
    let (slots, active, inactive, _) = fill_slots(h, d, entry, first, size);
    (slots, active, inactive)
}

fn fill_slots(h: &mut dyn Host, d: &dyn Nodes, entry: u32, first: bool, size: usize) -> (Vec<i32>, usize, usize, usize) {
    let size = size.max(1);
    let real = d.link_count(NodeAt::Entry(entry)) as usize;
    let count = real.min(size - 1);
    let mut slots = vec![-1i32; size];
    let (mut active, mut inactive) = (1usize, 0usize);
    for i in 0..count {
        let at = LinkAt::Entry(entry, i as u32);
        if condition(h, d, at) {
            if h.get(Field::Multiplayer) != 0 && !first {
                slots[size - inactive - 1] = i as i32;
                inactive += 1;
            } else {
                slots[active] = i as i32;
                active += 1;
            }
        } else if d.display_inactive(at) {
            slots[size - inactive - 1] = i as i32;
            inactive += 1;
        }
    }
    for i in 0..inactive {
        slots[active + i] = slots[size - inactive + i];
    }
    (slots, active, inactive, real - count)
}

/// Whether the reply behind a slot's link leads nowhere (the conversation ends after it).
fn slot_ends(h: &mut dyn Host, d: &dyn Nodes, link: i32) -> bool {
    let current = h.get(Field::CurrentEntry);
    let reply = d.link_index(LinkAt::Entry(current, link as u32));
    d.link_count(NodeAt::Reply(reply)) == 0
}

/// CSWSDialog::SendDialogReplies: for each player in the conversation (or the one
/// asked for) the replies to the current entry go to their GUI (SendDialogReplyNode); with no
/// player, the first passing reply is taken at once (ReplyDialog). A single reply that leads
/// nowhere, or no reply at all, ends the conversation after it.
pub fn send_replies(h: &mut dyn Host, d: &dyn Nodes, player: u32) -> u32 {
    let current = h.get(Field::CurrentEntry);
    if current >= d.entry_count() {
        return 0;
    }
    // the engine sizes the slot array once, from the entry current now; every player's pass then
    // reads the entry current at that time (a player's reply list can move the conversation on).
    let size = d.link_count(NodeAt::Entry(current)) as usize + 1;
    let players = h.players();
    let mut result = 1u32;
    let mut first = true;
    let mut i = 0usize;
    loop {
        match players.get(i).copied() {
            Some(p) if player != u32::MAX && p.player != player => {
                first = false;
                i += 1;
            }
            None if player != u32::MAX => break,
            target => {
                let saved = h.get(Field::PcSpeaker);
                if let Some(p) = target {
                    h.set(Field::PcSpeaker, p.object);
                }
                let entry = h.get(Field::CurrentEntry);
                if !first && h.get(Field::Dialog) == 0 {
                    // An earlier player's call ended the conversation: nothing is left to send.
                    break;
                }
                if entry >= d.entry_count() {
                    // the engine would read past its entry table; the conversation is over.
                    h.set(Field::PcSpeaker, saved);
                    h.note(format!("dialogue: SendDialogReplies: the conversation moved to entry {entry}, past the table of {}; the replies stop", d.entry_count()));
                    result = 0;
                    break;
                }
                let (slots, active, inactive, left_out) = fill_slots(h, d, entry, first, size);
                if left_out != 0 {
                    h.note(format!("dialogue: SendDialogReplies: entry {entry} has {left_out} more links than the {} its slots were made for; they are not offered", size - 1));
                }
                let Some(p) = target else {
                    // No player: the NPC answers with the first passing reply (or none).
                    let link = if active > 1 {
                        if active == 2 && slot_ends(h, d, slots[1]) {
                            h.set(Field::Ended, 1);
                        }
                        slots[1]
                    } else {
                        h.set(Field::Ended, 1);
                        slots[0]
                    };
                    let now = h.get(Field::CurrentEntry);
                    result = reply_dialog_call(h, u32::MAX, link as u32, now);
                    break;
                };
                h.set(Field::PcSpeaker, saved);
                let (start, shown_active, shown_inactive) = if active + inactive > 1 {
                    if active == 2 && slot_ends(h, d, slots[1]) {
                        h.set(Field::Ended, 1);
                    }
                    (1, active - 1, inactive)
                } else {
                    h.set(Field::Ended, 1);
                    if h.get(Field::Multiplayer) != 0 && !first { (0, active - 1, inactive) } else { (0, 1, 0) }
                };
                if player == u32::MAX {
                    h.set(Field::CurrentReply, u32::MAX);
                }
                let now = h.get(Field::CurrentEntry);
                let ended = h.get(Field::Ended);
                let links = slots[start..start + shown_active + shown_inactive].to_vec();
                let call = Call::ReplyNode {
                    player: p.player,
                    obj: p.object,
                    language: p.language,
                    links,
                    active: shown_active as u32,
                    inactive: shown_inactive as u32,
                    entry: now,
                    ended,
                };
                result = h.call(call, At::Replies { entry, slots: slots.clone(), start }).value;
                first = false;
                i += 1;
            }
        }
        if result == 0 || i >= players.len() {
            break;
        }
    }
    if h.get(Field::Dialog) == 0 {
        return result;
    }
    if player == u32::MAX {
        h.set(Field::RepliesSent, 1);
        h.set(Field::CurrentReply, u32::MAX);
        return result;
    }
    let chosen = h.get(Field::CurrentReply);
    if chosen == u32::MAX {
        return result;
    }
    // The player asked about had chosen already: their GUI is shown the choice.
    let now = h.get(Field::CurrentEntry);
    let reply = d.link_index(LinkAt::Entry(now, chosen));
    let pc = h.get(Field::PcSpeaker);
    let speaker = reply_speaker(h, d, reply, pc, player);
    reply_chosen(h, player, chosen, now, reply, speaker);
    result
}

/// The speaker of a reply for the GUI, from its Listener: the PC speaker (none), the owner
/// ("OWNER"), the player's creature ("PLAYER": `player`'s, `Host::player_creature_of`), or a
/// tag GetSpeaker finds (else the default).
fn reply_speaker(h: &mut dyn Host, d: &dyn Nodes, reply: u32, default: u32, player: u32) -> u32 {
    let text = d.listener(NodeAt::Reply(reply));
    if text.is_empty() {
        return default;
    }
    if text.eq_ignore_ascii_case(b"OWNER") {
        return h.object_id();
    }
    if text.eq_ignore_ascii_case(b"PLAYER") {
        return h.player_creature_of(player);
    }
    match get_speaker(h, At::Listener(NodeAt::Reply(reply)), text) {
        0 => default,
        id => id,
    }
}

/// HandleDialogReplyChosen on the in-game GUI: a player is shown the reply chosen, its text in
/// their language and its speaker (`speaker`, a server id).
fn reply_chosen(h: &mut dyn Host, player: u32, link: u32, entry: u32, reply: u32, speaker: u32) {
    let language = h.get(Field::Language) as u8;
    let ended = h.get(Field::Ended);
    let text = h.node_text(NodeAt::Reply(reply), language);
    let client_speaker = h.client_id(speaker);
    let call = Call::ReplyChosen { player, link, entry, text, speaker: client_speaker, language, ended };
    h.call(call, At::Text(NodeAt::Reply(reply)));
}

/// CSWSObject::ReplyDialog through its entry point.
fn reply_dialog_call(h: &mut dyn Host, player: u32, link: u32, entry: u32) -> u32 {
    let obj = h.object_id();
    h.call(Call::ReplyDialog { obj, player, link, abort: 0, entry, flag2: 0 }, At::None).value
}

/// HandleReply: a player chose `link` of entry `entry` (or the NPC did, with no
/// players). The other players are shown the choice; for every player the reply's journal
/// entry and plot XP are given; the reply's delay and wait flags are set and its two scripts
/// run; then the first of its links whose entry's speaker is found and whose conditions pass
/// is sent (SendDialogEntry), or the conversation ends. `abort`: the
/// player left (their creature stops talking).
pub fn handle_reply(h: &mut dyn Host, d: &dyn Nodes, player: u32, link: u32, abort: u32, entry: u32, flag2: u32) -> u32 {
    if abort == 0 && (h.get(Field::CurrentReply) != u32::MAX || entry != h.get(Field::CurrentEntry)) {
        return 1;
    }
    let players = h.players();
    let mut found = false;
    for p in &players {
        if p.player != player {
            continue;
        }
        if abort != 0 {
            match h.object_class(p.object) {
                Class::Missing => {}
                Class::Creature => {
                    h.call(Call::SetActivity { obj: p.object, activity: 4, a: 0, b: 0 }, At::None);
                }
                _ => {
                    h.call(Call::StopDialog { obj: p.object }, At::None);
                }
            }
            return 1;
        }
        h.set(Field::PcSpeaker, p.object);
        let lang = h.get(Field::Language);
        h.set(Field::Language, (lang & !0xff) | p.language as u32);
        found = true;
        break;
    }
    if !players.is_empty() && !found {
        return 1;
    }
    let current = h.get(Field::CurrentEntry);
    if link >= d.link_count(NodeAt::Entry(current)) {
        return 0;
    }
    let pc = h.get(Field::PcSpeaker);
    if h.object_class(pc) == Class::Missing {
        return 0;
    }
    h.set(Field::CurrentReply, link);
    let reply = d.link_index(LinkAt::Entry(current, link));
    if !players.is_empty() {
        for p in &players {
            if p.player != player {
                let pc = h.get(Field::PcSpeaker);
                // The speaker is looked up (GetSpeaker may run) but the GUI gets the PC speaker.
                reply_speaker(h, d, reply, pc, p.player);
                let pc = h.get(Field::PcSpeaker);
                reply_chosen(h, p.player, link, entry, reply, pc);
            }
            let (quest, quest_entry) = d.quest(NodeAt::Reply(reply));
            h.call(Call::Journal { quest, entry: quest_entry, player: p.player }, At::Quest(NodeAt::Reply(reply)));
            let (plot, percent) = d.plot(NodeAt::Reply(reply));
            h.call(Call::PlotXp { plot, percent }, At::None);
        }
        let pc = h.get(Field::PcSpeaker);
        h.set(Field::LastReplySpeaker, pc);
    }
    if flag2 == 0 {
        reply_delay(h, d, reply);
    }
    node_scripts(h, d, NodeAt::Reply(reply));
    let count = d.link_count(NodeAt::Reply(reply));
    for i in 0..count {
        let at = LinkAt::Reply(reply, i);
        let index = d.link_index(at);
        if !speaker_ok(h, d, index) {
            continue;
        }
        if condition(h, d, at) {
            let obj = h.object_id();
            return h.call(Call::ObjSendEntry { obj, entry: index }, At::None).value;
        }
    }
    h.set(Field::Ended, 1);
    h.set(Field::EndedWaiting, 1);
    0
}

/// The reply's delay before the next line ( from its Delay, its reading time or
/// none; an animated cut waits no time) and its wait flags (none in an animated cut).
fn reply_delay(h: &mut dyn Host, d: &dyn Nodes, reply: u32) {
    let obj = h.object_id();
    let n = NodeAt::Reply(reply);
    let wait = d.wait_flags(n);
    let has_links = d.link_count(n) != 0;
    if wait & 2 == 0 {
        if d.delay_source(n) == u32::MAX {
            if !h.animated_cut() {
                h.call(Call::Delay { obj }, At::Delay { reply, minimum: None, has_links });
            } else {
                h.call(Call::SetDelay { obj, seconds: 0 }, At::None);
            }
        } else {
            h.call(Call::Delay { obj }, At::Delay { reply, minimum: Some(0), has_links });
        }
    } else {
        let minimum = d.delay(n);
        h.call(Call::Delay { obj }, At::Delay { reply, minimum: Some(minimum), has_links });
    }
    let flags = if !h.animated_cut() { wait } else { 0 };
    h.call(Call::SetWaitFlags { obj, flags }, At::None);
}

/// The end of a conversation for the object's own steps: EndConversation (or the abort
/// script), the delay and pending step cleared, the dialogue to be deleted.
fn finish(h: &mut dyn Host) {
    end_script_call(h, 0);
    h.set(Field::DelayEnd, 0);
    h.set(Field::DelayEndMs, 0);
    h.set(Field::Pending, 0);
    h.set(Field::DeleteDialog, 1);
}

fn end_script_call(h: &mut dyn Host, flag: u32) {
    let obj = h.object_id();
    h.call(Call::EndScript { obj, flag }, At::None);
}

fn is_dialog_delay(h: &mut dyn Host) -> u32 {
    let obj = h.object_id();
    h.call(Call::IsDialogDelay { obj }, At::None).value
}

/// CSWSObject::SendDialogEntry: the entry goes out now (CSWSDialog::SendDialogEntry)
/// unless the conversation is paused or a delay runs, when it waits. Status 10
/// (a speaker not there yet) waits too. A failed send ends the conversation.
pub fn obj_send_entry(h: &mut dyn Host, entry: u32) -> u32 {
    if h.get(Field::Dialog) == 0 {
        return 0;
    }
    if entry == u32::MAX || (h.get(Field::Paused) == 0 && is_dialog_delay(h) == 0) {
        h.set(Field::Skip, 0);
        let obj = h.object_id();
        let ret = h.call(Call::DialogSendEntry { obj, player: u32::MAX, entry }, At::None);
        if ret.extra[0] == 10 {
            h.set(Field::Pending, 1);
            h.set(Field::PendingEntry, entry);
            return 1;
        }
        if ret.value == 0 {
            if h.get(Field::Dialog) != 0 {
                finish(h);
            }
            return 0;
        }
        return 1;
    }
    h.set(Field::Pending, 1);
    h.set(Field::PendingEntry, entry);
    1
}

/// CSWSObject::SendDialogReplies: likewise for the replies.
pub fn obj_send_replies(h: &mut dyn Host) -> u32 {
    if h.get(Field::Dialog) == 0 {
        return 0;
    }
    if h.get(Field::Paused) == 0 && is_dialog_delay(h) == 0 {
        h.set(Field::Skip, 0);
        let obj = h.object_id();
        let r = h.call(Call::SendReplies { obj, player: u32::MAX }, At::None);
        if r.value == 0 {
            finish(h);
        }
        return 1;
    }
    h.set(Field::Pending, 1);
    h.set(Field::PendingEntry, u32::MAX);
    1
}

/// CSWSObject::ReplyDialog: HandleReply; a conversation that ends there is finished.
pub fn reply_dialog(h: &mut dyn Host, player: u32, link: u32, abort: u32, entry: u32, flag2: u32) -> u32 {
    if h.get(Field::Dialog) == 0 {
        return 0;
    }
    let obj = h.object_id();
    let r = h.call(Call::HandleReply { player, obj, link, abort, entry, flag2 }, At::None);
    if r.value == 0 && h.get(Field::Dialog) != 0 {
        finish(h);
    }
    1
}

/// CSWSObject::UpdateDialog, every frame for the conversation the GUI shows: lip
/// sync, hostile actions against the players cleared, and when the delay is over the pending
/// entry or replies go out; a finished conversation stops once its sound has.
pub fn update_dialog(h: &mut dyn Host) -> u32 {
    let owner = h.get(Field::Conversation);
    let obj = h.object_id();
    if owner == INVALID_OBJECT || owner != obj {
        return 0;
    }
    h.call(Call::LipSync, At::None);
    h.call(Call::ClearHostile, At::None);
    if h.get(Field::Paused) != 0 {
        return 1;
    }
    if is_dialog_delay(h) == 0 && h.get(Field::Pending) != 0 {
        if !h.animated_cut() && h.get(Field::WaitSound) != 0 && h.call(Call::SoundPlaying { obj }, At::None).value != 0 {
            return 1;
        }
        h.set(Field::Pending, 0);
        h.set(Field::WaitSound, 0);
        let pending = h.get(Field::PendingEntry);
        if pending == u32::MAX {
            return h.call(Call::ObjSendReplies { obj }, At::None).value;
        }
        return h.call(Call::ObjSendEntry { obj, entry: pending }, At::None).value;
    }
    if h.get(Field::EndedWaiting) != 0 && h.call(Call::SoundPlaying { obj }, At::None).value == 0 {
        h.call(Call::StopDialog { obj }, At::None);
    }
    1
}

/// CSWSObject::StopDialog: the owner ends the conversation (end script, the
/// dialogue deleted); anyone else leaves the owner's.
pub fn stop_dialog(h: &mut dyn Host) -> u32 {
    let obj = h.object_id();
    if h.is_creature() {
        h.call(Call::LockOrientation { obj, target: INVALID_OBJECT, flag: 0 }, At::None);
    }
    let owner = h.get(Field::Conversation);
    if owner == INVALID_OBJECT {
        return 0;
    }
    if owner != obj {
        if h.object_class(owner) != Class::Missing {
            h.call(Call::RemoveObject { obj: owner, id: obj }, At::None);
            h.set(Field::Conversation, INVALID_OBJECT);
        }
        return 1;
    }
    if h.get(Field::Dialog) == 0 {
        return 0;
    }
    end_script_call(h, 0);
    h.set(Field::DelayEnd, 0);
    h.set(Field::DelayEndMs, 0);
    h.set(Field::Pending, 0);
    h.set(Field::Paused, 0);
    free_dialog(h);
    h.set(Field::Dialog, 0);
    1
}

fn free_dialog(h: &mut dyn Host) {
    if h.get(Field::Dialog) == 0 {
        return;
    }
    h.call(Call::FreeDialog, At::None);
}

/// CSWSObject::RemoveObjectFromDialog: `id` leaves the object's conversation; the
/// conversation stops when that was its last player (or with no players, when `id` is the
/// invalid object).
pub fn remove_object(h: &mut dyn Host, id: u32) -> u32 {
    let obj = h.object_id();
    if h.get(Field::Dialog) == 0 || obj == id {
        return 0;
    }
    if h.players().is_empty() {
        if id == INVALID_OBJECT {
            return stop_call(h);
        }
        return 1;
    }
    let removed = h.call(Call::RemovePlayer { player: id }, At::None);
    if removed.value == 0 {
        return stop_call(h);
    }
    1
}

fn stop_call(h: &mut dyn Host) -> u32 {
    let obj = h.object_id();
    h.call(Call::StopDialog { obj }, At::None).value
}

pub fn delete_dialog(h: &mut dyn Host) {
    if h.get(Field::Dialog) != 0 {
        free_dialog(h);
        h.set(Field::Dialog, 0);
    }
    h.set(Field::DeleteDialog, 0);
}

/// RunEndConversationScript: EndConverAbort unless the conversation ended normally
/// after EndConversation the creatures (OnEndDialog
/// ) and placeables (CSWSPlaceable::OnEndDialog) of the owner's area hear of it
/// or just the owner with `flag`.
pub fn end_script(h: &mut dyn Host, d: &dyn Nodes, flag: u32) {
    let obj = h.object_id();
    if h.get(Field::Ended) == 0 || h.get(Field::EndRan) != 0 {
        let name = d.end_script(true);
        h.call(Call::RunScript { obj, script: name, params: None }, At::End { abort: true });
        return;
    }
    h.set(Field::EndRan, 1);
    let name = d.end_script(false);
    h.call(Call::RunScript { obj, script: name, params: None }, At::End { abort: false });
    let owner = h.get(Field::Owner);
    let Some(owner) = h.as_object(owner) else { return };
    let tell = |h: &mut dyn Host, target: u32| match h.object_class(target) {
        Class::Creature => {
            h.call(Call::EndDialogCreature { obj: target, owner }, At::None);
        }
        Class::Placeable => {
            h.call(Call::EndDialogPlaceable { obj: target, owner }, At::None);
        }
        _ => {}
    };
    if flag != 0 {
        tell(h, owner);
        return;
    }
    let Some(ids) = h.area_objects(owner) else { return };
    for id in ids {
        tell(h, id);
    }
}

/// CSWSObject::SetDialogOwner.
pub fn set_dialog_owner(h: &mut dyn Host, id: u32) {
    h.set(Field::Conversation, id);
}

/// : the object's wait flags.
pub fn set_wait_flags(h: &mut dyn Host, flags: u32) {
    h.set(Field::WaitFlags, flags);
}

/// : the owner's AI level kept and raised to 3 (the field only: the object stays
/// in its AI list), and the owner noted.
pub fn save_owner_ai(h: &mut dyn Host) {
    let level = h.get(Field::AiLevel);
    h.set(Field::OwnerAiLevel, level);
    if (level as i32) < 3 {
        h.set(Field::AiLevel, 3);
    }
    let id = h.object_id();
    h.set(Field::Owner, id);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A host that answers CheckScript's RunScript with one recorded answer.
    struct OneRun(Ret, Vec<Call>);

    impl Host for OneRun {
        fn get(&mut self, _: Field) -> u32 {
            0
        }
        fn set(&mut self, _: Field, _: u32) {}
        fn players(&mut self) -> Vec<Player> {
            Vec::new()
        }
        fn clear_players(&mut self) {}
        fn set_params(&mut self, _: Params) {}
        fn object_id(&mut self) -> u32 {
            0xc2
        }
        fn object_tag(&mut self) -> Option<Vec<u8>> {
            Some(b"Prologue".to_vec())
        }
        fn is_creature(&mut self) -> bool {
            false
        }
        fn object_class(&mut self, _: u32) -> Class {
            Class::Placeable
        }
        fn as_object(&mut self, id: u32) -> Option<u32> {
            Some(id)
        }
        fn area_objects(&mut self, _: u32) -> Option<Vec<u32>> {
            None
        }
        fn player_creature(&mut self) -> u32 {
            0xd0
        }
        fn client_id(&mut self, id: u32) -> u32 {
            id
        }
        fn animated_cut(&mut self) -> bool {
            false
        }
        fn node_text(&mut self, _: NodeAt, _: u8) -> Vec<u8> {
            Vec::new()
        }
        fn call(&mut self, c: Call, _: At) -> Ret {
            self.1.push(c);
            self.0
        }
    }

    #[test]
    fn check_script_answers_as_the_game() {
        let name = crate::model::res_from_text(b"c_local_set");
        let run = |r: Ret| {
            let mut h = OneRun(r, Vec::new());
            let v = check_script(&mut h, name);
            assert_eq!(h.1, [Call::VmRun { name, obj: 0xc2, params: None }]);
            v
        };
        assert_eq!(run(Ret { value: 1, extra: [3, 0] }), 0, "c_local_set's 0");
        assert_eq!(run(Ret { value: 1, extra: [3, 1] }), 1);
        assert_eq!(run(Ret { value: 1, extra: [3, 0x40] }), 1, "any int but 0");
        assert_eq!(run(Ret { value: 1, extra: [4, 1] }), 0, "not an int");
        assert_eq!(run(Ret { value: 1, extra: [3 | 1 << 31, 1] }), 0, "no return value found");
        assert_eq!(run(Ret { value: 0, extra: [0, 0] }), 0, "the script didn't run");
        assert_eq!(run(Ret { value: 0x00db_d25c, extra: [0, 0] }), 0x00db_d25c, "RunScript's answer as it is");
        let mut h = OneRun(Ret::of(0), Vec::new());
        assert_eq!(check_script(&mut h, [0; 16]), 1, "no script passes");
        assert!(h.1.is_empty());
    }

    #[test]
    fn script_parameters_left_open_match_any() {
        let game = Call::CheckScript { obj: 1, script: [1; 16], params: Some(Params { ints: [1, 2, 3, 4, 5], text: b"x".to_vec() }) };
        assert!(game.matches(&Call::CheckScript { obj: 1, script: [1; 16], params: None }));
        assert!(!game.matches(&Call::CheckScript { obj: 1, script: [1; 16], params: Some(Params::default()) }));
        assert!(!game.matches(&Call::CheckScript { obj: 2, script: [1; 16], params: None }));
    }

    /// Entries as link counts, like the game's arrays: reading a link past an entry's own array
    /// is the access violation of livebatch H8 (a new entry's null link array).
    struct Strict(Vec<u32>);

    impl Nodes for Strict {
        fn entry_count(&self) -> u32 {
            self.0.len() as u32
        }
        fn start_count(&self) -> u32 {
            0
        }
        fn link_count(&self, n: NodeAt) -> u32 {
            match n {
                NodeAt::Entry(e) => self.0.get(e as usize).copied().unwrap_or(0),
                NodeAt::Reply(_) => 0,
            }
        }
        fn link_index(&self, at: LinkAt) -> u32 {
            if let LinkAt::Entry(e, i) = at {
                assert!(i < self.0[e as usize], "link {i} read from entry {e}, which has {} links", self.0[e as usize]);
            }
            0
        }
        fn link_script(&self, at: LinkAt, _: Which) -> Res {
            if let LinkAt::Entry(e, i) = at {
                assert!(i < self.0[e as usize], "link {i} read from entry {e}");
            }
            [0; 16]
        }
        fn link_params(&self, _: LinkAt, _: Which) -> Params {
            Params::default()
        }
        fn link_not(&self, _: LinkAt, _: Which) -> bool {
            false
        }
        fn link_logic(&self, _: LinkAt) -> i32 {
            0
        }
        fn display_inactive(&self, _: LinkAt) -> bool {
            false
        }
        fn speaker(&self, _: u32) -> Vec<u8> {
            Vec::new()
        }
        fn listener(&self, _: NodeAt) -> Vec<u8> {
            Vec::new()
        }
        fn node_script(&self, _: NodeAt, _: Which) -> Res {
            [0; 16]
        }
        fn node_params(&self, _: NodeAt, _: Which) -> Params {
            Params::default()
        }
        fn quest(&self, _: NodeAt) -> (Vec<u8>, u32) {
            (Vec::new(), 0)
        }
        fn plot(&self, _: NodeAt) -> (i32, u32) {
            (0, 0)
        }
        fn wait_flags(&self, _: NodeAt) -> u32 {
            0
        }
        fn delay(&self, _: NodeAt) -> u32 {
            0
        }
        fn delay_source(&self, _: NodeAt) -> u32 {
            0
        }
        fn unskippable(&self, _: NodeAt) -> u32 {
            0
        }
        fn sound_exists(&self, _: NodeAt) -> u8 {
            0
        }
        fn end_script(&self, _: bool) -> Res {
            [0; 16]
        }
    }

    /// Two players in a conversation at entry 1; the first player's ReplyNode moves the
    /// conversation to `to` (a host that answers synchronously, as the co-op vote did).
    struct Moves {
        fields: std::collections::HashMap<Field, u32>,
        to: u32,
        sent: Vec<(u32, u32, Vec<i32>, u32)>,
        notes: Vec<String>,
    }

    impl Moves {
        fn new(to: u32) -> Moves {
            let mut fields = std::collections::HashMap::new();
            fields.insert(Field::Dialog, 1);
            fields.insert(Field::CurrentEntry, 1);
            Moves { fields, to, sent: Vec::new(), notes: Vec::new() }
        }
    }

    impl Host for Moves {
        fn get(&mut self, f: Field) -> u32 {
            self.fields.get(&f).copied().unwrap_or(0)
        }
        fn set(&mut self, f: Field, v: u32) {
            self.fields.insert(f, v);
        }
        fn players(&mut self) -> Vec<Player> {
            vec![Player { player: 0, object: 0x10, language: 0 }, Player { player: 1, object: 0x11, language: 0 }]
        }
        fn clear_players(&mut self) {}
        fn set_params(&mut self, _: Params) {}
        fn note(&mut self, text: String) {
            self.notes.push(text);
        }
        fn object_id(&mut self) -> u32 {
            2
        }
        fn object_tag(&mut self) -> Option<Vec<u8>> {
            None
        }
        fn is_creature(&mut self) -> bool {
            false
        }
        fn object_class(&mut self, _: u32) -> Class {
            Class::Creature
        }
        fn as_object(&mut self, id: u32) -> Option<u32> {
            Some(id)
        }
        fn area_objects(&mut self, _: u32) -> Option<Vec<u32>> {
            None
        }
        fn player_creature(&mut self) -> u32 {
            0x10
        }
        fn client_id(&mut self, id: u32) -> u32 {
            id
        }
        fn animated_cut(&mut self) -> bool {
            false
        }
        fn node_text(&mut self, _: NodeAt, _: u8) -> Vec<u8> {
            Vec::new()
        }
        fn call(&mut self, c: Call, _: At) -> Ret {
            if let Call::ReplyNode { player, entry, links, active, .. } = c {
                self.sent.push((player, entry, links, active));
                if player == 0 {
                    let to = self.to;
                    self.fields.insert(Field::CurrentEntry, to);
                }
                return Ret::of(1);
            }
            Ret::default()
        }
    }

    /// Livebatch H8: player 0's reply list moved the conversation to an entry without links
    /// player 1's pass built its slots from the stale entry and read the new one's missing link
    /// array. the engine reads the current entry in every pass.
    #[test]
    fn replies_follow_the_entry_a_players_call_moved_to() {
        let d = Strict(vec![1, 1, 0]);
        let mut h = Moves::new(2);
        send_replies(&mut h, &d, u32::MAX);
        assert_eq!(h.sent.len(), 2, "both players are sent the replies");
        assert_eq!((h.sent[0].0, h.sent[0].1), (0, 1));
        assert_eq!((h.sent[1].0, h.sent[1].1), (1, 2), "the second player is sent the entry now current");
        assert_eq!(h.sent[1].3, 1, "its single slot: no links");
        assert_eq!(h.get(Field::Ended), 1, "no replies ends the conversation");
    }

    /// the game's slot array is sized once; an entry with more links than it was made for would
    /// overrun it. The links beyond are left out and logged.
    #[test]
    fn a_longer_entry_than_the_slots_were_made_for_is_cut_and_logged() {
        let d = Strict(vec![1, 1, 3]);
        let mut h = Moves::new(2);
        send_replies(&mut h, &d, u32::MAX);
        assert_eq!(h.sent.len(), 2);
        assert_eq!(h.sent[1].1, 2);
        assert!(h.sent[1].2.len() <= 2 && h.sent[1].3 <= 2, "{:?}", h.sent[1]);
        assert_eq!(h.notes.len(), 1, "{:?}", h.notes);
        assert!(h.notes[0].contains("entry 2 has 2 more links"), "{}", h.notes[0]);
    }
}
