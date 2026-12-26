//! The area at run time: its AIUpdate (the weather roll, the heartbeat), SetCurrentWeather
//! PlayVisualEffect, the creatures moved out of a door's or placeable's way, a
//! head's creatures marked and the small fields (the pending transition, the sun
//! fog colour, RestrictMode, the stealth XP, the dirt, the mines, the client area).

use super::list::{self, Objects};
use super::{Unknown, at};

/// The roll's countdown after a roll (ms) and the heartbeat's interval.
pub const WEATHER_ROLL_MS: u32 = 300_000;
pub const HEARTBEAT_MS: u32 = 6000;
/// The weather types.
pub const RAIN: u8 = 1;
pub const SNOW: u8 = 2;
/// "No weather".
pub const NONE: u8 = 0xff;
/// The radius PlayVisualEffect adds to the 2DA's.
pub const VFX_REACH: f32 = 250.0;
/// margin and the ComputeSafeLocation range it uses
pub const CLEAR_MARGIN: f64 = 3.0;
pub const CLEAR_RANGE: f32 = 10.0;

/// The area's bytes and DWORDs, as these functions read and write them.
pub trait Fields {
    fn byte(&self, at: usize) -> u8;
    fn set_byte(&mut self, at: usize, value: u8);
    fn field(&self, at: usize) -> u32;
    fn set_field(&mut self, at: usize, value: u32);
}

/// What SetCurrentWeather asks of the server.
pub trait Weather: Fields {
    /// The players SetCurrentWeather sends to: CServerExoApp::GetPlayerList's nodes (none
    /// without a list), each with a player whose game object (CSWSPlayer::GetGameObject) has an
    /// area (CSWSObject::GetArea) whose id is this area's, in the list's order.
    fn players_here(&mut self) -> Vec<u32>;
    /// CSWSMessage::SendServerToPlayerArea_Weather(player, type, started, chance).
    fn send_weather(&mut self, player: u32, kind: u8, started: u32, chance_rain: u8);
}

/// What AIUpdate asks of the server besides SetCurrentWeather's.
pub trait Update: Weather {
    /// GetWorldTimer and GetWorldTime: (day, time of day in ms).
    fn world_time(&mut self) -> (u32, u32);
    /// CWorldTimer::SubtractWorldTimes(a, b): (days, ms), or None where it answers -1 (b after
    /// a), which leaves its out-parameters as they were.
    fn subtract_world_times(&mut self, a: (u32, u32), b: (u32, u32)) -> Option<(u32, u32)>;
    /// The C runtime's rand.
    fn rand(&mut self) -> i32;
    fn run_heartbeat(&mut self);
}

/// CSWSArea::SetCurrentWeather(type, started).
pub fn set_current_weather<H: Weather + ?Sized>(h: &mut H, kind: u8, started: u32) {
    let (mut kind, mut started) = (kind, started);
    if kind == NONE {
        let sent = h.byte(at::WEATHER_SENT);
        if sent == h.byte(at::WEATHER) {
            return;
        }
        if h.field(at::FLAGS) & 1 != 0 {
            h.set_byte(at::WEATHER, NONE);
            if sent == RAIN {
                (kind, started) = (RAIN, 0);
            } else if sent == SNOW {
                (kind, started) = (SNOW, 0);
            }
        } else if sent == RAIN {
            (kind, started) = if h.byte(at::WEATHER) == SNOW { (SNOW, 1) } else { (RAIN, 0) };
        } else if sent == SNOW {
            (kind, started) = if h.byte(at::WEATHER) == RAIN { (RAIN, 1) } else { (SNOW, 0) };
        }
    }
    let chance = h.byte(at::CHANCE_RAIN);
    for player in h.players_here() {
        h.send_weather(player, kind, started, chance);
    }
    let sent = if started == 0 { 0 } else { kind };
    h.set_byte(at::WEATHER_SENT, sent);
}

/// The weather roll, given `r = rand % 100` and the chance and type that decide.
fn roll<H: Update + ?Sized>(h: &mut H, r: i32, chance: u8, kind: u8) -> bool {
    if r < chance as i32 {
        if h.field(at::WEATHER_STARTED) == 0 {
            h.set_byte(at::WEATHER, kind);
            h.set_field(at::WEATHER_STARTED, 1);
            return true;
        }
    } else if h.field(at::WEATHER_STARTED) != 0 {
        h.set_byte(at::WEATHER, kind);
        h.set_field(at::WEATHER_STARTED, 0);
        return true;
    }
    false
}

/// CSWSArea::AIUpdate: 1 when the heartbeat's 6000 ms had passed (its script run unless it was
/// the area's first), else 0.
pub fn ai_update<H: Update + ?Sized>(h: &mut H) -> Result<u32, Unknown> {
    let now = h.world_time();
    let last = (h.field(at::UPDATE_DAY), h.field(at::UPDATE_TIME));
    // : written by SubtractWorldTimes only when it succeeds.
    let mut elapsed_span = h.subtract_world_times(now, last);
    h.set_field(at::UPDATE_DAY, now.0);
    h.set_field(at::UPDATE_TIME, now.1);
    if h.byte(at::WEATHER_OVERRIDE) == NONE && h.field(at::FLAGS) & 1 == 0 {
        let timer = h.field(at::WEATHER_TIMER);
        if timer == 0 {
            let r = h.rand() % 100;
            let changed = [(at::CHANCE_RAIN, RAIN), (at::CHANCE_SNOW, SNOW), (at::CHANCE_LIGHTNING, RAIN)]
                .into_iter()
                .find(|&(chance, _)| h.byte(chance) > 0)
                .is_some_and(|(chance, kind)| {
                    let chance = h.byte(chance);
                    roll(h, r, chance, kind)
                });
            if changed {
                let (kind, started) = (h.byte(at::WEATHER), h.field(at::WEATHER_STARTED));
                set_current_weather(h, kind, started);
            }
            h.set_field(at::WEATHER_TIMER, WEATHER_ROLL_MS);
        } else {
            let elapsed = elapsed_span
                .map(|(days, ms)| if days > 0 { u32::MAX } else { ms })
                .ok_or(Unknown("AIUpdate's countdown after a SubtractWorldTimes that refused: an uninitialized local"))?;
            // `cmp timer, ms; ja` then the subtraction, else 0.
            h.set_field(at::WEATHER_TIMER, timer.saturating_sub(elapsed));
        }
    }
    let heartbeat = (h.field(at::HEARTBEAT_DAY), h.field(at::HEARTBEAT_TIME));
    if let Some(d) = h.subtract_world_times(now, heartbeat) {
        elapsed_span = Some(d);
    }
    let since = elapsed_span.ok_or(Unknown("AIUpdate's heartbeat after two SubtractWorldTimes that refused: an uninitialized local"))?;
    if since.0 == 0 && since.1 < HEARTBEAT_MS {
        return Ok(0);
    }
    if h.field(at::HEARTBEAT_DAY) != 0 || h.field(at::HEARTBEAT_TIME) != 0 {
        h.run_heartbeat();
    }
    h.set_field(at::HEARTBEAT_DAY, now.0);
    h.set_field(at::HEARTBEAT_TIME, now.1);
    Ok(1)
}

fn r(x: f64) -> f32 {
    x as f32
}
fn w(x: f32) -> f64 {
    x as f64
}

/// What PlayVisualEffect asks of the server besides the list's.
pub trait VisualEffects: Objects {
    /// C2DA::GetFLOATEntry(visualeffects.2da, row, "RADIUS"): what it
    /// writes (the column's default or 0 for a row or column it lacks).
    fn vfx_radius(&self, row: u16) -> f32;
    /// SendServerToPlayerArea_VisualEffect(the id's client object, vfx, position).
    fn send_visual_effect(&mut self, id: u32, vfx: u16, position: [f32; 3]);
}

/// CSWSArea::PlayVisualEffect(vfx, position).
pub fn play_visual_effect<H: VisualEffects + ?Sized>(h: &mut H, vfx: u16, position: [f32; 3]) {
    let radius = r(w(h.vfx_radius(vfx)) + w(VFX_REACH));
    let low = r(w(position[0]) - w(radius));
    let high = r(w(position[0]) + w(radius));
    let Some(mut i) = list::first_object_indice_by_x(h, low.to_bits()) else { return };
    while i < h.count() {
        let id = h.id_at(i);
        i += 1;
        let Some(found) = h.object(id) else { continue };
        if found.kind <= super::kind::LAST_NON_OBJECT {
            continue;
        }
        let at = found.position.map(f32::from_bits);
        // `fld x; fld high; fcompp; test ah, 5; jp`: on unless high is before it.
        if high < at[0] {
            return;
        }
        if !h.client_object(found.id) {
            continue;
        }
        let d: [f32; 3] = std::array::from_fn(|k| r(w(at[k]) - w(position[k])));
        let squared = r(w(d[0]) * w(d[0]) + w(d[1]) * w(d[1]) + w(d[2]) * w(d[2]));
        let reach = r(w(radius) * w(radius));
        // `fld squared; fld reach; fcompp; test ah, 1; jne`: skipped when reach is below it (or
        // unordered).
        if reach >= squared {
            h.send_visual_effect(found.id, vfx, position);
        }
    }
}

/// A creature finds (GetCreatureByGameObjectID): its position and its
/// CPathfindInformation, as the host knows them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Standing {
    pub id: u32,
    pub position: [f32; 3],
}

/// What asks of the server besides the list's.
pub trait OutOfTheWay: Objects {
    /// CServerExoApp::GetCreatureByGameObjectID(id).
    fn creature(&self, id: u32) -> Option<Standing>;
    /// CSWSArea::TestSafeLocationPoint(&position, the creature's CPathfindInformation).
    fn test_safe_location_point(&mut self, creature: &Standing, position: [f32; 3]) -> bool;
    /// GetDoorByGameObjectID(object) and on it (None: no door).
    fn door_nearest_point(&mut self, object: u32, position: [f32; 3]) -> Option<[f32; 3]>;
    /// GetPlaceableByGameObjectID(object) and CSWSPlaceable::GetNearestActionPoint(&position).
    fn placeable_nearest_action_point(&mut self, object: u32, position: [f32; 3]) -> Option<[f32; 3]>;
    /// CSWSArea::ComputeSafeLocation(&target, 10.0, the creature's CPathfindInformation, 0,
    /// &target): the place it found (its out-parameter written only then).
    fn compute_safe_location(&mut self, creature: &Standing, target: [f32; 3]) -> Option<[f32; 3]>;
    /// CSWSObject::SetPosition(&place, 1, 1, 0) on the creature.
    fn set_position(&mut self, creature: &Standing, place: [f32; 3]);
}

/// normalize over vector_magnitude: the sum of squares z*z + (y*y +
/// x*x) stored as a float before the sqrt (stored), (1, 0, 0) under 1e-9, else each part times
/// the stored reciprocal. tsl-walkmesh's geometry.rs `normalize` is the checked original.
fn normalize(v: [f32; 3]) -> [f32; 3] {
    let length = r(w(r(w(v[2]) * w(v[2]) + (w(v[1]) * w(v[1]) + w(v[0]) * w(v[0])))).sqrt());
    if w(length) < 1e-9 {
        return [1.0, 0.0, 0.0];
    }
    let inverse = r(1.0 / w(length));
    v.map(|c| r(w(inverse) * w(c)))
}

pub fn clear_the_way<H: OutOfTheWay + ?Sized>(h: &mut H, p: [f32; 3], low: [f32; 3], high: [f32; 3], object: u32, near: bool) {
    let start = r(w(low[0]) - CLEAR_MARGIN);
    let mut i = list::first_object_indice_by_x(h, start.to_bits()).unwrap_or(0);
    if h.count() <= 0 {
        return;
    }
    while i < h.count() {
        let id = h.id_at(i);
        i += 1;
        let Some(c) = h.creature(id) else { continue };
        let pos = c.position;
        // `fld (high.x + 3); fld x; fcompp; test ah, 1; jne`: on while x is before it.
        let end = r(w(high[0]) + CLEAR_MARGIN);
        #[allow(clippy::neg_cmp_op_on_partial_ord)]
        if !(pos[0] < end || pos[0].is_nan() || end.is_nan()) {
            return;
        }
        // `test ah, 0x41; jnp`: past low.y - 3 (or unordered); `test ah, 1; jne`: before
        // high.y + 3 (or unordered).
        let (bottom, top) = (r(w(low[1]) - CLEAR_MARGIN), r(w(high[1]) + CLEAR_MARGIN));
        #[allow(clippy::neg_cmp_op_on_partial_ord)]
        let inside = !(pos[1] <= bottom) && !(pos[1] >= top);
        if !inside {
            continue;
        }
        if h.test_safe_location_point(&c, pos) {
            continue;
        }
        let mut target = [0.0f32; 3];
        if near {
            if let Some(t) = h.door_nearest_point(object, pos) {
                target = t;
            } else if let Some(t) = h.placeable_nearest_action_point(object, pos) {
                target = t;
            }
        } else {
            let away = normalize(std::array::from_fn(|k| r(w(pos[k]) - w(p[k]))));
            // operator* is a + b, computed as b + a.
            target = std::array::from_fn(|k| r(w(away[k]) + w(pos[k])));
        }
        if let Some(place) = h.compute_safe_location(&c, target) {
            h.set_position(&c, place);
        }
    }
}

/// What asks of the server besides the list's.
pub trait Heads: Objects {
    fn creature_appearance(&self, id: u32) -> Option<u16>;
    /// C2DA::GetINTEntry(appearance.2da, row, "NORMALHEAD"): what it writes.
    fn normal_head(&self, appearance: u16) -> i32;
    /// The creature's = 1.
    fn mark_head(&mut self, id: u32);
}

pub fn mark_heads<H: Heads + ?Sized>(h: &mut H, head: i32) {
    let mut i = 0;
    while i < h.count() {
        let id = h.id_at(i);
        if let Some(appearance) = h.creature_appearance(id)
            && h.normal_head(appearance) == head
        {
            h.mark_head(id);
        }
        i += 1;
    }
}

/// What NoNonWalkPolys hands on.
pub trait Walk {
    /// CSWSArea::NoNonWalkPolysDetailed(a, b, x, y, z, d, &report, 0, 0, 0, e, f) (tsl-walkmesh's
    /// `no_non_walk_polys_detailed`): its answer; the report is NoNonWalkPolys' own local.
    #[allow(clippy::too_many_arguments)]
    fn no_non_walk_polys_detailed(&mut self, a: u32, b: u32, floats: [u32; 3], d: u32, e: u32, f: u32) -> u32;
}

#[allow(clippy::too_many_arguments)]
pub fn no_non_walk_polys<H: Walk + ?Sized>(h: &mut H, a: u32, b: u32, floats: [u32; 3], d: u32, e: u32, f: u32) -> u32 {
    let quiet = floats.map(|x| if f32::from_bits(x).is_nan() { x | 0x0040_0000 } else { x });
    h.no_non_walk_polys_detailed(a, b, quiet, d, e, f)
}

// --- the small fields ------------------------------------------------------------------------

pub fn next_transition_pending_id<H: Fields + ?Sized>(h: &mut H) -> u8 {
    let mut id = h.byte(at::TRANS_NEXT_ID).wrapping_add(1);
    h.set_byte(at::TRANS_NEXT_ID, id);
    if id == 0 {
        id = 1;
        h.set_byte(at::TRANS_NEXT_ID, id);
    }
    id
}

/// The client half SetTransitionPending switches.
pub trait Input {
    /// CClientExoApp::SetInputActive(active, keep).
    fn set_input_active(&mut self, active: u32, keep: u32);
}

pub fn set_transition_pending<H: Fields + Input + ?Sized>(h: &mut H, pending: u32, id: u8) {
    h.set_field(at::TRANS_PENDING, pending);
    h.set_byte(at::TRANS_CURRENT_ID, id);
    if pending == 0 {
        h.set_input_active(1, 0);
    } else {
        h.set_input_active(0, 1);
    }
}

fn fistp_truncate(x: f64) -> i32 {
    if x.is_nan() || x >= 2147483648.0 || x <= -2147483649.0 {
        i32::MIN
    } else {
        x.trunc() as i32
    }
}

pub fn set_sun_fog_color<H: Fields + ?Sized>(h: &mut H, color: [f32; 3]) {
    let byte = |c: f32| fistp_truncate(w(c) * 255.0) as u8 as u32;
    let (red, green, blue) = (byte(color[0]), byte(color[1]), byte(color[2]));
    h.set_field(at::SUN_FOG_COLOR, blue << 16 | green << 8 | red);
}

/// The party table, for the restriction's unstealth and the stealth XP.
pub trait Party {
    /// CSWPartyTable::UnstealthParty(1).
    fn unstealth_party(&mut self);
    /// CServerExoApp::GetPartyTable answering a table.
    fn has_party_table(&self) -> bool;
    /// on the party table.
    fn give_party_xp(&mut self, xp: u32);
    /// CClientExoApp::GetInGameGui and, when it answers one, on it.
    fn stealth_xp_feedback(&mut self, xp: u32);
    /// CServerExoApp::GetCreatureByGameObjectID(id) answering a creature.
    fn is_creature(&self, id: u32) -> bool;
}

pub fn set_restrict_mode<H: Fields + Party + ?Sized>(h: &mut H, mode: u32) {
    if mode != 0 && h.field(at::RESTRICT_MODE) != mode {
        h.unstealth_party();
    }
    h.set_field(at::RESTRICT_MODE, mode);
}

pub fn set_stealth_xp_max<H: Fields + ?Sized>(h: &mut H, max: u32) {
    if max < h.field(at::STEALTH_XP_CURRENT) {
        h.set_field(at::STEALTH_XP_CURRENT, max);
    }
    h.set_field(at::STEALTH_XP_MAX, max);
}

pub fn set_stealth_xp_current<H: Fields + ?Sized>(h: &mut H, current: u32) {
    let max = h.field(at::STEALTH_XP_MAX);
    h.set_field(at::STEALTH_XP_CURRENT, if max < current { max } else { current });
}

pub fn award_stealth_xp<H: Fields + Party + ?Sized>(h: &mut H, creature: u32) {
    if !h.is_creature(creature) || h.field(at::STEALTH_XP_ENABLED) == 0 || h.field(at::STEALTH_XP_CURRENT) == 0 {
        return;
    }
    if h.has_party_table() {
        let xp = h.field(at::STEALTH_XP_CURRENT);
        h.give_party_xp(xp);
    }
    let xp = h.field(at::STEALTH_XP_CURRENT);
    h.stealth_xp_feedback(xp);
    set_stealth_xp_current(h, 0);
    h.set_field(at::STEALTH_XP_ENABLED, 0);
}

pub fn set_dirty_argb<H: Fields + ?Sized>(h: &mut H, i: i32, v: u32) {
    h.set_field(at::DIRTY_ARGB.wrapping_add((i as usize).wrapping_mul(4)), v);
}
pub fn set_dirty_size<H: Fields + ?Sized>(h: &mut H, i: i32, v: u32) {
    h.set_field(at::DIRTY_SIZE.wrapping_add((i as usize).wrapping_mul(4)), v);
}
pub fn set_dirty_formula<H: Fields + ?Sized>(h: &mut H, i: i32, v: i32) {
    let v = match v {
        1 => 0,
        0 => 1,
        v => v,
    };
    h.set_field(at::DIRTY_FORMULA.wrapping_add((i as usize).wrapping_mul(4)), v as u32);
}
pub fn set_dirty_func<H: Fields + ?Sized>(h: &mut H, i: i32, v: u32) {
    h.set_field(at::DIRTY_FUNC.wrapping_add((i as usize).wrapping_mul(4)), v);
}

pub trait Mines: Fields {
    /// Entry `i` of the trap list.
    fn trap_at(&self, i: i32) -> u32;
    fn trigger(&self, id: u32) -> Option<(u32, u32)>;
}

/// CSWSArea::GetNumMinesSetByPlayerParty: the traps that are mines the party
/// set, counted in a byte (the answer's upper bytes are the loop counter's: callers read al).
pub fn num_mines_set_by_player_party<H: Mines + ?Sized>(h: &H) -> u8 {
    let mut n = 0u8;
    let mut i = 0;
    while i < h.field(at::TRAP_COUNT) as i32 {
        if let Some((trap, by_party)) = h.trigger(h.trap_at(i))
            && trap != 0
            && by_party != 0
        {
            n = n.wrapping_add(1);
        }
        i += 1;
    }
    n
}

/// CSWSArea::GetPlayerCanSetMines: fewer than 15 set.
pub fn player_can_set_mines<H: Mines + ?Sized>(h: &H) -> bool {
    num_mines_set_by_player_party(h) < 0xf
}

/// The client's area lookup makes.
pub trait ClientArea: Fields {
    /// CClientExoAppInternal::ServerToClientObjectId(the area's id) and on it: the
    /// client's area (0 for none).
    fn client_area_of(&mut self, id: u32) -> u32;
    /// on the client's area.
    fn attach(&mut self, client_area: u32);
}

/// : the client's area, looked up (and attached) the first time.
pub fn client_area<H: ClientArea + ?Sized>(h: &mut H) -> u32 {
    if h.field(at::CLIENT_AREA) == 0 {
        let id = h.field(at::ID);
        let client = h.client_area_of(id);
        h.set_field(at::CLIENT_AREA, client);
        if client != 0 {
            h.attach(client);
        }
    }
    h.field(at::CLIENT_AREA)
}

pub fn set_client_area<H: Fields + ?Sized>(h: &mut H, client: u32) {
    h.set_field(at::CLIENT_AREA, client);
}
pub fn clear_client_area<H: Fields + ?Sized>(h: &mut H) {
    h.set_field(at::CLIENT_AREA, 0);
}

#[cfg(test)]
mod tests;
