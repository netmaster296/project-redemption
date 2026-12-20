//! The player-to-server side of the protocol: the server's message handlers
//! standalone over a trait.
//!
//! A client message is 'p', a major and a minor type, then fields the handler reads with
//! CSWMessage's Read* helpers (read.rs). `CServerExoAppInternal::HandleMessage` hands every frame
//! to `HandlePlayerToServerMessage`, which finds the sender's CSWSPlayer and switches on
//! the major type; each handler switches on the minor and turns the fields into what the server
//! does: actions queued on the player's creature (attack, use, open, cast), items equipped
//! messages sent back, the pause.
//!
//! The handlers here are those functions as Rust over [`Server`], whose two methods state what the
//! code needs in the game's terms: [`Ask`] questions about the world (nothing changes) and [`Call`]
//! the game functions it calls and the fields it writes, in the order it does. The DLL
//! (legacy-hook's inputs.rs) implements `Server` over the game's memory and functions; the
//! standalone server will implement it over tsl-sim., "Player to server", has the
//! message types.

pub mod charlist;
pub mod chat_in;
pub mod cheat;
pub mod client;
pub mod input;
pub mod inventory;
pub mod levelup;
pub mod login;
pub mod mappin;
pub mod misc;
pub mod module;
pub mod objupdate;
pub mod party;
pub mod party_faction;
pub mod read;
pub mod waypoint;

pub use read::{MessageReader, Read, ReadKind};

/// A server object id.
pub type Oid = u32;
/// OBJECT_INVALID.
pub const INVALID: Oid = 0x7f00_0000;
/// An [`Ask`]'s answer for "no object".
pub const NONE: u32 = u32::MAX;

/// A player-to-server message's first byte.
pub const PLAYER_TO_SERVER: u8 = b'p';

/// Why Rust doesn't handle a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Decline {
    /// The world can't answer a question, or the message is one Rust leaves to the game.
    Left(&'static str),
    /// The game would read outside the frame or dereference null on this message; a server
    /// drops it.
    Refused(&'static str),
}

pub type Res<T> = Result<T, Decline>;

/// An action parameter, as `CSWSObject::AddAction` takes them: `(kind, pointer)` pairs, kind 1
/// an INT, 2 a FLOAT, 3 an OBJECT, 4 a CExoString.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Param {
    Int(u32),
    /// The float's bits.
    Float(u32),
    Object(Oid),
    Str(Vec<u8>),
}

impl Param {
    pub fn float(v: f32) -> Self {
        Param::Float(v.to_bits())
    }
}

/// A CScriptEvent the handler makes (`operator new(0x34)`, the constructor, the type word at +0,
/// then `SetInteger(i, v)` calls) and hands to `CServerAIMaster::AddEventDeltaTime`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ScriptEvent {
    pub kind: u16,
    /// `(index, value)`, as SetInteger was called.
    pub integers: Vec<(u32, u32)>,
}

/// A vector of three floats, by bits (what the handler passes by pointer or by value).
pub type Vec3 = [u32; 3];

pub fn vec3(v: [f32; 3]) -> Vec3 {
    v.map(f32::to_bits)
}

/// A question about the world. Nothing changes; the answer is a u32 (a BOOL as 0/1, an object
/// id or [`NONE`], a float's bits).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Ask {
    // --- players -------------------------------------------------------------------------
    /// `CServerExoApp::GetClientObjectByPlayerId(player, 1)` finds a CSWSPlayer.
    PlayerExists(u32),
    /// `CSWSPlayer::GetGameObject`: the object at the player's when it is an
    /// object of type 5 or above; its id, or NONE.
    PlayerObject(u32),
    /// The id at `*(CSWSPlayer + 0x58)` (the container the player has open).
    PlayerOpenContainer(u32),
    /// CSWSPlayer (a byte: the area-load state).
    PlayerLoadState(u32),
    /// CSWSPlayer (a byte: a character download is ready).
    PlayerDownloadReady(u32),
    /// `CSWSPlayer::PermittedToDisplayCharacterSheet(object)`.
    PlayerMayShowSheet(u32, Oid),
    /// The creature id the player's character sheet GUI shows (`**(CSWSPlayer + 0x50)`).
    PlayerSheetCreature(u32),
    PlayerDword(u32, u32),
    /// How many entries the server's player list (`CServerExoApp::GetPlayerList`) has.
    PlayerListLen,
    /// The object id of the `i`-th player of the list, in list order (`GetAtPos`, then
    /// `GetGameObject`'s +4); NONE when the entry or its object is null, or when the id is
    /// OBJECT_INVALID, the cases `PlayModuleCharacterList_Stop` skips.
    PlayerListObject(u32),

    // --- objects by id ---------------------------------------------------------------------
    /// The object array has the id (`CGameObjectArray::GetGameObject` returns 0
    /// isn't null).
    Exists(Oid),
    /// The object's type byte (+8).
    Kind(Oid),
    /// `AsSWSCreature` isn't null.
    IsCreature(Oid),
    /// `AsSWSDoor` isn't null.
    IsDoor(Oid),
    /// `AsSWSItem` isn't null.
    IsItem(Oid),
    /// `AsSWSPlaceable` isn't null.
    IsPlaceable(Oid),
    /// `AsSWSObject` isn't null.
    IsObject(Oid),
    /// `CServerExoApp::GetCreatureByGameObjectID` isn't null.
    CreatureById(Oid),
    /// `CServerExoApp::GetItemByGameObjectID` isn't null.
    ItemById(Oid),
    /// `CServerExoApp::GetPlaceableByGameObjectID` isn't null.
    PlaceableById(Oid),

    // --- objects ---------------------------------------------------------------------------
    /// CSWSObject : commandable (the raw dword: some handlers test it against 1).
    Commandable(Oid),
    /// `CSWSObject::GetArea`: the area's id (`area + 0x124`), or NONE.
    Area(Oid),
    LocalBoolean(Oid, u32),
    /// The object's virtual (1 stops 6/0x1c's turn).
    Virtual94(Oid),
    /// The CSWSObject's position, one coordinate (0..3), as bits.
    Position(Oid, u8),
    /// The type (dword +0) of the first action in the object's queue, NONE
    /// for an empty queue.
    FirstAction(Oid),
    /// CSWSDoor : locked.
    DoorLocked(Oid),
    /// CSWSPlaceable : locked.
    PlaceableLocked(Oid),
    /// CSWSItem : the possessor.
    ItemPossessor(Oid),
    /// The item's base item (`CSWBaseItemArray::GetBaseItem(item + 0xc)`) isn't null.
    BaseItemExists(Oid),
    /// The base item's equip slots (+4).
    BaseItemSlots(Oid),
    /// The base item's byte +9.
    BaseItemByte9(Oid),

    // --- creatures -------------------------------------------------------------------------
    /// CSWSCreature (non-zero: the input handler treats the player as having no
    /// creature).
    Creature10f0(Oid),
    /// CSWSCreature : it has stats.
    HasStats(Oid),
    Activity(Oid),
    /// CSWSCreature (a byte: the AI state ComputeAIState leaves).
    AiState(Oid),
    /// CSWSCreature (the object the AI state is about).
    AiStateObject(Oid),
    /// CSWSCreature : a party member.
    PartyMember(Oid),
    /// CSWSCreature : in combat.
    InCombat(Oid),
    /// CSWSCreature : the attempted attack target.
    AttemptedTarget(Oid),
    /// CSWSCreature.
    Creature78(Oid),
    /// The creature's virtual (0) (its current hit points, a SHORT, sign-extended).
    HitPoints(Oid),
    /// on the creature's stats: the creature can cast the spell.
    CanCast { creature: Oid, spell: u32, a: u8, b: u8, c: u8 },
    /// The id of the first effect on the creature of type `kind`, NONE
    /// for none; asked as the low and the high half.
    EffectOfType { creature: Oid, kind: u16, high: bool },
    /// The creature's faction's (`CSWSCreature::GetFaction`) member count, NONE without a
    /// faction.
    FactionCount(Oid),
    /// The creature's combat round's (the target of the attack it is in).
    RoundTarget(Oid),

    // --- inventories -----------------------------------------------------------------------
    /// The creature's CSWInventory isn't null.
    HasInventory(Oid),
    /// `CSWInventory::GetItemInInventory(item)` (NONE: null, OBJECT_INVALID's slot).
    InInventory { creature: Oid, item: Oid },
    /// `CSWInventory::GetSlotFromItem(item)`.
    SlotOf { creature: Oid, item: Oid },
    /// `CSWInventory::GetItemInSlot(slot)`: its id, or NONE.
    ItemInSlot { creature: Oid, slot: u32 },
    /// `CItemRepository::GetItemInRepository(item, 1)` on the creature's repository
    InRepository { creature: Oid, item: Oid },

    // --- the pathfinder -----------------------------------------------------------------------
    /// The creature's CPathfindInformation: the dword at an offset (floats as bits).
    Path(Oid, u32),

    // --- the server ------------------------------------------------------------------------
    /// The module's object with tag `tag`, or OBJECT_INVALID.
    ModuleTagObject(&'static str),
    /// The module exists (CServerExoApp::GetModule isn't null).
    ModuleExists,
    /// The module, the object array and the server's net layer exist (GameObjUpdate's test).
    ServerParts,
    /// CServerExoApp::GetServerMode (a SHORT).
    ServerMode,
    /// CServerExoApp::GetPauseState(kind).
    PauseState(u32),
    /// The server info's (players may pause).
    PlayersMayPause,
    /// The party table (CServerExoApp::GetPartyTable) : solo mode, as the attack
    /// handler's assist loop reads it (coop_orders.rs answers "solo" for a remote player).
    SoloMode,
    /// The party table.
    PartyTable250,
    /// The party table's NPC object for a slot (`GetNPCObject(slot, 0, 1)` then the object
    /// array): its id, or NONE.
    PartyNpc(u32),
    /// The client's CSWParty's member count (its +0).
    ClientPartyCount,
    /// The client's CSWParty member `i`'s server creature (GetCharacter, GetServerCreature): its
    /// id, or NONE.
    ClientPartyMember(u32),
    /// The party member the host's equip screen shows, -1
    /// (u32::MAX) for none.
    EquipScreenMember,
    /// creaturespeed.2da's float (`C2DA::GetFLOATEntry`), NONE when it has
    /// none.
    SpeedTableFloat(u32),
    /// The server info's (`CServerExoApp::GetServerInfo`): 1 turns the NWN faction-party
    /// commands into a feedback message.
    ServerInfoC8,
    /// `CServerExoApp::GetClientObjectByObjectId(id)` isn't null.
    ClientObject(Oid),
    /// A dword of the CSWSCreature at an offset:, (the invitation received from)
    /// or.
    CreatureDword(Oid, u32),
    /// `CSWSCreature::GetFaction`: a handle to the creature's faction (CSWSFaction
    /// pointer), NONE for null. The creature needs stats: the game reads through them.
    Faction(Oid),
    /// A faction's member count (+4).
    FactionCountOf(u32),
    /// The id of member `i` of a faction (its list at +0).
    FactionMemberOf(u32, u32),
    /// `CSWSCreature::GetIsInInvitationsIgnored`: the dword at the creature's
    /// object's +4, 0 when that is null.
    InvitationsIgnored(Oid),
    /// `CSWSFaction::GetSingletonParty` on a faction handle.
    SingletonParty(u32),
    SaveBusy,
    /// `CSWSCreatureStats::GetLevel(0)` of a creature (the level-up message's reads depend on
    /// the level before it).
    CreatureLevel(Oid),
    /// The rules' skill count.
    SkillCount,
    /// `CExoResMan::Exists(&resref, kind, 0)`.
    ResourceExists { resref: [u8; 16], kind: u32 },
    /// `AsSWSItem` of an object pointer a call returned: the pointer, NONE for
    /// null.
    HandleAsItem(u32),
    /// `GetWorldTimer(...)` then `GetWorldTime(...)`: the world clock's day and time of day
    /// (the journal's world entry is stamped with them).
    WorldDay,
    WorldTime,
    /// `CSWSModule::GetWorldJournalIndexUnique`: the first free index.
    WorldJournalIndex,

    // --- the cheat console (cheat.rs) ------------------------------------------------------------
    /// A question only the cheat handler asks.
    Cheat(cheat::CheatAsk),
}

/// What the server does: a game function called (by its name, `this` first), or a field
/// written, in the order the handler does it. The answer is the function's return value (0 for
/// writes and for functions that return nothing).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Call {
    // --- actions -----------------------------------------------------------------------------
    /// `CSWSCreature::ActionManager(n)`.
    ActionManager { creature: Oid, n: u32 },
    /// `CSWSObject::ClearAllActions(flag)`.
    ClearAllActions { object: Oid, flag: u32 },
    /// `CSWSObject::AddAction(kind, group, params...)`.
    AddAction { object: Oid, kind: u32, group: u32, params: Vec<Param> },
    /// `CSWSObject::AddActionToFront(kind, group, params...)`.
    AddActionToFront { object: Oid, kind: u32, group: u32, params: Vec<Param> },
    /// `CSWSCreature::AddAttackActions(target,...)`: the 14 arguments after the
    /// target as the handler passes them.
    AddAttackActions { creature: Oid, target: Oid, args: [u32; 14] },
    /// `CSWSCreature::UseFeat(feat, subfeat, target, area)`.
    UseFeat { creature: Oid, feat: u32, sub: u32, target: Oid, area: u32 },
    /// `CSWSCreature::UseSkill(skill, sub, target, &location, area, item, flag)`.
    UseSkill { creature: Oid, skill: u32, sub: u32, target: Oid, location: Vec3, area: u32, item: Oid, flag: u32 },
    /// `CSWSCreature::UseItem(item, property, sub, target, &location, area, flag)`.
    UseItem { creature: Oid, item: Oid, property: u32, sub: u32, target: Oid, location: Vec3, area: u32, flag: u32 },
    /// `CSWSObject::AddGiveItemActions(item, to, count, flag)` on a creature.
    AddGiveItemActions { object: Oid, item: Oid, to: Oid, count: u32, flag: u32 },
    /// `CSWSCreature::AddCounterSpellActions(target)`.
    AddCounterSpellActions { creature: Oid, target: Oid },
    /// on the creature (the combat mode byte 6/0xa sends).
    SetCombatModeByte { creature: Oid, mode: u32 },
    /// `CSWSObject::AddUseObjectAction(target)`.
    AddUseObjectAction { object: Oid, target: Oid },
    AddOpenDoorAction { object: Oid, door: Oid, flag: u32 },
    AddCloseDoorAction { object: Oid, door: Oid, flag: u32 },
    /// `CSWSObject::AddUnlockObjectAction(target, item, flag)`.
    AddUnlockObjectAction { object: Oid, target: Oid, item: Oid, flag: u32 },
    /// `CSWSObject::AddLockObjectAction(target)`.
    AddLockObjectAction { object: Oid, target: Oid },
    /// `CServerAIMaster::SetAILevel(object, level)`.
    SetAiLevel { object: Oid, level: u32 },
    /// on the creature (6/0xd, when the activity's bit 8 is clear).
    Creature57de70 { creature: Oid, n: u32 },
    /// `CSWSCreature::AddCastSpellActions(...)`: its 18 arguments (the location's
    /// three floats by value at 5..8).
    AddCastSpellActions { creature: Oid, args: [u32; 18] },
    /// `CSWSCreature::AddUseTalentOnObjectActions(...)`: its 8 arguments.
    AddUseTalentOnObjectActions { creature: Oid, args: [u32; 8] },
    /// `CSWSCreature::AddUseTalentAtLocationActions(...)`: its 8 arguments, the
    /// third a pointer to `location` (0 here).
    AddUseTalentAtLocationActions { creature: Oid, args: [u32; 8], location: Vec3 },
    /// `CSWSCreature::CancelAction(a, b)`.
    CancelAction { creature: Oid, a: u32, b: u32 },
    /// `CSWSCreature::SplitItem(item, count)`.
    SplitItem { creature: Oid, item: Oid, count: u32 },
    /// `CSWSObject::SetOrientation(&v)` on the player's object.
    SetOrientation { object: Oid, v: Vec3 },
    /// `CSWSObject::RemoveEffectById(id)`, the id's two halves.
    RemoveEffectById { object: Oid, low: u32, high: u32 },
    /// on the creature (6/0x25).
    Creature547b40 { creature: Oid, target: Oid },
    /// on the creature (6/0x26).
    Creature547bb0 { creature: Oid, flag: u32 },
    /// on the creature (6/0x27).
    Creature566410 { creature: Oid, args: [u32; 6] },
    /// `CSWSCreature::SetCombatMode(mode, flag)`.
    SetCombatMode { creature: Oid, mode: u32, flag: u32 },
    RoundReset { creature: Oid },
    /// `CSWSCombatRound::RemoveAllActions` on the creature's round.
    RoundRemoveAllActions { creature: Oid },
    /// `CSWSCombatRound::SetPauseTimer(ms, flag)` on the creature's round.
    RoundPauseTimer { creature: Oid, ms: u32, flag: u32 },
    /// on the creature's round.
    Round58fc60 { creature: Oid, a: u32, object: Oid },
    /// `CSWSCreature::DoCombatStep(kind, ms, target)`.
    DoCombatStep { creature: Oid, kind: u32, ms: u32, target: Oid },
    /// `CSWSCreature::ComputeAIState`.
    ComputeAiState { creature: Oid },
    /// `CSWSCreature::AddMoveToPointAction(...)`: its 17 arguments, the second a
    /// pointer to `point`, the fourteenth a pointer to `facing` (both 0 in `args`).
    AddMoveToPointAction { creature: Oid, args: [u32; 17], point: Vec3, facing: Vec3 },
    PathResetAtEnd { creature: Oid },
    /// `CSWSCreature::AddDriveAction(group, &v, a, b, c, d)`.
    AddDriveAction { creature: Oid, group: u32, v: Vec3, a: u32, b: u32, c: u32, d: u32 },
    /// `CSWSCreature::AddEquipItemActions(item,...)`: the item, then its 7 other
    /// arguments.
    AddEquipItemActions { creature: Oid, item: Oid, args: [u32; 7] },
    /// `CSWSCreature::AddUnequipActions(item,...)`: the item, then its 6 others.
    AddUnequipActions { creature: Oid, item: Oid, args: [u32; 6] },
    /// `CSWSCreature::AddDropItemActions(item, &location, flag)`.
    AddDropItemActions { creature: Oid, item: Oid, location: Vec3, flag: u32 },
    /// `CSWSCreature::AddPickUpItemActions(item, from, byte)`.
    AddPickUpItemActions { creature: Oid, item: Oid, from: Oid, byte: u32 },
    /// `CSWSObject::ReplyDialog(player id, link, abort, entry, 0)` on any object: the
    /// reply link picked from the entry shown (tsl-dialogue's `flow::reply_dialog`).
    ReplyDialog { object: Oid, player: u32, link: u32, abort: u32, entry: u32, last: u32 },
    /// `CSWSCreature::TransferGold(to, &location, amount)`.
    TransferGold { creature: Oid, to: Oid, location: Vec3, amount: u32 },
    RunScript { script: Vec<u8>, object: Oid, flag: u32 },

    // --- items and containers ---------------------------------------------------------------
    /// `CSWSPlaceable::RemoveItem(item)`.
    PlaceableRemoveItem { placeable: Oid, item: Oid },
    /// `CItemRepository::AddItem(&item, 0, 0, 1)` on the creature's repository
    /// the item it leaves in `*item` comes back through
    /// [`Server::last_item_out`].
    CreatureRepositoryAddItem { creature: Oid, item: Oid },
    /// The same on the placeable's repository.
    PlaceableRepositoryAddItem { placeable: Oid, item: Oid },
    /// on the item (its possessor).
    ItemSetPossessor { item: Oid, owner: Oid, a: u32, b: u32, c: u32 },
    /// on the creature (two stacks merged).
    MergeItems { creature: Oid, item: Oid, other: Oid },
    PlaceableCloseInventory { placeable: Oid, by: Oid, flag: u32 },
    ItemCloseInventory { item: Oid, by: Oid, flag: u32 },
    InventoryGuiSetOpen { player: u32, open: u32 },

    // --- messages and feedback --------------------------------------------------------------
    /// `CSWSCreature::SendFeedbackMessage(kind, data)`: data a new CSWCCMessageData
    /// with these object ids set (SetObjectID(0, id)), or null.
    Feedback { creature: Oid, kind: u32, ids: Option<Vec<Oid>> },
    /// A `CSWSMessage::SendServerToPlayer*(player, object)` writer.
    Examine { what: Writer, player: u32, object: Oid },
    /// `SendServerToPlayerChatMessage(5, INVALID, text, player id, "")`: a server
    /// message to the player.
    ServerChat { player: u32, text: Vec<u8> },
    /// `SendServerToPlayerModule_ExportReply(player)`.
    ExportReply { player: u32 },
    /// `SendServerToPlayerInventory_*Cancel(player id, item[, slot])`.
    InventoryCancel { what: Cancel, player: u32, item: Oid, slot: u32 },
    /// `SendServerToPlayerInventory_LearnScroll(player id, item, n)`.
    LearnScroll { player: u32, item: Oid, n: u32 },
    /// `SendServerToPlayerServerStatus_Status(player id)`.
    ServerStatus { player: u32 },
    /// `SendServerToPlayerQuickChatMessage(object, n)`.
    QuickChat { object: Oid, n: u32 },
    /// `SendServerToPlayerParty_List(player id, count, list, 1, leader)`: the
    /// creature's faction's member list and the creature's id; (0, null, OBJECT_INVALID)
    /// without a creature.
    PartyList { player: u32, creature: Option<Oid> },
    /// `SendServerToPlayerPlayerList_Add(PLAYERID_ALL, player)` / `_All(player)`.
    PlayerListAdd { player: u32 },
    PlayerListAll { player: u32 },
    /// `SendServerToPlayerModule_SetPauseState(kind, 1)`.
    SendPauseState { kind: u32 },
    /// `SendServerToPlayerGUICharacterSheet_NotPermitted(player id, object)`.
    SheetNotPermitted { player: u32, object: Oid },
    /// `SendServerToPlayerCharacterDownloadReply(player)` / `...Fail(player)`.
    CharacterDownload { player: u32, ready: bool },

    // --- the server ---------------------------------------------------------------------------
    /// `CServerExoApp::TogglePauseState(kind)`.
    TogglePause { kind: u32 },
    /// `CServerExoApp::SetPauseState(kind, on)`.
    SetPause { kind: u32, on: u32 },
    /// `CServerAIMaster::AddEventDeltaTime(0, 0, caller, object, kind, event)`.
    AddEvent { caller: Oid, object: Oid, kind: u32, event: ScriptEvent },
    /// `CServerExoApp::MovePlayerToArea(player)`.
    MovePlayerToArea { player: u32 },
    /// `CServerExoApp::Shutdown(a, b)`.
    Shutdown { a: u32, b: u32 },
    SheetSetCreature { player: u32, object: Oid },
    /// `CSWCreatureStatsUpdate::ClearEffectIcons` on the sheet GUI's +8.
    SheetClearIcons { player: u32 },
    /// GameObjUpdate 'C'/'M': a new CGameEffect(1) of `kind` (subtype bits 0) with an object
    /// three floats and a string, `CSWSObject::ApplyEffect(effect, 0, 0)` on `to`.
    ApplyEffect { to: Oid, kind: u16, object: Oid, floats: Vec3, text: Vec<u8> },
    /// on the creature (after the appearance fields change).
    Creature57fce0 { creature: Oid },
    /// `CSWSCreatureStats::SetMovementRate(rate)`.
    SetMovementRate { creature: Oid, rate: u32 },
    /// `CPathfindInformation::ComputeStepTolerance`.
    ComputeStepTolerance { creature: Oid },
    JournalSend { player: u32 },
    JournalClear { player: u32 },
    WorldJournalEntry { index: u32, second: Vec<u8>, first: Vec<u8>, day: u32, time: u32 },
    JournalEntryState { id: u32, on: bool },
    /// The player-death script event (0x21): AddEventDeltaTime(0, 0, object, module, 10, event).
    PlayerDeathEvent { object: Oid },

    // --- login, module, character list ---------------------------------------------------------
    LoadCharacterStart { minor: u8, player: u32, resref: [u8; 16], blob: Option<(u32, u32)> },
    LoginFlag { player: u32, flag: u32 },
    /// on the server's CSWSMessage: SendServerToPlayerMessage(id, 2
    /// 0x10, 0, 0).
    LoginReply { player: u32 },
    /// on the server app (the character list request while the server
    /// is not running a module).
    CharListRequest { player: u32 },
    /// : `SendServerToPlayerCharList` (the list of.bic files, 0x11/2).
    SendCharList { player: u32 },
    /// : `SendServerToPlayerCharList_CharacterDownload`
    /// (0x11/4); `resref` is the 16 bytes by value.
    SendCharDownload { player: u32, kind: u8, resref: [u8; 16] },
    /// `CServerExoApp::InitiateModuleForPlayer(player)`.
    InitiateModuleForPlayer { player: u32 },
    /// A dword of the CSWSPlayer written ( = 1 by the module handler, by the
    /// character list start and stop).
    WritePlayerDword { player: u32, offset: u32, value: u32 },
    SetSaveName { text: Vec<u8> },
    /// on the server app: SaveGame.
    SaveGame { id: u32, name: Vec<u8>, player: u32 },
    /// on the server app: LoadGame.
    LoadGame { id: u32, first: Vec<u8>, second: Vec<u8>, player: u32 },
    SetSaveBusy { value: u32 },
    /// on the server's CSWSMessage: SendServerToPlayerMessage(id, 3, 6
    /// 0, 0).
    ModuleLoadStart { player: u32 },
    /// on the server app (module minor 7).
    ModuleKick,
    /// `CServerExoApp::ResolvePlayerByFirstName(&name)`: a player id.
    ResolvePlayer { name: Vec<u8> },
    /// `SendServerToPlayerChatMessage(kind, creature id, text by value, target, &name)`
    /// as the chat handler calls it: `name` is the first name the handler read (empty for a
    /// direct target).
    ChatMessage { kind: u8, from: Oid, text: Vec<u8>, target: u32, name: Vec<u8> },
    /// on `GetSWSMessage`: the character list's
    /// per-player send (`PlayModuleCharacterList_Stop`).
    PlayModuleCharacterEntry { to: u32, object: Oid },

    // --- the map pins' script variables -----------------------
    /// `CSWSScriptVarTable::GetInt(&name)` on the creature's variable table.
    VarGetInt { creature: Oid, name: Vec<u8> },
    /// `SetInt(&name, value, 0)`.
    VarSetInt { creature: Oid, name: Vec<u8>, value: u32 },
    /// : SetString.
    VarSetString { creature: Oid, name: Vec<u8>, value: Vec<u8> },
    /// : SetFloat.
    VarSetFloat { creature: Oid, name: Vec<u8>, value: u32 },
    /// : SetObject.
    VarSetObject { creature: Oid, name: Vec<u8>, value: u32 },
    /// `CSWSScriptVarTable::DestroyString` / `DestroyFloat` / `DestroyObject(&name)`.
    VarDestroy { creature: Oid, kind: VarKind, name: Vec<u8> },
    /// on the server's CSWSMessage: the map pin
    /// sent back to the player.
    MapPinSend { player: u32, at: Vec3, text: Vec<u8>, index: u32 },

    // --- the NWN faction parties ------------------------------------------------------------------
    /// on a faction (a handle from [`Ask::Faction`]): the member leaves (the
    /// kick).
    FactionKick { faction: u32, id: u32 },
    /// `CSWSFaction::AttemptRemove(id, by)`, 1 when `id` was removed.
    FactionAttemptRemove { faction: u32, id: u32, by: u32 },
    /// `CSWSFaction::TransferLeadership(id, by)`.
    FactionTransferLeadership { faction: u32, id: u32, by: u32 },
    /// `CSWSFaction::InviteMember(id, by)`, 1 when invited.
    FactionInvite { faction: u32, id: u32, by: u32 },
    /// `CSWSCreature::ReplyToInvitation(answer, id)`: 0 accept, 1 and 2 decline.
    ReplyToInvitation { creature: Oid, answer: u32, id: u32 },
    /// on the creature: its invitation to `id` is pending (1).
    InvitationPending { creature: Oid, id: u32 },
    /// The invitation pop-up: `GetFullName` of `creature`'s stats, then
    /// `SendServerToPlayerPopUpGUIPanel(target, 1, 0, 0, 0, &name)` on `GetSWSMessage`.
    InvitationPopUp { creature: Oid, target: Oid },

    // --- GameObjUpdate 'A' and 'D' -----------------------------------------------------------
    /// `operator new(0x30c)`, `CSWSItem::CSWSItem(OBJECT_INVALID)`: a handle to the new item.
    ItemNew,
    /// `CSWSItem::LoadFromTemplate(&resref)`.
    ItemLoadTemplate { item: u32, resref: [u8; 16] },
    /// The item's stack size byte written.
    ItemSetStack { item: u32, count: u8 },
    ItemSetPosition { item: u32, at: Vec3 },
    /// `CSWSModule::GetArea`: a handle to the module's area.
    ModuleArea,
    /// `CSWSItem::AddToArea(area, x, y, z, 1)`.
    ItemAddToArea { item: u32, area: u32, at: Vec3 },
    /// `CGameObjectArray::Delete(id, &out)`: a handle to the object it released, 0.
    ObjectArrayDelete { id: Oid },
    /// The deleting destructor of an item, argument 1.
    ItemDelete { item: u32 },

    // --- the level-up message --------------------------------------------------------------------
    /// The level-up record handed to the level up, then the replies
    /// the can-level-up feedback and the party's refresh.
    LevelUp { player: u32, creature: Oid, message: levelup::LevelUp },

    // --- fields written -----------------------------------------------------------------------
    /// CSWSCreature = target.
    WriteAttackTarget554 { creature: Oid, target: Oid },
    /// The party table.
    WritePartyTable24c { value: u32 },
    /// CSWSPlayer.
    WritePlayer60 { player: u32, value: u32 },
    /// CSWSPlayer (a byte).
    WritePlayerLoadState { player: u32, value: u8 },
    /// CPathfindInformation +offset (a dword).
    WritePath { creature: Oid, offset: u32, value: u32 },
    /// The first queued action's (the drive action's parameter AbortDriveControl clears).
    WriteFirstAction4c { creature: Oid, value: u32 },
    /// CSWSCreature fields the GameObjUpdate records set (offset, width 1 or 2, value).
    WriteCreature { creature: Oid, offset: u32, width: u8, value: u32 },
    /// The creature's stats (a word).
    WriteStats194 { creature: Oid, value: u32 },
    /// The CSWSPlayer's sheet GUI byte +4.
    WriteSheetByte { player: u32, value: u8 },
    /// A creature's (how many players' sheets show it) moved by `delta`.
    SheetViewers { creature: Oid, delta: i32 },

    // --- the cheat console (cheat.rs) ------------------------------------------------------------
    /// A call only the cheat handler makes.
    Cheat(cheat::CheatCall),
}

/// The script variable tables' destroyers `Call::VarDestroy` names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VarKind {
    String,
    Float,
    Object,
}

/// The writers `Call::Examine` names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Writer {
    CreatureData,
    ItemData,
    PlaceableData,
    DoorData,
    DebugCreature,
    DebugItem,
    DebugPlaceable,
    DebugArea,
}

/// The inventory cancels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cancel {
    Equip,
    Drop,
    Pickup,
    Unequip,
}

/// What a handler gave back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Handled {
    /// The dispatcher's return (None: undefined, the GameObjUpdate handler returns nothing).
    /// `CServerExoAppInternal::HandleMessage` ignores it.
    pub ret: Option<u32>,
    /// Where the read position ended.
    pub read: u32,
    /// The reads, in order.
    pub reads: Vec<Read>,
    /// The message's major and minor.
    pub major: u8,
    pub minor: u8,
}

/// The game, as a handler sees it.
pub trait Server {
    /// A question; nothing changes.
    fn ask(&mut self, q: Ask) -> Res<u32>;
    /// Something done, in the game's order; its return value.
    fn act(&mut self, c: Call) -> Res<u32>;
    /// `CItemRepository::AddItem` hands back the item it kept in `*item` (a stack it merged
    /// into, or null): the id after the last [`Call::CreatureRepositoryAddItem`] or
    /// [`Call::PlaceableRepositoryAddItem`], NONE for null.
    fn last_item_out(&mut self) -> Res<u32> {
        Err(Decline::Left("AddItem's item out"))
    }
    /// The point a `ComputeSafeLocation` (or the goon's `ComputeNonVisibleLocation`) left in its
    /// out parameter, after [`Ask::Cheat`] asked for it: the three floats' bits.
    fn point_out(&mut self) -> Res<Vec3> {
        Err(Decline::Left("a location out parameter"))
    }
}

/// Typed helpers over [`Server::ask`].
pub(crate) trait AskExt: Server {
    fn yes(&mut self, q: Ask) -> Res<bool> {
        Ok(self.ask(q)? != 0)
    }
    fn object(&mut self, q: Ask) -> Res<Option<Oid>> {
        Ok(Some(self.ask(q)?).filter(|&v| v != NONE))
    }
    fn float(&mut self, q: Ask) -> Res<f32> {
        Ok(f32::from_bits(self.ask(q)?))
    }
}

impl<S: Server + ?Sized> AskExt for S {}

/// The majors (`HandlePlayerToServerMessage`'s switch) and who handles them.
pub fn major_name(major: u8) -> &'static str {
    match major {
        0x01 => "ServerStatus",
        0x02 => "Login",
        0x03 => "Module",
        0x04 => "Area",
        0x05 => "GameObjUpdate",
        0x06 => "Input",
        0x08 => "Gold",
        0x09 | 0x0b => "Chat",
        0x0c => "Inventory",
        0x0d => "GuiInventory",
        0x0e => "Party",
        0x0f => "Cheat",
        0x11 => "CharList",
        0x14 => "Dialog",
        0x15 => "GuiCharacterSheet",
        0x16 => "QuickChat",
        0x19 => "GuiContainer",
        0x1c => "Journal",
        0x1d => "LevelUp",
        0x1e => "GuiQuickbar",
        0x20 => "MapPin",
        0x25 => "Death",
        0x2b => "Character_Download",
        0x2f => "ShutDownServer",
        0x31 => "PlayModuleCharacterList",
        _ => "unknown",
    }
}

/// Majors whose handlers stay the game's: none now.
pub fn left_to_the_game(_major: u8) -> Option<&'static str> {
    None
}

/// `CSWSMessage::HandlePlayerToServerMessage` on a frame from `player` (the network
/// layer's player id).
pub fn handle(s: &mut impl Server, player: u32, frame: &[u8]) -> Res<Handled> {
    // The game reads the three header bytes whatever the length, and gives SetReadMessage
    // `len - 3`: a shorter frame reads past it.
    let Some(&[kind, major, minor]) = frame.get(..3).map(|h| <&[u8; 3]>::try_from(h).unwrap()) else {
        return Err(Decline::Refused("a frame shorter than its header"));
    };
    let mut m = MessageReader::new(&frame[3..]);
    let nothing = |ret| Handled { ret: Some(ret), read: 0, reads: Vec::new(), major, minor };
    if kind != PLAYER_TO_SERVER {
        return Ok(nothing(0));
    }
    if let Some(why) = left_to_the_game(major) {
        return Err(Decline::Left(why));
    }
    if !s.yes(Ask::PlayerExists(player))? {
        return Ok(nothing(1));
    }
    let ret = match major {
        0x01 => Some(misc::server_status(s, player, minor, &mut m)?),
        0x02 => Some(login::handle(s, player, minor, &mut m)?),
        0x03 => Some(module::handle(s, player, minor, &mut m)?),
        0x04 => Some(misc::area(s, player, minor, &mut m)?),
        0x05 => {
            objupdate::handle(s, player, minor, &mut m)?;
            None
        }
        0x06 => Some(input::handle(s, player, minor, &mut m)?),
        0x08 => Some(misc::gold(s, player, minor, &mut m)?),
        0x09 => Some(chat_in::handle(s, player, minor, &mut m)?),
        0x0b => Some(chat_in::other(s, player, minor, &mut m)?),
        0x0c => Some(inventory::handle(s, player, minor, &mut m)?),
        0x0d => Some(misc::gui_inventory(s, player, minor, &mut m)?),
        0x0e => party::handle(s, player, minor, &mut m)?,
        0x0f => Some(cheat::handle(s, player, minor, &mut m)?),
        0x11 => charlist::handle(s, player, minor, &mut m)?,
        0x14 => Some(misc::dialog(s, player, minor, &mut m)?),
        0x15 => Some(misc::character_sheet(s, player, minor, &mut m)?),
        0x16 => Some(misc::quick_chat(s, player, minor, &mut m)?),
        0x19 => Some(misc::gui_container(s, player, minor, &mut m)?),
        0x1c => Some(misc::journal(s, player, minor, &mut m)?),
        0x1d => Some(levelup::handle(s, player, minor, &mut m)?),
        0x1e => Some(1),
        0x20 => Some(mappin::handle(s, player, minor, &mut m)?),
        0x25 => Some(misc::death(s, player, minor, &mut m)?),
        0x2b => Some(misc::character_download(s, player, minor, &mut m)?),
        0x2f => Some(misc::shut_down(s, player, minor, &mut m)?),
        0x31 => Some(charlist::play_module_list(s, player, minor, &mut m)?),
        _ => Some(0),
    };
    if m.wild() {
        return Err(Decline::Refused("a string length that wraps the read position (the game reads outside the frame)"));
    }
    let read = m.position();
    Ok(Handled { ret, read, reads: m.take_reads(), major, minor })
}

/// The player's creature as the input handler takes it: `GetGameObject`'s AsSWSCreature, and
/// none when its is set. Also whether the creature has stats.
pub(crate) fn input_creature(s: &mut impl Server, player: u32) -> Res<(Option<Oid>, Option<Oid>, bool)> {
    let object = s.object(Ask::PlayerObject(player))?;
    let mut creature = None;
    let mut stats = false;
    if let Some(o) = object
        && s.yes(Ask::IsCreature(o))?
    {
        creature = Some(o);
        stats = s.yes(Ask::HasStats(o))?;
    }
    if let Some(c) = creature
        && s.ask(Ask::Creature10f0(c))? != 0
    {
        creature = None;
    }
    Ok((object, creature, stats))
}

/// dotProd: `(a.x * b.x + a.y * b.y) + a.z * b.z` at double precision, stored as a
/// float.
pub(crate) fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    let (a, b) = (a.map(f64::from), b.map(f64::from));
    ((a[0] * b[0] + a[1] * b[1]) + a[2] * b[2]) as f32
}

/// Vector::operator-=: `a - b`, each a float.
pub(crate) fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// Vector::Normalize: vector_magnitude (the squares' sum `z + (y + x)` stored as a
/// float, its square root as a float); unless below 1e-9 (a NaN isn't) the vector times
/// `1 / magnitude` (a float), else (1, 0, 0).
pub(crate) fn normalize(v: [f32; 3]) -> [f32; 3] {
    let [x, y, z] = v.map(f64::from);
    let squares = (z * z + (y * y + x * x)) as f32;
    let magnitude = (squares as f64).sqrt() as f32;
    if (magnitude as f64) >= 1e-9 || magnitude.is_nan() {
        let scale = (1.0 / magnitude as f64) as f32;
        v.map(|c| (c as f64 * scale as f64) as f32)
    } else {
        [1.0, 0.0, 0.0]
    }
}

#[cfg(test)]
pub(crate) mod fake;
#[cfg(test)]
mod tests;
