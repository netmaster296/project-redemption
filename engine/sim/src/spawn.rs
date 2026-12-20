//! Round 13 of the effect handlers in the simulation (tsl-rules' effect_spawn.rs
//! "The spawns and moves (round 13)"): the facts its plans ask of the area (`facts`: the rooms'
//! ComputeSafeLocation, ComputeHeight and TestSafeLocation with the area's creatures in the way
//! the right hands and their items), and what the view recorded carried out (`apply`) through
//! tsl-rules' `SpawnWorld` (`SimSpawn`), the same code the runtime runs over the game.
//!
//! Modelled: the attackers letting go (tsl-combat's `release_attackers`), the kept last place
//! a move within the area (the position), the jumps' paths
//! and quick walks, the move queued at the front, the creatures made from their templates (the
//! ids they take), the safe location and height they get, the summon's event 0x18 with its data
//! the party creature placed (AddToArea(.., 0, 0)), and its OnSpawn script, the delayed
//! effect events. Not modelled (counted): a move to another area, the items' RemoveItem, AddItem
//! possessor and AddToArea (the simulation's inventories are tsl-items'; the plan's drop point is
//! the record's), SetInParty's party table, the summon's area visual's effect, and the summoned
//! creature itself until its event.

use std::collections::HashMap;

use tsl_rules::effect_spawn::{SpawnCall, SpawnWorld};
use tsl_rules::{Answer, Left, Need};
use tsl_walkmesh::{AreaObjects, Walker};
use tsl_world::ObjectId;
use tsl_world::spawn_view::SpawnFacts;

use crate::area::{Thing, Walkmesh as _};
use crate::events::{Data, ScriptEvent};
use crate::script::{Observer, Runner};

/// The area's objects as a safe location sees them, snapshotted for a view (whose creatures
/// borrow the area's): the list's order, every object's x, the creatures and their walkers.
/// Doors and placeables aren't in the way (their walkmeshes are the area's, as `Crowd`'s).
pub(crate) struct Snapshot {
    list: Vec<u32>,
    x: HashMap<u32, f32>,
    creatures: HashMap<u32, tsl_walkmesh::Creature>,
    walkers: HashMap<u32, Walker>,
}

impl AreaObjects for Snapshot {
    fn count(&self) -> usize {
        self.list.len()
    }
    fn id(&self, index: usize) -> u32 {
        self.list[index]
    }
    fn x(&self, id: u32) -> Option<f32> {
        self.x.get(&id).copied()
    }
    fn creature(&self, id: u32) -> Option<tsl_walkmesh::Creature> {
        self.creatures.get(&id).copied()
    }
    fn no_doors_or_placeables(&self, _: [f32; 3], _: [f32; 3], _: f32, _: f32, _: f32, _: u32) -> tsl_walkmesh::Checked<bool> {
        Ok(true)
    }
    fn no_doors_or_placeables_near(&self, _: [f32; 3], _: [f32; 3], _: f32, _: f32, _: f32) -> tsl_walkmesh::Checked<bool> {
        Ok(true)
    }
}

/// The right hands (creature id to its slot 0x10 item's id) and those items' drop flags.
pub(crate) type Hands = (HashMap<u32, Option<u32>>, HashMap<u32, (bool, u32)>);

/// The snapshot of an area's objects and the right hands (slot 0x10) with their items' flags.
pub(crate) fn snapshot(objects: &HashMap<ObjectId, Thing>, list: &[ObjectId]) -> (Snapshot, Hands) {
    let mut s = Snapshot { list: list.iter().map(|o| o.0).collect(), x: HashMap::new(), creatures: HashMap::new(), walkers: HashMap::new() };
    let mut hands = HashMap::new();
    let mut items = HashMap::new();
    for (id, t) in objects {
        s.x.insert(id.0, t.object().position()[0]);
        if let Thing::Creature(c) = t {
            s.creatures.insert(id.0, tsl_walkmesh::Creature { position: c.data.object.position(), personal_space: c.pathfind.personal_space, passed_over: c.passed_over() });
            s.walkers.insert(id.0, c.pathfind);
            let hand = c.data.equipment.iter().find(|(slot, _)| *slot == tsl_rules::effect_spawn::DISARM_SLOT).map(|(_, item)| item);
            hands.insert(id.0, hand.map(|i| i.object.id.0));
            if let Some(item) = hand {
                items.insert(item.object.id.0, (item.flags & tsl_world::item::flags::DROPABLE != 0, 1));
            }
        }
    }
    (s, (hands, items))
}

/// The facts over the area's rooms and the snapshot.
pub(crate) fn facts<'a>(area: u32, rooms: &'a tsl_walkmesh::Area, objects: Snapshot, hands: HashMap<u32, Option<u32>>, items: HashMap<u32, (bool, u32)>) -> SpawnFacts<'a> {
    let objects = std::rc::Rc::new(objects);
    let (a, b) = (objects.clone(), objects);
    SpawnFacts {
        area,
        safe_location: Box::new(move |point, range, walker, straight| {
            let w = a.walkers.get(&walker)?;
            tsl_walkmesh::compute_safe_location(rooms, &*a, point, range, w, straight != 0, |m| rooms.walk(m)).ok()
        }),
        height: Box::new(move |point, flag| tsl_walkmesh::compute_height(rooms, point, flag != 0, None).ok().map(|h| h.0)),
        test_safe: Box::new(move |id, point| {
            let w = b.walkers.get(&id)?;
            tsl_walkmesh::test_safe_location_point(rooms, &*b, point, w).ok()
        }),
        right_hands: hands,
        items,
        party_limit: tsl_rules::effect_spawn::PARTY_LIMIT,
    }
}

/// tsl-rules' SpawnWorld over the runner.
pub struct SimSpawn<'r, 'o> {
    pub runner: &'r mut Runner,
    pub observer: &'o mut dyn Observer,
    /// The creatures made and not yet in the area.
    pub made: HashMap<u32, tsl_world::Creature>,
}

impl SimSpawn<'_, '_> {
    fn not_modelled(&mut self, what: &str) {
        self.runner.not_modelled(what);
    }
    fn here(&self, area: u32) -> bool {
        area == self.runner.server.area_id()
    }
}

pub const LAST_PLACE: [u16; 5] = [0x350, 0x354, 0x358, 0x35c, 0x360];

impl SpawnWorld for SimSpawn<'_, '_> {
    fn let_go(&mut self, c: u32) -> Answer<()> {
        let done = crate::combat::with_view(self.runner, self.observer, |v| tsl_combat::state::release_attackers(v, ObjectId(c)));
        match done {
            Some(Ok(())) => Ok(()),
            _ => {
                self.not_modelled("(the attackers letting go) where the rules can't run it");
                Ok(())
            }
        }
    }
    fn set_last_place(&mut self, c: u32, area: u32, at: [f32; 3]) -> Answer<()> {
        let values = [area, at[0].to_bits(), at[1].to_bits(), at[2].to_bits(), 0];
        for (offset, value) in LAST_PLACE.iter().zip(values) {
            crate::combat::set_field(self.runner, c, tsl_combat::CreatureField(*offset, 4), value);
        }
        Ok(())
    }
    fn add_to_area(&mut self, c: u32, area: u32, at: [f32; 3]) -> Answer<()> {
        if !self.here(area) {
            self.not_modelled("into another area (round 13's moves)");
            return Ok(());
        }
        if let Some(made) = self.made.remove(&c) {
            for why in crate::creature_ops::place_new_with(self.runner, made, at, 0, 0, |_, _| {}) {
                self.runner.server.warnings.push(format!("the party creature {c:#x}'s AddToArea: {why}"));
            }
            return Ok(());
        }
        // A creature of the area: placed at the point (the rest of AddToArea's work, its subareas
        // and the AI level, isn't modelled for a creature already here).
        match self.runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(c))) {
            Some(Thing::Creature(cr)) => {
                cr.data.object.set_position(at.map(f32::to_bits), false);
                Ok(())
            }
            _ => Err(Left),
        }
    }
    fn placeable_add_to_area(&mut self, p: u32, area: u32, at: [f32; 3]) -> Answer<()> {
        if !self.here(area) {
            self.not_modelled("CSWSPlaceable::AddToArea into another area (79's removal)");
            return Ok(());
        }
        match self.runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(p))) {
            Some(Thing::Placeable(pl)) => {
                pl.object.set_position(at.map(f32::to_bits), false);
                Ok(())
            }
            _ => Err(Left),
        }
    }
    fn remove_item(&mut self, _from: u32, _item: u32) -> Answer<()> {
        self.not_modelled("CSWSCreature::RemoveItem (87's disarm)");
        Ok(())
    }
    fn item_possessor(&mut self, _item: u32, _owner: u32) -> Answer<()> {
        self.not_modelled("(87's item possessor)");
        Ok(())
    }
    fn item_to_area(&mut self, _item: u32, _area: u32, _at: [f32; 3]) -> Answer<()> {
        self.not_modelled("CSWSItem::AddToArea (87's dropped item)");
        Ok(())
    }
    fn item_event(&mut self, creator: u32, item: u32) -> Answer<()> {
        self.runner.server.events.add_delta(&self.runner.server.clock, 0, 0, creator, item, tsl_rules::effect_spawn::ITEM_EVENT, Data::None);
        Ok(())
    }
    fn repository_add(&mut self, _to: u32, _item: u32) -> Answer<(bool, bool)> {
        self.not_modelled("CItemRepository::AddItem (87's disarm into the creator's hands)");
        Ok((true, true))
    }
    /// AddMoveToPointActionToFront as the heads' moves are laid (combat.rs `apply_heads`): the
    /// node's parameter words, the walk target cleared.
    fn move_to_front(&mut self, c: u32, to: [f32; 3], area: u32) -> Answer<()> {
        if self.runner.server.state(c).is_none() {
            return Err(Left);
        }
        let mv = tsl_combat::heads::MoveToFront::new(0xffff, to, area, tsl_rules::game_effect::INVALID, 0, 0.0, 0.0, 0);
        let flags = tsl_nwscript::commands::actions::move_flags(mv.run, mv.client_path, mv.timeout, mv.shorten, mv.formation, mv.bits_7, mv.bit_9, mv.bit_10);
        let params = crate::actions::move_params(mv.point, mv.area, mv.target, flags, mv.range, mv.client_path_id, mv.timeout, mv.offset, mv.timer);
        let m = &mut self.runner.server.state_mut(c).motion;
        m.movement_state = 2;
        m.clear_target();
        self.runner.queue_mut(c).add_to_front(tsl_nwscript::commands::actions::kind::MOVE_TO_POINT, mv.group, params);
        Ok(())
    }
    /// As force push's path (combat.rs): the walker's waypoints, = 0, the movement state
    /// then the quick walk (restart 1).
    fn jump(&mut self, c: u32, points: [f32; 4], state: u32) -> Answer<()> {
        if self.runner.motion_ready(c).is_none() {
            return Err(Left);
        }
        if let Some(p) = self.runner.server.state_mut(c).motion.path.as_mut() {
            crate::walk::set_waypoints(p, &[[points[0], points[1]], [points[2], points[3]]]);
            p.info.set(0x9c, 0);
        }
        self.runner.server.state_mut(c).motion.movement_state = state as i32;
        self.runner.quick_walk(c, 1, self.observer);
        Ok(())
    }
    /// `new CSWSCreature(OBJECT_INVALID, 0)` takes the next id; LoadFromTemplate as CreateObject's
    /// (tsl-world's `create_creature`). Without a template the id is taken and nothing loaded.
    fn make_creature(&mut self, template: Option<&[u8]>, party: bool) -> Answer<u32> {
        let Some(name) = template else { return Ok(self.runner.server.ids.allocate(false).0) };
        let resref = resref_of(name);
        self.runner.server.rules.pc_level = crate::creature_stats::rules_server(self.runner).pc_level;
        let s = &mut self.runner.server;
        let talk = s.talk_table();
        let talk_ref: &dyn tsl_world::loc::Talk = match &talk {
            Some(t) => &**t,
            None => &tsl_world::NoTalk,
        };
        s.sync_effect_counter();
        let (made, _constructed) = tsl_world::git::create_creature(&resref, &mut s.ids, &s.resman, talk_ref, &s.rules);
        s.sync_effect_counter();
        // The game keeps a creature whose template didn't load; tsl-world deletes it.
        let mut c = made.need()?;
        if party {
            // SetInParty(1, 1):; the party table's side isn't modelled.
            c.party_member = 1;
            self.runner.not_modelled("CSWSCreature::SetInParty's party table (89)");
        }
        let id = c.object.id.0;
        self.made.insert(id, c);
        Ok(id)
    }
    fn destroy_made(&mut self, made: u32) -> Answer<()> {
        self.made.remove(&made);
        Ok(())
    }
    fn made_safe_location(&mut self, area: u32, point: [f32; 3], range: f32, made: u32) -> Answer<Option<[f32; 3]>> {
        if !self.here(area) {
            return Err(Left);
        }
        let c = self.made.get(&made).need()?;
        let walker = crate::place::walker(c, &self.runner.server.rules);
        let a = self.runner.server.area.as_ref().need()?;
        a.compute_safe_location(point, range, &walker, false).map_err(|_| Left)
    }
    fn height(&mut self, area: u32, point: [f32; 3], flag: u32) -> Answer<f32> {
        if !self.here(area) {
            return Err(Left);
        }
        let a = self.runner.server.area.as_ref().need()?;
        tsl_walkmesh::compute_height(&a.walkmesh, point, flag != 0, None).map(|h| h.0).map_err(|_| Left)
    }
    /// The visual at the point (the effect's id taken from the counter, as CGameEffect(1) does).
    fn area_visual(&mut self, area: u32, visual: i32, at: [f32; 3], _orientation: [f32; 3]) -> Answer<()> {
        if !self.here(area) {
            return Err(Left);
        }
        self.runner.server.sync_effect_counter();
        let _ = tsl_rules::game_effect::GameEffect::constructed(1, &mut self.runner.server.effect_counter);
        self.runner.server.vfx.at_point(visual, at.map(f32::to_bits));
        Ok(())
    }
    fn queue_summon(&mut self, delay_ms: u32, summoner: u32, at: [f32; 3], made: u32) -> Answer<()> {
        let data = ScriptEvent { floats: at.to_vec(), objects: vec![made], ..ScriptEvent::default() };
        self.runner.server.events.add_delta(&self.runner.server.clock, 0, delay_ms, summoner, summoner, tsl_rules::effect_spawn::SUMMON_EVENT, Data::Script(data));
        if self.made.remove(&made).is_some() {
            self.not_modelled("the summoned creature waiting for its event 0x18 (CSWSCreature's handler)");
        }
        Ok(())
    }
    fn set_made_joined(&mut self, made: u32) -> Answer<()> {
        crate::combat::set_field(self.runner, made, tsl_combat::CreatureField(0x38c, 4), 1);
        Ok(())
    }
    fn run_made_script(&mut self, made: u32, slot: u8) -> Answer<()> {
        let script = self.runner.creature_of(made).map(|c| c.data.scripts[slot as usize].clone());
        if let Some(script) = script
            && !script.is_empty()
        {
            self.runner.action_script(&script, made, self.observer);
        }
        Ok(())
    }
}

/// CResRef(CExoString): the first 16 bytes, lower case (tsl-formats' `ExoResRef::from_exo`).
pub fn resref_of(name: &[u8]) -> [u8; 16] {
    let exo = tsl_formats::exo::ExoString::from_cstr(Some(name));
    tsl_formats::exo::ExoResRef::from_exo(&exo).0
}

/// What a view recorded for round 13, carried out in order: the calls (a kept spawn names its
/// creature in the effect's object 1, found on the handler's object by the effect's id), then the
/// delayed effect events.
pub fn apply(runner: &mut Runner, calls: Vec<(ObjectId, Option<u64>, SpawnCall)>, events: Vec<(u32, u32, u32, u32, tsl_rules::game_effect::GameEffect)>, observer: &mut dyn Observer) {
    if calls.is_empty() && events.is_empty() {
        return;
    }
    let mut w = SimSpawn { runner, observer, made: HashMap::new() };
    for (o, effect, call) in calls {
        match tsl_rules::effect_spawn::perform_call(&mut w, &call) {
            Ok(Some(made)) => {
                if let (Some(id), Some(Thing::Creature(c))) = (effect, w.runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&o)))
                    && let Some(x) = c.data.effects.iter_mut().find(|x| x.data.id == id)
                {
                    x.data.objects[1] = made;
                }
            }
            Ok(None) => {}
            Err(_) => w.runner.not_modelled("a round-13 effect call the simulation can't carry out"),
        }
    }
    for (delay_ms, caller, target, kind, effect) in events {
        w.runner.server.events.add_delta(&w.runner.server.clock, 0, delay_ms, caller, target, kind, Data::Effect(Box::new(effect)));
    }
}
