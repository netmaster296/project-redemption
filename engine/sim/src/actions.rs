//! The action queue: what each object is doing and will do, as a list of
//! CSWSObjectActionNodes, and the Action* engine functions that add to it.
//!
//! The planners here follow the handlers legacy-hook's world/actions.rs maps (each Action*
//! routine's gates: a calling object that is valid, exists, is a creature, is in an area, takes
//! commands; and the node it adds); `run` runs the queue (RunActions and the handlers).

use std::collections::VecDeque;

use tsl_nwscript::commands::actions::{self as rule, GROUP_CURRENT, GROUP_NEW, Groups, kind};
use tsl_nwscript::commands::{INVALID, kind as object_kind};
use tsl_nwscript::vm::Value;
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::events::Situation;
use crate::script::{ENGINE_LOCATION, Engine, Runner};

/// A node's parameter.
#[derive(Clone, Debug, PartialEq)]
pub enum Param {
    Int(i32),
    Float(f32),
    Object(u32),
    /// AddActionNodeParameter's new CExoString: "" stays a null string.
    String(Vec<u8>),
    /// The situation StackPopCommand made (ActionDoCommand's).
    Situation(Box<Situation>),
}

impl Param {
    /// The value word the node keeps for it, as the handlers copy it out: an int
    /// a float's bits, an object id (a string or a situation is a pointer: 0 here).
    pub fn word(&self) -> u32 {
        match self {
            Param::Int(v) => *v as u32,
            Param::Float(f) => f.to_bits(),
            Param::Object(o) => *o,
            Param::String(_) | Param::Situation(_) => 0,
        }
    }
}

/// A CSWSObjectActionNode.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub kind: u32,
    pub group: u16,
    pub params: Vec<Param>,
    /// : AddAction sets it; ClearAllActions takes a creature's node off only with it.
    pub clearable: bool,
}

impl Node {
    /// The parameter count.
    pub fn count(&self) -> usize {
        self.params.len()
    }

    /// The value word of parameter `i` (0 past the count: the constructor's zeros).
    pub fn word(&self, i: usize) -> u32 {
        self.params.get(i).map_or(0, Param::word)
    }

    pub fn int(&self, i: usize) -> i32 {
        self.word(i) as i32
    }

    pub fn float(&self, i: usize) -> f32 {
        f32::from_bits(self.word(i))
    }

    pub fn object(&self, i: usize) -> u32 {
        self.word(i)
    }

    pub fn text(&self, i: usize) -> &[u8] {
        match self.params.get(i) {
            Some(Param::String(s)) => s,
            _ => &[],
        }
    }

    /// A handler's memcpy into parameter `i` (its value word; the type stays).
    pub fn set_word(&mut self, i: usize, value: u32) {
        let Some(p) = self.params.get_mut(i) else { return };
        *p = match p {
            Param::Int(_) => Param::Int(value as i32),
            Param::Float(_) => Param::Float(f32::from_bits(value)),
            Param::Object(_) => Param::Object(value),
            _ => return,
        };
    }
}

/// An object's queue and the CSWSObject fields RunActions keeps beside it.
#[derive(Clone, Debug)]
pub struct Queue {
    pub nodes: VecDeque<Node>,
    pub groups: Groups,
    /// /: when the action now at the head began (RunActions sets it when it is
    /// (0, 0); a finished action clears it): AIActionWait counts from it.
    pub started: (u32, u32),
    /// : the type of the action running (0xffff between actions).
    pub running: u16,
    pub last_run: (u32, u32),
    pub animation_started: (u32, u32),
    /// : the open-door handler has re-added itself to open the door next run.
    pub door_pending: bool,
    /// CSWSCreature, and : the unlock handler has faced its target and
    /// started its animation, the lock handler its animation (`lock`).
    pub lock_faced: bool,
    pub unlock_animated: bool,
    pub lock_animated: bool,
    /// : AIActionHeal's animation started (tsl-actions' heal).
    pub healing: bool,
    /// : a mine action's working animation started (tsl-actions' mines).
    pub mine: bool,
    pub picking_up: bool,
    /// : a jump was made (tsl-actions' jump).
    pub jumped: bool,
    /// How often ClearAllActions(1) cleared the creature's combat round
    /// (CSWSCombatRound::ClearAllAttacks: the round is tsl-combat's, not here yet).
    pub attacks_cleared: u32,
}

impl Default for Queue {
    fn default() -> Queue {
        Queue {
            nodes: VecDeque::new(),
            groups: Groups::default(),
            started: (0, 0),
            running: 0xffff,
            last_run: (0, 0),
            animation_started: (0, 0),
            door_pending: false,
            lock_faced: false,
            unlock_animated: false,
            lock_animated: false,
            healing: false,
            mine: false,
            picking_up: false,
            jumped: false,
            attacks_cleared: 0,
        }
    }
}

impl Queue {
    fn node(&mut self, kind: u32, group: u16, params: Vec<Param>) -> Node {
        let (group, _) = self.groups.take(group);
        debug_assert!(params.len() <= 13);
        Node { kind, group, params, clearable: true }
    }

    /// CSWSObject::AddAction: at the tail. The group the node got.
    pub fn add(&mut self, kind: u32, group: u16, params: Vec<Param>) -> u16 {
        let node = self.node(kind, group, params);
        let g = node.group;
        self.nodes.push_back(node);
        g
    }

    /// CSWSObject::AddActionToFront: at the head.
    pub fn add_to_front(&mut self, kind: u32, group: u16, params: Vec<Param>) -> u16 {
        let node = self.node(kind, group, params);
        let g = node.group;
        self.nodes.push_front(node);
        g
    }

    /// GetCurrentAction on the queue (the running action is off it).
    pub fn current_action(&self) -> i32 {
        rule::current_action(self.nodes.iter().map(|n| (n.kind, n.group)))
    }

    /// CSWSObject::GetNodeById: whether an action of `kind` is queued.
    pub fn has(&self, kind: u32) -> bool {
        self.nodes.iter().any(|n| n.kind == kind)
    }
}

/// How an Action* call went: void, or a case the simulation doesn't model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Called {
    Done,
    NotModelled(&'static str),
}

/// The engine functions that add actions (or clear them), as `call` takes them.
pub fn is_action_routine(name: &str) -> bool {
    name.starts_with("Action") || matches!(name, "JumpToObject" | "JumpToLocation" | "PlayAnimation" | "SurrenderToEnemies" | "SurrenderRetainBuffs" | "DoDoorAction")
}

/// What a call adds: to `object`'s queue, `adds` in order (type, group argument, parameters,
/// to the front), after ClearAllActions(1) when `clear`.
struct Plan {
    object: u32,
    clear: bool,
    adds: Vec<(u32, u16, Vec<Param>, bool)>,
    /// AddMoveToPointAction's own writes come with the first add (movement state 2, the
    /// pathing record's target cleared).
    moves: bool,
}

impl Plan {
    fn one(object: u32, kind: u32, params: Vec<Param>) -> Option<Plan> {
        Some(Plan { object, clear: false, adds: vec![(kind, GROUP_NEW, params, false)], moves: false })
    }
}

fn int(a: &[Value], i: usize) -> Option<i32> {
    match a.get(i)? {
        Value::Int(v) => Some(*v),
        _ => None,
    }
}

fn float(a: &[Value], i: usize) -> Option<f32> {
    match a.get(i)? {
        Value::Float(v) => Some(*v),
        _ => None,
    }
}

fn object(a: &[Value], i: usize) -> Option<u32> {
    match a.get(i)? {
        Value::Object(v) => Some(*v),
        _ => None,
    }
}

fn string(a: &[Value], i: usize) -> Option<Vec<u8>> {
    match a.get(i)? {
        Value::String(s) => Some(s.chars().map(|c| c as u32 as u8).collect()),
        _ => None,
    }
}

/// The animation ActionPlayAnimation and PlayAnimation hand the object's SetAnimation or queue: for a
/// creature the jump table's, for a
/// placeable the table at, for any other object the script's own value.
fn mapped_animation(thing: &Thing, animation: i32) -> Option<i32> {
    match thing {
        Thing::Creature(_) => rule::creature_animation(animation),
        Thing::Placeable(_) => Some(rule::placeable_animation(animation)),
        _ => Some(animation),
    }
}

/// What `Runner::play_animation_at_once` did for a call of a negative duration.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AtOnce {
    /// The script's animation constant.
    pub animation: i32,
    /// The duration the script gave (below 0).
    pub seconds: f32,
    /// The mapped animation the object's SetAnimation was given and which routine that was; None when the
    /// constant is not one the engine plays at once (it does nothing).
    pub played: Option<(i32, &'static str)>,
}

impl Runner {
    /// The object of the area with this id.
    pub fn thing(&self, id: u32) -> Option<&Thing> {
        self.object_kind(id)?;
        self.server.area.as_ref()?.get(ObjectId(id))
    }

    /// A creature of the area.
    pub fn creature_of(&self, id: u32) -> Option<&crate::area::Creature> {
        self.object_kind(id)?;
        self.server.area.as_ref()?.creature(ObjectId(id))
    }

    /// CSWSCreature : in the player's party (the party's creatures, or a creature whose
    /// flag the save kept).
    pub fn party_member(&self, id: u32) -> bool {
        self.server.party.creatures.contains(&id) || self.creature_of(id).is_some_and(|c| c.data.party_member != 0)
    }

    /// CSWSObject.
    pub fn commandable(&self, id: u32) -> bool {
        self.server.state(id).is_none_or(|s| s.commandable)
    }

    /// The queue of an object (its script state's).
    pub fn queue_mut(&mut self, id: u32) -> &mut Queue {
        &mut self.server.state_mut(id).actions
    }

    pub(crate) fn location(&self, a: &[Value], i: usize) -> Option<([f32; 3], [f32; 3])> {
        match a.get(i)? {
            Value::Engine(k, h) if *k == ENGINE_LOCATION => match self.engine_value(*h) {
                Some(Engine::Location { position, orientation }) => Some((*position, *orientation)),
                // A location the simulation has no record of (an engine structure the scripts
                // never made here): the origin, as a fresh CScriptLocation.
                _ => Some(([0.0; 3], [0.0; 3])),
            },
            _ => None,
        }
    }

    /// An Action* engine function (or JumpTo*, PlayAnimation, SurrenderToEnemies) called by a
    /// script running as `me`: the actions it adds to the queue it adds to. `situation` is
    /// ActionDoCommand's stored action.
    pub fn action_call(&mut self, me: u32, name: &str, a: &[Value], situation: Option<Situation>) -> Called {
        // ActionEquipItem and ActionUnequipItem replace a queued one of their own (usage.rs).
        if matches!(name, "ActionEquipItem" | "ActionUnequipItem") {
            return self.item_action_call(me, name, a);
        }
        if name == "ActionEquipMostDamagingMelee" {
            let off_hand = matches!(a.get(1), Some(Value::Int(v)) if *v != 0);
            self.equip_most_damaging(me, false, off_hand);
            return Called::Done;
        }
        if name == "ActionEquipMostDamagingRanged" {
            self.equip_most_damaging(me, true, false);
            return Called::Done;
        }
        if matches!(name, "ActionCastSpellAtObject" | "ActionCastFakeSpellAtObject") {
            let (Some(Value::Int(spell)), Some(Value::Object(target))) = (a.first(), a.get(1)) else {
                return Called::NotModelled("arguments of unexpected types");
            };
            if self.creature_of(me).is_some() && self.commandable(me) {
                let fake = u32::from(name == "ActionCastFakeSpellAtObject");
                let (meta, domain, projectile, instant) = if fake != 0 {
                    let proj = match a.get(2) { Some(Value::Int(v)) => *v as u32, _ => 0 };
                    (0u32, 0u32, proj, 0u32)
                } else {
                    let meta = match a.get(2) { Some(Value::Int(v)) => *v as u32, _ => 0 };
                    let domain = match a.get(4) { Some(Value::Int(v)) => *v as u32, _ => 0 };
                    let proj = match a.get(5) { Some(Value::Int(v)) => *v as u32, _ => 0 };
                    let inst = match a.get(6) { Some(Value::Int(v)) => u32::from(*v != 0), _ => 0 };
                    (meta, domain, proj, inst)
                };
                let pos = self.thing(*target).map_or([0.0; 3], |t| t.object().position());
                let args = [
                    *spell as u32, 0, domain, meta, 0,
                    pos[0].to_bits(), pos[1].to_bits(), pos[2].to_bits(),
                    *target, 0, 0, 0, fake, projectile, instant, 0, 0, 0,
                ];
                crate::cast::add_cast_spell_actions(self, me, &args);
            }
            return Called::Done;
        }
        // DoDoorAction(door, 2 = DOOR_ACTION_BASH): queue attack actions against the door.
        if name == "DoDoorAction"
            && let (Some(Value::Object(door)), Some(Value::Int(2))) = (a.first(), a.get(1))
        {
            if self.creature_of(me).is_some() && self.thing(*door).is_some() && self.commandable(me) {
                crate::combat::add_attack_actions_queued(self, me, *door, 0, 0, 0);
            }
            return Called::Done;
        }
        // ActionAttack(target, passive): for a calling creature
        // CSWSCreature::AddAttackActions(target, 0, 0, passive, 0, 0, 0,...) - p8 = 0, the queued
        // path: the attack into the round whatever the queue holds (combat.rs).
        if name == "ActionAttack" {
            let Some(Value::Object(target)) = a.first() else { return Called::NotModelled("arguments of unexpected types") };
            // In 1v1 Galactic Unarmed Fighting Circuit bouts (Iron-Knuckle Torv, etc.), party
            // companions watch from the sidelines and never interfere unless it is a team fight!
            let is_companion = self.server.party.creatures.iter().skip(1).any(|&id| id == me);
            if is_companion && crate::phase_a::is_unarmed_circuit_fighter(self, *target) {
                return Called::Done;
            }
            if self.creature_of(me).is_some() {
                crate::combat::add_attack_actions_queued(self, me, *target, 0, 0, 0);
            }
            return Called::Done;
        }
        // The talents: the cast into the round, a feat's attack (cast.rs).
        if matches!(name, "ActionUseTalentOnObject" | "ActionUseTalentAtLocation") {
            return crate::cast::use_talent(self, me, name, a);
        }
        // ActionStartConversation: route directly through dialogue_start (which queues
        // `kind::DIALOG_OBJECT`), ensuring custom-spawned placeables/creatures are registered
        // in `server.ai` so `RunActions` actually ticks their queued conversation action.
        if name == "ActionStartConversation" {
            if self.object_kind(me).is_some() && !self.server.ai.levels.contains_key(&me) {
                self.server.ai.add(me, 0);
            }
            let mut quiet = crate::script::Quiet;
            let started = crate::dialogue_start::action_start_conversation(self, &mut quiet, me, a);
            if !matches!(started, crate::dialogue_start::Started::Queued)
                && crate::dialogue::running(self).is_none()
                && let Some(Value::Object(target)) = a.first()
            {
                let resref = match a.get(1) {
                    Some(Value::String(s)) => s.as_str(),
                    _ => "",
                };
                if crate::dialogue::begin(self, &mut quiet, me, resref, *target) == 0 {
                    let _ = crate::dialogue::start(self, &mut quiet, me, *target, resref, 0);
                }
            }
            return Called::Done;
        }
        let plan = match self.plan(me, name, a, situation) {
            Ok(plan) => plan,
            Err(why) => return Called::NotModelled(why),
        };
        let Some(plan) = plan else {
            // Nothing to add. A negative duration is the one call whose "nothing" is the game's own answer
            // and which still does something: the animation, at once (`play_animation_at_once`); the line says so.
            let at_once = self.play_animation_at_once(me, name, a);
            if at_once.is_some() || self.party_member(me) || self.server.party.creatures.contains(&me) {
                // The party's callers say why (the game's gates are the caller's: an object of the area, a
                // creature, that takes commands).
                let why = at_once.map(|done| crate::action_log::negative_animation(name, &done));
                crate::action_log::not_queued(self, me, name, why.as_deref());
            }
            return Called::Done;
        };
        if plan.clear {
            self.clear_all_actions(plan.object, true);
        }
        if plan.moves {
            let m = &mut self.server.state_mut(plan.object).motion;
            m.movement_state = 2;
            m.clear_target();
        }
        let queue = self.queue_mut(plan.object);
        for (kind, group, params, front) in plan.adds {
            if front {
                queue.add_to_front(kind, group, params);
            } else {
                queue.add(kind, group, params);
            }
        }
        Called::Done
    }

    /// None for any other call, a duration that is 0 or more or not a number, or a caller that is not an object
    /// of the area.
    pub(crate) fn play_animation_at_once(&mut self, me: u32, name: &str, a: &[Value]) -> Option<AtOnce> {
        if !matches!(name, "ActionPlayAnimation" | "PlayAnimation") {
            return None;
        }
        let (Some(Value::Int(animation)), Some(Value::Float(seconds))) = (a.first(), a.get(2)) else { return None };
        let (animation, seconds) = (*animation, *seconds);
        if seconds >= 0.0 || seconds.is_nan() || me == INVALID {
            return None;
        }
        let thing = self.thing(me)?;
        if !rule::plays_now(animation) {
            return Some(AtOnce { animation, seconds, played: None });
        }
        let mapped = mapped_animation(thing, animation)?;
        let (via, creature) = match thing {
            Thing::Creature(_) => ("CSWSCreature::SetAnimation", true),
            _ => ("CSWSObject::SetAnimation", false),
        };
        if creature {
            let mut quiet = crate::script::Quiet;
            self.set_animation(me, mapped as u32, &mut quiet);
        } else if let Some(thing) = self.server.area.as_mut().and_then(|area| area.objects.get_mut(&ObjectId(me))) {
            thing.object_mut().set_animation(mapped as u32);
        }
        Some(AtOnce { animation, seconds, played: Some((mapped, via)) })
    }

    /// The plan of a call: None when it adds nothing; Err for what isn't modelled.
    fn plan(&self, me: u32, name: &str, a: &[Value], situation: Option<Situation>) -> Result<Option<Plan>, &'static str> {
        const ARGS: &str = "arguments of unexpected types";
        let valid = me != INVALID && self.object_kind(me).is_some();
        let placed = |id: u32| self.thing(id).is_some();
        let creature = |id: u32| self.creature_of(id).is_some();
        let commandable = |id: u32| self.commandable(id);
        let position = |id: u32| self.thing(id).map(|t| t.object().position()).unwrap_or([0.0; 3]);
        let area_id = self.server.area_id();
        // A calling creature in the area that takes commands: the common gate.
        let commanded_creature = valid && creature(me) && commandable(me);
        Ok(match name {
            // ActionRandomWalk: action 0x2d with its position and area.
            "ActionRandomWalk" => {
                if !valid || !placed(me) || !commandable(me) {
                    return Ok(None);
                }
                let p = position(me);
                Plan::one(me, kind::RANDOM_WALK, vec![Param::Float(p[0]), Param::Float(p[1]), Param::Float(p[2]), Param::Object(area_id)])
            }
            // ActionWait(seconds).
            "ActionWait" => {
                let seconds = float(a, 0).ok_or(ARGS)?;
                (valid && placed(me) && commandable(me)).then(|| Plan::one(me, kind::WAIT, vec![Param::Float(seconds)])).flatten()
            }
            // ActionFollowLeader: a party member that takes commands.
            "ActionFollowLeader" => {
                let party = self.creature_of(me).is_some() && self.party_member(me);
                (party && commandable(me)).then(|| Plan::one(me, kind::FOLLOW_LEADER, Vec::new())).flatten()
            }
            "ActionFollowOwner" => {
                float(a, 0).ok_or(ARGS)?;
                (valid && creature(me) && commandable(me)).then(|| Plan::one(me, kind::FOLLOW_LEADER, Vec::new())).flatten()
            }
            // ActionSwitchWeapons: commandable or not.
            "ActionSwitchWeapons" => creature(me).then(|| Plan::one(me, kind::SWITCH_WEAPONS, Vec::new())).flatten(),
            // ActionResumeConversation.
            "ActionResumeConversation" => (valid && placed(me) && commandable(me)).then(|| Plan::one(me, kind::RESUME_DIALOG, Vec::new())).flatten(),
            "ActionPauseConversation" => None,
            // ActionBarkString(strref): while no conversation shows (none here).
            "ActionBarkString" => {
                let strref = int(a, 0).ok_or(ARGS)?;
                creature(me).then(|| Plan::one(me, kind::BARK_STRING, vec![Param::Int(strref)])).flatten()
            }
            // ActionSpeakStringByStrRef(strref, volume).
            "ActionSpeakStringByStrRef" => {
                let (strref, volume) = (int(a, 0).ok_or(ARGS)?, int(a, 1).ok_or(ARGS)?);
                let volume = rule::speak_strref_volume(volume);
                (valid && placed(me) && commandable(me)).then(|| Plan::one(me, kind::SPEAK_STRREF, vec![Param::Int(strref), Param::Int(volume)])).flatten()
            }
            // ActionSpeakString(text, volume).
            "ActionSpeakString" => {
                let (text, volume) = (string(a, 0).ok_or(ARGS)?, int(a, 1).ok_or(ARGS)?);
                let volume = rule::speak_volume(volume);
                (valid && placed(me) && commandable(me)).then(|| Plan::one(me, kind::SPEAK, vec![Param::String(text), Param::Int(volume)])).flatten()
            }
            // ActionMoveAwayFromObject(object, run, range): action 3 in the current
            // group.
            "ActionMoveAwayFromObject" => {
                let (target, run, range) = (object(a, 0).ok_or(ARGS)?, int(a, 1).ok_or(ARGS)?, float(a, 2).ok_or(ARGS)?);
                if !commanded_creature || self.object_kind(target).is_none() {
                    return Ok(None);
                }
                let params = vec![Param::Object(target), Param::Int(run), Param::Float(range), Param::Int(10)];
                Some(Plan { object: me, clear: false, adds: vec![(kind::CHECK_MOVE_AWAY_FROM_OBJECT, GROUP_CURRENT, params, false)], moves: false })
            }
            // ActionMoveToLocation(location, run) and ActionForceMoveToLocation(..., timeout)
            // : a creature in an area, commandable or not.
            "ActionMoveToLocation" | "ActionForceMoveToLocation" => {
                let (location, _) = self.location(a, 0).ok_or(ARGS)?;
                let run = int(a, 1).ok_or(ARGS)?;
                let timeout = if name == "ActionForceMoveToLocation" { float(a, 2).ok_or(ARGS)? } else { 0.0 };
                if !valid || !creature(me) {
                    return Ok(None);
                }
                Some(move_to_point(me, location, area_id, INVALID, run, 0.0, timeout))
            }
            // ActionMoveToObject(object, run, range) and ActionForceMoveToObject(..., timeout)
            // : the range raised to the use range; a move to the target's position and
            // action 0x11 in the same group.
            "ActionMoveToObject" | "ActionForceMoveToObject" => {
                let (target, run, range) = (object(a, 0).ok_or(ARGS)?, int(a, 1).ok_or(ARGS)?, float(a, 2).ok_or(ARGS)?);
                let timeout = if name == "ActionForceMoveToObject" { float(a, 3).ok_or(ARGS)? } else { 0.0 };
                if !valid || !creature(me) || self.object_kind(target).is_none() {
                    return Ok(None);
                }
                if !commandable(me) {
                    return Ok(None);
                }
                let Some(target_thing) = self.thing(target) else { return Ok(None) };
                // CSWSCreature::GetUseRange as this asks it: a creature's 1.4; the others' (an
                // action point, a nearest point, a safe location) aren't modelled.
                let use_range = match target_thing {
                    Thing::Creature(_) | Thing::Trigger(_) | Thing::Placeable(_) | Thing::Door(_) => crate::walk::CREATURE_USE_RANGE,
                    _ => self.creature_of(me).map_or(0.0, |c| c.pathfind.radius),
                };
                let range = if use_range < range { range } else { use_range };
                let target_pos = target_thing.object().position();
                // Intangible waypoints carry no physical radius; NWScript's implicit default
                // `fRange = 1.0` otherwise pulls cutscene exit walks (e.g. Kreia's `a_kreiawlk` to
                // `SW_KREIA_WLK_1` in `003ebo`) 1 m short so the NPC stops visibly in the corridor
                // in 16:9 widescreen. When the waypoint itself is on safe walkable ground and the
                // caller passed at most the default 1.0 m range, walk all the way onto the marker
                // while keeping `CHECK_MOVE_TO_OBJECT_RADIUS` at `range`.
                let move_range = if matches!(target_thing, Thing::Waypoint(_))
                    && range <= 1.0
                    && let (Some(area), Some(walker)) = (self.server.area.as_ref(), self.creature_of(me).map(|c| c.pathfind))
                    && tsl_walkmesh::test_safe_location_point(&area.walkmesh, area, target_pos, &walker).unwrap_or(false)
                {
                    0.0
                } else {
                    range
                };
                // Keep `move_range` (0.0 for safe waypoints) in `range_a` so `CHECK_MOVE_TO_OBJECT_RADIUS`
                // retries (e.g., if a door was still swinging open) still walk all the way onto the
                // waypoint instead of re-trimming 1.0 m short inside a doorway alcove (`203tel` guards).
                let mut plan = move_to_point(me, target_pos, area_id, target, run, move_range, timeout);
                plan.adds.push((kind::CHECK_MOVE_TO_OBJECT_RADIUS, GROUP_CURRENT, vec![Param::Object(target), Param::Int(run), Param::Float(move_range), Param::Float(range), Param::Int(1)], false));
                Some(plan)
            }
            // ActionJumpToObject(object, straight) and JumpToObject: action 0x30, at
            // the head for JumpToObject.
            "ActionJumpToObject" | "JumpToObject" => {
                let (target, straight) = (object(a, 0).ok_or(ARGS)?, int(a, 1).ok_or(ARGS)?);
                if !creature(me) || !commandable(me) {
                    return Ok(None);
                }
                let front = name == "JumpToObject";
                Some(Plan { object: me, clear: false, adds: vec![(kind::JUMP_TO_OBJECT, GROUP_NEW, vec![Param::Object(target), Param::Int(straight)], front)], moves: false })
            }
            // ActionJumpToLocation(location) and JumpToLocation: action 5 with the
            // location, the area, 1, 20.0 and the orientation's x and y.
            "ActionJumpToLocation" | "JumpToLocation" => {
                let (p, o) = self.location(a, 0).ok_or(ARGS)?;
                if !commanded_creature {
                    return Ok(None);
                }
                let front = name == "JumpToLocation";
                let params = vec![
                    Param::Float(p[0]),
                    Param::Float(p[1]),
                    Param::Float(p[2]),
                    Param::Object(area_id),
                    Param::Int(1),
                    Param::Float(20.0),
                    Param::Float(o[0]),
                    Param::Float(o[1]),
                ];
                Some(Plan { object: me, clear: false, adds: vec![(kind::JUMP_TO_POINT, GROUP_NEW, params, front)], moves: false })
            }
            "ActionOpenDoor" | "ActionCloseDoor" => {
                let door = object(a, 0).ok_or(ARGS)?;
                if !valid || !placed(me) || !commandable(me) {
                    return Ok(None);
                }
                let open = name == "ActionOpenDoor";
                Plan::one(me, if open { kind::OPEN_DOOR } else { kind::CLOSE_DOOR }, vec![Param::Object(door), Param::Int(0)])
            }
            // ActionSurrenderToEnemies: queues action 0x41 on a non-PC creature
            // (SurrenderToEnemies and SurrenderRetainBuffs run immediately via script_journal_party).
            "ActionSurrenderToEnemies" => {
                let not_pc = self.creature_of(me).is_some_and(|c| c.data.stats.is_pc == 0);
                (valid && not_pc).then(|| Plan::one(me, kind::SURRENDER, Vec::new())).flatten()
            }
            // ActionInteractObject(placeable).
            "ActionInteractObject" => {
                let target = object(a, 0).ok_or(ARGS)?;
                let placeable = matches!(self.thing(target), Some(Thing::Placeable(_)));
                (placeable && creature(me) && commandable(me)).then(|| Plan::one(me, kind::USE_OBJECT, vec![Param::Object(target)])).flatten()
            }
            // ActionPickUpItem(item).
            "ActionPickUpItem" => {
                let item = object(a, 0).ok_or(ARGS)?;
                let is_item = self.object_kind(item) == Some(object_kind::ITEM);
                (is_item && creature(me) && commandable(me)).then(|| Plan::one(me, kind::PICK_UP_ITEM, vec![Param::Object(item), Param::Object(INVALID), Param::Int(0xff)])).flatten()
            }
            // ActionPutDownItem(item): at its position.
            "ActionPutDownItem" => {
                let item = object(a, 0).ok_or(ARGS)?;
                let is_item = self.object_kind(item) == Some(object_kind::ITEM);
                if !is_item || !creature(me) || !commandable(me) {
                    return Ok(None);
                }
                let p = position(me);
                Plan::one(me, kind::DROP_ITEM, vec![Param::Object(item), Param::Float(p[0]), Param::Float(p[1]), Param::Float(p[2]), Param::Int(0)])
            }
            // ActionDoCommand(action): action 0x25 with the situation.
            "ActionDoCommand" => {
                let Some(situation) = situation else { return Err("ActionDoCommand without a stored action") };
                (valid && commandable(me)).then(|| Plan::one(me, kind::DO_COMMAND, vec![Param::Situation(Box::new(situation))])).flatten()
            }
            // ActionPlayAnimation(animation, speed, seconds) and PlayAnimation: the
            // animation mapped by what the object is; action 6 at the tail, or at the head after
            // ClearAllActions(1) for PlayAnimation. A negative duration queues nothing (the branch
            // at; `play_animation_at_once` does what the engine does instead).
            "ActionPlayAnimation" | "PlayAnimation" => {
                let (animation, speed, seconds) = (int(a, 0).ok_or(ARGS)?, float(a, 1).ok_or(ARGS)?, float(a, 2).ok_or(ARGS)?);
                if !valid {
                    return Err("PlayAnimation on an object that isn't valid");
                }
                let Some(thing) = self.thing(me) else { return Ok(None) };
                // the engine tests the duration after the mapping, but the mapping of 112 (a 2DA lookup, not
                // modelled) is only wanted by a call that queues the action or plays an animation 0 to 46 or
                // above 10000, and 112 is neither.
                if seconds < 0.0 {
                    return Ok(None);
                }
                let mapped = mapped_animation(thing, animation).ok_or("animation 112 (the appearance's model type)")?;
                if !commandable(me) {
                    return Ok(None);
                }
                let now = name == "PlayAnimation";
                let params = vec![Param::Int(mapped), Param::Float(speed), Param::Float(seconds), Param::Int(1)];
                Some(Plan { object: me, clear: now, adds: vec![(kind::PLAY_ANIMATION, GROUP_NEW, params, now)], moves: false })
            }
            // ActionLockObject(object): CSWSObject::AddLockObjectAction for a
            // creature that can use the Security skill and takes commands:
            // action 0x27 with the object.
            "ActionLockObject" => {
                let target = object(a, 0).ok_or(ARGS)?;
                if !valid || self.object_kind(target).is_none() || (creature(me) && !self.can_use_security(me)) {
                    return Ok(None);
                }
                commandable(me).then(|| Plan::one(me, kind::LOCK_OBJECT, vec![Param::Object(target)])).flatten()
            }
            // DoDoorAction(door, action): for a calling creature (no validity check)
            // and an object in an area: 0 open (action 0x14 at the head, a new group), 1 unlock
            // then open (0x26 then 0x14 at the head), 3 the door the walker's object test leaves
            // out; 2 (an attack) and 4 (a power) aren't modelled.
            "DoDoorAction" => {
                let (door, action) = (object(a, 0).ok_or(ARGS)?, int(a, 1).ok_or(ARGS)?);
                if !creature(me) || self.thing(door).is_none() || !commandable(me) {
                    return Ok(None);
                }
                match action {
                    0 => Some(Plan { object: me, clear: false, adds: vec![(kind::OPEN_DOOR, GROUP_NEW, vec![Param::Object(door)], true)], moves: false }),
                    1 | 4 => Some(Plan {
                        object: me,
                        clear: false,
                        adds: vec![(kind::OPEN_DOOR, GROUP_NEW, vec![Param::Object(door)], true), (kind::UNLOCK_OBJECT, GROUP_CURRENT, vec![Param::Object(door)], true)],
                        moves: false,
                    }),
                    // 3 = DOOR_ACTION_IGNORE: AI bypasses/ignores the door.
                    3 => None,
                    _ => None,
                }
            }
            _ => return Err("an action the simulation doesn't plan"),
        })
    }

    /// CSWSObject::ClearAllActions(combat): for an object that takes commands, each
    /// action whose ClearAction lets it go is taken off (a creature's needs its flag; its
    /// ClearAction undoes what the action had started); a creature's path is reset at its end
    /// (ResetAtEndOfPath), its movement state 1, the object it walked to and its creature
    /// avoidance cleared. With `combat`, its combat round's attacks too
    /// (CSWSCombatRound::ClearAllAttacks: counted in `Queue::attacks_cleared` for tsl-combat)
    /// a party member's slot in the client's party forgets its target ( = -1: not
    /// modelled).
    pub fn clear_all_actions(&mut self, id: u32, combat: bool) {
        if !self.commandable(id) {
            return;
        }
        if self.fights.is_some() && self.creature_of(id).is_some() {
            crate::combat::resolve_due_before_clear(self, id);
        }
        if combat && self.creature_of(id).is_some() {
            self.queue_mut(id).attacks_cleared += 1;
            crate::combat::clear_all_attacks(self, id);
        }
        let is_creature = self.creature_of(id).is_some();
        let nodes = std::mem::take(&mut self.queue_mut(id).nodes);
        let before: Vec<Node> = if self.party_member(id) { nodes.iter().cloned().collect() } else { Vec::new() };
        // Each node's ClearAction (tsl-actions' lift: `Runner::clear_action`), told whether it is
        // the head now (the game takes each node it lets go off before the next one's).
        let mut kept = VecDeque::new();
        for node in nodes {
            let head = kept.is_empty() as u32;
            if self.clear_action(id, &node, head) == 0 {
                kept.push_back(node);
            }
        }
        crate::action_log::dropped(self, id, &before, kept.len(), "each action's ClearAction, CSWSCreature, lets it go");
        self.queue_mut(id).nodes = kept;
        if is_creature {
            let m = &mut self.server.state_mut(id).motion;
            m.reset_at_end_of_path();
            m.movement_state = 1;
            m.walking_to = INVALID;
            m.clear_avoidance();
        }
    }
}

impl Runner {
    pub fn app_clear_all_actions(&mut self, id: u32) {
        if self.creature_of(id).is_none() {
            return;
        }
        self.clear_all_actions(id, true);
        crate::combat::with_view(self, &mut crate::script::Quiet, |v| {
            use tsl_combat::Rounds;
            let r = tsl_combat::round::round_of(v, ObjectId(id))?;
            v.round_actions_clear(r)
        });
        if let Some(Thing::Creature(c)) = self.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(id))) {
            c.data.combat_round.set(0xb20, 4, INVALID);
        }
        use tsl_combat::creature_field as f;
        for field in [f::LAST_ATTACK_TARGET, f::ATTACK_TARGET, f::SECOND_TARGET, f::FIELD_56C] {
            crate::combat::set_field(self, id, field, INVALID);
        }
    }
}

/// CSWSCreature::AddMoveToPointAction(new group, point, area, object, run, range, timeout)
/// as the move handlers call it (everything else 0): movement state 2, the pathing
/// record's target cleared, action 1 with the point, area, object, flags, range, 0, the
/// timeout, (0, 0), 0, 0.
fn move_to_point(me: u32, point: [f32; 3], area: u32, target: u32, run: i32, range: f32, timeout: f32) -> Plan {
    let flags = rule::move_flags(run as u32, 0, timeout, 0, 0, 0, 0, 0);
    let params = vec![
        Param::Float(point[0]),
        Param::Float(point[1]),
        Param::Float(point[2]),
        Param::Object(area),
        Param::Object(target),
        Param::Int(flags as i32),
        Param::Float(range),
        Param::Int(0),
        Param::Float(timeout),
        Param::Float(0.0),
        Param::Float(0.0),
        Param::Int(0),
        Param::Int(0),
    ];
    Plan { object: me, clear: false, adds: vec![(kind::MOVE_TO_POINT, GROUP_NEW, params, false)], moves: true }
}

#[allow(clippy::too_many_arguments)]
pub fn move_params(point: [f32; 3], area: u32, target: u32, flags: u32, range: f32, client_path_id: u32, timeout: f32, offset: [f32; 2], timer: (u32, u32)) -> Vec<Param> {
    vec![
        Param::Float(point[0]),
        Param::Float(point[1]),
        Param::Float(point[2]),
        Param::Object(area),
        Param::Object(target),
        Param::Int(flags as i32),
        Param::Float(range),
        Param::Int(client_path_id as i32),
        Param::Float(timeout),
        Param::Float(offset[0]),
        Param::Float(offset[1]),
        Param::Int(timer.0 as i32),
        Param::Int(timer.1 as i32),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nodes_take_groups_as_add_action_does() {
        let mut q = Queue { groups: Groups { counter: 5, current: 2 }, ..Queue::default() };
        assert_eq!(q.add(kind::WAIT, GROUP_NEW, vec![Param::Float(1.0)]), 5);
        assert_eq!(q.add(kind::MOVE_TO_POINT, GROUP_CURRENT, Vec::new()), 5);
        assert_eq!(q.add_to_front(kind::SPEAK, GROUP_NEW, Vec::new()), 6);
        assert_eq!(q.nodes.iter().map(|n| n.kind).collect::<Vec<_>>(), [kind::SPEAK, kind::WAIT, kind::MOVE_TO_POINT]);
        // Speak (not visible) heads its own group.
        assert_eq!(q.current_action(), rule::ACTION_INVALID);
        q.nodes.pop_front();
        // Wait then move to point in group 5: the last visible one, the move (0).
        assert_eq!(q.current_action(), 0);
    }

    #[test]
    fn words_copy_out_as_the_handlers_read_them() {
        let n = Node { kind: 1, group: 0, params: vec![Param::Float(1.5), Param::Object(7), Param::Int(-1)], clearable: true };
        assert_eq!((n.float(0), n.object(1), n.int(2), n.word(9)), (1.5, 7, -1, 0));
        let mut n = n;
        n.set_word(1, 9);
        assert_eq!(n.params[1], Param::Object(9));
    }
}
