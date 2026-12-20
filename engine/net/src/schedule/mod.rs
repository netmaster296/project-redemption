//! The per-player GameObjUpdate scheduler: SendServerToPlayerGameObjUpdate, and
//! the steps it runs.
//!
//! - [`visible`]: which objects a player's update considers and in what order (the visibility
//! step, the sort and its category ).
//! - [`compare`]: an object's mask against the player's last-update object (LUO) and the store
//! after the record went out, for every object type.
//! - [`party`]: the party stage, where the dead
//! member's repeating hit points are.
//! - [`update_player`]: the frame's control flow over [`UpdateWorld`]: the stage order, the
//! 2000-byte cutoff, the trailer and the send.
//!
//! - [`player`]: the player's own compare and store with their
//! helpers (the 'I' record's mask).
//! - [`standalone`]: every address above, for tools/progress.py.
//!
//! The sheet's store (the 'G', 'S' writer calls it) is `sheet::store` (sweep package
//! srv-cre-stats-rest; net-reference checks it; tsl-rules' stats_lifted.rs counts it). Still the
//! game's (reached through [`UpdateWorld`]): the LUO creation (its replace is the runtime
//! `messages_create`) and the 'U' writer (tsl-net `update`, the runtime objupdate).

pub mod compare;
pub mod equip_compare;
pub mod visible;
pub mod visit;

use crate::ids::PlayerId;

/// The size at which a frame stops taking stages (the constant 2000 keeps in a
/// local): a stage that leaves the message at or past it ends the frame.
pub const CUTOFF: u32 = 2000;
/// The `stages` argument of the trailer.
pub const STAGES: u32 = crate::stages::STAGES;

/// What the frame asks of the server and does to it, in the order does it. The DLL
/// implements it over game memory (the shadow compares its frame and its LUO stores with the
/// game's), tsl-sim over its objects once it has a multi-player model.
///
/// **Where this differs from the first design:** the first draft
/// gave the trait the data of each record (`create_inputs`, `update_inputs`, `luos`, a stage
/// cursor with `set_stage`, `commit(LuoChange)`). the game's frame is a sequence of steps that
/// each append to one open message and check its size, so the trait is the steps: the
/// per-object visit is
/// one method, because the compare and the store write the same LUO the visit read and the
/// record in between reads both. The stage number is the frame's local (`local_4c`), not
/// per-player state; only the creature's outlives it, inside the trailer step. The
/// pure pieces the steps are made of are in [`visible`], [`compare`], [`party`] and the existing
/// `stages`, `update`, `inventory` and `player_update`, each reference-checked on its own.
pub trait UpdateWorld {
    /// CServerExoApp::GetObjectArray is not 0. Without it the call returns 0 and builds nothing.
    fn has_object_array(&mut self) -> bool;
    /// The player's game object (`CSWSPlayer::GetGameObject`) and whether it is in an area
    /// (`CSWSObject::GetArea`).
    fn player_state(&mut self, player: PlayerId) -> PlayerState;
    /// CSWMessage::CreateWriteMessage(0x400, the player's id, 1): the frame is open and empty.
    fn open(&mut self, player: PlayerId);
    /// : the bytes in the open frame.
    fn size(&mut self) -> u32;
    /// : the 'D' records and the LUOs dropped.
    fn delete_stage(&mut self, player: PlayerId);
    /// : the player's own object, visited first.
    fn own_object(&mut self, player: PlayerId);
    /// : the player's 'I' record and the inventory's 'G' records.
    fn inventory_stage(&mut self, player: PlayerId);
    /// : the objects to visit, sorted ([`visible::sort_for_update`]).
    fn sort(&mut self, player: PlayerId) -> Vec<visible::Entry>;
    /// walk is possible: the player's object has an area, or it is a creature and
    /// the module has one.
    fn stage_area(&mut self, player: PlayerId) -> bool;
    /// CGameObjectArray::GetGameObject succeeds for the id.
    fn object_exists(&mut self, id: crate::ids::ServerId) -> bool;
    /// : one object's visit.
    fn visit(&mut self, player: PlayerId, id: crate::ids::ServerId);
    /// : the character sheet's compare and, when it found something, its record.
    fn sheet_stage(&mut self, player: PlayerId);
    /// : the party stage ([`party::stage`]).
    fn party_stage(&mut self, player: PlayerId);
    /// : the 'W' trailer ([`crate::stages::trailer`]).
    fn trailer(&mut self, player: PlayerId, stage: u32);
    /// : takes the finished frame; None when it can't (the call then returns 0).
    fn finish(&mut self, player: PlayerId) -> Option<Vec<u8>>;
    /// CSWSMessage::SendServerToPlayerMessage(player, 5, 1, bytes, length): returns its result.
    fn deliver(&mut self, player: PlayerId, frame: &[u8]) -> u32;
}

/// What `CSWSPlayer::GetGameObject` and `CSWSObject::GetArea` say of a player.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlayerState {
    pub has_object: bool,
    pub has_area: bool,
}

/// How far a frame got.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    /// The stage number the trailer was given: 0xe when every stage ran, else the stage that
    /// was about to run when the size reached [`CUTOFF`] (the value keeps in
    /// `local_4c`).
    pub stage: u32,
    /// The frame was cut short.
    pub cut: bool,
    /// What returns.
    pub result: u32,
}

/// : builds and sends one player's GameObjUpdate frame.
///
/// The order, with the stage number each sets before it runs: 0 the deleted objects' 'D'
/// records; 1 the player's own object (with an area and an object); 2 the inventory stage (the
/// same); then the sort; 3 the category 1 objects; 4 the character sheet; 6, 7 the categories
/// 3 and 4; 8 the party; 9..13 the categories 5 to 9. After every stage the size is looked at:
/// at [`CUTOFF`] or more the later stages do not run (the sort and the trailer still do). The
/// trailer is given the stage number, 0xe when everything ran.
pub fn update_player(w: &mut impl UpdateWorld, player: PlayerId) -> Frame {
    let state = w.player_state(player);
    if !w.has_object_array() {
        return Frame { stage: 0, cut: false, result: 0 };
    }
    w.open(player);
    let mut stage = 0;
    w.delete_stage(player);
    let mut cut = w.size() >= CUTOFF;
    let in_world = state.has_area && state.has_object;
    if !cut {
        stage = 1;
        if in_world {
            w.own_object(player);
        }
        cut = w.size() >= CUTOFF;
    }
    if !cut {
        stage = 2;
        if in_world {
            w.inventory_stage(player);
        }
        cut = w.size() >= CUTOFF;
    }
    let sorted = w.sort(player);
    let visit_category = |w: &mut dyn UpdateWorld, category: u32| -> bool {
        if !w.stage_area(player) {
            return false;
        }
        for e in visible::stage_entries(&sorted, category) {
            if w.object_exists(e.id) {
                w.visit(player, e.id);
                if w.size() >= CUTOFF {
                    return true;
                }
            }
        }
        false
    };
    // Stage 3: the first category.
    if !cut {
        stage = 3;
        cut = visit_category(w, 1);
    }
    if !cut {
        stage = 4;
        w.sheet_stage(player);
        cut = w.size() >= CUTOFF;
    }
    for &(number, category) in &[(6u32, 3u32), (7, 4)] {
        if !cut {
            stage = number;
            cut = visit_category(w, category);
        }
    }
    if !cut {
        stage = 8;
        w.party_stage(player);
        cut = w.size() >= CUTOFF;
    }
    for &(number, category) in &[(9u32, 5u32), (10, 6), (11, 7), (12, 8), (13, 9)] {
        if !cut {
            stage = number;
            cut = visit_category(w, category);
        }
    }
    if !cut {
        stage = STAGES;
    }
    w.trailer(player, stage);
    let result = match w.finish(player) {
        None => 0,
        Some(frame) if frame.is_empty() => 1,
        Some(frame) => w.deliver(player, &frame),
    };
    Frame { stage, cut, result }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::ServerId;
    use visible::Entry;

    /// A world that logs every step and grows the frame by a fixed amount per step.
    #[derive(Default)]
    struct Log {
        steps: Vec<String>,
        size: u32,
        grow: u32,
        state: PlayerState,
        entries: Vec<Entry>,
        no_array: bool,
        no_area: bool,
        missing: Vec<u32>,
    }

    impl Log {
        fn step(&mut self, s: impl Into<String>) {
            self.steps.push(s.into());
            self.size += self.grow;
        }
    }

    impl UpdateWorld for Log {
        fn has_object_array(&mut self) -> bool {
            !self.no_array
        }
        fn player_state(&mut self, _: PlayerId) -> PlayerState {
            self.state
        }
        fn open(&mut self, _: PlayerId) {
            self.steps.push("open".into());
        }
        fn size(&mut self) -> u32 {
            self.size
        }
        fn delete_stage(&mut self, _: PlayerId) {
            self.step("delete");
        }
        fn own_object(&mut self, _: PlayerId) {
            self.step("own");
        }
        fn inventory_stage(&mut self, _: PlayerId) {
            self.step("inventory");
        }
        fn sort(&mut self, _: PlayerId) -> Vec<Entry> {
            self.steps.push("sort".into());
            self.entries.clone()
        }
        fn stage_area(&mut self, _: PlayerId) -> bool {
            !self.no_area
        }
        fn object_exists(&mut self, id: ServerId) -> bool {
            !self.missing.contains(&id.0)
        }
        fn visit(&mut self, _: PlayerId, id: ServerId) {
            self.step(format!("visit {}", id.0));
        }
        fn sheet_stage(&mut self, _: PlayerId) {
            self.step("sheet");
        }
        fn party_stage(&mut self, _: PlayerId) {
            self.step("party");
        }
        fn trailer(&mut self, _: PlayerId, stage: u32) {
            self.steps.push(format!("trailer {stage}"));
        }
        fn finish(&mut self, _: PlayerId) -> Option<Vec<u8>> {
            Some(vec![0; self.size as usize])
        }
        fn deliver(&mut self, _: PlayerId, frame: &[u8]) -> u32 {
            self.steps.push(format!("deliver {}", frame.len()));
            7
        }
    }

    fn entry(id: u32, category: u32) -> Entry {
        Entry { id: ServerId(id), distance: 1.0, category }
    }

    #[test]
    fn a_whole_frame_runs_every_stage_in_order() {
        let mut w = Log { state: PlayerState { has_object: true, has_area: true }, entries: vec![entry(1, 1), entry(2, 4), entry(3, 1), entry(4, 9)], grow: 10, ..Default::default() };
        let f = update_player(&mut w, PlayerId(1));
        assert_eq!(f, Frame { stage: 0xe, cut: false, result: 7 });
        assert_eq!(w.steps, ["open", "delete", "own", "inventory", "sort", "visit 1", "visit 3", "sheet", "visit 2", "party", "visit 4", "trailer 14", "deliver 90"]);
        // A frame with nothing in it is not sent, and the call returns 1.
        let mut w = Log { state: PlayerState { has_object: true, has_area: true }, ..Default::default() };
        assert_eq!(update_player(&mut w, PlayerId(1)).result, 1);
        assert!(!w.steps.iter().any(|s| s.starts_with("deliver")));
    }

    #[test]
    fn a_frame_stops_at_the_cutoff_and_the_trailer_says_where() {
        let mut w = Log { state: PlayerState { has_object: true, has_area: true }, entries: vec![entry(1, 1), entry(2, 1), entry(3, 4)], grow: 900, ..Default::default() };
        let f = update_player(&mut w, PlayerId(1));
        // delete 900, own 1800, inventory 2700: past the cutoff after stage 2; the sort and the
        // trailer still run, no category does.
        assert_eq!(f, Frame { stage: 2, cut: true, result: 7 });
        assert_eq!(w.steps, ["open", "delete", "own", "inventory", "sort", "trailer 2", "deliver 2700"]);
        // The cutoff inside a category: after the visit that reaches it.
        let mut w = Log { state: PlayerState { has_object: true, has_area: true }, entries: vec![entry(1, 1), entry(2, 1), entry(3, 1)], grow: 400, ..Default::default() };
        let f = update_player(&mut w, PlayerId(1));
        assert_eq!(f.stage, 3);
        assert!(f.cut);
        assert_eq!(w.steps.iter().filter(|s| s.starts_with("visit")).count(), 2);
        assert_eq!(w.steps.last().unwrap(), "deliver 2000");
    }

    #[test]
    fn a_player_with_no_area_gets_no_own_object_and_no_inventory() {
        let mut w = Log { state: PlayerState { has_object: true, has_area: false }, entries: vec![entry(1, 1)], no_area: true, grow: 10, ..Default::default() };
        let f = update_player(&mut w, PlayerId(1));
        assert_eq!(f.stage, 0xe);
        assert_eq!(w.steps, ["open", "delete", "sort", "sheet", "party", "trailer 14", "deliver 30"]);
    }

    #[test]
    fn missing_objects_are_skipped_and_nothing_without_the_array_is_built() {
        let mut w = Log { state: PlayerState { has_object: true, has_area: true }, entries: vec![entry(1, 1), entry(2, 1)], missing: vec![1], ..Default::default() };
        update_player(&mut w, PlayerId(1));
        assert_eq!(w.steps.iter().filter(|s| s.starts_with("visit")).collect::<Vec<_>>(), ["visit 2"]);
        let mut w = Log { no_array: true, ..Default::default() };
        assert_eq!(update_player(&mut w, PlayerId(1)), Frame { stage: 0, cut: false, result: 0 });
        assert!(w.steps.is_empty());
    }
}
