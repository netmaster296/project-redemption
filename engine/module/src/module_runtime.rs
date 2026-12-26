//! - CSWSModule::TimeStopSanityCheck: the list answers (the time
//! stop's pause list) walked until a creature with an effect of type 0x40 (+8 of an entry of its
//! list) is found; none: CServerExoApp::TogglePauseState(1).

pub mod journal;
pub mod tags;

pub use crate::area_runtime::Unknown;
use crate::layout::INVALID;

/// The module's fields these functions use.
pub mod at {
    pub const ID: usize = 0x20;
    pub const AREA_ID: usize = 0x40;
    pub const UPDATE_TOGGLE: usize = 0x44;
    /// The 15 module scripts (CExoStrings, 8 bytes apart); OnHeartbeat is the first.
    pub const ON_HEARTBEAT: usize = 0xd0;
    pub const HEARTBEAT_DAY: usize = 0x148;
    pub const HEARTBEAT_TIME: usize = 0x14c;
    pub const TAGS: usize = 0x150;
    pub const TAG_COUNT: usize = 0x154;
    /// The dawn and dusk hours (bytes).
    pub const DAWN_HOUR: usize = 0x1c1;
    pub const DUSK_HOUR: usize = 0x1c2;
    /// What last sent: year, month, day, hour, the dawn's or dusk's ms, the part.
    pub const YEAR: usize = 0x1c8;
    pub const MONTH: usize = 0x1cc;
    pub const DAY: usize = 0x1d0;
    pub const HOUR: usize = 0x1d4;
    pub const TWILIGHT_MS: usize = 0x1d8;
    pub const PART_OF_DAY: usize = 0x1dc;
    pub const UPDATE_DAY: usize = 0x1e0;
    pub const UPDATE_TIME: usize = 0x1e4;
    pub const JOURNAL: usize = 0x1ec;
    pub const JOURNAL_COUNT: usize = 0x1f0;
    pub const LIMBO: usize = 0x1fc;
    pub const LIMBO_COUNT: usize = 0x200;
    pub const AREA_CACHE_ID: usize = 0x23c;
    pub const AREA_CACHE: usize = 0x240;
}

/// The parts of the day: GetIsDay, GetIsNight, GetIsDawn, GetIsDusk read them.
pub const DAY: u8 = 1;
pub const NIGHT: u8 = 2;
pub const DAWN: u8 = 3;
pub const DUSK: u8 = 4;
/// The heartbeat's interval.
pub const HEARTBEAT_MS: u32 = 6000;
/// TimeStop's effect type.
pub const TIME_STOP_EFFECT: u16 = 0x40;

/// The module's bytes and DWORDs.
pub trait Fields {
    fn byte(&self, at: usize) -> u8;
    fn set_byte(&mut self, at: usize, value: u8);
    fn field(&self, at: usize) -> u32;
    fn set_field(&mut self, at: usize, value: u32);
}

/// The calendar and time of day of a world time (CWorldTimer's and
/// ConvertFromTimeOfDay), as asks them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Calendar {
    pub year: u32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
}

/// What the module's update asks of the server.
pub trait Update: Fields {
    /// GetWorldTimer and GetWorldTime.
    fn world_time(&mut self) -> (u32, u32);
    /// CWorldTimer::SubtractWorldTimes(a, b): None where it answers -1 (b after a).
    fn subtract_world_times(&mut self, a: (u32, u32), b: (u32, u32)) -> Option<(u32, u32)>;
    /// and ConvertFromTimeOfDay(time).
    fn calendar(&mut self, day: u32, time: u32) -> Calendar;
    /// The players of CServerExoApp::GetPlayerList (a node's null data skipped).
    fn players(&mut self) -> Vec<u32>;
    /// on the message object.
    fn send_time(&mut self, player: u32, bits: u8, c: Calendar, part: u8, ms: u32);
    fn run_heartbeat(&mut self);
    /// CServerExoApp::GetActivePauseState.
    fn active_pause_state(&mut self) -> u8;
    /// TimeStopSanityCheck (`time_stop_sanity_check` over the host's `TimeStop`).
    fn time_stop_sanity_check(&mut self);
    /// GetAreaByGameObjectID answering an area, then CSWSArea::AIUpdate on it.
    fn area_ai_update(&mut self) -> bool;
}

/// The part of the day for an hour ( choice; tsl-sim's clock `time_of_day_state`
/// is the same rule).
pub fn part_of_day(hour: u32, dawn: u8, dusk: u8) -> u8 {
    let (dawn, dusk) = (dawn as u32, dusk as u32);
    if dawn == dusk {
        DAY
    } else if hour == dawn {
        DAWN
    } else if hour == dusk {
        DUSK
    } else if dawn < dusk {
        if hour < dawn || dusk < hour { NIGHT } else { DAY }
    } else if hour < dusk || dawn < hour {
        DAY
    } else {
        NIGHT
    }
}

/// : the time of day's fields and their message.
pub fn send_time_of_day<H: Update + ?Sized>(h: &mut H, day: u32, time: u32, ms: u32) {
    let c = h.calendar(day, time);
    let part = part_of_day(c.hour, h.byte(at::DAWN_HOUR), h.byte(at::DUSK_HOUR));
    let held = h.byte(at::PART_OF_DAY);
    if held == DAWN || held == DUSK {
        let v = h.field(at::TWILIGHT_MS).wrapping_add(ms);
        h.set_field(at::TWILIGHT_MS, v);
    } else {
        h.set_field(at::TWILIGHT_MS, 0);
    }
    let mut bits = 0u8;
    if h.byte(at::PART_OF_DAY) != part {
        bits |= 1;
        h.set_byte(at::PART_OF_DAY, part);
    }
    for (bit, field, value) in [(2u8, at::HOUR, c.hour), (4, at::DAY, c.day), (8, at::MONTH, c.month), (0x10, at::YEAR, c.year)] {
        if h.field(field) != value {
            bits |= bit;
            h.set_field(field, value);
        }
    }
    if bits != 0 {
        let (part, ms) = (h.byte(at::PART_OF_DAY), h.field(at::TWILIGHT_MS));
        for player in h.players() {
            h.send_time(player, bits, c, part, ms);
        }
    }
}

/// CSWSModule::AIUpdate: 1 when the heartbeat came round, else 0.
pub fn ai_update<H: Update + ?Sized>(h: &mut H) -> Result<u32, Unknown> {
    let now = h.world_time();
    let heartbeat = (h.field(at::HEARTBEAT_DAY), h.field(at::HEARTBEAT_TIME));
    let since = h
        .subtract_world_times(now, heartbeat)
        .ok_or(Unknown("CSWSModule::AIUpdate after a SubtractWorldTimes that refused: an uninitialized local"))?;
    if since.0 == 0 && since.1 < HEARTBEAT_MS {
        let last = (h.field(at::UPDATE_DAY), h.field(at::UPDATE_TIME));
        let delta_ms = h
            .subtract_world_times(now, last)
            .map(|(days, ms)| if days > 0 { u32::MAX } else { ms })
            .unwrap_or(since.1);
        send_time_of_day(h, now.0, now.1, delta_ms);
        h.set_field(at::UPDATE_DAY, now.0);
        h.set_field(at::UPDATE_TIME, now.1);
        if h.active_pause_state() == 1 {
            h.time_stop_sanity_check();
        }
        return Ok(0);
    }
    if h.field(at::HEARTBEAT_DAY) != 0 || h.field(at::HEARTBEAT_TIME) != 0 {
        h.run_heartbeat();
    }
    h.set_field(at::HEARTBEAT_DAY, now.0);
    h.set_field(at::HEARTBEAT_TIME, now.1);
    Ok(1)
}

/// CSWSModule::DoUpdate.
pub fn do_update<H: Update + ?Sized>(h: &mut H) -> Result<(), Unknown> {
    if h.field(at::UPDATE_TOGGLE) == 0 {
        h.area_ai_update();
        h.set_field(at::UPDATE_TOGGLE, 1);
    } else {
        h.set_field(at::UPDATE_TOGGLE, 0);
        ai_update(h)?;
    }
    Ok(())
}

pub fn time_fields<H: Fields + ?Sized>(h: &H) -> (u32, u32, u32, u32, u8, u32) {
    (h.field(at::YEAR), h.field(at::MONTH), h.field(at::DAY), h.field(at::HOUR), h.byte(at::PART_OF_DAY), h.field(at::TWILIGHT_MS))
}

/// What TimeStopSanityCheck asks of the server.
pub trait TimeStop {
    fn paused_list(&mut self) -> Vec<u32>;
    /// GetCreatureByGameObjectID(id): the types (+8, a word) of its effects (count
    /// ), in order; None for no creature.
    fn effect_types(&mut self, id: u32) -> Option<Vec<u16>>;
    /// CServerExoApp::TogglePauseState(1).
    fn toggle_pause_state(&mut self);
}

/// CSWSModule::TimeStopSanityCheck.
pub fn time_stop_sanity_check<H: TimeStop + ?Sized>(h: &mut H) {
    let mut found = false;
    for id in h.paused_list() {
        if found {
            break;
        }
        if let Some(types) = h.effect_types(id) {
            for t in types {
                if t == TIME_STOP_EFFECT {
                    found = true;
                }
            }
        }
    }
    if !found {
        h.toggle_pause_state();
    }
}

/// The area lookup GetArea makes.
pub trait AreaCache: Fields {
    /// CServerExoApp::GetAreaByGameObjectID(id): the area's address, 0 for none.
    fn area_by_id(&mut self, id: u32) -> u32;
}

/// CSWSModule::GetArea: the module's area (0 for none).
pub fn get_area<H: AreaCache + ?Sized>(h: &mut H) -> u32 {
    let id = h.field(at::AREA_ID);
    if h.field(at::AREA_CACHE_ID) != id {
        let area = h.area_by_id(id);
        h.set_field(at::AREA_CACHE, area);
    }
    if h.field(at::AREA_CACHE) == 0 {
        h.set_field(at::AREA_CACHE, 0);
        h.set_field(at::AREA_CACHE_ID, INVALID);
    } else {
        let id = h.field(at::AREA_ID);
        h.set_field(at::AREA_CACHE_ID, id);
    }
    h.field(at::AREA_CACHE)
}

pub trait AreaSearch: Fields {
    /// CServerExoApp::GetAreaByGameObjectID(id) answering an area.
    fn has_area(&mut self, id: u32) -> bool;
    /// The area's = 0.
    fn clear_area_1e4(&mut self);
}

pub fn clear_area_search<H: AreaSearch + ?Sized>(h: &mut H) {
    let id = h.field(at::AREA_ID);
    if h.has_area(id) {
        h.clear_area_1e4();
    }
}

/// What destroys: an entry of the module's list ({CExoString +0
/// CExoLocString +8, CExoLocString }).
pub trait AreaEntry {
    /// CExoLocString::~CExoLocString or +8; CExoString::~CExoString at +0.
    fn destroy_loc_string(&mut self, at: usize);
    fn destroy_string(&mut self, at: usize);
    /// on the entry.
    fn free(&mut self);
}

pub fn delete_area_entry<H: AreaEntry + ?Sized>(h: &mut H, flags: u32) {
    h.destroy_loc_string(0x10);
    h.destroy_loc_string(8);
    h.destroy_string(0);
    if flags & 1 != 0 {
        h.free();
    }
}

/// : the cache cleared.
pub fn forget_area<H: Fields + ?Sized>(h: &mut H) {
    h.set_field(at::AREA_CACHE, 0);
    h.set_field(at::AREA_CACHE_ID, INVALID);
}

pub trait Limbo {
    fn count(&self) -> i32;
    fn id_at(&self, i: i32) -> u32;
    /// (CExoArrayList::Add).
    fn push(&mut self, id: u32);
    /// The entry at i removed.
    fn remove_at(&mut self, i: i32);
}

/// CSWSModule::IsObjectInLimbo(id): searched from the end.
pub fn is_object_in_limbo<H: Limbo + ?Sized>(h: &H, id: u32) -> bool {
    (0..h.count()).rev().any(|i| h.id_at(i) == id)
}

/// : added unless it is there (searched from the start).
pub fn add_to_limbo<H: Limbo + ?Sized>(h: &mut H, id: u32) {
    if (0..h.count()).all(|i| h.id_at(i) != id) {
        h.push(id);
    }
}

/// : the last occurrence removed.
pub fn remove_from_limbo<H: Limbo + ?Sized>(h: &mut H, id: u32) {
    if let Some(i) = (0..h.count()).rev().find(|&i| h.id_at(i) == id) {
        h.remove_at(i);
    }
}

/// What LoadLimboCreatures asks of the save's creatures and the module.
pub trait LimboCreatures: Limbo {
    type Element: Copy;
    type Creature;
    /// GetList(top, "Creature List"), then per index GetListElement (None where it fails) and
    /// GetElementType (None: no list).
    fn elements(&mut self) -> Option<crate::triggers::Elements<Self::Element>>;
    /// ReadFieldDWORD(e, "ObjectId", OBJECT_INVALID).
    fn object_id(&mut self, e: Self::Element) -> u32;
    /// operator new(0x1220) and CSWSCreature(id, 0) (None: the allocation failed).
    fn new_creature(&mut self, id: u32) -> Option<Self::Creature>;
    /// CSWSCreature::LoadCreature(gff, e, from_save).
    fn load_creature(&mut self, c: &mut Self::Creature, e: Self::Element, from_save: u32) -> bool;
    /// The creature's deleting destructor.
    fn delete(&mut self, c: Self::Creature);
    /// The creature's = 1.
    fn mark_spawned(&mut self, c: &mut Self::Creature);
    /// ReadFieldFLOAT of the six fields (X/Y/ZPosition, X/Y/ZOrientation), in that order.
    fn read_float(&mut self, e: Self::Element, label: &str) -> u32;
    /// CSWSObject::SetOrientation(&o).
    fn set_orientation(&mut self, c: &mut Self::Creature, o: [u32; 3]);
    /// The creature's id (+4).
    fn id_of(&self, c: &Self::Creature) -> u32;
    /// The creature is the module's now (the host keeps it).
    fn keep(&mut self, c: Self::Creature);
}

/// The struct id of a limbo creature's element.
pub const LIMBO_CREATURE_STRUCT: u32 = 4;

/// CSWSModule::LoadLimboCreatures(gff, top, from_save).
pub fn load_limbo_creatures<H: LimboCreatures + ?Sized>(h: &mut H, from_save: u32) {
    let Some(elements) = h.elements() else { return };
    for (e, kind) in elements.into_iter().flatten() {
        if kind != LIMBO_CREATURE_STRUCT {
            continue;
        }
        let id = h.object_id(e);
        let Some(mut c) = h.new_creature(id) else { continue };
        if !h.load_creature(&mut c, e, from_save) {
            h.delete(c);
            continue;
        }
        if from_save != 0 {
            h.mark_spawned(&mut c);
        }
        for label in ["XPosition", "YPosition", "ZPosition"] {
            h.read_float(e, label);
        }
        let o = [h.read_float(e, "XOrientation"), h.read_float(e, "YOrientation"), h.read_float(e, "ZOrientation")];
        h.set_orientation(&mut c, o);
        let id = h.id_of(&c);
        add_to_limbo(h, id);
        h.keep(c);
    }
}

#[cfg(test)]
mod tests;
