//! The table is read and written as the game lays it out ([`Table`]: a field by its offset and
//! width, so an index past an array reads what the game would, the next field); everything else
//! goes through [`World`], one method per game function or field the standalone code reads or calls
//! and doesn't lift. Two implementations: legacy-hook's over the running game's memory (shadow
//! mode records the writes and calls instead of making them and compares them with the game's
//! replace mode makes them), and tsl-sim's over tsl-world's objects (the table as [`Bytes`], put
//! together from the sim's party and written back).
//!
//! `Answer<T>` is `Err(Left)` where an implementation can't be sure of an answer (in verification:
//! a step whose effect on what is read next it can't predict, such as a level up); the game
//! answers those.

#![forbid(unsafe_code)]

pub mod client_party;
pub mod death;
pub mod follow_data;
pub mod kill_xp;
pub mod members;
pub mod position;
pub mod selection;
pub mod switch;
pub mod table;
pub mod xp;

#[cfg(test)]
mod fake;
#[cfg(test)]
mod follow_tests;
#[cfg(test)]
mod selection_tests;
#[cfg(test)]
mod switch_tests;
#[cfg(test)]
mod tests;

pub use tsl_rules::{Answer, Left, Need};

/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;
/// The NPC numbers (NPC_ATTON .. NPC_DISCIPLE).
pub const NPCS: i32 = 12;
/// The puppet numbers (PUP_*).
pub const PUPPETS: i32 = 3;
/// The table's size in bytes.
pub const TABLE_SIZE: usize = 0x260;

/// CSWPartyTable's fields (offsets in the table).
pub mod at {
    /// The members' count (2 at most: AddNPCToParty refuses a third; 3 in the `party_max = 3`
    /// layout, see [`Table::max_members`]).
    pub const MEMBER_COUNT: usize = 0x00;
    /// The puppets' count.
    pub const PUPPET_COUNT: usize = 0x04;
    /// The members' NPC numbers in the order they joined (two dwords: a third reads the puppets
    /// in the `party_max = 3` layout three, the third ).
    pub const MEMBERS: usize = 0x08;
    /// The puppets' numbers (three dwords, two used: AddPuppet refuses a third) in the game's
    /// layout; [`puppets_at`] is where a table of the `party_max = 3` layout keeps them
    /// ([`PUPPETS_3`]).
    pub const PUPPETS: usize = 0x10;
    pub const PUPPETS_3: usize = 0x14;
    /// Each NPC number's creature id (12 dwords; OBJECT_INVALID: none made).
    pub const NPC_OBJECTS: usize = 0x1c;
    /// Each NPC number's "available" (12 dwords).
    pub const AVAILABLE: usize = 0x4c;
    /// Each NPC number's "selectable" (12 bytes).
    pub const SELECTABLE: usize = 0x7c;
    /// The galaxy map's planets (16 dwords) and their selectable flags (16 dwords), the selected
    /// planet.
    pub const GALAXY_PLANETS: usize = 0x88;
    pub const GALAXY_SELECTABLE: usize = 0xc8;
    pub const GALAXY_SELECTED: usize = 0x108;
    /// The party AI style; the follow state.
    pub const AI_STYLE: usize = 0x10c;
    pub const FOLLOW_STATE: usize = 0x110;
    /// The leader's NPC number (-1: the player).
    pub const LEADER: usize = 0x114;
    /// The NPC number whose creature the player plays (-1: the player's own).
    pub const CONTROLLED: usize = 0x118;
    /// Each NPC number's influence (12 dwords; -1 until it is first read from influence.2da).
    pub const INFLUENCE: usize = 0x11c;
    /// Each puppet number's creature id, "available" and "selectable" (bytes).
    pub const PUPPET_OBJECTS: usize = 0x14c;
    pub const PUPPET_AVAILABLE: usize = 0x158;
    pub const PUPPET_SELECTABLE: usize = 0x164;
    /// How many callers have GAMEINPROGRESS: added as a resource directory.
    pub const GAME_IN_PROGRESS: usize = 0x168;
    /// PT_XP_POOL: the experience the party has had (members who join later catch up to it).
    pub const XP_POOL: usize = 0x16c;
    /// Three dwords sets together.
    pub const RETURN_DATA: usize = 0x194;
    /// PositionParty does nothing but clear it when it is set (a save loaded in place).
    pub const DONT_POSITION: usize = 0x1a0;
    /// CreateParty has run in this module.
    pub const CREATED: usize = 0x1a4;
    /// The party's item repository (a pointer).
    pub const PARTY_ITEMS: usize = 0x1ac;
    /// PT_SOLOMODE.
    pub const SOLO_MODE: usize = 0x238;
    /// GetNextPC's cursor.
    pub const NEXT_PC: usize = 0x254;
}

/// A table field's width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Width {
    Byte,
    Dword,
}

/// CSWPartyTable, read and written at its offsets.
pub trait Table {
    /// The field at `at` (below [`TABLE_SIZE`]); a byte comes back zero-extended.
    fn table_read(&self, at: usize, width: Width) -> u32;
    fn table_write(&mut self, at: usize, width: Width, value: u32);
    fn max_members(&self) -> i32 {
        2
    }
    /// How many members AddNPCToParty lets the party hold right now: [`Table::max_members`], or
    /// 2 while the third slot is shut (the runtime opens it only while a co-op guest is connected).
    fn add_cap(&self) -> i32 {
        self.max_members()
    }
}

/// The members the table's layout holds (2 or 3).
pub fn max_members<T: Table + ?Sized>(t: &T) -> i32 {
    t.max_members().clamp(2, MAX_MEMBERS)
}

/// The most members any layout holds.
pub const MAX_MEMBERS: i32 = 3;

/// Where the table keeps the puppets' numbers: [`at::PUPPETS`] (the game's), or
/// [`at::PUPPETS_3`] in the three-member layout.
pub fn puppets_at<T: Table + ?Sized>(t: &T) -> usize {
    if max_members(t) > 2 { at::PUPPETS_3 } else { at::PUPPETS }
}

/// A dword of the table.
pub fn dword<T: Table + ?Sized>(t: &T, at: usize) -> u32 {
    t.table_read(at, Width::Dword)
}

/// A dword of the table as a signed int.
pub fn int<T: Table + ?Sized>(t: &T, at: usize) -> i32 {
    t.table_read(at, Width::Dword) as i32
}

pub fn set_dword<T: Table + ?Sized>(t: &mut T, at: usize, value: u32) {
    t.table_write(at, Width::Dword, value)
}

pub fn byte<T: Table + ?Sized>(t: &T, at: usize) -> u8 {
    t.table_read(at, Width::Byte) as u8
}

pub fn set_byte<T: Table + ?Sized>(t: &mut T, at: usize, value: u8) {
    t.table_write(at, Width::Byte, value as u32)
}

/// A dword array's element (`base + 4 * index`, the index as the game's code scales it: a
/// negative or large one wraps the address as the game's would; [`Bytes`] reads such a field as
/// 0 and drops writes to it).
pub fn element(base: usize, index: i32) -> usize {
    base.wrapping_add((index as isize as usize).wrapping_mul(4))
}

/// The table as bytes (tsl-sim's, the tests'): 0x260 bytes laid out as the game's.
#[derive(Clone, PartialEq, Eq)]
pub struct Bytes(pub [u8; TABLE_SIZE]);

impl Default for Bytes {
    fn default() -> Bytes {
        Bytes([0; TABLE_SIZE])
    }
}

impl std::fmt::Debug for Bytes {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Bytes({} bytes)", TABLE_SIZE)
    }
}

impl Table for Bytes {
    fn table_read(&self, at: usize, width: Width) -> u32 {
        match width {
            Width::Byte => self.0.get(at).copied().unwrap_or(0) as u32,
            Width::Dword => match self.0.get(at..at.wrapping_add(4)) {
                Some(b) if at < TABLE_SIZE => u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                _ => 0,
            },
        }
    }

    fn table_write(&mut self, at: usize, width: Width, value: u32) {
        match width {
            Width::Byte => {
                if let Some(b) = self.0.get_mut(at) {
                    *b = value as u8;
                }
            }
            Width::Dword => {
                if at < TABLE_SIZE
                    && let Some(b) = self.0.get_mut(at..at + 4)
                {
                    b.copy_from_slice(&value.to_le_bytes());
                }
            }
        }
    }
}

/// CSWRules' 2DA tables the standalone code reads (CTwoDimArrays' fields).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TwoDa {
    /// plot.2da: the XP column.
    Plot,
    /// npc.2da: PercentXP per NPC number (row 13: everyone's).
    Npc,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row<'a> {
    Index(i32),
    Label(&'a [u8]),
}

/// The client party's character in a slot, as TempDeathUpdate sees it: `CSWParty::GetCharacter`
/// (a client creature or null) and its `CSWCCreature::GetServerCreature`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Character {
    /// No client creature in the slot.
    None,
    /// A client creature without a server creature.
    NoServer,
    /// The server creature's id.
    Server(u32),
}

pub type Vec3 = [f32; 3];

/// What the standalone functions read and call besides the table. Each method is one game function
/// or field read, named and documented as the game's; ids are server object ids.
pub trait World: Table {
    // --- objects --------------------------------------------------------------------------------

    /// `CServerExoApp::GetCreatureByGameObjectID(id)` isn't null.
    fn creature_exists(&self, id: u32) -> bool;
    /// The client has a creature for it (`ServerToClientObjectId`, then
    /// `CClientExoApp::GetCreatureByGameObjectID`).
    fn client_creature_exists(&self, id: u32) -> bool;
    /// `CServerExoApp::GetPlayerCreatureId`.
    fn player_creature(&self) -> u32;
    /// `CServerExoApp::GetClientObjectByObjectId(id)` (a player whose creature it is): that
    /// player's game object. None: no such player.
    fn player_of(&self, id: u32) -> Option<u32>;
    /// The server's first player (`GetPlayerList`'s head): its game object.
    fn first_player_object(&self) -> Answer<u32>;

    // --- a creature's fields ----------------------------------------------------------------------

    /// CSWSCreature (the stealth mode byte).
    fn stealth_mode(&self, id: u32) -> u8;
    /// CSWSCreature (the puppet assigned to it, -1 for none).
    fn assigned_puppet(&self, id: u32) -> i32;
    fn set_assigned_puppet(&mut self, id: u32, puppet: i32);
    /// CSWSCreature (the player made the character).
    fn player_created(&self, id: u32) -> u32;
    /// CSWSCreature (JoiningXP).
    fn joining_xp(&self, id: u32) -> u32;
    fn set_joining_xp(&mut self, id: u32, xp: u32);
    /// CSWSCreature (CSWSCreature::SetInParty's flag).
    fn party_member(&self, id: u32) -> u32;
    /// The tag.
    fn tag(&self, id: u32) -> Vec<u8>;
    fn position(&self, id: u32) -> Vec3;
    fn orientation(&self, id: u32) -> Vec3;
    /// The current hit points (virtual 0x9c, GetCurrentHitPoints(0), a short).
    fn current_hit_points(&self, id: u32) -> Answer<i16>;

    // --- the party's creatures (calls) ----------------------------------------------------------

    /// `CSWCCreature::SetInParty(flag)` on the client's creature for `id` (CSWParty::AddCharacter
    /// or RemoveCharacter).
    fn client_set_in_party(&mut self, id: u32, flag: u32);
    /// `CSWSCreature::SetInParty(flag, 1)`.
    fn set_in_party(&mut self, id: u32, flag: u32);
    /// The client creature's = 1 (a puppet in the party).
    fn client_puppet_in_party(&mut self, id: u32);
    fn set_puppet_in_party(&mut self, id: u32, flag: u32);
    /// `CSWPartyTable::TransferInventory(creature)`.
    fn transfer_inventory(&mut self, id: u32);
    /// `CSWSCreature::ForceEquipClothing`.
    fn force_equip_clothing(&mut self, id: u32);
    /// : the creature's alignment from its influence (Kreia's), or its own.
    fn update_alignment(&mut self, id: u32);
    /// : the creature's effects removed (but those of some kinds).
    fn remove_effects(&mut self, id: u32);
    fn save_npc(&mut self, npc: i32);
    fn save_puppet(&mut self, puppet: i32);
    fn save_npc_file(&mut self, npc: i32, id: u32) -> Answer<u32>;
    fn save_puppet_file(&mut self, puppet: i32, id: u32) -> Answer<u32>;
    /// A new CSWSCreature loaded from the template AVAILNPC<npc> (AVAILPUP<puppet>), deleted again
    /// when that fails (GetNPCObject's creation, between AddGameInProgress and its check). The
    /// id, None when the load failed.
    fn load_npc_creature(&mut self, npc: i32) -> Answer<Option<u32>>;
    fn load_puppet_creature(&mut self, puppet: i32) -> Answer<Option<u32>>;
    /// A new CSWSCreature from a template (AddAvailableNPCByTemplate's), None when it didn't load.
    fn load_template_creature(&mut self, resref: &[u8]) -> Answer<Option<u32>>;
    /// The creature's deleting destructor (virtual 0, `1`).
    fn delete_creature(&mut self, id: u32);
    /// `CExoResMan::AddResourceDirectory("GAMEINPROGRESS:")` / `RemoveResourceDirectory`.
    fn game_in_progress_directory(&mut self, add: bool);
    /// The client creature's fade out: `SetFadeState(0)`, `SetDesiredFadeState(0, 1, 0, 0)`
    /// = 1 (nothing without a client creature).
    fn fade_out(&mut self, id: u32);
    /// The client's future leader.
    fn future_leader(&self) -> u32;
    /// `CClientExoApp::SetFutureLeader(OBJECT_INVALID)`.
    fn clear_future_leader(&mut self);
    /// `GetFaction` of the player's creature (when it has one) `->AddMember(id, 0)`.
    fn join_player_faction(&mut self, id: u32);
    /// The faction manager's faction 0x17 `->AddMember(id, 0)` (a puppet's).
    fn join_puppet_faction(&mut self, id: u32);
    /// `CServerExoApp::GetLoadFromSaveGame`.
    fn load_from_save_game(&self) -> bool;
    /// CreateParty's inventory: the party's repository (made for the player's creature when the
    /// table has none, else emptied) takes INVENTORY.res's ItemList (each item LoadItem'd, added
    /// with AddItem(&item, 1, 0, 0) and possessed by the player's creature without events); nothing
    /// when INVENTORY doesn't load.
    fn load_party_inventory(&mut self) -> Answer<()>;
    /// CreateParty's name: the table's PT_PCNAME, when empty, becomes the player's first
    /// name and, when it has one, a space and the last name.
    fn fill_pc_name(&mut self, pc: u32);
    /// `CSWSObject::ClearAllActions(1)` with set to 1 around it.
    fn clear_all_actions(&mut self, id: u32);
    /// The module's area (`CSWSModule::GetArea`); None: no area.
    fn module_area(&self) -> Option<u32>;
    /// `CSWSArea::GetRoom(position, 0, 0)` isn't null.
    fn in_room(&self, area: u32, position: Vec3) -> Answer<bool>;
    /// `CSWSArea::ComputeSafeLocation`: `out` as the
    /// call leaves it.
    fn area_safe_location(&mut self, area: u32, position: Vec3, radius: f32, id: u32, out: &mut Vec3) -> Answer<()>;
    /// `CServerExoApp::ComputeSafeLocation(position, radius, id, 0, out)`.
    fn safe_location(&mut self, position: Vec3, radius: f32, id: u32, out: &mut Vec3) -> Answer<()>;
    /// : the creature into the area there.
    fn add_to_area(&mut self, id: u32, area: u32, position: Vec3);
    /// `CSWSObject::SetOrientation(v)` and `SetPosition(p, 1, 1, 0)`.
    fn set_orientation(&mut self, id: u32, orientation: Vec3);
    fn set_position(&mut self, id: u32, position: Vec3);
    /// A resurrection effect (`CGameEffect(1)`, type 4, subtype 0) applied: `ApplyEffect(e, 0, 0)`.
    fn apply_resurrection(&mut self, id: u32);
    /// CSWSObject = 1.
    fn set_raised(&mut self, id: u32);
    /// `CServerAIMaster::SetAILevel(creature, level)`.
    fn set_ai_level(&mut self, id: u32, level: i32);
    /// `CSWSCreatureStats::SetMovementRate(rate)`.
    fn set_movement_rate(&mut self, id: u32, rate: i32);
    /// `CSWSCreature::SetActivity(1, 0, param)` (stealth off).
    fn stealth_off(&mut self, id: u32, param: u32);
    /// `CSWParty::FollowStateChanged` (the client's).
    fn follow_state_changed(&mut self);
    /// : the Steam achievement "achievement_<n>".
    fn achievement(&mut self, n: i32);

    // --- SwitchPlayerCharacter ------------------------------------------

    /// The creature's stats' IsPC written.
    fn set_is_pc(&mut self, id: u32, value: u32);
    /// CSWSCreature (the creature the player controls) written.
    fn set_player_controlled(&mut self, id: u32, value: u32);
    /// `new CSWSCreature(OBJECT_INVALID, 0)` (operator new 0x1220): a creature with the next
    /// object id and nothing loaded yet. Its id.
    fn new_creature(&mut self) -> Answer<u32>;
    /// `CSWSCreature::LoadFromTemplate(CResRef(resref), 0)` on that creature: whether it loaded
    /// (its items take the next ids).
    fn load_creature_template(&mut self, id: u32, resref: &[u8]) -> Answer<bool>;
    /// The creature written as GAMEINPROGRESS:PC (a new CResGFF, `CreateGFFFile("UTC ",
    /// "V2.0")`, `SaveCreature`, `WriteGFFFile(name, 0x7eb)`; the CResGFF is never deleted):
    /// whether the write succeeded.
    fn save_pc_file(&mut self, id: u32) -> Answer<bool>;
    /// `CSWParty::ClearParty` on the client's party: each slot below the count
    /// OBJECT_INVALID, the count 0.
    fn clear_client_party(&mut self);
    /// on the creature: the item repository it uses (the party table's
    /// for a party member when `party` is set, or while the in-game GUI's answers
    /// other than -1; else its own). A handle for `repository_count`, 0 for none.
    fn item_repository(&self, id: u32, party: u32) -> Answer<u32>;
    /// That repository's count, read each time the game reads it.
    fn repository_count(&self, repository: u32) -> u32;
    /// `CItemRepository::ItemListGetItem(index)` on the party table's repository: the
    /// item's id, OBJECT_INVALID for none.
    fn party_item(&self, index: u32) -> Answer<u32>;
    /// on the item (CSWSItem::SetPossessor with
    /// no events or feedback; an item whose possessor was already `possessor` queues the
    /// module's acquire event instead).
    fn set_item_possessor(&mut self, item: u32, possessor: u32);
    /// : the creature into the area there (the spawns pass
    /// `1, 0`: [`World::add_to_area`]).
    fn add_to_area_plain(&mut self, id: u32, area: u32, position: Vec3);
    /// The server's first player's game object (`GetPlayerList`'s head ) written.
    fn set_first_player_object(&mut self, id: u32);
    /// `CSWSPlayer::SetGameObject(creature)` on the server's first player (when it changed
    /// the client is told and the party's items take the creature as their parent).
    fn set_player_game_object(&mut self, id: u32);

    // --- CreateParty's callees (members.rs) --------------------------------------------------

    /// as CreateParty calls it:
    /// the member's creature made or found and put into the area where it stands. the standalone flow
    /// ([`members::spawn_npc`]) unless the world makes the game's own call.
    fn spawn_member(&mut self, npc: i32, raise: u32) -> Answer<u32> {
        members::spawn_npc(self, npc, 0, [0.0; 3], [0.0; 3], raise)
    }
    fn spawn_member_puppet(&mut self, puppet: i32, raise: u32) -> Answer<u32> {
        members::spawn_puppet(self, puppet, 0, [0.0; 3], [0.0; 3], raise)
    }

    // --- the rules ------------------------------------------------------------------------------

    /// Whether CTwoDimArrays has the table loaded (its pointer isn't null).
    fn twoda_present(&self, table: TwoDa) -> bool;
    /// `C2DA::GetINTEntry(row, column, &value)`: whether it was found; `value` as the call leaves
    /// it (the table's default, 0, or the cell).
    fn twoda_int(&self, table: TwoDa, row: Row, column: &str, value: &mut i32) -> Answer<bool>;
    fn class_count(&self, id: u32) -> u8;
    fn class_at(&self, id: u32, slot: u8) -> u8;
    fn class_level(&self, id: u32, slot: u8) -> u8;
    fn favoured_class(&self, id: u32) -> Answer<u8>;
    /// CSWSCreatureStats.
    fn experience(&self, id: u32) -> u32;
    fn set_experience_field(&mut self, id: u32, xp: u32);
    /// `CSWSCreatureStats::GetLevel(0)`, `CanLevelUp`, `HasFeat(feat)`.
    fn level(&self, id: u32) -> Answer<u8>;
    fn can_level_up(&self, id: u32) -> Answer<bool>;
    fn has_feat(&self, id: u32, feat: u16) -> Answer<bool>;
    /// : the level a player's experience reaches.
    fn experience_level(&self, id: u32) -> Answer<u8>;
    /// The experience table.
    fn experience_for_level(&self, level: u8) -> Answer<u32>;
    /// CServerExoApp::GetServerInfo (the level SetExperience's level loss stops at).
    fn level_floor(&self) -> Answer<i32>;
    fn level_stats_count(&self, id: u32) -> i32;
    fn level_stats_present(&self, id: u32, index: i32) -> Answer<bool>;
    /// : a level from the list taken.
    fn level_up_from_list(&mut self, id: u32, index: i32) -> Answer<()>;
    fn level_down(&mut self, id: u32, level: u8) -> Answer<()>;
    /// : the automatic level up (the client option's).
    fn auto_level_up(&mut self, id: u32) -> Answer<()>;
    /// The client options' auto level up bit (`GetClientOptions` +8, bit 0).
    fn auto_level_option(&self) -> bool;

    // --- messages, globals, scripts ------------------------------------------------------------

    /// `CSWSCreature::SendFeedbackMessage(message, data)`, with the integer when there is one.
    fn feedback(&mut self, id: u32, message: u32, integer: Option<i32>);
    /// The in-game GUI's notice.
    fn gui_notify(&mut self, kind: u32, value: i32);
    /// The in-game GUI's isn't 0 (the level-up dialog's guard).
    fn gui_busy(&self) -> Answer<bool>;
    /// The global variable table's number ( /; a name the catalogue
    /// doesn't have reads 0 and isn't written).
    fn global_number(&self, name: &str) -> u8;
    fn set_global_number(&mut self, name: &str, value: u8);
    /// `CVirtualMachine::RunScript(name, 0, 0)`.
    fn run_script(&mut self, name: &str) -> Answer<()>;

    // --- the party's temporary death -------------------------------------------------------------

    /// `CClientExoApp::GetGameOver`, `GetAreaNotReadyToDisplay`, the GUI manager's.
    fn game_over(&self) -> bool;
    fn area_not_ready(&self) -> bool;
    fn gui_modal_count(&self) -> i32;
    /// `CExoTimers::GetHighResolutionTimer / 1000` (its low dword).
    fn timer_ms(&mut self) -> u32;
    /// CServerExoAppInternal (the last time), (the hostile check's clock)
    /// (how long the party has been down without a hostile near).
    fn death_clock(&self, index: usize) -> u32;
    fn set_death_clock(&mut self, index: usize, value: u32);
    /// The client party's count (CSWParty +0) and slot `i`'s character.
    fn party_count(&self) -> i32;
    fn party_character(&self, slot: i32) -> Character;
    /// The server creatures of the co-op guests' characters, which the host's client party no
    /// longer holds (`coop_party_rules = on`; empty: the game's rule). TempDeathUpdate counts
    /// them with the party: they take part in the game over and in the get-up.
    fn guest_characters(&self) -> Vec<u32> {
        Vec::new()
    }
    /// CSWParty + 0x88 * slot (the slot's follow position).
    fn follow_position(&self, slot: i32) -> Vec3;
    /// `CSWSObject::GetArea` (None: null).
    fn area_of(&self, id: u32) -> Option<u32>;
    /// The area's objects, as GetFirstObjectInArea / GetNextObjectInArea walk them.
    fn area_objects(&self, area: u32) -> Answer<Vec<u32>>;
    /// The object is a creature (virtual 0x30, AsSWSCreature, isn't null).
    fn is_creature(&self, id: u32) -> bool;
    /// `CSWSObject::GetReputation(of, 0)` on `id`.
    fn reputation(&self, id: u32, of: u32) -> Answer<i32>;
    fn sees_party_member(&self, id: u32) -> Answer<bool>;
    fn game_over_now(&mut self);
}
