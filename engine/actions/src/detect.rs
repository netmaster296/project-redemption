//! ( on the creature, CSWSCreature::AIUpdate's search for mines and
//! traps, ai_update.rs `AiCall::SearchForTraps`), standalone over [`Detect`], every read, roll and
//! call in the engine's order:
//!
//! - not already in the object's detected list and trapped (= 1)
//! - the squared distance (nearest point for a trigger, position for others) at most the range
//! - its reputation toward the creature under 90 and its faction not the creature's
//! - the roll plus GetSkillRank(3) (Awareness) at least the DC, or already detected (= 1)
//! - a trigger not yet detected first broadcasts feedback (kind 0x13)
//! - then the party (all party members) or the creature alone is added to the detected list.
//! 3. Due, the time is kept in /.

use crate::field::Field;

/// CSWSCreature::GetDetectMode: 2 while the server animation is 10000
/// and the detect mode byte isn't 1, else the byte.
pub fn detect_mode(animation: u32, mode: u8) -> u8 {
    if animation == 10000 && mode != 1 { 2 } else { mode }
}

/// The fields reads and writes.
pub mod field {
    use crate::field::Field;
    /// CGameObject +4.
    pub const ID: Field = Field::creature(0x04);
    pub const ANIMATION: Field = Field::creature(0xd8);
    pub const DETECT_MODE: Field = Field::creature_byte(0x510);
    pub const SEARCH_DAY: Field = Field::creature(0x3b4);
    pub const SEARCH_MS: Field = Field::creature(0x3b8);
    /// : a party member (the whole client party is added).
    pub const PARTY_MEMBER: Field = Field::creature(0x11ac);
    /// : -5 to the roll (a creature that isn't the client's PC).
    pub const SNEAKING: Field = Field::creature(0x11bc);
    pub const IS_PC: Field = Field::stats(0x6c);
    pub const FACTION: Field = Field::stats(0x78);
}

/// The three kinds of trapped object, in the order tested.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Trap {
    Trigger,
    Door,
    Placeable,
}

/// The kinds in the order each object is tried.
pub const TRAPS: [Trap; 3] = [Trap::Trigger, Trap::Door, Trap::Placeable];

/// The search periods and ranges (squared metres): mode 0, and any other mode.
pub const PERIOD: u32 = 3000;
pub const PERIOD_DETECTING: u32 = 100;
pub const RANGE: f32 = 9.0;
pub const RANGE_DETECTING: f32 = 400.0;
/// GetSkillRank(3, 0, 0): Awareness.
pub const SKILL_AWARENESS: u8 = 3;
/// A trap object's reputation toward the creature at this or above hides it.
pub const FRIENDLY: i32 = 0x5a;

/// What calls besides the reads, in its order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DetectCall {
    /// CServerExoApp::GetServerAIMaster's = 1.
    AiMasterBusy,
    /// (area broadcast, kind 0x13): object 0 the creature, 1 the trigger
    /// integer 0 the roll, 1 the rank, 2 the DC.
    Feedback { trigger: u32, roll: i32, rank: i32, dc: i32 },
    /// CExoArrayList<unsigned long>::AddUnique(id) on the object's detected list.
    AddUnique { object: u32, kind: Trap, id: u32 },
}

/// What reads and asks.
pub trait Detect {
    fn get(&mut self, f: Field) -> u32;
    fn set(&mut self, f: Field, value: u32);
    fn world_time(&mut self) -> (u32, u32);
    fn subtract_world_times(&mut self, a: (u32, u32), b: (u32, u32)) -> Option<(u32, u32)>;
    fn has_area(&mut self) -> bool;
    fn area_count(&mut self) -> i32;
    fn area_id_at(&mut self, index: i32) -> u32;
    fn object_exists(&mut self, id: u32) -> bool;
    fn is_trap(&mut self, id: u32, kind: Trap) -> bool;
    fn roll_d10(&mut self) -> u16;
    fn client_creature(&mut self) -> Option<(u32, u8)>;
    fn nearest_point(&mut self, trigger: u32, at: [f32; 3]) -> [f32; 3];
    fn detected_count(&mut self, object: u32, kind: Trap, id: u32) -> i32;
    fn trapped(&mut self, object: u32, kind: Trap) -> u32;
    fn position(&mut self, object: u32) -> [f32; 3];
    fn own_position(&mut self) -> [f32; 3];
    fn reputation(&mut self, object: u32, toward: u32) -> i32;
    fn trap_faction(&mut self, object: u32, kind: Trap) -> u32;
    fn skill_rank(&mut self, skill: u8) -> i8;
    fn detect_dc(&mut self, object: u32, kind: Trap) -> i32;
    fn detected(&mut self, object: u32, kind: Trap) -> u32;
    fn client_party_count(&mut self) -> i32;
    fn client_party_id(&mut self, index: i32) -> u32;
    fn call(&mut self, call: DetectCall);
}

fn stealth_penalty<W: Detect + ?Sized>(w: &mut W) -> bool {
    let client = w.client_creature();
    if w.get(field::IS_PC) == 1
        && let Some((mode, sneaking)) = client
        && mode == 1
    {
        return sneaking != 0;
    }
    w.get(field::SNEAKING) != 0
}

/// : periodic Awareness check against traps/mines in the area.
#[allow(clippy::neg_cmp_op_on_partial_ord)]
pub fn search_for_traps<W: Detect + ?Sized>(w: &mut W) -> tsl_rules::Answer<()> {
    use field::*;
    let now = w.world_time();
    let last = (w.get(SEARCH_DAY), w.get(SEARCH_MS));
    let since = w.subtract_world_times(now, last).ok_or(tsl_rules::Left)?;
    let mode = detect_mode(w.get(ANIMATION), w.get(DETECT_MODE) as u8);
    let (period, range) = if mode == 0 { (PERIOD, RANGE) } else { (PERIOD_DETECTING, RANGE_DETECTING) };
    if since.1 < period {
        return Ok(());
    }
    w.call(DetectCall::AiMasterBusy);
    if w.has_area() {
        let me = w.get(ID);
        let at = w.own_position();
        let party = w.get(PARTY_MEMBER);
        let mut i = 0;
        while i < w.area_count() {
            let id = w.area_id_at(i);
            i += 1;
            if !w.object_exists(id) {
                continue;
            }
            let mode = detect_mode(w.get(ANIMATION), w.get(DETECT_MODE) as u8);
            let searching = mode == 1 || {
                let again = detect_mode(w.get(ANIMATION), w.get(DETECT_MODE) as u8);
                again == 2
            };
            let mut roll = w.roll_d10() as i32;
            if searching {
                roll += 10;
            }
            if stealth_penalty(w) {
                roll -= 5;
            }
            for kind in TRAPS {
                if !w.is_trap(id, kind) {
                    continue;
                }
                let nearest = (kind == Trap::Trigger).then(|| w.nearest_point(id, at));
                if w.detected_count(id, kind, me) != 0 || w.trapped(id, kind) != 1 {
                    continue;
                }
                let spot = match nearest {
                    Some(p) => p,
                    None => w.position(id),
                };
                let d = [at[0] - spot[0], at[1] - spot[1], at[2] - spot[2]].map(f64::from);
                let squared = ((d[0] * d[0] + d[1] * d[1]) + d[2] * d[2]) as f32;
                if !(squared <= range) {
                    continue;
                }
                if w.reputation(id, me) >= FRIENDLY {
                    continue;
                }
                if w.trap_faction(id, kind) == w.get(FACTION) {
                    continue;
                }
                let total = w.skill_rank(SKILL_AWARENESS) as i32 + roll;
                if total < w.detect_dc(id, kind) && w.detected(id, kind) != 1 {
                    continue;
                }
                if kind == Trap::Trigger && w.detected(id, kind) == 0 {
                    let rank = w.skill_rank(SKILL_AWARENESS) as i32;
                    let dc = w.detect_dc(id, kind);
                    w.call(DetectCall::Feedback { trigger: id, roll, rank, dc });
                }
                if party == 1 {
                    let mut k = 0;
                    while k < w.client_party_count() {
                        let member = w.client_party_id(k);
                        w.call(DetectCall::AddUnique { object: id, kind, id: member });
                        k += 1;
                    }
                } else {
                    w.call(DetectCall::AddUnique { object: id, kind, id: me });
                }
            }
        }
    }
    w.set(SEARCH_DAY, now.0);
    w.set(SEARCH_MS, now.1);
    Ok(())
}

#[cfg(test)]
#[path = "detect_tests.rs"]
mod tests;
