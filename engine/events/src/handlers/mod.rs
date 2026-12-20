//! The objects' event handlers, each as its EventHandler runs: what it reads (its object's
//! fields, the event's data, a few questions about the world) and the game functions it calls
//! in its order.
//!
//! `Host` is the handler's view of the game. Its object's fields are named by the offsets the
//! game keeps them at (`Field`); the event's data comes decoded (`Data`); questions about the
//! rest of the world are `Query`s; everything it does to the game is a `Call`, made in the
//! game's order. The DLL answers them over the game's memory (in verification, Rust's calls are
//! compared with the game's own, recorded at its call sites); tsl-sim over its own objects.

pub mod area;
pub mod creature;
pub mod door;
pub mod encounter;
pub mod item;
pub mod module;
pub mod placeable;
pub mod small;
pub mod trap;
pub mod trigger;

use crate::ScriptEvent;

/// A field of the handler's object: its offset in the game's object and its width in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Field {
    pub offset: u16,
    pub width: u8,
}

impl Field {
    pub const fn word(offset: u16) -> Field {
        Field { offset, width: 4 }
    }

    pub const fn short(offset: u16) -> Field {
        Field { offset, width: 2 }
    }

    pub const fn byte(offset: u16) -> Field {
        Field { offset, width: 1 }
    }
}

/// A script the handler runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Script {
    /// One of the object's own script slots (a CExoString at this offset).
    Slot(u16),
    /// A name the handler makes on the stack ("k_trg_transfail").
    Named(&'static str),
    /// The script the event's data names.
    Data,
}

/// The event's data as the handlers read it. The data itself stays the host's: a call that
/// frees it or hands it on (`Call::FreeScriptEvent`, `Call::RunSituation`, `Call::ApplyEffect`,
/// ...) means the host's record.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Data {
    /// The data pointer's value (0: none). PLAY_ANIMATION and an item's destroy pass a number
    /// here, not a pointer.
    pub word: u32,
    /// A CScriptEvent (SIGNAL_EVENT, the area's transition event).
    pub script: Option<ScriptEvent>,
    /// The first words of a record the handler reads (the melee attack's, a spell's, an
    /// effect's id, the body bag's, a forced action's): what `words_for` says, by kind.
    pub words: Vec<u32>,
}

impl Data {
    pub fn none() -> Data {
        Data::default()
    }

    pub fn word(word: u32) -> Data {
        Data { word, ..Data::default() }
    }

    pub fn script(event: ScriptEvent) -> Data {
        Data { word: 1, script: Some(event), words: Vec::new() }
    }

    /// The record's word `i` (0 past what was read).
    pub fn at(&self, i: usize) -> u32 {
        self.words.get(i).copied().unwrap_or(0)
    }

    /// The record's byte at `offset` (0 past what was read).
    pub fn byte(&self, offset: usize) -> u8 {
        (self.at(offset / 4) >> (8 * (offset % 4))) as u8
    }

    /// The record's short at `offset` (0 past what was read).
    pub fn short(&self, offset: usize) -> u16 {
        (self.at(offset / 4) >> (8 * (offset % 4))) as u16
    }

    /// The CScriptEvent (an empty one of type 0 when there's none: the handlers read the type
    /// of whatever the pointer holds).
    pub fn event(&self) -> std::borrow::Cow<'_, ScriptEvent> {
        match &self.script {
            Some(e) => std::borrow::Cow::Borrowed(e),
            None => std::borrow::Cow::Owned(ScriptEvent::default()),
        }
    }
}

/// How many words of a record a handler reads, by event kind (0 for none or a CScriptEvent).
pub fn words_for(object_type: u8, kind: u32) -> usize {
    use crate::kind::*;
    match kind {
        // The melee attack (CSWSCombatAttackData): up to string pointer.
        ON_MELEE_ATTACKED => 0x20,
        SPELL_IMPACT | ITEM_ON_HIT_SPELL_IMPACT => 0xc,
        // The effect's id (two words); an applied effect's type word (+8) and floats.
        REMOVE_EFFECT => 2,
        APPLY_EFFECT => 3,
        // The placeable to add and where.
        SPAWN_BODY_BAG if object_type == 4 => 4,
        // The action to cancel (the action id's word and the group).
        FORCED_ACTION => 2,
        // A creature's broadcast projectile record: up to.
        BROADCAST_SAFE_PROJECTILE => 0x1e,
        // A feedback message's first word (its type byte).
        FEEDBACK_MESSAGE => 1,
        // The placeable's opener.
        OPEN_OBJECT if object_type == 9 => 1,
        _ => 0,
    }
}

/// A new CScriptEvent a handler makes and queues: its type, then each value set in the order
/// the handler sets it (CSWCCMessageData::SetObjectID / SetInteger / SetString).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewEvent {
    pub kind: u16,
    pub sets: Vec<Set>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Set {
    Object(u32, u32),
    Integer(u32, i32),
    String(u32, Vec<u8>),
}

/// A new CScriptEvent whose type the handler never sets: the constructor leaves its
/// first short as the heap had it (the area's transition event). Compared without its type.
pub const KIND_UNSET: u16 = u16::MAX;

impl NewEvent {
    pub fn new(kind: u16) -> NewEvent {
        NewEvent { kind, sets: Vec::new() }
    }

    pub fn object(mut self, i: u32, v: u32) -> NewEvent {
        self.sets.push(Set::Object(i, v));
        self
    }

    pub fn integer(mut self, i: u32, v: i32) -> NewEvent {
        self.sets.push(Set::Integer(i, v));
        self
    }

    pub fn string(mut self, i: u32, v: &[u8]) -> NewEvent {
        self.sets.push(Set::String(i, v.to_vec()));
        self
    }

    /// The event as it ends up (each list grown to the index set; the handlers set them in
    /// order, so no entry is left unset).
    pub fn image(&self) -> ScriptEvent {
        let mut e = ScriptEvent::new(self.kind);
        fn put<T: Clone + Default>(list: &mut Vec<T>, i: u32, v: T) {
            let i = i as usize;
            if list.len() <= i {
                list.resize(i + 1, T::default());
            }
            list[i] = v;
        }
        for s in &self.sets {
            match s {
                Set::Object(i, v) => put(&mut e.objects, *i, *v),
                Set::Integer(i, v) => put(&mut e.integers, *i, *v),
                Set::String(i, v) => put(&mut e.strings, *i, v.clone()),
            }
        }
        e
    }
}

/// A question a handler asks about the world (no call it makes changes anything).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Query {
    /// CServerExoApp::GetCreatureByGameObjectID: whether it's a creature.
    IsCreature(u32),
    /// CServerExoApp::GetItemByGameObjectID: whether it's an item.
    IsItem(u32),
    /// CServerExoApp::GetClientObjectByObjectId: whether a player controls it.
    IsPlayer(u32),
    /// CGameObjectArray::GetGameObject: the object's type byte (0 for none).
    ObjectType(u32),
    /// CSWSObject::GetArea on the handler's object: whether it's in an area.
    InArea,
    /// The handler's area's : a transition pending.
    TransitionPending,
    /// The handler's area's : the pending transition's id (a byte).
    TransitionId,
    /// The in-game GUI's (CClientExoApp::GetInGameGui): set, transitions wait.
    GuiBusy,
    /// A creature's (the player character).
    CreatureIsPc(u32),
    /// CSWPartyTable::GetIsLeader (CServerExoApp::GetPartyTable) for the creature.
    PartyLeader(u32),
    /// CSWParty::IsPartyTogether (CClientExoApp::GetSWParty).
    PartyTogether,
    /// The creature's GetDead.
    Dead(u32),
    /// The handler's object's GetDead.
    OwnDead,
    /// The creature's (a party member).
    PartyMember(u32),
    /// The creature's GetCurrentHitPoints(0), as a short's bits.
    HitPoints(u32),
    /// The handler's object's GetCurrentHitPoints(0), as a short's bits.
    OwnHitPoints,
    /// A component of a creature's position, as float bits.
    Position(u32, u8),
    /// A component of the handler's object's position, as float bits.
    OwnPosition(u8),
    Faction(u32),
    /// CSWSObject::GetReputation(of the handler's object, toward the object, 0).
    Reputation(u32),
    /// CSWSCreatureStats::GetSkillRank(skill, 0, 0) of the creature, as a signed byte's bits.
    SkillRank(u32, u8),
    /// on the creature's stats (a feat it has).
    Feat(u32, u8),
    /// The id of the item the creature holds in an inventory slot (CSWInventory::
    /// GetItemInSlot on ); OBJECT_INVALID for none.
    ItemInSlot(u32, u32),
    DisarmDc,
    /// The global (the attack debug text on).
    AttackDebug,
    /// CSWSDoor::GetIsLinked.
    IsLinked,
    /// The handler's object's action list holds an action of this type whose
    /// is this value.
    HasAction(u32, u32),

    // --- placeables, areas, modules (events-placeable) ---
    /// CGameObjectArray::GetGameObject found the object (the success code) and its
    /// AsSWSPlaceable isn't null.
    IsPlaceable(u32),
    /// That placeable's (its collision mesh: a body bag's box goes on the area's grid).
    PlaceableMesh(u32),
    /// CGameObjectArray::GetGameObject's object (not null) and its AsSWSCreature
    /// isn't null (the module's 0x24; the success code isn't tested).
    GameObjectIsCreature(u32),
    /// CGameEffect::GetFloat(i) of the event's effect (APPLY_EFFECT on an area), as float bits.
    EffectFloat(u8),
    /// CServerExoApp::GetLoadFromSaveGame.
    LoadFromSaveGame,
    /// The byte (the trap's type) of the trap trigger whose pointer is at this offset
    /// of the handler's object.
    TrapTriggerType(u16),

    // --- the creature's handler (creature.rs) ---
    OwnFaction,
    OwnChallengeRating,
    /// (the server's object by id): the object's type byte, `NO_OBJECT` for none.
    LookupType(u32),
    /// The ammunition type of the base item (CSWItem::GetBaseItem) of the item
    /// finds for the id.
    AmmunitionType(u32),
    AreaOfEffectCreator(u32),
    /// CGameObjectArray::GetGameObject found the object (the success code), of a type above the
    /// area's, and its GetArea is the handler's (a spell impact's target in the caster's area:
    /// the creature's and the placeable's handlers).
    InSameArea(u32),
    /// The appearance row's FadeDelayOnDeath (C2DA::GetINTEntry on the rules' -> at
    /// the creature's ): found (1) or not (0), and its value.
    FadeDelayFound,
    FadeDelay,
    /// CServerExoApp::GetEncounterByGameObjectID: whether it's an encounter.
    IsEncounter(u32),
    /// CSWParty::IsPartyMember (CClientExoApp::GetSWParty) of the handler's client id
    /// (ServerToClientObjectId).
    ClientPartyMember,

    // --- the item's handler (item.rs) ---
    /// A question only CSWSItem's handler asks.
    Item(item::ItemQuery),
    Trap(trap::TrapQuery),
}

/// `Query::LookupType`'s answer for no object.
pub const NO_OBJECT: u32 = 0x100;

/// What SendFeedbackMessage gets as its message data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    /// None (a null pointer).
    None,
    /// The event's own data (a FEEDBACK_MESSAGE's CSWCCMessageData, handed on).
    Data,
    /// A new CSWCCMessageData with these objects set (operator new, the constructor,
    /// SetObjectID in order).
    Objects(Vec<u32>),
    /// The copy `Call::CopyMessage` made of the event's message.
    Copy,
}

/// A game function a handler calls, with its arguments, in the game's terms.
#[derive(Clone, Debug, PartialEq)]
pub enum Call {
    // --- the event's data ---
    /// CVirtualMachine::RunScriptSituation: the data's situation, as `object`, valid.
    RunSituation { object: u32 },
    /// The data freed as a CScriptEvent.
    FreeScriptEvent,
    /// The data freed as a CSWCCMessageData.
    FreeMessage,
    /// The data freed without a destructor (allocator, a call: not
    /// observable): a spell's impact record, a forced action's after its empty destructor, a
    /// placeable's opener's word.
    FreeData,

    // --- scripts ---
    /// CVirtualMachine::RunScript: the script, as `object`, valid.
    RunScript { script: Script, object: u32 },
    /// A script slot's CExoString assigned a name (CExoString::operator=(char const *)).
    SetScript { slot: u16, text: &'static str },

    // --- the object ---
    RemoveFromArea,
    /// The object deleted.
    Delete,
    /// CSWSObject::SetFadeOutTime(value).
    SetFadeOutTime(u32),
    /// CSWSObject::SetLastHostileActor(actor, 0).
    SetLastHostileActor(u32),
    /// CSWSObject::ApplyEffect(the data, 0, flag).
    ApplyEffect { flag: u32 },
    /// CSWSObject::RemoveEffectById(low, high).
    RemoveEffectById(u32, u32),
    /// The object's SetAnimation with the data's number.
    SetAnimation(u32),
    SetEffectSpellId(u32),
    /// CSWSObject::SpawnBodyBag; a creature's handler also writes the bag's client id
    /// at the client creature's (ServerToClientObjectId
    /// CClientExoApp::GetCreatureByGameObjectID).
    SpawnBodyBag,

    // --- events ---
    /// CServerAIMaster::AddEventDeltaTime(days, ms, caller, object, kind, a new CScriptEvent or
    /// no data).
    AddEvent { days: u32, ms: u32, caller: u32, object: u32, kind: u32, event: Option<NewEvent> },

    // --- the area and transitions ---
    /// CSWSArea::SetTransitionPending(pending, id) on the handler's area.
    SetTransitionPending { pending: u32, id: u8 },
    /// CSWSArea::GetNextTransitionPendingID on the handler's area: the id (it moves the area's
    /// counter on).
    NextTransitionId,
    /// CGuiInGame::StartGlobalFade(0, 0.0, 0.5, (0, 0, 0)) on the client's in-game GUI.
    StartFade,
    /// on the client's in-game GUI (the transition's fade panel taken down).
    EndFade,
    /// CServerExoApp::SetPauseState(2, 0).
    Pause,
    /// The move to another module:, (the
    /// waypoint's tag) on the server app; the strings the handler object's at these offsets.
    MoveToModule { module: u16, waypoint: u16 },
    /// CSWSPlayer::SetAreaTransitionBMP(id, "") on the player controlling `player`.
    SetAreaTransitionBmp { player: u32, id: u16 },
    /// CSWArea::RemoveStaticBoundingBox(the object's id) on its area.
    RemoveStaticBoundingBox,
    /// The object off its area's list of traps: CExoArrayList<int>::remove when
    /// CExoArrayList::Count finds it, each through GetArea.
    RemoveFromTrapList,

    // --- triggers ---
    /// : a trap trigger set off (the event's integer 0).
    TrapEntered { integer: i32 },

    // --- doors ---
    /// CSWSDoor::OpenDoor(opener).
    OpenDoor(u32),
    /// CSWSDoor::SetOpenState(state, 1).
    SetOpenState(u32),
    /// (the door's linked door) and, when it is a door (AsSWSDoor), its
    /// SetOpenState(0, 1).
    CloseLinkedDoor,
    /// on the object's list at this offset (emptied).
    ClearList(u16),
    /// The trap's trigger (the object at this offset, when there is one): SetFadeOutTime(1),
    /// CSWSTrigger::RemoveFromArea and its deleting destructor (the pointer itself is left).
    DeleteTrapTrigger(u16),
    /// The lock's results in the message window: CTlkTable::SetCustomToken 1 to 6 (the GUI
    /// string 0x1f616 or 0x1f615, the total, "20", the rank, the roll, the DC), then
    /// appended (CGuiInGame::AppendToMsgBuffer(text, 0x80, 0)).
    DisarmMessage { success: bool, total: i32, rank: i32, roll: i32, dc: u32 },

    // --- creatures ---
    /// CSWSCreature::SendFeedbackMessage(message, data) on the creature.
    Feedback { creature: u32, message: u32, data: Message },
    /// CSWSCreature::BroadcastSavingThrowData(the data) on the creature.
    BroadcastSavingThrow { creature: u32 },
    /// on the creature.
    CombatTarget { creature: u32, target: u32 },
    /// on the creature.
    EnterCombat { creature: u32 },
    /// on the creature.
    CombatMode { creature: u32, mode: u32 },
    /// The creature's written: the weapon that hit last's id.
    SetLastWeapon { creature: u32, item: u32 },
    /// The attack's note for the client: a new CSWCCMessageData (objects the attacker and the
    /// target; the attack's text at its when the debug flag is on), handed to nothing
    /// (an empty function) - with on the attacker in between when it is a
    /// creature - and freed.
    AttackNote { attacker: u32, target: u32, debug: bool, creature: bool },

    // --- conversations ---
    /// CExoString::operator= on the object's conversation from the event's string 0.
    SetConversation(Vec<u8>),
    /// CServerExoApp::SetLastConversation(text).
    SetLastConversation(Vec<u8>),
    /// CServerExoApp::SetActionConversation(value).
    SetActionConversation(u32),
    /// CServerExoApp::SetIgnoreConversationStartRange(value).
    SetIgnoreConversationStartRange(i32),
    /// CSWSObject::ClearMatchedExpressionStrings.
    ClearMatchedExpressionStrings,
    /// : a matched expression string added.
    AddMatchedExpressionString(Vec<u8>),

    // --- placeables (events-placeable) ---
    /// CSWSPlaceable::AcquireItem(&item, OBJECT_INVALID, 1).
    AcquireItem(u32),
    /// CSWSPlaceable::ClosePlaceableForAllPlayers.
    ClosePlaceable,
    /// CSWSPlaceable::OpenInventory(opener, 0).
    OpenInventory(u32),
    /// The trap trigger's client object moved 2
    /// down: dispatch table with its position, z - 2.0 (a double) stored as a float.
    LowerTrapVisual(u16),

    // --- areas (events-placeable) ---
    /// CSWSPlaceable::AddToArea(the area, &position, 0) on the placeable.
    AddPlaceableToArea { placeable: u32, position: [u32; 3] },
    /// A body bag's box on the area's grid: CSWCollisionMesh::GetMeshBoundingBox (the
    /// placeable's, two zeroed out vectors), then (&position, &min, &max
    /// OBJECT_INVALID, 0) on the area.
    BodyBagCollision { placeable: u32, position: [u32; 3] },
    /// CSWSArea::ApplyEffect(the effect, &position, &(0, 0, 0)).
    AreaApplyEffect { position: [u32; 3] },
    /// (CServerExoApp's SetLoadFromSaveGame).
    SetLoadFromSaveGame(u32),
    TransitionMove(Vec<Vec<u8>>),

    // --- modules (events-placeable) ---
    /// CGameObjectArray::Delete(id).
    DeleteGameObject(u32),

    // --- encounters (events-placeable) ---
    /// : the creature entered the encounter.
    EncounterEntered(u32),
    /// : someone left the encounter.
    EncounterExited,

    // --- the creature's handler (creature.rs) ---
    /// CSWSCreature::SpawnInHeartbeatPerception(0): a creature not spawned yet spawns
    /// first, whatever the event.
    SpawnInHeartbeatPerception,
    /// CSWSCreature::RemoveFromArea(value) (the event's data for REMOVE_FROM_AREA, 0 for a
    /// destroy).
    RemoveCreatureFromArea(u32),
    Projectile { attacker: u32, target: u32, kind: u16, flag: u8, ammunition: u8 },
    /// The projectile record freed.
    FreeProjectile,
    /// A copy of the event's message (operator new, CSWCCMessageData's constructor, CopyTo).
    CopyMessage,
    /// The copy freed (~CSWCCMessageData, operator delete).
    FreeCopy,
    /// The creature's attack note for the client: a new CSWCCMessageData (objects the attacker and
    /// the target; the attack's text at its when the debug flag is on), handed to the
    /// target's empty function and, when the
    /// attacker is a creature of another faction, to the attacker's; freed.
    CreatureAttackNote { attacker: u32, target: u32, debug: bool, to_attacker: bool },
    SetNotParty { creature: u32 },
    /// on the handler: its effects of type 8 whose integer 0 is 0x12 or 0x13 removed
    /// (RemoveEffectById).
    RemoveAttackedEffects,
    /// : an item's on-hit spell.
    OnHitSpell,
    FadeMode(u32),
    LeaveTraps,
    /// CSWSEncounter::RemoveFromActiveCreatureCount(rating, 0) on the encounter.
    RemoveFromEncounter { encounter: u32, rating: u32 },
    /// CSWSCreature::CancelAction(0, id): its answer.
    CancelAction(u16),
    /// CSWSCreature::ForceMoveToPoint(the data).
    ForceMoveToPoint,
    /// on the AI master (it returns at once).
    AiReaction { object: u32, other: u32, value: u32 },
    /// on the client (the controller's rumble).
    Rumble,

    // --- the item's handler (item.rs) ---
    /// A call only CSWSItem's handler makes.
    Item(item::ItemCall),
    /// A game function only the trap trigger's calls (trap.rs).
    Trap(trap::TrapCall),
}

/// The handler's view of the game.
pub trait Host {
    /// The handler's object's id (+4).
    fn id(&self) -> u32;
    /// A field of the handler's object.
    fn get(&mut self, f: Field) -> u32;
    fn set(&mut self, f: Field, value: u32);
    /// The handler's object's CExoString at `offset` (its text up to the NUL; empty for none).
    fn text(&mut self, offset: u16) -> Vec<u8>;
    /// A question about the world.
    fn ask(&mut self, q: Query) -> u32;
    /// A game function called, in the game's order; its answer (0 where it has none).
    fn call(&mut self, c: Call) -> u32;
}

/// A handler's arguments.
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub kind: u32,
    pub caller: u32,
    pub data: Data,
    pub day: u32,
    pub time: u32,
}

/// The test the handlers make on a script slot before defaulting it: empty (no buffer, or a
/// NUL first), or `CExoString::operator==("default")` (strcmp).
pub fn empty_or_default(text: &[u8]) -> bool {
    text.is_empty() || text == b"default"
}

/// `CExoString::operator==("default")` alone (an empty string is not "default").
pub fn is_default(text: &[u8]) -> bool {
    text == b"default"
}

/// The handler's object's fields that every object has (CSWSObject's part).
pub mod object {
    use super::Field;
    /// It can be destroyed (DestroyObject's event does nothing otherwise).
    pub const DESTROYABLE: Field = Field::word(0xf0);
    /// GetUserDefinedEventNumber.
    pub const USER_DEFINED_EVENT: Field = Field::word(0x174);
    /// The object that killed it (the death event's caller).
    pub const LAST_KILLER: Field = Field::word(0x178);
    /// GetLastHostileActor (SetLastHostileActor writes it).
    pub const LAST_HOSTILE_ACTOR: Field = Field::word(0x17c);
    /// GetLastAttacker.
    pub const LAST_ATTACKER: Field = Field::word(0x180);
    /// GetLastDamager.
    pub const LAST_DAMAGER: Field = Field::word(0x184);
    pub const LAST_ATTACK_TYPE: Field = Field::short(0x190);
    pub const LAST_ATTACK_MODE: Field = Field::byte(0x192);
    /// GetPCSpeaker / the conversation's speaker, its argument, the resref (a CExoString at
    /// ) and the listen number.
    pub const LAST_SPEAKER: Field = Field::word(0x1a0);
    pub const CONVERSATION_ARGUMENT: Field = Field::word(0x1a4);
    pub const CONVERSATION: u16 = 0x1a8;
    pub const LISTEN_NUMBER: Field = Field::word(0x1bc);
    /// GetLastSpellCaster, GetLastSpell, GetLastSpellHarmful.
    pub const LAST_SPELL_CASTER: Field = Field::word(0x1fc);
    pub const LAST_SPELL: Field = Field::word(0x200);
    pub const LAST_SPELL_HARMFUL: Field = Field::word(0x204);
}

/// A float's bits as an x87 `fld` then leaves them (invalid masked): a signalling
/// NaN comes back quiet, everything else unchanged (a float returned in return value and stored).
pub fn x87_stored(bits: u32) -> u32 {
    let nan = bits & 0x7f80_0000 == 0x7f80_0000 && bits & 0x007f_ffff != 0;
    if nan { bits | 0x0040_0000 } else { bits }
}

/// The squared distance between two positions as the handlers work it out (Vector::operator-=
/// each difference stored; then x*x + y*y + z*z on the x87 at double precision
/// stored).
pub fn distance_squared(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d: [f32; 3] = std::array::from_fn(|i| (a[i] as f64 - b[i] as f64) as f32);
    let w = |x: f32| x as f64;
    (w(d[0]) * w(d[0]) + w(d[1]) * w(d[1]) + w(d[2]) * w(d[2])) as f32
}

/// A creature's position (`Some`) or the handler's own (`None`), from the host.
pub fn position<H: Host + ?Sized>(h: &mut H, creature: Option<u32>) -> [f32; 3] {
    std::array::from_fn(|i| {
        f32::from_bits(match creature {
            Some(c) => h.ask(Query::Position(c, i as u8)),
            None => h.ask(Query::OwnPosition(i as u8)),
        })
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::collections::HashMap;

    /// A host that answers from maps and logs the calls.
    pub(crate) struct Mock {
        pub id: u32,
        pub fields: HashMap<Field, u32>,
        pub answers: HashMap<Query, u32>,
        pub texts: HashMap<u16, Vec<u8>>,
        pub calls: Vec<Call>,
        pub next_transition: u32,
        /// Answers for calls (by a call's position in `calls`, when not 0).
        pub call_answers: Vec<u32>,
    }

    impl Mock {
        pub fn new(id: u32) -> Mock {
            Mock { id, fields: HashMap::new(), answers: HashMap::new(), texts: HashMap::new(), calls: Vec::new(), next_transition: 0, call_answers: Vec::new() }
        }
    }

    impl Host for Mock {
        fn id(&self) -> u32 {
            self.id
        }
        fn get(&mut self, f: Field) -> u32 {
            self.fields.get(&f).copied().unwrap_or(0)
        }
        fn set(&mut self, f: Field, value: u32) {
            self.fields.insert(f, value);
        }
        fn text(&mut self, offset: u16) -> Vec<u8> {
            self.texts.get(&offset).cloned().unwrap_or_default()
        }
        fn ask(&mut self, q: Query) -> u32 {
            self.answers.get(&q).copied().unwrap_or(0)
        }
        fn call(&mut self, c: Call) -> u32 {
            let answer = match c {
                Call::NextTransitionId => self.next_transition,
                _ => self.call_answers.get(self.calls.len()).copied().unwrap_or(0),
            };
            self.calls.push(c);
            answer
        }
    }

    #[test]
    fn a_new_event_s_image_has_its_values_in_place() {
        let e = NewEvent::new(0x1e).object(0, 5).integer(0, 3).integer(1, 9).string(1, b"x").string(0, b"m");
        let i = e.image();
        assert_eq!((i.kind, i.objects, i.integers, i.strings), (0x1e, vec![5], vec![3, 9], vec![b"m".to_vec(), b"x".to_vec()]));
    }
}
