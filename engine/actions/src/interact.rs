//! What the objects' interaction handlers share: the action node they run, the effects they
//! have on the game as data (`Call`), and the world they read (`InteractWorld`), in the game's
//! terms.

use tsl_walkmesh::Vec3;

pub use tsl_nwscript::commands::actions::{GROUP_CURRENT, GROUP_NEW, Outcome, kind};

/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;

/// One of a node's parameters as the handlers add it back (AddActionToFront's type and value
/// pairs: 1 int, 2 float, 3 object, 4 string).
#[derive(Clone, Debug, PartialEq)]
pub enum Param {
    Int(i32),
    Float(f32),
    Object(u32),
    String(Vec<u8>),
}

impl Param {
    /// The value word a node keeps as a handler's memcpy reads it (a string is a
    /// pointer: 0 here).
    pub fn word(&self) -> u32 {
        match self {
            Param::Int(v) => *v as u32,
            Param::Float(f) => f.to_bits(),
            Param::Object(o) => *o,
            Param::String(_) => 0,
        }
    }

    /// AddActionToFront's type number.
    pub fn type_code(&self) -> u32 {
        match self {
            Param::Int(_) => 1,
            Param::Float(_) => 2,
            Param::Object(_) => 3,
            Param::String(_) => 4,
        }
    }

    /// Equal as the game would see it (floats by their bits).
    pub fn same(&self, other: &Param) -> bool {
        match (self, other) {
            (Param::Float(a), Param::Float(b)) => a.to_bits() == b.to_bits(),
            (a, b) => a == b,
        }
    }
}

/// The action node a handler runs (CSWSObjectActionNode): its group and parameters
#[derive(Clone, Copy, Debug)]
pub struct Node<'a> {
    pub group: u16,
    pub params: &'a [Param],
}

impl Node<'_> {
    /// The parameter count.
    pub fn count(&self) -> usize {
        self.params.len()
    }

    /// Parameter `i`'s value word (0 past the count: the constructor's zeros).
    pub fn word(&self, i: usize) -> u32 {
        self.params.get(i).map_or(0, Param::word)
    }

    pub fn int(&self, i: usize) -> i32 {
        self.word(i) as i32
    }

    pub fn object(&self, i: usize) -> u32 {
        self.word(i)
    }

    pub fn float(&self, i: usize) -> f32 {
        f32::from_bits(self.word(i))
    }

    /// Parameter `i`'s string (empty for anything else).
    pub fn text(&self, i: usize) -> &[u8] {
        match self.params.get(i) {
            Some(Param::String(s)) => s,
            _ => &[],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoveToPoint {
    pub group: u16,
    pub point: Vec3,
    pub area: u32,
    pub target: u32,
    pub run: u32,
    pub range: f32,
    pub timeout: f32,
    pub client_path: u32,
    pub client_path_id: u32,
    pub formation: u32,
    pub bits_7: u32,
    pub shorten: u32,
    pub bit_9: u32,
    pub offset: [f32; 2],
    pub timer: (u32, u32),
    pub bit_10: u32,
}

impl MoveToPoint {
    /// The move every interaction handler queues: run to `point` in `area` for `target`
    /// within `range`, everything else 0.
    pub fn run_to(group: u16, point: Vec3, area: u32, target: u32, range: f32) -> MoveToPoint {
        MoveToPoint {
            group,
            point,
            area,
            target,
            run: 1,
            range,
            timeout: 0.0,
            client_path: 0,
            client_path_id: 0,
            formation: 0,
            bits_7: 0,
            shorten: 0,
            bit_9: 0,
            offset: [0.0; 2],
            timer: (0, 0),
            bit_10: 0,
        }
    }

    /// Equal as the game would see it (floats by their bits).
    pub fn same(&self, other: &MoveToPoint) -> bool {
        let bits = |m: &MoveToPoint| {
            (
                m.group,
                m.point.map(f32::to_bits),
                m.area,
                m.target,
                m.run,
                m.range.to_bits(),
                m.timeout.to_bits(),
                (m.client_path, m.client_path_id, m.formation, m.bits_7, m.shorten, m.bit_9),
                m.offset.map(f32::to_bits),
                m.timer,
                m.bit_10,
            )
        };
        bits(self) == bits(other)
    }
}

/// A CScriptEvent a handler posts (its type at +0 and the integers, strings and objects it sets,
/// in index order from 0).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScriptEvent {
    pub kind: u16,
    pub integers: Vec<i32>,
    pub strings: Vec<Vec<u8>>,
    pub objects: Vec<u32>,
}

impl ScriptEvent {
    pub fn new(kind: u16) -> ScriptEvent {
        ScriptEvent { kind, ..ScriptEvent::default() }
    }
}

/// The script events the handlers post (CScriptEvent +0).
pub mod script_event {
    pub const DIALOGUE: u16 = 7;
    /// A creature entered a trigger (object 0): a trap's goes off (the mines' failures).
    pub const ENTERED: u16 = 0xc;
    /// The module's OnActivateItem (object 0 the item).
    pub const ACTIVATE_ITEM: u16 = 0x14;
    /// A trap disarmed: OnDisarm.
    pub const DISARMED: u16 = 0x18;
    pub const USED: u16 = 0x19;
    pub const TRAP_TRIGGERED: u16 = 0x1a;
    pub const LOCKED: u16 = 0x1c;
    pub const UNLOCKED: u16 = 0x1d;
    pub const FAIL_TO_OPEN: u16 = 0x22;
}

/// AddEventDeltaTime's event types the handlers use (its fifth argument).
pub mod event_kind {
    /// An item to destroy.
    pub const DESTROY_OBJECT: u32 = 0xb;
    /// The target door or placeable unlocked, locked.
    pub const UNLOCK_OBJECT: u32 = 0xc;
    pub const LOCK_OBJECT: u32 = 0xd;
    /// A CScriptEvent for the object's scripts.
    pub const SCRIPT: u32 = 10;
}

/// A creature's handler flags the interaction handlers keep between runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Flag {
    /// : the unlock's working animation started.
    UnlockAnimated,
    /// : the unlock faced its target (AIActionDropItem's animation flag too).
    Faced,
    /// : the lock's working animation started.
    LockAnimated,
    /// : AIActionHeal's animation started.
    Healing,
    /// : a mine action's working animation started (the five mine handlers').
    Mine,
    /// : AIActionPickUpItem's working animation started.
    PickingUp,
    /// : a jump (AIActionJumpToPoint, AIActionJumpToObject) was made.
    Jumped,
}

impl Flag {
    /// The field's offset in a CSWSCreature.
    pub fn offset(self) -> usize {
        match self {
            Flag::UnlockAnimated => 0x1088,
            Flag::Faced => 0x10ac,
            Flag::LockAnimated => 0x108c,
            Flag::Healing => 0x1080,
            Flag::Mine => 0x1084,
            Flag::PickingUp => 0x1094,
            Flag::Jumped => 0x113c,
        }
    }
}

/// What a trap is on: a trigger (a mine), a door or a placeable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TrapOn {
    Trigger,
    Door,
    Placeable,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TriggerTrap {
    pub trap_type: u8,
    pub script: Option<Vec<u8>>,
    pub detect_dc: Option<i32>,
    pub disarm_dc: Option<i32>,
    pub is_trap: u32,
    pub detectable: u32,
    pub disarmable: u32,
    pub faction: u32,
    pub owner: Option<i32>,
    pub field_244: Option<u32>,
    pub name: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ArmedTrap {
    pub trap_type: u8,
    pub script: Vec<u8>,
    pub detect_dc: u8,
    pub disarm_dc: u8,
    pub owner: i32,
}

/// What a handler does to the game, in the order it does it. The world makes each one (the
/// DLL with the game's function, tsl-sim on its objects).
#[derive(Clone, Debug, PartialEq)]
pub enum Call {
    /// The virtual at 0xc0 on the running object (`void_return` on the classes seen).
    FacingHook(u32),
    /// CGuiInGame::SetGlobalDialogState(state) on the client's in-game GUI.
    DialogState(u32),
    /// on the creature `id` (2: SetActivity(0x3f00, 0, 0)).
    ResetActivity { id: u32, n: u32 },
    /// CSWSCreature::SetActivity(flags, on, extra) on `id`.
    SetActivity { id: u32, flags: u32, on: u32, extra: u32 },
    /// CSWSObject::AddActionToFront(kind, group, params) on `object`.
    AddActionToFront { object: u32, kind: u32, group: u16, params: Vec<Param> },
    /// CSWSCreature::AddMoveToPointActionToFront on `object`.
    AddMoveToFront { object: u32, mv: MoveToPoint },
    /// CServerAIMaster::AddEventDeltaTime(0, 0, caller, object, kind, data) (AddEventAbsoluteTime
    /// when `absolute`): `script` is the CScriptEvent of a kind-10 event, None a null data.
    Event { caller: u32, object: u32, kind: u32, script: Option<ScriptEvent>, absolute: bool },
    /// CSWSCreature::BroadcastVoiceChat(chat) by `id`.
    VoiceChat { id: u32, chat: u8 },
    /// CSWSCreature::SendFeedbackMessage(message, data) to `id`: data null, or a message data
    /// with object 0 set.
    Feedback { id: u32, message: u32, object: Option<u32> },
    /// CSWSCreature::BroadcastSkillData(data) by `id`: objects 0.. and integers 0.. set in
    /// order (None: the game sends an uninitialized local there).
    SkillData { id: u32, objects: Vec<u32>, integers: Vec<Option<i32>> },
    /// CSWSCreature::StartGuiTimingBar(ms, kind) and StopGuiTimingBar on `id`.
    StartTimingBar { id: u32, ms: u32, kind: u8 },
    StopTimingBar { id: u32 },
    /// A creature flag written.
    SetFlag { id: u32, flag: Flag, value: u32 },
    /// CSWSDoor::OpenDoor(opener) on `door`.
    OpenDoor { door: u32, opener: u32 },
    SetLocked { target: u32, door: bool, locked: u32 },
    /// on the party table: the party earns `xp`.
    GiveXp { xp: u32 },
    /// An item's stack written.
    SetStackSize { item: u32, size: u32 },
    /// CSWSMessage::SendServerPlayerItemUpdate_DestroyItem(item) to `id`'s player.
    DestroyItemMessage { id: u32, item: u32 },
    /// The virtual at 0x7c (SetAnimation) on `id`.
    SetAnimation { id: u32, animation: u32 },
    /// CExoSound::Play3DOneShotSound(sound, position, 0, 0x16, 0, 0, 0, 0) (answers in
    /// `InteractWorld::play_sound`).
    /// CSWSPlaceable::OpenInventory(opener, 0) on `placeable`.
    OpenPlaceableInventory { placeable: u32, opener: u32 },
    SetOpening { placeable: u32, opening: u32 },
    SetPlaceableSpeed { placeable: u32, speed: f32 },
    /// CSWSItem::OpenInventory(opener) and CloseInventory(opener, 1) on `item`.
    OpenItemInventory { item: u32, opener: u32 },
    CloseItemInventory { item: u32, opener: u32 },
    /// CSWSObject::SetPosition(position, 1, 1, 0) and SetOrientation(facing) on `id`.
    SetPosition { id: u32, position: Vec3 },
    SetOrientation { id: u32, facing: Vec3 },
    /// The client object's position and orientation (its client creature's virtuals 0x8c and
    /// 0x88) for the server object `id`.
    ClientSetPosition { id: u32, position: Vec3 },
    ClientSetOrientation { id: u32, facing: Vec3 },
    /// The server creature `id`'s client creature's virtual 0x8c (its position).
    ClientCreatureSetPosition { id: u32, position: Vec3 },
    /// CClientExoApp::ChangeCharacter(-3, 0).
    ChangeCharacter,
    GuiDialogMember(u32),
    GuiF78(u32),
    /// CExoInput::SetActive(on).
    InputActive(u32),
    /// CGuiInGame::StartGlobalFade(0, 0.0, 0.75, black).
    StartGlobalFade,
    /// CSWSObject::ClearAllActions(flag) on `id`, and CSWCObject::ClearAllActions on the client
    /// party's character in `slot`.
    ClearAllActions { id: u32, flag: u32 },
    ClientClearAllActions { slot: u32 },
    /// The client party's character in `slot` placed at its follow point round the leader
    /// (CSWPartyFollowDataArray's point turned by the path's angle, ComputeSafeLocation within
    /// 10 m, the character's virtual 0x8c).
    PlaceFollower { slot: u32 },
    /// A CGameEffect of type 4 applied to `id` (ApplyEffect(effect, 0, 0)), and = 1.
    Revive { id: u32 },
    /// A party member's = 1, its position, its facing: where it stood
    /// when its conversation began.
    SavePartyPlace { id: u32, position: Vec3, facing: Vec3 },
    /// CSWSCreature::RemoveSpellActionFromRound and ProcessPendingCombatActions on `id`.
    RemoveSpellFromRound { id: u32 },
    ProcessPendingCombat { id: u32 },
    /// A creature's word at `offset` written.
    SetField { id: u32, offset: usize, value: u32, round: bool },
    /// The running node's bytes at `offset` written (`bytes` of `value`: a parameter's value at
    /// 0x38 + 4i, the count at 0x6e).
    NodeWrite { offset: usize, value: u32, bytes: u8 },
    /// CSWPartyMemberData::SetCombatMessage(message) on the client party's slot of `id`.
    PartyCombatMessage { id: u32, message: u32 },
    /// CSWSCreature::SetCombatState(a, b, c) on `id`.
    SetCombatState { id: u32, a: u32, b: u32, c: u32 },
    /// One of `id`'s combat round's functions.
    Round { id: u32, call: RoundCall },
    CastTravelTime { id: u32 },
    /// on `id`: the item's spell goes
    /// off.
    ItemCast { id: u32, spell: u32, point: Vec3, target: u32, item: u32 },
    /// on `item`: a charge of the property used.
    UseCharge { item: u32, property: u32, user: u32 },
    /// CSWSObject::RemoveEffectById(id, effect) (the two words of the effect's id).
    RemoveEffect { id: u32, effect: (u32, u32) },
    /// A CGameEffect of `kind` with integer 0 `value`, its creator `creator`, applied to `id`.
    ApplyEffect { id: u32, kind: u16, creator: u32, value: i32 },
    /// CSWSMessage::SendServerToPlayerInventory_DropCancel(player, item): `id` is the player's
    /// (the client object's +4).
    DropCancel { id: u32, item: u32 },
    /// CSWSItem::AddToArea(the dropper's area, position, 1): the item put down there.
    AddItemToArea { item: u32, position: Vec3 },
    /// : the player told the item is down (message 0xc, 3).
    ItemDroppedMessage { id: u32, item: u32 },
    /// CSWSMessage::SendServerToPlayerInventory_PickupCancel(player, item): `id` is the player's.
    PickupCancel { id: u32, item: u32 },
    /// : the player told the item is picked up.
    PickedUpMessage { id: u32, item: u32 },
    /// on the actor: a Pazaak card's stack taken off the party's count.
    TakeCard { item: u32 },
    /// The in-game GUI told the item's name, and its inventory
    /// notice.
    GuiItemName,
    GuiInventory { event: u8, argument: u32 },
    /// on the creature `id`: that much gold taken (with its feedback).
    TakeGold { id: u32, amount: u32 },
    /// on the item: its possessor cleared.
    ReleaseItem { item: u32 },
    // --- the mine handlers' (mines.rs) ---
    /// CServerAIMaster::AddEventDeltaTime(0, ms, caller, object, kind, data): an event `ms` later
    /// (`script` the CScriptEvent of a kind-10 event).
    EventAfter { ms: u32, caller: u32, object: u32, kind: u32, script: Option<ScriptEvent> },
    /// The trap's "flagged" field written 1 (a trigger's, a door's, a placeable's
    /// ): AIActionFlagMine's success.
    SetTrapFlagged { target: u32, on: TrapOn },
    /// on the player's CSWSMessage: the examine
    /// result sent to `id`'s player.
    ExamineMineMessage { id: u32, target: u32, success: u32 },
    /// CSWCCreature::PlaySoundSetSound(sound, flag) on the server creature `id`'s client creature.
    PlaySoundSet { id: u32, sound: u32, flag: u32 },
    /// CSWSObject::SetFadeOutTime(ms) on `id` (a disarmed or recovered mine).
    SetFadeOutTime { id: u32, value: u32 },
    /// CExoArrayList<int>::remove(id) and (an append) on the actor's area's
    /// list of mines and trapped objects.
    AreaMineRemoved { id: u32 },
    AreaMineAdded { id: u32 },
    /// CSWSItem::LoadFromTemplate(resref) on `item`.
    LoadItemTemplate { item: u32, resref: Vec<u8> },
    /// on `item`: AIActionRecoverMine's new item
    /// given to the creature.
    SetPossessor { item: u32, possessor: u32 },
    /// where the engine's xp comes from an uninitialized local: the game's
    /// is one of `xp` (the runtime comparison takes either; tsl-sim gives the first).
    GiveXpOneOf { xp: [u32; 2] },
    /// on `trigger`: its creator and whether the player or a party
    /// member set it.
    TriggerCreator { trigger: u32, creator: u32 },
    /// The fields AIActionSetMine writes on its new trigger.
    TriggerFields { trigger: u32, fields: TriggerTrap },
    /// CSWSObject::SetPosition(position, 1, 1, 0) on the new trigger.
    PlaceTrigger { trigger: u32, position: Vec3 },
    /// on the new trigger: its four corners `size` from its own
    /// position, each at ComputeHeight's height (the trigger's z where that is 0).
    TriggerGeometry { trigger: u32, size: f32 },
    /// CSWSTrigger::AddToArea(the actor's area, position, 1).
    TriggerAddToArea { trigger: u32, position: Vec3 },
    /// The trap AIActionSetMine puts on a door or placeable (its fields written).
    ArmTrap { target: u32, on: TrapOn, trap: ArmedTrap },
    SetTrapTrigger { target: u32, on: TrapOn, trigger: u32 },
    /// CSWSCreature::ClearActivities(flags) on `id`.
    ClearActivities { id: u32, flags: u32 },
    /// on `id`: its effects of type 0x3f, and 0x2f with integer 0 of 1, removed.
    BreakConcealment { id: u32 },
    // --- the jumps' (jump.rs) and the play-animation action's (animation.rs) ---
    /// CSWSCreature::AutoCloseGUIPanels(0) and CutWaypointPath on `id`.
    AutoClosePanels { id: u32 },
    CutWaypointPath { id: u32 },
    /// CPathfindInformation::ResetInterTileSearchData, ResetGridSearchData and
    /// ResetInterAreaSearchData on `id`'s pathing record.
    ResetInterTileSearch { id: u32 },
    ResetGridSearch { id: u32 },
    ResetInterAreaSearch { id: u32 },
    /// The pathing record's (the creature it searches for) written with `id`.
    SetPathingOwner { id: u32 },
    /// CSWParty::ResetAllFollowData(&position, yaw, 1) on the client's party.
    ResetFollow { position: Vec3, yaw: f32 },
    /// CSWSCreature::UpdateSubareas(&position, area, events) on `id`: `area` is
    /// the area's object id or OBJECT_INVALID.
    UpdateSubareas { id: u32, position: Vec3, area: u32, events: u32 },
    /// CSWSCreature::AddToArea(area, x, y, z, 0, 0) on `id`: `area` is the area
    /// the standalone flow was given (the game's pointer).
    CreatureAddToArea { id: u32, area: u32, position: Vec3 },
    /// on the module: `id` leaves limbo.
    LeaveLimbo { id: u32 },
    /// CExoSound::PlayOneShotSound(CResRef(name), 0x16, 0, 0, 0.0, 0.0).
    PlayOneShot { name: Vec<u8> },
    SetAnimationStart { id: u32, day: u32, time: u32 },
    SetAnimationSpeed { id: u32, speed: f32 },
    /// A queued node deleted (CSWSObjectActionNode::~CSWSObjectActionNode) after it was taken
    /// off the head of the object's queue.
    DeleteQueuedNode { id: u32 },
    // --- the objects' own handlers (object_ai.rs, door_actions.rs, equip_actions.rs, creature_ai.rs) ---
    /// A field of the object `id` written as the handler stores it (`field.base` is the object
    /// itself: `Base::Creature` names any CSWSObject's own fields).
    Store { id: u32, field: crate::field::Field, value: u32 },
    /// The word at `field` of `id` read, `mask` set in it (`on`) or cleared, and written back.
    Bits { id: u32, field: crate::field::Field, mask: u32, on: bool },
    /// CSWSMessage::SendServerToPlayerChatMessage(volume, id, text, -1, ""): what
    /// AIActionSpeak says.
    ChatMessage { volume: u8, id: u32, text: Vec<u8> },
    /// CSWSMessage::SendServerToPlayerChatStrRefMessage(volume, id, strref).
    ChatStrRef { volume: u8, id: u32, strref: u32 },
    /// (the virtual machine's RunScriptSituation)(the node's situation, id, 1): an
    /// ActionDoCommand's script runs for `id`.
    RunSituation { id: u32 },
    /// on the server's CSWSMessage: the sound action's sound sent
    /// to `player`'s client.
    SoundMessage { player: u32, id: u32, sound: Vec<u8> },
    /// CSWSEncounter::RemoveFromActiveCreatureCount(rating, 1) on `encounter`.
    EncounterRemove { encounter: u32, rating: f32 },
    ResetAmbient { id: u32 },
    PowerItem { item: u32 },
    // --- the action adders' (adders.rs, equip_actions.rs) ---
    /// CSWSObject::AddAction(kind, group, params) on `object`: at the tail.
    AddAction { object: u32, kind: u32, group: u16, params: Vec<Param> },
    /// The value word `word` of the node `index` (head first) of `object`'s
    /// queue written.
    QueueWord { object: u32, index: usize, word: usize, value: u32 },
    /// The field at `offset` of the action `index` of `id`'s combat round's list
    /// written.
    RoundActionWord { id: u32, index: usize, offset: usize, value: u32 },
    EquipCancel { player: u32, item: u32, slot: u32 },
    UnequipCancel { player: u32, item: u32 },
    RoundEquip { id: u32, item: u32, slot: u32, flag: u32, extra: u32 },
    RoundUnequip { id: u32, item: u32, container: u32, flag: u32 },
    /// CSWSCombatRound::AddAttackAction(target, 0, feat, 1500, 1) on `id`'s round
    /// (UseFeat's).
    RoundAttack { id: u32, target: u32, feat: u16 },
    RoundAction590930 { id: u32, args: [u32; 4] },
    RoundAction5919b0 { id: u32, a: u32, point: Vec3, b: u32 },
    /// CSWSCreature::ActionManager(n) on `id`.
    ActionManager { id: u32, n: u32 },
    /// CSWSCreature::SetCombatMode(mode, flag) on `id`.
    SetCombatMode { id: u32, mode: u8, flag: u32 },
    /// CSWSObject::AddUnlockObjectAction(target, item, property) on `id`.
    AddUnlockObjectAction { id: u32, target: u32, item: u32, property: u32 },
    /// The queue's node `index` (head first) taken off and deleted
    /// (CExoLinkedList::Remove, ~CSWSObjectActionNode, operator delete).
    RemoveQueued { object: u32, index: usize },
    // --- the creature handlers' (creature_ai.rs) ---
    SetLockOrientation { id: u32, target: u32, force: u32 },
    Combat57ac30 { id: u32, target: u32 },
    Combat57a960 { id: u32 },
    /// on `id`: it stops attacking (tsl-combat's round.rs).
    StopAttacking { id: u32 },
    SetLastAttackTarget { id: u32, target: u32 },
    AddPathfindingWait { object: u32, group: u16, seconds: f32 },
    /// A new CGameEffect(1) of type `kind` (+8) with its subtype's low three bits `subtype`
    /// applied to `id`'s area at `position` facing `facing`.
    AreaEffect { id: u32, kind: u16, subtype: u16, position: Vec3, facing: Vec3 },
}

/// The combat round's functions the item cast calls, with their stack arguments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoundCall {
    /// CSWSCombatRound::StartCombatRound(target, engaged, master, 0, 0).
    Start { target: u32, engaged: u32, master: u32 },
    /// : the round a spell's (spell 0, not faked).
    SpellRound,
    /// : the round paused by the caster.
    Paused { by: u32 },
    /// SetPauseTimer(ms, 0) and DecrementRoundLength(ms, 0).
    SetPauseTimer(u32),
    DecrementRoundLength(u32),
    /// RemoveSpellAction.
    RemoveSpellAction,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Object {
    pub id: u32,
    pub kind: u8,
    pub area: u32,
    pub position: Vec3,
    pub facing: Vec3,
    pub creature: bool,
    pub door: bool,
    pub placeable: bool,
    pub item: bool,
    pub commandable: bool,
}

/// The game object types (+8) the handlers test.
pub mod object_kind {
    pub const CREATURE: u8 = 5;
    pub const ITEM: u8 = 6;
    pub const TRIGGER: u8 = 7;
    pub const PLACEABLE: u8 = 9;
    pub const DOOR: u8 = 10;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lock {
    pub door: bool,
    pub locked: u32,
    pub key_required: u32,
    pub trap: u32,
    pub faction: u32,
    pub close_dc: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Creature {
    pub party: bool,
    pub in_combat: bool,
    pub faction: u32,
    pub pc: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Placeable {
    pub useable: u32,
    pub has_inventory: u32,
    pub inventory_open: u32,
    pub opening: u32,
    pub appearance: u32,
    pub trap: u32,
    pub faction: u32,
}

/// Why the Rust can't go on: the world couldn't read something (the runtime leaves the call to the
/// game when nothing has changed yet).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Decline;

pub type Checked<T> = Result<T, Decline>;

/// What the interaction handlers read from the game, in its terms.
pub trait InteractWorld {
    /// The running object's id (+4).
    fn actor(&self) -> u32;
    /// The game object `id`, None when there is none (or none that is a CSWSObject).
    fn object(&mut self, id: u32) -> Checked<Option<Object>>;
    /// The virtual at 0x94 (GetDead) answers 1.
    fn dead(&mut self, id: u32) -> Checked<bool>;
    /// A creature's fields (None: not a creature).
    fn creature(&mut self, id: u32) -> Checked<Option<Creature>>;
    /// GetCurrentHitPoints(0) (the virtual at 0x9c), as the short it returns.
    fn current_hit_points(&mut self, id: u32) -> Checked<i16>;
    /// A creature's handler flag.
    fn flag(&mut self, id: u32, flag: Flag) -> Checked<u32>;
    /// CSWSCreature::GetIsInUseRange(target, range, 0, 0) for the creature `id`.
    fn in_use_range(&mut self, id: u32, target: u32, range: f32) -> Checked<bool>;
    /// CSWSCreature::GetUseRange(target, point, range, 0, 0) for the creature `id`: the point
    /// (zeros where it writes none) and the range it writes.
    fn use_range(&mut self, id: u32, target: u32) -> Checked<(Vec3, f32)>;
    /// `rand`.
    fn rand(&mut self) -> Checked<i32>;
    /// GetPlayerCreatureId's GetCreatureByGameObjectID: the player creature's id, None without
    /// one.
    fn player_creature(&mut self) -> Checked<Option<u32>>;
    /// CServerExoApp::GetClientObjectByObjectId(id) is there (a player's object).
    fn has_client_object(&mut self, id: u32) -> Checked<bool>;
    /// Makes `call` (in replace mode: changes the game).
    fn call(&mut self, call: Call) -> Checked<()>;
    /// A handler is about to answer 3 (failed) at the instruction `address`, because of `test`:
    /// tsl-sim logs it (a player's one-line report of "nothing happened" has its reason in the
    /// log); the game's own world, which logs nothing here, leaves it.
    fn refused(&mut self, _address: u32, _test: &'static str) {}
    /// A handler goes on without doing what was asked of it, at the instruction `address`, because
    /// of `what` (a use of a container whose window is up already, a use by a creature no client
    /// owns): tsl-sim logs it; the game's own world logs nothing.
    fn noted(&mut self, _address: u32, _what: &'static str) {}
    /// A handler that is not done sends its action round again (the action queued once more behind
    /// a walk or a wait, answer 2 with the new copy at the head): the action's type and target, the
    /// instruction `address` of the game's test that sent it round and what the test found. tsl-sim
    /// logs it, so an action that loops (a walk that never gets the creature to its use point) says
    /// so instead of standing silent; the game's own world leaves it.
    fn requeued(&mut self, _address: u32, _kind: u32, _target: u32, _why: &'static str) {}
    /// AIActionUnlockObject made its Security roll against `target`'s lock: the d20 (20 when taken
    /// out of combat: `taken`), the creature's rank with a security item's bonus, the DC (at least
    /// 1), and the game's test (`d20 + rank >= dc`) opens the lock or leaves it. tsl-sim logs it; the
    /// game's own world leaves it.
    fn unlock_roll(&mut self, _target: u32, _d20: i32, _taken: bool, _rank: i32, _dc: i32) {}
}

/// A handler's answer 3, with the game's test that gave it (`InteractWorld::refused`).
pub fn refuse<W: InteractWorld + ?Sized>(world: &mut W, address: u32, test: &'static str) -> Checked<Outcome> {
    world.refused(address, test);
    Ok(Outcome::Failed)
}

/// The trigger's fields writes: its creator and whether a party member made it.
pub const TRIGGER_CREATOR: usize = 0x328;
pub const TRIGGER_PARTY_MADE: usize = 0x354;

pub fn trigger_creator(creator: u32, player: u32, is_member: impl FnOnce(u32) -> bool) -> (u32, u32) {
    let party = creator != INVALID && (creator == player || is_member(creator));
    (creator, party as u32)
}

/// Whether `id` is a creature that is a party member below 1 hit point (the handlers' "dead or
/// dying" test after GetDead: ` && GetCurrentHitPoints(0) < 1`).
pub fn dying<W: InteractWorld + ?Sized>(world: &mut W, id: u32) -> Checked<bool> {
    match world.creature(id)? {
        Some(c) if c.party => Ok(world.current_hit_points(id)? < 1),
        _ => Ok(false),
    }
}

/// AddActionToFront on the running object.
pub fn to_front<W: InteractWorld + ?Sized>(world: &mut W, kind: u32, group: u16, params: Vec<Param>) -> Checked<()> {
    let object = world.actor();
    world.call(Call::AddActionToFront { object, kind, group, params })
}

/// AddEventDeltaTime(0, 0, caller, object, 10, a CScriptEvent of `kind`).
pub fn post_script<W: InteractWorld + ?Sized>(world: &mut W, caller: u32, object: u32, event: ScriptEvent) -> Checked<()> {
    world.call(Call::Event { caller, object, kind: event_kind::SCRIPT, script: Some(event), absolute: false })
}

/// The squared length the handlers compare, each product added in extended precision and the
/// sum stored as a float.
pub fn length_squared(v: Vec3) -> f32 {
    let (x, y, z) = (v[0] as f64, v[1] as f64, v[2] as f64);
    (x * x + y * y + z * z) as f32
}

/// `a - b` a component at a time, each stored (Vector::operator-=).
pub fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// operator*, which despite its name returns `a + b` (as `b + a`), each stored.
pub fn add(a: Vec3, b: Vec3) -> Vec3 {
    std::array::from_fn(|i| (b[i] as f64 + a[i] as f64) as f32)
}

/// vectorComponentMult: `s * v`, each stored.
pub fn scale(v: Vec3, s: f32) -> Vec3 {
    v.map(|c| (s as f64 * c as f64) as f32)
}

/// dotProd stored as a float.
pub fn dot(a: Vec3, b: Vec3) -> f32 {
    (a[0] as f64 * b[0] as f64 + a[1] as f64 * b[1] as f64 + a[2] as f64 * b[2] as f64) as f32
}

/// normalize: `v` over vector_magnitude (the sum of squares stored, its sqrt
/// stored), or (1, 0, 0) when that is below 1e-9.
pub fn normalize(v: Vec3) -> Vec3 {
    let (x, y, z) = (v[0] as f64, v[1] as f64, v[2] as f64);
    let squares = (z * z + (y * y + x * x)) as f32;
    let length = (squares as f64).sqrt() as f32;
    if (length as f64) < 1e-9 {
        return [1.0, 0.0, 0.0];
    }
    scale(v, (1.0 / length as f64) as f32)
}
