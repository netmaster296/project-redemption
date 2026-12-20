//! - `update`: CSWSArea::AIUpdate (the weather roll and the area's heartbeat) and
//! SetCurrentWeather; PlayVisualEffect; (the creatures in a door's or placeable's
//! way); (a head's creatures marked); the pending transition, the stealth XP, the
//! dirt, the mines, the client area and the other small fields.
//! - `load`: (the area's load: the header, the layout, the rooms matched, LoadGIT
//! LoadPathPoints, the tag table, the object grid), / (the layout's
//! rooms), LoadGIT's own steps, LoadProperties, LoadMaps, LoadPlaceableCameras
//! InitializeRoomAudioParams and the ARE helper (CResHelper<CResARE,2012>).
//! - `save`: the ten list savers (SaveCreatures... SaveAreaEffects), SaveMaps
//! SavePlaceableCameras.
//! - `teardown`: ~CSWSArea and, the deleting destructors.
//!
//! Each function is the game's step by step: the trait methods are the game functions and
//! fields it uses, in its order (the x87 steps as it stores them, its rand draws). What is
//! not the area's (the object's own savers, the client's GUI, the AI master, the messages) is a
//! trait call; the game's implementation stays the game's in the runtime and tsl-sim's in the
//! standalone engine. "The area at run time" has each address and what checks it.
pub mod list;
pub mod load;
pub mod save;
pub mod update;

pub use crate::layout::INVALID;

/// The area's fields these functions use (offsets into CSWSArea; CSWArea's part starts at 0).
pub mod at {
    /// CSWArea +4: the area's flags (bit 0: an interior).
    pub const FLAGS: usize = 0x4;
    pub const GRID_W: usize = 0x8;
    pub const GRID_H: usize = 0xc;
    /// CSWArea : the sun's fog colour.
    pub const SUN_FOG_COLOR: usize = 0x8c;
    /// The chances of rain, snow and lightning (bytes).
    pub const CHANCE_RAIN: usize = 0xa8;
    pub const CHANCE_SNOW: usize = 0xa9;
    pub const CHANCE_LIGHTNING: usize = 0xaa;
    /// The ARE's CRes.
    pub const ARE_RES: usize = 0x10c;
    /// The area's resref (16 bytes).
    pub const RESREF: usize = 0x110;
    /// The area's id.
    pub const ID: usize = 0x124;
    /// The players in the area.
    pub const PLAYERS: usize = 0x12c;
    pub const TRAPS: usize = 0x130;
    pub const TRAP_COUNT: usize = 0x134;
    /// The heartbeat's last run (day, time).
    pub const HEARTBEAT_DAY: usize = 0x140;
    pub const HEARTBEAT_TIME: usize = 0x144;
    /// The tag (a CExoString).
    pub const TAG: usize = 0x15c;
    /// The OnHeartbeat script.
    pub const ON_HEARTBEAT: usize = 0x168;
    /// The object list (CExoArrayList<DWORD>: ids, count, capacity) and its iterator.
    pub const OBJECTS: usize = 0x194;
    pub const OBJECT_COUNT: usize = 0x198;
    pub const OBJECT_AT: usize = 0x1a0;
    /// The current weather (byte), whether it started, the roll's countdown (ms).
    pub const WEATHER: usize = 0x230;
    pub const WEATHER_STARTED: usize = 0x234;
    pub const WEATHER_TIMER: usize = 0x238;
    /// The last AIUpdate's world time (day, time).
    pub const UPDATE_DAY: usize = 0x23c;
    pub const UPDATE_TIME: usize = 0x240;
    /// A script's weather (0xff: none; SetWeather sets it), what the clients were last sent.
    pub const WEATHER_OVERRIDE: usize = 0x244;
    pub const WEATHER_SENT: usize = 0x245;
    /// The object grid's size.
    pub const GRID_SIZE: usize = 0x247;
    /// The layout's room count and rooms (CSWSRoom, 0x4c bytes each).
    pub const LAYOUT_ROOMS: usize = 0x250;
    pub const ROOMS: usize = 0x254;
    /// The .are's rooms: names (CExoStrings), and the arrays InitializeRoomAudioParams makes.
    pub const ROOM_NAMES: usize = 0x280;
    pub const ROOM_ENV_AUDIO: usize = 0x284;
    pub const ROOM_AMBIENT_SCALE: usize = 0x288;
    pub const ROOM_COUNT: usize = 0x28c;
    pub const ROOM_FORCE: usize = 0x294;
    pub const ROOM_NO_WEATHER: usize = 0x298;
    pub const ROOM_INDEX: usize = 0x29c;
    /// Unescapable, RestrictMode, StealthXPMax, StealthXPCurrent, StealthXPLoss,
    /// StealthXPEnabled.
    pub const UNESCAPABLE: usize = 0x2dc;
    pub const RESTRICT_MODE: usize = 0x2e4;
    pub const STEALTH_XP_MAX: usize = 0x2e8;
    pub const STEALTH_XP_CURRENT: usize = 0x2ec;
    pub const STEALTH_XP_LOSS: usize = 0x2f0;
    pub const STEALTH_XP_ENABLED: usize = 0x2f4;
    /// TransPending (DWORD), TransPendNextID and TransPendCurrID (bytes).
    pub const TRANS_PENDING: usize = 0x2f8;
    pub const TRANS_NEXT_ID: usize = 0x2fc;
    pub const TRANS_CURRENT_ID: usize = 0x2fd;
    /// The three "Dirty" effects: ARGB, Size, Formula, Func (each 3 DWORDs, 0xc apart).
    pub const DIRTY_ARGB: usize = 0x300;
    pub const DIRTY_SIZE: usize = 0x30c;
    pub const DIRTY_FORMULA: usize = 0x318;
    pub const DIRTY_FUNC: usize = 0x324;
    /// The client area this server area is attached to.
    pub const CLIENT_AREA: usize = 0x334;
}

/// GetGameObject's object type byte (+8) of the kinds these functions test.
pub mod kind {
    /// Types above this are CSWSObjects.
    pub const LAST_NON_OBJECT: u8 = 4;
    pub const CREATURE: u8 = 5;
    pub const TRIGGER: u8 = 7;
    pub const DOOR: u8 = 0xa;
    pub const WAYPOINT: u8 = 0xc;
}

/// The script event kind every event these functions post goes as.
pub const SCRIPT_EVENT: u32 = 10;

/// What a lift can't know because the game's own value is undefined there (an uninitialized
/// local, a read past an array): the host answers to the game instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unknown(pub &'static str);
