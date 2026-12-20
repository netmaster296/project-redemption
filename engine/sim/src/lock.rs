//! Locks on the simulation's doors and placeables: what the lock handlers read and write
//! (tsl-actions' `lock`, run over the simulation by interact.rs: CSWSObject::AIActionUnlockObject
//! and AIActionLockObject), the unlock DC, and
//! (a key the creature carries, or the lock already as wanted).
//!
//! Not modelled: the client options' difficulty (normal: no adjustment), AutoRemoveKey and the
//! key's feedback.

use tsl_world::ObjectId;

use crate::area::Thing;
use crate::script::Runner;

/// The Security skill's row in skills.2da.
pub const SECURITY_SKILL: usize = 6;

/// A door's or placeable's lock, as the handlers read it.
#[derive(Clone, Debug)]
pub struct Lock {
    pub door: bool,
    pub locked: bool,
    pub key_required: bool,
    pub key_name: Vec<u8>,
    pub trap_flag: bool,
    pub faction: u32,
    /// OpenLockDiff, OpenLockDC, OpenLockDiffMod (a signed byte), CloseLockDC, PCLevelAtSpawn.
    pub open_diff: u8,
    pub open_dc: u8,
    pub open_mod: i8,
    pub close_dc: u8,
    pub level: u8,
}

/// The unlock DC a door or placeable has, as a byte: with
/// OpenLockDiff 4, OpenLockDC plus the difficulty's adjustment (`adjust`: easy -5, normal 0
/// hard 5) when that is above 0 (a door) or at least 0 (a placeable), else 0; otherwise the
/// band 0, 30, 70 or 100 percent (anything else 30), of which only 100 counts (an integer
/// division), times PCLevelAtSpawn plus 7, plus 21, the adjustment and OpenLockDiffMod.
pub fn unlock_dc(lock: &Lock, adjust: i32) -> u8 {
    tsl_world::object_life::unlock_dc(!lock.door, lock.open_dc, lock.open_diff, lock.open_mod as u8, lock.level, adjust)
}

impl Runner {
    /// The lock of a door or placeable (None: the target isn't one).
    pub(crate) fn lock_of(&self, target: u32) -> Option<Lock> {
        Some(match self.thing(target)? {
            Thing::Door(d) => Lock {
                door: true,
                locked: d.locked != 0,
                key_required: d.key_required != 0,
                key_name: d.key_name.clone(),
                trap_flag: d.trap_flag != 0,
                faction: d.faction,
                open_diff: d.open_lock_diff,
                open_dc: d.open_lock_dc,
                open_mod: d.open_lock_diff_mod as i8,
                close_dc: d.close_lock_dc,
                level: d.pc_level_at_spawn,
            },
            Thing::Placeable(p) => Lock {
                door: false,
                locked: p.locked != 0,
                key_required: p.key_required != 0,
                key_name: p.key_name.clone(),
                trap_flag: p.trap_flag != 0,
                faction: p.faction,
                open_diff: p.open_lock_diff,
                open_dc: p.open_lock_dc,
                open_mod: p.open_lock_diff_mod as i8,
                close_dc: p.close_lock_dc,
                level: p.pc_level_at_spawn,
            },
            _ => return None,
        })
    }

    /// A door's or placeable's Locked set.
    pub fn set_locked(&mut self, target: u32, locked: bool) {
        if let Some(area) = self.server.area.as_mut() {
            match area.objects.get_mut(&ObjectId(target)) {
                Some(Thing::Door(d)) => d.locked = locked as u32,
                Some(Thing::Placeable(p)) => p.locked = locked as u32,
                _ => {}
            }
        }
    }

    /// The stats' Security rank (GetSkillRank(6, 0, 0) without its modifiers).
    fn security_rank(&self, id: u32) -> i32 {
        self.creature_of(id).and_then(|c| c.data.stats.rules.skill_ranks.get(SECURITY_SKILL).copied()).unwrap_or(0) as i32
    }

    /// Whether a creature can use the Security skill (a rank above 0; its
    /// class and feat cases aren't modelled).
    pub fn can_use_security(&self, id: u32) -> bool {
        self.security_rank(id) > 0
    }

    /// : the target already locked or unlocked as wanted, or a key
    /// (KeyName) the creature carries - in its inventory or equipment, or the party's items for
    /// a party member - which sets the lock as wanted (AutoRemoveKey and the feedback aren't
    /// modelled). Whether the lock is now as wanted.
    pub(crate) fn unlock_with_key(&mut self, id: u32, target: u32, want_locked: bool) -> bool {
        let Some(lock) = self.lock_of(target) else { return false };
        if lock.locked == want_locked {
            return true;
        }
        if lock.key_name.is_empty() {
            return false;
        }
        let key = lock.key_name.to_ascii_lowercase();
        let mine = self.creature_of(id).is_some_and(|c| c.data.inventory.iter().chain(c.data.equipment.iter().map(|(_, i)| i)).any(|i| i.object.tag.eq_ignore_ascii_case(&key)));
        let party = self.party_member(id) && self.server.party.items.iter().any(|i| i.object.tag.eq_ignore_ascii_case(&key));
        if mine || party {
            self.set_locked(target, want_locked);
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lock(door: bool, diff: u8, dc: u8, modifier: i8, level: u8) -> Lock {
        Lock { door, locked: true, key_required: false, key_name: Vec::new(), trap_flag: false, faction: 0, open_diff: diff, open_dc: dc, open_mod: modifier, close_dc: 0, level }
    }

    #[test]
    fn unlock_dcs_follow_the_bands_and_the_fixed_dc() {
        // A fixed DC: as it is on normal difficulty; a door's 0 stays 0, a placeable's too.
        assert_eq!(unlock_dc(&lock(true, 4, 25, 0, 3), 0), 25);
        assert_eq!(unlock_dc(&lock(true, 4, 3, 0, 3), -5), 0);
        assert_eq!(unlock_dc(&lock(false, 4, 5, 0, 3), -5), 0);
        // Bands: only 100% adds the level's part (an integer division); the modifier is signed.
        assert_eq!(unlock_dc(&lock(true, 0, 0, 0, 3), 0), 21);
        assert_eq!(unlock_dc(&lock(true, 1, 0, 2, 3), 0), 23);
        assert_eq!(unlock_dc(&lock(true, 2, 0, -3, 3), 0), 18);
        assert_eq!(unlock_dc(&lock(true, 3, 0, 0, 3), 0), 31);
        assert_eq!(unlock_dc(&lock(false, 9, 0, 0, 3), 5), 26);
    }
}
