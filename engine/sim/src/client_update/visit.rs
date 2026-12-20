//! The per-player GameObjUpdate over tsl-sim: SendServerToPlayerGameObjUpdate ( ->
//! ) and the visit of each object, over tsl-net's standalone scheduler
//! (`tsl_net::schedule::update_player` over [`UpdateWorld`], `schedule::visit::visit` over
//! [`VisitWorld`]). rc-sim-visit's file.
//!
//! The steps, each the game's function it answers for (the standalone flow are tsl-net's, reference-checked; the
//! code here gives them the simulation's values):
//!
//! **A field the simulation does not hold is left at the LUO's stored value** (the constructor's
//! for a new LUO), so it raises no mask bit, and is counted by name
//! (`client update: not modelled CreatureNow.v_c4 xN`). The 'U' record carries the same values.
//!
//! Log lines (`ClientState::note`): one per 'A', stage 'D' and single 'D' written, one per creature
//! perception declined for the player's creature (client update: 0x.. "tag" not sent: perception
//! declined (why), once per module), client update: stage N not modelled once per module, and
//! the tallies (`client update: visit:...`) every 10 s of game time and at exit (stderr).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use tsl_net::ids::{OBJECT_INVALID, PlayerId, ServerId};
use tsl_net::schedule::compare::{self, Context, CreatureLuo, CreatureNow, ObjectNow, StoreOp, TYPE_CREATURE, TYPE_DOOR, TYPE_PLACEABLE, TYPE_TRIGGER, VisibleGroup};
use tsl_net::schedule::visible::{self, Candidate, CategoryProbe, Entry, SortViewer, ViewerCreature, VisObject, VisViewer};
use tsl_net::schedule::visit::{self as lift, VisitWorld};
use tsl_net::schedule::{self, Frame, PlayerState, UpdateWorld};
use tsl_net::stages::{self, Fate, Luo, Whereabouts};
use tsl_net::update::{self, Lockable, UpdateObject};
use tsl_world::ObjectId;
use tsl_world::rules_view::RulesView;
use tsl_world::talk::TalkTable;

use super::{ClientState, SimLuo, appearance, create, creature_now};
use crate::area::Thing;
use crate::script::Runner;

/// Game time between two tally lines (10 s, in the world timer's microseconds).
pub const TALLY_PERIOD: u64 = 10_000_000;
/// A creature's spot and listen distances when tsl-world could not work them out at its load
/// (`ranges_pending`: no ranges.2da): ranges.2da row 12's for a player, as load.rs's
/// `client_party_order` takes them.
pub const PENDING_RANGES: (f64, f64) = (250.0, 20.0);

pub fn update_player(runner: &mut Runner) -> Frame {
    if runner.server.client.is_none() {
        return Frame::default();
    }
    // The talk table the placeables' 'A' needs (GetLocStringServer's strref text), loaded once.
    let talk = create::talk(runner);
    let Some(mut client) = runner.server.client.take() else { return Frame::default() };
    // The frame check reads a 'P' record's equip records as the client does, by the base items
    // of the CSWRules the game's server and client share (appearance.rs).
    if let Some(check) = client.link.check.as_mut()
        && check.view.base_items.is_empty()
    {
        check.view.base_items = appearance::base_item_shapes(runner);
    }
    let now = runner.server.clock.snapshot;
    let (frame, clears, writes) = {
        let mut w = SimUpdate::new(runner, &mut client, talk.as_deref());
        let f = schedule::update_player(&mut w, PlayerId::HOST);
        w.done(&f);
        (f, std::mem::take(&mut w.clears), std::mem::take(&mut w.writes))
    };
    let mut notes = Vec::new();
    creature_now::apply(runner, writes, &mut client.visit.tally.creature, &mut notes);
    notes.into_iter().for_each(|l| client.note(l));
    // SetLastInstantEquip(0x10, 0) and (0x20, 0), in the order written.
    for (id, field) in clears {
        if runner.server.state(id).is_some_and(|s| s.handler_fields.get(&field).is_some_and(|&v| v != 0)) {
            runner.server.state_mut(id).handler_fields.insert(field, 0);
        }
    }
    client.visit.tally_due(now).into_iter().for_each(|l| client.note(l));
    runner.server.client = Some(client);
    frame
}

// --- what the visit keeps ---------------------------------------------------------------------

/// What the visit keeps between frames (`ClientState::visit`): the tallies and the notes written
/// once per module.
#[derive(Clone, Debug, Default)]
pub struct VisitState {
    pub tally: VisitTally,
    /// The module the once-per-module notes belong to, by ClearPlayerOnDestroyGame's count
    /// (`Tally::clears`: one per module left).
    module: Option<u64>,
    /// The stages noted as not modelled in this module.
    stages_noted: BTreeSet<u32>,
    /// The creatures not visible to the player whose pair was probed (`perception_declined`),
    /// with the viewer's last full perception update then: probed again only after the next one.
    probed: HashMap<u32, (u32, u32)>,
    /// The creatures logged as declined in this module.
    declined_logged: HashSet<u32>,
    /// The world time of the last tally line.
    last_line: Option<u64>,
    /// Each creature's as tsl-sim's two fields last showed it (creature_now.rs).
    pub creature: creature_now::History,
}

/// What the visit did, counted.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VisitTally {
    /// frames, those sent and refused, their bytes (header included).
    pub frames: u64,
    pub sent: u64,
    pub refused: u64,
    pub bytes: u64,
    /// Frames the 2000-byte cutoff ended early.
    pub cut: u64,
    /// Records written, by type BYTE: 'A', 'U', the stage's 'D', the single 'D'; and the 'W'
    /// trailers by stage.
    pub created: BTreeMap<u8, u64>,
    pub updated: BTreeMap<u8, u64>,
    pub deleted_stage: BTreeMap<u8, u64>,
    pub deleted_single: BTreeMap<u8, u64>,
    pub trailers: BTreeMap<u32, u64>,
    /// Visits whose compare found nothing (mask 0, no record).
    pub unchanged: u64,
    /// Creature visits the visibility answered 0 for, by why: the viewer's list has the creature
    /// without the seen and heard bits, has no entry for it, or was never brought up to date.
    pub not_visible: BTreeMap<&'static str, u64>,
    /// Creatures whose pair perception declined (each once per module).
    pub declined: u64,
    /// the game's steps and fields the simulation does not model, by name, each time passed.
    pub not_modelled: BTreeMap<&'static str, u64>,
    /// The 'A' bodies' tally.
    pub create: create::Tally,
    /// The 'P' records' tally (appearance.rs).
    pub appearance: appearance::Tally,
    /// Every 'U''s bits, the creature blocks and the writes carried out (creature_now.rs).
    pub creature: creature_now::Tally,
}

impl VisitTally {
    /// The tallies as lines: `client update: visit: ...`, the 'A' bodies' lines, and one
    /// `client update: not modelled NAME xN` per name.
    pub fn lines(&self) -> Vec<String> {
        let by_type = |m: &BTreeMap<u8, u64>| -> String {
            let n: u64 = m.values().sum();
            if n == 0 {
                return "0".into();
            }
            let parts: Vec<String> = m.iter().map(|(t, n)| format!("{} {n}", create::type_name(*t))).collect();
            format!("{n} ({})", parts.join(", "))
        };
        let trailers: Vec<String> = self.trailers.iter().map(|(s, n)| format!("stage {s:#x} x{n}")).collect();
        let not_visible: Vec<String> = self.not_visible.iter().map(|(k, n)| format!("{k} {n}")).collect();
        let mut out = vec![
            format!(
                "client update: visit: {} frames ({} sent, {} refused, {} bytes, {} cut at 2000), A {}, U {}, D stage {}, D single {}, W {} ({}), {} visits unchanged",
                self.frames,
                self.sent,
                self.refused,
                self.bytes,
                self.cut,
                by_type(&self.created),
                by_type(&self.updated),
                by_type(&self.deleted_stage),
                by_type(&self.deleted_single),
                self.trailers.values().sum::<u64>(),
                if trailers.is_empty() { "none".into() } else { trailers.join(", ") },
                self.unchanged
            ),
            format!(
                "client update: creatures not visible: {}; perception declined: {}",
                if not_visible.is_empty() { "none".into() } else { not_visible.join(", ") },
                self.declined
            ),
        ];
        out.extend(self.create.lines());
        out.extend(self.appearance.lines());
        out.extend(self.creature.lines());
        out.extend(self.not_modelled.iter().map(|(k, n)| format!("client update: not modelled {k} x{n}")));
        out
    }
}

impl VisitState {
    /// The tally lines when `TALLY_PERIOD` of game time passed since the last ones (the first at
    /// the first frame), else none.
    fn tally_due(&mut self, now: u64) -> Vec<String> {
        if self.last_line.is_some_and(|t| now.saturating_sub(t) < TALLY_PERIOD) {
            return Vec::new();
        }
        self.last_line = Some(now);
        self.tally.lines()
    }
}

impl Drop for VisitState {
    /// At exit (the client state's end), the tallies on stderr, as the 10 s lines say them.
    fn drop(&mut self) {
        if self.tally.frames != 0 {
            for line in self.tally.lines() {
                eprintln!("{line} (at exit)");
            }
        }
    }
}

// --- the simulation's values for the compare --------------------------------------------------

/// The name of each `ObjectNow` and `CreatureNow` field the simulation does not hold, left at
/// the LUO's stored value (counted under these names).
pub mod unmapped {
    pub const OBJECT_SPEED: &str = "ObjectNow.speed";
    pub const OBJECT_EFFECTS: &str = "ObjectNow.effects";
    pub const LOCKABLE_FLAG_LIST: &str = "ObjectNow.door/placeable b_c and list";
    pub const REPUTATION: &str = "CreatureNow.reputation (GetAIStateReputation: no player creature or reputation)";
    pub const HIT_POINTS: &str = "CreatureNow.hp_9c, hp_98 (the rules left them)";
    pub const MAX_FORCE: &str = "CreatureNow.max_force (the rules left it)";
}

pub fn object_now(runner: &Runner, id: u32, luo: &CreatureLuo, skipped: &mut Vec<&'static str>) -> Option<ObjectNow> {
    let mut o = create::object_now(runner, id)?;
    skipped.push(unmapped::OBJECT_SPEED);
    if matches!(o.kind, TYPE_DOOR | TYPE_PLACEABLE) {
        o.effects = runner
            .server
            .state(id)
            .map(|s| s.looping_visuals.iter().map(|&(v, obj, _)| (v, obj)).collect())
            .unwrap_or_default();
    } else {
        o.effects = luo.effects.iter().map(|e| (e.0, e.1)).collect();
        skipped.push(unmapped::OBJECT_EFFECTS);
    }
    match o.kind {
        TYPE_DOOR => {
            o.door.b_c = luo.d_e4 as u8;
            o.door.list = luo.list.clone();
            skipped.push(unmapped::LOCKABLE_FLAG_LIST);
        }
        TYPE_PLACEABLE => {
            o.placeable.b_c = luo.d_e4 as u8;
            o.placeable.list = luo.list.clone();
            [o.placeable.d230, o.placeable.d234, o.placeable.d238] = runner.server.state(id).map_or([0; 3], |s| s.fade);
            skipped.push(unmapped::LOCKABLE_FLAG_LIST);
        }
        _ => {}
    }
    Some(o)
}

/// CSWSObject::GetAIStateReputation of the player's creature `pc` for `id`: the
/// object's GetReputation of it (50 when the object is not found), below 11 -> 2, below 90 -> 0
/// else 1. None when the simulation can't answer the reputation.
pub fn ai_state_reputation(runner: &Runner, id: u32, pc: u32) -> Option<u8> {
    let rep = runner.reputation(id, pc)?;
    Some(if rep < 0x5a { if rep < 0xb { 2 } else { 0 } } else { 1 })
}

pub fn creature_now(runner: &Runner, id: u32, pc: u32, luo: &CreatureLuo, skipped: &mut Vec<&'static str>) -> Option<CreatureNow> {
    let mut c = create::creature_now(runner, id)?;
    let cr = runner.creature_of(id)?;
    let state = runner.server.state(id);
    // (the AI state word the effects keep) and (the activities: LoadCreature's
    // SetActivity, the stealth and detect modes), as tsl-world holds them.
    c.w1114 = cr.data.effect_fields.ai_state;
    c.w1120 = cr.data.field(tsl_world::creature_new::ACTIVITIES, 2) as u16;
    // : StealthMode (perception.rs keeps it as LoadCreature and SetActivity leave it).
    c.b511 = state.map_or(0, |s| s.perception.stealth_mode);
    // local_11: 2 without a player creature, else its GetAIStateReputation.
    c.reputation = if runner.creature_of(pc).is_none() {
        2
    } else {
        match ai_state_reputation(runner, id, pc) {
            Some(r) => r,
            None => {
                skipped.push(unmapped::REPUTATION);
                luo.reputation
            }
        }
    };
    let target = crate::combat::field(runner, id, tsl_combat::creature_field::ATTACK_TARGET);
    c.d548 = if target == 0 { OBJECT_INVALID } else { target };
    // The effect list, choice, GetLockOrientationToObject, the path, the two
    // floats, the party block and the detect BYTE: creature_now.rs (rc-sim-update-fields), which
    // calls this. The floats are the LUO's until it sets them (no creaturespeed.2da row).
    c.floats = [f64::from(luo.floats[0]), f64::from(luo.floats[1])];
    // The hit points and Force points through tsl-rules over the creature alone.
    let mut rules = None;
    if let Some(tables) = runner.server.rules.rule_tables.as_ref() {
        let view = RulesView::new(tables, vec![&cr.data], crate::creature_stats::rules_server(runner));
        let c_id = ObjectId(id);
        use tsl_rules::{Creatures as _, Effects as _};
        let current = view.current_hit_points_alone(c_id).ok();
        let max = tsl_rules::creature::max_hit_points_virtual(&view, c_id, true).ok();
        let total = view.current_hit_points(c_id).ok();
        let max_force = tsl_rules::creature::max_force_points(&view, c_id).ok();
        rules = Some((current, max, total, max_force));
    }
    let (current, max, total, max_force) = rules.unwrap_or((None, None, None, None));
    match (current, max) {
        (Some(cur), Some(max)) => (c.hp_9c, c.hp_98) = (cur, max),
        _ => {
            (c.hp_9c, c.hp_98) = (luo.hp[0], luo.hp[3]);
            skipped.push(unmapped::HIT_POINTS);
        }
    }
    let s = &cr.data.stats;
    c.s_130 = s.rules.current_force_points;
    c.s_132 = cr.data.bonus_force_points as i16;
    match max_force {
        Some(m) => c.max_force = m,
        None => {
            c.max_force = luo.force[3];
            skipped.push(unmapped::MAX_FORCE);
        }
    }
    c.d10e8 = u32::from(s.is_pc != 0);
    // The party block as the LUO holds it: creature_now.rs works it out for the player's own
    // creature, the only one it is read for.
    (c.flag_40, c.singleton, c.d1038, c.leader_is_self) = (luo.flag_40 != 0, luo.singleton, luo.d1038, luo.leader != 0);
    // GetDamageLevel: GetMaxHitPoints(1) over GetCurrentHitPoints(0) for a creature.
    c.damage_level = match (max, total) {
        (Some(max), Some(total)) => tsl_objects::object::damage_level(&mut Damage { max, current: total }),
        _ => {
            skipped.push(unmapped::HIT_POINTS);
            luo.damage_level
        }
    };
    // : DestroyObject's no-fade flag and fade time, the destroy event's
    // fade mode, when the player had no LUO for the creature then (`set_fade`).
    [c.d230, c.d234, c.d238] = runner.server.state(id).map_or([0; 3], |s| s.fade);
    Some(c)
}

/// GetDamageLevel's two reads, answered.
struct Damage {
    max: i16,
    current: i16,
}

impl tsl_objects::object::DamageLevelWorld for Damage {
    fn is_creature(&mut self) -> bool {
        true
    }
    fn max_hit_points(&mut self) -> i16 {
        self.max
    }
    fn current_hit_points(&mut self) -> i16 {
        self.current
    }
}

/// The object's (always sent): a creature's ForceAlwaysUpdate as loaded (tsl-world) or a
/// SetForceAlwaysUpdate since (the script state's), any other object's SetForceAlwaysUpdate, or
/// a participant of an active conversation/cutscene so actors and holograms out of perception range
/// are still created and visible on the client.
pub fn always_sent(runner: &Runner, id: u32) -> bool {
    let set = runner.server.state(id).is_some_and(|s| s.always_update != 0)
        || runner.server.dialogue.objects.get(&id).is_some_and(|o| o.conversation != tsl_nwscript::commands::INVALID);
    if set || runner.creature_of(id).is_some_and(|c| c.data.force_always_update != 0 || c.data.hologram != 0) {
        return true;
    }
    if runner.server.dialogue.dialogs.is_empty() {
        return false;
    }
    let is_creature = runner.creature_of(id).is_some();
    let tag = runner.thing(id).map(|t| t.object().tag.as_slice()).filter(|t| !t.is_empty());
    runner.server.dialogue.dialogs.values().any(|d| {
        d.get(tsl_dialogue::flow::Field::Owner) == id
            || d.get(tsl_dialogue::flow::Field::PcSpeaker) == id
            || d.shown.as_ref().is_some_and(|s| s.speaker == id || s.listener == id)
            || d.speakers.iter().any(|(sid, _)| *sid == id)
            || (is_creature
                && (d.get(tsl_dialogue::flow::Field::Cutscene) != 0
                    || d.get(tsl_dialogue::flow::Field::Computer) != 0))
            || tag.is_some_and(|t| {
                d.dlg.entries.iter().any(|e| {
                    e.speaker.eq_ignore_ascii_case(t)
                        || e.camera.listener.eq_ignore_ascii_case(t)
                        || e.anims.iter().any(|a| a.participant.eq_ignore_ascii_case(t))
                })
            })
    })
}

pub fn viewer_ranges(runner: &Runner, pc: u32) -> Option<((f64, f64), bool)> {
    let c = runner.creature_of(pc)?;
    if c.data.ranges_pending {
        return Some((PENDING_RANGES, true));
    }
    Some(((f64::from(f32::from_bits(c.data.primary_range)), f64::from(f32::from_bits(c.data.secondary_range))), false))
}

/// Whether the pair (the player's creature `pc`, creature `t`) is one perception's update
/// declines (DoPerceptionUpdateOnCreature reaching something not modelled), asked of a copy of
/// `pc`'s list with a copy of the server's rand seed: nothing of the simulation changes.
pub fn perception_declined(runner: &Runner, pc: u32, t: u32) -> Option<&'static str> {
    use crate::perception::{Declined, Effects, SimSenses, update_on_creature};
    let area = runner.server.area.as_ref()?;
    let senses = SimSenses::new(&runner.server, area);
    let mut state = runner.server.state(pc).map(|s| s.perception.clone()).unwrap_or_default();
    state.with_self(pc);
    let mut seed = runner.server.rand_seed;
    let mut rand = || {
        let (next, v) = tsl_nwscript::commands::random::rand_step(seed);
        seed = next;
        v
    };
    match update_on_creature(&senses, pc, t, &mut state, &mut rand, &mut Effects::default()) {
        Err(Declined(why)) => Some(why),
        Ok(()) => None,
    }
}

// --- the frame over the runner ----------------------------------------------------------------

/// world over the runner (read only) and the server's client state.
struct SimUpdate<'a> {
    r: &'a Runner,
    c: &'a mut ClientState,
    talk: Option<&'a TalkTable>,
    /// The message after its three header bytes (CreateWriteMessage's offset starts at 3).
    body: Vec<u8>,
    /// The player's game object (CSWSPlayer::GetGameObject): the creature the player controls,
    /// OBJECT_INVALID with none.
    pc: u32,
    /// The player's game object is in the area (CSWSObject::GetArea is not 0).
    pc_in_area: bool,
    /// The area's (its id), for the area compares.
    area: u32,
    /// The last instant equip flags the 'P' records cleared ( SetLastInstantEquip
    /// calls): the creature and its or, written by `update_player` after the frame.
    clears: Vec<(u32, (u16, u8))>,
    /// The writes the compares and the 'U' writer made into objects this frame (creature_now.rs),
    /// carried out by `update_player` after it.
    writes: creature_now::Writes,
}

impl<'a> SimUpdate<'a> {
    fn new(r: &'a Runner, c: &'a mut ClientState, talk: Option<&'a TalkTable>) -> SimUpdate<'a> {
        let pc = r.server.party.controlled_creature();
        let pc_in_area = r.thing(pc).is_some();
        // A new module: the once-per-module notes start again.
        let v = &mut c.visit;
        if v.module != Some(c.tally.clears) {
            v.module = Some(c.tally.clears);
            v.stages_noted.clear();
            v.probed.clear();
            v.declined_logged.clear();
        }
        v.creature.module(c.tally.clears);
        SimUpdate { r, c, talk, body: Vec::new(), pc, pc_in_area, area: r.server.area_id(), clears: Vec::new(), writes: creature_now::Writes::default() }
    }

    fn tally(&mut self) -> &mut VisitTally {
        &mut self.c.visit.tally
    }

    fn not_modelled(&mut self, what: &'static str) {
        *self.tally().not_modelled.entry(what).or_default() += 1;
    }

    fn tag(&self, id: u32) -> String {
        self.r.thing(id).map_or_else(String::new, |t| String::from_utf8_lossy(&t.object().tag).into_owned())
    }

    /// The player's game object when it has one (it exists in the simulation only in the area).
    fn own(&self) -> Option<u32> {
        self.pc_in_area.then_some(self.pc)
    }

    /// What and the sort read of the viewer (the player's game object).
    fn viewer(&mut self) -> Option<(VisViewer, SortViewer)> {
        let t = self.r.thing(self.pc)?;
        let position = t.object().position();
        let creature = match viewer_ranges(self.r, self.pc) {
            Some(((spot, listen), pending)) => {
                if pending {
                    self.not_modelled("the viewer's ranges (ranges pending at its load: 250 and 20)");
                }
                let transit_position = self.r.server.party.arrival.unwrap_or([0.0; 3]);
                Some(ViewerCreature { transit_position, spot, listen })
            }
            None => None,
        };
        Some((VisViewer { id: self.pc, position, in_area: self.pc_in_area, creature }, SortViewer { position, in_area: self.pc_in_area, creature, module: true }))
    }

    /// The whereabouts asks of a LUO's object: found (an object of the area: the
    /// simulation holds no other), its area and the player's, the area's; (the
    /// area the player's creature is entering) is not modelled (wave 4) and read only for a
    /// player with no area, which the simulation's never is.
    fn whereabouts(&self, id: u32) -> Whereabouts {
        let found = self.r.thing(id).is_some();
        Whereabouts {
            found,
            object_area: if found { self.area } else { 0 },
            player_area: if self.pc_in_area { self.area } else { 0 },
            object_area_124: self.area,
            player_creature_350: self.r.creature_of(self.pc).map(|_| OBJECT_INVALID),
        }
    }

    fn write(&mut self, bytes: &[u8]) {
        self.body.extend_from_slice(bytes);
    }

    /// A stage the simulation does not model: written once per module.
    fn stage_not_modelled(&mut self, stage: u32, what: &'static str) {
        self.not_modelled(what);
        if self.c.visit.stages_noted.insert(stage) {
            self.c.note(format!("client update: stage {stage} not modelled ({what}): nothing written"));
        }
    }

    /// The values the compare, the store and the 'U' read of one object, the LUO's where the
    /// simulation holds none (counted). A creature's are creature_now.rs's, its and its
    /// effect list among them.
    fn now(&mut self, id: u32, luo: &CreatureLuo) -> Option<(ObjectNow, Option<creature_now::Now>, VisibleGroup)> {
        let mut skipped = Vec::new();
        let mut o = object_now(self.r, id, luo, &mut skipped)?;
        let c = if o.kind == TYPE_CREATURE {
            let n = creature_now::now(self.r, id, self.pc, luo, &mut self.c.visit.creature, &self.writes, &mut skipped)?;
            skipped.retain(|&s| s != unmapped::OBJECT_SPEED && s != unmapped::OBJECT_EFFECTS);
            o.speed = n.speed;
            o.anim = n.creature.anim;
            o.effects = n.creature.effects.clone();
            Some(n)
        } else {
            None
        };
        let vis = self.visible_group(id, o.kind, &mut skipped);
        for s in skipped {
            self.not_modelled(s);
        }
        Some((o, c, vis))
    }

    /// The 0x8000 group's inputs: the player's creature and the object's, the module's count (its
    /// list's count of the id: creature_now.rs) for the player's own, else the object
    /// creature's visible-list element for the player's creature.
    fn visible_group(&self, id: u32, kind: u8, _skipped: &mut Vec<&'static str>) -> VisibleGroup {
        let player_creature = self.r.creature_of(self.pc).map(|_| self.pc);
        let object_creature = (kind == TYPE_CREATURE).then_some(id);
        let mut g = VisibleGroup { player_creature, object_creature, module_count: None, element: None };
        if let (Some(pc), Some(oc)) = (player_creature, object_creature) {
            if pc == oc {
                g.module_count = Some(creature_now::module_count(self.r, pc));
            } else {
                g.element = self.r.server.state(oc).and_then(|s| s.perception.entry(pc)).map(|e| e.flags);
            }
        }
        g
    }

    /// circumstances: the player's own object; the player's creature's faction
    /// lists the object's creature ( over the faction's members: the creatures of the
    /// same faction id, I); GetClientObjectByObjectId(the object's id): a player controls it
    /// which in single player is the player's own object.
    fn context(&self, id: u32, own: bool) -> Context {
        let faction = |c: u32| self.r.creature_of(c).map(|c| c.data.stats.faction);
        let friendly = !own && faction(self.pc).is_some() && faction(self.pc) == faction(id);
        Context { own, friendly, client_object: own }
    }

    /// record for one object: the common part, a creature's blocks
    /// (creature_now.rs's `fill`, over `luo` as it stands before the store), a door's or
    /// placeable's 0x10 block.
    fn update_record(&mut self, id: u32, mask: u32, o: &ObjectNow, c: Option<&creature_now::Now>, vis: &VisibleGroup, luo: &CreatureLuo) -> UpdateObject {
        let bits = |v: [f32; 3]| v.map(f32::to_bits);
        let mut u = UpdateObject {
            object_type: o.kind,
            id: ServerId(id).client(),
            mask,
            position: bits(o.position),
            orientation: bits(o.orientation),
            portrait: o.portrait,
            portrait_resref: o.portrait_resref,
            anim_speed: o.speed.to_bits(),
            animation: o.anim as u16,
            ..UpdateObject::default()
        };
        if let Some(c) = c {
            let mut skipped = Vec::new();
            creature_now::fill(self.r, id, self.pc, self.area, c, luo, vis, &mut u, &mut self.writes, &mut self.c.visit.tally.creature, &mut skipped);
            for s in skipped {
                self.not_modelled(s);
            }
        } else if matches!(o.kind, TYPE_DOOR | TYPE_PLACEABLE) {
            // The 0x10 block: GetReputation(the player's creature), the object's faction (the
            // door's, the placeable's ), the player creature's stats.
            let (faction, l) = match self.r.thing(id) {
                Some(Thing::Door(d)) => (d.faction, &o.door),
                Some(Thing::Placeable(p)) => (p.faction, &o.placeable),
                _ => (0, &o.door),
            };
            let reputation = match self.r.reputation(id, self.pc) {
                Some(r) => r,
                None => {
                    self.not_modelled("'U' 0x10: the object's reputation of the player (50 written)");
                    50
                }
            };
            let player_faction = self.r.creature_of(self.pc).map_or(0, |c| c.data.stats.faction);
            u.lockable = Lockable::DoorOrPlaceable {
                reputation,
                faction,
                player_faction,
                flag: l.b_c,
                detectable: l.d_b,
                detected_by_player: l.list.iter().filter(|&&x| x == self.pc).count() as u32,
                locked: l.d_a,
                dword_fc: l.d_fc,
            };
        } else if o.kind == TYPE_TRIGGER {
            // The 0x10 block's trigger branch: a trap's hostile BOOL (create.rs).
            let (lockable, answered) = create::trigger_lockable(self.r, id, self.pc);
            u.lockable = lockable;
            if !answered {
                self.not_modelled("'U' 0x10: the trigger's reputation of the player (50 written)");
            }
        }
        // A door's or placeable's 0x8 delta: sync looping visuals from State::looping_visuals
        // into both the wire 'U' record and `writes.visuals` (so Scene::apply_sim_vfx shows them).
        if c.is_none() && mask & 8 != 0 && matches!(o.kind, TYPE_DOOR | TYPE_PLACEABLE) {
            let entry = |key: u32, &(i, object, byte8): &(u16, u32, u8)| tsl_net::update::Vfx {
                key,
                id: i,
                object: ServerId(object).client(),
                byte8,
                beam: tsl_net::rest::is_beam(i),
            };
            let current_list = self.r.server.state(id).map(|s| s.looping_visuals.as_slice()).unwrap_or(&[]);
            let current: Vec<tsl_net::update::Vfx> = current_list.iter().enumerate().map(|(k, e)| entry(k as u32, e)).collect();
            let last: Vec<tsl_net::update::Vfx> = luo.effects.iter().enumerate().map(|(k, e)| entry(0x1000_0000 + k as u32, e)).collect();
            u.effects = tsl_net::update::effect_delta(&current, &last);
            for &(kind, v) in &u.effects {
                self.writes.visuals.push((id, kind, v));
            }
        }
        u
    }

    /// The end of a frame: the counts.
    fn done(&mut self, f: &Frame) {
        let t = self.tally();
        t.frames += 1;
        if f.cut {
            t.cut += 1;
        }
    }
}

impl UpdateWorld for SimUpdate<'_> {
    /// CServerExoApp::GetObjectArray: the simulation always has its objects.
    fn has_object_array(&mut self) -> bool {
        true
    }

    fn player_state(&mut self, _player: PlayerId) -> PlayerState {
        PlayerState { has_object: self.pc_in_area, has_area: self.pc_in_area }
    }

    /// CreateWriteMessage(0x400, the player's id, 1): the offset at 3, the body empty.
    fn open(&mut self, _player: PlayerId) {
        self.body.clear();
    }

    /// : the write offset, the three header bytes included.
    fn size(&mut self) -> u32 {
        3 + self.body.len() as u32
    }

    /// over the player's LUOs (head to tail): a LUO whose object is gone, in no area
    /// or in another, or every LUO when the player has no game object, gets its 'D' and is
    /// dropped; the player's own object's has cleared.
    fn delete_stage(&mut self, _player: PlayerId) {
        let own = self.own();
        let pairs: Vec<(Luo, Whereabouts)> = self.c.player.luos.iter().map(|l| (l.luo, self.whereabouts(l.luo.id))).collect();
        let (bytes, fates) = stages::delete_stage(own, &pairs);
        self.write(&bytes);
        for (i, fate) in fates.iter().enumerate().rev() {
            match fate {
                Fate::Own => self.c.player.luos[i].visited = false,
                Fate::Keep => {}
                Fate::Delete => {
                    let l = self.c.player.luos.remove(i).luo;
                    *self.tally().deleted_stage.entry(l.object_type).or_default() += 1;
                    let w = &pairs[i].1;
                    let why = if !w.found { "gone from the area" } else if own.is_none() { "the player has no game object" } else { "in another area" };
                    self.c.note(format!(
                        "client update: 'D' stage: {} {:#x} {why}: BOOL 1, {}, {:#x}{}",
                        create::type_name(l.object_type),
                        l.id,
                        l.dword_154,
                        l.dword_15c,
                        if l.object_type == TYPE_CREATURE { format!("{}", l.dword_158) } else { String::new() }
                    ));
                }
            }
        }
    }

    /// : the player's own object, visited like any other.
    fn own_object(&mut self, player: PlayerId) {
        if let Some(pc) = self.own() {
            UpdateWorld::visit(self, player, ServerId(pc));
        }
    }

    fn inventory_stage(&mut self, _player: PlayerId) {
        self.stage_not_modelled(2, ": the 'I' and 'G' records (wave 5)");
    }

    /// over the area's list (CSWSArea's, in its order): each object's type, position
    /// and category probe; the viewer's own LUO lists everything.
    fn sort(&mut self, _player: PlayerId) -> Vec<Entry> {
        let Some((_, viewer)) = self.viewer() else { return Vec::new() };
        let Some(area) = self.r.server.area.as_ref() else { return Vec::new() };
        let candidates: Vec<Candidate> = area
            .list
            .iter()
            .map(|&ObjectId(id)| {
                let Some(t) = area.get(ObjectId(id)) else { return Candidate { id, ..Candidate::default() } };
                let kind = crate::host::thing_kind(t);
                let mut probe = CategoryProbe { id, ..CategoryProbe::default() };
                match t {
                    Thing::Creature(_) => probe.creature_520 = Some(crate::combat::field(self.r, id, tsl_combat::creature_field::IN_COMBAT)),
                    Thing::Door(_) => probe.as_18 = true,
                    // : Static.
                    Thing::Placeable(p) => probe.as_48 = Some(p.is_static),
                    Thing::Item(_) => probe.as_38 = true,
                    Thing::AreaOfEffect(_) => probe.as_50 = true,
                    Thing::Trigger(_) => probe.as_40 = true,
                    _ => {}
                }
                Candidate { id, found: true, kind, position: t.object().position(), always: Some(always_sent(self.r, id)), probe }
            })
            .collect();
        let pc = self.pc;
        let luos = &self.c.player.luos;
        visible::sort_for_update(&viewer, pc, || luos.iter().any(|l| l.luo.id == pc), &candidates)
    }

    /// area: the viewer's (the module's area only for a creature between areas
    /// which the simulation's player never is).
    fn stage_area(&mut self, _player: PlayerId) -> bool {
        self.pc_in_area
    }

    fn object_exists(&mut self, id: ServerId) -> bool {
        self.r.thing(id.0).is_some()
    }

    /// the standalone flow's, for every object the sort lists (a creature, door, placeable
    /// item, trigger or area of effect).
    fn visit(&mut self, _player: PlayerId, id: ServerId) {
        let v = lift::visit(self, id);
        if v.found && v.visible == 1 && !v.created && v.mask == 0 && v.equipment == 0 {
            self.tally().unchanged += 1;
        }
    }

    fn sheet_stage(&mut self, _player: PlayerId) {
        self.stage_not_modelled(4, ": the character sheet's compare and record (wave 5)");
    }

    fn party_stage(&mut self, _player: PlayerId) {
        self.stage_not_modelled(8, ": the party stage (wave 5)");
    }

    /// : with a creature, 'W' unless
    /// its is set and (it is in an area or the frame got through); set when it did.
    fn trailer(&mut self, _player: PlayerId, stage: u32) {
        if self.r.creature_of(self.pc).is_none() {
            return;
        }
        let flag = self.c.flags_360.get(&self.pc).copied().unwrap_or(0);
        let Some((bytes, set)) = stages::trailer(self.pc_in_area, flag, stage, schedule::STAGES) else { return };
        if !bytes.is_empty() {
            self.write(&bytes);
            *self.tally().trailers.entry(stage).or_default() += 1;
        }
        if set {
            self.c.flags_360.insert(self.pc, 1);
            self.c.note(format!("client update: 'W' {stage:#x}/0xe: the frame got through every stage, creature {:#x}'s set", self.pc));
        }
    }

    /// : the buffer and its offset (header included): never empty.
    fn finish(&mut self, _player: PlayerId) -> Option<Vec<u8>> {
        let mut f = Vec::with_capacity(3 + self.body.len());
        f.extend_from_slice(&[0; 3]);
        f.extend_from_slice(&self.body);
        Some(f)
    }

    /// SendServerToPlayerMessage(player, 5, 1, buffer, length): 'P', 5, 1 over the first three
    /// bytes, then the link (SendMessageToPlayer's result).
    fn deliver(&mut self, _player: PlayerId, frame: &[u8]) -> u32 {
        let mut f = frame.to_vec();
        f[..3].copy_from_slice(&[b'P', 5, 1]);
        let sent = self.c.link.send(&f);
        let t = self.tally();
        if sent {
            t.sent += 1;
            t.bytes += f.len() as u64;
        } else {
            t.refused += 1;
        }
        u32::from(sent)
    }
}

impl VisitWorld for SimUpdate<'_> {
    /// An object id of the area.
    type Object = u32;
    /// An index into the player's LUO list (head first).
    type Luo = usize;

    fn object(&mut self, id: ServerId) -> Option<u32> {
        self.r.thing(id.0).map(|_| id.0)
    }

    fn visible(&mut self, id: u32) -> u32 {
        let Some(t) = self.r.thing(id) else { return 0 };
        let kind = crate::host::thing_kind(t);
        let vo = VisObject {
            id,
            kind,
            position: t.object().position(),
            always: always_sent(self.r, id),
            is_waypoint: kind == visible::TYPE_WAYPOINT,
            is_store: kind == visible::TYPE_STORE,
            creature_shared_11ac: (kind == TYPE_CREATURE).then(|| self.r.party_member(id)),
        };
        let Some((viewer, _)) = self.viewer() else { return 0 };
        let (r, pc) = (self.r, self.pc);
        let mut invisible_asked: Option<Option<bool>> = None;
        let mut list_asked: Option<Option<u8>> = None;
        let seen = visible::visible(
            &vo,
            &viewer,
            || {
                // CSWSCreature::GetInvisible(the object's creature, the viewer's creature).
                let a = r.server.area.as_ref().and_then(|area| {
                    use crate::perception::Senses as _;
                    crate::perception::SimSenses::new(&r.server, area).invisible(id, pc)
                });
                invisible_asked = Some(a);
                a.unwrap_or(false)
            },
            || {
                let f = r.server.state(pc).and_then(|s| s.perception.entry(id)).map(|e| e.flags);
                list_asked = Some(f);
                f
            },
        );
        if invisible_asked == Some(None) {
            self.not_modelled(": GetInvisible not answered (false)");
        }
        if !seen && kind == TYPE_CREATURE {
            let why = match list_asked {
                Some(Some(_)) => "listed without the seen and heard bits",
                Some(None) if r.server.state(pc).is_none_or(|s| s.perception.last_update == (0, 0)) => "the viewer's list never brought up to date",
                Some(None) => "no entry in the viewer's list",
                None => "out of range between areas",
            };
            *self.tally().not_visible.entry(why).or_default() += 1;
            // Whether perception declines the pair: asked once per perception update of the
            // viewer (a list never brought up to date says nothing yet), logged once per module.
            let updated = r.server.state(pc).map_or((0, 0), |s| s.perception.last_update);
            if updated != (0, 0)
                && self.c.visit.probed.insert(id, updated) != Some(updated)
                && let Some(declined) = perception_declined(r, pc, id)
                && self.c.visit.declined_logged.insert(id)
            {
                self.tally().declined += 1;
                let tag = self.tag(id);
                self.c.note(format!("client update: {id:#x} \"{tag}\" not sent: perception declined ({declined})"));
            }
        }
        u32::from(seen)
    }

    fn always_visible(&mut self, id: u32) -> bool {
        always_sent(self.r, id)
    }

    /// The object's : kept nowhere in the simulation.
    fn set_visible(&mut self, _id: u32, _visible: u32) {
        self.not_modelled(": the object's (written to nothing)");
    }

    fn id(&mut self, id: u32) -> u32 {
        id
    }

    fn own_id(&mut self) -> u32 {
        self.pc
    }

    /// GetLastUpdateObject: the first LUO from the head with the id.
    fn find_luo(&mut self, id: u32) -> Option<usize> {
        self.c.player.luos.iter().position(|l| l.luo.id == id)
    }

    fn create(&mut self, id: u32) -> (usize, u32, u32) {
        let Some(created) = create::create_with(self.r, id, self.talk.map(|t| t as &dyn tsl_world::loc::Talk)) else {
            // Not a creature, door or placeable: the visit never comes here (the kinds are sorted
            // out before it).
            self.not_modelled(": an object with no 'A' body yet");
            self.c.player.luos.insert(0, SimLuo { luo: Luo { id, ..Luo::default() }, values: CreatureLuo::constructed(), visited: true, head: appearance::LuoHead::default(), attack_round_serial: 0 });
            return (0, 0, 0);
        };
        let head = appearance::new_head(self.r, id);
        let mut luo = SimLuo { luo: Luo { object_type: created.object_type, id, ..Luo::default() }, values: CreatureLuo::constructed(), visited: true, head, attack_round_serial: 0 };
        if let Some((o, c, vis)) = self.now(id, &luo.values) {
            store_into(&mut luo, created.masks.object, &o, c.as_ref(), &vis);
        }
        let bytes = update::create_record(created.object_type, id, &created.body);
        self.write(&bytes);
        *self.tally().created.entry(created.object_type).or_default() += 1;
        self.tally().create.add(&created);
        let tag = self.tag(id);
        let not_held = if created.not_held.is_empty() { String::new() } else { format!(", not held: {}", created.not_held.join(", ")) };
        self.c.note(format!(
            "client update: 'A' {} {id:#x} \"{tag}\" ({} bytes), first masks {:#x}/{}{not_held}",
            create::type_name(created.object_type),
            bytes.len(),
            created.masks.object,
            created.masks.equipment.map_or_else(|| "not written".into(), |e| format!("{e:#x}"))
        ));
        self.c.player.luos.insert(0, luo);
        (0, created.masks.object, created.masks.equipment.unwrap_or(0))
    }

    fn mark_visited(&mut self, luo: usize) {
        self.c.player.luos[luo].visited = true;
    }

    /// over the simulation's values, the path's last point
    /// read from the creature's path (creature_now.rs); its two writes (the path flag, a
    /// trigger's : `compare::Outcome`) kept for the rest of the frame and carried out on the
    /// simulation after it (`creature_now::apply`).
    fn compare(&mut self, id: u32, luo: usize, own: bool) -> u32 {
        let values = self.c.player.luos[luo].values.clone();
        let Some((o, c, vis)) = self.now(id, &values) else { return 0 };
        let cx = self.context(id, own);
        let r = self.r;
        let out = compare::mask(&o, c.as_ref().map(|n| &n.creature), &values, &cx, &vis, |n| creature_now::last_point(r, id, n));
        creature_now::compared(r, id, &out, &mut self.writes);
        let mut mask = out.mask;
        // R2-28: consecutive attack rounds against the same target keep anim=0x2719 and target=d548,
        // so force bit 0x4 whenever a fresh combat round started since the last 'U' for this creature.
        if o.kind == TYPE_CREATURE
            && matches!(o.anim, 0x2719 | 0x277d)
            && let Some(serial) = r.server.state(id).map(|s| s.attack_round_serial)
            && serial != self.c.player.luos[luo].attack_round_serial
        {
            mask |= 4;
        }
        mask
    }

    /// : a creature's block against its LUO's head (appearance.rs); 0
    /// for anything else.
    fn equipment_compare(&mut self, id: u32, luo: usize) -> u32 {
        let m = appearance::compare(self.r, id, &self.c.player.luos[luo].head);
        if m != 0 {
            self.tally().appearance.compared_changed += 1;
        }
        m
    }

    /// : a creature's 'P' (at
    /// for a non-zero equipment mask: appearance.rs), then 'U'.
    fn write_update(&mut self, id: u32, luo: usize, mask: u32, equipment: u32) {
        if !self.pc_in_area {
            // CSWSPlayer::GetGameObject is 0: the writer returns at once.
            return;
        }
        let values = self.c.player.luos[luo].values.clone();
        let Some((o, c, vis)) = self.now(id, &values) else { return };
        if o.kind == TYPE_CREATURE && equipment != 0 {
            let head = self.c.player.luos[luo].head.clone();
            let tag = self.tag(id);
            match appearance::record(self.r, id, &head, equipment) {
                Ok(w) => {
                    self.write(&w.bytes);
                    for (cleared, field) in [(w.clears[0], appearance::LAST_INSTANT_RIGHT), (w.clears[1], appearance::LAST_INSTANT_LEFT)] {
                        if cleared {
                            self.clears.push((id, field));
                        }
                    }
                    self.tally().appearance.add(&w);
                    self.c.note(appearance::describe(&w, &tag));
                }
                Err(why) => {
                    *self.tally().appearance.not_written.entry(why).or_default() += 1;
                    self.c.note(format!("client update: 'P' creature {id:#x} \"{tag}\" flags {equipment:#x} not written: {why}"));
                }
            }
        }
        let u = self.update_record(id, mask, &o, c.as_ref(), &vis, &values);
        let bytes = update::update_object(&u);
        self.write(&bytes);
        *self.tally().updated.entry(o.kind).or_default() += 1;
        self.tally().creature.record(o.kind, mask);
    }

    /// its game operations carried out on the LUO.
    fn store(&mut self, id: u32, luo: usize, mask: u32) {
        let values = self.c.player.luos[luo].values.clone();
        let Some((o, c, vis)) = self.now(id, &values) else { return };
        if o.kind == TYPE_CREATURE && mask & 4 != 0 && matches!(o.anim, 0x2719 | 0x277d) {
            if let Some(serial) = self.r.server.state(id).map(|s| s.attack_round_serial) {
                self.c.player.luos[luo].attack_round_serial = serial;
            }
        }
        store_into(&mut self.c.player.luos[luo], mask, &o, c.as_ref(), &vis);
    }

    /// : a creature's block into its LUO's head, the names for
    /// mask 0x400 (appearance.rs); nothing for anything else.
    fn equipment_store(&mut self, id: u32, luo: usize, equipment: u32) {
        let mut head = std::mem::take(&mut self.c.player.luos[luo].head);
        appearance::store(self.r, id, &mut head, equipment);
        self.c.player.luos[luo].head = head;
    }

    /// : the first LUO with the id (not the player's own object's) gets
    /// its 'D' and is dropped; the LUOs walked past have cleared.
    fn write_delete(&mut self, id: u32) {
        let own = self.own().unwrap_or(OBJECT_INVALID);
        let luos: Vec<Luo> = self.c.player.luos.iter().map(|l| l.luo).collect();
        let in_area = self.pc_in_area && self.r.thing(id).is_some();
        let d = stages::delete_one(own, id, &luos, |_| in_area);
        for l in self.c.player.luos.iter_mut().take(d.cleared) {
            l.visited = false;
        }
        if let Some(i) = d.removed {
            let l = self.c.player.luos.remove(i).luo;
            self.write(&d.bytes);
            *self.tally().deleted_single.entry(l.object_type).or_default() += 1;
            let tag = self.tag(id);
            self.c.note(format!(
                "client update: single 'D': {} {id:#x} \"{tag}\" no longer visible to the player, BOOL {} (0: still in the player's area)",
                create::type_name(l.object_type),
                u32::from(!in_area)
            ));
        }
    }
}

/// copy into the LUO and its game operations (the effect list, the door's and
/// placeable's list, the creature's two strings), then the 'D' fields the LUO's `luo` mirrors. A
/// creature's effect list is its own with each entry's BYTE (creature_now.rs).
fn store_into(l: &mut SimLuo, mask: u32, o: &ObjectNow, n: Option<&creature_now::Now>, vis: &VisibleGroup) {
    let c = n.map(|n| &n.creature);
    let ops = compare::store(mask, o, c, vis, &mut l.values);
    for op in ops {
        match op {
            StoreOp::Effects => {
                let effects: Vec<(u16, u32, u8)> = match n {
                    Some(n) => n.effects.clone(),
                    None => o.effects.iter().map(|&(i, v)| (i, v, 0)).collect(),
                };
                l.values.effects = compare::store_effects(&effects);
            }
            StoreOp::DoorList => l.values.list = compare::store_list(&o.door.list),
            StoreOp::PlaceableList => l.values.list = compare::store_list(&o.placeable.list),
            StoreOp::Text108 => l.values.text_108 = c.map_or_else(Vec::new, |c| c.s_text_e4.clone()),
            StoreOp::Text120 => l.values.text_120 = c.map_or_else(Vec::new, |c| c.text_18.clone()),
        }
    }
    let v = &l.values;
    l.luo = Luo { object_type: v.object_type, id: l.luo.id, dword_154: v.d154, dword_158: v.d158, dword_15c: v.d15c };
}
