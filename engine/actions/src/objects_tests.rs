use std::collections::{HashMap, HashSet, VecDeque};

use crate::adders::{AdderWorld, QueuedNode, RoundAction};
use crate::animation::AnimWorld;
use crate::creature_ai::CreatureAiWorld;
use crate::door_actions::DoorWorld;
use crate::equip_actions::EquipWorld;
use crate::field::Field;
use crate::interact::{Call, Checked, Creature, Decline, Flag, InteractWorld, Lock, Object, Outcome};
use crate::lock::LockWorld;
use crate::object_ai::ObjectAiWorld;

pub const ME: u32 = 0x10;
pub const TARGET: u32 = 0x20;
pub const ITEM: u32 = 0x30;
pub const AREA: u32 = 0x7;

#[derive(Default)]
pub struct World {
    pub objects: HashMap<u32, Object>,
    pub creatures: HashMap<u32, Creature>,
    pub hp: HashMap<u32, i16>,
    pub dead: HashSet<u32>,
    pub flags: HashMap<Flag, u32>,
    pub fields: HashMap<(u32, u16), u32>,
    pub in_range: bool,
    pub in_range_flag: bool,
    /// GetIsInUseRange(.., 1)'s answers in turn before `in_range_flag`.
    pub in_range_flag_answers: VecDeque<bool>,
    pub use_point: ([f32; 3], f32),
    pub use_point_flag: ([f32; 3], f32),
    pub rands: VecDeque<i32>,
    pub client: Option<u32>,
    pub message: bool,
    pub calls: Vec<Call>,
    pub now: (u32, u32),
    pub started: (u32, u32),
    pub players: Vec<(u32, Option<u32>)>,
    pub round_active: u32,
    pub spell_pending: u32,
    pub encounter: Option<u32>,
    pub stats_88: f32,
    pub queue: Vec<QueuedNode>,
    pub round_actions: Option<Vec<RoundAction>>,
    /// ClearAction's answers by node type (1 when not given).
    pub clears: HashMap<u32, u32>,
    pub cleared: Vec<(usize, bool)>,
    pub locks: HashMap<u32, Lock>,
    pub reputation: i32,
    pub key: bool,
    pub keys_tried: Vec<(u32, u32)>,
    pub doors: HashMap<u32, (u32, u32)>,
    pub powered: HashMap<u32, u32>,
    pub plot: HashSet<u32>,
    pub equip_answer: u32,
    pub unequip_answer: u32,
    pub equips: Vec<(u32, u32, u32)>,
    pub unequips: Vec<(u32, u32, u32, u32, u32)>,
    pub has_inventory: bool,
    pub in_inventory: bool,
    pub slots: HashMap<u32, u32>,
    pub items: HashSet<u32>,
    pub areas: HashMap<u32, u32>,
    pub skills: HashSet<u8>,
    pub feats: HashSet<u16>,
    pub successors: HashMap<u16, i32>,
    pub skill_flag: bool,
    pub ai_reputation: u8,
    pub counterspell_range: f32,
    pub can_set_mines: bool,
    pub disarm: HashMap<u32, (u32, u32)>,
    pub party_slot: Option<u32>,
    pub has_round: bool,
    pub pause: u32,
    pub round_paused: u32,
    pub engaged: u32,
    pub master: (u32, u32),
    /// `InteractWorld::requeued`'s calls:.
    pub requeued: Vec<(u32, u32, u32)>,
    /// GetUseRange calls made (target, flag).
    pub use_ranges: Vec<(u32, u32)>,
}

pub fn object(id: u32, kind: u8, position: [f32; 3]) -> Object {
    Object { id, kind, area: AREA, position, facing: [1.0, 0.0, 0.0], creature: kind == 5, door: kind == 10, placeable: kind == 9, item: kind == 6, commandable: true }
}

/// A node of the queue: its type, group and words.
pub fn queued(kind: u32, group: u16, words: &[u32]) -> QueuedNode {
    let mut w = [0u32; 13];
    w[..words.len()].copy_from_slice(words);
    QueuedNode { kind, group, words: w, handle: 0 }
}

impl World {
    pub fn new() -> World {
        let mut w = World::default();
        w.objects.insert(ME, object(ME, 5, [0.0; 3]));
        w.objects.insert(TARGET, object(TARGET, 5, [1.0, 0.0, 0.0]));
        w.creatures.insert(ME, Creature { faction: 2, ..Creature::default() });
        w.creatures.insert(TARGET, Creature::default());
        w.hp.insert(ME, 10);
        w.hp.insert(TARGET, 10);
        w.in_range = true;
        w.in_range_flag = true;
        w.use_point = ([0.5, 0.0, 0.0], 1.25);
        w.use_point_flag = ([0.75, 0.0, 0.0], 1.0);
        w.message = true;
        w.reputation = 100;
        w.key = true;
        w.equip_answer = 1;
        w.unequip_answer = 1;
        w.areas.insert(ME, AREA);
        w.areas.insert(TARGET, AREA);
        w.fields.insert((ME, 0xec), 1);
        w.has_round = true;
        w
    }

    /// A placeable or door instead of the creature as the running object.
    pub fn not_a_creature(mut self, kind: u8) -> World {
        self.objects.insert(ME, object(ME, kind, [0.0; 3]));
        self.creatures.remove(&ME);
        self
    }

    pub fn door(mut self, animation: u32, precise_use: u32, lock: Lock) -> World {
        self.objects.insert(TARGET, object(TARGET, 10, [1.0, 0.0, 0.0]));
        self.creatures.remove(&TARGET);
        self.doors.insert(TARGET, (animation, precise_use));
        self.locks.insert(TARGET, Lock { door: true, ..lock });
        self
    }

    pub fn set(&mut self, id: u32, field: Field, value: u32) {
        self.fields.insert((id, field.offset), value);
    }
}

impl InteractWorld for World {
    fn actor(&self) -> u32 {
        ME
    }
    fn object(&mut self, id: u32) -> Checked<Option<Object>> {
        Ok(self.objects.get(&id).copied())
    }
    fn dead(&mut self, id: u32) -> Checked<bool> {
        Ok(self.dead.contains(&id))
    }
    fn creature(&mut self, id: u32) -> Checked<Option<Creature>> {
        Ok(self.creatures.get(&id).copied())
    }
    fn current_hit_points(&mut self, id: u32) -> Checked<i16> {
        self.hp.get(&id).copied().ok_or(Decline)
    }
    fn flag(&mut self, _id: u32, flag: Flag) -> Checked<u32> {
        Ok(self.flags.get(&flag).copied().unwrap_or(0))
    }
    fn in_use_range(&mut self, _id: u32, _target: u32, range: f32) -> Checked<bool> {
        assert_eq!(range, 0.0);
        Ok(self.in_range)
    }
    fn use_range(&mut self, _id: u32, target: u32) -> Checked<([f32; 3], f32)> {
        self.use_ranges.push((target, 0));
        Ok(self.use_point)
    }
    fn rand(&mut self) -> Checked<i32> {
        Ok(self.rands.pop_front().unwrap_or(0))
    }
    fn player_creature(&mut self) -> Checked<Option<u32>> {
        Ok(Some(ME))
    }
    fn has_client_object(&mut self, _id: u32) -> Checked<bool> {
        Ok(self.client.is_some())
    }
    fn requeued(&mut self, address: u32, kind: u32, target: u32, _why: &'static str) {
        self.requeued.push((address, kind, target));
    }
    fn call(&mut self, call: Call) -> Checked<()> {
        match &call {
            Call::SetFlag { flag, value, .. } => {
                self.flags.insert(*flag, *value);
            }
            Call::Store { id, field, value } => {
                self.fields.insert((*id, field.offset), *value);
            }
            Call::RemoveQueued { index, .. } => {
                self.queue.remove(*index);
            }
            _ => {}
        }
        self.calls.push(call);
        Ok(())
    }
}

impl AnimWorld for World {
    fn timer_time(&mut self) -> Checked<(u32, u32)> {
        Ok(self.now)
    }
    fn subtract_times(&mut self, a: (u32, u32), b: (u32, u32)) -> Checked<Option<(u32, u32)>> {
        let (x, y) = (a.0 as u64 * 86_400_000 + a.1 as u64, b.0 as u64 * 86_400_000 + b.1 as u64);
        Ok(x.checked_sub(y).map(|d| ((d / 86_400_000) as u32, (d % 86_400_000) as u32)))
    }
    fn animation_start(&mut self) -> Checked<(u32, u32)> {
        Ok((0, 0))
    }
    fn client_animation(&mut self, _animation: u16) -> Checked<Option<(f32, i32)>> {
        Ok(None)
    }
    fn queued(&mut self) -> Checked<Vec<(u32, u32, u32)>> {
        Ok(Vec::new())
    }
    fn is_creature(&mut self) -> Checked<bool> {
        Ok(self.creatures.contains_key(&ME))
    }
}

impl LockWorld for World {
    fn lock(&mut self, id: u32) -> Checked<Option<Lock>> {
        Ok(self.locks.get(&id).copied())
    }
    fn reputation(&mut self, _of: u32, _towards: u32) -> Checked<i32> {
        Ok(self.reputation)
    }
    fn try_key(&mut self, _id: u32, target: u32, want: u32) -> Checked<bool> {
        self.keys_tried.push((target, want));
        Ok(self.key)
    }
    fn skill_rank(&mut self, _id: u32, _skill: u8) -> Checked<i32> {
        Ok(0)
    }
    fn security_item(&mut self, _item: u32, _property: u32) -> Checked<(bool, u32)> {
        Ok((false, 0))
    }
    fn unlock_dc(&mut self, _id: u32, _door: bool) -> Checked<u8> {
        Ok(0)
    }
    fn is_leader(&mut self, _id: u32) -> Checked<bool> {
        Ok(true)
    }
    fn level(&mut self, _id: u32) -> Checked<u8> {
        Ok(1)
    }
    fn item_in_repository(&mut self, _id: u32, _item: u32) -> Checked<bool> {
        Ok(true)
    }
    fn stack_size(&mut self, _item: u32) -> Checked<i32> {
        Ok(1)
    }
    fn remove_item(&mut self, _id: u32, _item: u32) -> Checked<bool> {
        Ok(true)
    }
}

impl ObjectAiWorld for World {
    fn action_started(&mut self) -> Checked<(u32, u32)> {
        Ok(self.started)
    }
    fn has_message(&mut self) -> Checked<bool> {
        Ok(self.message)
    }
    fn players(&mut self) -> Checked<Vec<(u32, Option<u32>)>> {
        Ok(self.players.clone())
    }
    fn round_active(&mut self, _id: u32) -> Checked<u32> {
        Ok(self.round_active)
    }
    fn spell_pending(&mut self, _id: u32) -> Checked<u32> {
        Ok(self.spell_pending)
    }
    fn encounter_of(&mut self, _id: u32) -> Checked<Option<u32>> {
        Ok(self.encounter)
    }
    fn stats_88(&mut self, _id: u32) -> Checked<f32> {
        Ok(self.stats_88)
    }
    fn object_field(&mut self, id: u32, field: Field) -> Checked<u32> {
        Ok(field.fit(self.fields.get(&(id, field.offset)).copied().unwrap_or(0)))
    }
    fn queue_length(&mut self, _id: u32) -> Checked<u32> {
        Ok(self.queue.len() as u32)
    }
}

impl DoorWorld for World {
    fn door_state(&mut self, id: u32) -> Checked<Option<(u32, u32)>> {
        Ok(self.doors.get(&id).copied())
    }
    fn in_use_range_flag(&mut self, _id: u32, _target: u32, range: f32, flag: u32) -> Checked<bool> {
        assert_eq!((range, flag), (0.0, 1));
        Ok(self.in_range_flag_answers.pop_front().unwrap_or(self.in_range_flag))
    }
    fn use_range_flag(&mut self, _id: u32, target: u32, flag: u32) -> Checked<([f32; 3], f32)> {
        self.use_ranges.push((target, flag));
        Ok(self.use_point_flag)
    }
    fn powered_weapon(&mut self, _id: u32, slot: u32) -> Checked<Option<u32>> {
        Ok(self.powered.get(&slot).copied())
    }
    fn is_plot(&mut self, id: u32) -> Checked<bool> {
        Ok(self.plot.contains(&id))
    }
}

impl AdderWorld for World {
    fn queue(&mut self, _id: u32) -> Checked<Vec<QueuedNode>> {
        Ok(self.queue.clone())
    }
    fn round_actions(&mut self, _id: u32) -> Checked<Option<Vec<RoundAction>>> {
        Ok(self.round_actions.clone())
    }
    fn clear_queued(&mut self, _id: u32, index: usize, node: &QueuedNode, head: bool) -> Checked<u32> {
        assert_eq!(&self.queue[index], node);
        self.cleared.push((index, head));
        Ok(self.clears.get(&node.kind).copied().unwrap_or(1))
    }
    fn client_player(&mut self, _id: u32) -> Checked<Option<u32>> {
        Ok(self.client)
    }
    fn message(&mut self) -> Checked<bool> {
        Ok(self.message)
    }
    fn creature_field(&mut self, id: u32, field: Field) -> Checked<u32> {
        Ok(field.fit(self.fields.get(&(id, field.offset)).copied().unwrap_or(0)))
    }
    fn has_inventory(&mut self, _id: u32) -> Checked<bool> {
        Ok(self.has_inventory)
    }
    fn item_in_inventory(&mut self, _id: u32, _item: u32) -> Checked<bool> {
        Ok(self.in_inventory)
    }
    fn item_in_slot(&mut self, _id: u32, slot: u32) -> Checked<Option<u32>> {
        Ok(self.slots.get(&slot).copied())
    }
    fn item_exists(&mut self, id: u32) -> Checked<bool> {
        Ok(self.items.contains(&id))
    }
    fn creature_exists(&mut self, id: u32) -> Checked<bool> {
        Ok(self.creatures.contains_key(&id))
    }
    fn area_of(&mut self, id: u32) -> Checked<Option<u32>> {
        Ok(self.areas.get(&id).copied())
    }
    fn can_use_skill(&mut self, _id: u32, skill: u8) -> Checked<bool> {
        Ok(self.skills.contains(&skill))
    }
    fn has_feat(&mut self, _id: u32, feat: u16) -> Checked<bool> {
        Ok(self.feats.contains(&feat))
    }
    fn feat_successor(&mut self, feat: u16) -> Checked<i32> {
        Ok(self.successors.get(&feat).copied().unwrap_or(0))
    }
    fn skill_flag(&mut self, _skill: u8) -> Checked<bool> {
        Ok(self.skill_flag)
    }
    fn ai_state_reputation(&mut self, _id: u32, _target: u32) -> Checked<u8> {
        Ok(self.ai_reputation)
    }
    fn counterspell_range(&mut self) -> Checked<f32> {
        Ok(self.counterspell_range)
    }
    fn player_can_set_mines(&mut self, _id: u32) -> Checked<bool> {
        Ok(self.can_set_mines)
    }
    fn disarm_fields(&mut self, id: u32) -> Checked<Option<(u32, u32)>> {
        Ok(self.disarm.get(&id).copied())
    }
}

impl EquipWorld for World {
    fn run_equip(&mut self, _id: u32, item: u32, slot: u32, flag: u32) -> Checked<u32> {
        self.equips.push((item, slot, flag));
        Ok(self.equip_answer)
    }
    fn run_unequip(&mut self, _id: u32, item: u32, container: u32, search: u32, flag: u32, last: u32) -> Checked<u32> {
        self.unequips.push((item, container, search, flag, last));
        Ok(self.unequip_answer)
    }
}

impl CreatureAiWorld for World {
    fn creature_exists(&mut self, id: u32) -> Checked<bool> {
        Ok(self.creatures.contains_key(&id))
    }
    fn area_id(&mut self, id: u32) -> Checked<Option<u32>> {
        Ok(self.areas.get(&id).copied())
    }
    fn counterspell_reach(&mut self) -> Checked<f32> {
        Ok(self.counterspell_range)
    }
    fn party_slot(&mut self, _id: u32) -> Checked<Option<u32>> {
        Ok(self.party_slot)
    }
    fn has_round(&mut self, _id: u32) -> Checked<bool> {
        Ok(self.has_round)
    }
    fn pause_state(&mut self, n: u32) -> Checked<u32> {
        assert_eq!(n, 2);
        Ok(self.pause)
    }
    fn round_paused(&mut self, _id: u32) -> Checked<u32> {
        Ok(self.round_paused)
    }
    fn resolve_engaged(&mut self, _id: u32, _target: u32) -> Checked<u32> {
        Ok(self.engaged)
    }
    fn resolve_master(&mut self, _id: u32, _target: u32, _engaged: u32) -> Checked<(u32, u32)> {
        Ok(self.master)
    }
}

pub fn outcome_of(r: Checked<Outcome>) -> Outcome {
    r.expect("the lift answers")
}
