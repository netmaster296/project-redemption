//! OnPanelAdded settles two words of the map screen before it shows it:
//! - `reason`, the strref of why the Hawk cannot be reached, and a flag word:
//! bit 0 "allowed" starts set and the reason 0. The area's flag (the area cannot be left by
//! this: nonzero) clears it with the reason 0x9633 ("That function is unavailable at this time.")
//! the party apart (`CSWParty::IsPartyTogether` false) clears it with 0x9634 ("You must rejoin your party
//! first."); and any creature in the area with a reputation toward the player of 10 or less (the game's
//! `< 0xb`) that is in a party member's visible list with the seen bit clears it with 0x963e ("That cannot be
//! done while there are enemies nearby."), the first of these found for the rest of the walk.
//! - bit 1 is "allowed" and the party table's nonzero (the Hawk can be gone to).

// The cores are standalone ahead of the play loop and the screens that will call them; the tests use them all.
#![allow(dead_code)]

/// The script ReturnToEbonHawk runs.
pub const SCRIPT: &str = "k_sup_gohawk";
/// The strref when the reason is 0 and bit 1 is clear.
pub const UNAVAILABLE: u32 = 0x9633;
pub const APART: u32 = 0x9634;
pub const ENEMIES: u32 = 0x963e;

/// What OnPanelAdded reads of the game.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct World {
    /// The area's word.
    pub area_locked: bool,
    /// CSWParty::IsPartyTogether.
    pub together: bool,
    /// Some creature of the area is hostile (reputation below 11 toward a party member) and seen by that member.
    pub enemy_sees: bool,
    /// The party table's.
    pub hawk: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub reason: u32,
    pub flags: u32,
}

impl State {
    pub fn allowed(&self) -> bool {
        self.flags & 1 != 0
    }
    pub fn can_return(&self) -> bool {
        self.flags & 2 != 0
    }
}

/// The constructor's values (reason 0, both bits set) and OnPanelAdded's walk over `world`.
pub fn state(world: World) -> State {
    let mut s = State { reason: 0, flags: 3 };
    if world.area_locked {
        s.reason = UNAVAILABLE;
        s.flags &= !1;
    } else {
        s.reason = 0;
        s.flags |= 1;
    }
    if s.allowed() && !world.together {
        s.reason = APART;
        s.flags &= !1;
    }
    if s.allowed() && world.enemy_sees {
        s.flags &= !1;
        s.reason = ENEMIES;
    }
    let both = s.allowed() && world.hawk;
    s.flags = s.flags & !2 | u32::from(both) << 1;
    s
}

/// OnPanelAdded's reads over the simulation (the map screen's `opened`): the area's DisableTransit (tsl-world's
/// `disable_transit`), IsPartyTogether (the party's creatures all at 1 hit point or more, as tsl-sim's event handlers
/// answer it), the seen-hostile scan and the Ebon Hawk switch (SetReturnStrref's first word, tsl-sim's
/// `return_strref`, the party table's ).
///
/// The scan as the engine walks it: the least `x - spot distance` over the party's creatures (from
/// FLT_MAX; each a float), then the area's objects from the first whose x is that or more (GetFirstObjectIndiceByX over
/// the area's x-sorted list), each creature against each party member: the member's reputation with it at 10 or less
/// and the creature's visible list holding the member with the seen bit. The spot distance is the creature's
/// (tsl-world's `primary_range`): GetSpotCheckDistance's answer out of combat (in combat a creature that is not the
/// player's takes ranges.2da row 18, not modelled here).
pub fn world_of(r: &tsl_sim::script::Runner) -> World {
    let server = &r.server;
    let party = &server.party.creatures;
    let together = !party.iter().any(|&id| r.creature_of(id).is_some_and(|c| (c.data.object.current_hit_points() as i32) < 1));
    let mut least = f32::MAX;
    for &id in party {
        if let Some(c) = r.creature_of(id) {
            let d = f64::from(c.data.object.position()[0]) - f64::from(f32::from_bits(c.data.primary_range));
            if f64::from(least) > d {
                least = d as f32;
            }
        }
    }
    let mut enemy_sees = false;
    if let Some(area) = server.area.as_ref() {
        let mut ids: Vec<u32> = area.objects.keys().map(|k| k.0).collect();
        ids.sort();
        for id in ids {
            let Some(other) = r.creature_of(id) else { continue };
            if other.data.object.position()[0] < least {
                continue;
            }
            for &m in party {
                if r.creature_of(m).is_none() {
                    continue;
                }
                let hostile = r.reputation(m, id).is_some_and(|v| v <= 10);
                let seen = server.state(id).is_some_and(|s| s.perception.visible.iter().any(|e| e.id == m && e.seen()));
                if hostile && seen {
                    enemy_sees = true;
                }
            }
        }
    }
    World { area_locked: server.area_header.disable_transit != 0, together, enemy_sees, hawk: server.return_strref[0] != 0 }
}

/// The party table's PT_DISABLEMAP (+600, the LBL_STATIC picture) of the save the simulation loaded: LoadTableInfo
/// (tsl-world's PartyTable::load) reads it from the cost multipliers' last element. tsl-sim does not answer the
/// DisableMap routine, so a script's change in the session is not seen; no save, 0.
pub fn map_disabled(r: &tsl_sim::script::Runner) -> bool {
    let server = &r.server;
    let Some(dir) = server.save_dir.as_ref() else { return false };
    let Ok(bytes) = std::fs::read(dir.join(tsl_formats::save::PARTY_FILE)) else { return false };
    let Some(file) = tsl_world::gff::File::new(&bytes) else { return false };
    let base_items = tsl_formats::ResType::from_extension("2da")
        .and_then(|t| server.resman.read("baseitems", t).ok().flatten())
        .and_then(|b| tsl_formats::twoda::TwoDA::parse(&b).ok())
        .map_or(0, |t| t.row_labels.len());
    let mut table = tsl_world::save::party::PartyTable::default();
    table.load(&file, 0, base_items);
    table.disable_map != 0
}

/// What the button and the callback ask of the in-game GUI, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// The message box: its text, `SetAllowCancel`, and whether ReturnToEbonHawk is its callback.
    Box { strref: u32, cancel: bool, callback: bool },
    /// CSWGuiManager::AddPanel(box, 1, 1).
    Show,
    /// The in-game GUI's.
    ScriptFlag(bool),
    /// : the named script run without an owner.
    Run(&'static str),
}

pub fn pressed(mut s: State, confirm: u32) -> Vec<Effect> {
    if !s.can_return() {
        if s.reason == 0 {
            s.reason = UNAVAILABLE;
        }
        vec![Effect::Box { strref: s.reason, cancel: false, callback: false }, Effect::Show]
    } else {
        vec![Effect::Box { strref: confirm, cancel: true, callback: true }, Effect::Show]
    }
}

/// ReturnToEbonHawk: `ok` is the box's ` & 1`, `dismissed` what DismissInGameGUI answered.
pub fn return_to_ebon_hawk(ok: bool, dismissed: bool) -> Vec<Effect> {
    if ok && dismissed {
        vec![Effect::ScriptFlag(true), Effect::Run(SCRIPT), Effect::ScriptFlag(false)]
    } else {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FREE: World = World { area_locked: false, together: true, enemy_sees: false, hawk: true };

    /// OnPanelAdded three tests, each only while the earlier ones left bit 0 set, and bit 1 last.
    #[test]
    fn the_reason_is_the_first_test_that_fails() {
        assert_eq!(state(FREE), State { reason: 0, flags: 3 });
        assert_eq!(state(World { area_locked: true, ..FREE }), State { reason: 0x9633, flags: 0 });
        // Apart: 0x9634; both apart and enemies seen shows the first, apart.
        assert_eq!(state(World { together: false, enemy_sees: true, ..FREE }), State { reason: 0x9634, flags: 0 });
        assert_eq!(state(World { enemy_sees: true, ..FREE }), State { reason: 0x963e, flags: 0 });
        // A locked area is not looked past: the later tests do not run, so the reason stays 0x9633.
        assert_eq!(state(World { area_locked: true, together: false, enemy_sees: true, hawk: false }).reason, 0x9633);
        // No Hawk to go to: allowed (bit 0), but bit 1 clear.
        assert_eq!(state(World { hawk: false, ..FREE }), State { reason: 0, flags: 1 });
    }

    /// : the reason (0x9633 if there is none) without a cancel, or the confirm with the callback.
    #[test]
    fn the_button_warns_or_asks() {
        let blocked = state(World { together: false, ..FREE });
        assert_eq!(pressed(blocked, 0x1234), vec![Effect::Box { strref: 0x9634, cancel: false, callback: false }, Effect::Show]);
        let no_hawk = state(World { hawk: false, ..FREE });
        assert_eq!(pressed(no_hawk, 0x1234), vec![Effect::Box { strref: 0x9633, cancel: false, callback: false }, Effect::Show]);
        assert_eq!(pressed(state(FREE), 0x1234), vec![Effect::Box { strref: 0x1234, cancel: true, callback: true }, Effect::Show]);
    }

    /// ReturnToEbonHawk runs k_sup_gohawk between the flag's two writes, and only after OK and a dismissal.
    #[test]
    fn the_callback_runs_the_script_in_the_flags_brackets() {
        assert_eq!(return_to_ebon_hawk(true, true), vec![Effect::ScriptFlag(true), Effect::Run("k_sup_gohawk"), Effect::ScriptFlag(false)]);
        assert!(return_to_ebon_hawk(false, true).is_empty());
        assert!(return_to_ebon_hawk(true, false).is_empty());
    }
}
