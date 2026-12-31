//! The creature, combat and action routines tsl-nwscript's `commands::script_routines`
//! `combat_routines`, `alignment_routines`, `action_routines` and `mines` hold
//! (srv-cre-script-routines-combat-vm), run by the script host: each lift's handler over the
//! simulation's objects.
//!
//! **script_routines' eighteen.** the standalone flow runs twice: a dry run notes every lookup and call, and
//! only when the simulation can answer and make all of them does the second run make them, so a
//! routine is made whole or not at all ("not modelled", naming what is missing). Made here:
//! SuppressStatusSummaryEntry and SetLightsaberPowered (the client's alone: nothing on the server)
//! DuplicateHeadAppearance
//! ActionLockObject / ActionUnlockObject (tsl-actions' AddLockObjectAction / AddUnlockObjectAction:
//! a creature needs Security; the unlock's "can't" feedback is the client's), and GrantFeat /
//! GrantSpell (AddFeat / on the creature's stats rules: the feats list, a use record
//! when the feat's UsesPerDay isn't 0, and the last class slot's known list). The other calls are
//! standalone in their own crates (UseFeat, UseSkill, the cutscene adders, SetCombatState, SetAILevel
//! ...) but not wired to this world: those routines stay "not modelled", with the call
//! that is missing.
//!
//! **The touch attacks and GetReflexAdjustedDamage** (`combat_routines`): the standalone flow runs once, inside
//! tsl-combat's view of the area (the dice are the view's rand, the attack bonuses, armor class
//! versus, and the saving throw tsl-rules' and tsl-combat's lifts); the CC message to
//! the clients is the client's (there is none here); the reflex save's instant effect (type 30
//! integer 4000) takes the next effect id and is applied as CSWSObject::ApplyEffect(e, 0, 0). Where
//! the view can't answer (after dice may have been drawn) the call is "not modelled".
//!
//! **AdjustAlignment** (`alignment_routines`): the light and dark totals are the server's number
//! globals; is tsl-rules' `shift_alignment` over the creature's good/evil; the party
//! NPCs' alignment from their influence, the achievements and the client's
//! alignment state are counted not modelled and left out, as party_world.rs leaves them; a party
//! member's influence isn't kept: not modelled. The feedback and the GUI notice
//! are the client's.
//!
//! **The actions** (`action_routines`): ActionMoveAwayFromLocation ( is move_checks.rs's
//! stand-in, counted), ActionForceFollowObject (no client party here), EventActivateItem (the
//! event as an engine structure), ApplyEffectAtLocation (tsl-rules' CSWSArea::ApplyEffect over the
//! view). CreatureFlourishWeapon's SetCombatState waits on the client creature's flourish timer
//! and animation state, which the simulation has no model of: not modelled.
//!
//! **SpawnMine** (`mines`): tsl-actions' `spawn_mine` over the mine world (mines.rs: the trigger
//! takes the next id, its fields, corners and place).
//!
//! **ActionGiveItem / ActionTakeItem** (counted with the runtime builtins; their adders
//! AddGiveItemActions and are this package's, tsl-actions' object_adders): for
//! a caller that exists and an item, the adder on the caller's object; the actions 0x22 / 0x23 run
//! in run.rs's interaction handlers.

use tsl_nwscript::commands::action_routines::{self as acts, ActionCall, ActionEnv};
use tsl_nwscript::commands::alignment_routines::{self as align, AlignmentCall, AlignmentEnv};
use tsl_nwscript::commands::combat_routines::{self as fight, CombatCall, CombatEnv};
use tsl_nwscript::commands::presentation::{Args, Done};
use tsl_nwscript::commands::script_routines::{self as lift, Call, Obj, Routines};
use tsl_nwscript::commands::{INVALID, globals, kind};
use tsl_nwscript::vm::Value;
use tsl_rules::game_effect::{self, GameEffect};
use tsl_world::ObjectId;
use tsl_world::rules::{Rules, Table};
use tsl_world::rules_view::RulesView;

use crate::area::Thing;
use crate::script::{Answer, ENGINE_EVENT, Engine, Observer, Runner};

/// The routines this module answers.
fn mine(name: &str) -> Option<u16> {
    let routine = crate::presentation::routine_of(name)?;
    lift::handler_of(routine).map(|_| routine)
}

fn holds(handlers: &[lift::Handler], routine: u16) -> bool {
    handlers.iter().any(|h| h.routines.contains(&routine))
}

/// The answer for a routine these lifts hold. An Action* routine the simulation can't make whole
/// (`NotModelled`; nothing was made) goes on to the host's action path instead (None), as every
/// Action* routine the simulation doesn't plan does: void, counted in `stats.unplanned_actions`.
pub fn answer(runner: &mut Runner, observer: &mut dyn Observer, me: u32, name: &str, a: &[Value]) -> Option<Answer> {
    match dispatch_routine(runner, observer, me, name, a)? {
        Answer::NotModelled(_) if crate::actions::is_action_routine(name) => None,
        answer => Some(answer),
    }
}

fn dispatch_routine(runner: &mut Runner, observer: &mut dyn Observer, me: u32, name: &str, a: &[Value]) -> Option<Answer> {
    let routine = crate::presentation::routine_of(name)?;
    if holds(fight::HANDLERS, routine) {
        return Some(combat(runner, observer, me, routine, a));
    }
    if holds(align::HANDLERS, routine) {
        return Some(alignment(runner, a));
    }
    if holds(acts::HANDLERS, routine) {
        return Some(actions(runner, observer, me, routine, a));
    }
    if holds(tsl_nwscript::commands::mines::HANDLERS, routine) {
        return Some(spawn_mine(runner, me, a));
    }
    if matches!(name, "ActionGiveItem" | "ActionTakeItem") {
        return Some(give_or_take(runner, me, name == "ActionGiveItem", a));
    }
    let routine = mine(name)?;
    let mut dry = Env { runner: &mut *runner, me, perform: false, missing: None, heartbeats: Vec::new() };
    let first = lift::run(routine, a.len() as i32, &mut Args::new(a), &mut dry)?;
    if let Some(why) = dry.missing {
        return Some(Answer::NotModelled(why));
    }
    let done = match first {
        Ok(d) => d,
        Err(lift::Declined::Unchecked) => return Some(Answer::NotModelled("a lookup the handler never checks found nothing (the game dereferences null)")),
        Err(lift::Declined::NoCell) => return Some(Answer::NotModelled("an appearance.2da cell that isn't there (the game writes an uninitialised byte)")),
    };
    if done.code != 0 {
        return Some(Answer::Fail(done.code));
    }
    let mut env = Env { runner: &mut *runner, me, perform: true, missing: None, heartbeats: Vec::new() };
    let _ = lift::run(routine, a.len() as i32, &mut Args::new(a), &mut env);
    // ForceHeartbeat's script runs here, where the observer is (the lift's RunScript and HeartbeatDone, in its order).
    for creature in std::mem::take(&mut env.heartbeats) {
        runner.force_heartbeat(creature, observer);
    }
    Some(Answer::Push(done.push.into_iter().collect()))
}

/// A handler's end as the host answers it.
fn ended(done: Done) -> Answer {
    if done.code != 0 { Answer::Fail(done.code) } else { Answer::Push(done.push.into_iter().collect()) }
}

/// An object as the standalone flow look it up.
fn object_of(runner: &Runner, id: u32) -> Option<Obj> {
    if id == INVALID {
        return None;
    }
    let k = runner.object_kind(id)?;
    let thing = runner.thing(id);
    Some(Obj { kind: k, sws: k > kind::AREA, creature: matches!(thing, Some(Thing::Creature(_))), trigger: matches!(thing, Some(Thing::Trigger(_))) })
}

struct Env<'a> {
    runner: &'a mut Runner,
    me: u32,
    perform: bool,
    missing: Option<&'static str>,
    /// The creatures ForceHeartbeat asked to run the heartbeat of, in order: the script
    /// needs the observer, which the standalone flow's environment doesn't hold, so `standalone` runs them after the standalone flow.
    heartbeats: Vec<u32>,
}

impl Env<'_> {
    fn miss(&mut self, why: &'static str) {
        self.missing.get_or_insert(why);
    }

    fn creature(&self, id: u32) -> Option<&tsl_world::Creature> {
        self.runner.creature_of(id).map(|c| &c.data)
    }

    /// AddLockObjectAction / AddUnlockObjectAction on the object: tsl-actions' adders; what they
    /// queue goes on the object's queue (the "can't" feedback is the client's).
    fn lock_adder(&mut self, object: u32, target: u32, unlock: bool) {
        use tsl_actions::object_adders::{self as adders, Added};
        let mut out = Vec::new();
        let w = Adders(&*self.runner);
        if unlock {
            adders::add_unlock_object(&w, object, target, INVALID, 0, &mut out);
        } else {
            adders::add_lock_object(&w, object, target, &mut out);
        }
        if !self.perform {
            return;
        }
        for added in out {
            if let Added::Action { object, kind, group, params } = added {
                let params = params.iter().map(param).collect();
                self.runner.queue_mut(object).add(kind, group, params);
            }
        }
    }

    fn add_feat(&mut self, creature: u32, feat: u16) {
        let Some(tables) = self.runner.server.rules.rule_tables() else {
            self.miss("the rules' feat.2da rows (the grant handlers need them)");
            return;
        };
        let row = tables.feats.get(usize::from(feat)).filter(|f| f.defined);
        let (defined, uses) = match row {
            Some(f) => (true, f.uses_per_day != 0),
            None => (false, false),
        };
        if !defined || !self.perform {
            return;
        }
        let Some(Thing::Creature(c)) = self.runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(creature))) else {
            self.miss("a creature field of a creature the simulation lacks");
            return;
        };
        let r = &mut c.data.stats.rules;
        if !r.feats.contains(&feat) {
            r.feats.push(feat);
        }
        if uses && !r.feat_uses.iter().any(|u| u.feat == feat) {
            r.feat_uses.push(tsl_world::stats::FeatUse { feat, used: 0 });
        }
    }

    fn add_spell(&mut self, creature: u32, slot: i32, spell: i32) {
        if slot < 0 {
            return;
        }
        let Some(tables) = self.runner.server.rules.rule_tables() else {
            self.miss("the rules' spells.2da rows (the grant handlers need them)");
            return;
        };
        // CSWSpellArray::GetSpell: 0 <= id under the rows (no defined check, unlike feats).
        let known_spell = (spell as usize) < tables.spells.len();
        let Some(c) = self.creature(creature) else {
            self.miss("a creature field of a creature the simulation lacks");
            return;
        };
        // the game's byte slot: under at the entry (a -1 from the handler reads 0xff: never
        // under the count).
        if !known_spell || slot as u32 >= c.stats.rules.class_count as u32 {
            return;
        }
        if c.stats.is_pc != 0 && !tsl_world::chargen::is_jedi(c.stats.rules.classes[slot as usize].class) {
            return;
        }
        if !self.perform {
            return;
        }
        let Some(Thing::Creature(c)) = self.runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(creature))) else {
            self.miss("a creature field of a creature the simulation lacks");
            return;
        };
        let known = &mut c.data.stats.rules.classes[slot as usize].known[0];
        if !known.contains(&spell) {
            known.push(spell);
        }
    }
}

/// What tsl-actions' small adders read of the simulation.
struct Adders<'a>(&'a Runner);

impl tsl_actions::object_adders::AdderWorld for Adders<'_> {
    fn commandable(&self, object: u32) -> bool {
        self.0.commandable(object)
    }
    fn is_creature(&self, object: u32) -> bool {
        self.0.creature_of(object).is_some()
    }
    fn can_use_skill(&self, creature: u32, skill: u8) -> bool {
        skill == tsl_actions::object_adders::SECURITY && self.0.can_use_security(creature)
    }
}

fn param(p: &tsl_actions::interact::Param) -> crate::actions::Param {
    use tsl_actions::interact::Param as P;
    match p {
        P::Int(v) => crate::actions::Param::Int(*v),
        P::Float(v) => crate::actions::Param::Float(*v),
        P::Object(v) => crate::actions::Param::Object(*v),
        P::String(s) => crate::actions::Param::String(s.clone()),
    }
}

impl Routines for Env<'_> {
    fn caller(&self) -> u32 {
        self.me
    }

    fn object(&mut self, id: u32) -> Option<Obj> {
        object_of(self.runner, id)
    }

    fn creature_dword(&mut self, creature: u32, offset: usize) -> u32 {
        let Some(c) = self.creature(creature) else {
            self.miss("a creature field of a creature the simulation lacks");
            return 0;
        };
        match offset {
            lift::CREATURE_BACKUP_HEAD => c.appearance.use_backup_head,
            lift::CREATURE_APPEARANCE => c.appearance.appearance_type as u32,
            lift::CREATURE_FIELD_520 => crate::combat::field(self.runner, creature, tsl_combat::creature_field::IN_COMBAT),
            lift::CREATURE_PARTY_EXPERIENCE => u32::from(self.runner.party_member(creature)),
            _ => {
                self.miss("a creature field the simulation doesn't keep");
                0
            }
        }
    }

    fn creature_byte(&mut self, creature: u32, offset: usize) -> u8 {
        // SetCombatState's, the kind the combat state was entered with, where combat.rs keeps it.
        if offset == lift::CREATURE_COMBAT_STATE && self.runner.creature_of(creature).is_some() {
            return crate::combat::field(self.runner, creature, crate::combat::COMBAT_STATE_BYTE) as u8;
        }
        // ResetCreatureAILevel reads the creature's saved AI level byte.
        if offset == lift::CREATURE_AI_LEVEL && self.runner.creature_of(creature).is_some() {
            let saved = self.runner.server.dialogue.object(creature).ai_byte;
            return if saved == 0xff { 1 } else { saved };
        }
        self.miss("a creature byte the simulation doesn't keep");
        0
    }

    fn stats_field(&mut self, creature: u32, offset: usize) -> u32 {
        let Some(c) = self.creature(creature) else {
            self.miss("a creature field of a creature the simulation lacks");
            return 0;
        };
        match offset {
            lift::STATS_CLASS_COUNT => c.stats.rules.class_count as u32,
            lift::STATS_EXPERIENCE => c.stats.experience,
            _ => {
                self.miss("a stats field the simulation doesn't keep");
                0
            }
        }
    }

    fn has_ranged_weapon(&mut self, _creature: u32, _target: u32) -> i32 {
        self.miss("(tsl-combat's equip_best) is not wired to the simulation");
        0
    }

    fn weapon_effective(&mut self, _creature: u32, _target: u32, _flag: i32) -> i32 {
        self.miss("(tsl-combat's resolve) is not wired to the simulation");
        0
    }

    fn client_creature(&mut self, id: u32) -> bool {
        // The client's creature: the server object's own (the simulation has no separate client).
        self.runner.creature_of(id).is_some()
    }

    fn area_of(&mut self, _creature: u32) -> Option<u32> {
        self.runner.server.area.as_ref().map(|a| a.header.id.0)
    }

    fn appearance_int(&mut self, row: u16, column: &str) -> Option<i32> {
        match self.runner.server.rules.int(Table::Appearance, row as i32, column) {
            Some((Some(v), true)) => Some(v),
            _ => None,
        }
    }

    fn experience_needed(&mut self, creature: u32) -> i32 {
        let Some(c) = self.creature(creature) else {
            self.miss("GetExpNeededForLevelUp for a creature the simulation lacks");
            return 0;
        };
        let count = usize::from(c.stats.rules.class_count).min(c.stats.rules.classes.len());
        let total_level: usize = c.stats.rules.classes[..count].iter().map(|cl| usize::from(cl.level)).sum();
        if let Some(tables) = self.runner.server.rules.rule_tables() {
            let row = total_level.min(tables.experience.len().saturating_sub(1));
            return tables.experience[row] as i32;
        }
        // Fallback standard KOTOR II progression: N * (N - 1) * 500 when exptable.2da isn't loaded.
        let n = total_level.saturating_add(1) as i32;
        n.saturating_mul(n.saturating_sub(1)).saturating_mul(500)
    }

    fn has_party_table(&mut self) -> bool {
        true
    }

    fn auto_level_option(&mut self) -> bool {
        // The client's options' +8 bit 0 (the auto level up): off in a server without a client.
        false
    }

    fn can_level_up(&mut self, _creature: u32) -> bool {
        false
    }

    fn call(&mut self, call: Call) {
        match call {
            Call::SuppressStatusSummary(n) => {
                if self.perform && n > 0 {
                    self.runner.server.summary_suppressed = self.runner.server.summary_suppressed.saturating_add(n);
                }
            }
            Call::LightsaberPowered { .. } => {}
            Call::SetHead { creature, head } => {
                if self.perform
                    && let Some(Thing::Creature(c)) = self.runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(creature)))
                {
                    c.data.appearance.duplicating_head = head;
                }
            }
            Call::AddUnlock { object, target } => self.lock_adder(object, target, true),
            Call::AddLock { object, target } => self.lock_adder(object, target, false),
            Call::EquipMostDamagingRanged { .. } => self.miss("(equip the most damaging ranged weapon) is not wired to the simulation"),
            Call::ForcePowerResult { .. } => self.miss("the creature's from SetForcePowerUnsuccessful's two objects"),
            Call::ChangeAppearance { creature, appearance } => {
                if self.perform
                    && appearance >= 0
                    && let Some(Thing::Creature(c)) = self.runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(creature)))
                    && c.data.is_disguised == 0
                {
                    let row = appearance as u16;
                    c.data.stats.appearance_type = row;
                    c.data.appearance.appearance_type = row;
                }
            }
            Call::SetAiLevel { creature, level } => {
                if self.perform && self.runner.creature_of(creature).is_some() {
                    let list = match level {
                        0..=2 | 4 => level as usize,
                        _ => 3,
                    };
                    self.runner.server.ai.set_level(creature, list);
                }
            }
            Call::CutsceneMove { creature, point, .. } => {
                if self.perform && self.runner.creature_of(creature).is_some() {
                    // Choreographed cutscene move: orient toward destination and queue MOVE_TO_POINT.
                    let area_id = self.runner.server.area_id();
                    if let Some(area) = self.runner.server.area.as_mut()
                        && let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(creature))
                    {
                        let cur = c.data.object.position();
                        let dx = point[0] - cur[0];
                        let dy = point[1] - cur[1];
                        if dx * dx + dy * dy > 1e-4 {
                            let len = (dx * dx + dy * dy).sqrt();
                            c.data.object.set_orientation([dx / len, dy / len, 0.0].map(f32::to_bits));
                        }
                    }
                    let m = &mut self.runner.server.state_mut(creature).motion;
                    m.movement_state = 2;
                    m.clear_target();
                    let flags = tsl_nwscript::commands::actions::move_flags(0, 0, 0.0, 1, 0, 0, 0, 0);
                    let params = crate::actions::move_params(point, area_id, INVALID, flags, 0.25, 0, 0.0, [0.0; 2], (0, 0));
                    self.runner.queue_mut(creature).add(tsl_nwscript::commands::actions::kind::MOVE_TO_POINT, tsl_nwscript::commands::actions::GROUP_NEW, params);
                }
            }
            Call::CutsceneAttack { creature, target, a, b, c } => {
                if self.perform && self.runner.creature_of(creature).is_some() {
                    // Choreographed cutscene attack (`CutsceneAttack(oTarget, nAnimation, nAttackResult, nDamage)`):
                    // face target, queue attack animation, fire ranged blaster projectile when using
                    // a ranged weapon/animation (e.g. T1-N1's `b5a1` row 217 rampage in `209tel`),
                    // and apply scripted hit damage through the authentic damage + death pipeline.
                    let mut attacker_pos = None;
                    let target_pos = self.runner.thing(target).map(|t| t.object().position());
                    if let Some(tpos) = target_pos
                        && let Some(area) = self.runner.server.area.as_mut()
                        && let Some(Thing::Creature(cr)) = area.objects.get_mut(&ObjectId(creature))
                    {
                        let cur = cr.data.object.position();
                        attacker_pos = Some(cur);
                        let dx = tpos[0] - cur[0];
                        let dy = tpos[1] - cur[1];
                        if dx * dx + dy * dy > 1e-4 {
                            let len = (dx * dx + dy * dy).sqrt();
                            cr.data.object.set_orientation([dx / len, dy / len, 0.0].map(f32::to_bits));
                        }
                    } else if let Some(cr) = self.runner.creature_of(creature) {
                        attacker_pos = Some(cr.data.object.position());
                    }

                    // 1. Trigger attacker's fire-and-forget attack animation (`animations.2da` row `a`, e.g. 217 `b5a1`).
                    if a > 0 {
                        self.runner.server.client_attacks.push((creature, a, 700));
                        let excess = self.runner.server.client_attacks.len().saturating_sub(256);
                        self.runner.server.client_attacks.drain(..excess);
                    }

                    // 2. Determine ranged weapon/blaster animation & ammunition type for visible bolt + SFX.
                    let mut equipped_ranged: Option<u8> = None;
                    let mut has_melee_weapon = false;
                    if let Some(cr) = self.runner.creature_of(creature)
                        && let Some(tables) = self.runner.server.rules.rule_tables.as_ref()
                    {
                        // Check Right Hand (`0x10`) first, then any equipped ranged slot.
                        for &prefer_right in &[true, false] {
                            for (slot, item) in &cr.data.equipment {
                                if prefer_right && *slot != 0x10 {
                                    continue;
                                }
                                if let Some(def) = tables.base_items.get(item.base_item as usize) {
                                    if def.ranged != 0 {
                                        let ammo = if def.ammunition_type > 0 && def.ammunition_type != 0xff {
                                            def.ammunition_type
                                        } else {
                                            1 // Blaster (red bolt `w_laserfire_r`)
                                        };
                                        equipped_ranged = Some(ammo);
                                        break;
                                    } else if *slot == 0x10 {
                                        has_melee_weapon = true;
                                    }
                                }
                            }
                            if equipped_ranged.is_some() {
                                break;
                            }
                        }
                    }
                    // `animations.2da` blaster attack rows: `b5a1..3` (217..219), `b6a1..3` (231..233),
                    // `b7a1..3` (245..247), `b8a1..3` (259..261), `b9a1..3` (273..275), `b10a1..3` (287..289).
                    let anim_is_ranged = matches!(
                        a,
                        217..=219 | 231..=233 | 245..=247 | 259..=261 | 273..=275 | 287..=289
                    );
                    if let (Some(cur), Some(tpos)) = (attacker_pos, target_pos) {
                        let dist = ((tpos[0] - cur[0]).powi(2) + (tpos[1] - cur[1]).powi(2) + (tpos[2] - cur[2]).powi(2)).sqrt();
                        let ammo = equipped_ranged.or_else(|| {
                            (anim_is_ranged || (!has_melee_weapon && dist > 2.5)).then_some(1u8)
                        });
                        if let Some(ammunition) = ammo {
                            let travel = ((dist / 25.0) * 1000.0).clamp(120.0, 900.0) as u32;
                            let result = if b <= 0 { 1u8 } else { b.clamp(1, 10) as u8 };
                            self.runner.server.client_combat.shots.push(crate::client_combat::ClientShot {
                                attacker: creature,
                                target,
                                origin: [cur[0], cur[1], cur[2] + 0.9],
                                point: [tpos[0], tpos[1], tpos[2] + 1.0],
                                travel,
                                result,
                                hand: 0,
                                ammunition,
                                sniper: false,
                                onward: 0,
                            });
                            let excess = self.runner.server.client_combat.shots.len().saturating_sub(256);
                            self.runner.server.client_combat.shots.drain(..excess);
                        }
                    }

                    // 3. Apply scripted hit damage (`1` Hit, `2` Critical, `3` Automatic Hit, `7` Special Hit).
                    if matches!(b, 1 | 2 | 3 | 7) && c > 0 && self.runner.creature_of(target).is_some() {
                        let _ = crate::combat::apply_redeemed_damage(self.runner, creature, target, c);
                    }
                }
            }
            Call::FadeOut { trigger } => {
                if self.perform
                    && let Some(Thing::Trigger(tr)) = self.runner.thing(trigger)
                {
                    let deleted = crate::presentation::TrapTriggerDeleted {
                        trigger,
                        mode: 1,
                        trap_type: tr.trap_type,
                        position: tr.object.position(),
                    };
                    crate::presentation::trap_trigger_deleted(self.runner, deleted);
                }
            }
            Call::Event { caller, object, kind } => {
                if self.perform {
                    let s = &mut self.runner.server;
                    s.events.add_delta(&s.clock, 0, 0, caller, object, kind, crate::events::Data::None);
                }
            }
            // ForceHeartbeat: RunScript and (the last heartbeat
            // time): `Runner::force_heartbeat`, run by `standalone` after the standalone flow with the observer. Nothing is made in the dry run.
            Call::RunScript { creature, .. } => {
                if self.perform {
                    self.heartbeats.push(creature);
                }
            }
            Call::HeartbeatDone { .. } => {}
            // SetFakeCombatState's CSWSCreature::SetCombatState(1, 2, 1) / (0, 2, 0): the combat state's
            // one writer (combat.rs `set_combat_state`, tsl-combat's lift). Kind 2 draws no battle cry's rand.
            Call::SetCombatState { creature, a, b, c } => {
                if self.perform {
                    crate::combat::set_combat_state(self.runner, creature, a as u32, b as u32, c as u32, &mut crate::script::Quiet);
                }
            }
            Call::AddFeat { creature, feat } => self.add_feat(creature, feat),
            Call::AddSpell { creature, slot, spell } => self.add_spell(creature, slot, spell),
            Call::UseSkill { creature, skill, sub_skill, target, item, .. } => {
                if self.perform {
                    let loc = self.runner.thing(target).map_or([0.0; 3], |t| t.object().position());
                    self.runner.use_skill(creature, skill, sub_skill, target, loc, item, 0);
                }
            }
            Call::UseFeat { .. } => self.miss("UseFeat from these handlers"),
            Call::AddClass { creature, class } => {
                if self.perform
                    && let Some(Thing::Creature(c)) = self.runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(creature)))
                {
                    let r = &mut c.data.stats.rules;
                    let count = usize::from(r.class_count).min(r.classes.len());
                    let already = r.classes[..count].iter().any(|cl| cl.class == class);
                    if !already {
                        let added = lift::add_class(r.class_count, class, 0, true);
                        let slot = (added.slot as usize).min(r.classes.len().saturating_sub(1));
                        r.class_count = added.count.min(r.classes.len() as u8);
                        r.classes[slot].class = class;
                        r.classes[slot].level = 0;
                        r.classes[slot].drained = 0;
                    }
                }
            }
            Call::PartyExperience { experience } => {
                if self.perform && experience > 0 {
                    let _ = crate::party_world::give_xp(self.runner, experience, 0);
                }
            }
            Call::TakeExperience { creature, experience } => {
                if self.perform
                    && experience > 0
                    && let Some(Thing::Creature(c)) = self.runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(creature)))
                {
                    c.data.stats.experience = c.data.stats.experience.saturating_add(experience as u32);
                }
            }
            Call::LevelUpPending { .. } => {}
        }
    }
}

// --- the touch attacks and GetReflexAdjustedDamage ------------------------------------------------

/// The combat handlers' world: tsl-combat's view of the area, the objects looked up before it
/// opened, and the first thing it couldn't answer.
struct Fight<'v, 'a> {
    v: &'v mut RulesView<'a>,
    me: u32,
    objects: Vec<(u32, (u8, bool))>,
    player: u32,
    missing: Option<&'static str>,
    calls: Vec<CombatCall>,
}

impl Fight<'_, '_> {
    fn answer<T: Default>(&mut self, r: tsl_rules::Answer<T>, why: &'static str) -> T {
        r.unwrap_or_else(|_| {
            self.missing.get_or_insert(why);
            T::default()
        })
    }
}

impl CombatEnv for Fight<'_, '_> {
    fn caller(&self) -> u32 {
        self.me
    }
    fn game_object(&mut self, id: u32) -> Option<(u8, bool)> {
        self.objects.iter().find(|o| o.0 == id).map(|o| o.1)
    }
    fn melee_attack_bonus(&mut self, creature: u32) -> i32 {
        use tsl_rules::Creatures;
        let Some(s) = self.v.creature_stats(ObjectId(creature)) else { return self.answer(Err(tsl_rules::Left), "a creature without stats") };
        let r = tsl_rules::combat::melee_attack_bonus(self.v, s, false, true, true, false);
        self.answer(r, "GetMeleeAttackBonus where the rules leave it")
    }
    fn ranged_attack_bonus(&mut self, creature: u32) -> i32 {
        use tsl_rules::Creatures;
        let Some(s) = self.v.creature_stats(ObjectId(creature)) else { return self.answer(Err(tsl_rules::Left), "a creature without stats") };
        let r = tsl_rules::combat::ranged_attack_bonus(self.v, s, false, true);
        self.answer(r, "GetRangedAttackBonus where the rules leave it")
    }
    fn armor_class_versus(&mut self, target: u32, attacker: u32) -> i16 {
        use tsl_rules::Creatures;
        let Some(s) = self.v.creature_stats(ObjectId(target)) else { return self.answer(Err(tsl_rules::Left), "a creature without stats") };
        let r = tsl_rules::versus::armor_class_versus(self.v, s, ObjectId(attacker), true);
        self.answer(r, "GetArmorClassVersus where the rules leave it") as i16
    }
    fn roll_d20(&mut self) -> u16 {
        let r = tsl_combat::roll_dice(self.v, 1, 20);
        self.answer(r, "RollDice")
    }
    fn resolve_deflection(&mut self, attacker: u32, target: u32) -> u32 {
        let r = tsl_combat::roll::resolve_deflection(self.v, ObjectId(attacker), ObjectId(target), 1);
        self.answer(r, "(the deflection) where the combat rules leave it")
    }
    fn current_attack_bytes(&mut self, attacker: u32) -> (u8, u8) {
        let r = tsl_combat::roll::current_attack_bytes(self.v, ObjectId(attacker));
        self.answer(r, "the current attack of a creature without a combat round")
    }
    fn client_player(&mut self, id: u32) -> Option<u32> {
        // The one player is the player creature's (RulesView's is_client_creature).
        (id != INVALID && id == self.player).then_some(1)
    }
    fn is_creature(&mut self, id: u32) -> bool {
        self.objects.iter().any(|o| o.0 == id && o.1.1)
    }
    fn saving_throw(&mut self, creature: u32, save: u8, dc: u16, kind: u8, versus: u32) -> u8 {
        let r = tsl_combat::saves::saving_throw_roll(self.v, ObjectId(creature), save, dc, kind, versus, 0);
        self.answer(r, "a saving throw the combat rules leave")
    }
    fn has_feat(&mut self, creature: u32, feat: u16) -> bool {
        use tsl_rules::Creatures;
        match self.v.creature_stats(ObjectId(creature)) {
            Some(s) => tsl_rules::stats::has_feat(self.v, s, feat),
            None => self.answer(Err(tsl_rules::Left), "a creature without stats"),
        }
    }
    fn call(&mut self, call: CombatCall) {
        self.calls.push(call);
    }
}

fn combat(runner: &mut Runner, observer: &mut dyn Observer, me: u32, routine: u16, a: &[Value]) -> Answer {
    // The objects the handlers look up (the caller and every object argument), before the view.
    let objects: Vec<(u32, (u8, bool))> = std::iter::once(me)
        .chain(a.iter().filter_map(|v| if let Value::Object(o) = v { Some(*o) } else { None }))
        .filter_map(|id| object_of(runner, id).map(|o| (id, (o.kind, o.creature))))
        .collect();
    let player = crate::dialogue::player_creature(runner);
    let ran = crate::combat::with_view(runner, observer, |v| {
        let mut env = Fight { v, me, objects, player, missing: None, calls: Vec::new() };
        let done = fight::run(routine, a.len() as i32, &mut Args::new(a), &mut env);
        (done, env.missing, env.calls)
    });
    let Some((Some(done), missing, calls)) = ran else { return Answer::NotModelled("the combat view of an area the simulation hasn't loaded") };
    if let Some(why) = missing {
        return Answer::NotModelled(why);
    }
    for call in calls {
        match call {
            // The clients' feedback (the touch attack's roll): none here.
            CombatCall::SendCc { .. } => {}
            CombatCall::ReflexEffect { creature, creator } => {
                let mut e = {
                    let counter = &mut runner.server.effect_counter;
                    let e = GameEffect::new(*counter, 1);
                    *counter += 1;
                    e
                };
                e.subtype &= !game_effect::DURATION_BITS;
                // SetCreator(versus).
                match crate::script_ai::creator_and_spell(runner, creator, e.spell) {
                    Ok((c, spell)) => (e.creator, e.spell) = (c, spell),
                    Err(_) => return Answer::NotModelled("the reflex effect's creator"),
                }
                e.kind = fight::REFLEX_EFFECT_TYPE;
                match e.ints.as_mut().and_then(|ints| ints.get_mut(0)) {
                    Some(slot) => *slot = fight::REFLEX_EFFECT_INT,
                    None => return Answer::NotModelled("an effect without integers"),
                }
                crate::combat::apply_effect_event(runner, creator, creature, e, observer);
            }
        }
    }
    ended(done)
}

// --- AdjustAlignment --------------------------------------------------------------------------------

struct Align<'a> {
    runner: &'a mut Runner,
    perform: bool,
    missing: Option<&'static str>,
}

impl AlignmentEnv for Align<'_> {
    fn is_creature(&mut self, id: u32) -> bool {
        self.runner.creature_of(id).is_some()
    }
    fn good_evil(&mut self, creature: u32) -> i16 {
        self.runner.creature_of(creature).map_or(0, |c| c.data.stats.good_evil as i16)
    }
    fn player_created(&mut self, creature: u32) -> bool {
        self.runner.creature_of(creature).is_some_and(|c| c.data.player_created != 0)
    }
    fn party_member(&mut self, creature: u32) -> bool {
        self.runner.party_member(creature)
    }
    fn global_number(&mut self, name: &'static str) -> u8 {
        globals::get_value_number(&self.runner.server.globals, name.as_bytes()).1
    }
    fn call(&mut self, call: AlignmentCall) {
        match call {
            AlignmentCall::SetGlobalNumber { name, value } => {
                if self.perform {
                    globals::set_value_number(&mut self.runner.server.globals, name.as_bytes(), value);
                }
            }
            AlignmentCall::Shift { creature, amount, quiet } => {
                let mut shift = Shift { runner: &mut *self.runner, creature, perform: self.perform, missing: None, refreshes: Vec::new() };
                if tsl_rules::stats_rest::shift_alignment(&mut shift, amount, quiet != 0).is_err() {
                    self.missing.get_or_insert("on stats without a creature");
                }
                if let Some(why) = shift.missing {
                    self.missing.get_or_insert(why);
                }
                let refreshes = shift.refreshes;
                if self.perform {
                    for target in refreshes {
                        crate::party_world::refresh_companion_alignment(self.runner, target);
                    }
                }
            }
            AlignmentCall::Feedback { .. } => {}
            AlignmentCall::GuiNotice { kind, value } => {
                if self.perform && (0..=255).contains(&kind) {
                    self.runner.server.summary_events.push((kind as u8, value as u32));
                }
            }
        }
    }
}

/// world over a simulated creature.
struct Shift<'a> {
    runner: &'a mut Runner,
    creature: u32,
    perform: bool,
    missing: Option<&'static str>,
    refreshes: Vec<u32>,
}

impl tsl_rules::stats_rest::Alignment for Shift<'_> {
    type Creature = u32;
    fn creature(&self) -> Option<u32> {
        self.runner.creature_of(self.creature).map(|_| self.creature)
    }
    fn player_made(&self, c: u32) -> i32 {
        self.runner.creature_of(c).map_or(0, |c| c.data.player_created as i32)
    }
    fn party_member(&self, c: u32) -> i32 {
        self.runner.party_member(c) as i32
    }
    fn alignment(&self) -> i16 {
        self.runner.creature_of(self.creature).map_or(0, |c| c.data.stats.good_evil as i16)
    }
    fn influence(&self) -> i16 {
        if let Some(npc) = self.runner.server.party.npc_of_creature(self.creature)
            && let Some(inf) = self.runner.server.party.table.as_ref().and_then(|t| t.influence.get(npc as usize)).copied()
        {
            return if inf < 0 { 50 } else { inf as i16 };
        }
        50
    }
    fn set_alignment(&mut self, value: i16) {
        if self.perform
            && let Some(Thing::Creature(c)) = self.runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(self.creature)))
        {
            c.data.stats.good_evil = value as u16;
        }
    }
    fn set_influence(&mut self, value: i16) {
        if self.perform
            && let Some(npc) = self.runner.server.party.npc_of_creature(self.creature)
            && let Some(slot) = self.runner.server.party.table.as_mut().and_then(|t| t.influence.get_mut(npc as usize))
        {
            let prev = *slot as i32;
            let next = i32::from(value.clamp(0, 100));
            *slot = i64::from(next);
            if npc == crate::party_world::NPC_KREIA {
                let prev_norm = if prev < 0 { 50 } else { prev.clamp(0, 100) };
                crate::party_world::record_kreia_influence_delta(self.runner, prev, next - prev_norm);
            }
        }
    }
    fn party_npc_object(&self, npc: i32) -> u32 {
        self.runner.server.party.creature_of_npc(npc).unwrap_or(INVALID)
    }
    fn creature_by_id(&self, id: u32) -> Option<u32> {
        self.runner.creature_of(id).map(|_| id)
    }
    fn call(&mut self, call: tsl_rules::stats_rest::AlignmentCall<u32>) {
        use tsl_rules::stats_rest::AlignmentCall as C;
        match call {
            C::SetGlobalNumber(name, value) => {
                if self.perform {
                    globals::set_value_number(&mut self.runner.server.globals, name.as_bytes(), value);
                }
            }
            // The achievements, the client's alignment state and the stats' combat information
            // (the character sheet's) have no model here.
            C::Achievement(_) | C::ClientAlignment(_) | C::UpdateCombatInformation => {}
            C::RefreshAlignment(other) => self.refreshes.push(other),
        }
    }
}

fn alignment(runner: &mut Runner, a: &[Value]) -> Answer {
    let mut dry = Align { runner: &mut *runner, perform: false, missing: None };
    let Some(done) = align::run(align::ADJUST_ALIGNMENT, a.len() as i32, &mut Args::new(a), &mut dry) else { return Answer::NotModelled("not AdjustAlignment") };
    if let Some(why) = dry.missing {
        return Answer::NotModelled(why);
    }
    if done.code == 0 {
        let mut env = Align { runner, perform: true, missing: None };
        let _ = align::run(align::ADJUST_ALIGNMENT, a.len() as i32, &mut Args::new(a), &mut env);
    }
    ended(done)
}

// --- the actions ------------------------------------------------------------------------------------

struct Acts<'a> {
    runner: &'a mut Runner,
    me: u32,
    perform: bool,
    missing: Option<&'static str>,
    pushed: Option<Value>,
}

impl ActionEnv for Acts<'_> {
    fn caller(&self) -> u32 {
        self.me
    }
    fn self_valid(&self) -> bool {
        self.me != INVALID && self.runner.object_kind(self.me).is_some()
    }
    fn object(&mut self, id: u32) -> Option<Obj> {
        object_of(self.runner, id)
    }
    fn commandable_word(&mut self, id: u32) -> i32 {
        self.runner.commandable(id) as i32
    }
    fn area_of(&mut self, id: u32) -> Option<u32> {
        self.runner.thing(id).and(self.runner.server.area.as_ref()).map(|a| a.header.id.0)
    }
    fn position(&mut self, id: u32) -> [f32; 3] {
        self.runner.thing(id).map_or([0.0; 3], |t| t.object().position())
    }
    fn orientation(&mut self, id: u32) -> [f32; 3] {
        self.runner.thing(id).map_or([0.0; 3], |t| t.object().orientation())
    }
    fn location(&mut self, handle: u32) -> Option<([f32; 3], [f32; 3])> {
        match self.runner.engine_value(handle) {
            Some(Engine::Location { position, orientation }) => Some((*position, *orientation)),
            // A location the simulation has no record of: the origin, as a fresh CScriptLocation.
            _ => Some(([0.0; 3], [0.0; 3])),
        }
    }
    fn point_away(&mut self, _creature: u32, from: [f32; 3], of: [f32; 3], distance: f32) -> [f32; 3] {
        if self.perform { crate::move_checks::point_away_stand_in(self.runner, from, of, distance) } else { [0.0; 3] }
    }
    /// No client party here (move_checks.rs's `client_party_index` is None too).
    fn client_party_slot(&mut self, _creature: u32) -> Option<([f32; 3], f32)> {
        None
    }
    fn item_word_a0(&mut self, item: u32) -> Option<u32> {
        crate::host::find_item(&self.runner.server, item).map(|i| i.object.orientation()[0].to_bits())
    }
    fn push_event(&mut self, event: acts::Event) -> Option<Value> {
        if !self.perform {
            return Some(Value::Engine(ENGINE_EVENT, 0));
        }
        let e = crate::events::ScriptEvent { objects: event.objects, floats: event.floats, ..crate::events::ScriptEvent::new(event.kind) };
        let h = self.runner.new_engine(Engine::Event(e));
        let v = Value::Engine(ENGINE_EVENT, h);
        self.pushed = Some(v.clone());
        Some(v)
    }
    fn has_client_creature(&mut self, id: u32) -> bool {
        self.runner.creature_of(id).is_some()
    }
    fn client_flourish_timer(&mut self, _creature: u32) -> i32 {
        0
    }
    fn dead(&mut self, id: u32) -> bool {
        self.runner.get_dead(id)
    }
    fn party_member(&mut self, id: u32) -> bool {
        self.runner.party_member(id)
    }
    fn current_hit_points(&mut self, id: u32) -> i16 {
        self.runner.creature_of(id).map_or(0, |c| c.data.object.current_hp as i16)
    }
    fn client_animation_state(&mut self, _creature: u32) -> u8 {
        0
    }
    fn client_weapon(&mut self, creature: u32, slot: u32) -> bool {
        self.runner.creature_of(creature).is_some_and(|c| c.data.equipment.iter().any(|(s, _)| *s == slot))
    }
    fn client_queues_animation(&mut self) -> bool {
        false
    }
    fn player_creature(&mut self) -> Option<u32> {
        let p = crate::dialogue::player_creature(self.runner);
        self.runner.creature_of(p).map(|_| p)
    }
    fn call(&mut self, call: ActionCall) {
        use tsl_nwscript::commands::actions::{GROUP_NEW, kind as action_kind, move_flags};
        match call {
            ActionCall::MoveToPoint { creature, point, area, run } => {
                if self.perform {
                    // AddMoveToPointAction: movement state 2, the pathing target cleared, action 1
                    // (shorten 1, everything else 0).
                    let m = &mut self.runner.server.state_mut(creature).motion;
                    m.movement_state = 2;
                    m.clear_target();
                    let flags = move_flags(run as u32, 0, 0.0, 1, 0, 0, 0, 0);
                    let params = crate::actions::move_params(point, area, INVALID, flags, 0.0, 0, 0.0, [0.0; 2], (0, 0));
                    self.runner.queue_mut(creature).add(action_kind::MOVE_TO_POINT, GROUP_NEW, params);
                }
            }
            ActionCall::AddAction { object, kind, group, params } => {
                if self.perform {
                    let params = params
                        .into_iter()
                        .map(|p| match p {
                            acts::Param::Int(v) => crate::actions::Param::Int(v),
                            acts::Param::Float(v) => crate::actions::Param::Float(v),
                            acts::Param::Object(v) => crate::actions::Param::Object(v),
                        })
                        .collect();
                    self.runner.queue_mut(object).add(kind, group, params);
                }
            }
            // The flourish's client half: PowerItem ignites wielded lightsabers even on neutral
            // cutscene actors (where SetCombatState forces state 0); its server half is SetCombatState.
            ActionCall::PowerItem { creature, slot } => {
                if self.perform {
                    self.runner.server.client_power_items.push((creature, slot, true));
                }
            }
            ActionCall::WeaponOverlays { .. } | ActionCall::FlourishAnimation { .. } | ActionCall::FlourishTimer { .. } => {}
            ActionCall::SetCombatState { creature, state, kind, hold } => {
                if self.perform {
                    crate::combat::set_combat_state(self.runner, creature, state as u32, kind as u32, hold as u32, &mut crate::script::Quiet);
                }
            }
            // ApplyEffectAtLocation's steps are made by `apply_at_location`.
            ActionCall::EffectDuration { .. } | ActionCall::AreaApplyEffect { .. } | ActionCall::DestroyEffect { .. } => {}
        }
    }
}

fn actions(runner: &mut Runner, observer: &mut dyn Observer, me: u32, routine: u16, a: &[Value]) -> Answer {
    let mut dry = Acts { runner: &mut *runner, me, perform: false, missing: None, pushed: None };
    let Some(first) = acts::run(routine, a.len() as i32, &mut Args::new(a), &mut dry) else { return Answer::NotModelled("not an action routine") };
    if let Some(why) = dry.missing {
        return Answer::NotModelled(why);
    }
    let done = match first {
        Ok(d) => d,
        Err(acts::Declined::Unchecked) => return Answer::NotModelled("a lookup the handler never checks found nothing (the game dereferences null)"),
    };
    if done.code != 0 {
        return Answer::Fail(done.code);
    }
    if routine == acts::routine::APPLY_EFFECT_AT_LOCATION {
        return apply_at_location(runner, observer, a);
    }
    let mut env = Acts { runner, me, perform: true, missing: None, pushed: None };
    let _ = acts::run(routine, a.len() as i32, &mut Args::new(a), &mut env);
    match env.pushed.take() {
        Some(v) => Answer::Push(vec![v]),
        None => ended(done),
    }
}

/// ApplyEffectAtLocation: the effect's duration bits, then CSWSArea::ApplyEffect on the player's
/// creature's area (tsl-rules' `area_apply_effect` over the view: a visual plays, a summon goes to
/// its creator, a link's parts each the same way; an area of effect isn't modelled), else nothing.
fn apply_at_location(runner: &mut Runner, observer: &mut dyn Observer, a: &[Value]) -> Answer {
    let (Some(Value::Int(kind)), Some(mut e), Some((position, _orientation))) = (a.first(), crate::script_ai::effect(runner, a, 1), runner.location(a, 2)) else {
        if matches!(a.get(1), Some(Value::Engine(..))) && crate::script_ai::effect(runner, a, 1).is_none() {
            // A replay's effect made by a call it took from the recording: a handle the simulation never made.
            return Answer::NotModelled("an effect the simulation doesn't hold");
        }
        return Answer::NotModelled("arguments of unexpected types");
    };
    let Some(Value::Float(seconds)) = a.get(3) else { return Answer::NotModelled("arguments of unexpected types") };
    match kind {
        0 => e.subtype &= !game_effect::DURATION_BITS,
        1 => {
            e.subtype = e.subtype & !game_effect::DURATION_BITS | game_effect::DURATION_TEMPORARY;
            e.duration = tsl_nwscript::commands::effect_constructors::x87_float(seconds.to_bits());
        }
        _ => e.subtype = e.subtype & !game_effect::DURATION_BITS | game_effect::DURATION_PERMANENT,
    }
    let player = crate::dialogue::player_creature(runner);
    if runner.creature_of(player).is_none() {
        return Answer::Push(Vec::new());
    }
    let Some(area) = runner.server.area.as_ref().map(|a| a.header.id) else { return Answer::Push(Vec::new()) };
    let bits = position.map(f32::to_bits);
    let applied = crate::combat::with_view(runner, observer, |v| {
        let handle = v.add_loose(e);
        tsl_rules::payloads::area_apply_effect(v, area, handle, bits, 0)
    });
    match applied {
        Some(Ok(())) => Answer::Push(Vec::new()),
        _ => Answer::NotModelled("an effect CSWSArea::ApplyEffect leaves (an area of effect at a location)"),
    }
}

// --- SpawnMine --------------------------------------------------------------------------------------

fn spawn_mine(runner: &mut Runner, me: u32, a: &[Value]) -> Answer {
    let args = match tsl_nwscript::commands::mines::pop_spawn_mine(&mut Args::new(a)) {
        Ok(args) => args,
        Err(done) => return ended(done),
    };
    let Some((point, _)) = runner.location(a, 1) else { return Answer::NotModelled("arguments of unexpected types") };
    let made = runner.with_adders(me, |w| tsl_actions::mines::spawn_mine(w, args.mine_type, point, args.detect_base, args.disarm_base, args.creator));
    match made {
        Some(_) => Answer::Push(Vec::new()),
        None => Answer::NotModelled("SpawnMine's trigger where the mine world can't make it"),
    }
}

// --- ActionGiveItem / ActionTakeItem ---------------------------------------------------------------

impl tsl_actions::object_adders::ItemAdderWorld for Adders<'_> {
    fn sws_object(&self, id: u32) -> Option<tsl_actions::object_adders::SwsObject> {
        object_of(self.0, id).filter(|o| o.sws)?;
        let area = self.0.server.area.as_ref().map(|a| a.header.id.0);
        match self.0.thing(id) {
            Some(t) => Some(tsl_actions::object_adders::SwsObject { position: t.object().position(), area }),
            None => crate::host::find_item(&self.0.server, id).map(|i| tsl_actions::object_adders::SwsObject { position: i.object.position(), area: None }),
        }
    }
    fn item(&self, id: u32) -> Option<tsl_actions::object_adders::HeldItem> {
        crate::host::find_item(&self.0.server, id).map(|i| tsl_actions::object_adders::HeldItem { possessor: i.possessor.0, stack: i.stack_size as i32 })
    }
    fn creature_party(&self, id: u32) -> Option<bool> {
        self.0.creature_of(id).map(|_| self.0.party_member(id))
    }
    fn position(&self, object: u32) -> [f32; 3] {
        self.0.thing(object).map_or([0.0; 3], |t| t.object().position())
    }
}

/// ActionGiveItem(item, to) / ActionTakeItem(item, from): for a caller that exists (no
/// validity check) and an item, AddGiveItemActions(item, to, -1, 1) / the take adder(item, from, 1)
/// on its CSWSObject.
fn give_or_take(runner: &mut Runner, me: u32, give: bool, a: &[Value]) -> Answer {
    use tsl_actions::object_adders::{self as adders, Added};
    let (Some(Value::Object(item)), Some(Value::Object(other))) = (a.first(), a.get(1)) else { return Answer::Fail(tsl_nwscript::commands::presentation::POP_FAILED) };
    let (item, other) = (*item, *other);
    if runner.object_kind(me).is_none() || crate::host::find_item(&runner.server, item).is_none() {
        return Answer::Push(Vec::new());
    }
    if !object_of(runner, me).is_some_and(|o| o.sws) {
        return Answer::NotModelled("a give or take on a caller without a CSWSObject (the game calls through null)");
    }
    let mut out = Vec::new();
    let w = Adders(&*runner);
    if give {
        adders::add_give_item(&w, me, item, other, -1, 1, &mut out);
    } else if adders::add_take_item(&w, me, item, other, 1, &mut out).is_err() {
        return Answer::NotModelled("a take from an object without an area (the game reads through null)");
    }
    for added in out {
        match added {
            Added::Action { object, kind, group, params } => {
                let params = params.iter().map(param).collect();
                runner.queue_mut(object).add(kind, group, params);
            }
            Added::Move { creature, mv } => {
                use tsl_nwscript::commands::actions::{kind as action_kind, move_flags};
                let m = &mut runner.server.state_mut(creature).motion;
                m.movement_state = 2;
                m.clear_target();
                let flags = move_flags(mv.run, mv.client_path, mv.timeout, mv.shorten, mv.formation, mv.bits_7, mv.bit_9, mv.bit_10);
                let params = crate::actions::move_params(mv.point, mv.area, mv.target, flags, mv.range, mv.client_path_id, mv.timeout, mv.offset, mv.timer);
                runner.queue_mut(creature).add(action_kind::MOVE_TO_POINT, mv.group, params);
            }
            _ => {}
        }
    }
    Answer::Push(Vec::new())
}

#[cfg(test)]
mod cutscene_attack_tests {
    use super::*;

    fn mini_2da(cols: &[&str], rows: &[&[&str]]) -> Vec<u8> {
        let mut t = Vec::new();
        t.extend_from_slice(b"2DA V2.b\n");
        for c in cols {
            t.extend_from_slice(c.as_bytes());
            t.push(b'\t');
        }
        t.push(0);
        t.extend_from_slice(&(rows.len() as u32).to_le_bytes());
        for i in 0..rows.len() {
            t.extend_from_slice(i.to_string().as_bytes());
            t.push(b'\t');
        }
        let mut data = Vec::new();
        let mut offsets = Vec::new();
        for row in rows {
            for cell in *row {
                offsets.push(data.len() as u16);
                data.extend_from_slice(cell.as_bytes());
                data.push(0);
            }
        }
        for o in offsets {
            t.extend_from_slice(&o.to_le_bytes());
        }
        t.extend_from_slice(&(data.len() as u16).to_le_bytes());
        t.extend_from_slice(&data);
        t
    }

    fn make_cutscene_runner() -> (Runner, u32, u32) {
        let mut runner = Runner::new(
            crate::server::Server::blank_for_test(),
            tsl_nwscript::nss::Definitions {
                functions: Vec::new(),
                constants: Vec::new(),
                engine_types: Vec::new(),
            },
        );
        runner.server.rules.rule_tables = Some(tsl_world::tables::RuleTables::load(|name| {
            if name.eq_ignore_ascii_case("appearance") {
                Some(mini_2da(&["label", "DestroyObjectDelay"], &[&["Human", "3.0"]]))
            } else if name.eq_ignore_ascii_case("removefxondeath") {
                Some(mini_2da(&["EffectType"], &[&["999"]]))
            } else {
                None
            }
        }));
        let masks = tsl_walkmesh::MaterialMasks { walkable: 0, walk_check: 0, line_of_sight: 0, all: 0 };
        let walkmesh = tsl_walkmesh::Area::new(
            &tsl_formats::lyt::Layout::default(),
            tsl_walkmesh::SurfaceMaterials::from_masks(masks),
            |_| Ok(None),
        )
        .unwrap();
        let mut area = crate::area::Area::new(tsl_world::Area::new(ObjectId(1)), walkmesh);

        let t1n1 = 0x8000_3101u32;
        let guard = 0x8000_3102u32;

        let mut droid = tsl_world::Creature::new(ObjectId(t1n1));
        droid.object.area = ObjectId(1);
        droid.object.tag = b"203_t1n1".to_vec();
        droid.object.set_position([0.0f32, 0.0, 0.0].map(f32::to_bits), false);
        droid.object.max_hp = 8;
        droid.object.current_hp = 8;
        droid.effect_fields.ai_state = 0x84;
        area.list.push(ObjectId(t1n1));
        area.objects.insert(
            ObjectId(t1n1),
            Thing::Creature(Box::new(crate::area::Creature {
                data: droid,
                pathfind: tsl_walkmesh::Walker::new(t1n1, 0.4, 0.4, 1.0),
            })),
        );

        let mut duck = tsl_world::Creature::new(ObjectId(guard));
        duck.object.area = ObjectId(1);
        duck.object.tag = b"dead_duck_1".to_vec();
        duck.object.set_position([5.0f32, 0.0, 0.0].map(f32::to_bits), false);
        duck.object.max_hp = 10;
        duck.object.current_hp = 10;
        duck.effect_fields.ai_state = 0x84;
        area.list.push(ObjectId(guard));
        area.objects.insert(
            ObjectId(guard),
            Thing::Creature(Box::new(crate::area::Creature {
                data: duck,
                pathfind: tsl_walkmesh::Walker::new(guard, 0.4, 0.4, 1.8),
            })),
        );

        runner.server.area = Some(area);
        runner.server.state_mut(t1n1);
        runner.server.state_mut(guard);
        (runner, t1n1, guard)
    }

    #[test]
    fn cutscene_attack_blaster_shot_damages_and_kills_target_while_respecting_miss_and_plot() {
        let (mut runner, t1n1, guard) = make_cutscene_runner();

        // 1. Miss (result = 4) launches a blaster bolt & animation without reducing HP.
        let mut quiet = crate::script::Quiet;
        let _ = answer(
            &mut runner,
            &mut quiet,
            t1n1,
            "CutsceneAttack",
            &[Value::Object(guard), Value::Int(217), Value::Int(4), Value::Int(1000)],
        );
        assert_eq!(runner.server.client_attacks.last(), Some(&(t1n1, 217, 700)));
        assert_eq!(runner.server.client_combat.shots.len(), 1);
        assert_eq!(runner.server.client_combat.shots[0].ammunition, 1);
        assert_eq!(runner.server.client_combat.shots[0].result, 4);
        assert_eq!(runner.creature_of(guard).unwrap().data.object.current_hp as i32, 10);

        // 2. Plot-flagged target takes a visible shot without losing HP.
        if let Some(Thing::Creature(c)) = runner.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(guard)) {
            c.data.object.plot = 1;
        }
        let _ = answer(
            &mut runner,
            &mut quiet,
            t1n1,
            "CutsceneAttack",
            &[Value::Object(guard), Value::Int(217), Value::Int(1), Value::Int(1000)],
        );
        assert_eq!(runner.creature_of(guard).unwrap().data.object.current_hp as i32, 10);

        // 3. Normal guard (`plot = 0`): T1-N1's `CutsceneAttack(dead_duck_1, 217, 1, 1000)` fires red
        //    blaster bolt, deals lethal damage, and leaves the guard dead on the floor.
        if let Some(Thing::Creature(c)) = runner.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(guard)) {
            c.data.object.plot = 0;
        }
        let _ = answer(
            &mut runner,
            &mut quiet,
            t1n1,
            "CutsceneAttack",
            &[Value::Object(guard), Value::Int(217), Value::Int(1), Value::Int(1000)],
        );
        let shot = runner.server.client_combat.shots.last().expect("blaster bolt recorded");
        assert_eq!((shot.attacker, shot.target, shot.ammunition, shot.result), (t1n1, guard, 1, 1));
        let dead = runner.creature_of(guard).unwrap();
        assert!(
            (dead.data.object.current_hp as i32) <= 0,
            "lethal CutsceneAttack must drop victim HP <= 0 (got {})",
            dead.data.object.current_hp as i32
        );
        assert_eq!(
            dead.data.effect_fields.ai_state, 0,
            "lethal CutsceneAttack must transition victim through death effect (ai_state = 0)"
        );
        assert!(
            matches!(dead.data.ambient_animation, 3 | 4),
            "victim must enter dead ambient collapse state (got {})",
            dead.data.ambient_animation
        );
    }
}
