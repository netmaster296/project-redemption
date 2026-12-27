//! tsl-combat's traits over the rules view: the attack data and the round as bytes of the
//! creature's `CombatRound`, its lists and history, the creatures as objects, the combat 2DAs,
//! the effects the attacks build (CGameEffects with the server's ids), and the calls into the
//! rest of the server recorded in `CombatRecord` (animations, scripts, events, feedback,
//! the actions queued) for the simulation to carry out. What the view can't answer (the AI's
//! target search, reputation, a line of sight) stays Left: tsl-sim answers those around it.

use std::ffi::CStr;

use tsl_combat::animation::{self, AnimationInputs};
use tsl_combat::{
    AttackActionParams, AttackField, AttackList, Attacks, Calls, CreatureField, EventData, Events, Feedback, Fields, History, Lists, Message, NewEffect, Objects, Out, RoundActionData, RoundValue, Rounds,
    Settings, Table, TwoDas, client_id,
};
use tsl_rules::game_effect::{GameEffect, set_creator, set_linked};
use tsl_rules::stats::{SLOT_LEFT, SLOT_RIGHT, has_feat, level};
use tsl_rules::{Answer, BaseItemField, CreatureStats, Creatures, Items, Left, Need};

use crate::ObjectId;
use crate::c2da::C2da;
use crate::round::HistoryEntry;
use crate::rules_view::RulesView;

/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;
/// The side-table key of CSWSCreatureStats (the flat damage bonus counter).
const STATS_FLAT_DAMAGE_BONUS_KEY: u16 = 0xf120;
/// gameeffects.2da's immunity columns (34) and the message each immunity sends.
const IMMUNITY_COLUMNS: i32 = 0x22;
const IMMUNITY_MESSAGES: [(i32, u16); 20] = [
    (1, 0x84),
    (2, 0x85),
    (3, 0x7d),
    (4, 0x80),
    (6, 0x82),
    (7, 0x8b),
    (8, 0x8c),
    (9, 0x92),
    (10, 0x90),
    (0xb, 0x91),
    (0xc, 0x8a),
    (0xd, 0x87),
    (0x10, 0x89),
    (0x11, 0x8d),
    (0x12, 0x88),
    (0x1c, 0x81),
    (0x1d, 0x83),
    (0x1f, 0x7e),
    (0x20, 0x7f),
    (0x21, 0x89),
];

/// What an AI event carries, as recorded.
#[derive(Clone, Debug, PartialEq)]
pub enum RecordedData {
    Value(u32),
    Attack(ObjectId, u8),
    Effect(GameEffect),
    Message(Message),
    ScriptEvent(u16),
    /// A CScriptEvent of this type with its integer 0 set (the damage handler's OnDamaged for a door).
    ScriptEventInt(u16, i32),
}

/// CServerAIMaster::AddEventDeltaTime's arguments.
#[derive(Clone, Debug, PartialEq)]
pub struct RecordedEvent {
    pub days: u32,
    pub ms: u32,
    pub caller: u32,
    pub object: u32,
    pub kind: u32,
    pub data: RecordedData,
}

/// A bolt the clients are told of.
#[derive(Clone, Debug, PartialEq)]
pub struct Shot {
    pub attacker: ObjectId,
    pub target: u32,
    pub point: [f32; 3],
    pub travel: u32,
    pub result: u8,
    pub hand: u32,
    pub ammunition: u8,
    pub sniper: bool,
    pub field_18: u32,
}

/// What the combat code handed the rest of the server, in order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CombatRecord {
    pub events: Vec<RecordedEvent>,
    /// A creature's combat feedback (the kind, the target it names, the data).
    pub feedback: Vec<(ObjectId, Feedback, Option<u32>, Message)>,
    /// CSWSCreature::SendFeedbackMessage(message, data).
    pub sends: Vec<(ObjectId, u16, Option<Message>)>,
    /// CSWSCreature::BroadcastSavingThrowData.
    pub broadcasts: Vec<(ObjectId, Message)>,
    /// The damage handler's combat messages: the creature, the message, the mode.
    pub combat_messages: Vec<(ObjectId, Message, u32)>,
    /// The client's damage notes (client id, kind, damage).
    pub client_notes: Vec<(u32, u8, i32)>,
    /// The creatures guests control (server ids; a test sets them) and the notes the combat code
    /// gave for them: the creature, the client id the number floats over, the kind, the amount.
    pub guest_creatures: Vec<u32>,
    pub guest_notes: Vec<(u32, u32, u8, i32)>,
    pub animations: Vec<(ObjectId, u16)>,
    /// The client's attack animation picks:
    /// the attacker, the animations.2da row, the round's pause timer then (the attack's time
    /// ms), for the client to play.
    pub attack_picks: Vec<(ObjectId, i32, u32)>,
    pub orientation_locks: Vec<(ObjectId, u32)>,
    pub push_paths: Vec<(ObjectId, [f32; 4])>,
    pub quick_walks: Vec<(ObjectId, u32)>,
    /// SetDisguise's appearance changes (the creature, the new appearance, the loading flag)
    /// and RemoveDisguise's, for the simulation to update the creature's appearance-dependent
    /// info and its location.
    pub disguises: Vec<(ObjectId, i32, u32)>,
    pub disguise_removals: Vec<ObjectId>,
    /// The dispels' client messages (SendServerToPlayerCCMessage kind 0xf): the object whose
    /// client gets it, the object it is about (object 0), the integers.
    pub dispel_messages: Vec<(u32, u32, Vec<i32>)>,
    /// The poison's name as floaty text
    /// for the simulation to show the players of its faction nearby.
    pub poison_floaties: Vec<(ObjectId, i32)>,
    /// (a sanctuary caster, a creature that failed its will save against it): the
    /// creature leaves combat if it was fighting the caster, for the simulation to carry out.
    pub sanctuary_breaks: Vec<(ObjectId, ObjectId)>,
    pub combat_modes: Vec<(ObjectId, u32)>,
    /// A creature's script of a slot to run.
    pub scripts: Vec<(ObjectId, u8)>,
    pub voice_chats: Vec<(ObjectId, u32)>,
    pub shots: Vec<Shot>,
    pub combat_states: Vec<(ObjectId, u32)>,
    pub battle_cries: Vec<ObjectId>,
    pub client_last_targets: Vec<u32>,
    pub activities: Vec<(ObjectId, u32)>,
    /// AddAction(0xc, ...) / AddActionToFront: the attack actions to queue (front?).
    pub queued_attacks: Vec<(ObjectId, bool, AttackActionParams)>,
    pub cleared_actions: Vec<(ObjectId, u32)>,
    pub combat_nodes: Vec<ObjectId>,
    pub action_manager: Vec<(ObjectId, u32)>,
    /// What the death effect's handler asked of the rest of the server ("19
    /// death"), by creature: the client's "temp killed" note, the kill's experience, the
    /// factions joined (faction), the panels closed, the action queue updated, the encounters
    /// left (encounter id), the client's auto-pause and the player's change of character.
    pub temp_killed: Vec<ObjectId>,
    pub kill_experience: Vec<ObjectId>,
    /// What the kill's experience reads of the creature at the moment of the call, which comes
    /// before the death handler joins it to the player's faction (parallel to `kill_experience`):
    /// the stats' faction and the object that last hurt it (the killer the
    /// handler has just stored).
    pub kill_experience_at: Vec<(u32, u32)>,
    pub faction_members: Vec<(ObjectId, u32)>,
    pub panels_closed: Vec<ObjectId>,
    pub action_queue_updates: Vec<ObjectId>,
    pub encounters_left: Vec<(ObjectId, u32)>,
    pub death_auto_pauses: Vec<ObjectId>,
    pub player_deaths: Vec<ObjectId>,
    /// EndCombatRound calls the view didn't run (`RulesView::round_end_lifted` off).
    pub round_ends: Vec<(ObjectId, u32)>,
    /// What casts handed on (`cast_view.rs`).
    pub casts: crate::cast_view::CastRecord,
    /// What the attack and combat actions' heads handed on (`heads_view.rs`).
    pub heads: crate::heads_view::HeadRecord,
    /// What the item casts and the heads' other cases handed on (`item_cast_view.rs`).
    pub item_casts: crate::item_cast_view::ItemCastRecord,
    /// What the combat state functions handed on (tsl-combat's state.rs, `StateCalls`).
    pub state: StateRecord,
    /// The game functions round 11's effect handlers asked for (tsl-rules' effect_rest.rs: the
    /// summon's removal, the time stop's pause and hold, the actions 0x34 and 0x35, a
    /// placeable's event), in order, for the simulation to carry out.
    pub rest_calls: Vec<tsl_rules::effect_rest::RestCall<ObjectId>>,
    /// The game functions round 12's effect handlers asked for (tsl-rules' effect_last.rs: a
    /// faction's new member, the object's actions cleared, a global number, the resurrection's
    /// client message), with the handler's object, in order, for the simulation to carry out.
    pub last_calls: Vec<(ObjectId, tsl_rules::effect_last::LastCall<ObjectId>)>,
    /// Each (door, opener) the damage handler opened a dead door for (`breakable.rs`), in order,
    /// for the simulation to carry out (the door's animation, hit points, plot flag and lock go
    /// back through the `Breakable`s).
    pub door_opens: Vec<(u32, u32)>,
    /// The game functions round 13's effect handlers asked for (tsl-rules' effect_spawn.rs: the
    /// moves between areas, the items dropped, the jumps' paths, the creatures made), with the
    /// handler's object and the id of its effect (a spawn that keeps its creature names it in the
    /// effect's object 1), in order, for the simulation to carry out.
    pub spawn_calls: Vec<(ObjectId, Option<u64>, tsl_rules::effect_spawn::SpawnCall)>,
    /// The effects round 13 queued with a delay (the force jump's type 103 copy: AddEventDeltaTime
    /// (0, delay, caller, target, kind, effect)).
    pub spawn_events: Vec<(u32, u32, u32, u32, tsl_rules::game_effect::GameEffect)>,
}

/// What tsl-combat's state functions asked of code outside the view, in order by kind, for the
/// simulation to carry out (or a client to take).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StateRecord {
    /// The client creature's SetCombatState(state) (SetCombatState with kind 1).
    pub client_combat_states: Vec<(ObjectId, u32)>,
    /// The client creature's SetCombatMode(0) (CancelCombat).
    pub client_combat_modes_off: Vec<ObjectId>,
    /// SetActivity(kind, on, 0) (SetCombatMode).
    pub activity_flags: Vec<(ObjectId, u32, u32)>,
    /// (the detect and stealth mode setters).
    pub mode_effect_updates: Vec<ObjectId>,
    pub excitements: Vec<(ObjectId, u8)>,
    /// ClearHostileActionsVersus(versus) on a creature's queue.
    pub hostile_clears: Vec<(ObjectId, Option<u32>)>,
    /// The GUI timing events (on, kind, ms).
    pub gui_timing: Vec<(ObjectId, u32, u8, u32)>,
    /// AddEquipItemActions(item, slot, 1, 1, run, x, 0, 0) and AddUnequipActions(item, to, 1, 1,
    /// run, 0, 0) (ProcessPendingCombatActions).
    pub equip_actions: Vec<(ObjectId, u32, u32, u32, u32)>,
    pub unequip_actions: Vec<(ObjectId, u32, u32, u32)>,
    /// action 0x34.
    pub wait_actions: Vec<ObjectId>,
}

/// An entry of an attack's list: the creature, the attack, the list, the index.
pub type Entry = (ObjectId, u8, u8, u16);

fn list_index(list: AttackList) -> u8 {
    match list {
        AttackList::Effects => 0,
        AttackList::SelfEvents => 1,
        AttackList::Messages => 2,
        AttackList::Other => 3,
    }
}

impl RulesView<'_> {
    /// The creature's round when the view holds it to change (Left when it doesn't).
    fn round_mut(&mut self, id: ObjectId) -> Answer<&mut crate::round::CombatRound> {
        self.owned(id).map(|c| &mut c.combat_round).ok_or(Left)
    }

    /// One of the creature fields the round keeps beside the bytes.
    fn field(&self, c: ObjectId, key: u16) -> u32 {
        self.c(c).combat_round.creature_fields.iter().find(|f| f.0 == key).map_or(0, |f| f.1)
    }

    fn set_field(&mut self, c: ObjectId, key: u16, value: u32) {
        if let Some(creature) = self.owned(c) {
            let fields = &mut creature.combat_round.creature_fields;
            match fields.iter_mut().find(|f| f.0 == key) {
                Some(f) => f.1 = value,
                None => fields.push((key, value)),
            }
        }
    }

    /// CGameEffect::SetCreator's creator and spell: the creature's effect spell id, -1 for an
    /// object that isn't one.
    fn creator_and_spell(&self, id: u32, spell: i32) -> Answer<(u32, i32)> {
        let _ = spell;
        Ok((id, self.creature(ObjectId(id)).map_or(-1, |c| c.effect_fields.effect_spell_id)))
    }

    /// A CGameEffect as the combat functions build one (`NewEffect`'s documentation): the
    /// links first (their ids come first), then the effect.
    pub fn build_effect(&mut self, n: NewEffect) -> Answer<GameEffect> {
        let mut links = Vec::new();
        for child in n.linked {
            links.push(self.build_effect(child)?);
        }
        let mut e = GameEffect::constructed(1, &mut self.server.effect_counter);
        e.kind = n.kind;
        e.subtype = e.subtype & 0xfff8 | n.duration_type;
        if n.flags != 0 {
            e.subtype = e.subtype & 0xffe7 | n.flags;
        }
        if n.duration_type == 1 {
            e.duration = n.duration.to_bits();
        }
        let cs = |id: u32, spell: i32| self.creator_and_spell(id, spell);
        set_creator(&mut e, n.creator, &cs)?;
        if n.integers != NewEffect::INTEGERS {
            e.set_num_integers(n.integers as i32);
        }
        for (i, v) in n.ints {
            e.set_int(i as usize, v);
        }
        for (i, id) in n.objects {
            if let Some(slot) = e.objects.get_mut(i as usize) {
                *slot = id;
            }
        }
        for (i, v) in n.floats {
            if let Some(slot) = e.floats.get_mut(i as usize) {
                *slot = v.to_bits();
            }
        }
        if !links.is_empty() {
            let mut it = links.into_iter();
            let (a, b) = (it.next(), it.next());
            set_linked(&mut e, [a, b], &cs)?;
        }
        Ok(e)
    }

    /// The data an entry handle names, cloned.
    fn entry_data(&self, e: Entry) -> Answer<RecordedData> {
        let lists = self.c(e.0).combat_round.lists(e.1);
        let i = e.3 as usize;
        Ok(match e.2 {
            0 => RecordedData::Effect(lists.effects.get(i).need()?.clone()),
            1 => RecordedData::Effect(lists.self_events.get(i).need()?.clone()),
            2 => RecordedData::Message(lists.messages.get(i).need()?.clone()),
            _ => return Err(Left),
        })
    }

    fn table_of(&self, table: Table) -> Option<&C2da> {
        let t = &self.tables.combat;
        match table {
            Table::DamageCost => t.damage_cost.as_ref(),
            Table::AmmunitionTypes => t.ammunition_types.as_ref(),
            Table::DifficultyOpt => t.difficulty_opt.as_ref(),
            Table::MonsterDamage => t.monster_damage.as_ref(),
            Table::OnHit => t.on_hit.as_ref(),
            Table::OnHitParams => t.on_hit_duration.as_ref(),
            Table::DamageVisuals => t.damage_visuals.as_ref(),
            Table::WeaponDischarge => t.weapon_discharge.as_ref(),
            Table::CombatAnimations => t.combat_animations.as_ref(),
            Table::Appearance => t.appearance.as_ref(),
            Table::RemoveFxOnDeath => t.remove_fx_on_death.as_ref(),
            // (The view holds no spells table: the item cast's facts are the runtime.)
            Table::Spells => None,
            Table::Ranges => t.ranges.as_ref(),
            Table::DroidDischarge => t.droid_discharge.as_ref(),
            Table::Cost(n) => t.cost_tables.get(n as usize).and_then(|c| c.as_ref()),
        }
    }

    /// : appearance.2da's MODELTYPE of the creature starts with S or L.
    pub(crate) fn sized_model(&self, c: ObjectId) -> Answer<bool> {
        let row = self.c(c).appearance.appearance_type as i32;
        let table = self.tables.combat.appearance.as_ref().need()?;
        let (text, _) = table.string_entry(row, b"MODELTYPE");
        Ok(matches!(text.first(), Some(b'S' | b'L' | b's' | b'l')))
    }

    /// CSWCCreature::UpdateWeaponClass: the class from the right- and left-hand weapons'
    /// wield types.
    fn weapon_class(&self, c: ObjectId) -> Answer<u8> {
        let right = self.item_in_slot(c, SLOT_RIGHT)?;
        let left = self.item_in_slot(c, SLOT_LEFT)?;
        let wield = |item| -> Answer<u32> {
            let base = self.item_base(item)?.need()?;
            Ok(self.base_field(base, BaseItemField::WieldType))
        };
        Ok(match (right, left) {
            (None, None) => 8,
            (None, Some(_)) => 0,
            (Some(r), None) => match wield(r)? {
                1 => 1,
                2 => 2,
                3 => 3,
                4 => 5,
                5 => 7,
                6 => 9,
                _ => 0,
            },
            (Some(_), Some(l)) => match wield(l)? {
                2 => 4,
                4 => 6,
                _ => 0,
            },
        })
    }

    /// : gameeffects.2da's row for an effect.
    fn effect_row(kind: u16, first: i32) -> i32 {
        match kind {
            8 => match first {
                8 => 0xd,
                7 => 0xf,
                5 => 0x12,
                4 => 0x13,
                3 => 0x15,
                1 => 0x16,
                6 => 0x17,
                2 => 0x18,
                0x13 => 0x19,
                0x12 => 0x1a,
                _ => 0,
            },
            0xb => 4,
            0xe => 5,
            0x11 => 6,
            0x12 => 1,
            0x13 => 0x14,
            0x1b => 9,
            0x1d => 8,
            0x22 => 10,
            0x23 => 2,
            0x25 => 3,
            0x31 => 7,
            0x38 => 0xb,
            0x5d => 0xc,
            0x5e => 0xd,
            0x5f => 0xe,
            0x61 => 0xf,
            99 => 0x10,
            100 => 0x11,
            _ => 0,
        }
    }
}

impl Attacks for RulesView<'_> {
    fn attack_get(&self, a: (ObjectId, u8), field: AttackField) -> u32 {
        let Some((at, width)) = field.layout() else { return 0 };
        self.c(a.0).combat_round.attack_get(a.1, at, width)
    }
    fn attack_set(&mut self, a: (ObjectId, u8), field: AttackField, value: u32) {
        if let Some((at, width)) = field.layout()
            && let Some(c) = self.owned(a.0)
        {
            c.combat_round.attack_set(a.1, at, width, value);
        }
    }
}

impl Rounds for RulesView<'_> {
    fn round_get(&self, r: ObjectId, field: RoundValue) -> u32 {
        let (at, width) = field.layout();
        self.c(r).combat_round.get(at, width)
    }
    fn round_set(&mut self, r: ObjectId, field: RoundValue, value: u32) {
        let (at, width) = field.layout();
        if let Some(c) = self.owned(r) {
            c.combat_round.set(at, width, value);
            if matches!(field, RoundValue::ByteB24) && value == 0 {
                c.combat_round.taken = None;
            }
        }
    }
    fn round_action_head(&self, r: ObjectId) -> Answer<Option<RoundActionData>> {
        let round = &self.c(r).combat_round;
        let timer = round.get(0xa94, 4) as i32;
        Ok(round.actions.front().filter(|a| a.due <= timer).cloned())
    }
    fn round_action_push(&mut self, r: ObjectId, action: RoundActionData) -> Answer<()> {
        self.round_mut(r)?.add_action(action);
        Ok(())
    }
    fn round_action_pop(&mut self, r: ObjectId) -> Answer<()> {
        let round = self.round_mut(r)?;
        round.taken = round.actions.pop_front();
        Ok(())
    }
    fn round_actions_clear(&mut self, r: ObjectId) -> Answer<()> {
        let round = self.round_mut(r)?;
        round.actions.clear();
        round.taken = None;
        Ok(())
    }
    fn round_actions_remove_kind(&mut self, r: ObjectId, kind: u8) -> Answer<()> {
        self.round_mut(r)?.actions.retain(|a| a.kind != kind);
        Ok(())
    }
    fn round_actions_retarget(&mut self, r: ObjectId, target: u32) -> Answer<()> {
        for a in self.round_mut(r)?.actions.iter_mut() {
            if a.kind == 1 && a.flag_18 == 1 {
                a.target = target;
            }
        }
        Ok(())
    }
    fn round_action_first(&self, r: ObjectId) -> Answer<Option<RoundActionData>> {
        Ok(self.c(r).combat_round.actions.front().cloned())
    }
    fn round_actions_rescale(&mut self, r: ObjectId, length: i32, left: i32) -> Answer<()> {
        for a in self.round_mut(r)?.actions.iter_mut() {
            a.due = tsl_combat::round::rescaled(a.due, length, left);
        }
        Ok(())
    }
    fn clear_all_attacks(&mut self, r: ObjectId) -> Answer<()> {
        self.round_mut(r)?.clear_all_attacks();
        Ok(())
    }
    fn round_action_push_front(&mut self, r: ObjectId, action: RoundActionData) -> Answer<()> {
        self.round_mut(r)?.actions.push_front(action);
        Ok(())
    }
}

impl Objects for RulesView<'_> {
    fn object_id(&self, o: ObjectId) -> u32 {
        o.0
    }
    fn object_position(&self, o: ObjectId) -> [f32; 3] {
        self.creature(o).map_or_else(|| self.breakable(o.0).map_or([0.0; 3], |d| d.position), |c| c.object.position.map(f32::from_bits))
    }
    fn object_plot(&self, o: ObjectId) -> i32 {
        self.creature(o).map_or_else(|| self.breakable(o.0).map_or(0, |d| d.plot as i32), |c| c.object.plot as i32)
    }
    fn object_hit_points(&self, o: ObjectId) -> Answer<i16> {
        // A door's GetCurrentHitPoints(0): its hit points
        // plus the bonus, as a short.
        if let Some(d) = self.breakable(o.0) {
            return Ok(d.hit_points.wrapping_add(d.bonus_hit_points) as i16);
        }
        self.current_hit_points(o)
    }
    fn creature_as_object(&self, c: ObjectId) -> ObjectId {
        c
    }
    fn object_by_id(&self, id: u32) -> Answer<Option<ObjectId>> {
        Ok(self.creature(ObjectId(id)).map(|c| c.object.id).or_else(|| self.breakable(id).map(|_| ObjectId(id))))
    }
    /// A door's effects: its hardness effect, which PostProcess left in its list.
    fn object_effect_count(&self, o: ObjectId) -> i32 {
        self.hardness_effects.contains_key(&o.0) as i32
    }
    fn object_effect(&self, o: ObjectId, i: usize) -> Answer<(ObjectId, u32)> {
        self.hardness_effects.get(&o.0).filter(|_| i == 0).copied().ok_or(Left)
    }
    fn objects_modelled(&self) -> bool {
        true
    }
    fn object_animation(&self, o: ObjectId) -> Answer<u32> {
        Ok(self.breakable(o.0).need()?.animation)
    }
    fn set_object_animation(&mut self, o: ObjectId, animation: u32) -> Answer<()> {
        self.breakables.get_mut(&o.0).need()?.animation = animation;
        Ok(())
    }
    fn add_script_event_integer(&mut self, caller: u32, object: u32, kind: u32, script_type: u16, integer: i32) -> Answer<()> {
        self.combat.events.push(RecordedEvent { days: 0, ms: 0, caller, object, kind, data: RecordedData::ScriptEventInt(script_type, integer) });
        Ok(())
    }
    fn set_object_plot(&mut self, o: ObjectId, plot: u32) -> Answer<()> {
        self.breakables.get_mut(&o.0).need()?.plot = plot;
        Ok(())
    }
    fn door_unlock_open(&mut self, door: ObjectId, opener: u32) -> Answer<()> {
        self.breakables.get_mut(&door.0).need()?.locked = 0;
        self.combat.door_opens.push((door.0, opener));
        Ok(())
    }
    fn placeable_opens_on_bash(&self, placeable: ObjectId) -> bool {
        self.breakables.get(&placeable.0).is_some_and(|b| b.open_on_bash)
    }
    fn placeable_bash_open(&mut self, placeable: ObjectId, _opener: u32) -> Answer<()> {
        let b = self.breakables.get_mut(&placeable.0).need()?;
        b.locked = 0;
        b.open_state = 1;
        b.hit_points = 0;
        b.animation = 0x275b;
        Ok(())
    }
}

impl Out for RulesView<'_> {
    fn add_message(&mut self, a: (ObjectId, u8), list: AttackList, message: Message) {
        if let Some(c) = self.owned(a.0) {
            let lists = c.combat_round.lists_mut(a.1);
            if matches!(list, AttackList::Messages) {
                lists.messages.push(message);
            }
        }
    }
    fn add_effect(&mut self, a: (ObjectId, u8), list: AttackList, effect: NewEffect) -> Answer<()> {
        let e = self.build_effect(effect)?;
        let lists = self.round_mut(a.0)?.lists_mut(a.1);
        match list {
            AttackList::Effects => lists.effects.push(e),
            AttackList::SelfEvents => lists.self_events.push(e),
            _ => return Err(Left),
        }
        Ok(())
    }
    fn send_feedback(&mut self, c: ObjectId, message: u16, data: Option<Message>) {
        self.writes.feedback.push((c, message as u32));
        self.combat.sends.push((c, message, data));
    }
    fn broadcast_save(&mut self, c: ObjectId, message: Message) {
        self.combat.broadcasts.push((c, message));
    }
    fn broadcast_combat(&mut self, c: ObjectId, message: Message, mode: u32) -> Answer<()> {
        self.combat.combat_messages.push((c, message, mode));
        Ok(())
    }
}

impl Lists for RulesView<'_> {
    type Entry = Entry;
    fn list_len(&self, a: (ObjectId, u8), list: AttackList) -> i32 {
        let lists = self.c(a.0).combat_round.lists(a.1);
        match list {
            AttackList::Effects => lists.effects.len(),
            AttackList::SelfEvents => lists.self_events.len(),
            AttackList::Messages => lists.messages.len(),
            AttackList::Other => lists.history.len(),
        }
        .try_into()
        .unwrap_or(i32::MAX)
    }
    fn list_entry(&self, a: (ObjectId, u8), list: AttackList, i: usize) -> Entry {
        (a.0, a.1, list_index(list), i as u16)
    }
    /// The entry's owner is whoever took it (`entry_data` cloned it); nothing to clear.
    fn clear_list_entry(&mut self, _a: (ObjectId, u8), _list: AttackList, _i: usize) {}
    fn set_list_len(&mut self, a: (ObjectId, u8), list: AttackList, len: i32) {
        if let Some(c) = self.owned(a.0) {
            let lists = c.combat_round.lists_mut(a.1);
            let len = len.max(0) as usize;
            match list {
                AttackList::Effects => lists.effects.truncate(len),
                AttackList::SelfEvents => lists.self_events.truncate(len),
                AttackList::Messages => lists.messages.truncate(len),
                AttackList::Other => lists.history.truncate(len),
            }
        }
    }
    fn entry_effect_kind(&self, e: Entry) -> Answer<(u16, i32)> {
        match self.entry_data(e)? {
            RecordedData::Effect(effect) => Ok((effect.kind, effect.int_or_zero(0))),
            _ => Err(Left),
        }
    }
}

impl Events for RulesView<'_> {
    fn add_event(&mut self, days: u32, ms: u32, caller: u32, object: u32, kind: u32, data: EventData<(ObjectId, u8), Entry>) -> Answer<()> {
        let data = match data {
            EventData::Value(v) => RecordedData::Value(v),
            EventData::Attack(a) => RecordedData::Attack(a.0, a.1),
            EventData::Entry(e) => self.entry_data(e)?,
            EventData::Effect(n) => RecordedData::Effect(self.build_effect(n)?),
            EventData::ScriptEvent(t) => RecordedData::ScriptEvent(t),
        };
        self.combat.events.push(RecordedEvent { days, ms, caller, object, kind, data });
        Ok(())
    }
    fn apply_effect(&mut self, c: ObjectId, effect: Entry, loading: u32, siblings: u32) -> Answer<()> {
        let RecordedData::Effect(e) = self.entry_data(effect)? else { return Err(Left) };
        let handle = self.add_loose(e);
        tsl_rules::effect_list::apply_effect(self, c, handle, loading, siblings)
    }
    fn feedback(&mut self, from: ObjectId, kind: Feedback, target: Option<u32>, message: Message) {
        self.combat.feedback.push((from, kind, target, message));
    }
    fn client_note(&mut self, client_id: u32, kind: u8, damage: i32) {
        self.combat.client_notes.push((client_id, kind, damage));
    }
    fn guest_note(&mut self, subject: u32, client_id: u32, kind: u8, damage: i32) {
        if self.combat.guest_creatures.contains(&subject) {
            self.combat.guest_notes.push((subject, client_id, kind, damage));
        }
    }
    fn server_player_creature_id(&self) -> Answer<u32> {
        Ok(self.server.player)
    }
    fn client_player_creature_id(&self) -> Answer<u32> {
        Ok(client_id(self.server.player))
    }
    fn difficulty_multiplier(&self) -> Answer<Option<f32>> {
        let table = self.tables.combat.difficulty_opt.as_ref().need()?;
        let (value, found) = table.float_entry(self.server.difficulty as i32, b"MULTIPLIER");
        Ok(found.then_some(value))
    }
}

impl TwoDas for RulesView<'_> {
    fn int_entry(&self, table: Table, row: i32, column: &'static CStr) -> Answer<(Option<i32>, bool)> {
        let t = self.table_of(table).need()?;
        Ok(t.int_entry(row, column.to_bytes()))
    }
    fn int_entry_labelled(&self, table: Table, label: &[u8], column: i32) -> Answer<(Option<i32>, bool)> {
        let t = self.table_of(table).need()?;
        let row = t.row_by_label(label).unwrap_or(-1);
        Ok(t.int_entry_at(row, column))
    }
    fn int_entry_labelled_named(&self, table: Table, label: &[u8], column: &'static CStr) -> Answer<(Option<i32>, bool)> {
        let t = self.table_of(table).need()?;
        let row = t.row_by_label(label).unwrap_or(-1);
        Ok(t.int_entry(row, column.to_bytes()))
    }
    fn string_entry_labelled(&self, table: Table, label: &[u8], column: &'static CStr) -> Answer<Vec<u8>> {
        let t = self.table_of(table).need()?;
        let row = t.row_by_label(label).unwrap_or(-1);
        Ok(t.string_entry(row, column.to_bytes()).0)
    }
    fn float_entry(&self, table: Table, row: i32, column: &'static CStr) -> Answer<(f32, bool)> {
        Ok(self.table_of(table).need()?.float_entry(row, column.to_bytes()))
    }
    fn table_rows(&self, table: Table) -> Answer<i32> {
        Ok(self.table_of(table).need()?.rows())
    }
    fn string_entry(&self, table: Table, row: i32, column: &'static CStr) -> Answer<Vec<u8>> {
        Ok(self.table_of(table).need()?.string_entry(row, column.to_bytes()).0)
    }
    fn string_entry_by_labels(&self, table: Table, row_label: &[u8], column: &[u8]) -> Answer<Vec<u8>> {
        let t = self.table_of(table).need()?;
        let row = t.row_by_label(row_label).unwrap_or(-1);
        Ok(t.string_entry(row, column).0)
    }
}

impl Settings for RulesView<'_> {
    fn floats_exact(&self) -> bool {
        true
    }
    fn set_slot_global(&mut self, slot: i32) {
        self.server.damage_slot = slot;
    }
    fn debug_fixed_damage(&self) -> bool {
        false
    }
    fn in_game_gui_flag(&self) -> Answer<bool> {
        Ok(false)
    }
    fn forced_d20(&self) -> i32 {
        0
    }
    fn debug_damage_multiplier(&self) -> i32 {
        0
    }
}

impl Calls for RulesView<'_> {
    fn int_combat_bonus(&self, c: ObjectId) -> i32 {
        if !self.server.tactical_int_combat {
            return 0;
        }
        let Some(cr) = self.creature(c) else {
            return 0;
        };
        let is_party = cr.party_member != 0
            || cr.player_created != 0
            || c.0 == self.server.player
            || self.server.party.contains(&c.0);
        if !is_party {
            return 0;
        }
        // GFF abilities order: [STR, DEX, INT, WIS, CON, CHA]
        let int_score = cr.stats.abilities[2] as i32;
        ((int_score - 10).div_euclid(2)).max(0)
    }
    fn attack_resolving(&mut self, _c: ObjectId, target: u32) {
        if let Some(seed) = self.replay_seed.take() {
            self.server.rand_seed = seed;
        }
        self.resolving.push((target, self.server.rand_seed));
    }
    fn on_hit_properties(&mut self, c: ObjectId, target: ObjectId, _offhand: u32, _critical: u32) -> Answer<()> {
        tsl_combat::onhit::on_hit_properties(self, c, Some(target))
    }
    fn on_hit_visuals(&mut self, c: ObjectId, target: ObjectId) -> Answer<()> {
        tsl_combat::resolve::on_hit_visuals(self, c, Some(target))
    }
    fn voice_chat(&mut self, c: ObjectId, kind: u32) -> Answer<()> {
        self.combat.voice_chats.push((c, kind));
        Ok(())
    }
    fn ranged_delivery(&mut self, c: ObjectId, target_id: u32) -> Answer<()> {
        tsl_combat::ranged::ranged_delivery(self, c, target_id)
    }
    fn attack_animation(&mut self, c: ObjectId, target_id: u32, animation_kind: u32, special: u16, forced: u32, forced_animation: u32) -> Answer<Vec<u8>> {
        let stats = self.creature_stats(c).need()?;
        let target_is_creature = self.creature(ObjectId(target_id)).is_some();
        let target_sized = if target_is_creature { self.sized_model(ObjectId(target_id))? } else { false };
        let inputs = AnimationInputs {
            sized: self.sized_model(c)?,
            target_present: target_is_creature,
            target_sized,
            weapon_class: self.weapon_class(c)?,
            variants: self.c(c).combat_round.client_variants,
            has_feat_cf: has_feat(self, stats, 0xcf),
            level: level(self, stats, false)?,
            has_animation_11a: false,
        };
        let picked = animation::pick(self, animation_kind as u16, special, forced, forced_animation, inputs)?;
        self.round_mut(c)?.client_variants = picked.variants;
        let pause = self.round_get(c, RoundValue::PauseTimer);
        self.combat.attack_picks.push((c, picked.row, pause));
        Ok(animation::label(picked.row))
    }
    /// on the client creature.
    fn weapon_discharge_row(&mut self, c: ObjectId, special: u16) -> Answer<Vec<u8>> {
        let sized = self.sized_model(c)?;
        let class = self.weapon_class(c)?;
        let by_class = |sized_row: i32, rows: [i32; 4]| -> i32 {
            if sized {
                return sized_row;
            }
            match class {
                5 => rows[0],
                6 => rows[1],
                7 => rows[2],
                9 => rows[3],
                _ => 0,
            }
        };
        let row = if matches!(special, 0x52 | 0x12 | 0x1d) {
            by_class(0x169, [0x16a, 0x16b, 0x16c, 0x16d])
        } else if matches!(special, 0x1a | 0x5c | 0x1e) {
            by_class(0x121, [0xda, 0xe8, 0xf0, 0x161])
        } else if matches!(special, 0x4d | 0x14 | 0x1f) {
            by_class(0x15f, [0xdb, 0xe9, 0xf1, 0x162])
        } else {
            by_class(0x120, [0xd9, 0xe7, 0xef, 0x160])
        };
        let pause = self.round_get(c, RoundValue::PauseTimer);
        self.combat.attack_picks.push((c, row, pause));
        Ok(animation::label(row))
    }
    fn apply_new_effect(&mut self, c: ObjectId, effect: NewEffect, loading: u32, siblings: u32) -> Answer<()> {
        let e = self.build_effect(effect)?;
        let handle = self.add_loose(e);
        tsl_rules::effect_list::apply_effect(self, c, handle, loading, siblings)
    }
    /// on the target: links and visuals pass; else gameeffects.2da's row
    /// for the effect names the immunities (its columns) that stop it: the first the target
    /// has sends its message to the effect's creator (a creature) and to the target.
    fn immune_to_effect(&mut self, target: ObjectId, kind: u16, first_integer: i32, creator: u32) -> Answer<bool> {
        if kind == 0x28 || kind == 0x1e {
            return Ok(false);
        }
        let row = Self::effect_row(kind, first_integer);
        if row == 0 {
            return Ok(false);
        }
        let stats = self.creature_stats(target).need()?;
        let target_id = self.creature_id(target);
        for column in 0..IMMUNITY_COLUMNS {
            let (value, _) = self.tables.combat.game_effects.as_ref().need()?.int_entry_at(row, column + 1);
            if value.unwrap_or(0) == 0 {
                continue;
            }
            if tsl_rules::stats::effect_immunity(self, stats, column as u8, None)? {
                let Some(&(_, message)) = IMMUNITY_MESSAGES.iter().find(|m| m.0 == column) else { return Ok(true) };
                let data = Message::new(0).object(0, target_id);
                if let Some(maker) = self.creature(ObjectId(creator)).map(|c| c.object.id) {
                    self.send_feedback(maker, message, Some(data.clone()));
                }
                self.send_feedback(target, message, Some(data));
                return Ok(true);
            }
        }
        Ok(false)
    }
    /// Nothing is cast in the view: no spell to break.
    fn concentration_level(&self, _c: ObjectId) -> Answer<Option<i32>> {
        Ok(None)
    }
    /// The client always tracks (its notes are recorded, not drawn).
    fn client_tracks(&self, _client_id: u32) -> Answer<bool> {
        Ok(true)
    }
    fn set_animation(&mut self, c: ObjectId, animation: u16) -> Answer<()> {
        if let Some(cr) = self.owned(c) {
            cr.object.animation = u32::from(animation);
        }
        self.combat.animations.push((c, animation));
        Ok(())
    }
    /// The world holds no orientation lock (the locks are recorded, not kept): none.
    fn orientation_lock(&self, _c: ObjectId) -> Answer<u32> {
        Ok(INVALID)
    }
    fn lock_orientation(&mut self, c: ObjectId, target: u32) -> Answer<()> {
        self.combat.orientation_locks.push((c, target));
        Ok(())
    }
    fn set_combat_mode(&mut self, c: ObjectId, mode: u32) -> Answer<()> {
        self.combat.combat_modes.push((c, mode));
        Ok(())
    }
    fn run_script(&mut self, c: ObjectId, slot: u8) -> Answer<()> {
        self.combat.scripts.push((c, slot));
        Ok(())
    }
    fn client_set_last_target(&mut self, id: u32) -> Answer<()> {
        self.combat.client_last_targets.push(id);
        Ok(())
    }
    /// The leader: the first of the client's party, else the player.
    fn party_is_leader(&self, id: u32) -> Answer<bool> {
        Ok(self.server.client_party.first().copied().unwrap_or(self.server.player) == id)
    }
    fn set_combat_state(&mut self, c: ObjectId, id: u32) -> Answer<()> {
        self.combat.combat_states.push((c, id));
        Ok(())
    }
    fn broadcast_battle_cry(&mut self, c: ObjectId) -> Answer<()> {
        self.combat.battle_cries.push(c);
        Ok(())
    }
    fn door_by_id(&self, id: u32) -> Answer<Option<ObjectId>> {
        Ok(self.breakable(id).filter(|d| d.kind == crate::breakable::TYPE_DOOR).map(|_| ObjectId(id)))
    }
    /// CSWSObject::GetReputation(id, 0) from the creature: how it regards `id`, as the
    /// simulation filled it in.
    fn reputation(&self, c: ObjectId, id: u32) -> Answer<i32> {
        self.reputations.iter().find(|r| r.0 == id && r.1 == c.0).map(|r| r.2).ok_or(Left)
    }
    /// CSWSObject::GetAIStateReputation(id): `id`'s GetReputation of the creature
    /// 1 a friend (90 and up), 2 an enemy (below 11), 0 neutral; 50 (neutral) for no object.
    fn ai_state_reputation(&self, c: ObjectId, id: u32) -> Answer<u8> {
        let r = if self.creature(ObjectId(id)).is_some() { self.reputation(ObjectId(id), c.0)? } else { 0x32 };
        Ok(if r < 0x5a {
            if r < 0xb { 2 } else { 0 }
        } else {
            1
        })
    }
    /// : tsl-ai's search over what the simulation supplied (`ai_view.rs`); no
    /// new target without it.
    fn find_new_target(&mut self, c: ObjectId, range: f32, exclude: u32, previous: u32) -> Answer<u32> {
        if self.ai.is_none() {
            return Ok(INVALID);
        }
        tsl_ai::target::find_new_target(self, c, range, exclude, previous)
    }
    /// CSWSCreature::MaxAttackRange: with a ranged weapon 20 m when `flag` is set
    /// else the base item's range taken as 30 m
    /// melee against a creature, tsl-combat's lift (`range::max_melee_range`: GetUseRange's 1.4
    /// plus 0.1 choreographed, else DesiredAttackRange's 1.6 and both HITRADIUS entries, plus
    /// 0.5); against anything else 2.7.
    fn max_attack_range(&self, c: ObjectId, target: u32, choreographed: u32, flag: u32) -> Answer<f32> {
        let ranged = self.item_in_slot(c, SLOT_RIGHT)?.map(|item| self.item_base(item)).transpose()?.flatten().is_some_and(|b| self.base_field(b, BaseItemField::Ranged) != 0);
        if ranged {
            return Ok(if flag != 0 { 20.0 } else { 30.0 });
        }
        Ok(tsl_combat::range::max_melee_range(self, c, target, choreographed != 0)?.unwrap_or(2.7))
    }
    /// No walkmesh here: every line is clear (the simulation's own check is noted as a gap).
    fn clear_line_of_sight(&self, _c: ObjectId, _from: [f32; 3], to: [f32; 3], _target_id: u32) -> Answer<(bool, [f32; 3])> {
        Ok((true, to))
    }
    fn combat_activity(&mut self, c: ObjectId, kind: u32) -> Answer<()> {
        // : 4 clears 0xf, 1 clears 0xff; held bits (e.g.
        // KEEP_ACTIVITY_SPELLS preserving stealth bit 0) survive.
        let held = self.field(c, crate::creature_new::HELD_ACTIVITIES);
        let mask = match kind {
            4 => 0xf,
            1 => 0xff,
            _ => 0,
        } & !held;
        if mask != 0 {
            self.combat.activities.push((c, mask));
        }
        Ok(())
    }
    fn queue_attack_action(&mut self, c: ObjectId, front: bool, params: AttackActionParams) -> Answer<()> {
        self.combat.queued_attacks.push((c, front, params));
        Ok(())
    }
    fn clear_all_actions(&mut self, c: ObjectId, flag: u32) -> Answer<()> {
        self.combat.cleared_actions.push((c, flag));
        Ok(())
    }
    fn add_combat_node_front(&mut self, c: ObjectId) -> Answer<()> {
        self.combat.combat_nodes.push(c);
        Ok(())
    }
    fn action_manager(&mut self, c: ObjectId, kind: u32) -> Answer<()> {
        self.combat.action_manager.push((c, kind));
        Ok(())
    }
    fn paused(&self) -> Answer<bool> {
        Ok(false)
    }
    fn creature_by_object_id(&self, id: u32) -> Answer<Option<ObjectId>> {
        Ok(self.creature(ObjectId(id)).map(|c| c.object.id))
    }
    fn area_of(&self, c: ObjectId) -> Answer<u32> {
        Ok(self.c(c).object.area.0)
    }
    /// tsl-world names an area by its id already.
    fn area_id(&self, area: u32) -> Answer<u32> {
        Ok(area)
    }
    fn player_character_id(&self) -> Answer<u32> {
        Ok(self.server.player)
    }
    fn is_player_character(&self, id: u32) -> Answer<bool> {
        Ok(self.server.player == id || self.server.extra_players.contains(&id))
    }
    fn auto_pause_round_end(&mut self, _c: ObjectId) -> Answer<bool> {
        Ok(false)
    }
    fn client_sized_model(&self, c: ObjectId) -> Answer<bool> {
        self.sized_model(c)
    }
    fn client_weapon_class(&self, c: ObjectId) -> Answer<u8> {
        self.weapon_class(c)
    }
    fn client_variants(&self, c: ObjectId) -> Answer<(u32, u32)> {
        Ok(self.c(c).combat_round.client_variants)
    }
    fn set_client_variants(&mut self, c: ObjectId, variants: (u32, u32)) -> Answer<()> {
        self.round_mut(c)?.client_variants = variants;
        Ok(())
    }
    fn client_level(&self, c: ObjectId) -> Answer<u8> {
        let stats = self.creature_stats(c).need()?;
        level(self, stats, false)
    }
    fn restore_force_points(&mut self, _c: ObjectId) -> Answer<()> {
        Ok(())
    }
    fn set_activity(&mut self, c: ObjectId, kind: u32) -> Answer<()> {
        let held = self.field(c, crate::creature_new::HELD_ACTIVITIES);
        let mask = kind & !held;
        if mask != 0 {
            self.combat.activities.push((c, mask));
        }
        Ok(())
    }
    fn pause_ready_animation(&self, c: ObjectId) -> Answer<u16> {
        Ok(if self.field(c, 0x520) != 0 { 0x2711 } else { 10000 })
    }
    /// appearance.2da's HITRADIUS of the creature.
    fn hit_radius(&self, c: ObjectId) -> Answer<f32> {
        let row = self.c(c).appearance.appearance_type as i32;
        let table = self.tables.combat.appearance.as_ref().need()?;
        Ok(table.float_entry(row, b"HITRADIUS").0)
    }
    #[allow(clippy::too_many_arguments)]
    fn client_shoot(&mut self, c: ObjectId, target: u32, point: [f32; 3], travel: u32, result: u8, hand: u32, ammunition: u8, sniper: bool, field_18: u32) -> Answer<()> {
        self.combat.shots.push(Shot { attacker: c, target, point, travel, result, hand, ammunition, sniper, field_18 });
        Ok(())
    }
    fn release_orientation_lock(&mut self, c: ObjectId) -> Answer<()> {
        self.combat.orientation_locks.push((c, INVALID));
        Ok(())
    }
    fn note_temp_killed(&mut self, c: ObjectId) -> Answer<()> {
        self.combat.temp_killed.push(c);
        Ok(())
    }
    fn award_kill_experience(&mut self, c: ObjectId) -> Answer<()> {
        let faction = self.c(c).stats.faction;
        let damager = tsl_combat::creature_field::LAST_KILLER;
        let damager = self.creature_field(c, damager);
        self.combat.kill_experience_at.push((faction, damager));
        self.combat.kill_experience.push(c);
        Ok(())
    }
    fn end_combat_round(&mut self, c: Self::Creature, flag: u32) -> Answer<()> {
        if self.round_end_lifted {
            return tsl_combat::round::end_combat_round(self, c, flag);
        }
        self.combat.round_ends.push((c, flag));
        Ok(())
    }
    fn first_queued_action_kind(&self, c: ObjectId) -> Answer<Option<u32>> {
        Ok(self.queued_action_heads.get(&c.0).copied())
    }
    fn join_first_faction(&mut self, c: ObjectId) -> Answer<()> {
        self.combat.faction_members.push((c, 0));
        if let Some(creature) = self.owned(c) {
            creature.stats.faction = 0;
        }
        Ok(())
    }
    fn auto_close_panels(&mut self, c: ObjectId) -> Answer<()> {
        self.combat.panels_closed.push(c);
        Ok(())
    }
    fn update_action_queue(&mut self, c: ObjectId) -> Answer<()> {
        self.combat.action_queue_updates.push(c);
        Ok(())
    }
    fn module_id(&self) -> Answer<u32> {
        Ok(self.server.module)
    }
    /// The simulation's encounters aren't modelled here: the encounter is taken to be there.
    fn encounter_remove(&mut self, c: ObjectId, encounter: u32) -> Answer<bool> {
        self.combat.encounters_left.push((c, encounter));
        Ok(true)
    }
    fn death_auto_pause(&mut self, c: ObjectId) -> Answer<()> {
        self.combat.death_auto_pauses.push(c);
        Ok(())
    }
    fn player_death_gui(&mut self, c: ObjectId) -> Answer<()> {
        if self.server.player == c.0 {
            self.combat.player_deaths.push(c);
        }
        Ok(())
    }
}

impl Fields for RulesView<'_> {
    fn visible_flags(&self, v: (ObjectId, u16)) -> Answer<u8> {
        Ok(self.c(v.0).perception.get(v.1 as usize).map_or(0, |p| p.flags))
    }
    /// Commandable, IsDestroyable, the debilitating state (which the state
    /// effects set) and the AI state word are the creature's own; the rest the round keeps.
    fn creature_field(&self, c: ObjectId, field: CreatureField) -> u32 {
        let fields = &self.c(c).combat_round.creature_fields;
        let v = match field.0 {
            0xec => self.c(c).commandable,
            0xf0 => self.c(c).is_destroyable,
            0xfc => self.c(c).object.plot,
            0x260 => self.c(c).force_always_update,
            0x504 => self.c(c).ambient_animation as u32,
            0x101c => self.c(c).primary_range,
            0x1020 => self.c(c).secondary_range,
            0xff5 => self.c(c).effect_fields.held as u32,
            0x1114 => self.c(c).effect_fields.ai_state as u32,
            _ => match fields.iter().find(|f| f.0 == field.0) {
                Some(f) => f.1,
                // The encounter a creature was spawned by: none until set.
                None if field.0 == 0x1148 => 0x7f00_0000,
                // Else the constructor's value (the detect mode is on as made: creature_new.rs).
                None => self.c(c).field(field.0, 4),
            },
        };
        match field.1 {
            1 => v & 0xff,
            2 => v & 0xffff,
            _ => v,
        }
    }
    fn set_creature_field(&mut self, c: ObjectId, field: CreatureField, value: u32) {
        let value = match field.1 {
            1 => value & 0xff,
            2 => value & 0xffff,
            _ => value,
        };
        match field.0 {
            0xec => {
                if let Some(creature) = self.owned(c) {
                    creature.commandable = value;
                }
            }
            0xf0 => {
                if let Some(creature) = self.owned(c) {
                    creature.is_destroyable = value;
                }
            }
            0xfc | 0x260 | 0x101c => {
                if let Some(creature) = self.owned(c) {
                    *match field.0 {
                        0xfc => &mut creature.object.plot,
                        0x260 => &mut creature.force_always_update,
                        _ => &mut creature.primary_range,
                    } = value;
                }
            }
            0x504 => {
                if let Some(creature) = self.owned(c) {
                    creature.ambient_animation = value as u8;
                }
            }
            0xff5 => {
                if let Some(creature) = self.owned(c) {
                    creature.effect_fields.held = value as u8;
                }
            }
            0x1114 => {
                if let Some(creature) = self.owned(c) {
                    creature.effect_fields.ai_state = value as u16;
                }
            }
            _ => self.set_field(c, field.0, value),
        }
    }
    fn appearance_row(&self, c: ObjectId) -> Answer<u16> {
        Ok(self.c(c).appearance.appearance_type)
    }
    fn property_param1_value(&self, p: (crate::rules_view::ItemRef, u8, u16)) -> u8 {
        self.property_of(p).param1_value
    }
    fn stats_byte(&self, s: ObjectId, offset: u16) -> u8 {
        use tsl_rules::Ability::*;
        match offset {
            0xee => self.ability_modifier(s, Str) as u8,
            0xf0 => self.ability_modifier(s, Dex) as u8,
            0xf2 => self.ability_modifier(s, Con) as u8,
            0xf4 => self.ability_modifier(s, Int) as u8,
            0xf6 => self.ability_modifier(s, Wis) as u8,
            0xf8 => self.ability_modifier(s, Cha) as u8,
            0xed => self.c(s).stats.abilities[0],
            0xef => self.c(s).stats.abilities[1],
            0xf1 => self.c(s).stats.abilities[4],
            0xf3 => self.c(s).stats.abilities[2],
            0xf5 => self.c(s).stats.abilities[3],
            0xf7 => self.c(s).stats.abilities[5],
            0x120 => self.field(s, STATS_FLAT_DAMAGE_BONUS_KEY) as u8,
            _ => 0,
        }
    }
    fn object_dead(&self, o: ObjectId) -> Answer<bool> {
        if let Some(d) = self.breakable(o.0) {
            return Ok(d.dead());
        }
        self.dead(o)
    }
    /// A door that is open: no target for a round.
    fn object_blocks_attacks(&self, o: ObjectId) -> Answer<bool> {
        Ok(self.breakable(o.0).is_some_and(|d| d.kind == crate::breakable::TYPE_DOOR && d.open_state != 0))
    }
    fn orientation(&self, c: ObjectId) -> [f32; 3] {
        self.c(c).object.orientation.map(f32::from_bits)
    }
    fn assured_hit(&self, c: ObjectId) -> i32 {
        self.c(c).effect_fields.assured_hit as i32
    }
    fn assured_deflection(&self, c: ObjectId) -> (i32, i32) {
        let f = &self.c(c).effect_fields;
        (f.assured_deflection as i32, f.deflection_has_amount as i32)
    }
    fn throwing_lightsaber(&self, c: ObjectId) -> i32 {
        self.c(c).effect_fields.lightsaber_throw as i32
    }
    fn casting_spell(&self, c: ObjectId) -> i32 {
        self.c(c).effect_fields.effect_spell_id
    }
    /// The client creature faces as the server's does.
    fn client_facing(&self, c: ObjectId) -> Answer<Option<[f32; 3]>> {
        Ok(Some(self.orientation(c)))
    }
    fn effect_int_count(&self, e: (ObjectId, u32)) -> i32 {
        self.effect_of(e).data.count
    }
    fn set_effect_int(&mut self, e: (ObjectId, u32), i: usize, value: i32) {
        self.effect_mut(e).data.set_int(i, value);
    }
    fn remove_effect_by_id(&mut self, o: ObjectId, id: u64) -> Answer<()> {
        tsl_rules::effect_list::remove_effect_by_id(self, o, id).map(|_| ())
    }
    fn effect_id(&self, e: (ObjectId, u32)) -> u64 {
        self.effect_of(e).data.id
    }
    fn damage_immunity_by_flags(&self, o: ObjectId, flags: u16) -> Answer<i8> {
        // A door's own virtual is CSWSObject's, which reads the object's immunity
        // array: a door has none set.
        if self.breakable(o.0).is_some() {
            return Ok(0);
        }
        tsl_rules::effect_handlers::damage_immunity_by_flags(self, o, flags)
    }
    fn object_max_hit_points(&self, o: ObjectId) -> Answer<i16> {
        if let Some(d) = self.breakable(o.0) {
            return Ok(d.max_hit_points as i16);
        }
        tsl_rules::creature::max_hit_points_virtual(self, o, true)
    }
    fn hit_points_alone(&self, o: ObjectId) -> Answer<i16> {
        if let Some(d) = self.breakable(o.0) {
            return Ok(d.hit_points as i16);
        }
        Ok(self.creature(o).need()?.object.current_hp as i16)
    }
    fn set_hit_points_field(&mut self, o: ObjectId, value: i32) {
        if let Some(d) = self.breakables.get_mut(&o.0) {
            d.hit_points = value;
            return;
        }
        if let Some(c) = self.owned(o) {
            c.object.current_hp = value as u32;
        }
    }
    fn min_one_hp(&self, o: ObjectId) -> u32 {
        self.creature(o).map_or_else(|| self.breakable(o.0).map_or(0, |d| d.min_one_hp), |c| c.object.min_one_hp)
    }
    fn bonus_hit_points(&self, c: ObjectId) -> i16 {
        self.c(c).object.bonus_hp as i16
    }
    fn set_bonus_hit_points(&mut self, c: ObjectId, value: i32) {
        if let Some(creature) = self.owned(c) {
            creature.object.bonus_hp = value as u32;
        }
    }
    /// A door (AsSWSDoor or AsSWSPlaceable non-null).
    fn object_breakable(&self, o: ObjectId) -> Answer<bool> {
        Ok(self.breakable(o.0).is_some())
    }
    fn object_is_item(&self, _o: ObjectId) -> Answer<bool> {
        Ok(false)
    }
    /// CSWSItem, the DoorCutting flag the item property 64's handler sets once the item
    /// was equipped (`Item::equipped_fields`).
    fn item_breaks_objects(&self, item: crate::rules_view::ItemRef) -> u32 {
        self.item(item).equipped_fields.door_cutting
    }
    fn is_player_creature(&self, id: u32) -> Answer<bool> {
        Ok(id != INVALID && (self.server.player == id || self.server.client_party.contains(&id)))
    }
    fn temporary_hit_points_start(&self, _s: ObjectId) -> u16 {
        0
    }
    fn set_flat_damage_bonus(&mut self, s: ObjectId, value: i8) {
        self.set_field(s, STATS_FLAT_DAMAGE_BONUS_KEY, value as u8 as u32);
    }
    fn set_last_special(&mut self, c: ObjectId, value: u32) {
        self.set_field(c, 0x594, value);
    }
    fn set_last_result_class(&mut self, c: ObjectId, value: u32) {
        self.set_field(c, 0x59c, value);
    }
    fn last_result_class(&self, c: ObjectId) -> i32 {
        self.field(c, 0x59c) as i32
    }
    fn animation_kind(&self, c: ObjectId) -> u32 {
        self.c(c).object.animation & 0xffff
    }
    /// The view's objects are creatures.
    fn object_type_byte(&self, _o: ObjectId) -> Answer<u8> {
        Ok(5)
    }
    fn animation_dword(&self, c: ObjectId) -> u32 {
        self.c(c).object.animation
    }
    fn effect_subtype(&self, e: (ObjectId, u32)) -> Answer<u16> {
        Ok(self.effect_of(e).subtype)
    }
    fn set_last_damage(&mut self, c: ObjectId, slot: usize, value: i32) -> Answer<()> {
        if let Some(cr) = self.owned(c)
            && let Some(x) = cr.effect_fields.last_damage.get_mut(slot)
        {
            *x = value;
        }
        Ok(())
    }
    fn set_current_force_points(&mut self, s: ObjectId, value: i16) -> Answer<()> {
        if let Some(cr) = self.owned(s) {
            cr.stats.rules.current_force_points = value;
        }
        Ok(())
    }
    fn stats_faction(&self, s: ObjectId) -> Answer<u32> {
        Ok(self.c(s).stats.faction)
    }
    fn strength_modifier(&self, s: ObjectId) -> i8 {
        self.ability_modifier(s, tsl_rules::Ability::Str)
    }
}

impl History for RulesView<'_> {
    fn history_len(&self, a: (ObjectId, u8)) -> i32 {
        self.c(a.0).combat_round.lists(a.1).history.len() as i32
    }
    fn history_first(&self, a: (ObjectId, u8)) -> Answer<Vec<u8>> {
        Ok(self.c(a.0).combat_round.lists(a.1).history.first().need()?.0.to_vec())
    }
    fn history_push(&mut self, a: (ObjectId, u8), entry: &[u8]) -> Answer<()> {
        let bytes: [u8; crate::round::HISTORY_ENTRY] = entry.try_into().map_err(|_| Left)?;
        self.round_mut(a.0)?.lists_mut(a.1).history.push(HistoryEntry(bytes));
        Ok(())
    }
    fn history_pop_front(&mut self, a: (ObjectId, u8)) -> Answer<()> {
        let history = &mut self.round_mut(a.0)?.lists_mut(a.1).history;
        if history.is_empty() {
            return Err(Left);
        }
        history.remove(0);
        Ok(())
    }
}

// --- the combat information (tsl-combat's combat_info.rs) ---------------------------------------

/// The stats' CSWSCombatInfo as tsl-world holds it, from the block UpdateCombatInformation builds
/// (the nodes known: nothing pending for a saver).
pub fn combat_info_of(b: &tsl_combat::combat_info::CombatInfoBlock) -> crate::stats::CombatInfo {
    let nodes = |n: &[tsl_combat::combat_info::CombatNode]| n.iter().map(|n| crate::stats::CombatNode { bytes: n.0 }).collect();
    crate::stats::CombatInfo {
        head: b.head,
        off_hand_weapon: b.off_hand_weapon,
        off_hand_crit: b.off_hand_crit,
        attacks: nodes(&b.attacks),
        damages: nodes(&b.damages),
        right_equip: b.right_equip,
        left_equip: b.left_equip,
        right_string: b.right_string.clone(),
        left_string: b.left_string.clone(),
        damage_dice: b.damage_dice,
        damage_die: b.damage_die,
        nodes_pending: false,
    }
}

impl tsl_combat::combat_info::CombatInfos for RulesView<'_> {
    /// tsl-world's stats always hold one (the stats constructor makes it).
    fn has_combat_info(&self, _s: ObjectId) -> Answer<bool> {
        Ok(true)
    }
    /// Left for a creature the view only reads.
    fn replace_combat_info(&mut self, s: ObjectId, info: tsl_combat::combat_info::CombatInfoBlock) -> Answer<()> {
        let c = self.owned(s).ok_or(Left)?;
        c.stats.combat_info = combat_info_of(&info);
        Ok(())
    }
}

impl tsl_combat::state::StateCalls for RulesView<'_> {
    /// tsl-world has no client creature: recorded for a client to take.
    fn client_combat_state(&mut self, c: ObjectId, state: u32) -> Answer<()> {
        self.combat.state.client_combat_states.push((c, state));
        Ok(())
    }
    fn client_combat_mode_off(&mut self, c: ObjectId) -> Answer<()> {
        self.combat.state.client_combat_modes_off.push(c);
        Ok(())
    }
    fn set_activity_flag(&mut self, c: ObjectId, kind: u32, on: u32) -> Answer<()> {
        self.combat.state.activity_flags.push((c, kind, on));
        Ok(())
    }
    fn update_mode_effects(&mut self, c: ObjectId) -> Answer<()> {
        self.combat.state.mode_effect_updates.push(c);
        Ok(())
    }
    /// The faction's members as the view holds them: the area's creatures of the creature's
    /// faction in the area's order (the faction's own list keeps them in the order they joined,
    /// which loading an area gives too), the creature among them; Left without the area's order.
    fn faction_members(&self, c: ObjectId) -> Answer<Vec<u32>> {
        let faction = self.c(c).stats.faction;
        let order = self.area_order.as_ref().need()?;
        Ok(order.iter().copied().filter(|&id| self.creature(ObjectId(id)).is_some_and(|m| m.stats.faction == faction)).collect())
    }
    fn excite(&mut self, c: ObjectId, kind: u8) -> Answer<()> {
        self.combat.state.excitements.push((c, kind));
        Ok(())
    }
    fn area_objects(&self, _c: ObjectId) -> Answer<Vec<u32>> {
        self.area_order.clone().need()
    }
    fn clear_hostile_actions(&mut self, c: ObjectId, versus: Option<u32>) -> Answer<()> {
        self.combat.state.hostile_clears.push((c, versus));
        Ok(())
    }
    fn gui_timing_event(&mut self, c: ObjectId, on: u32, kind: u8, ms: u32) -> Answer<()> {
        self.combat.state.gui_timing.push((c, on, kind, ms));
        Ok(())
    }
    fn round_actions(&self, r: ObjectId) -> Answer<Vec<RoundActionData>> {
        Ok(self.c(r).combat_round.actions.iter().cloned().collect())
    }
    fn remove_round_action(&mut self, r: ObjectId, index: usize) -> Answer<()> {
        let actions = &mut self.round_mut(r)?.actions;
        if index >= actions.len() {
            return Err(Left);
        }
        actions.remove(index);
        Ok(())
    }
    /// An item the view holds (an equipped one; the rest of the world's items aren't the view's:
    /// Left).
    fn item_exists(&self, id: u32) -> Answer<bool> {
        use tsl_rules::Server;
        if self.item_by_id(id)?.is_some() { Ok(true) } else { Err(Left) }
    }
    fn add_equip_actions(&mut self, c: ObjectId, item: u32, slot: u32, run: u32, x: u32) -> Answer<()> {
        self.combat.state.equip_actions.push((c, item, slot, run, x));
        Ok(())
    }
    fn add_unequip_actions(&mut self, c: ObjectId, item: u32, to: u32, run: u32) -> Answer<()> {
        self.combat.state.unequip_actions.push((c, item, to, run));
        Ok(())
    }
    fn queue_wait_action(&mut self, c: ObjectId) -> Answer<()> {
        self.combat.state.wait_actions.push(c);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::creature::Creature;
    use crate::effects::Effect;
    use crate::rules_view::{RulesServer, RulesView};
    use crate::tables::RuleTables;
    use tsl_combat::damage::{damage_reduction, damage_resistance};

    #[test]
    fn damage_resistance_and_reduction_absorb_spell_damage_when_feedback_is_zero() {
        let tables = RuleTables::load(|_| None);
        let caster_id = ObjectId(0x10);
        let target_id = ObjectId(0x20);
        let mut caster = Creature::new(caster_id);
        let mut target = Creature::new(target_id);
        // Resistance (kind 2): resists electrical (0x40), 10 per hit, 25 total limit.
        let mut res = GameEffect::new(1, 1);
        res.kind = tsl_combat::effect_type::RESISTANCE;
        res.ints = Some(vec![0x40, 10, 25, 0, 0]);
        // Reduction (kind 12): reduces 8 dmg against power < 2, 20 total limit.
        let mut red = GameEffect::new(2, 1);
        red.kind = tsl_combat::effect_type::REDUCTION;
        red.ints = Some(vec![8, 2, 20]);
        target.effects.push(Effect { key: 1, data: res });
        target.effects.push(Effect { key: 2, data: red });
        let mut view = RulesView::new_mut(&tables, vec![&mut caster, &mut target], RulesServer::default());

        // Spell/Force Shock/grenade path calls with simulate = 0, feedback = 0, notes = 0.
        let after_res = damage_resistance(&mut view, target_id, Some(caster_id), 17, 0x40, 0, 0, 0).expect("resistance must not return Left");
        assert_eq!(after_res, 7, "17 electrical damage minus 10 resistance = 7");
        assert!(view.combat.sends.iter().any(|(who, kind, _)| *who == target_id && *kind == 0x42));
        assert!(view.combat.sends.iter().any(|(who, kind, _)| *who == caster_id && *kind == 0x42));

        let after_red = damage_reduction(&mut view, target_id, Some(caster_id), 15, 0, 0, 0).expect("reduction must not return Left");
        assert_eq!(after_red, 7, "15 damage minus 8 reduction = 7");
        assert!(view.combat.sends.iter().any(|(who, kind, _)| *who == target_id && *kind == 0x43));
        assert!(view.combat.sends.iter().any(|(who, kind, _)| *who == caster_id && *kind == 0x43));
    }

    #[test]
    fn spell_round_create_new_attack_actions_does_not_clog_combat_queue() {
        use tsl_combat::creature_field;
        use tsl_combat::round;

        let tables = RuleTables::load(|name| {
            if name.eq_ignore_ascii_case("appearance") {
                Some(b"2DA V2.0\n\n   HITRADIUS\n0  0.5\n".to_vec())
            } else {
                None
            }
        });
        let pc_id = ObjectId(0x10);
        let ally_id = ObjectId(0x20);
        let enemy_id = ObjectId(0x30);

        let mk = |id: ObjectId, pos: [f32; 3]| {
            let mut c = Creature::new(id);
            c.object.set_position(pos.map(f32::to_bits), false);
            c.object.set_current_hp(50);
            c
        };

        // 1. Self-buff out of combat (Force Speed: spell_round=1, SECOND_TARGET=own, no enemies in range):
        // must stop attacking and queue ZERO basic attacks.
        {
            let mut pc = mk(pc_id, [0.0, 0.0, 0.0]);
            let mut view = RulesView::new_mut(&tables, vec![&mut pc], RulesServer::default());
            view.reputations.push((pc_id.0, pc_id.0, 100));
            view.set_creature_field(pc_id, creature_field::SECOND_TARGET, pc_id.0);
            round::create_new_attack_actions(&mut view, pc_id, 0, 1, INVALID).expect("self-buff");
            assert!(view.creature(pc_id).unwrap().combat_round.actions.is_empty(), "self-buff must not queue a basic attack");
            assert!(view.combat.combat_modes.contains(&(pc_id, 0)), "self-buff with no nearby enemy should stop attacking");
        }

        // 2. Hostile spell at range (Force Shock: spell_round=1, melee caster with HITRADIUS=0.5 ->
        // max_melee_range=3.1 + 2.0 = 5.1 m, hostile enemy at 10 m):
        // must NOT auto-queue a follow-up basic attack.
        {
            let mut pc = mk(pc_id, [0.0, 0.0, 0.0]);
            let mut enemy = mk(enemy_id, [10.0, 0.0, 0.0]);
            let mut view = RulesView::new_mut(&tables, vec![&mut pc, &mut enemy], RulesServer::default());
            view.reputations.push((enemy_id.0, pc_id.0, 0));
            view.set_creature_field(pc_id, creature_field::SECOND_TARGET, enemy_id.0);
            round::create_new_attack_actions(&mut view, pc_id, 0, 1, INVALID).expect("ranged spell");
            assert!(view.creature(pc_id).unwrap().combat_round.actions.is_empty(), "out-of-range spell must not queue a basic attack");
        }

        // 3. Friendly ally buff/heal (spell_round=1, rep=100 >= 0xb, target != own):
        // must NOT queue a basic attack on the ally.
        {
            let mut pc = mk(pc_id, [0.0, 0.0, 0.0]);
            let mut ally = mk(ally_id, [1.5, 0.0, 0.0]);
            let mut view = RulesView::new_mut(&tables, vec![&mut pc, &mut ally], RulesServer::default());
            view.reputations.push((ally_id.0, pc_id.0, 100));
            view.set_creature_field(pc_id, creature_field::SECOND_TARGET, ally_id.0);
            round::create_new_attack_actions(&mut view, pc_id, 0, 1, INVALID).expect("ally heal");
            assert!(view.creature(pc_id).unwrap().combat_round.actions.is_empty(), "ally heal/buff must not queue an attack");
        }

        // 4. Non-empty combat round queue (player already queued another power):
        // must NOT inject a basic attack into the existing queue.
        {
            let mut pc = mk(pc_id, [0.0, 0.0, 0.0]);
            let mut enemy = mk(enemy_id, [2.0, 0.0, 0.0]);
            let mut view = RulesView::new_mut(&tables, vec![&mut pc, &mut enemy], RulesServer::default());
            view.reputations.push((enemy_id.0, pc_id.0, 0));
            view.set_creature_field(pc_id, creature_field::SECOND_TARGET, enemy_id.0);
            let queued_spell = RoundActionData { kind: 9, target: enemy_id.0, ..RoundActionData::default() };
            view.round_action_push(pc_id, queued_spell).unwrap();
            round::create_new_attack_actions(&mut view, pc_id, 0, 1, INVALID).expect("non-empty queue");
            let actions = &view.creature(pc_id).unwrap().combat_round.actions;
            assert_eq!(actions.len(), 1, "existing queued power must not get a spurious basic attack appended");
            assert_eq!(actions[0].kind, 9);
        }

        // 5. Melee-range hostile spell with empty queue (enemy at 2.0 m <= 3.1 + 2.0):
        // DOES queue a single follow-up attack action on the hostile target.
        {
            let mut pc = mk(pc_id, [0.0, 0.0, 0.0]);
            let mut enemy = mk(enemy_id, [2.0, 0.0, 0.0]);
            let mut view = RulesView::new_mut(&tables, vec![&mut pc, &mut enemy], RulesServer::default());
            view.reputations.push((enemy_id.0, pc_id.0, 0));
            view.set_creature_field(pc_id, creature_field::SECOND_TARGET, enemy_id.0);
            round::create_new_attack_actions(&mut view, pc_id, 0, 1, INVALID).expect("melee spell");
            let actions = &view.creature(pc_id).unwrap().combat_round.actions;
            assert_eq!(actions.len(), 1, "melee-range spell with empty queue should follow up");
            assert_eq!(actions[0].kind, 1);
            assert_eq!(actions[0].target, enemy_id.0);
        }
    }

    #[test]
    fn end_combat_round_and_increment_timer_check_server_action_queue_head() {
        use tsl_combat::round;

        let tables = RuleTables::load(|name| {
            if name.eq_ignore_ascii_case("appearance") {
                Some(b"2DA V2.0\n\n   HITRADIUS\n0  0.5\n".to_vec())
            } else {
                None
            }
        });
        let pc_id = ObjectId(0x10);
        let npc_id = ObjectId(0x20);
        let mut pc = Creature::new(pc_id);
        pc.object.set_current_hp(50);
        let mut npc = Creature::new(npc_id);
        npc.object.set_current_hp(50);
        let server = RulesServer { player: pc_id.0, ..RulesServer::default() };
        let mut view = RulesView::new_mut(&tables, vec![&mut pc, &mut npc], server);
        view.round_set(pc_id, RoundValue::Active, 1);
        view.round_set(pc_id, RoundValue::Paused, 0);
        view.round_set(pc_id, RoundValue::SpellRound, 1);
        view.round_set(pc_id, RoundValue::Length, 3000);
        view.round_set(pc_id, RoundValue::Timer, 2900);

        // Head of server m_lQueuedActions is CAST_SPELL (0xf): spell round must stay active past Length.
        view.queued_action_heads.insert(pc_id.0, 0xf);
        assert_eq!(view.first_queued_action_kind(pc_id), Ok(Some(0xf)));
        round::increment_timer(&mut view, pc_id, 500).expect("increment_timer with cast head");
        assert_eq!(view.round_get(pc_id, RoundValue::Active), 1, "CAST_SPELL head must keep spell round open");
        assert_eq!(view.round_get(pc_id, RoundValue::Timer), 3400);

        // Clearing CAST_SPELL head allows the expired spell round to end normally.
        view.queued_action_heads.remove(&pc_id.0);
        round::increment_timer(&mut view, pc_id, 100).expect("increment_timer without cast head");
        assert_eq!(view.round_get(pc_id, RoundValue::Active), 0, "clearing CAST_SPELL head should end expired spell round");
        assert_eq!(view.round_get(pc_id, RoundValue::Timer), 0);

        // Non-PC EndCombatRound skips SCRIPT_ROUND_END when server m_lQueuedActions head is MOVE_TO_POINT (1).
        view.queued_action_heads.insert(npc_id.0, 1);
        round::end_combat_round(&mut view, npc_id, 1).expect("npc end round with move head");
        assert!(view.combat.scripts.is_empty(), "MOVE_TO_POINT head must suppress OnCombatRoundEnd");

        view.queued_action_heads.remove(&npc_id.0);
        round::end_combat_round(&mut view, npc_id, 1).expect("npc end round without move head");
        assert_eq!(view.combat.scripts, vec![(npc_id, round::SCRIPT_ROUND_END)]);
    }

    #[test]
    fn bashed_container_placeable_opens_with_zero_hp_and_is_not_destroyed() {
        use tsl_combat::effect_handlers::apply_damage;
        use crate::breakable::{Breakable, TYPE_PLACEABLE};
        const EVENT_DESTROY: u32 = 11;

        let tables = RuleTables::load(|_| None);
        let pc_id = ObjectId(0x10);
        let locker_id = ObjectId(0x55);
        let mut pc = Creature::new(pc_id);
        pc.object.set_current_hp(30);
        let mut view = RulesView::new_mut(&tables, vec![&mut pc], RulesServer { player: pc_id.0, ..RulesServer::default() });
        view.breakables.insert(
            locker_id.0,
            Breakable {
                kind: TYPE_PLACEABLE,
                position: [1.0, 0.0, 0.0],
                area: 1,
                plot: 0,
                hit_points: 15,
                max_hit_points: 15,
                bonus_hit_points: 0,
                min_one_hp: 0,
                open_state: 0,
                locked: 1,
                animation: 0x275c,
                hardness: 0,
                open_on_bash: true,
            },
        );
        let mut dmg = GameEffect::new(1, 1);
        dmg.kind = tsl_combat::effect_type::DAMAGE;
        dmg.creator = pc_id.0;
        let mut ints = vec![0i32; 22];
        ints[0] = 25; // Bludgeoning damage exceeding 15 HP
        ints[14] = 25; // TOTAL
        ints[0x11] = 1; // FLAGS (Bludgeoning)
        dmg.count = ints.len() as i32;
        dmg.ints = Some(ints);
        let handle = view.add_loose(dmg);
        let res = apply_damage(&mut view, Some(locker_id), Some(handle), 0);
        assert_eq!(res, Ok(1));

        let locker = view.breakables.get(&locker_id.0).expect("locker must still exist");
        assert_eq!(locker.hit_points, 0, "Bashed footlocker must have 0 HP (empty health bar)");
        assert_eq!(locker.locked, 0, "Bashed footlocker must unlock");
        assert_eq!(locker.open_state, 1, "Bashed footlocker must swing open");
        assert_eq!(locker.animation, 0x275b, "Bashed footlocker must use ANIMATION_PLACEABLE_OPEN");
        assert!(
            view.combat.events.iter().all(|ev| ev.kind != EVENT_DESTROY),
            "Bashed container placeable must NOT queue EVENT_DESTROY into a Remains pouch!"
        );
    }
}
