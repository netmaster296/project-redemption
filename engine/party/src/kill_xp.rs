//! The experience a kill gives (a on the dead creature: CSWSObject's death
//! path calls it) and its amount.
//!
//! : 0 without the first player's creature. That creature's level by experience
//! (the experience table from level 50 down), the creature's challenge rating (truncated) - for a
//! creature out of the party with a MultiplierSet, autobalance.2da's CRMod for the set plus its
//! PCLevelAtSpawn (1 when 0), at least 0 - pick xptable.2da's cell (row the level - 1, at most 30
//! column the rating + 1, at most 31, by index); times npc.2da row 13's PercentXP (a float) / 100.
//!
//! The float steps are the x87's at 53-bit precision, each to f32 (xp.rs).

use crate::table::is_member_creature;
use crate::xp::{ceil, ftol, give_party_xp};
use crate::{Answer, INVALID, Left, Row, TwoDa, World, at, int};

/// npc.2da's rows the two read: PercentXP as an int for the party's share (14), as a float for
/// the amount (13, everyone's).
pub const NPC_ROW_SHARE: i32 = 0xe;
pub const NPC_ROW_ALL: i32 = 0xd;
/// The highest experience-table level the level search starts from.
pub const TOP_LEVEL: u32 = 0x32;
/// The last xptable.2da row and column the amount reads.
pub const LAST_ROW: i32 = 0x1e;
pub const LAST_COLUMN: i32 = 0x1f;
/// A faction the NPC factions' reputation above this doesn't count as an enemy.
pub const HOSTILE_AT_MOST: i32 = 10;
/// The client note's kind.
pub const NOTE_XP: u8 = 3;

/// What the two read and call besides the party table and World's.
pub trait KillXp: World {
    /// CSWSCreature : the PC flag ("dies at -10").
    fn pc_flag(&self, id: u32) -> Answer<u32>;
    /// CSWSCreatureStats : the faction.
    fn stats_faction(&self, id: u32) -> Answer<u32>;
    /// CFactionManager::GetNPCFactionReputation(faction, 0).
    fn npc_faction_reputation(&self, faction: u32) -> Answer<i32>;
    /// CSWSCreatureStats : ChallengeRating (a float's bits).
    fn challenge_rating(&self, id: u32) -> Answer<u32>;
    fn multiplier_set(&self, id: u32) -> Answer<u8>;
    fn pc_level_at_spawn(&self, id: u32) -> Answer<u8>;
    /// C2DA::GetINTEntry(row, "CRMod", &value) on autobalance.2da:
    /// the value when the cell is there (None: the game goes on with an uninitialized local).
    fn crmod(&self, row: i32) -> Answer<Option<i32>>;
    /// C2DA::GetFLOATEntry(row, column, &value) on xptable.2da
    /// value 0.0 before: what it holds after.
    fn xp_table(&self, row: i32, column: i32) -> Answer<f32>;
    fn npc_percent_xp(&self, row: i32) -> Answer<f32>;
    /// CSWSCreature : the object that last hurt it.
    fn last_damager(&self, id: u32) -> Answer<u32>;
    /// CGameObjectArray::GetGameObject(id) finds the object.
    fn game_object_exists(&self, id: u32) -> bool;
    fn trigger_creator(&self, id: u32) -> Answer<Option<u32>>;
    /// (CSWCCMessageData {object 0 the dead creature, object 1 the recipient
    /// integer 0 the amount}) on the recipient (the message to its faction's players near it).
    fn kill_xp_message(&mut self, recipient: u32, creature: u32, xp: i32);
    /// (ServerToClientObjectId(creature), 3, xp): the client's note.
    fn client_xp_note(&mut self, creature: u32, xp: i32);
}

/// : the experience it is worth, as the float it
/// returns (stored as f32 first).
pub fn challenge_xp<W: KillXp + ?Sized>(w: &W, id: u32) -> Answer<f32> {
    let player = w.first_player_object()?;
    if !w.creature_exists(player) {
        return Ok(0.0);
    }
    let xp = w.experience(player);
    // `for (l = 0x32; -1 < l; l--)`: the first level from 50 down whose threshold (unsigned) the
    // experience reaches; without one the game reads an uninitialized local.
    let mut level = None;
    for l in (0..=TOP_LEVEL).rev() {
        if w.experience_for_level(l as u8)? <= xp {
            level = Some(l as i32 + 1);
            break;
        }
    }
    let level = level.ok_or(Left)?;
    // `fld dword [stats + 0x88]; fstp dword; fld; call _ftol2`.
    let mut rating = ftol(f32::from_bits(w.challenge_rating(id)?) as f64);
    let set = w.multiplier_set(id)?;
    if w.party_member(id) == 0 && set != 0 {
        let crmod = w.crmod(set as i32)?.ok_or(Left)?;
        let spawn = w.pc_level_at_spawn(id)?;
        let spawn = if spawn >= 1 { spawn } else { 1 };
        let sum = (spawn as i8 as i32).wrapping_add(crmod);
        rating = if sum < 0 { 0 } else { sum };
    }
    let row = if level - 1 <= LAST_ROW { level - 1 } else { LAST_ROW };
    let column = if rating.wrapping_add(1) <= LAST_COLUMN { rating.wrapping_add(1) } else { LAST_COLUMN };
    let value = w.xp_table(row, column)?;
    let percent = w.npc_percent_xp(NPC_ROW_ALL)?;
    // `fld dword percent; fdiv qword 100.0; fmul dword value; fstp dword`.
    Ok((percent as f64 / 100.0 * value as f64) as f32)
}

/// : the party's experience for the kill, the
/// message and the client's note.
pub fn kill_experience<W: KillXp + ?Sized>(w: &mut W, id: u32) -> Answer<()> {
    if w.pc_flag(id)? != 0 || is_member_creature(w, id) {
        return Ok(());
    }
    let faction = w.stats_faction(id)?;
    if w.npc_faction_reputation(faction)? > HOSTILE_AT_MOST {
        return Ok(());
    }
    let mut scale = 1.0f32;
    let mut xp = challenge_xp(w, id)?;
    let mut percent = 0i32;
    w.twoda_int(TwoDa::Npc, Row::Index(NPC_ROW_SHARE), "PercentXP", &mut percent)?;
    if percent > 0 {
        // `fild members; fild percent; fdiv qword 100.0; fstp dword t; fmul dword t; fadd dword
        // scale; fstp dword scale`, then `fld xp; fmul scale; fstp xp`.
        let members = int(w, at::MEMBER_COUNT);
        let t = (percent as f64 / 100.0) as f32;
        scale = (members as f64 * t as f64 + scale as f64) as f32;
        xp = (xp as f64 * scale as f64) as f32;
    }
    // `fld xp; fstp qword` into ceil, `fstp dword; fld; _ftol2`.
    let amount = ftol(ceil(xp as f64) as f32 as f64);
    give_party_xp(w, amount, 0)?;
    // The killer: the object, a trigger with a creator standing for that creature (when
    // there is one), as a creature.
    let mut killer = None;
    let object = w.last_damager(id)?;
    if w.game_object_exists(object) {
        let mut candidate = Some(object);
        if let Some(creator) = w.trigger_creator(object)?
            && creator != INVALID
        {
            candidate = w.creature_exists(creator).then_some(creator);
        }
        killer = candidate.filter(|&c| w.is_creature(c));
    }
    // The message's amount: the scaled float before its rounding up, truncated.
    let told = ftol(xp as f64);
    match killer {
        Some(k) => w.kill_xp_message(k, id, told),
        None => {
            let player = w.player_creature();
            if w.creature_exists(player) {
                w.kill_xp_message(player, id, told);
            }
        }
    }
    w.client_xp_note(id, amount);
    Ok(())
}

#[cfg(test)]
#[path = "kill_xp_tests.rs"]
mod tests;
