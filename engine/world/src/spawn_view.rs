//! tsl-rules' round 13 of the effect handlers (effect_spawn.rs: 79 and its removal, 87, the force
//! jump's 102 and 103, the summon and the party creature) over tsl-world's rules view. The
//! view holds creatures, not the area: what the plans ask of the area's walkmesh and of the
//! creatures' inventories comes from the simulation as `SpawnFacts` (None: those plans are Left, and
//! the view answers them as unmodelled handlers where it does so); what they do to the world beyond
//! the creatures' fields is recorded in `CombatRecord::spawn_calls` and `spawn_events` for the
//! simulation to carry out (tsl-sim's spawn.rs, through tsl-rules' `SpawnWorld`).

use std::collections::HashMap;

/// ComputeSafeLocation(point, range, the walker's path, straight) in the simulation's area: None
/// where it can't answer, else what the game's would.
pub type SafeLocation<'a> = Box<dyn Fn([f32; 3], f32, u32, u32) -> Option<Option<[f32; 3]>> + 'a>;
/// ComputeHeight(point, flag, 0, 0).
pub type Height<'a> = Box<dyn Fn([f32; 3], u32) -> Option<f32> + 'a>;
/// CServerExoApp::TestSafeLocation(creature, point).
pub type TestSafe<'a> = Box<dyn Fn(u32, [f32; 3]) -> Option<bool> + 'a>;

/// What round 13's plans ask that the view's creatures don't hold.
pub struct SpawnFacts<'a> {
    /// The id of the area the simulation runs (GetAreaByGameObjectID finds only it).
    pub area: u32,
    pub safe_location: SafeLocation<'a>,
    pub height: Height<'a>,
    pub test_safe: TestSafe<'a>,
    /// The creatures' right-hand items (inventory slot 0x10): creature id to the item's id.
    pub right_hands: HashMap<u32, Option<u32>>,
    pub items: HashMap<u32, (bool, u32)>,
    /// The client party's limit for type 89 (the game's 3).
    pub party_limit: i32,
}

impl crate::rules_view::RulesView<'_> {
    /// The facts, Left without them.
    pub(crate) fn spawn_facts(&self) -> tsl_rules::Answer<&SpawnFacts<'_>> {
        self.spawns.as_ref().ok_or(tsl_rules::Left)
    }
}
