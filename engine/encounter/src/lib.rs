//! CSWSEncounter's server logic without the game: when an encounter starts, which creatures it
//! picks and where it puts them, how it counts them and when it starts over. Each function is
//! one of the game, written offset for offset and step by step ( has
//! the table), over [`Env`], the calls the engine makes into the rest of the server. tsl-sim
//! implements `Env` over tsl-world; the runtime (legacy-hook's `encounters`) implements it over
//! game memory to check these against the engine.
//!
//! The object is tsl-world's [`Encounter`] (what the loaders read) plus [`Runtime`], the fields
//! only the running encounter has (the spawn list, the creatures inside, the spawn point it is
//! at). Offsets in the comments are the game's `this` offsets.

use tsl_world::Encounter;

pub mod spawn_entry;

/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;

/// A script event's kind that the encounter posts itself: its heartbeat.
pub const EVENT_HEARTBEAT: u16 = 0;
/// OnExhausted's script event (the last of its creatures is gone).
pub const EVENT_EXHAUSTED: u16 = 0x15;

/// The time between two heartbeats, in milliseconds (AIUpdate compares the time part with 5999).
pub const HEARTBEAT_MS: u32 = 6000;

/// The reach of ComputeSafeLocation around a spawn point and of
/// ComputeNonVisibleLocation around the encounter.
pub const SAFE_RANGE: f32 = 20.0;
pub const NON_VISIBLE_RANGE: f32 = 40.0;

/// pi / 2 as the engine holds it: the double of the float pi / 2.
const HALF_PI: f64 = 1.570_796_370_506_286_6;

/// the engine would divide by zero (or overrun a buffer): the caller leaves it to the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Declined(pub &'static str);

/// An entry of the spawn list (a 0x28-byte block; only the name, and are read
/// after constructs it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    /// Lowercased, NUL padded.
    pub resref: [u8; 16],
    /// float bits: the CR the chooser copied.
    pub cr: u32,
    /// float bits: what SpawnCreatureFromSpawnList moves between the pools. The chooser
    /// copies the creature list entry's here, the spawn list fill leaves it 0.
    pub pool: u32,
}

/// The fields of CSWSEncounter that tsl-world's loader doesn't hold: the lists it builds as it
/// runs and the counters between frames.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Runtime {
    pub spawn_list: Vec<Slot>,
    /// / : the ids of the hostile creatures inside the shape. (its
    /// capacity, is the encounter's `area_list_max`.)
    pub inside: Vec<u32>,
    /// : set by a scan that found a creature that makes the encounter start.
    pub inside_flag: u32,
    /// : creatures put at the current spawn point, creatures per point
    /// and the point's index.
    pub at_point: u32,
    pub per_point: u32,
    pub point: u32,
    /// float bits: the pool SpawnCreatureFromSpawnList takes from (never below 0).
    pub pool_left: u32,
    /// / : the world time of the last AIUpdate, and the milliseconds since the
    /// one before.
    pub last_update: (u32, u32),
    pub update_ms: u32,
    pub marks: Vec<[u32; 3]>,
}

impl Runtime {
    /// The encounter as the loader leaves it: the SpawnList it read, the
    /// AreaList's ids, the marks 0.
    pub fn new(e: &Encounter) -> Runtime {
        Runtime {
            spawn_list: e.spawn_entries.iter().map(|s| Slot { resref: s.resref, cr: s.cr, pool: 0 }).collect(),
            inside: e.area_list.iter().map(|a| a.unwrap_or(0)).collect(),
            marks: vec![[0; 3]; e.creatures.len()],
            ..Runtime::default()
        }
    }

    /// : whether the id is in the inside list.
    pub fn contains(&self, id: u32) -> bool {
        self.inside.contains(&id)
    }

    /// : appends an id not in the list; a full list (the count at the capacity
    /// `area_list_max`) grows its capacity by 0x10 first.
    pub fn add(&mut self, e: &mut Encounter, id: u32) {
        if self.contains(id) {
            return;
        }
        if self.inside.len() as i32 >= e.area_list_max as i32 {
            e.area_list_max = e.area_list_max.wrapping_add(0x10);
        }
        self.inside.push(id);
    }

    /// : every occurrence of the id out of the list, the others closing up.
    pub fn remove(&mut self, id: u32) {
        self.inside.retain(|&i| i != id);
    }
}

/// What a scan, a spawn and the update ask of the rest of the server: one method per call the
/// exe makes. The implementor knows the encounter it works for.
pub trait Env {
    /// `_rand`: 0 to 0x7fff.
    fn rand(&mut self) -> i32;
    /// CWorldTimer's GetWorldTimer + GetWorldTime: (day, time of day in milliseconds).
    fn world_time(&mut self) -> (u32, u32);
    /// CWorldTimer::SubtractWorldTimes(a, b): (days, milliseconds).
    fn subtract(&mut self, a: (u32, u32), b: (u32, u32)) -> (u32, u32);
    /// CServerAIMaster::AddEventDeltaTime(0, 0, the encounter, the encounter, 10, a script
    /// event of `kind` whose object 0 is the encounter).
    fn post_signal(&mut self, kind: u16);
    /// CSWSObject::RunActions(now) after the update.
    fn run_actions(&mut self, now: (u32, u32));

    /// Whether CSWSObject::GetArea finds the encounter's area.
    fn in_area(&mut self) -> bool;
    fn area_len(&mut self) -> usize;
    fn area_object(&mut self, index: usize) -> u32;
    /// CSWSArea::GetFirstObjectIndiceByX(x): the first index at or past x, if there is one.
    fn first_by_x(&mut self, x: f32) -> Option<usize>;
    /// The area's : how many players it holds.
    fn area_players(&mut self) -> i32;

    /// GetCreatureByGameObjectID(id) and its position (None: not a creature).
    fn creature_position(&mut self, id: u32) -> Option<[f32; 3]>;
    /// CSWSObject::GetAIStateReputation(creature, the encounter's id): 2 is an enemy.
    fn standing(&mut self, creature: u32) -> u8;
    /// The creature's dispatch table (GetDead).
    fn is_dead(&mut self, creature: u32) -> bool;
    /// The creature's stats (a player's creature).
    fn is_player(&mut self, creature: u32) -> bool;
    /// CSWPartyTable::GetIsMember (None: the server has no party table).
    fn party_member(&mut self, id: u32) -> Option<bool>;

    /// `new CSWSCreature(OBJECT_INVALID, 0)` and LoadFromTemplate(resref, 0): the new creature
    /// (None: the load failed and the creature was deleted).
    fn create(&mut self, resref: &[u8; 16]) -> Option<u32>;
    fn bind(&mut self, creature: u32);
    /// The creature's deleting destructor: it never reached the area.
    fn discard(&mut self, creature: u32);
    /// CSWSArea::ComputeSafeLocation(point, range, the creature's path information, 0, out):
    /// its answer. `out` holds the point on entry.
    fn safe_location(&mut self, creature: u32, point: [f32; 3], range: f32, out: &mut [f32; 3]) -> u32;
    /// CSWSArea::ComputeNonVisibleLocation(near, the creature's path information, 0, out,
    /// range): its answer. `out` holds what the caller left in it.
    fn non_visible_location(&mut self, creature: u32, near: [f32; 3], range: f32, out: &mut [f32; 3]) -> u32;
    /// CSWSArea::ComputeHeight(point, 1, 0, 0).
    fn height(&mut self, point: [f32; 3]) -> f32;
    /// : the creature joins the area there.
    fn add_to_area(&mut self, creature: u32, at: [f32; 3]);
    /// CServerAIMaster::SetAILevel(creature, level).
    fn set_ai_level(&mut self, creature: u32, level: u32);
    /// CSWSObject::SetOrientation(direction).
    fn set_orientation(&mut self, creature: u32, direction: [f32; 3]);
}

fn word(bits: u32) -> f32 {
    f32::from_bits(bits)
}

fn wide(v: f32) -> f64 {
    v as f64
}

/// : whether (x, y) is in the encounter's shape, a ray towards -y crossing
/// an odd number of its sides (the same test as CSWSTrigger::InTrigger's; tsl-sim's
/// `subarea::in_polygon` holds the other copy and a test pins them to each other). The points
/// are taken in the order of the index list; an index the loader left unset reads as 0.
#[allow(clippy::neg_cmp_op_on_partial_ord)]
pub fn in_polygon(e: &Encounter, x: f32, y: f32) -> bool {
    let count = e.indices.len();
    let corner = |k: usize| -> [f32; 3] {
        let i = e.indices.get(k).copied().flatten().unwrap_or(0) as usize;
        e.points.get(i).map_or([0.0; 3], |p| p.map(word))
    };
    let mut crossings: u32 = 0;
    for k in 0..count {
        let a = corner(k);
        let b = corner(if k + 1 == count { 0 } else { k + 1 });
        if a[0] != b[0] {
            let slope = ((wide(b[1]) - wide(a[1])) / (wide(b[0]) - wide(a[0]))) as f32;
            let meets = (wide(a[1]) - (wide(a[0]) - wide(x)) * wide(slope)) as f32;
            if y < meets {
                let rise = ((wide(b[1]) - wide(a[1])) as f32).abs();
                let run = ((wide(b[0]) - wide(a[0])) as f32).abs();
                let counts = if !(run < rise) {
                    if a[0] < b[0] { a[0] <= x && b[0] > x } else { b[0] < a[0] && b[0] < x && a[0] >= x }
                } else if a[1] < b[1] {
                    a[1] <= meets && b[1] > meets
                } else {
                    b[1] < a[1] && b[1] < meets && a[1] >= meets
                };
                if counts {
                    crossings += 1;
                }
            }
        }
        if x == b[0] && (y < b[1] || y <= a[1]) {
            crossings += 1;
        }
    }
    crossings % 2 == 1
}

/// : which creatures this start spawns. One `rand` for how many
/// (between the recommended and the maximum), then the creature list (highest CR first): each
/// single-spawn creature once; if any entry isn't single-spawn, each such entry's guaranteed
/// count; and the rest by one `rand` each over the entries that aren't single-spawn.
pub fn choose<E: Env + ?Sized>(e: &Encounter, rt: &Runtime, env: &mut E) -> Result<Vec<Slot>, Declined> {
    let mut out = Vec::new();
    let span = (e.max_creatures as i32).wrapping_sub(e.rec_creatures as i32).wrapping_add(1);
    if span == 0 {
        return Err(Declined("MaxCreatures - RecCreatures + 1 is 0"));
    }
    let mut n = env.rand().wrapping_rem(span).wrapping_add(e.rec_creatures as i32);
    if n <= 0 {
        return Ok(out);
    }
    // the game's output holds MaxCreatures entries.
    if n > e.max_creatures as i32 {
        return Err(Declined("more creatures chosen than MaxCreatures holds"));
    }
    let mark = |i: usize| rt.marks.get(i).copied().unwrap_or([0; 3]);
    let slot = |i: usize| {
        let mut out = spawn_entry::Entry::new();
        out.assign(&spawn_entry::Entry::of_creature(&e.creatures[i], mark(i)));
        out.slot()
    };
    let mut all_single = true;
    for i in 0..e.creatures.len() {
        let c = &e.creatures[i];
        if c.single_spawn == 0 {
            all_single = false;
        }
        if c.single_spawn == 1 && mark(i)[1] == 0 {
            out.push(slot(i));
            n -= 1;
        }
        if n == 0 {
            return Ok(out);
        }
    }
    if all_single {
        return Ok(out);
    }
    for i in 0..e.creatures.len() {
        let c = &e.creatures[i];
        if c.single_spawn == 0 {
            let mut k = 0i32;
            while k < c.guaranteed as i32 {
                out.push(slot(i));
                n -= 1;
                if n == 0 {
                    return Ok(out);
                }
                k += 1;
            }
        }
        if n == 0 {
            return Ok(out);
        }
    }
    let rest: Vec<usize> = (0..e.creatures.len()).filter(|&i| e.creatures[i].single_spawn == 0).collect();
    while n > 0 {
        if rest.is_empty() {
            return Err(Declined("no creature to pick from"));
        }
        let at = env.rand().wrapping_rem(rest.len() as i32) as usize;
        out.push(slot(rest[at]));
        n -= 1;
    }
    Ok(out)
}

/// : the spawn list gets the creatures [`choose`] picks (each a new entry with the
/// name and CR, its 0), after any it still holds; with spawn points, the creatures per
/// point is the list's length over the points'.
pub fn fill_spawn_list<E: Env + ?Sized>(e: &Encounter, rt: &mut Runtime, env: &mut E) -> Result<(), Declined> {
    let chosen = choose(e, rt, env)?;
    if chosen.is_empty() {
        return Ok(());
    }
    for c in chosen {
        // A new entry given the chosen one's name (CResRef's operator=) and CR
        // (fld / fstp), appended to the spawn list.
        let mut entry = spawn_entry::Entry::new();
        entry.resref = c.resref;
        entry.cr = tsl_world::area_objects_life::x87(c.cr);
        rt.spawn_list.push(entry.slot());
    }
    if !e.spawn_points.is_empty() {
        rt.per_point = (rt.spawn_list.len() as i32 / e.spawn_points.len() as i32).max(1) as u32;
    }
    Ok(())
}

/// : the creatures that left the shape (or were deleted) come off the inside list; then
/// every creature of the area from the shape's left edge on (the list is sorted by x, so up to
/// its right edge) that is an enemy of the encounter and alive, and is `entering` or inside the
/// shape, goes on it. Such a creature makes `inside_flag` 1 unless the encounter is for players
/// only and the creature is neither a player's nor in the party.
pub fn scan<E: Env + ?Sized>(e: &mut Encounter, rt: &mut Runtime, env: &mut E, entering: u32) {
    if !env.in_area() {
        return;
    }
    rt.inside.retain(|&id| match env.creature_position(id) {
        Some(p) => in_polygon(e, p[0], p[1]),
        None => false,
    });
    let [x_min, x_max, y_min, y_max] = e.bounds.map(word);
    let Some(mut index) = env.first_by_x(x_min) else { return };
    while index < env.area_len() {
        let id = env.area_object(index);
        let Some(p) = env.creature_position(id) else {
            index += 1;
            continue;
        };
        if x_max < p[0] {
            return;
        }
        if env.standing(id) == 2 && !env.is_dead(id) && (id == entering || (y_min <= p[1] && p[1] <= y_max && in_polygon(e, p[0], p[1]))) {
            if !rt.contains(id) {
                rt.add(e, id);
            }
            if e.player_only == 0 || env.is_player(id) || env.party_member(id) == Some(true) {
                rt.inside_flag = 1;
            }
        }
        index += 1;
    }
}

/// : an active encounter that hasn't started scans, and if the scan
/// found a creature, fills its spawn list and starts.
pub fn try_start<E: Env + ?Sized>(e: &mut Encounter, rt: &mut Runtime, env: &mut E, entering: u32) -> Result<(), Declined> {
    if e.active != 0 && e.started != 1 {
        rt.inside_flag = 0;
        scan(e, rt, env, entering);
        if rt.inside_flag == 1 {
            fill_spawn_list(e, rt, env)?;
            e.started = 1;
        }
    }
    Ok(())
}

/// CSWSEncounter::SpawnIfAppropriate(active): the active flag, and with it set a
/// try at starting.
pub fn spawn_if_appropriate<E: Env + ?Sized>(e: &mut Encounter, rt: &mut Runtime, env: &mut E, active: u32) -> Result<(), Declined> {
    e.active = active;
    if active != 0 {
        try_start(e, rt, env, INVALID)?;
    }
    Ok(())
}

/// Mark an encounter exhausted: post `EVENT_EXHAUSTED`, stamp the reset clock if resetting,
/// clear single-spawn marks, and deactivate until reset or script reactivation.
fn exhaust<E: Env + ?Sized>(e: &mut Encounter, rt: &mut Runtime, env: &mut E) -> Result<(), Declined> {
    env.post_signal(EVENT_EXHAUSTED);
    if e.reset == 1 {
        let now = env.world_time();
        (e.last_spawn_day, e.last_spawn_time) = now;
    }
    for m in rt.marks.iter_mut() {
        m[2] = 0;
        m[1] = 0;
    }
    spawn_if_appropriate(e, rt, env, 0)?;
    e.started = 0;
    Ok(())
}

/// CSWSEncounter::RemoveFromActiveCreatureCount(rating, keep) (the rating isn't
/// read): one creature fewer; with `keep` 1 that is all. Posts OnExhausted only when BOTH all
/// active creatures are gone AND `rt.spawn_list` is empty (preventing premature/duplicate
/// exhaustion mid-wave).
pub fn remove_from_active<E: Env + ?Sized>(e: &mut Encounter, rt: &mut Runtime, env: &mut E, keep: u32) -> Result<(), Declined> {
    if e.number_spawned == 0 {
        return Ok(());
    }
    e.number_spawned = e.number_spawned.wrapping_sub(1);
    if keep != 1 && e.number_spawned == 0 && rt.spawn_list.is_empty() {
        exhaust(e, rt, env)?;
    }
    Ok(())
}

/// Encounter anchor position for `non_visible_location` fallback: prefers the encounter object's
/// own position when non-zero, else the first spawn point, else the trigger polygon's centroid.
fn fallback_anchor(e: &Encounter) -> [f32; 3] {
    let pos = e.object.position();
    if pos[0] != 0.0 || pos[1] != 0.0 || pos[2] != 0.0 {
        return pos;
    }
    if let Some(p) = e.spawn_points.first() {
        return [word(p[0]), word(p[1]), word(p[2])];
    }
    if !e.points.is_empty() {
        let n = e.points.len() as f64;
        let (mut sx, mut sy, mut sz) = (0.0f64, 0.0f64, 0.0f64);
        for p in &e.points {
            sx += wide(word(p[0]));
            sy += wide(word(p[1]));
            sz += wide(word(p[2]));
        }
        return [(sx / n) as f32, (sy / n) as f32, (sz / n) as f32];
    }
    pos
}

/// CSWSEncounter::SpawnCreatureFromSpawnList: the head of the spawn list becomes a
/// creature, one per call. Guarded on `e.active != 0`. With spawn points the creature goes to
/// the current point (even when `last_entered == INVALID`, rotating after `per_point.max(1)`
/// creatures), within 20 m of it and facing as the point does; without, or when that finds no
/// room, near the encounter out of sight of the players (40 m). A missing/invalid template is
/// popped so it does not head-of-line stall the rest of the wave; a temporary placement failure
/// discards the creature and retries next tick.
pub fn spawn_creature<E: Env + ?Sized>(e: &mut Encounter, rt: &mut Runtime, env: &mut E) -> Result<(), Declined> {
    if e.active == 0 || rt.spawn_list.is_empty() || !env.in_area() {
        return Ok(());
    }
    let points = e.spawn_points.len() as i32;
    let use_points = points > 0;
    let mut direction = [1.0f32, 0.0, 0.0];
    let mut location = [0.0f32; 3];
    if use_points {
        let points_u = points as u32;
        if rt.per_point == 0 {
            rt.per_point = (rt.spawn_list.len() as i32 / points).max(1) as u32;
        }
        if rt.at_point >= rt.per_point {
            rt.point = (rt.point.wrapping_add(1)) % points_u;
            rt.at_point = 0;
        } else if rt.point >= points_u {
            rt.point %= points_u;
        }
        let p = &e.spawn_points[rt.point as usize];
        location = [word(p[0]), word(p[1]), word(p[2])];
        let angle = (HALF_PI - wide(word(p[3]))) as f32;
        let sin = (wide(angle).sin()) as f32;
        let cos = (wide(angle).cos()) as f32;
        direction = normalize([cos, sin, 0.0]);
    }
    let (head, creature) = loop {
        let Some(&head) = rt.spawn_list.first() else {
            // Every remaining entry failed template loading: if all spawned creatures are already
            // gone on a started encounter, complete exhaustion rather than softlocking.
            if e.started == 1 && e.number_spawned == 0 {
                exhaust(e, rt, env)?;
            }
            return Ok(());
        };
        if let Some(creature) = env.create(&head.resref) {
            break (head, creature);
        }
        // Invalid/missing template: drop it instead of head-of-line stalling the entire wave.
        rt.spawn_list.remove(0);
    };
    if use_points {
        rt.at_point = rt.at_point.wrapping_add(1);
    }
    env.bind(creature);
    let mut out = [0.0f32; 3];
    let mut placed: Option<[f32; 3]> = None;
    let mut safe_failed = false;
    if use_points {
        if env.safe_location(creature, location, SAFE_RANGE, &mut out) == 1 {
            placed = Some([out[0], out[1], env.height(out)]);
        } else {
            safe_failed = true;
        }
    }
    if !use_points || safe_failed {
        let near = fallback_anchor(e);
        // Reset sentinel before querying so a failing `non_visible_location` that leaves `out`
        // untouched never places the creature at `(0, 0, 0)` or a stale point.
        out = [-1.0, -1.0, -1.0];
        if env.non_visible_location(creature, near, NON_VISIBLE_RANGE, &mut out) == 1 || out != [-1.0, -1.0, -1.0] {
            placed = Some([out[0], out[1], env.height(out)]);
        }
    }
    let Some(at) = placed else {
        env.discard(creature);
        return Ok(());
    };
    env.add_to_area(creature, at);
    let level = u32::from(env.area_players() > 0);
    env.set_ai_level(creature, level);
    if use_points {
        env.set_orientation(creature, direction);
    }
    e.number_spawned = e.number_spawned.wrapping_add(1);
    let pool = word(head.pool);
    e.spawn_pool_active = ((wide(word(e.spawn_pool_active)) + wide(pool)) as f32).to_bits();
    let taken = (wide(word(rt.pool_left)) - wide(pool)) as f32;
    rt.pool_left = if taken < 0.0 { 0 } else { taken.to_bits() };
    rt.spawn_list.remove(0);
    Ok(())
}

/// normalize: (1, 0, 0) for vectors shorter than 1e-9; else each component times
/// the float 1 / length.
pub fn normalize(v: [f32; 3]) -> [f32; 3] {
    let (x, y, z) = (wide(v[0]), wide(v[1]), wide(v[2]));
    let squares = (z * z + (y * y + x * x)) as f32;
    let length = wide(squares).sqrt() as f32;
    if wide(length) < 1e-9 {
        return [1.0, 0.0, 0.0];
    }
    let inverse = (1.0 / wide(length)) as f32;
    v.map(|c| (wide(inverse) * wide(c)) as f32)
}

/// CSWSEncounter::AIUpdate, every AI frame: a creature from the spawn list; the time
/// since the last update; an encounter that resets (SpawnOption 1, Reset 1) and was exhausted
/// long enough ago (ResetTime seconds, or a day) while it has respawns left (Respawns, -1 for
/// no limit) is turned on again with an empty pool; an active one posts its heartbeat every
/// 6 s (not the first time) and runs its actions.
pub fn ai_update<E: Env + ?Sized>(e: &mut Encounter, rt: &mut Runtime, env: &mut E) -> Result<(), Declined> {
    spawn_creature(e, rt, env)?;
    let now = env.world_time();
    let (_, since_update) = env.subtract(now, rt.last_update);
    let (_, since_heartbeat) = env.subtract(now, (e.heartbeat_day, e.heartbeat_time));
    rt.last_update = now;
    rt.update_ms = since_update;
    if e.spawn_option == 1 && e.reset == 1 && (e.last_spawn_day != 0 || e.last_spawn_time != 0) {
        let (days, ms) = env.subtract(now, (e.last_spawn_day, e.last_spawn_time));
        if e.reset_time.wrapping_mul(1000) <= ms || days != 0 {
            let limited = (e.current_spawns as i32) < (e.respawns as i32);
            if limited || e.respawns as i32 == -1 {
                e.current_spawns = e.current_spawns.wrapping_add(1);
                e.last_spawn_day = 0;
                e.last_spawn_time = 0;
                spawn_if_appropriate(e, rt, env, 1)?;
                rt.pool_left = 0;
                e.spawn_pool_active = 0;
            }
        }
    }
    if e.active != 0 {
        if since_heartbeat > HEARTBEAT_MS - 1 {
            if e.heartbeat_time != 0 {
                env.post_signal(EVENT_HEARTBEAT);
            }
            (e.heartbeat_day, e.heartbeat_time) = now;
        }
        env.run_actions(now);
    }
    Ok(())
}

#[cfg(test)]
mod tests;

pub mod life;
