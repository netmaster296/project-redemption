//! The server's state that scripts see and change, around tsl-sim's area: the module (its
//! scripts, local variables and tag table), the area's header and scripts, every object's
//! script state (local variables, user-defined event number, spawn and heartbeat timers,
//! listen patterns, queued actions), the global variables, the party, the clock and the event
//! queue - loaded from a saved game or a module's templates in the order the game creates
//! objects, so ids come out as the game's.
//!
//! The objects themselves are tsl-world's, placed by tsl-sim (`Area::place`); items stay in
//! their holders' inventories (and the party's, `Party::items`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use tsl_formats::ResType;
use tsl_formats::save::Save;
use tsl_nwscript::commands::{INVALID, factions, globals, kind, locals, tags};
use tsl_resman::ResMan;
use tsl_world::git::Git;
use tsl_world::gff::{File, Reader, Reads};
use tsl_world::object::resref_text;
use tsl_world::rules::TableSet;
use tsl_world::{Item, NoTalk, ObjectId, ObjectIds};

use crate::area::{Area, Thing};
use crate::clock::{Start, WorldTimer};
use crate::events::{AiLists, Data, Event, Queue, Situation};

pub type SimArea = Area<tsl_walkmesh::Area>;

/// The module object's id in the module it's the server's (CSWSModule's own id: the first
/// object the module makes).
pub const MODULE_ID: u32 = 0;

/// Status-summary GUI event kind (`13`) for Project Redemption faction reputation gained
/// (White Flag icon `pr_rep_flag_pos`, value = canonical `FactionId` index `0..=11`).
pub const SUMMARY_EVENT_REP_GAINED: u8 = 13;
/// Status-summary GUI event kind (`14`) for Project Redemption faction reputation lost
/// (Black Flag icon `pr_rep_flag_neg`, value = canonical `FactionId` index `0..=11`).
pub const SUMMARY_EVENT_REP_LOST: u8 = 14;

/// What module.ifo holds for scripts.
#[derive(Clone, Debug, Default)]
pub struct Module {
    pub id: u32,
    /// The name it was loaded by (GetModuleName's answer: the module info's name).
    pub name: String,
    pub tag: Vec<u8>,
    /// Mod_On* in the array's order: OnHeartbeat, OnUsrDefined
    /// OnModLoad, OnModStart, OnClientEntr, OnClientLeav, OnActvtItem, OnAcquirItem
    /// OnUnAqreItem, OnPlrDeath, OnPlrDying, OnSpawnBtnDn, OnPlrRest, OnPlrLvlUp, OnEquipItem.
    pub scripts: [Vec<u8>; 15],
    pub start: Start,
    pub entry_area: String,
    pub entry_position: [f32; 3],
    pub entry_direction: [f32; 2],
    pub tags: tags::Table,
    /// The objects its records hold (GetEnteringObject, GetModuleItemAcquired, ...).
    pub records: Records,
    /// : day, night, dawn or dusk (GetIsDay...).
    pub time_of_day: u8,
    /// : the last heartbeat.
    pub last_heartbeat: (u32, u32),
}

/// Mod_On* labels in LoadModuleStart's read order, with the array slot each goes to.
pub const MODULE_SCRIPTS: [(&str, usize); 15] = [
    ("Mod_OnHeartbeat", 0),
    ("Mod_OnUsrDefined", 1),
    ("Mod_OnClientEntr", 4),
    ("Mod_OnClientLeav", 5),
    ("Mod_OnActvtItem", 6),
    ("Mod_OnAcquirItem", 7),
    ("Mod_OnUnAqreItem", 8),
    ("Mod_OnModLoad", 2),
    ("Mod_OnModStart", 3),
    ("Mod_OnPlrDeath", 9),
    ("Mod_OnPlrDying", 10),
    ("Mod_OnSpawnBtnDn", 11),
    ("Mod_OnPlrRest", 12),
    ("Mod_OnPlrLvlUp", 13),
    ("Mod_OnEquipItem", 14),
];

/// The module's script slots.
pub mod module_script {
    pub const HEARTBEAT: usize = 0;
    pub const USER_DEFINED: usize = 1;
    pub const MODULE_LOAD: usize = 2;
    pub const MODULE_START: usize = 3;
    pub const CLIENT_ENTER: usize = 4;
    pub const CLIENT_LEAVE: usize = 5;
    pub const ACTIVATE_ITEM: usize = 6;
    pub const ACQUIRE_ITEM: usize = 7;
    pub const LOSE_ITEM: usize = 8;
}

/// The area's script slots (tsl-world's order).
pub mod area_script {
    pub const HEARTBEAT: usize = 0;
    pub const USER_DEFINED: usize = 1;
    pub const ENTER: usize = 2;
    pub const EXIT: usize = 3;
}

/// The objects an object's event records hold (GetEnteringObject, GetExitingObject, the
/// module's item acquired and lost).
#[derive(Clone, Copy, Debug)]
pub struct Records {
    pub entering: u32,
    pub exiting: u32,
    pub item_acquired: u32,
    pub item_acquired_from: u32,
    pub item_lost: u32,
    pub item_lost_by: u32,
    /// A placeable's GetLastUsedBy (the OnUsed event's caller).
    pub used_by: u32,
}

impl Default for Records {
    fn default() -> Records {
        Records { entering: INVALID, exiting: INVALID, item_acquired: INVALID, item_acquired_from: INVALID, item_lost: INVALID, item_lost_by: INVALID, used_by: INVALID }
    }
}

/// What scripts keep on an object besides its tsl-world fields.
#[derive(Clone, Debug)]
pub struct State {
    pub locals: locals::Image,
    /// GetUserDefinedEventNumber's answer (the last user-defined event's number).
    pub user_event: i32,
    /// A creature's OnSpawn has run.
    pub spawned: bool,
    /// The creature's last heartbeat and the interval to the next (3000 plus
    /// up to 1199 ms by rand).
    pub last_heartbeat: (u32, u32),
    pub heartbeat_interval: u32,
    pub listening: bool,
    pub listen_patterns: Vec<tsl_nwscript::commands::expression::Expression>,
    pub commandable: bool,
    pub destroyable: (i32, i32, i32),
    /// The action queue and the fields RunActions keeps.
    pub actions: crate::actions::Queue,
    /// A creature's walking state (its CPathfindInformation and the move handlers' fields).
    pub motion: crate::walk::Motion,
    pub records: Records,
    /// The area's or trigger's objects inside (the triggers' AIUpdate keeps them).
    pub inside: Vec<u32>,
    pub destroyed: bool,
    /// A creature's DestroyObject event came (`create::body_bag`): the game's creature is gone,
    /// though a replay keeps the simulation's for the scripts the recording still runs for it.
    pub destroy_event: bool,
    /// An area's GetFirstObjectInArea / GetNextObjectInArea index.
    pub area_walk: i32,
    /// GetFirstItemInInventory / GetNextItemInInventory's walk.
    pub inventory_walk: tsl_nwscript::commands::inventory::Walk,
    /// A creature's subareas.
    pub subareas: Vec<ObjectId>,
    /// A creature's visible list and perception records (perception.rs).
    pub perception: crate::perception::Perception,
    /// A placeable's : a use has started opening it and waits for the animation.
    pub placeable_opening: bool,
    /// GetFirstEffect / GetNextEffect's walk.
    pub effect_walk: u16,
    /// SetForceAlwaysUpdate's flag (CGameObject).
    pub always_update: u32,
    /// The fields the standalone event handlers write that the simulation keeps nowhere else, by
    /// (offset, width) in the game's object (event_handlers.rs).
    pub handler_fields: std::collections::BTreeMap<(u16, u8), u32>,
    /// A trap's "flagged" field:
    /// AIActionFlagMine marked it seen.
    pub trap_flagged: bool,
    /// A trapped door's or placeable's : the trigger AIActionSetMine made for its
    /// trap (0: none).
    pub trap_trigger: u32,
    /// An area's list of mines and trapped objects: None until the mine
    /// handlers first ask, then the area's trap triggers in load order (LoadTriggers appends
    /// each one with IsTrap) and what they add and remove.
    pub mines: Option<Vec<u32>>,
    /// An encounter's running fields (`encounters.rs`); None until it first runs.
    pub encounter: Option<tsl_encounter::Runtime>,
    /// The stats' hit point and Force point fractions regeneration keeps
    /// (heartbeat.rs; 0.0 as constructed).
    pub regeneration: (f32, f32),
    pub fade: [u32; 3],
    /// Looping visual effects on non-creature objects.
    pub looping_visuals: Vec<(u16, u32, u8)>,
    /// Expiry deadlines `(visual, other, (day, ms))` for temporary lasting visuals applied to
    /// doors/placeables (`script_ai::apply_object_visual_effect`), swept in `object_life::update_effect_list`.
    pub looping_visual_deadlines: Vec<(u16, u32, (u32, u32))>,
    /// Monotonic counter incremented whenever a creature starts a combat attack round (0x2719 /
    /// 0x277d) so consecutive rounds against the same target always emit 'U' bit 0x4 (R2-28).
    pub attack_round_serial: u64,
    pub last_trap_search: (u32, u32),
    pub trap_found_by: Vec<u32>,
    /// Set as soon as a one-shot trap trigger queues `DESTROY_OBJECT` so queued `ENTERED` events
    /// from other party members in the same tick cannot detonate the mine a second/third time.
    pub trap_spent: bool,
}

impl Default for State {
    fn default() -> State {
        State {
            locals: [0; locals::SIZE],
            user_event: 0,
            spawned: true,
            last_heartbeat: (0, 0),
            heartbeat_interval: 0,
            listening: false,
            listen_patterns: Vec::new(),
            commandable: true,
            destroyable: (1, 0, 0),
            actions: crate::actions::Queue::default(),
            motion: crate::walk::Motion::default(),
            records: Records::default(),
            inside: Vec::new(),
            destroyed: false,
            destroy_event: false,
            area_walk: 0,
            inventory_walk: tsl_nwscript::commands::inventory::Walk::default(),
            subareas: Vec::new(),
            perception: crate::perception::Perception::default(),
            placeable_opening: false,
            effect_walk: 0,
            always_update: 0,
            handler_fields: std::collections::BTreeMap::new(),
            trap_flagged: false,
            trap_trigger: 0,
            mines: None,
            encounter: None,
            regeneration: (0.0, 0.0),
            fade: [0; 3],
            looping_visuals: Vec::new(),
            looping_visual_deadlines: Vec::new(),
            attack_round_serial: 0,
            last_trap_search: (0, 0),
            trap_found_by: Vec::new(),
            trap_spent: false,
        }
    }
}

/// The party (CSWPartyTable and the client's CSWParty): members by NPC number, the creatures
/// that stand for them here, the leader, and the party's shared items.
#[derive(Clone, Debug, Default)]
pub struct Party {
    pub table: Option<tsl_formats::save::PartyTable>,
    /// How many members the table holds: 0 or 2 is the game's, 3 the runtime `party_max = 3` layout
    /// . Stays across a module change.
    pub max_members: usize,
    /// The client party's slots: 0 or 3 is the game's, 4 the runtime `party_slots = 4` layout.
    pub max_slots: usize,
    /// The PC's creature, then each member's (in the party table's order).
    pub creatures: Vec<u32>,
    /// NPC number of each member creature (-1: the PC).
    pub npcs: Vec<i32>,
    /// The party's inventory (inventory.res), the PC's to scripts.
    pub items: Vec<Item>,
    /// Whether the client's party is set up (GetPartyMemberByIndex answers from it; while a
    /// save loads, before the player enters, it's empty).
    pub client_ready: bool,
    /// The client's party (CSWParty) by slot: the characters AddCharacter put in (members
    /// first, the player last; `load::assemble_client_party`), the leader first once SetLeader
    /// has rotated them. GetPartyMemberByIndex and the follow-leader action read it.
    pub client_slots: Vec<u32>,
    /// Where the player arrives in the module after a module change (the start waypoint's
    /// position or the module's entry point: the place the creature is going to, which
    /// the per-player update measures from while the player is between areas), and each
    /// member's spot when CreateParty put it into the area (its position in the
    /// module it left, moved by ComputeSafeLocation when a room of the new area holds it, else
    /// the origin), in the order they were made. `load::client_party_order` reads them: which
    /// character the client adds first.
    pub arrival: Option<[f32; 3]>,
    pub spawned_at: Vec<(u32, [f32; 3])>,
    /// The character the player controls once CSWParty::SetLeader has made another its leader
    /// (`CSWSPlayer::SetGameObject`; GetFirstPC answers it): None while it is the player's.
    pub controlled: Option<u32>,
    /// GetNextPC's cursor, which GetFirstPC resets.
    pub pc_cursor: usize,
    /// The creatures made for NPC numbers that aren't members (GetNPCObject's entries:
    /// SpawnAvailableNPC's, and those of NPCs who have left the party without going to base).
    pub npc_objects: HashMap<i32, u32>,
    /// The client's formation offsets and the "inverted" flag (CSWParty, :
    /// the client app's, so they stay across a module change).
    pub formation: crate::party::Formation,
    /// GAMEINPROGRESS:PC: the player's own character as SwitchPlayerCharacter wrote it when the
    /// player began playing an NPC (the creature and its variables), and the availnpcN files the
    /// game wrote for NPCs who left the party that way.
    pub pc_saved: Option<Box<(tsl_world::Creature, Option<locals::Image>)>>,
    pub npc_saved: HashMap<i32, (tsl_world::Creature, Option<locals::Image>)>,
    /// The party's journal as tsl-journal holds it (journal.rs: loaded
    /// from `table`'s JNL_Entries, which follow it), the player's pending journal updates
    /// the messages the journal sent the player, and the quest experience
    /// the journal routines gave the party (each ), in order.
    pub journal: tsl_journal::Journal,
    pub journal_updates: tsl_journal::Updates,
    pub journal_sent: Vec<tsl_journal::Sent>,
    pub journal_xp: Vec<i32>,
    /// Newly added/updated `(plot_id, state)` journal entries waiting for the live UI toast banner.
    pub journal_toasts: Vec<(String, i32)>,
    /// The world journal's "cleared" messages sent to the player: two
    /// for each DeleteJournalWorldAllEntries (journal.rs).
    pub journal_world_cleared: u32,
    /// How many of `journal_xp`'s amounts the party has been given (party_world.rs): the rest
    /// wait for the host call that carries them out.
    pub journal_xp_given: usize,
    /// The puppets' creatures
    /// and the availpupN files the game wrote for them - party_world.rs.
    pub puppet_objects: HashMap<i32, u32>,
    pub puppet_saved: HashMap<i32, (tsl_world::Creature, Option<locals::Image>)>,
    /// How many callers have GAMEINPROGRESS: added as a resource directory.
    pub game_in_progress: i32,
    /// CSWPartyTable (PT_DISABLEREGEN): DisableHealthRegen's value ( stores the
    /// script's integer there); nonzero stops every creature's hit points coming back.
    /// Kept by the party table across module changes and saved with it.
    pub disable_regen: u32,
    /// The client option "auto level up" (`GetClientOptions` +8, bit 0): the party's
    /// experience takes each member that can level up through (party_world.rs).
    pub auto_level_up: bool,
    /// What the party's standalone functions asked of the client and the rest of the game that the
    /// simulation doesn't carry out: the feedback messages, the GUI's notices, the achievements
    /// and the calls it has no model of (party_world.rs).
    pub calls: Vec<crate::party_world::Call>,
    /// The client party's follow movement (CSWParty::Update each frame while it is on:
    /// party_world.rs `client_party_frame`).
    pub client_follow: crate::party_world::ClientFollow,
}

impl Party {
    pub fn update_members(&self, area: Option<&SimArea>, states: &HashMap<u32, State>) -> Vec<(i32, tsl_world::Creature, Option<State>)> {
        let mut out: Vec<(i32, tsl_world::Creature, Option<State>)> = Vec::new();
        let held = self.creatures.iter().zip(&self.npcs).filter(|&(_, &npc)| npc >= 0).map(|(&id, &npc)| (npc, id));
        let spawned = self.npc_objects.iter().map(|(&npc, &id)| (npc, id));
        for (npc, id) in held.chain(spawned) {
            if out.iter().any(|o| o.0 == npc) {
                continue;
            }
            if let Some(c) = area.and_then(|a| a.creature(ObjectId(id))) {
                out.push((npc, c.data.clone(), states.get(&id).cloned()));
            }
        }
        out
    }
}

/// A module's state kept from a visit (CServerExoAppInternal saves the module into
/// GAMEINPROGRESS when the party leaves it, and loads it from there when it comes back).
pub struct Stash {
    pub module: Module,
    pub area: Option<SimArea>,
    pub area_header: tsl_world::Area,
    pub states: HashMap<u32, State>,
    pub ids: ObjectIds,
    pub events: Queue,
    pub ai: AiLists,
    pub git_creatures: Vec<u32>,
    /// Module.ifo's Mod_Tokens as SaveModuleIFOStart wrote them when the module was left: the
    /// custom tokens numbered above 9 (LoadModuleStart sets them again on the way back).
    pub tokens: Vec<(u32, Vec<u8>)>,
    /// The area's placeable cameras as SaveGIT wrote them
    /// which LoadGIT's LoadPlaceableCameras hands the GUI again on the way back.
    pub cameras: Vec<crate::cutscene::PlaceableCamera>,
    /// The area's explored fog-of-war bitmask (CSWSAreaMap::GetMapData / SaveMaps).
    pub area_map: Option<tsl_world::save::git::AreaMapData>,
}

/// What a module load leaves for the scheduler to run (`script::Runner::load_events`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadKind {
    /// A saved game: objects in their saved states, its event queue, no OnModuleLoad.
    Save,
    /// A module from its templates (a first visit).
    Templates,
    /// A module whose state a saved game holds (a later visit).
    SavedState,
}

/// The server.
pub struct Server {
    pub module: Module,
    pub area: Option<SimArea>,
    pub area_header: tsl_world::Area,
    /// The current area's explored fog-of-war bitmask (CSWSAreaMap::GetMapData), synced from the HUD
    /// and carried across saves and module revisits.
    pub area_map: Option<tsl_world::save::git::AreaMapData>,
    pub area_paths: Option<crate::path::Paths>,
    pub globals: globals::Image,
    /// The faction manager's reputations (repute.2da, then a save's REPUTE.fac).
    pub factions: factions::Table,
    pub clock: WorldTimer,
    pub events: Queue,
    pub ai: AiLists,
    pub states: HashMap<u32, State>,
    pub party: Party,
    pub ids: ObjectIds,
    /// rand's seed (the game thread's).
    pub rand_seed: u32,
    /// The effect id counter: a CGameEffect(1) takes the next.
    pub effect_counter: u64,
    /// The module's list : the creatures under sanctuary (effect 63).
    pub sanctuary: Vec<u32>,
    /// GetLoadFromSaveGame (CServerExoApp's flag).
    pub load_from_save: bool,
    /// GetRunScriptVar: ExecuteScript's third argument while the script it ran runs.
    pub run_script_var: i32,
    /// GetScriptParameter / GetScriptStringParameter: the VM's parameters, set by dialogue
    /// (not modelled: they stay as the last dialogue left them, 0 and "" here).
    pub script_params: [i32; 5],
    pub script_string: Vec<u8>,
    /// A replay's: a conversation that set the VM's parameters in the game wasn't run, so
    /// parameters still at their start values aren't known (script_state.rs).
    pub script_params_unknown: bool,
    pub return_strref: [i32; 3],
    pub load: LoadKind,
    /// The objects made while loading, in order (kind, id).
    pub made: Vec<(u8, u32)>,
    /// The GIT's creatures in the order AddToArea added them.
    pub git_creatures: Vec<u32>,
    pub warnings: Vec<String>,
    /// The modules visited this session, as leaving them kept them.
    pub visited: HashMap<String, Box<Stash>>,
    /// While a module loads, the player GetFirstPC still answers (the one that left).
    pub player_override: Option<u32>,
    /// The save folder the party's availnpcN.utc files come from (SpawnAvailableNPC makes a
    /// creature from one when a script asks).
    pub save_dir: Option<PathBuf>,
    pub rules: TableSet,
    pub resman: ResMan,
    pub game: PathBuf,
    /// The conversations (CSWSDialog and the objects' dialogue fields).
    pub dialogue: crate::dialogue::Dialogues,
    /// The client's talk table's tokens (StringTokens.2da, the custom tokens, the skip flag and
    /// the GUI's object gender and check bit: tokens.rs), kept across module changes.
    pub tokens: tsl_dialogue::tokens::Tokens,
    /// The race and class names the tokens' object cases fetch, read when first needed.
    pub token_names: Option<std::rc::Rc<crate::tokens::Names>>,
    /// The attacks the client is to show (the attack data's animation: the attacker, the
    /// animations.2da row its client creature picked, the swing's time in ms), until a client
    /// (redemption) takes them.
    pub client_attacks: Vec<(u32, i32, u32)>,
    /// CClientExoApp::SetLastTarget(id, 1) as the player's CreateNewAttackActions calls it (a new
    /// attack target), until a client (redemption) takes them.
    pub client_last_targets: Vec<u32>,
    /// The combat's notes to the client (the client id the number floats over, the
    /// kind, the amount), until a client (redemption floating texts) takes them.
    pub client_notes: Vec<(u32, u8, i32)>,
    /// CSWCItem::PowerItem requests emitted by script routines (e.g. `CreatureFlourishWeapon`,
    /// igniting lightsabers even on neutral cutscene actors): `(creature_id, equip_slot_mask, on)`.
    pub client_power_items: Vec<(u32, u32, bool)>,
    /// The fight's bolts and attack rounds as the clients are told (client_combat.rs).
    pub client_combat: crate::client_combat::ClientCombat,
    /// Co-op (Project Redemption's standalone co-op, the host's side): the creatures the guests
    /// drive. The combat rules count them as players (rules_view.rs `extra_players`). Empty in a
    /// single-player game.
    pub coop_players: Vec<u32>,
    /// The template each creature made at run time came from (CreateObject, encounters), for a
    /// co-op guest to make the same creature.
    pub spawned_templates: std::collections::HashMap<u32, [u8; 16]>,
    /// The client the server updates by message (client_update/mod.rs): player 0's CSWSPlayer
    /// state the per-player update keeps, the link its frames go through, the creatures'.
    /// None until `Runner::enable_client_updates`. Here rather than on the Runner because
    /// UnloadModule's per-player steps (lifecycle.rs `SimUnload`) see only the server; it
    /// outlives the module as the game's player list does (carried at the move).
    pub client: Option<crate::client_update::ClientState>,
    /// The client's movie player as scripts reach it (movies.rs): the queue, the module load
    /// movies and what the viewer is to play.
    pub movies: crate::movies::Movies,
    /// The client's pazaak record and the screens scripts asked for (pazaak.rs).
    pub pazaak: crate::pazaak::Client,
    /// The cutscene routines' client state (cutscene.rs): fades, input lock, cameras.
    pub cutscene: crate::cutscene::Cutscene,
    /// The visual effects sent to the clients (vfx.rs), until a viewer takes them.
    pub vfx: crate::vfx::Visuals,
    /// The one-liners and barks the client was asked to show (barks.rs), until a viewer takes them.
    pub barks: crate::barks::Barks,
    /// OpenStore as the client is told
    /// until a viewer takes them (items.rs `take_store_opens`).
    pub client_stores: Vec<(u32, u32)>,
    /// ShowUpgradeScreen and ShowChemicalUpgradeScreen as the client is told (workbench.rs).
    pub client_upgrades: Vec<crate::workbench::UpgradeOpen>,
    pub client_chemicals: Vec<u32>,
    /// ShowGalaxyMap and ShowPartySelectionGUI as the client is told (galaxy.rs).
    pub client_galaxy_maps: Vec<i32>,
    /// NWScript `DoSinglePlayerAutoSave`: pending until `app_frame` drains it.
    pub autosave_pending: bool,
    /// Consumed by the viewer (`PlayUi`) after `app_frame::save_autosave` triggers a scripted mid-area autosave.
    pub autosave_requested: bool,
    /// The script routines that reach the client (presentation.rs): their requests and the server's part.
    pub presentation: crate::presentation::Presented,
    /// TempDeathUpdate's clocks and the client's answers it reads, and its game overs (party_world.rs `TempDeath`).
    pub temp_death: crate::party_world::TempDeath,
    pub client_party_selections: Vec<crate::galaxy::PartySelectionOpen>,
    /// The container windows the server sent (SendServerToPlayerGuiContainerObject_Open: the
    /// placeable, the opener, whether it holds items), until a viewer takes them.
    pub client_containers: Vec<(u32, u32, bool)>,
    /// Placeables whose inventory a creature has open.
    pub open_containers: std::collections::HashSet<u32>,
    /// The CC messages the creature functions sent (creature_ops.rs): the player, the kind and
    /// tsl-net's frame, until a viewer takes them.
    pub client_cc: Vec<(u32, u8, Vec<u8>)>,
    /// The world journal and what the journal, party and text routines told the client
    /// (script_journal_party.rs).
    pub journal_party: crate::script_journal_party::Kept,
    /// What a container's opening asks of the client (use_client.rs): the viewer's client placeables and sound.
    pub use_client: crate::use_client::UseClient,
    /// Status-summary events queued by scripts (alignment shifts, SuppressStatusSummaryEntry) until the UI drains them.
    pub summary_events: Vec<(u8, u32)>,
    /// Item display names received by the party via `CreateItemOnObject(..., hide=0)` (including Pazaak cards).
    pub summary_received: Vec<Vec<u8>>,
    pub summary_suppressed: i32,
    /// Cached `excitedduration.2da` DURATION values (ms per row) for creature battle-music excitement.
    pub excited_durations: Option<Vec<Option<u32>>>,
    /// Deferred `k_level_dlg` triggered mid-combat, held until the fight ends (R2-23).
    pub pending_level_dlg: bool,
    /// Deferred Post-Kreia True Sith Emperor dialogue (`a_end_game` runs while `gui_state == 1`).
    pub pending_emperor_dlg: Option<(u32, String)>,
    /// True when pure Classic KOTOR II mode (`--no-redeemed` / no expansion pack mounted) is active;
    /// disables Phase A-D walkmesh/minigame/store-markup overrides cleanly.
    pub classic_vanilla_only: bool,
}

static CLASSIC_VANILLA_ONLY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_classic_vanilla_only(classic_only: bool) {
    CLASSIC_VANILLA_ONLY.store(classic_only, std::sync::atomic::Ordering::SeqCst);
}

pub fn is_classic_vanilla_only() -> bool {
    CLASSIC_VANILLA_ONLY.load(std::sync::atomic::Ordering::SeqCst)
}

/// The resources of a module: the install's base tables and what CSWSModule's constructor's
/// AddModuleResources adds.
pub fn module_resources(game: &Path, module: &str) -> Result<ResMan, String> {
    crate::lifecycle::module_resources(game, module)
}

/// A new game's party table (`Server::new_game`): cleared table (tsl-world's
/// `PartyTable::cleared`, one cost multiplier per row of baseitems.2da) with CreateParty's name
/// ( fill of an empty : the player's first name, then a space and the last
/// name when it has one), as PARTYTABLE.res would hold it, read as a save's table is.
pub fn new_game_party_table(resman: &ResMan, pc: &tsl_world::Creature) -> Result<tsl_formats::save::PartyTable, String> {
    let base_items = resman.read("baseitems", ResType(2017)).ok().flatten().and_then(|b| tsl_formats::twoda::TwoDA::parse(&b).ok()).map_or(0, |t| t.row_labels.len());
    let text = |l: &tsl_world::loc::Loc| l.strings.first().map(|s| s.1.clone()).unwrap_or_default();
    let mut name = text(&pc.stats.first_name);
    let last = text(&pc.stats.last_name);
    if !last.is_empty() {
        name.push(b' ');
        name.extend_from_slice(&last);
    }
    let mut table = tsl_world::save::party::PartyTable::cleared(base_items);
    table.pc_name = name;
    let bytes = tsl_world::save::party::write_party_table(&table.save());
    tsl_formats::save::PartyTable::parse(&bytes).map_err(|e| format!("the new game's party table: {e}"))
}

/// The rules' tables tsl-world's loaders read (CClientOptions +4: 0 Easy, 1 Normal, 2 Difficult).
pub fn rules(resman: &ResMan) -> TableSet {
    TableSet::load(1, |name| resman.read(name, ResType(2017)).ok().flatten())
}

/// The server's global variable table as the game's start-up leaves it: CSWGlobalVariableTable's
/// constructor, then ReadCatalogue over globalcat.2da (tsl-world's
/// lift: each row's Name, under 22 characters, and Type added in row order with the next value
/// of its type; duplicates, unknown types and a type past its room skipped).
pub fn global_catalogue(resman: &ResMan) -> globals::Image {
    let mut table = globals::Image::default();
    let Ok(Some(bytes)) = resman.read("globalcat", ResType(2017)) else { return table };
    if let Some(rows) = tsl_world::save::globals::globalcat_rows(&bytes) {
        tsl_world::save::globals::read_catalogue(&mut table, rows.iter().map(|(n, k)| (&n[..], &k[..])));
    }
    table
}

/// The faction manager as a load sets it up (CSWSModule::LoadModuleStart): the factions a
/// saved REPUTE.fac lists (else repute.2da's rows), the reputations from repute.2da
/// (CFactionManager::LoadReputations), then the save's RepList over them. The NPC faction
/// count is the factions less the player's (0).
pub fn faction_table(resman: &ResMan, saved: Option<&[u8]>) -> factions::Table {
    let table = resman.read("repute", ResType(2017)).ok().flatten().and_then(|b| tsl_formats::twoda::TwoDA::parse(&b).ok());
    let saved = saved.and_then(File::new);
    let saved_count = saved.as_ref().and_then(|f| {
        let top = f.top_level()?;
        let list = f.list(top, b"FactionList")?;
        Some(f.list_count(&list) as i32)
    });
    let rows = table.as_ref().map_or(0, |t| t.rows() as i32);
    let factions = saved_count.unwrap_or(0).max(rows);
    let mut m = factions::Table::new((factions - 1).max(0));
    if let Some(t) = &table {
        // C2DA::GetINTEntry: a cell as atoi reads it; an empty one ends the load.
        let cell = |row: i32, column: i32| -> Option<i32> {
            let text = t.cell(row as usize, column as usize);
            if row as usize >= t.rows() || column as usize >= t.columns.len() || text.is_empty() {
                return None;
            }
            Some(text.trim().parse::<i32>().unwrap_or(0))
        };
        m.load_2da(t.rows() as i32, t.columns.len() as i32, cell);
    }
    if let Some(f) = &saved {
        let top = f.top_level().unwrap_or(0);
        if let Some(list) = f.list(top, b"RepList") {
            for i in 0..f.list_count(&list) {
                let Some(e) = f.list_element(&list, i) else { continue };
                let a = f.dword(e, "FactionID1", 0).1 as i32;
                let b = f.dword(e, "FactionID2", 0).1 as i32;
                let v = f.dword(e, "FactionRep", 0).1 as i32;
                m.set(a, b, v);
            }
        }
    }
    m
}

/// An object's SWVarTable: CSWVarTable::LoadVarTable (tsl-world's
/// `script_vars::load_var_table`) over the constructor's zeros: BitArray's first
/// five words and ByteArray's first 32 bytes, an element the list doesn't hand out left 0. None
/// without the struct.
pub fn read_var_table(r: &dyn Reader, s: u32) -> Option<locals::Image> {
    let mut image = [0u8; tsl_world::script_vars::LOCALS_SIZE];
    tsl_world::script_vars::load_var_table(&mut image, r, s).then_some(image)
}

/// An object's saved action queue, read by
/// tsl-objects' lift of it (`action_gff::load_action_list`: ActionId, GroupActionId and NumParams
/// each Paramaters element's Type and Value - 1 an INT, 2 a FLOAT, 3 a DWORD object id, 4 a
/// CExoString, 5 a struct holding a script situation - added with AddAction, so a saved group
/// 0xffff takes a new group and 0xfffe the current one, a type 0 ends the parameters), then made
/// the simulation's nodes. The object's group counter isn't saved: it counts from 0 again. A
/// situation the simulation can't load (a stack it doesn't model) leaves an int 0 in its place; a
/// parameter of a type the simulation has no value for (none in a saved game) ends the node's
/// parameters; a list the engine would read past its locals for (more than 13 parameters, or a missing
/// Paramaters list or element on the first read) gives no nodes.
pub fn read_action_list(r: &dyn Reader, s: u32) -> Vec<crate::actions::Node> {
    use crate::actions::{Node, Param};
    use tsl_objects::actions::{Groups, Value};
    /// The VM's LoadScriptSituation, as the simulation has it.
    struct Vm;
    impl tsl_objects::action_gff::Situations<Option<Box<Situation>>> for Vm {
        fn load(&mut self, r: &dyn Reader, s: u32) -> Option<Box<Situation>> {
            load_situation(r, s).map(Box::new)
        }
        fn save(&mut self, _: &Option<Box<Situation>>, _: &mut tsl_world::save::gff::Out) {}
    }
    let mut queue = std::collections::VecDeque::new();
    if tsl_objects::action_gff::load_action_list(r, s, &mut Vm, &mut Groups::default(), &mut queue).is_err() {
        return Vec::new();
    }
    queue
        .into_iter()
        .map(|n| {
            let mut params = Vec::new();
            for (t, v) in n.params() {
                params.push(match (t, v) {
                    (1, v) => Param::Int(v.word() as i32),
                    (2, v) => Param::Float(f32::from_bits(v.word())),
                    (3, v) => Param::Object(v.word()),
                    (4, Value::Text(text)) => Param::String(text.clone()),
                    (5, Value::Situation(Some(sit))) => Param::Situation(sit.clone()),
                    (5, _) => Param::Int(0),
                    _ => break,
                });
            }
            Node { kind: n.kind, group: n.group, params, clearable: n.flag != 0 }
        })
        .collect()
}

/// The object ids a GIT list's entries carry and their var tables, by list order (a saved
/// GIT's objects keep their ids).
fn git_var_tables(git: &dyn Reader) -> HashMap<u32, locals::Image> {
    let mut out = HashMap::new();
    for (id, e) in git_entries(git) {
        if let Some(vars) = read_var_table(git, e) {
            out.insert(id, vars);
        }
    }
    out
}

/// The saved action queues of a GIT's objects (LoadObjectState's, for every class the area
/// loads), by object id; objects without one aren't listed.
fn git_action_lists(git: &dyn Reader) -> HashMap<u32, Vec<crate::actions::Node>> {
    let mut out = HashMap::new();
    for (id, e) in git_entries(git) {
        let nodes = read_action_list(git, e);
        if !nodes.is_empty() {
            out.insert(id, nodes);
        }
    }
    out
}

/// CSWSArea::LoadPlaceableCameras: the GIT's CameraList (at most 0x46 entries, else none).
fn placeable_cameras(git: &dyn Reader) -> Vec<crate::cutscene::PlaceableCamera> {
    let mut out = Vec::new();
    let Some(top) = git.top_level() else { return out };
    let Some(l) = git.list(top, b"CameraList") else { return out };
    let n = git.list_count(&l);
    if n >= 0x47 {
        return out;
    }
    let f = |bits: u32| f32::from_bits(bits);
    for i in 0..n {
        let Some(e) = git.list_element(&l, i) else { continue };
        let (_, id) = git.int(e, "CameraID", 0xffff_ffff);
        let (_, p) = git.vector(e, b"Position", [0; 12]);
        let (_, o) = git.orientation(e, b"Orientation", {
            let mut d = [0u8; 16];
            d[..4].copy_from_slice(&1.0f32.to_le_bytes());
            d
        });
        let w = |b: &[u8], k: usize| f(u32::from_le_bytes([b[4 * k], b[4 * k + 1], b[4 * k + 2], b[4 * k + 3]]));
        out.push(crate::cutscene::PlaceableCamera {
            id: id as i32,
            position: [w(&p, 0), w(&p, 1), w(&p, 2)],
            orientation: [w(&o, 0), w(&o, 1), w(&o, 2), w(&o, 3)],
            pitch: f(git.float(e, "Pitch", 0).1),
            height: f(git.float(e, "Height", 0).1),
            fov: f(git.float(e, "FieldOfView", 0x425c_0000).1),
            mic_range: f(git.float(e, "MicRange", 0).1),
        });
    }
    out
}

/// A GIT's entries with object ids, in list order: (ObjectId, the entry's struct).
fn git_entries(git: &dyn Reader) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let Some(top) = git.top_level() else { return out };
    for list in ["Creature List", "List", "Door List", "TriggerList", "Encounter List", "WaypointList", "SoundList", "Placeable List", "StoreList", "AreaEffectList"] {
        let Some(l) = git.list(top, list.as_bytes()) else { continue };
        for i in 0..git.list_count(&l) {
            let Some(e) = git.list_element(&l, i) else { continue };
            let (found, id) = git.dword(e, "ObjectId", INVALID);
            if found {
                out.push((id, e));
            }
        }
    }
    out
}

impl Server {
    /// Queues a faction reputation status-summary notice (`SUMMARY_EVENT_REP_GAINED = 13` or
    /// `SUMMARY_EVENT_REP_LOST = 14`) for canonical faction index `0..=11`.
    pub fn push_reputation_summary_event(&mut self, faction_index: u8, gained: bool) {
        if faction_index < 12 {
            let kind = if gained { SUMMARY_EVENT_REP_GAINED } else { SUMMARY_EVENT_REP_LOST };
            self.summary_events.push((kind, u32::from(faction_index)));
        }
    }

    fn new(game: &Path, module: &str, load: LoadKind) -> Result<Server, String> {
        Server::with_resources(game, module, load, crate::lifecycle::base_resources(game)?)
    }

    /// A server for `module` on `resman` (the install's base tables, or what the module left
    /// had): CSWSModule's constructor adds the module's tables and takes its id from a fresh
    /// object array's counters (`lifecycle::construct_module`).
    fn with_resources(game: &Path, module: &str, load: LoadKind, mut resman: ResMan) -> Result<Server, String> {
        let mut ids = ObjectIds::default();
        let constructed = crate::lifecycle::construct_module(&mut resman, game, module, &mut ids, [0, 0])?;
        let rules = rules(&resman);
        let globals = global_catalogue(&resman);
        let factions = faction_table(&resman, None);
        let tokens = crate::tokens::load(&resman);
        Ok(Server {
            module: Module { name: module.to_string(), id: constructed.id, ..Module::default() },
            area: None,
            area_header: tsl_world::Area::new(INVALID_ID),
            area_paths: None,
            area_map: None,
            globals,
            factions,
            clock: WorldTimer::default(),
            events: Queue::default(),
            ai: AiLists::default(),
            states: HashMap::new(),
            party: Party::default(),
            ids,
            rand_seed: 0,
            effect_counter: 1,
            sanctuary: Vec::new(),
            load_from_save: load == LoadKind::Save,
            run_script_var: 0,
            script_params: [0; 5],
            script_string: Vec::new(),
            script_params_unknown: false,
            return_strref: [0; 3],
            load,
            made: Vec::new(),
            git_creatures: Vec::new(),
            warnings: Vec::new(),
            visited: HashMap::new(),
            player_override: None,
            save_dir: None,
            rules,
            resman,
            game: game.to_path_buf(),
            dialogue: Default::default(),
            tokens,
            token_names: None,
            client_attacks: Vec::new(),
            client_last_targets: Vec::new(),
            client_notes: Vec::new(),
            client_power_items: Vec::new(),
            client_combat: Default::default(),
            coop_players: Vec::new(),
            spawned_templates: Default::default(),
            client: None,
            movies: Default::default(),
            pazaak: Default::default(),
            cutscene: Default::default(),
            vfx: Default::default(),
            barks: Default::default(),
            client_stores: Vec::new(),
            client_upgrades: Vec::new(),
            client_chemicals: Vec::new(),
            client_galaxy_maps: Vec::new(),
            autosave_pending: false,
            autosave_requested: false,
            presentation: Default::default(),
            temp_death: Default::default(),
            client_party_selections: Vec::new(),
            client_containers: Vec::new(),
            open_containers: Default::default(),
            client_cc: Vec::new(),
            journal_party: Default::default(),
            use_client: Default::default(),
            summary_events: Vec::new(),
            summary_received: Vec::new(),
            summary_suppressed: 0,
            excited_durations: None,
            pending_level_dlg: false,
            pending_emperor_dlg: None,
            classic_vanilla_only: is_classic_vanilla_only(),
        })
    }

    #[doc(hidden)]
    pub fn blank_for_test() -> Server {
        let resman = ResMan::new(Path::new("."));
        let rules = rules(&resman);
        let globals = global_catalogue(&resman);
        let factions = faction_table(&resman, None);
        let tokens = crate::tokens::load(&resman);
        Server {
            module: Module::default(),
            area: None,
            area_header: tsl_world::Area::new(INVALID_ID),
            area_paths: None,
            area_map: None,
            globals,
            factions,
            clock: WorldTimer::default(),
            events: Queue::default(),
            ai: AiLists::default(),
            states: HashMap::new(),
            party: Party::default(),
            ids: Default::default(),
            rand_seed: 0,
            effect_counter: 1,
            sanctuary: Vec::new(),
            load_from_save: false,
            run_script_var: 0,
            script_params: [0; 5],
            script_string: Vec::new(),
            script_params_unknown: false,
            return_strref: [0; 3],
            load: LoadKind::Templates,
            made: Vec::new(),
            git_creatures: Vec::new(),
            warnings: Vec::new(),
            visited: HashMap::new(),
            player_override: None,
            save_dir: None,
            rules,
            resman,
            game: PathBuf::from("."),
            dialogue: Default::default(),
            tokens,
            token_names: None,
            client_attacks: Vec::new(),
            client_last_targets: Vec::new(),
            client_notes: Vec::new(),
            client_power_items: Vec::new(),
            client_combat: Default::default(),
            coop_players: Vec::new(),
            spawned_templates: Default::default(),
            client: None,
            movies: Default::default(),
            pazaak: Default::default(),
            cutscene: Default::default(),
            vfx: Default::default(),
            barks: Default::default(),
            client_stores: Vec::new(),
            client_upgrades: Vec::new(),
            client_chemicals: Vec::new(),
            client_galaxy_maps: Vec::new(),
            autosave_pending: false,
            autosave_requested: false,
            presentation: Default::default(),
            temp_death: Default::default(),
            client_party_selections: Vec::new(),
            client_containers: Vec::new(),
            open_containers: Default::default(),
            client_cc: Vec::new(),
            journal_party: Default::default(),
            use_client: Default::default(),
            summary_events: Vec::new(),
            summary_received: Vec::new(),
            summary_suppressed: 0,
            excited_durations: None,
            pending_level_dlg: false,
            pending_emperor_dlg: None,
            classic_vanilla_only: false,
        }
    }

    /// Recovers a player-carrying `module.ifo` (`Mod_PlayerList[0]`) for saves whose `LASTMODULE`
    /// is an `IncludeInSave = 0` module (e.g. `107per`, `421dxn`, `505ond`, `950cor`) and therefore
    /// has no `<module>.sav` inside `SAVEGAME.sav`. Prefers `pifo.ifo` in the save folder; falls
    /// back to the highest-XP saved module state in `SAVEGAME.sav` (self-healing saves without `pifo.ifo`).
    pub fn fallback_player_ifo(save: &Save) -> Option<Vec<u8>> {
        let player_xp = |bytes: &[u8]| -> Option<u32> {
            let f = File::new(bytes)?;
            let top = f.top_level().unwrap_or(0);
            let list = f.list(top, b"Mod_PlayerList")?;
            let pc = f.list_element(&list, 0)?;
            Some(f.dword(pc, "Experience", 0).1)
        };
        if let Ok(pifo) = std::fs::read(save.dir.join("pifo.ifo"))
            && player_xp(&pifo).is_some()
        {
            return Some(pifo);
        }
        let game = save.game.as_ref()?;
        let mut best: Option<(u32, Vec<u8>)> = None;
        for name in game.module_names() {
            let Ok(Some(state)) = game.module(name.as_str()) else { continue };
            let Some(entry) = state.erf.find("module", ResType(2014)) else { continue };
            let Ok(bytes) = state.erf.read(entry) else { continue };
            let Some(xp) = player_xp(&bytes) else { continue };
            if best.as_ref().is_none_or(|(best_xp, _)| xp >= *best_xp) {
                best = Some((xp, bytes.to_vec()));
            }
        }
        best.map(|(_, bytes)| bytes)
    }

    /// A saved game, as loading it from the menu does: the module it was saved in, from the
    /// module state SAVEGAME.sav holds (module.ifo, the area's .are and .git), the global
    /// variables, the player (module.ifo's Mod_PlayerList), the party members (availnpcN.utc)
    /// and the party's items (inventory.res). For `IncludeInSave = 0` modules (e.g. `107per`),
    /// loads the module from fresh templates and restores the player from `pifo.ifo` / fallback IFO.
    pub fn load_save(game: &Path, save_dir: &Path) -> Result<Server, String> {
        Self::load_save_with_classic(game, save_dir, false)
    }

    pub fn load_save_with_classic(game: &Path, save_dir: &Path, classic_vanilla_only: bool) -> Result<Server, String> {
        crate::phase_d::clear_pending_handoffs();
        let save = Save::open(save_dir).map_err(|e| e.to_string())?;
        let info = save.info.as_ref().ok_or("the save has no savenfo.res")?;
        let module_name = info.last_module.clone();
        let current_state = save.current_module().map_err(|e| e.to_string())?;
        let kind = if current_state.is_some() { LoadKind::Save } else { LoadKind::Templates };
        let mut server = Server::new(game, &module_name, kind)?;
        server.classic_vanilla_only = classic_vanilla_only;
        server.save_dir = Some(save_dir.to_path_buf());
        match &current_state {
            Some(state) => server.load_module_state(state, true)?,
            None => server.load_module_templates(&module_name)?,
        }
        if let Ok(bytes) = std::fs::read(save_dir.join(tsl_formats::save::GLOBALS_FILE)) {
            server.load_globals(&bytes);
        }
        if let Some(game) = &save.game
            && let Some(entry) = game.archive.find("repute", ResType(2038))
            && let Ok(bytes) = game.archive.read(entry)
        {
            server.factions = faction_table(&server.resman, Some(&bytes));
        }
        server.party.table = save.party.clone();
        // PT_DISABLEREGEN is the table's last field; the saved table's reader here has not got it.
        if let Ok(bytes) = std::fs::read(save_dir.join("PARTYTABLE.res"))
            && let Some(f) = tsl_world::gff::File::new(&bytes)
        {
            server.party.disable_regen = f.int(0, "PT_DISABLEREGEN", 0).1;
        }
        crate::journal::load(&mut server);
        match &current_state {
            Some(state) => server.load_party(&save, state, false, None)?,
            None => {
                let ifo_bytes = Self::fallback_player_ifo(&save)
                    .ok_or("SAVEGAME.sav has no state for the save's module and no fallback player IFO")?;
                server.load_party_from_ifo(&save, Some(&ifo_bytes), true, None, true)?;
            }
        }
        Ok(server)
    }

    /// A module from its templates with no player or party (a first visit without a save:
    /// what redemption shows for a module name).
    pub fn load_module(game: &Path, module: &str) -> Result<Server, String> {
        Self::load_module_with_classic(game, module, false)
    }

    pub fn load_module_with_classic(game: &Path, module: &str, classic_vanilla_only: bool) -> Result<Server, String> {
        crate::phase_d::clear_pending_handoffs();
        let mut server = Server::new(game, module, LoadKind::Templates)?;
        server.classic_vanilla_only = classic_vanilla_only;
        server.load_module_templates(module)?;
        Ok(server)
    }

    /// A new game: the character generation's client sets G_PC_LEVEL 1
    /// G_PC_Align_Val 50 and GBL_GAME_COMPLETE (the client options' "game complete" byte:
    /// `game_complete`) and sends "Module.Load MODULE"; the module loads from its
    /// templates, then CServerExoAppInternal::LoadCharacterStart makes the player character from
    /// the character file the client wrote (`bic`: CSWSPlayer::LoadLocalCharacter, tsl-world's
    /// `load_player_character`), joins it to the party (SetInParty; the party is the player
    /// alone) and sets G_PC_LEVEL to its class levels' sum and G_PC_Align_Val to its alignment.
    /// The player stands at the module's entry point, facing its direction.
    pub fn new_game(game: &Path, module: &str, bic: &[u8], game_complete: u8) -> Result<Server, String> {
        Self::new_game_with_classic(game, module, bic, game_complete, false)
    }

    pub fn new_game_with_classic(game: &Path, module: &str, bic: &[u8], game_complete: u8, classic_vanilla_only: bool) -> Result<Server, String> {
        crate::phase_d::clear_pending_handoffs();
        let mut server = Server::new(game, module, LoadKind::Templates)?;
        server.classic_vanilla_only = classic_vanilla_only;
        for (name, value) in [(&b"G_PC_LEVEL"[..], 1), (b"G_PC_Align_Val", 50), (b"GBL_GAME_COMPLETE", i32::from(game_complete))] {
            server.globals.set(name, globals::Kind::Number, value);
        }
        server.load_module_templates(module)?;
        let f = File::new(bic).ok_or("the character file isn't a GFF")?;
        let top = f.top_level().unwrap_or(0);
        let talk = server.talk_table();
        let talk_ref: &dyn tsl_world::loc::Talk = match &talk {
            Some(t) => &**t,
            None => &NoTalk,
        };
        let (mut c, _made) = tsl_world::git::load_player_character(&f, top, &mut server.ids, &server.resman, talk_ref, &server.rules).ok_or("the character file's stats didn't load")?;
        let p = server.module.entry_position;
        c.object.set_position(p.map(f32::to_bits), false);
        let [x, y] = server.module.entry_direction;
        c.object.set_orientation([x, y, 0.0].map(f32::to_bits));
        let r = &c.stats.rules;
        let level: u32 = r.classes.iter().take(r.class_count as usize).map(|slot| u32::from(slot.level)).sum();
        let alignment = c.stats.good_evil as u8;
        server.globals.set(b"G_PC_LEVEL", globals::Kind::Number, (level as u8) as i32);
        server.globals.set(b"G_PC_Align_Val", globals::Kind::Number, i32::from(alignment));
        let id = c.object.id.0;
        server.party.table = Some(new_game_party_table(&server.resman, &c)?);
        server.return_strref = [1, 0x7db3, 0xa488];
        server.party.creatures.push(id);
        server.party.npcs.push(-1);
        server.apply_party_load_ai_default(&mut c, None, -1);
        server.register_creature(c, None);
        Ok(server)
    }

    /// Moving to a module (StartNewModule): its state from the save if it holds one, else
    /// from its templates; the player and party come along as the game carries them (
    /// TEMP:pifo and UpdateMembers' files, kept in memory - their ids are new), the save's records
    /// only for what the game has not written since it was loaded.
    pub fn enter_module(&mut self, save_dir: &Path, module: &str) -> Result<(), String> {
        self.enter_module_at(save_dir, module, None)
    }

    /// `enter_module` with the tag of the waypoint the transition names (LinkedTo): the party
    /// stands where MovePlayerToArea and PositionParty put it (`place_party`); without a tag,
    /// round the module's entry point.
    pub fn enter_module_at(&mut self, save_dir: &Path, module: &str, start: Option<&[u8]>) -> Result<(), String> {
        self.enter_module_at_logged(save_dir, module, start).map(|_| ())
    }

    /// `enter_module_at` with one line per decision taken, as `enter_module_without_save` gives them.
    pub fn enter_module_at_logged(&mut self, save_dir: &Path, module: &str, start: Option<&[u8]>) -> Result<Vec<String>, String> {
        let save = Save::open(save_dir).map_err(|e| e.to_string())?;
        self.enter_module_from(Some((&save, save_dir)), module, start)
    }

    /// `enter_module_at` for a game that was never saved (a new game, or a module started from
    /// its templates): the game's own module change takes nothing from a save folder.
    /// writes the player's creature into TEMP:pifo (ClearAllActions(1)
    /// SaveCreature) and the party's members and items into GAMEINPROGRESS (UpdateMembers(1)
    /// UpdateInventory(1)); LoadCharacterStart's LoadCharacterFromIFO(-1) makes the player again from
    /// TEMP:pifo (a new player id, its items new objects) and CreateParty the members from their
    /// availnpcN.utc and the items from INVENTORY.res. The simulation keeps those files' contents in
    /// memory as it keeps UpdateMembers' (`Party::npc_saved`): the creatures as they are, with new
    /// ids, an empty action queue and their variables. The modules visited come back from
    /// `visited` (GAMEINPROGRESS:<module>.sav); a module never visited loads from its templates.
    /// Returns one line per decision taken, with its inputs.
    pub fn enter_module_without_save(&mut self, module: &str, start: Option<&[u8]>) -> Result<Vec<String>, String> {
        self.enter_module_from(None, module, start)
    }

    fn enter_module_from(&mut self, from: Option<(&Save, &Path)>, module: &str, start: Option<&[u8]>) -> Result<Vec<String>, String> {
        let mut log = Vec::new();
        // : the player's creature as TEMP:pifo holds it (kept in memory). StartNewModule calls it
        // whatever the game was started from: a game loaded from a save
        // carries the player as it is now too, not the save's Mod_PlayerList (a save made while T3-M4 was played, loaded
        // then a_end_001's SwitchPlayerCharacter(-1) and the move to 101PER: the save's T3-M4 came back as the player).
        let how = if from.is_some() { "module change in a loaded game" } else { "module change without a save" };
        let pifo: Option<(tsl_world::Creature, Option<locals::Image>)> = {
            let pc = self.party.creatures.first().copied();
            let found = pc.and_then(|id| self.area.as_ref().and_then(|a| a.creature(ObjectId(id))).map(|c| (c.data.clone(), self.states.get(&id).map(|s| s.locals))));
            log.push(match (&found, pc) {
                (Some((c, _)), _) => format!(
                    "{how}: TEMP:pifo holds the player {:#x} ({} equipped, {} carried items) from {}",
                    c.object.id.0,
                    c.equipment.len(),
                    c.inventory.len(),
                    self.module.name
                ),
                (None, Some(id)) => format!("{how}: the player {id:#x} isn't in {}'s area: TEMP:pifo holds no player", self.module.name),
                (None, None) => format!("{how}: no player in {}: TEMP:pifo holds none", self.module.name),
            });
            found
        };
        let from_prologue = self.module.name.eq_ignore_ascii_case("001ebo");
        let globals = std::mem::take(&mut self.globals);
        let factions = std::mem::take(&mut self.factions);
        let mut party = std::mem::take(&mut self.party);
        // UpdateMembers: each member's creature is written as availnpcN when the party
        // leaves, and the next module's members are made from those files.
        for (npc, c, state) in party.update_members(self.area.as_ref(), &self.states) {
            party.npc_saved.insert(npc, (c, state.map(|s| s.locals)));
        }
        for (&pup, &id) in &party.puppet_objects {
            if let Some(c) = self.area.as_ref().and_then(|a| a.creature(ObjectId(id))) {
                party.puppet_saved.insert(pup, (c.data.clone(), self.states.get(&id).map(|s| s.locals)));
            }
        }
        // What the party's creatures carry (their variables), by NPC number (-1: the player).
        let carried: HashMap<i32, State> =
            party.creatures.iter().zip(&party.npcs).filter_map(|(id, &npc)| Some((npc, self.states.get(id)?.clone()))).collect();
        let previous_pc = party.creatures.first().copied();
        // Leaving (tsl-module's lifts): keeps the module's state as GAMEINPROGRESS
        // would (modulesave.2da decides; the party isn't in it), then UnloadModule takes the
        // party out and the module's tables off.
        crate::lifecycle::leave_module(self, &party.creatures);
        // DoModuleEnterSaveCleanup came after in StartNewModule: the states it removed
        // include the one just kept for the module being left (module_change.rs).
        for dropped in std::mem::take(&mut self.presentation.dropped_on_enter) {
            self.visited.remove(&dropped);
        }
        let mut visited = std::mem::take(&mut self.visited);
        let clock = self.clock;
        let seed = self.rand_seed;
        let stashed = visited.remove(&module.to_ascii_lowercase());
        let state = match from {
            Some((save, _)) => save.game.as_ref().map(|g| g.module(module)).transpose().map_err(|e| e.to_string())?.flatten(),
            None => None,
        };
        let load = if stashed.is_some() || state.is_some() { LoadKind::SavedState } else { LoadKind::Templates };
        let resman = std::mem::replace(&mut self.resman, ResMan::new(&self.game));
        let mut next = Server::with_resources(&self.game, module, load, resman)?;
        next.globals = globals;
        crate::load::sync_telos_arrival_flag(&mut next);
        next.factions = factions;
        next.rand_seed = seed;
        next.script_params_unknown = self.script_params_unknown;
        next.return_strref = self.return_strref;
        next.visited = visited;
        // The talk table outlives the module (UnloadModule cleared its custom tokens).
        next.tokens = std::mem::take(&mut self.tokens);
        next.token_names = self.token_names.take();
        // The settings UnlockAllSongs wrote outlive the module; its world journal (CSWSModule's) doesn't.
        next.journal_party.settings = std::mem::take(&mut self.journal_party.settings);
        // The client's movie player outlives the module: StartNewModule's load movies play over the
        // load and WaitForMovie(1) ends them once it is through (movies.rs), as a script's movie
        // not yet shown still is.
        next.movies = std::mem::take(&mut self.movies);
        // The client's conversation GUI outlives the module too: a viewer that records the calls the server makes on it
        // (`Dialogues::gui_feed`) goes on recording them in the next module. A fresh server's feed is off, so every
        // conversation after a module change reached no window (101PER's 101Awake after the prologue showed none of its
        // lines; 154HAR's sion_cut after 104atton and harbcs back in 104PER likewise). What the old module's conversation left
        // unread is dropped with it (CloseDialog).
        next.dialogue.gui_feed = self.dialogue.gui_feed.take().map(|_| Default::default());
        // The voice-over existence probe outlives the module too: without copying it, dialogues in modules entered
        // after a transition (e.g. 001ebo -> 101per) had `voice_exists == None` and dropped every voice-over/holo audio.
        next.dialogue.voice_exists = self.dialogue.voice_exists.clone();
        // The client's fade panels outlive the module: without preserving `dialog_fade_panel`, per-node
        // conversation fades (`dialog_fade` / `Wait::Fade`) were silently disabled after the first loading zone.
        next.cutscene.fade_panel = self.cutscene.fade_panel;
        next.cutscene.dialog_fade_panel = self.cutscene.dialog_fade_panel;
        // Status summary notices and suppression counts outlive module transitions until the UI flushes them.
        next.summary_events = std::mem::take(&mut self.summary_events);
        next.summary_received = std::mem::take(&mut self.summary_received);
        next.summary_suppressed = self.summary_suppressed;
        next.excited_durations = self.excited_durations.clone();
        next.pending_level_dlg = self.pending_level_dlg;
        next.pending_emperor_dlg = self.pending_emperor_dlg.clone();
        next.classic_vanilla_only = self.classic_vanilla_only;
        // The frame numbers the dialog state's log lines carry go on counting through the move.
        next.dialogue.frames = self.dialogue.frames;
        // The players outlive the module: UnloadModule clears each one
        // and keeps it in CServerExoAppInternal's list.
        next.client = self.client.take();
        // (a module change in progress) is LoadModuleFinish's to clear: the next module's
        // `presentation` starts with it 0 and clear.
        // The party's inventory comes along as it is (a script may have taken items from it)
        // load_party makes its items anew.
        next.party = Party {
            table: party.table.clone(),
            max_members: party.max_members,
            max_slots: party.max_slots,
            items: party.items.clone(),
            formation: party.formation,
            pc_saved: party.pc_saved.clone(),
            npc_saved: party.npc_saved.clone(),
            // The party table's journal and the player's journal state stay with the server.
            journal: party.journal.clone(),
            journal_updates: party.journal_updates.clone(),
            journal_sent: party.journal_sent.clone(),
            journal_xp: party.journal_xp.clone(),
            journal_toasts: party.journal_toasts.clone(),
            journal_world_cleared: party.journal_world_cleared,
            journal_xp_given: party.journal_xp_given,
            puppet_saved: party.puppet_saved.clone(),
            disable_regen: party.disable_regen,
            auto_level_up: party.auto_level_up,
            calls: party.calls.clone(),
            // The follow movement stays switched as it was; its party is made again in the next module.
            client_follow: party.client_follow.next_module(),
            ..Party::default()
        };
        next.save_dir = from.map(|(_, dir)| dir.to_path_buf());
        {
            log.push(format!(
                "{how}: {module} {}",
                match (&stashed, &state) {
                    (Some(_), _) => "comes back as leaving it kept it (GAMEINPROGRESS:<module>.sav, in memory)",
                    (None, Some(_)) => "from a saved state",
                    (None, None) => "loads from its templates (never visited)",
                }
            ));
        }
        match (stashed, &state) {
            (Some(stash), _) => next.restore(*stash),
            (None, Some(state)) => next.load_module_state(state, false)?,
            (None, None) => next.load_module_templates(module)?,
        }
        // Moving keeps the running time (LoadModuleStart's GetMoveToPaused...).
        let minutes = next.clock.minutes_per_hour;
        next.clock = clock;
        next.clock.set_minutes_per_hour(minutes);
        match (from, pifo) {
            // LoadCharacterStart's LoadCharacterFromIFO(-1) from TEMP:pifo and CreateParty from GAMEINPROGRESS, a loaded game
            // or not.
            (_, Some(pc)) => {
                next.carry_party(pc, &mut log, how);
                next.player_override = previous_pc;
            }
            (Some((save, _)), None) => {
                let current = save.current_module().map_err(|e| e.to_string())?;
                if let Some(current) = current {
                    log.push(format!("{how}: TEMP:pifo holds no player: the player is made from the loaded save's Mod_PlayerList"));
                    // The player takes the module's next player id (a module from its templates counts
                    // again).
                    next.load_party(save, &current, true, None)?;
                    // Until the player joins the area, the players list still names the one that left.
                    next.player_override = previous_pc;
                }
            }
            (None, None) => {}
        }
        // Their variables come along (whether they take commands comes from their records).
        for (i, &id) in next.party.creatures.clone().iter().enumerate() {
            if let Some(state) = carried.get(&next.party.npcs[i]) {
                next.state_mut(id).locals = state.locals;
            }
        }
        // MovePlayerToArea and PositionParty: the player at the start, the members round it.
        next.place_party(start);
        // Transitioning out of the `001ebo` Prologue (where `SwitchPlayerCharacter(8)` played
        // T3-M4 while the Exile was injured/stashed) into `101per` Peragus Medical Bay wakes the
        // Exile cleanly at full Vitality & Force Points instead of carrying the SwitchPlayerCharacter
        // `played_npc != -1` reduced HP calculation (`26/32` or `7/32`).
        if from_prologue
            && module.eq_ignore_ascii_case("101per")
            && let Some(&pc_id) = next.party.creatures.first()
        {
            let full_vitals = next.rules.rule_tables.as_ref().and_then(|tables| {
                let area = next.area.as_ref()?;
                let all: Vec<&tsl_world::Creature> = area
                    .objects
                    .values()
                    .filter_map(|t| match t {
                        crate::area::Thing::Creature(c) => Some(&c.data),
                        _ => None,
                    })
                    .collect();
                let ctx = tsl_world::rules_view::RulesServer {
                    played_npc: next.party.table.as_ref().and_then(|t| i32::try_from(t.controlled_npc).ok()).unwrap_or(-1),
                    ..tsl_world::rules_view::RulesServer::default()
                };
                let view = tsl_world::rules_view::RulesView::new(tables, all, ctx);
                let hp = tsl_rules::creature::max_hit_points_virtual(&view, ObjectId(pc_id), true).ok()?;
                let fp = tsl_rules::creature::max_force_points(&view, ObjectId(pc_id)).ok().unwrap_or(0);
                Some((hp, fp))
            });
            if let Some((max_hp, max_fp)) = full_vitals
                && let Some(crate::area::Thing::Creature(c)) = next.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(pc_id)))
                && c.data.stats.is_pc != 0
            {
                c.data.object.set_current_hp(i32::from(max_hp.max(1)));
                c.data.current_hit_points_read = max_hp.max(1);
                c.data.stats.rules.current_force_points = max_fp.max(0);
            }
        }
        // The player arrives: state 2 again, the moved creature's cleared (client_update).
        crate::client_update::arrive(&mut next);
        if let Some(&pc) = next.party.creatures.first()
            && let Some(c) = next.area.as_ref().and_then(|a| a.creature(ObjectId(pc)))
        {
            let p = c.data.object.position();
            log.push(format!(
                "{how}: the party stands in {module} at {:.3},{:.3},{:.3} (MovePlayerToArea's start {:?}, PositionParty)",
                p[0],
                p[1],
                p[2],
                start.map(|t| String::from_utf8_lossy(t).into_owned())
            ));
        }
        *self = next;
        Ok(log)
    }

    /// LoadCharacterStart and CreateParty for a game that was never saved (`enter_module_without_save`):
    /// the player from TEMP:pifo, LoadCharacterFromIFO(-1) - the creature as saved it
    /// (`pc`), the module's next player id, its items new objects in load order, SetInParty(1, 1)
    /// at the module's entry point facing its direction until MovePlayerToArea moves it -, then
    /// the members in the party table's order from UpdateMembers' availnpcN (`Party::npc_saved`:
    /// new ids, CreateParty's spot), then the party's items from UpdateInventory's
    /// INVENTORY.res (new ids in list order). As `load_party` does from a save's records.
    fn carry_party(&mut self, pc: (tsl_world::Creature, Option<locals::Image>), log: &mut Vec<String>, how: &str) {
        let (mut c, vars) = pc;
        self.rules.played_npc = self.party.table.as_ref().and_then(|t| i32::try_from(t.controlled_npc).ok()).unwrap_or(-1);
        self.sync_effect_counter();
        let old = c.object.id;
        c.object.id = self.ids.allocate(true);
        renumber_items(&mut c, &mut self.ids, old);
        c.party_member = 1;
        let p = self.module.entry_position;
        c.object.set_position(p.map(f32::to_bits), false);
        let [x, y] = self.module.entry_direction;
        c.object.set_orientation([x, y, 0.0].map(f32::to_bits));
        log.push(format!(
            "{how}: LoadCharacterFromIFO(-1) makes the player {:#x} from TEMP:pifo (was {:#x}; its {} items new objects), at the entry point {:.3},{:.3},{:.3}",
            c.object.id.0,
            old.0,
            c.equipment.len() + c.inventory.len(),
            p[0],
            p[1],
            p[2]
        ));
        let controlled = self.controlled_npc_of_player();
        log.push(if controlled >= 0 {
            format!("{how}: CreateParty's [{controlled}] is the player {:#x}", c.object.id.0)
        } else {
            format!("{how}: is -1: the player {:#x} plays its own character", c.object.id.0)
        });
        let player = c.object.id;
        let mut creatures = vec![(c, controlled, vars)];
        let members: Vec<i32> = self.party.table.as_ref().map(|t| t.members.iter().map(|m| m.npc as i32).collect()).unwrap_or_default();
        for npc in members {
            let Some((mut m, vars)) = self.party.npc_saved.get(&npc).cloned() else {
                log.push(format!("{how}: the member NPC {npc} has no availnpc{npc} (UpdateMembers wrote none): not made"));
                continue;
            };
            let was = m.object.id.0;
            self.renew_ids(&mut m);
            let spot = self.create_party_spot(&m);
            m.object.set_position(spot.map(f32::to_bits), false);
            log.push(format!("{how}: CreateParty makes NPC {npc} from availnpc{npc} as {:#x} (was {was:#x}) at {:.3},{:.3},{:.3}", m.object.id.0, spot[0], spot[1], spot[2]));
            creatures.push((m, npc, vars));
        }
        for item in self.party.items.iter_mut() {
            renumber(item, &mut self.ids);
            // CreateParty adds each item to the party's repository and makes the player's creature its possessor
            // : the possessor the item had before the move is a creature of the module left.
            item.possessor = player;
        }
        log.push(format!("{how}: CreateParty's INVENTORY.res: {} party items made anew, possessed by the player {:#x}", self.party.items.len(), player.0));
        self.sync_effect_counter();
        for (i, (mut c, npc, vars)) in creatures.into_iter().enumerate() {
            self.apply_party_load_ai_default(&mut c, vars.as_ref(), npc);
            let id = c.object.id.0;
            // Only a member has a spot of CreateParty's; the player, first, is not made by it.
            if npc >= 0 && i > 0 {
                self.party.spawned_at.push((id, c.object.position()));
            }
            self.party.creatures.push(id);
            self.party.npcs.push(npc);
            self.register_creature(c, vars);
        }
        let items = self.party.items.clone();
        let mut note = |id: ObjectId, _: u8, tag: &[u8]| self.module.tags.add(tag, id.0);
        note_items(&mut note, &items);
    }

    /// The NPC number CreateParty gives the player's creature: the table's, the NPC
    /// whose creature the player plays (SwitchPlayerCharacter), or -1 when it plays its own character.
    pub(crate) fn controlled_npc_of_player(&self) -> i32 {
        self.party.table.as_ref().and_then(|t| i32::try_from(t.controlled_npc).ok()).filter(|n| (0..crate::party::NPCS).contains(n)).unwrap_or(-1)
    }

    /// An object out of the area and the server's lists (a party member leaving the module).
    pub(crate) fn leave_area(&mut self, id: u32) {
        if let Some(area) = self.area.as_mut() {
            area.objects.remove(&ObjectId(id));
            area.list.retain(|o| o.0 != id);
        }
        self.ai.remove(id);
        self.module.tags.remove(id);
        self.states.remove(&id);
        // Scrub departed party IDs from pending module events and remaining objects' transient
        // perception/trigger/trap lists so revisiting a stashed module never references stale IDs.
        self.events.events.retain(|e| e.object != id && e.caller != id);
        for st in self.states.values_mut() {
            st.inside.retain(|&o| o != id);
            st.trap_found_by.retain(|&o| o != id);
            st.perception.visible.retain(|p| p.id != id);
        }
    }

    /// The module's state as leaving it keeps it (what GAMEINPROGRESS holds).
    pub(crate) fn stash(&mut self) -> Stash {
        // The open windows' goes with the area's placeables (the items' bits are the items' local
        // booleans, which stay with the item's state).
        self.open_containers.clear();
        Stash {
            module: std::mem::take(&mut self.module),
            area: self.area.take(),
            area_header: std::mem::replace(&mut self.area_header, tsl_world::Area::new(INVALID_ID)),
            states: std::mem::take(&mut self.states),
            ids: self.ids,
            events: std::mem::take(&mut self.events),
            ai: std::mem::take(&mut self.ai),
            git_creatures: std::mem::take(&mut self.git_creatures),
            tokens: self.tokens.custom.iter().filter(|(n, _)| *n > 9).cloned().collect(),
            cameras: self.cutscene.cameras.clone(),
            area_map: self.area_map.take(),
        }
    }

    /// A module kept from an earlier visit, back.
    fn restore(&mut self, stash: Stash) {
        let name = std::mem::take(&mut self.module.name);
        self.module = stash.module;
        self.module.name = name;
        self.area = stash.area;
        self.area_header = stash.area_header;
        self.area_map = stash.area_map;
        // A module coming back from GAMEINPROGRESS is a new area object: its path points are read again.
        self.area_paths = None;
        self.states = stash.states;
        self.ids = stash.ids;
        self.events = stash.events;
        self.ai = stash.ai;
        self.git_creatures = stash.git_creatures;
        for (n, text) in &stash.tokens {
            self.tokens.set_custom(*n as i32, text);
        }
        self.cutscene.cameras = stash.cameras;
    }

    /// A module state from a save's archive.
    fn load_module_state(&mut self, state: &tsl_formats::save::ModuleState, primary: bool) -> Result<(), String> {
        let raw = |name: &str, restype: u16| -> Option<Vec<u8>> {
            let entry = state.erf.find(name, ResType(restype))?;
            state.erf.read(entry).ok().map(<[u8]>::to_vec)
        };
        let ifo_bytes = raw("module", 2014).ok_or("the module state has no module.ifo")?;
        let ifo = File::new(&ifo_bytes).ok_or("module.ifo isn't a GFF")?;
        self.ids = ObjectIds::from_ifo(&ifo, 0);
        self.read_ifo(&ifo, true);
        // CSWSModule's load of a saved game's IFO: the effect id counter is
        // Mod_Effect_NxtId, so effects made from here on (the loads' too) carry on the save's ids.
        if primary
            && let (1, next) = ifo.dword64(ifo.top_level().unwrap_or(0), b"Mod_Effect_NxtId", 0)
        {
            self.effect_counter = next;
            self.rules.effect_counter.store(next, std::sync::atomic::Ordering::Relaxed);
        }
        // The area's id from Mod_Area_list.
        let top = ifo.top_level().unwrap_or(0);
        let area_id = ifo
            .list(top, b"Mod_Area_list")
            .and_then(|l| ifo.list_element(&l, 0))
            .map(|e| ifo.dword(e, "ObjectId", INVALID).1)
            .unwrap_or(INVALID);
        if let Some(vars) = read_var_table(&ifo, top) {
            self.state_mut(MODULE_ID).locals = vars;
        }
        self.load_event_queue(&ifo, top);
        let area_name = self.module.entry_area.clone();
        let are = raw(&area_name, 2012).or_else(|| self.resman.read(&area_name, ResType(2012)).ok().flatten());
        let git = state.erf.entries.iter().find(|e| e.restype == ResType(2023)).and_then(|e| state.erf.read(e).ok().map(<[u8]>::to_vec));
        // : a saved state's area keeps its id.
        crate::lifecycle::load_area_step(self, &area_name, Some(area_id), are.as_deref(), git.as_deref())?;
        let _ = primary;
        Ok(())
    }

    /// A module from its templates: module.ifo, then the module object and the area (ids 0
    /// and 1), the area's .are and .git.
    fn load_module_templates(&mut self, _module: &str) -> Result<(), String> {
        let ifo_bytes = self.resman.read("module", ResType(2014)).map_err(|e| e.to_string())?.ok_or("no module.ifo")?;
        let ifo = File::new(&ifo_bytes).ok_or("module.ifo isn't a GFF")?;
        // CSWSModule's constructor (Server::new) took the module's id from a fresh object
        // array's counters; makes the area with the next.
        let module_id = self.module.id;
        self.read_ifo(&ifo, false);
        self.module.id = module_id;
        let area_name = self.module.entry_area.clone();
        let are = self.resman.read(&area_name, ResType(2012)).map_err(|e| e.to_string())?;
        let git = self.resman.read(&area_name, ResType(2023)).map_err(|e| e.to_string())?;
        crate::lifecycle::load_area_step(self, &area_name, None, are.as_deref(), git.as_deref())
    }

    fn read_ifo(&mut self, ifo: &File, saved: bool) {
        let top = ifo.top_level().unwrap_or(0);
        self.module.id = MODULE_ID;
        self.module.tag = ifo.text(top, "Mod_Tag", b"").1;
        for (label, slot) in MODULE_SCRIPTS {
            self.module.scripts[slot] = resref_text(&ifo.resref(top, label.as_bytes(), [0; 16]).1);
        }
        self.module.entry_area = String::from_utf8_lossy(&resref_text(&ifo.resref(top, b"Mod_Entry_Area", [0; 16]).1)).to_ascii_lowercase();
        let f = |label: &str| f32::from_bits(ifo.float(top, label, 0).1);
        self.module.entry_position = [f("Mod_Entry_X"), f("Mod_Entry_Y"), f("Mod_Entry_Z")];
        self.module.entry_direction = [f("Mod_Entry_Dir_X"), f("Mod_Entry_Dir_Y")];
        if !self.classic_vanilla_only
            && let Some((pos, dir)) = crate::phase_d::swoop_paddock_entry(&self.module.entry_area)
        {
            self.module.entry_position = pos;
            self.module.entry_direction = dir;
        }
        let start = Start::from_ifo(ifo, top);
        start.apply(&mut self.clock);
        if !saved {
            // Not a save: the timer runs from the start (no pause recorded).
            self.clock.paused_day = 0;
            self.clock.paused_time = 0;
        }
        self.module.start = start;
        self.module.time_of_day = start.time_of_day_state();
        self.module.last_heartbeat = self.clock.world_time().unwrap_or((0, 0));
        // LoadModuleStart: a saved game's Module.ifo (Mod_IsSaveGame) gives its custom tokens
        // back (CTlkTable::SetCustomToken for each of Mod_Tokens).
        if ifo.byte(top, "Mod_IsSaveGame", 0).1 != 0
            && let Some(list) = ifo.list(top, b"Mod_Tokens")
        {
            for e in (0..ifo.list_count(&list)).filter_map(|i| ifo.list_element(&list, i)) {
                let number = ifo.dword(e, "Mod_TokensNumber", 0).1;
                let text = ifo.text(e, "Mod_TokensValue", b"").1;
                self.tokens.set_custom(number as i32, &text);
            }
        }
    }

    /// The area: its header from the .are, its .git's objects loaded by tsl-world (saved ones
    /// keep their ids and states) and placed by tsl-sim; each object's var table and tag.
    pub(crate) fn load_area(&mut self, name: &str, id: ObjectId, are: Option<&[u8]>, git: Option<&[u8]>, from_save: bool) -> Result<(), String> {
        let talk = self.talk_table();
        let talk_ref: &dyn tsl_world::loc::Talk = match &talk {
            Some(t) => &**t,
            None => &NoTalk,
        };
        let mut header = tsl_world::Area::new(id);
        if let Some(are) = are.and_then(File::new) {
            let top = are.top_level().unwrap_or(0);
            header.load_header(&are, top, talk_ref);
        }
        // Swoop track modules (`211tel`, `371nar`, `510ond`) open as walkable on-foot Alien Swoop
        // Paddocks so the party can browse alien merchants, tune the Ebon Hawk's bike with each
        // planet's unique mechanic, and launch the upgraded 3D Podracer-style 1-lap timed race.
        if !self.classic_vanilla_only && crate::phase_d::is_swoop_track_module(name) {
            header.has_mini_game = 0;
        }
        let now = self.clock.world_time().unwrap_or((0, 0));
        self.state_mut(id.0).last_heartbeat = now;
        self.area_header = header;
        // CClientExoAppInternal::MainLoop, in the frame after a module has loaded: an area with a minigame
        // (CSWCModule::GetMiniGame, the area's MiniGame struct) gets SetInputClass(1, 1), any other SetInputClass(0, 1). Whether that
        // frame comes before the module's OnEnter script was not read in the engine; the class is set here before the scripts run, and
        // 107PER's a_106per_cut (OnEnter) calls SetInputClass(0) at once in its second branch (FINISHED 1), which fits the class
        // being 1 by then.
        self.cutscene.set_input_class(if self.area_header.has_mini_game != 0 { 1 } else { 0 });
        let mut walkmesh = load_walkmesh(&self.resman, name)?;
        if !self.classic_vanilla_only {
            if name.eq_ignore_ascii_case("207tel") {
                crate::phase_a::append_telos_ring_walkmesh(&mut walkmesh);
            }
            if name.eq_ignore_ascii_case("202tel") {
                crate::telos_tsf_dispatch::append_tsf_back_offices_walkmesh(&mut walkmesh);
            }
            if name.eq_ignore_ascii_case("201tel") || name.eq_ignore_ascii_case("202tel") {
                crate::citadel_hangar_shop::append_vehicle_yard_walkmesh(&mut walkmesh);
                crate::citadel_offgrid_rooms::append_offgrid_rooms_walkmesh(&mut walkmesh);
            }
            if name.eq_ignore_ascii_case("003ebo") {
                crate::telos_ambush::append_exchange_cargo_walkmesh(&mut walkmesh);
            }
            crate::phase_d::append_swoop_paddock_walkmesh(name, &mut walkmesh);
        }
        let mut area = Area::new(tsl_world::Area::new(id), walkmesh);
        self.area_map = None;
        if let Some(git) = git.and_then(File::new) {
            // Sync G_PC_LEVEL into rules before loading area creatures so scaled NPCs compute
            // full initial current_hp in ReadStatsFromGff instead of stalling at 1 HP (injured pose).
            self.rules.pc_level = globals::find(&self.globals, b"G_PC_LEVEL")
                .map(|_| globals::get_value_number(&self.globals, b"G_PC_LEVEL").1)
                .filter(|&v| v > 0)
                .map(i32::from);
            self.sync_effect_counter();
            let mut loaded: Git = tsl_world::Area::new(id).load_git(&git, from_save, &mut self.ids, &self.resman, talk_ref, &self.rules);
            if !self.classic_vanilla_only && name.eq_ignore_ascii_case("207tel") {
                crate::phase_a::ensure_telos_ring_door_in_git(&mut loaded, &mut self.ids);
            }
            self.sync_effect_counter();
            self.cutscene.cameras = placeable_cameras(&git);
            if from_save {
                self.area_map = tsl_world::save::git::load_map(&git, git.top_level().unwrap_or(0));
            }
            let (vars, actions) = if from_save { (git_var_tables(&git), git_action_lists(&git)) } else { (HashMap::new(), HashMap::new()) };
            self.register_git(&loaded, &vars, &actions);
            if from_save {
                crate::perception::load_modes(self, &git);
            }
            if from_save && crate::perception::RESTORE_SAVED_LISTS {
                crate::perception::load_saved_lists(self, &git);
            }
            let files = |n: &str, t: ResType| self.resman.read(n, t).ok().flatten();
            for d in area.place(&mut loaded, &self.rules, &files) {
                self.warnings.push(format!("{:#x}: not placed ({})", d.id.0, d.what));
            }
            if !self.classic_vanilla_only && name.eq_ignore_ascii_case("207tel") {
                crate::phase_a::normalize_telos_ring_door_walkmeshes(&mut area);
            }
        }
        // Every object's area is this one.
        for thing in area.objects.values_mut() {
            thing.object_mut().area = id;
        }
        // In `104per` (Harbinger docking cutscene), `104Kreia` ("He has come.") and placed camera
        // 12 are stranded in the Administration Level comm room instead of the Peragus Medbay
        // Morgue room (`104PERd`, already present in `104per.lyt` at ~(7.50, 40.09, 9.10)). Move
        // Kreia and camera 12 into the Medbay Morgue facing north into the enclosed cold-storage
        // bay whenever both were loaded in the Administration Level.
        if name.eq_ignore_ascii_case("104per") {
            let kreia_id = area.objects.iter().find_map(|(&oid, t)| {
                let Thing::Creature(c) = t else { return None };
                if !c.data.object.tag.eq_ignore_ascii_case(b"104Kreia") {
                    return None;
                }
                let p = c.data.object.position();
                (p[1] < -100.0 && p[2] > 200.0).then_some(oid)
            });
            let cam12_in_admin = self
                .cutscene
                .cameras
                .iter()
                .any(|c| c.id == 12 && c.position[1] < -100.0 && c.position[2] > 200.0);
            if let Some(kid) = kreia_id
                && cam12_in_admin
            {
                let floor_z = tsl_walkmesh::compute_height(&area.walkmesh, [7.55, 39.20, 9.5], true, None)
                    .map_or(9.10455, |(z, _)| z);
                area.set_position(kid, [7.55f32, 39.20, floor_z].map(f32::to_bits), true);
                if let Some(Thing::Creature(c)) = area.objects.get_mut(&kid) {
                    c.data.object.set_orientation([0.45f32, -0.893, 0.0].map(f32::to_bits));
                    // 104PERd (Medbay Morgue) is ~300m from the exterior hull spacewalk; mark
                    // 104Kreia ForceAlwaysUpdate so the render client always receives her 'A'/'P'
                    // records before CAM 12 cuts to the Morgue during 104kreia.dlg.
                    c.data.force_always_update = 1;
                }
                if let Some(cam) = self.cutscene.cameras.iter_mut().find(|c| c.id == 12) {
                    cam.position = [8.15, 37.35, floor_z];
                    cam.height = 1.56;
                    cam.pitch = 90.0;
                    cam.orientation = [0.98773, 0.0, 0.0, 0.15616];
                    cam.fov = 50.0;
                }
            }
        }
        // CSWSPlaceable (a creature has its inventory open) is the placeable's own, cleared
        // by its constructor and written by no saver: a new area's placeables have none
        // open, whatever the last area's had.
        self.open_containers.clear();
        self.area = Some(area);
        // A new area object (CSWSArea's constructor): LoadPathPoints reads its own .pth when it loads.
        self.area_paths = None;
        Ok(())
    }

    /// The tag table and script state of what a GIT loaded, in its load order: each kept
    /// object's tag goes into the module's table (each loader's AddObjectToLookupTable, an
    /// inventory's items as they load), its var table and saved action queue into its state.
    fn register_git(&mut self, git: &Git, vars: &HashMap<u32, locals::Image>, actions: &HashMap<u32, Vec<crate::actions::Node>>) {
        let mut tagged: HashMap<u32, (u8, Vec<u8>)> = HashMap::new();
        let mut note = |id: ObjectId, k: u8, tag: &[u8]| {
            tagged.insert(id.0, (k, tag.to_vec()));
        };
        for c in &git.creatures {
            note(c.object.id, kind::CREATURE, &c.object.tag);
            for (_, item) in &c.equipment {
                note_items(&mut note, std::slice::from_ref(item));
            }
            note_items(&mut note, &c.inventory);
        }
        for o in &git.items {
            note_items(&mut note, std::slice::from_ref(o));
        }
        for o in &git.doors {
            note(o.object.id, kind::DOOR, &o.object.tag);
        }
        for o in &git.triggers {
            note(o.object.id, kind::TRIGGER, &o.object.tag);
        }
        for o in &git.encounters {
            note(o.object.id, kind::ENCOUNTER, &o.object.tag);
        }
        for o in &git.waypoints {
            note(o.object.id, kind::WAYPOINT, &o.object.tag);
        }
        for o in &git.sounds {
            note(o.object.id, kind::SOUND, &o.object.tag);
        }
        for o in &git.placeables {
            note(o.object.id, kind::PLACEABLE, &o.object.tag);
            note_items(&mut note, &o.inventory);
        }
        // CSWSPlaceable's constructor: AddObject(0).
        for o in &git.placeables {
            self.ai.add(o.object.id.0, 0);
        }
        // CSWSDoor's and CSWSTrigger's constructors: AddObject(0) too, so their
        // AIUpdate (heartbeat, RunActions: object_life.rs) runs each frame. Without it a trigger's
        // queued action never ran: tr_target's ActionStartConversation in 001EBO (assigned to the
        // trigger) left the GUI's dialog state at 1 and every later conversation was refused (the
        // user's report 15b). In the constructors' order among themselves; the game's whole order
        // interleaves every kind by LoadGIT's lists (`git.constructed`), not kept here.
        for c in git.constructed.iter().filter(|c| c.kept && matches!(c.kind, tsl_world::git::Kind::Door | tsl_world::git::Kind::Trigger)) {
            self.ai.add(c.id.0, 0);
        }
        for o in &git.stores {
            note(o.object.id, kind::STORE, &o.object.tag);
            note_items(&mut note, &o.inventory);
        }
        for o in &git.area_effects {
            note(o.object.id, kind::AREA_OF_EFFECT, &o.object.tag);
            // CSWSAreaOfEffectObject's constructor: AddObject(0).
            self.ai.add(o.object.id.0, 0);
        }
        // In constructor order (each loader adds its object to the tag table as it loads).
        for c in git.constructed.iter().filter(|c| c.kept) {
            if let Some((k, tag)) = tagged.get(&c.id.0) {
                self.module.tags.add(tag, c.id.0);
                self.made.push((*k, c.id.0));
                let state = self.state_mut(c.id.0);
                if let Some(v) = vars.get(&c.id.0) {
                    state.locals = *v;
                }
                if let Some(nodes) = actions.get(&c.id.0) {
                    state.actions.nodes = nodes.iter().cloned().collect();
                }
            }
        }
        for c in &git.creatures {
            self.git_creatures.push(c.object.id.0);
            let already_spawned = c.creation_script_fired != 0 || c.pc_level_at_spawn != 0;
            let state = self.state_mut(c.object.id.0);
            state.spawned = already_spawned;
            state.commandable = c.commandable != 0;
            state.listening = c.listening != 0;
            for (n, pattern) in &c.expressions {
                crate::listen::set_pattern(&mut state.listen_patterns, pattern, *n);
            }
            state.destroyable = (c.is_destroyable as i32, c.is_raiseable as i32, c.dead_selectable as i32);
            self.ai.add(c.object.id.0, 0);
            // Heal legacy saves where OnSpawn ran (writing PCLevelAtSpawn) before CreatnScrptFird was persisted.
            if already_spawned
                && c.creation_script_fired == 0
                && let Some(area) = self.area.as_mut()
                && let Some(Thing::Creature(cr)) = area.objects.get_mut(&c.object.id)
            {
                cr.data.creation_script_fired = 1;
            }
        }
    }

    /// The player and the party members a save's records hold, made as the game makes them
    /// (the player from Mod_PlayerList, then each member from availnpcN.utc, then the party's
    /// items), each added to the area where its record stands.
    ///
    /// Entering another module (`new_ids`), they are made anew: the player takes the next
    /// player character id, and every one of them and their items new object ids.
    fn load_party(&mut self, save: &Save, state: &tsl_formats::save::ModuleState, new_ids: bool, keep_pc: Option<u32>) -> Result<(), String> {
        let ifo_bytes = state.erf.find("module", ResType(2014)).and_then(|e| state.erf.read(e).ok().map(<[u8]>::to_vec));
        self.load_party_from_ifo(save, ifo_bytes.as_deref(), new_ids, keep_pc, !new_ids)
    }

    fn load_party_from_ifo(&mut self, save: &Save, ifo_bytes: Option<&[u8]>, new_ids: bool, keep_pc: Option<u32>, load_inventory: bool) -> Result<(), String> {
        let mut creatures = Vec::new();
        // The loads' rules see the party table's NPC played in the player's place (a
        // player character's maximum points follow its level-up records only without one) and
        // the effect id counter the simulation has reached.
        self.rules.played_npc = self.party.table.as_ref().or(save.party.as_ref()).and_then(|t| i32::try_from(t.controlled_npc).ok()).unwrap_or(-1);
        self.sync_effect_counter();
        let talk = self.talk_table();
        let talk_ref: &dyn tsl_world::loc::Talk = match &talk {
            Some(t) => &**t,
            None => &NoTalk,
        };
        if let Some(ifo) = ifo_bytes.and_then(File::new) {
            let top = ifo.top_level().unwrap_or(0);
            if let Some(list) = ifo.list(top, b"Mod_PlayerList")
                && let Some(pc) = ifo.list_element(&list, 0)
            {
                // A new player id: its saved one isn't taken (the load runs on a copy of the
                // counters).
                let mut scratch = self.ids;
                let ids = if new_ids { &mut scratch } else { &mut self.ids };
                // CSWSPlayer::LoadCharacterFromIFO's load (the player's creature from the start:
                // its effects' handlers see it as the player's), LoadCreature's where its stats
                // fail.
                let (mut c, _made) = match tsl_world::git::load_character_from_ifo(&ifo, pc, ids, &self.resman, talk_ref, &self.rules) {
                    Some(loaded) => loaded,
                    None => tsl_world::git::load_saved_creature(&ifo, pc, ids, &self.resman, talk_ref, &self.rules),
                };
                if new_ids {
                    let old = c.object.id;
                    c.object.id = match keep_pc {
                        Some(id) => ObjectId(id),
                        None => self.ids.allocate(true),
                    };
                    renumber_items(&mut c, &mut self.ids, old);
                }
                if self.load != LoadKind::Save {
                    // A new module: the player starts at its entry point.
                    let p = self.module.entry_position;
                    c.object.set_position(p.map(f32::to_bits), false);
                    let [x, y] = self.module.entry_direction;
                    c.object.set_orientation([x, y, 0.0].map(f32::to_bits));
                }
                let vars = read_var_table(&ifo, pc);
                if crate::perception::RESTORE_SAVED_LISTS {
                    crate::perception::load_saved_list(self, c.object.id.0, &ifo, pc);
                }
                let controlled = if (0..crate::party::NPCS).contains(&self.rules.played_npc) { self.rules.played_npc } else { -1 };
                creatures.push((c, true, controlled, vars));
            }
        }
        // The members the party table holds now (a script may have changed them since the
        // save), in its order.
        let members: Vec<tsl_formats::save::party::Member> =
            self.party.table.as_ref().or(save.party.as_ref()).map(|t| t.members.clone()).unwrap_or_default();
        if let (Some(_), Some(game)) = (&save.party, &save.game) {
            for member in &members {
                // A file the game wrote since the save (UpdateMembers, a script's AddAvailableNPC).
                if let Some((mut c, vars)) = self.party.npc_saved.get(&(member.npc as i32)).cloned() {
                    self.renew_ids(&mut c);
                    if self.load != LoadKind::Save {
                        let spot = self.create_party_spot(&c);
                        c.object.set_position(spot.map(f32::to_bits), false);
                    }
                    creatures.push((c, false, member.npc as i32, vars));
                    continue;
                }
                let name = format!("availnpc{}", member.npc);
                let Some(entry) = game.archive.find(&name, ResType(2027)) else { continue };
                let utc = game.archive.read(entry).map_err(|e| e.to_string())?;
                if let Some(f) = File::new(&utc) {
                    let (mut c, vars) = self.npc_creature(&f);
                    if self.load != LoadKind::Save {
                        let spot = self.create_party_spot(&c);
                        c.object.set_position(spot.map(f32::to_bits), false);
                    }
                    creatures.push((c, false, member.npc as i32, vars));
                }
            }
            // The party's items: from the save's inventory.res when the save loads; entering
            // another module the party brings its inventory as it is now (UpdateInventory writes
            // it on leaving), made anew from it by CreateParty - new ids in list order after the
            // members' (the recordings' ids show it in 101PER: 0x1bd on; a_hatchopen there
            // destroys all 317 items, so no later module of the tours has any).
            if load_inventory {
                if let Some(entry) = game.archive.find("inventory", ResType(0))
                    && let Ok(bytes) = game.archive.read(entry)
                    && let Some(f) = File::new(&bytes)
                {
                    let mut loaded = load_item_list(&f, &mut self.ids, talk_ref, &self.rules);
                    coalesce_party_items(&mut loaded, &self.rules);
                    if new_ids {
                        let player = creatures.iter().find(|c| c.1).map(|c| c.0.object.id);
                        for item in loaded.iter_mut() {
                            if let Some(player) = player {
                                item.possessor = player;
                            }
                        }
                    }
                    self.party.items = loaded;
                }
            } else if new_ids {
                let player = creatures.iter().find(|c| c.1).map(|c| c.0.object.id);
                for item in self.party.items.iter_mut() {
                    renumber(item, &mut self.ids);
                    // CreateParty's : the player's creature possesses what it adds to the party's repository.
                    if let Some(player) = player {
                        item.possessor = player;
                    }
                }
            }
        }
        self.sync_effect_counter();
        for (mut c, is_player, npc, vars) in creatures {
            self.apply_party_load_ai_default(&mut c, vars.as_ref(), npc);
            let id = c.object.id.0;
            // Only a member has a spot of CreateParty's, the player not.
            if npc >= 0 && !is_player && self.load != LoadKind::Save {
                self.party.spawned_at.push((id, c.object.position()));
            }
            self.party.creatures.push(id);
            self.party.npcs.push(npc);
            self.register_creature(c, vars);
        }
        let items = self.party.items.clone();
        let mut note = |id: ObjectId, _: u8, tag: &[u8]| self.module.tags.add(tag, id.0);
        note_items(&mut note, &items);
        Ok(())
    }

    /// Entry #132 / #155: applies default `Jedi Support` (`13` / `0x0d`) AI to newly created,
    /// loaded, or carried party members (Kreia, Consular-trained Disciple/Mikal, and Force-caster
    /// Exile PCs) when `ai_state` is unconfigured (`0`) or un-overridden auto-default Aggressive
    /// (`9`), strictly honoring explicit overrides (`LOCAL_BOOL_AI_STYLE_OVERRIDE = 159`) and
    /// `classic_vanilla_only`.
    pub(crate) fn apply_party_load_ai_default(
        &self,
        c: &mut tsl_world::Creature,
        vars: Option<&locals::Image>,
        npc: i32,
    ) -> bool {
        let pr_und = crate::party_world::undivided_prestige_global(self);
        let npc_slot = (npc >= 0).then_some(npc);
        crate::party_world::apply_default_jedi_support_ai_to_creature(
            c,
            vars,
            npc_slot,
            pr_und,
            self.classic_vanilla_only,
        )
    }

    /// The creature an availnpcN.utc holds, made anew as the game makes a party member: it
    /// takes the next id, then its items (its equipment, then its items, in load order), as the
    /// game's ids show. The load runs on a copy of the counters so the items' saved ids don't
    /// push them. With the variables the file holds.
    pub(crate) fn talk_table(&mut self) -> Option<std::rc::Rc<tsl_world::talk::TalkTable>> {
        if self.dialogue.talk.is_none() {
            let bytes = std::fs::read(self.game.join("dialog.tlk")).ok()?;
            self.dialogue.talk = Some(std::rc::Rc::new(tsl_world::talk::TalkTable::new(bytes, None)));
        }
        self.dialogue.talk.clone()
    }

    pub(crate) fn npc_creature(&mut self, f: &File) -> (tsl_world::Creature, Option<locals::Image>) {
        let talk = self.talk_table();
        let talk_ref: &dyn tsl_world::loc::Talk = match &talk {
            Some(t) => &**t,
            None => &NoTalk,
        };
        let mut scratch = self.ids;
        let (mut c, _made) = tsl_world::git::load_saved_creature(f, 0, &mut scratch, &self.resman, talk_ref, &self.rules);
        let old = c.object.id;
        c.object.id = self.ids.allocate(false);
        renumber_items(&mut c, &mut self.ids, old);
        let vars = read_var_table(f, 0);
        if crate::perception::RESTORE_SAVED_LISTS {
            crate::perception::load_saved_list(self, c.object.id.0, f, 0);
        }
        (c, vars)
    }

    /// The effect id counter the world's loads take ids from (the rules') and the simulation's own,
    /// both at the higher: an effect made at a load and one a script makes never share an id.
    pub(crate) fn sync_effect_counter(&mut self) {
        let loads = self.rules.effect_counter.load(std::sync::atomic::Ordering::Relaxed);
        let n = loads.max(self.effect_counter);
        self.effect_counter = n;
        self.rules.effect_counter.store(n, std::sync::atomic::Ordering::Relaxed);
    }

    /// A creature written to a file and loaded again, as `npc_creature` makes one from
    /// availnpcN.utc: it takes the next id, then its items' (equipment first, then the items).
    pub(crate) fn renew_ids(&mut self, c: &mut tsl_world::Creature) {
        let old = c.object.id;
        c.object.id = self.ids.allocate(false);
        renumber_items(c, &mut self.ids, old);
    }

    /// Where CreateParty's puts a member into the new area: its
    /// own position (from the module it left), moved by CSWSArea::ComputeSafeLocation within
    /// 20 m (with the line test) when GetRoom finds a room there; the origin when none does (the
    /// result starts at zero), until PositionParty moves it.
    pub(crate) fn create_party_spot(&self, c: &tsl_world::Creature) -> [f32; 3] {
        let from = c.object.position();
        let Some(area) = self.area.as_ref() else { return [0.0; 3] };
        let in_room = tsl_walkmesh::compute_height(&area.walkmesh, from, true, None).is_ok_and(|(_, found)| found.room.is_some());
        if !in_room {
            return [0.0; 3];
        }
        let walker = crate::place::walker(c, &self.rules);
        match area.compute_safe_location(from, tsl_party::members::SPAWN_SAFE_RADIUS, &walker, true) {
            Ok(Some(at)) => at,
            _ => from,
        }
    }

    /// A creature's items made anew after it (a template loaded into a creature that has its id
    /// already: LoadFromTemplate's items take the next ids, its equipment first).
    pub(crate) fn renew_item_ids(&mut self, c: &mut tsl_world::Creature) {
        for (_, item) in c.equipment.iter_mut() {
            renumber(item, &mut self.ids);
        }
        for item in c.inventory.iter_mut() {
            renumber(item, &mut self.ids);
        }
    }

    /// A creature made by the load joins the module: its and its items' tags, a state that
    /// spawns it at its first update, the constructor's AddObject(0) and the area's list.
    pub fn register_creature(&mut self, mut c: tsl_world::Creature, vars: Option<locals::Image>) {
        let id = c.object.id.0;
        let mut note = |id: ObjectId, _: u8, tag: &[u8]| self.module.tags.add(tag, id.0);
        note(c.object.id, kind::CREATURE, &c.object.tag);
        for (_, item) in &c.equipment {
            note_items(&mut note, std::slice::from_ref(item));
        }
        note_items(&mut note, &c.inventory);
        let will_not_render = c.will_not_render != 0;
        let stealth_mode = c.stealth_mode;
        if stealth_mode != 0 {
            c.set_field(tsl_world::creature_new::STEALTH_MODE, 1, u32::from(stealth_mode));
            let act = tsl_combat::cast::field::ACTIVITY_1120;
            let cur = c.field(act.0, act.1);
            c.set_field(act.0, act.1, cur | 1);
        }
        let state = self.state_mut(id);
        // New objects to the module: their OnSpawn runs at their first update.
        state.spawned = false;
        state.commandable = c.commandable != 0;
        if stealth_mode != 0 {
            state.perception.stealth_mode = stealth_mode;
            state.perception.rolled_at = (0, 0);
        }
        // LoadCreature's Listening and listen patterns (ExpressionList).
        state.listening = c.listening != 0;
        for (n, pattern) in &c.expressions {
            crate::listen::set_pattern(&mut state.listen_patterns, pattern, *n);
        }
        if let Some(v) = vars {
            state.locals = v;
        }
        if will_not_render {
            self.presentation.hidden.insert(id);
        }
        self.made.push((kind::CREATURE, id));
        // The constructor's AddObject(0). (PostProcess's level 4 for a creature whose stats
        // say IsPC isn't seen in the recordings: the player is updated in the area's order
        // with the others at its first update.)
        self.ai.add(id, 0);
        if let Some(area) = self.area.as_mut() {
            c.object.area = area.header.id;
            let pathfind = crate::place::walker(&c, &self.rules);
            area.objects.insert(c.object.id, Thing::Creature(Box::new(crate::area::Creature { data: c, pathfind })));
            area.add_to_list(ObjectId(id));
        }
    }

    /// A saved GLOBALVARS.res read into the table as the game's load does (
    /// ReadTableWithCatalogue for a file with the Cat lists, which clears the values and sets
    /// each saved name's, adding the names the catalogue lacks). What the standalone flow couldn't follow
    /// (a name its type had no room for, a list past a local buffer) is noted in `warnings`.
    pub fn load_globals(&mut self, bytes: &[u8]) {
        match tsl_world::save::globals::load(&mut self.globals, bytes) {
            Some(report) => {
                if let Some(why) = report.why() {
                    self.warnings.push(format!("GLOBALVARS.res: {why} ({report:?})"));
                }
            }
            None => self.warnings.push("GLOBALVARS.res isn't a GFF".to_string()),
        }
    }

    /// CServerAIMaster::LoadEventQueue: module.ifo's EventQueue. Timed events
    /// (scripts stored with their code) are kept; others are noted and dropped.
    fn load_event_queue(&mut self, ifo: &File, top: u32) {
        let Some(list) = ifo.list(top, b"EventQueue") else { return };
        for i in 0..ifo.list_count(&list) {
            let Some(e) = ifo.list_element(&list, i) else { continue };
            let day = ifo.dword(e, "Day", 0).1;
            let time = ifo.dword(e, "Time", 0).1;
            let object = ifo.dword(e, "ObjectId", INVALID).1;
            let caller = ifo.dword(e, "CallerId", INVALID).1;
            let kind = ifo.dword(e, "EventId", 0).1;
            let data = match (kind, ifo.struct_from_struct(e, b"EventData")) {
                (crate::events::kind::TIMED_EVENT, Some(d)) => match load_situation(ifo, d) {
                    Some(s) => Data::Situation(Box::new(s)),
                    None => {
                        self.warnings.push(format!("saved event {i}: a script situation that isn't modelled"));
                        continue;
                    }
                },
                _ => {
                    self.warnings.push(format!("saved event {i}: type {kind} isn't modelled"));
                    continue;
                }
            };
            self.events.add_absolute(&self.clock, Event { day, time, caller, object, kind, data });
        }
    }

    pub fn state_mut(&mut self, id: u32) -> &mut State {
        self.states.entry(id).or_default()
    }

    pub fn state(&self, id: u32) -> Option<&State> {
        self.states.get(&id)
    }

    /// The area's id.
    pub fn area_id(&self) -> u32 {
        self.area_header.id.0
    }
}

/// An item made anew: a new id for it, then for its contents.
fn renumber(item: &mut Item, ids: &mut ObjectIds) {
    renumber_noting(item, ids, &mut Vec::new());
}

/// `renumber`, noting each (old id, new id).
fn renumber_noting(item: &mut Item, ids: &mut ObjectIds, map: &mut Vec<(u32, u32)>) {
    let old = item.object.id.0;
    item.object.id = ids.allocate(false);
    map.push((old, item.object.id.0));
    for inner in item.contents.iter_mut() {
        renumber_noting(inner, ids, map);
    }
}

/// A creature loaded with the ids it was saved with, given new ones (its own, `old` before, set
/// by the caller): its items take theirs in load order (the equipment, then the items, each
/// container's contents after it), and the effects the load made with the old ids follow - the
/// equipped items' properties' effects (their creator, linked effects too), the ones it made
/// itself: the game's load makes them with the ids the creature and items take, so
/// RemoveItemProperties' handlers and creator sweep find them again.
fn renumber_items(c: &mut tsl_world::Creature, ids: &mut ObjectIds, old: ObjectId) {
    let mut map = Vec::new();
    if old != c.object.id {
        map.push((old.0, c.object.id.0));
    }
    for (_, item) in c.equipment.iter_mut() {
        renumber_noting(item, ids, &mut map);
    }
    for item in c.inventory.iter_mut() {
        renumber_noting(item, ids, &mut map);
    }
    fn follow(e: &mut tsl_rules::game_effect::GameEffect, map: &[(u32, u32)]) {
        if let Some(&(_, new)) = map.iter().find(|(old, _)| *old == e.creator) {
            e.creator = new;
        }
        for link in e.links.iter_mut().flatten() {
            follow(link, map);
        }
    }
    for e in c.effects.iter_mut() {
        follow(&mut e.data, &map);
    }
}

/// An item list's items and their contents.
fn note_items(note: &mut impl FnMut(ObjectId, u8, &[u8]), items: &[Item]) {
    for item in items {
        note(item.object.id, kind::ITEM, &item.object.tag);
        note_items(note, &item.contents);
    }
}

/// inventory.res's ItemList, each item made as an inventory's are (a new id, LoadItem).
fn load_item_list(f: &File, ids: &mut ObjectIds, talk: &dyn tsl_world::loc::Talk, rules: &TableSet) -> Vec<Item> {
    let mut out = Vec::new();
    let top = f.top_level().unwrap_or(0);
    let Some(list) = f.list(top, b"ItemList") else { return out };
    for i in 0..f.list_count(&list) {
        let Some(e) = f.list_element(&list, i) else { continue };
        let id = ids.allocate(false);
        let mut item = Item::new(id);
        item.load_data(f, e, talk, rules);
        out.push(item);
    }
    out
}

/// Coalesces identical stackable items in a loaded party inventory up to each base item's
/// `stacking` limit so saves with split stacks (e.g. computer spikes, parts, repair kits,
/// medpacs, grenades) merge back into consolidated stacks and `GetItemPossessedBy` sees the
/// full combined count.
pub(crate) fn coalesce_party_items(items: &mut Vec<Item>, rules: &dyn tsl_world::rules::Rules) {
    let mut merged: Vec<Item> = Vec::with_capacity(items.len());
    for mut item in items.drain(..) {
        let stackable = rules.base_item(item.base_item).is_some_and(|b| b.stacking > 1);
        let mut absorbed = false;
        if stackable {
            for existing in &mut merged {
                if existing.merge(&mut item, rules) == Some(true) {
                    absorbed = true;
                    break;
                }
            }
        }
        if !absorbed {
            merged.push(item);
        }
    }
    *items = merged;
}

/// A saved script situation (CVirtualMachine::LoadScriptSituation): the code, where to resume,
/// and the saved stack slots & base pointer.
fn load_situation(r: &dyn Reader, s: u32) -> Option<Situation> {
    // CodeSize and InstructionPtr are INTs (a DWORD read of them fails).
    let code = r.void(s, b"Code", r.int(s, "CodeSize", 0).1).1;
    let resume = r.int(s, "InstructionPtr", 0).1 as usize;
    let name = String::from_utf8_lossy(&r.text(s, "Name", b"").1).to_ascii_lowercase();
    let stack_struct = r.struct_from_struct(s, b"Stack")?;
    let total = r.int(stack_struct, "TotalSize", 0).1;
    let stack_size = r.int(s, "StackSize", 0).1;
    let mut stack = Vec::new();
    let bp = r.int(stack_struct, "BasePointer", 0).1.max(0) as usize;
    if total > 0 || stack_size > 0 {
        let list = r.list(stack_struct, b"Stack")?;
        let count = r.list_count(&list);
        stack.reserve(count as usize);
        for i in 0..count {
            let elem = r.list_element(&list, i)?;
            let ty = r.byte(elem, "Type", 0).1;
            let val = match ty {
                3 => tsl_nwscript::vm::Value::Int(r.int(elem, "Value", 0).1 as i32),
                4 => tsl_nwscript::vm::Value::Float(f32::from_bits(r.float(elem, "Value", 0).1)),
                5 => tsl_nwscript::vm::Value::String(String::from_utf8_lossy(&r.text(elem, "Value", b"").1).into_owned()),
                6 => tsl_nwscript::vm::Value::Object(r.dword(elem, "Value", INVALID).1),
                _ => return None,
            };
            stack.push(val);
        }
    }
    let bp = bp.min(stack.len());
    Some(Situation {
        script: name,
        action: tsl_nwscript::vm::StoredAction { resume_at: resume + tsl_nwscript::ncs::CODE_START, stack, bp },
        code: Some(code),
    })
}

/// The area's walkmesh: one room per layout room, from its .wok, with surfacemat.2da's masks.
pub fn load_walkmesh(resman: &ResMan, area: &str) -> Result<tsl_walkmesh::Area, String> {
    let lyt = resman.read(area, ResType(3000)).map_err(|e| e.to_string())?.ok_or(format!("no {area}.lyt"))?;
    let layout = tsl_formats::lyt::Layout::parse(&lyt).map_err(|e| e.to_string())?;
    let surface = resman.read("surfacemat", ResType(2017)).map_err(|e| e.to_string())?.ok_or("no surfacemat.2da")?;
    let table = tsl_formats::twoda::TwoDA::parse(&surface).map_err(|e| e.to_string())?;
    let materials = tsl_walkmesh::SurfaceMaterials::from_2da(&table);
    tsl_walkmesh::Area::new(&layout, materials, |room| resman.read(room.as_str(), ResType(2016))?.map(|d| tsl_formats::bwm::Walkmesh::parse(&d)).transpose())
        .map_err(|e| e.to_string())
}

const INVALID_ID: ObjectId = ObjectId(INVALID);

#[cfg(test)]
mod stacking_tests {
    use super::*;
    use tsl_world::item::BaseItem;
    use tsl_world::loc::Loc;
    use tsl_world::rules::{NoRules, Rules, Table};

    struct SpikeRules;
    impl Rules for SpikeRules {
        fn string(&self, t: Table, r: i32, c: &str) -> Option<(Vec<u8>, bool)> {
            NoRules.string(t, r, c)
        }
        fn int(&self, t: Table, r: i32, c: &str) -> Option<(Option<i32>, bool)> {
            NoRules.int(t, r, c)
        }
        fn float(&self, t: Table, r: i32, c: &str) -> Option<(f32, bool)> {
            NoRules.float(t, r, c)
        }
        fn difficulty(&self) -> u8 {
            NoRules.difficulty()
        }
        fn has(&self, t: Table) -> bool {
            NoRules.has(t)
        }
        fn race_count(&self) -> u8 {
            NoRules.race_count()
        }
        fn base_item(&self, row: u32) -> Option<BaseItem> {
            match row {
                60 => Some(BaseItem { model_type: 0, body_variation: 1, container: 0, item_type: 0, stacking: 99, base_ac: 0, weight: 0 }),
                1 => Some(BaseItem { model_type: 0, body_variation: 1, container: 0, item_type: 0, stacking: 1, base_ac: 0, weight: 0 }),
                _ => None,
            }
        }
    }

    fn spike(id: u32, count: u32) -> Item {
        let mut i = Item::new(ObjectId(id));
        i.base_item = 60;
        i.object.tag = b"k_computer_spike".to_vec();
        i.stack_size = count;
        i.localized_name = Loc { strref: 5974, strings: vec![(0, b"Computer Spike".to_vec())], fetched: true };
        i
    }

    #[test]
    fn coalesce_party_items_merges_split_stacks_and_respects_stack_cap() {
        let mut items = vec![spike(1, 2), spike(2, 1), spike(3, 5)];
        let mut sword_a = Item::new(ObjectId(4));
        sword_a.base_item = 1;
        sword_a.object.tag = b"w_vibro".to_vec();
        sword_a.stack_size = 1;
        let mut sword_b = sword_a.clone();
        sword_b.object.id = ObjectId(5);
        items.push(sword_a);
        items.push(sword_b);
        coalesce_party_items(&mut items, &SpikeRules);
        assert_eq!(items.len(), 3, "three spike stacks coalesce to one; two non-stackable swords stay separate");
        assert_eq!(items[0].stack_size, 8);
        assert_eq!(items[1].stack_size, 1);
        assert_eq!(items[2].stack_size, 1);
    }

    #[test]
    fn coalesce_party_items_splits_overflow_above_max_stack_keeping_full_stack_first() {
        let mut items = vec![spike(1, 60), spike(2, 50)];
        coalesce_party_items(&mut items, &SpikeRules);
        assert_eq!(items.len(), 2);
        assert_eq!((items[0].stack_size, items[1].stack_size), (99, 11));
    }

    #[test]
    fn reputation_summary_event_constants_are_non_colliding() {
        assert_eq!(SUMMARY_EVENT_REP_GAINED, 13);
        assert_eq!(SUMMARY_EVENT_REP_LOST, 14);
    }

    #[test]
    fn server_load_area_and_save_reload_ground_tsf_back_offices_and_module_074_yard() {
        let env_dir = std::env::var_os("TSL_GAME_DIR").map(std::path::PathBuf::from);
        let Some(game) = [
            env_dir,
            Some(std::path::PathBuf::from(
                r"C:\Program Files (x86)\Steam\steamapps\common\Knights of the Old Republic II",
            )),
            Some(std::path::PathBuf::from(
                r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II",
            )),
        ]
        .into_iter()
        .flatten()
        .find(|p| p.join("chitin.key").exists()) else {
            return;
        };

        // 1. Fresh load_module (`202tel` & `201tel`) MUST already carry custom room walkmeshes
        //    BEFORE `ensure_module_spawns` runs so save-load settling never drops PC/NPCs into void!
        let mut s202 = Server::load_module(&game, "202tel").expect("load 202tel");
        {
            let wm = &s202.area.as_ref().expect("202tel area").walkmesh;
            for (lbl, pos, expected_z) in [
                (
                    "TSF_WING_ENTRY_POS",
                    crate::telos_tsf_dispatch::TSF_WING_ENTRY_POS,
                    crate::telos_tsf_dispatch::TSF_WING_Z,
                ),
                (
                    "TSF_KORR_POS",
                    crate::telos_tsf_dispatch::TSF_KORR_POS,
                    crate::telos_tsf_dispatch::TSF_WING_Z,
                ),
                (
                    "TSF_HANGAR_TERM_POS",
                    crate::telos_tsf_dispatch::TSF_HANGAR_TERM_POS,
                    crate::telos_tsf_dispatch::TSF_WING_Z,
                ),
                (
                    "YARD_ENTRY_POS",
                    crate::citadel_hangar_shop::YARD_ENTRY_POS,
                    crate::citadel_hangar_shop::YARD_Z,
                ),
            ] {
                let probe = [pos[0], pos[1], pos[2] + 0.3];
                assert!(
                    wm.position_walkable(probe).unwrap_or(false),
                    "202tel load_area must include walkmesh at {lbl} {pos:?} before spawns"
                );
                let (wz, _) = wm.compute_height(probe, true, None).unwrap();
                assert!((wz - expected_z).abs() < 0.05, "{lbl} Z {wz} != {expected_z}");
            }
        }
        // Save-reload path (`from_save = true`): reloading 202tel grounds a creature placed in TSF Back Offices!
        let are_202 = s202.resman.read("202tel", ResType(2012)).ok().flatten();
        let git_202 = s202.resman.read("202tel", ResType(2023)).ok().flatten();
        let reload_id = s202.ids.allocate(false);
        s202.load_area("202tel", reload_id, are_202.as_deref(), git_202.as_deref(), true)
            .expect("reload 202tel from_save=true");
        {
            let area = s202.area.as_ref().expect("reloaded 202tel area");
            let tsf_p = crate::telos_tsf_dispatch::TSF_WING_ENTRY_POS;
            let tsf_probe = [tsf_p[0], tsf_p[1], tsf_p[2] + 0.3];
            assert!(area.walkmesh.position_walkable(tsf_probe).unwrap_or(false));
            let (wz, _) = area.walkmesh.compute_height(tsf_probe, true, None).unwrap();
            assert!((wz - crate::telos_tsf_dispatch::TSF_WING_Z).abs() < 0.05);
        }

        // 2. Fresh load_module & from_save reload on `201tel` grounds Module 074 Yard!
        let mut s201 = Server::load_module(&game, "201tel").expect("load 201tel");
        let are_201 = s201.resman.read("201tel", ResType(2012)).ok().flatten();
        let git_201 = s201.resman.read("201tel", ResType(2023)).ok().flatten();
        let reload_201 = s201.ids.allocate(false);
        s201.load_area("201tel", reload_201, are_201.as_deref(), git_201.as_deref(), true)
            .expect("reload 201tel from_save=true");
        {
            let area = s201.area.as_ref().expect("reloaded 201tel area");
            for pos in [
                crate::citadel_hangar_shop::YARD_ENTRY_POS,
                crate::citadel_hangar_shop::YARD_MECHANIC_POS,
                crate::citadel_hangar_shop::YARD_TERMINAL_POS,
            ] {
                let probe = [pos[0], pos[1], pos[2] + 0.3];
                assert!(
                    area.walkmesh.position_walkable(probe).unwrap_or(false),
                    "201tel from_save reload must ground Module 074 Yard {pos:?}"
                );
                let (wz, _) = area.walkmesh.compute_height(probe, true, None).unwrap();
                assert!((wz - crate::citadel_hangar_shop::YARD_Z).abs() < 0.05);
            }
        }

        // 3. Classic vanilla mode MUST keep both custom room walkmeshes omitted!
        s202.classic_vanilla_only = true;
        let classic_id = s202.ids.allocate(false);
        s202.load_area("202tel", classic_id, are_202.as_deref(), git_202.as_deref(), false)
            .expect("classic 202tel load");
        let classic_wm = &s202.area.as_ref().unwrap().walkmesh;
        let tsf_p = crate::telos_tsf_dispatch::TSF_WING_ENTRY_POS;
        assert!(!classic_wm.position_walkable([tsf_p[0], tsf_p[1], tsf_p[2] + 0.3]).unwrap_or(false));
        let yard_p = crate::citadel_hangar_shop::YARD_ENTRY_POS;
        assert!(!classic_wm.position_walkable([yard_p[0], yard_p[1], yard_p[2] + 0.3]).unwrap_or(false));
    }

    #[test]
    fn party_load_ai_defaults_upgrade_kreia_and_respect_explicit_override() {
        use crate::party_world::{
            CLASS_JEDI_CONSULAR, CLASS_JEDI_MASTER, CLASS_JEDI_SENTINEL,
            LOCAL_BOOL_AI_STYLE_OVERRIDE, NPC_AISTYLE_JEDI_SUPPORT, NPC_AISTYLE_PARTY_AGGRO,
            NPC_KREIA,
        };

        let mut s = Server::blank_for_test();
        let key = crate::undivided_prestige::GLOBAL_UND_PRESTIGE.as_bytes();
        let _ = globals::add(&mut s.globals, key, globals::KIND_NUMBER);
        globals::set_value_number(&mut s.globals, key, 3); // Echo Manipulator Exile

        // 1. Loaded Kreia save where CSWGuiScriptSelect previously auto-fixed 0 -> 9 (LocalBool 159 == 0)
        let mut kreia = tsl_world::Creature::new(ObjectId(0x10));
        kreia.object.tag = b"Kreia".to_vec();
        kreia.stats.ai_state = NPC_AISTYLE_PARTY_AGGRO;
        kreia.stats.abilities = [10, 16, 14, 16, 12, 12];
        kreia.stats.rules.class_count = 1;
        kreia.stats.rules.classes[0].class = CLASS_JEDI_CONSULAR;
        kreia.stats.rules.classes[0].level = 8;
        let fresh_vars = [0u8; locals::SIZE];
        assert!(s.apply_party_load_ai_default(&mut kreia, Some(&fresh_vars), NPC_KREIA));
        assert_eq!(kreia.stats.ai_state, NPC_AISTYLE_JEDI_SUPPORT);

        // 2. Loaded Kreia save with explicit player Aggressive override (LocalBool 159 == 1) -> stays 9!
        kreia.stats.ai_state = NPC_AISTYLE_PARTY_AGGRO;
        let mut overridden = [0u8; locals::SIZE];
        locals::set(&mut overridden, LOCAL_BOOL_AI_STYLE_OVERRIDE, 1, globals::Kind::Boolean);
        assert!(!s.apply_party_load_ai_default(&mut kreia, Some(&overridden), NPC_KREIA));
        assert_eq!(kreia.stats.ai_state, NPC_AISTYLE_PARTY_AGGRO);

        // 3. Loaded Echo Manipulator Exile PC at unconfigured 0 -> upgrades to 13!
        let mut pc = tsl_world::Creature::new(ObjectId(0x20));
        pc.stats.is_pc = 1;
        pc.stats.ai_state = 0;
        pc.stats.abilities = [12, 14, 14, 16, 12, 16];
        pc.stats.rules.class_count = 2;
        pc.stats.rules.classes[0].class = CLASS_JEDI_SENTINEL;
        pc.stats.rules.classes[0].level = 15;
        pc.stats.rules.classes[1].class = CLASS_JEDI_MASTER;
        pc.stats.rules.classes[1].level = 1;
        assert!(s.apply_party_load_ai_default(&mut pc, None, -1));
        assert_eq!(pc.stats.ai_state, NPC_AISTYLE_JEDI_SUPPORT);

        // 4. Classic vanilla mode leaves loaded Kreia at 9 untouched!
        s.classic_vanilla_only = true;
        kreia.stats.ai_state = NPC_AISTYLE_PARTY_AGGRO;
        assert!(!s.apply_party_load_ai_default(&mut kreia, Some(&fresh_vars), NPC_KREIA));
        assert_eq!(kreia.stats.ai_state, NPC_AISTYLE_PARTY_AGGRO);
    }

    #[test]
    fn harbinger_152har_repaired_med_droid_heals_party() {
        use tsl_nwscript::commands::globals::Kind;
        use tsl_nwscript::vm::Value;
        use tsl_world::chargen::{Character, Rand, Tables};

        struct TempDirGuard(std::path::PathBuf);
        impl Drop for TempDirGuard {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }

        let env_dir = std::env::var_os("TSL_GAME_DIR").map(std::path::PathBuf::from);
        let Some(game) = [
            env_dir,
            Some(std::path::PathBuf::from(
                r"C:\Program Files (x86)\Steam\steamapps\common\Knights of the Old Republic II",
            )),
            Some(std::path::PathBuf::from(
                r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II",
            )),
        ]
        .into_iter()
        .flatten()
        .find(|p| p.join("chitin.key").exists()) else {
            return;
        };

        let res = crate::lifecycle::base_resources(&game).expect("base_resources");
        let tables = Tables::load(|name| res.read(name, ResType(2017)).ok().flatten()).expect("chargen tables");
        let mut ch = Character::class_selection(&tables, &mut Rand(11)).remove(4);
        ch.quick(&tables);
        ch.set_name(b"Meetra Surik").expect("name");
        let defs = crate::script::definitions(&game).expect("defs");
        let server = Server::new_game(&game, "152har", &ch.bic(&tables), 0).expect("new_game 152har");
        let mut r = crate::script::Runner::new(server, defs);
        r.encounters = true;
        let mut lenient = crate::script::Lenient::new(&r.scripts.defs);
        crate::load::run_load(&mut r, 0, &mut lenient);
        // Disable passive OOC regen so every HP gain must come strictly from `g_assassindrd01`.
        r.server.party.disable_regen = 1;

        let find_med_droid = |r: &crate::script::Runner| -> u32 {
            r.server
                .area
                .as_ref()
                .unwrap()
                .list
                .iter()
                .map(|id| id.0)
                .find(|&id| {
                    r.creature_of(id)
                        .is_some_and(|c| c.data.object.tag.eq_ignore_ascii_case(b"g_assassindrd01"))
                })
                .expect("g_assassindrd01 must exist in 152har")
        };
        let hp_of = |r: &mut crate::script::Runner, id: u32| -> (i32, i32) {
            let cur = match r.engine_call("GetCurrentHitPoints", &[Value::Object(id)], id) {
                crate::script::Answer::Push(v) => match v.first() {
                    Some(Value::Int(n)) => *n,
                    _ => -1,
                },
                _ => -1,
            };
            let max = match r.engine_call("GetMaxHitPoints", &[Value::Object(id)], id) {
                crate::script::Answer::Push(v) => match v.first() {
                    Some(Value::Int(n)) => *n,
                    _ => -1,
                },
                _ => -1,
            };
            (cur, max)
        };
        let injure_to_quarter = |r: &mut crate::script::Runner, id: u32| -> i32 {
            let (_, max_hp) = hp_of(r, id);
            let injured = (max_hp / 4).max(4);
            if let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(id)) {
                c.data.object.set_current_hp(injured);
                c.data.current_hit_points_read = injured as i16;
                c.data.object.bonus_hp = 0;
            }
            injured
        };

        let droid = find_med_droid(&r);
        let dpos0 = r.thing(droid).unwrap().object().position();
        let pc = crate::dialogue::player_creature(&r);
        r.set_position(pc, [dpos0[0] + 2.0, dpos0[1], dpos0[2]]);
        let _ = r.engine_call(
            "CreateItemOnObject",
            &[Value::String("g_i_parts01".into()), Value::Object(pc), Value::Int(20)],
            pc,
        );
        let _ = r.engine_call("AddAvailableNPCByTemplate", &[Value::Int(0), Value::String("p_atton".into())], pc);
        let _ = r.engine_call("AddAvailableNPCByTemplate", &[Value::Int(5), Value::String("p_kreia".into())], pc);
        let aloc = r.new_engine(crate::script::Engine::Location {
            position: [dpos0[0] - 2.0, dpos0[1], dpos0[2]],
            orientation: [1.0, 0.0, 0.0],
        });
        let kloc = r.new_engine(crate::script::Engine::Location {
            position: [dpos0[0], dpos0[1] + 2.0, dpos0[2]],
            orientation: [0.0, -1.0, 0.0],
        });
        let atton = match r.engine_call(
            "SpawnAvailableNPC",
            &[Value::Int(0), Value::Engine(crate::script::ENGINE_LOCATION, aloc)],
            pc,
        ) {
            crate::script::Answer::Push(v) => match v.first() {
                Some(Value::Object(id)) => *id,
                _ => 0x7f00_0000,
            },
            _ => 0x7f00_0000,
        };
        let kreia = match r.engine_call(
            "SpawnAvailableNPC",
            &[Value::Int(5), Value::Engine(crate::script::ENGINE_LOCATION, kloc)],
            pc,
        ) {
            crate::script::Answer::Push(v) => match v.first() {
                Some(Value::Object(id)) => *id,
                _ => 0x7f00_0000,
            },
            _ => 0x7f00_0000,
        };
        let _ = r.engine_call("AddPartyMember", &[Value::Int(0), Value::Object(atton)], pc);
        let _ = r.engine_call("AddPartyMember", &[Value::Int(5), Value::Object(kreia)], pc);
        for _ in 0..10 {
            r.frame(100_000, &mut lenient);
        }

        // 1. Repair `g_assassindrd01` via the authentic `dialogue_event` -> `k_def_dialogue01` ->
        //    `droid_md.dlg` (`E0 -> R2 -> E3 (k_act_com42, a_md_repaired) -> R4 (a_local_set(50))`).
        assert_eq!(r.creature_of(droid).map(|c| c.data.stats.faction), Some(5));
        assert_eq!(r.creature_of(droid).map(|c| c.data.stats.ai_state), Some(6));
        crate::dialogue::dialogue_event(&mut r, pc, droid, "", 0, 0);
        for _ in 0..5 {
            r.frame(100_000, &mut lenient);
        }
        crate::dialogue::advance(&mut r, &mut lenient, true, 10_000);
        let view1 = crate::dialogue::view(&mut r).expect("droid_md E0 view");
        let repair_link = view1
            .replies
            .iter()
            .find(|rp| rp.2.to_ascii_lowercase().contains("repair"))
            .expect("repair reply R2 must be offered")
            .0;
        let owner = crate::dialogue::running(&r).expect("droid_md owner");
        crate::dialogue::reply(&mut r, &mut lenient, owner, crate::dialogue::PLAYER, repair_link);
        crate::dialogue::advance(&mut r, &mut lenient, true, 10_000);
        let view2 = crate::dialogue::view(&mut r).expect("droid_md E3 success view");
        let exit_link = view2.replies.first().expect("droid_md R4 exit reply").0;
        let owner = crate::dialogue::running(&r).expect("droid_md owner at E3");
        crate::dialogue::reply(&mut r, &mut lenient, owner, crate::dialogue::PLAYER, exit_link);
        crate::dialogue::advance(&mut r, &mut lenient, true, 10_000);
        crate::dialogue::update(&mut r, &mut lenient);

        assert!(crate::dialogue::running(&r).is_none(), "droid_md.dlg must close cleanly");
        assert_eq!(
            r.creature_of(droid).map(|c| c.data.stats.faction),
            Some(2),
            "a_md_repaired must switch droid to STANDARD_FACTION_FRIENDLY_1 (2)"
        );
        let st = r.server.state(droid).expect("droid state");
        assert_ne!(
            locals::value(&st.locals, 50, Kind::Boolean),
            0,
            "droid_md R4 a_local_set(50) must activate k_fab_healer_ud heartbeat healing"
        );
        assert_eq!(locals::value(&st.locals, 8, Kind::Number), 60, "k_fab_healer_si heal threshold 60%");
        assert_eq!(locals::value(&st.locals, 9, Kind::Number), 25, "k_fab_healer_si heal pulse 25%");

        // 2. Close-range healing: injured Exile, Atton, and Kreia (< 60% HP) must ALL be healed
        //    strictly by `g_assassindrd01` with zero VM errors.
        let pc_start = injure_to_quarter(&mut r, pc);
        let at_start = injure_to_quarter(&mut r, atton);
        let kr_start = injure_to_quarter(&mut r, kreia);
        for _ in 0..240 {
            r.frame(100_000, &mut lenient);
        }
        assert!(hp_of(&mut r, pc).0 > pc_start, "repaired med droid must heal injured Exile");
        assert!(hp_of(&mut r, atton).0 > at_start, "repaired med droid must heal injured Atton");
        assert!(hp_of(&mut r, kreia).0 > kr_start, "repaired med droid must heal injured Kreia");
        assert!(r.stats.errors.is_empty(), "zero NWScript VM errors during 152har med droid healing: {:?}", r.stats.errors);

        // 3. Corridor walk-and-heal (~8.5m away): droid must run over (`ActionMoveToObject`) and heal PC.
        r.set_position(pc, [21.5, -27.5, dpos0[2]]);
        let pc_far_start = injure_to_quarter(&mut r, pc);
        for _ in 0..180 {
            r.frame(100_000, &mut lenient);
        }
        assert!(
            hp_of(&mut r, pc).0 > pc_far_start,
            "repaired med droid must pathfind across 152har medbay (~8.5m) to heal injured PC"
        );

        // 4. Hostile Sith Assassin combat (`FactionID = 1`): droid must continue healing party.
        let sith_loc = r.new_engine(crate::script::Engine::Location {
            position: [24.5, -27.5, dpos0[2]],
            orientation: [-1.0, 0.0, 0.0],
        });
        let sith = match r.engine_call(
            "CreateObject",
            &[
                Value::Int(1),
                Value::String("n_sithsoldier001".into()),
                Value::Engine(crate::script::ENGINE_LOCATION, sith_loc),
                Value::Int(0),
            ],
            pc,
        ) {
            crate::script::Answer::Push(v) => match v.first() {
                Some(Value::Object(id)) => *id,
                _ => 0x7f00_0000,
            },
            _ => 0x7f00_0000,
        };
        let _ = r.engine_call("ChangeToStandardFaction", &[Value::Object(sith), Value::Int(1)], sith);
        if let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(sith)) {
            c.data.object.max_hp = 500;
            c.data.object.set_current_hp(500);
            c.data.current_hit_points_read = 500;
        }
        for id in [droid, pc, atton, kreia] {
            if let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(id)) {
                c.data.object.min_one_hp = 1;
            }
        }
        let dpos_combat = r.thing(droid).unwrap().object().position();
        r.set_position(pc, [dpos_combat[0] + 1.5, dpos_combat[1], dpos_combat[2]]);
        let pc_combat_start = injure_to_quarter(&mut r, pc);
        for _ in 0..150 {
            r.frame(100_000, &mut lenient);
        }
        assert!(
            hp_of(&mut r, pc).0 > pc_combat_start,
            "repaired med droid must continue healing party during hostile Sith combat"
        );
        assert!(r.stats.errors.is_empty(), "zero NWScript VM errors during hostile combat: {:?}", r.stats.errors);

        // 5. Save & Reload persistence: repaired state (`FactionID = 2`, `AIState = 6`,
        //    `LocalBoolean(50) != 0`, `LocalNumber(8, 9)`) must survive `save_game` -> `load_save`
        //    and keep healing injured party members!
        let _ = r.engine_call(
            "DestroyObject",
            &[Value::Object(sith), Value::Float(0.0), Value::Int(1), Value::Float(0.0), Value::Int(0)],
            pc,
        );
        for _ in 0..5 {
            r.frame(100_000, &mut lenient);
        }
        let globalcat = res.read("globalcat", ResType(2017)).ok().flatten();
        let mut saved = tsl_world::save::game::SavedGame::new_game(
            globalcat.as_deref(),
            tsl_world::save::gff::Out::new(0xffffffff),
            (2, 10),
        );
        saved.set_nfo(&tsl_world::save::game::Nfo {
            last_module: b"152har".to_vec(),
            name: b"152har_meddroid_regression".to_vec(),
            number: 1,
            ..Default::default()
        });
        let talk = tsl_world::loc::NoTalk;
        r.server.save_game(&mut saved, &res, &talk, Some(60)).expect("save_game 152har");
        let tmp_guard = TempDirGuard(
            std::env::temp_dir().join(format!("pr_152har_meddroid_reg_{}", std::process::id())),
        );
        let _ = std::fs::remove_dir_all(&tmp_guard.0);
        std::fs::create_dir_all(&tmp_guard.0).expect("mkdir tmp save");
        for (fname, bytes) in saved.files(&r.server.rules, (2, 10), &|_| true, None) {
            std::fs::write(tmp_guard.0.join(&fname), &bytes).expect("write save file");
        }

        let reloaded_server = Server::load_save(&game, &tmp_guard.0).expect("load_save 152har");
        let defs3 = crate::script::definitions(&game).expect("defs3");
        let mut r3 = crate::script::Runner::new(reloaded_server, defs3);
        r3.encounters = true;
        let mut len3 = crate::script::Lenient::new(&r3.scripts.defs);
        crate::load::run_load(&mut r3, 0, &mut len3);
        r3.server.party.disable_regen = 1;

        let droid3 = find_med_droid(&r3);
        let pc3 = crate::dialogue::player_creature(&r3);
        let d3pos = r3.thing(droid3).unwrap().object().position();
        r3.set_position(pc3, [d3pos[0] + 2.0, d3pos[1], d3pos[2]]);
        assert_eq!(r3.creature_of(droid3).map(|c| c.data.stats.faction), Some(2));
        assert_eq!(r3.creature_of(droid3).map(|c| c.data.stats.ai_state), Some(6));
        let st3 = r3.server.state(droid3).expect("reloaded droid state");
        assert_ne!(locals::value(&st3.locals, 50, Kind::Boolean), 0);
        assert_eq!(locals::value(&st3.locals, 8, Kind::Number), 60);
        assert_eq!(locals::value(&st3.locals, 9, Kind::Number), 25);

        let pc_reload_start = injure_to_quarter(&mut r3, pc3);
        for _ in 0..150 {
            r3.frame(100_000, &mut len3);
        }
        assert!(
            hp_of(&mut r3, pc3).0 > pc_reload_start,
            "reloaded 152har repaired med droid must continue healing injured PC"
        );
        assert!(r3.stats.errors.is_empty(), "zero NWScript VM errors after save reload: {:?}", r3.stats.errors);
    }
}
