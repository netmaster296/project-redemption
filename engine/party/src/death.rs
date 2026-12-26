//! `CServerExoAppInternal::TempDeathUpdate`, MainLoop's check of the party's
//! temporary death: with every character of the client's party down the game is over; with some
//! down and no hostile creature that sees a party member near for five seconds, the fallen get up
//! (a resurrection effect where a safe location within 5 m puts them) and anyone more than 40 m
//! from the leader is brought to their follow position (unless the party is in solo mode).

use crate::{Answer, Character, World, at, int};

pub const LAST_TIME: usize = 0;
pub const HOSTILE_CHECK: usize = 1;
pub const DOWN_TIME: usize = 2;
/// How often the hostiles are looked for, and how long the party must be down without one.
pub const HOSTILE_INTERVAL_MS: u32 = 1000;
pub const GET_UP_MS: u32 = 5000;
/// Reputation at or below this is hostile.
pub const HOSTILE_REPUTATION: i32 = 10;
/// The safe location's search radius, and the distance (squared) a member is brought back from.
pub const SAFE_RADIUS: f32 = 5.0;
pub const TOO_FAR_SQUARED: f64 = 1600.0;

/// A character is down: a party member at 0 hit points or less.
fn down<W: World + ?Sized>(w: &W, id: u32) -> Answer<bool> {
    Ok(w.party_member(id) != 0 && w.current_hit_points(id)? <= 0)
}

/// What TempDeathUpdate did, for the shadow's comparison and the tests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// The checks ran (the game isn't over, the area is ready, no modal GUI).
    pub ran: bool,
    pub any_down: bool,
    pub all_down: bool,
    /// The game over was called.
    pub game_over: bool,
    /// The fallen got up (the 5 s were up).
    pub got_up: bool,
}

/// TempDeathUpdate.
pub fn temp_death_update<W: World + ?Sized>(w: &mut W) -> Answer<Outcome> {
    let mut out = Outcome::default();
    if w.game_over() {
        return Ok(out);
    }
    if w.area_not_ready() || w.gui_modal_count() > 0 {
        // Keep LAST_TIME synced while paused, in a modal GUI, or transitioning areas so
        // pause/menu duration does not leak into the next active frame's `delta`.
        let now = w.timer_ms();
        w.set_death_clock(LAST_TIME, now);
        return Ok(out);
    }
    out.ran = true;
    let now = w.timer_ms();
    let delta = now.wrapping_sub(w.death_clock(LAST_TIME));
    w.set_death_clock(LAST_TIME, now);
    let mut any_down = false;
    let mut all_down = true;
    let mut active_count = 0usize;
    let mut no_hostile = true;
    // The last server creature the loop found (the game's local, kept across slots).
    let mut last: Option<u32> = None;
    let count = w.party_count();
    // The server creatures the client-party loop saw (a guest's creature among them is counted once).
    let mut seen: Vec<u32> = Vec::new();
    let mut slot = 0;
    while slot < count {
        match w.party_character(slot) {
            Character::None => {}
            Character::NoServer => {
                active_count += 1;
                last = None;
                all_down = false;
            }
            Character::Server(id) => {
                active_count += 1;
                last = Some(id);
                seen.push(id);
                if down(w, id)? {
                    any_down = true;
                } else {
                    all_down = false;
                }
            }
        }
        slot += 1;
    }
    // The guests' characters (coop_party_rules): the host's client party no longer holds them.
    // They are down or standing like the party's own, and a standing one keeps the game going.
    let guests = w.guest_characters();
    for &id in &guests {
        if seen.contains(&id) || !w.creature_exists(id) {
            continue;
        }
        active_count += 1;
        if last.is_none() {
            last = Some(id);
        }
        if down(w, id)? {
            any_down = true;
        } else {
            all_down = false;
        }
    }
    let all_down = active_count > 0 && all_down;
    out.any_down = any_down;
    out.all_down = all_down;
    if all_down {
        w.game_over_now();
        out.game_over = true;
        return Ok(out);
    }
    if any_down {
        let clock = w.death_clock(HOSTILE_CHECK).wrapping_add(delta);
        w.set_death_clock(HOSTILE_CHECK, clock);
        if clock > HOSTILE_INTERVAL_MS {
            w.set_death_clock(HOSTILE_CHECK, 0);
            if let Some(member) = last
                && let Some(area) = w.area_of(member)
            {
                let objects = w.area_objects(area)?;
                for object in objects {
                    if w.is_creature(object) && w.party_member(object) == 0 && w.reputation(object, member)? <= HOSTILE_REPUTATION && w.sees_party_member(object)? {
                        no_hostile = false;
                    }
                    if !no_hostile {
                        break;
                    }
                }
            }
        }
    }
    let down_time = if no_hostile && any_down { w.death_clock(DOWN_TIME).wrapping_add(delta) } else { 0 };
    w.set_death_clock(DOWN_TIME, down_time);
    if down_time <= GET_UP_MS {
        return Ok(out);
    }
    out.got_up = true;
    w.set_death_clock(DOWN_TIME, 0);
    w.set_death_clock(HOSTILE_CHECK, 0);
    let leader_at = match w.party_character(0) {
        Character::Server(id) => Some(w.position(id)),
        _ => None,
    };
    for slot in 0..count {
        let id = match w.party_character(slot) {
            Character::Server(id) => id,
            Character::NoServer | Character::None => continue,
        };
        if down(w, id)? {
            let mut at = w.position(id);
            let from = at;
            w.safe_location(from, SAFE_RADIUS, id, &mut at)?;
            w.set_position(id, at);
            // Mark raiseable BEFORE applying resurrection (apply_resurrection no-ops when not raiseable).
            w.set_raised(id);
            w.apply_resurrection(id);
        }
        if int(w, at::SOLO_MODE) == 0
            && let Some(leader_at) = leader_at
        {
            let p = w.position(id);
            let d = [p[0] - leader_at[0], p[1] - leader_at[1], p[2] - leader_at[2]];
            let squared = ((d[1] as f64 * d[1] as f64 + d[0] as f64 * d[0] as f64) + d[2] as f64 * d[2] as f64) as f32;
            if squared as f64 > TOO_FAR_SQUARED {
                let mut at = w.follow_position(slot);
                let from = at;
                w.safe_location(from, SAFE_RADIUS, id, &mut at)?;
                w.set_position(id, at);
            }
        }
    }
    // The guests' characters get up the same way. They walk where they like, so none is
    // brought back to the leader.
    for &id in &guests {
        if !seen.contains(&id) && w.creature_exists(id) && down(w, id)? {
            let mut at = w.position(id);
            let from = at;
            w.safe_location(from, SAFE_RADIUS, id, &mut at)?;
            w.set_position(id, at);
            w.set_raised(id);
            w.apply_resurrection(id);
        }
    }
    Ok(out)
}
