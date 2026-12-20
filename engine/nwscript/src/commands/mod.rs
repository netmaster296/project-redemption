//! Engine functions that read or change the server's state, as engine-agnostic logic: the
//! handlers' rules written
//! against small traits that say what they need in the game's terms. legacy-hook implements
//! the traits over the game's memory (and checks the results live, shadow then replace)
//! tsl-sim implements them over its own world. One copy of each rule runs in both.
//!
//! - `conversation`: ActionStartConversation and BeginConversation over their own environments.
//! - `creature`: the creature handlers over tsl-rules (GetAbilityScore, GetHitDice
//! GetHasSpell, GetSkillRank...).
//! - `effect_constructors`: the Effect* constructors (EffectDamage, EffectLinkEffects
//! SetEffectIcon,...) over tsl-rules' `GameEffect`.
//! - `actions`: action queues: the action types, group numbering, GetCurrentAction and the
//! Action* handlers' tables.
//! - `factions`: reputation (GetReputation, GetIsEnemy...) from the faction matrix.
//! - `globals`: the global variable table (CSWGlobalVariableTable): its hash, lookups and
//! writes.
//! - `dialog`: the VM's script parameters, SetReturnStrref, GetLastSpeaker, GetListenPatternNumber.
//! - `holdings`: GetGold, the stack sizes, and the rules of GiveGoldToCreature / TakeGoldFromCreature.
//! - `creature_routines`, `item_routines`: GetExitingObject, GetHasFeatEffect, SetMaxHitPoints, the
//! attacker walk, the SetEncounter* routines, GetRandomDestination; the items' piece values and
//! GetItemACValue.
//! - `vm_structs`: GetEqualGameDefinedStructure, the VM's comparison of effects, events
//! locations and talents.
//! - `inventory`: GetFirstItemInInventory / GetNextItemInInventory's walk.
//! - `locals`: an object's local booleans and numbers (CSWVarTable).
//! - `random`: the C runtime's rand as Random and the dice use it.
//! - `tags`: the module's tag table (GetObjectByTag, GetWaypointByTag) and where an object
//! goes in it.
//! - `nearest`: the GetNearest* handler's search outward along an area's x-sorted list, and
//! GetNearestCreature's criteria.
//! - `perception`: a creature's last perception and its visible list (GetLastPerceived
//! GetObjectSeen...).
//! - `presentation`: the routines that only reach the client (sound, music, movies, screens, the video
//! effects) or hand it a request: pops, conditions and the request each makes.
//! - `swmg`: InitializeSWMGCommands' registrations (the swoop minigame's routines); `swmg_routines`: their 47 handlers over a `Swmg` trait.
//! - `script_routines`: the handlers that hand a creature, combat or action routine to one or two of
//! the game's functions (ActionUseFeat, GrantFeat, CutsceneMove, ForceHeartbeat, AddMultiClass...).
//! - `combat_routines`, `alignment_routines`, `action_routines`, `mines`: the rest of those handlers (the touch
//! attacks, GetReflexAdjustedDamage, AdjustAlignment, the move-away and follow actions, EventActivateItem
//! CreatureFlourishWeapon, ApplyEffectAtLocation, SpawnMine).
//! - `journal_routines`, `party_routines`, `text_routines`, and the handlers in `holdings` and `factions`
//! (srv-cre-script-routines-party-journal-items): the world journal, the quest removal, experience and
//! picture; the party's members, puppets, leader and table; gold and items; the text, log and misc routines.
//! - here: object types as scripts see them, GetFacing's angle, distances.

pub mod action_routines;
pub mod alignment_routines;
pub mod combat_routines;
pub mod conversation;
pub mod creature;
pub mod creature_routines;
pub mod dialog;
pub mod effect_constructors;
pub mod expression;
pub mod actions;
pub mod factions;
pub mod globals;
pub mod holdings;
pub mod inventory;
pub mod item_routines;
pub mod journal_routines;
pub mod locals;
pub mod mines;
pub mod party_routines;
pub mod nearest;
pub mod perception;
pub mod presentation;
pub mod random;
pub mod script_routines;
pub mod shape;
pub mod tags;
pub mod text_routines;
pub mod vm_structs;

/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;

/// CGameObject's type byte (+8).
pub mod kind {
    pub const MODULE: u8 = 3;
    pub const AREA: u8 = 4;
    pub const CREATURE: u8 = 5;
    pub const ITEM: u8 = 6;
    pub const TRIGGER: u8 = 7;
    pub const PLACEABLE: u8 = 9;
    pub const DOOR: u8 = 10;
    pub const AREA_OF_EFFECT: u8 = 11;
    pub const WAYPOINT: u8 = 12;
    pub const ENCOUNTER: u8 = 13;
    pub const STORE: u8 = 14;
    pub const SOUND: u8 = 16;
    /// Areas, modules and below have no position or hit points (several handlers test
    /// `type > AREA`).
    pub const LAST_WITHOUT_POSITION: u8 = AREA;
}

/// GetObjectType: OBJECT_TYPE_* by the type byte; 0x7fff
/// for other kinds above an area, 0 for areas, modules and below.
pub fn script_object_type(kind: u8) -> i32 {
    match kind {
        0..=4 => 0,
        5 => 1,
        6 => 2,
        7 => 4,
        9 => 0x40,
        10 => 8,
        11 => 0x10,
        12 => 0x20,
        13 => 0x100,
        14 => 0x80,
        16 => 0x200,
        _ => 0x7fff,
    }
}

/// OBJECT_TYPE_* bits and the type bytes they stand for, as the searches test them.
pub const KIND_BITS: [(i32, u8); 10] =
    [(0x1, 5), (0x2, 6), (0x4, 7), (0x8, 10), (0x10, 11), (0x20, 12), (0x40, 9), (0x80, 14), (0x100, 13), (0x200, 16)];
/// OBJECT_TYPE_ALL: these bits take anything.
pub const KINDS_ALL: i32 = 0x7fff;

/// The GetNearest* searches: a type the mask's bits take, or anything for OBJECT_TYPE_ALL.
pub fn kind_in_mask(mask: i32, kind: u8) -> bool {
    KIND_BITS.iter().any(|&(bit, k)| mask & bit != 0 && kind == k) || mask & KINDS_ALL == KINDS_ALL
}

/// GetFirstObjectInArea / GetNextObjectInArea's filter: only the bits (OBJECT_TYPE_ALL is
/// those bits all set, which takes every listed type).
pub fn area_kind_wanted(filter: i32, kind: u8) -> bool {
    KIND_BITS.iter().any(|&(bit, k)| filter & bit != 0 && kind == k)
}

/// pi/180 and 180/pi as the game has them.
pub use crate::builtins::RADIANS_TO_DEGREES;

/// GetFacing's angle from an orientation: atan2 of its y and x (as doubles)
/// rounded to a float and times 180/pi (the game's constant) as a float; plus 360 when the
/// orientation, normalized in the ground plane, points to negative y. None for a NaN
/// orientation (the game's answer then isn't modelled).
pub fn facing([x, y, _]: [f32; 3]) -> Option<f32> {
    if x.is_nan() || y.is_nan() {
        return None;
    }
    let normal = crate::builtins::normalize([x, y, 0.0]);
    let mut angle = ((y as f64).atan2(x as f64) as f32 as f64 * RADIANS_TO_DEGREES) as f32;
    if normal[1] < 0.0 {
        angle = (angle as f64 + 360.0) as f32;
    }
    Some(angle)
}

/// a - b as a float, as the x87 code stores it.
pub fn sub(a: f32, b: f32) -> f32 {
    (a as f64 - b as f64) as f32
}

/// vector_magnitude's sum of squares: z + (y + x) at double precision, stored as a
/// float.
pub fn squares(d: [f32; 3]) -> f32 {
    let [x, y, z] = d.map(f64::from);
    (z * z + (y * y + x * x)) as f32
}

/// dotProd(v, v): (x² + y²) + z² at double precision, stored as a float (the
/// searches rank by it).
pub fn dot_self(v: [f32; 3]) -> f32 {
    let [x, y, z] = v.map(f64::from);
    ((x * x + y * y) + z * z) as f32
}

/// |a - b| as GetDistanceBetween works it out: the difference as floats, the
/// squares summed z + (y + x) at double precision and stored as a float, then sqrt
pub fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d: [f32; 3] = std::array::from_fn(|i| a[i] - b[i]);
    (squares(d) as f64).sqrt() as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn object_types_map_to_script_constants() {
        assert_eq!(script_object_type(5), 1);
        assert_eq!(script_object_type(4), 0);
        assert_eq!(script_object_type(15), 0x7fff);
        assert!(kind_in_mask(0x20, 12) && !kind_in_mask(0x20, 5) && kind_in_mask(KINDS_ALL, 15));
        assert!(area_kind_wanted(KINDS_ALL, 5) && !area_kind_wanted(KINDS_ALL, 15));
    }

    #[test]
    fn facing_and_distance() {
        assert_eq!(facing([1.0, 0.0, 0.0]), Some(0.0));
        assert_eq!(facing([0.0, 1.0, 0.0]), Some(90.0));
        // Negative y: atan2's negative angle plus 360.
        let down = facing([0.0, -1.0, 0.0]).unwrap();
        assert_eq!(down, 270.0);
        assert_eq!(facing([f32::NAN, 0.0, 0.0]), None);
        assert_eq!(distance([3.0, 4.0, 0.0], [0.0, 0.0, 0.0]), 5.0);
    }
}
