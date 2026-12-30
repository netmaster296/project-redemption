//! The rules run over `Senses`, what the server reads; legacy-hook's shadow of
//! DoPerceptionUpdateOnCreature answers it from the game's memory, tsl-sim's `SimSenses` from
//! the simulation. Where the code reaches something not modelled (a skill check against a
//! stealthy creature, MaxAttackRange, the start of a fight) the pair's update is declined and
//! left as it was.

use tsl_nwscript::commands::nearest::{self, Placed};
use tsl_nwscript::commands::perception::{self as commands, Perceptions, Records};
use tsl_nwscript::commands::{INVALID, globals, kind as object_kind};
use tsl_nwscript::vm::Value;
use tsl_walkmesh::Vec3;
use tsl_world::ObjectId;
use tsl_world::gff::Reads;
use tsl_world::rules::{Rules, Table};
use tsl_world::rules_view::{RulesServer, RulesView};

use crate::area::Thing;
use crate::events::{ScriptEvent, script_event};
use crate::script::{Answer as HostAnswer, Runner};
use crate::server::{Server, SimArea};
use crate::stealth;

fn w(v: f32) -> f64 {
    v as f64
}

/// `fstp dword`: round to a float.
fn r(v: f64) -> f32 {
    v as f32
}

/// Vector::operator-=, which returns `a - b`, each part a float.
fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [r(w(a[0]) - w(b[0])), r(w(a[1]) - w(b[1])), r(w(a[2]) - w(b[2]))]
}

/// A squared length as dotProd and the inline copies work it out and store it:
/// (x² + y²) + z², a float.
fn length2(v: Vec3) -> f32 {
    r(w(v[0]) * w(v[0]) + w(v[1]) * w(v[1]) + w(v[2]) * w(v[2]))
}

/// A float squared and stored.
fn squared(v: f32) -> f32 {
    r(w(v) * w(v))
}

/// A creature's eyes: its position with `height` (a double: 1.5 for perception and listening,
/// 1.0 for spotting) added to z and stored as a float.
fn eyes(p: Vec3, height: f64) -> Vec3 {
    [p[0], p[1], r(w(p[2]) + height)]
}

/// The visible-list entry's flags byte (+4 of its 8 bytes): bit 0 seen, bit 1 heard, bits 2-3 a
/// field DoListenDetection reads (1: not heard while invisible or blind; a saved list sets its
/// low bit), bit 4 invisible (to the list's owner).
pub const SEEN: u8 = commands::SEEN;
pub const HEARD: u8 = commands::HEARD;
pub const LISTEN_FIELD: u8 = 0x0c;
pub const INVISIBLE: u8 = 0x10;

/// The perception event's kinds (its integer 0).
pub mod kind {
    pub const HEARD: i32 = 0;
    pub const INAUDIBLE: i32 = 1;
    pub const SEEN: i32 = 2;
    pub const VANISHED: i32 = 3;
}

/// A visible-list entry: the creature and the flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: u32,
    pub flags: u8,
}

impl Entry {
    pub fn seen(&self) -> bool {
        self.flags & SEEN != 0
    }

    pub fn heard(&self) -> bool {
        self.flags & HEARD != 0
    }

    pub fn invisible(&self) -> bool {
        self.flags & INVISIBLE != 0
    }
}

/// A creature's perception (CSWSCreature's fields).
#[derive(Clone, Debug, PartialEq)]
pub struct Perception {
    /// : the visible list, in order.
    pub visible: Vec<Entry>,
    pub records: Records,
    pub rolled_at: (u32, u32),
    pub rolls: [u8; 4],
    /// : when the party check (UpdateVisibleList(1)) is next due for the player
    /// character, 300 + rand % 400 ms.
    pub party_interval: u32,
    pub last_update: (u32, u32),
    pub update_count: i32,
    /// : 6000 once it newly sees the player character or the party's leader.
    pub noticed_player: i32,
    pub stealth_mode: u8,
    pub detect_mode: u8,
}

/// LoadCreature's SetActivity(2, 1, 0): every loaded creature is in detect mode 1.
pub const DETECT_ON_LOAD: u8 = 1;

impl Default for Perception {
    /// What the constructor leaves, but for the values it rolls (the four rolls, the party
    /// interval and the counter take rand there; 0 here).
    fn default() -> Perception {
        Perception { visible: Vec::new(), records: Records::NONE, rolled_at: (0, 0), rolls: [0; 4], party_interval: 0, last_update: (0, 0), update_count: 0, noticed_player: 0, stealth_mode: 0, detect_mode: DETECT_ON_LOAD }
    }
}

impl Perception {
    /// The constructor's AddToVisibleList(this id, 1, 1, 0, 0): every creature's list starts
    /// with an entry for itself, seen and heard (SetId moves it to a new id). Added here the
    /// first time a creature's perception is touched; UpdateVisibleList passes over it.
    pub fn with_self(&mut self, id: u32) -> &mut Perception {
        if self.entry(id).is_none() {
            self.visible.insert(0, Entry { id, flags: SEEN | HEARD });
        }
        self
    }

    /// GetVisibleListElement: the entry for the id.
    pub fn entry(&self, id: u32) -> Option<Entry> {
        self.visible.iter().copied().find(|e| e.id == id)
    }

    fn entry_mut(&mut self, id: u32) -> Option<&mut Entry> {
        self.visible.iter_mut().find(|e| e.id == id)
    }

    /// AddToVisibleList: a new entry at the end, unless the id has one.
    pub fn add(&mut self, id: u32, seen: bool, heard: bool, field: u8, invisible: bool) {
        if self.entry(id).is_some() {
            return;
        }
        let flags = seen as u8 | (heard as u8) << 1 | (field & 3) << 2 | (invisible as u8) << 4;
        self.visible.push(Entry { id, flags });
    }

    /// RemoveFromVisibleList: every entry for the id.
    pub fn remove(&mut self, id: u32) {
        self.visible.retain(|e| e.id != id);
    }

    /// The saved PerceptionList as ReadStatsFromGff adds it: each (ObjectId, PerceptionData)
    /// through AddToVisibleList(data & 1, data >> 1 & 1, data >> 2 & 1, data >> 3 & 1). (The
    /// writer folds the invisible bit into bit 1, so a saved invisible entry comes back heard.)
    pub fn load(&mut self, saved: &[(u32, u8)]) {
        for &(id, data) in saved {
            self.add(id, data & 1 != 0, data >> 1 & 1 != 0, data >> 2 & 1, data >> 3 & 1 != 0);
        }
    }
}

/// What perception reads of the server: the creatures' fields and the lookups its code makes.
/// Ids are object ids; a creature is what GetCreatureByGameObjectID finds.
pub trait Senses {
    fn is_creature(&self, id: u32) -> bool;
    /// CSWSObject::GetArea: the area's id, None for none.
    fn area_of(&self, id: u32) -> Option<u32>;
    fn position(&self, id: u32) -> Vec3;
    fn spot_range(&self, id: u32) -> Option<f32>;
    fn listen_range(&self, id: u32) -> Option<f32>;
    /// : ForceAlwaysUpdate.
    fn always_update(&self, id: u32) -> bool;
    /// : silenced.
    fn silenced(&self, id: u32) -> bool;
    /// : what its vision effects set ( reads blindness from it; 4 is true
    /// seeing).
    fn vision(&self, id: u32) -> u8;
    fn held_state(&self, id: u32) -> u8;
    fn stealth_mode(&self, id: u32) -> u8;
    fn detect_mode(&self, id: u32) -> u8;
    /// : in the party (SetInParty: the player character and the members).
    fn in_party(&self, id: u32) -> bool;
    /// : the stats' IsPC as the creature copied it when it loaded.
    fn pc_flag(&self, id: u32) -> bool;
    /// The stats' IsPC.
    fn stats_pc(&self, id: u32) -> bool;
    fn is_leader(&self, id: u32) -> bool;
    /// The virtual GetDead.
    fn dead(&self, id: u32) -> bool;
    /// CServerExoApp::GetPlayerCreatureId.
    fn player(&self) -> u32;
    /// The client's party (CClientExoApp::GetSWParty) as server ids; None for no party.
    fn client_party(&self) -> Option<Vec<u32>>;
    /// Whether a creature of the module's list stands in this area (any does: the
    /// invisibility test runs).
    fn player_in_area(&self, area: u32) -> bool;
    /// target.GetInvisible(viewer). None: not known.
    fn invisible(&self, target: u32, viewer: u32) -> Option<bool>;
    /// The target's stats' GetSkillRank(2 (stealth), the viewer). None: not known.
    fn stealth_rank(&self, target: u32, viewer: u32) -> Option<u8>;
    /// MaxAttackRange(target, 0, 0) of the creature. None: not known.
    fn max_attack_range(&self, id: u32, target: u32) -> Option<f32>;
    /// CSWSArea::ClearLineOfSight(from, to, .., the two ignored, list mode, rooms only when
    /// the objects are clear) == 1. None: not known.
    fn line_of_sight(&self, area: u32, from: Vec3, to: Vec3, ignore: [u32; 2]) -> Option<bool>;
    /// The area's objects in its x-sorted list, each with its position.
    fn area_list(&self, area: u32) -> Vec<Placed>;
    /// The world time, and SubtractWorldTimes' milliseconds from `then` to now.
    fn now(&self) -> (u32, u32);
    fn since(&self, then: (u32, u32)) -> u32;

    // What the simulation doesn't model, answered as absent (or declined) unless the server
    // gives it: the runtime replace mode calls the game's own functions here.

    /// : the creature's perception events are suppressed (only the constructor writes
    /// it, 0; UpdateVisibleList clears it).
    fn events_suppressed(&self, _p: u32) -> bool {
        false
    }
    /// The party rule: both creatures in the client's party (CSWParty::IsPartyMember of each
    /// one's client id). None: not known (declined).
    fn both_in_client_party(&self, p: u32, t: u32) -> Option<bool> {
        Some(self.client_party().is_some_and(|party| party.contains(&p) && party.contains(&t)))
    }
    /// CSWSObject::GetReputation(t, 0) of `p`. None: not known (a held creature's
    /// fight is declined).
    fn reputation(&self, _p: u32, _t: u32) -> Option<i32> {
        None
    }
    /// The server's own DoListenDetection(t, invisible) / DoSpotDetection
    /// on `p`, where the rules here stop (MaxAttackRange, a check against stealth
    /// a stealth rank not known). None: there is none (declined).
    fn listen_by_server(&self, _p: u32, _t: u32, _invisible: bool) -> Option<bool> {
        None
    }
    fn spot_by_server(&self, _p: u32, _t: u32, _invisible: bool) -> Option<bool> {
        None
    }
    /// The listen test of a target within the listen range where the server measures the
    /// walls between itself: in an area flagged 1 or 2 the game writes both creatures' x and
    /// y into the area's object, from line-of-sight hits it may leave uninitialized.
    /// None: the rules here answer (the walls only move the check against stealth).
    fn listen_walls_by_server(&self, _p: u32, _t: u32, _invisible: bool) -> Option<bool> {
        None
    }

    // The stealth checks standalone (`stealth`): with `stealth_lifted` the listen and spot tests
    // past their ranges are Rust's, over what the methods below answer (each None: not known
    // the pair declined), and the server's own tests above aren't asked.

    /// Whether the stealth checks are the lift's here (false: the server's own tests, or
    /// declined, as before).
    fn resolve_stealth_check(&self) -> bool {
        false
    }
    /// One of DoListenDetection's ClearLineOfSight(from, to, &hit, &object, OBJECT_INVALID,
    /// OBJECT_INVALID, list mode 0, 0) calls in the area (the doors and placeables, then the
    /// rooms when none was in the way): Some(None) clear (nothing written), Some(Some(..)) what
    /// met it. `leftover` is what the object local holds before the call (`walls_leftovers`'),
    /// for an implementation that reads the local back. None: not known.
    fn walls_line(&self, _area: u32, _from: Vec3, _to: Vec3, _leftover: u32) -> Option<Option<stealth::Blocked>> {
        None
    }
    /// The hit-object locals (ebp-8, ebp-4) a clear line leaves as the stack had them, for
    /// the perceiver `p` (`stealth::STACK_LEFTOVERS`: as DoStealthDetection leaves them).
    fn walls_leftovers(&self, _p: u32) -> [u32; 2] {
        stealth::STACK_LEFTOVERS
    }
    fn object_position(&self, _id: u32) -> Option<Vec3> {
        None
    }
    /// The area's ARE Flags (+4) and ModListenCheck. None: not known.
    fn area_stealth(&self, _area: u32) -> Option<(u32, i32)> {
        None
    }
    fn walls_write(&self, _area: u32, _p: u32, _t: u32) -> bool {
        false
    }
    /// What the checks read of the perceiver `p` (its awareness versus `t`) and of the target
    /// `t` (its stealth rank versus `p`).
    fn perceiver(&self, _p: u32, _t: u32) -> Option<stealth::Perceiver> {
        None
    }
    fn sneaker(&self, _t: u32, _p: u32) -> Option<stealth::Target> {
        None
    }
    /// BroadcastStealthDetectionData(the message) on `by` (the perceiver or the target), what
    /// DoSpotDetection sends when it spots a sneaking target.
    fn broadcast(&self, _p: u32, _t: u32, _by: u32, _message: &stealth::Message) {}
}

/// The perceiver's own fields the update reads and writes (CSWSCreature's): tsl-sim's
/// `Perception`, or the runtime live creature.
pub trait Own {
    /// GetVisibleListElement: the entry for the id.
    fn entry(&self, id: u32) -> Option<Entry>;
    /// The entry's flags (bits 0-4; the entry exists). The game changes the bits it writes and
    /// leaves the rest of the byte.
    fn set_flags(&mut self, id: u32, flags: u8);
    /// AddToVisibleList(id, seen, heard, field, invisible).
    fn add(&mut self, id: u32, seen: bool, heard: bool, field: u8, invisible: bool);
    /// RemoveFromVisibleList.
    fn remove(&mut self, id: u32);
    /// : when the rolls were last made.
    fn rolled_at(&self) -> (u32, u32);
    fn set_rolled_at(&mut self, at: (u32, u32));
    /// + i: the stealth (0, 1) and detection (2, 3) rolls.
    fn set_roll(&mut self, i: usize, value: u8);
    /// The four rolls as they stand (the stealth checks read them). None: not known (the
    /// senses' own answer stands).
    fn rolls(&self) -> Option<[u8; 4]> {
        None
    }
    /// = 6000: the player character or the party's leader newly seen.
    fn notice(&mut self);
    /// The visible list's length and the id of its entry at an index (UpdateVisibleList walks
    /// it from the last).
    fn count(&self) -> usize;
    fn id_at(&self, i: usize) -> Option<u32>;
}

impl Own for Perception {
    fn entry(&self, id: u32) -> Option<Entry> {
        Perception::entry(self, id)
    }
    fn set_flags(&mut self, id: u32, flags: u8) {
        if let Some(e) = self.entry_mut(id) {
            e.flags = flags;
        }
    }
    fn add(&mut self, id: u32, seen: bool, heard: bool, field: u8, invisible: bool) {
        Perception::add(self, id, seen, heard, field, invisible)
    }
    fn remove(&mut self, id: u32) {
        Perception::remove(self, id)
    }
    fn rolled_at(&self) -> (u32, u32) {
        self.rolled_at
    }
    fn set_rolled_at(&mut self, at: (u32, u32)) {
        self.rolled_at = at;
    }
    fn set_roll(&mut self, i: usize, value: u8) {
        if let Some(r) = self.rolls.get_mut(i) {
            *r = value;
        }
    }
    fn rolls(&self) -> Option<[u8; 4]> {
        Some(self.rolls)
    }
    fn notice(&mut self) {
        self.noticed_player = 6000;
    }
    fn count(&self) -> usize {
        self.visible.len()
    }
    fn id_at(&self, i: usize) -> Option<u32> {
        self.visible.get(i).map(|e| e.id)
    }
}

/// What the update does to the rest of the server, in the game's order: tsl-sim's `Effects`
/// records it, the runtime replace mode does it through the game's functions.
pub trait Acts {
    /// ClearHostileActionsVersus(t) on `p`: `t` newly invisible to it.
    fn clear_hostile(&mut self, p: u32, t: u32);
    /// AddEventDeltaTime(0, 0, t, p, 10, CScriptEvent{type 1, integer 0 the kind, object 0 t}).
    fn event(&mut self, p: u32, t: u32, kind: i32);
    /// on `p` (a creature held in states 0x12 / 0x13 that perceives an enemy
    /// close by: the hold's effects removed). Err where it isn't modelled.
    fn held_fight(&mut self, p: u32, t: u32) -> Result<(), Declined>;
    /// UpdateVisibleList's CServerAIMaster = 1 (once it has an area).
    fn ai_master_flag(&mut self) {}
    /// UpdateVisibleList's last write, = 0: the creature's events no longer
    /// suppressed.
    fn release_events(&mut self, _p: u32) {}
}

impl Acts for Effects {
    fn clear_hostile(&mut self, p: u32, t: u32) {
        self.clear_hostile.push((p, t));
    }
    fn event(&mut self, p: u32, t: u32, kind: i32) {
        self.events.push((p, t, kind));
    }
    fn held_fight(&mut self, _p: u32, _t: u32) -> Result<(), Declined> {
        Err(Declined("a held creature's fight"))
    }
}

/// : blind (vision bit 0x10, or bit 8 without bit 2).
pub fn blind(vision: u8) -> bool {
    vision & 0x10 != 0 || (vision & 8 != 0 && vision & 2 == 0)
}

/// Something the code reaches that isn't modelled: the pair's update is left undone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Declined(pub &'static str);

/// What perception does besides the perceiver's own fields.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Effects {
    /// The events posted, in order: (perceiver, perceived, kind), each
    /// AddEventDeltaTime(0, 0, perceived, perceiver, 10, CScriptEvent{type 1, integer 0 the
    /// kind, object 0 the perceived}).
    pub events: Vec<(u32, u32, i32)>,
    /// ClearHostileActionsVersus(perceived) on the perceiver, (perceiver, perceived): a
    /// creature newly invisible to it.
    pub clear_hostile: Vec<(u32, u32)>,
    /// Pairs whose update was declined: (perceiver, perceived, why).
    pub declined: Vec<(u32, u32, &'static str)>,
    /// Pairs updated.
    pub updates: u32,
}

/// CSWSCreature::DoPerceptionUpdateOnCreature(target) on `p`, in the simulation:
/// `update_with` over its `Perception` and `Effects`. A declined pair leaves the list and the
/// effects as they were (the rolls stay made).
pub fn update_on_creature<S: Senses + ?Sized>(s: &S, p: u32, t: u32, state: &mut Perception, rand: &mut dyn FnMut() -> i32, fx: &mut Effects) -> Result<(), Declined> {
    let (visible, noticed) = (state.visible.clone(), state.noticed_player);
    let (events, cleared) = (fx.events.len(), fx.clear_hostile.len());
    match update_with(s, p, t, state, rand, fx) {
        Ok(updated) => {
            fx.updates += updated as u32;
            Ok(())
        }
        Err(e) => {
            (state.visible, state.noticed_player) = (visible, noticed);
            fx.events.truncate(events);
            fx.clear_hostile.truncate(cleared);
            Err(e)
        }
    }
}

/// CSWSCreature::DoPerceptionUpdateOnCreature(target) on `p`, step by step in the
/// game's order: the rolls when 20 s have passed, then (in an area, the target another
/// creature) line of sight and invisibility, the entry's invisible bit, the listen and spot
/// tests, the party rule, a held creature's fight, what changed (the losses' events), what
/// was gained (the new entry or bits, their events) and the notice. `rand` is the game's
/// rand. Ok(true) when the pair was tested; a decline can come after the invisible bit was
/// written (the caller puts it back or never declines there).
pub fn update_with<S, O, A>(s: &S, p: u32, t: u32, own: &mut O, rand: &mut dyn FnMut() -> i32, acts: &mut A) -> Result<bool, Declined>
where
    S: Senses + ?Sized,
    O: Own + ?Sized,
    A: Acts + ?Sized,
{
    if s.since(own.rolled_at()) > 19999 {
        if s.stealth_mode(p) == 1 {
            own.set_roll(0, (rand() % 10 + 11) as u8);
            own.set_roll(1, (rand() % 10 + 11) as u8);
        }
        let die = if matches!(s.detect_mode(p), 1 | 2) { 20 } else { 10 };
        own.set_roll(2, (rand() % die + 1) as u8);
        own.set_roll(3, (rand() % die + 1) as u8);
        own.set_rolled_at(s.now());
    }
    let Some(area) = s.area_of(p) else { return Ok(false) };
    if t == p {
        return Ok(false);
    }
    let range = perception_range(s, p)?;
    let (p_eyes, t_eyes) = (eyes(s.position(p), 1.5), eyes(s.position(t), 1.5));
    let blind_p = blind(s.vision(p));
    let (mut los, mut invisible) = (false, false);
    if s.area_of(t) == Some(area) {
        if p == s.player() {
            los = true;
        } else if {
            // The game's `(a < b) == (a == b)` idiom: within the range, or either NaN.
            #[allow(clippy::neg_cmp_op_on_partial_ord)]
            let within = !(squared(range) <= length2(sub(p_eyes, t_eyes)));
            within
        } || s.always_update(t)
        {
            los = s.line_of_sight(area, p_eyes, t_eyes, [p, t]).ok_or(Declined("line of sight"))?;
        }
        if s.player_in_area(area) || blind_p {
            invisible = true;
        }
    }
    if invisible && !blind_p {
        invisible = s.invisible(t, p).ok_or(Declined("GetInvisible"))?;
    }
    // The entry's invisible bit follows; newly invisible, the hostile actions go first.
    let entry = own.entry(t);
    if let Some(e) = entry
        && e.invisible() != invisible
    {
        if invisible {
            acts.clear_hostile(p, t);
        }
        own.set_flags(t, e.flags & !INVISIBLE | if invisible { INVISIBLE } else { 0 });
    }
    let (mut add, mut changed) = (false, false);
    let (mut seen, mut heard) = match entry {
        None => {
            let (seen, heard) = stealth_detection(s, own, p, t, los, invisible)?;
            add = if los { seen || heard } else { heard };
            (seen, heard)
        }
        Some(e) if !los => {
            if e.seen() {
                changed = true;
            }
            let (seen, heard) = stealth_detection(s, own, p, t, false, invisible)?;
            if heard {
                add = true;
            } else {
                changed = true;
            }
            (seen, heard)
        }
        Some(e) => {
            let (mut seen, mut heard) = (e.seen(), e.heard());
            if !e.seen() {
                (seen, heard) = stealth_detection(s, own, p, t, true, invisible)?;
                if (!e.heard() && heard) || seen {
                    add = true;
                }
            }
            if e.seen() && invisible {
                seen = false;
                changed = true;
            }
            if e.heard() && s.silenced(t) {
                heard = false;
                changed = true;
            }
            if invisible && (e.seen() || e.heard()) {
                changed = true;
            }
            (seen, heard)
        }
    };
    if s.both_in_client_party(p, t).ok_or(Declined("the client's party"))? {
        (invisible, seen, heard, changed, add) = (false, true, true, false, true);
    }
    // A creature held in states 0x12 / 0x13 that perceives a target of reputation 10 or below,
    // not in stealth mode, whose eyes are within a squared distance of 10, starts a fight.
    if matches!(s.held_state(p), 0x12 | 0x13) && (seen || heard) {
        let reputation = s.reputation(p, t).ok_or(Declined("a held creature's fight"))?;
        if reputation <= 10 && s.stealth_mode(t) != 1 {
            let d2 = length2(sub(p_eyes, t_eyes));
            if d2 <= 10.0 {
                acts.held_fight(p, t)?;
            }
        }
    }
    let suppressed = s.events_suppressed(p);
    if changed && let Some(e) = own.entry(t) {
        if e.heard() && !heard && !suppressed {
            acts.event(p, t, kind::INAUDIBLE);
        }
        if e.seen() && !seen && !suppressed {
            acts.event(p, t, kind::VANISHED);
        }
        own.set_flags(t, e.flags & !(HEARD | SEEN) | if heard { HEARD } else { 0 } | if seen { SEEN } else { 0 });
        if !heard && !seen && !invisible {
            own.remove(t);
        }
    }
    let mut noticed = false;
    if add {
        match own.entry(t) {
            None => {
                own.add(t, seen, heard, 0, invisible);
                if heard && !suppressed {
                    acts.event(p, t, kind::HEARD);
                }
                if seen && !suppressed {
                    noticed = true;
                    acts.event(p, t, kind::SEEN);
                }
            }
            Some(e) => {
                let mut flags = e.flags;
                if !e.seen() && seen {
                    noticed = true;
                    flags |= SEEN;
                    own.set_flags(t, flags);
                    if !suppressed {
                        acts.event(p, t, kind::SEEN);
                    }
                }
                if !e.heard() && heard {
                    flags |= HEARD;
                    own.set_flags(t, flags);
                    if !suppressed {
                        acts.event(p, t, kind::HEARD);
                    }
                }
            }
        }
    }
    if noticed && (s.stats_pc(t) || s.is_leader(t)) {
        own.notice();
    }
    Ok(true)
}

/// The larger of the spot and listen ranges (the listen range when it's larger or either is
/// NaN).
fn perception_range<S: Senses + ?Sized>(s: &S, p: u32) -> Result<f32, Declined> {
    let spot = s.spot_range(p).ok_or(Declined("the perception ranges"))?;
    let listen = s.listen_range(p).ok_or(Declined("the perception ranges"))?;
    Ok(if listen > spot || listen.is_nan() || spot.is_nan() { listen } else { spot })
}

/// DoStealthDetection: (seen, heard) - nothing for a target in another area; the
/// listen test, then with line of sight the spot test.
pub fn stealth_detection<S: Senses + ?Sized, O: Own + ?Sized>(s: &S, own: &O, p: u32, t: u32, los: bool, invisible: bool) -> Result<(bool, bool), Declined> {
    if s.area_of(p) != s.area_of(t) {
        return Ok((false, false));
    }
    let heard = listen_detection(s, own, p, t, invisible)?;
    let seen = los && spot_detection_with(s, own, p, t, invisible)?;
    Ok((seen, heard))
}

/// DoListenDetection: a silenced target is never heard. Invisible (or `p` blind)
/// it must be within `p`'s MaxAttackRange and its entry's listen field not 1. Then within the
/// listen range (eyes 1.5 up) it's heard - unless it has ranks in stealth and is in stealth
/// mode, where a skill check decides. (The walls between, which the code measures with two
/// more ClearLineOfSight calls, only move that check.) What the rules here don't make
/// (MaxAttackRange, the check) is the server's own test, or declined.
pub fn listen_detection<S: Senses + ?Sized, O: Own + ?Sized>(s: &S, own: &O, p: u32, t: u32, invisible: bool) -> Result<bool, Declined> {
    if s.silenced(t) {
        return Ok(false);
    }
    let dot = length2(sub(eyes(s.position(p), 1.5), eyes(s.position(t), 1.5)));
    if invisible || blind(s.vision(p)) {
        let Some(range) = s.max_attack_range(p, t) else {
            return s.listen_by_server(p, t, invisible).ok_or(Declined("MaxAttackRange"));
        };
        if squared(range) < dot {
            return Ok(false);
        }
        if own.entry(t).is_some_and(|e| e.flags >> 2 & 3 == 1) {
            return Ok(false);
        }
    }
    let listen = s.listen_range(p).ok_or(Declined("the perception ranges"))?;
    if squared(listen) < dot {
        return Ok(false);
    }
    if s.resolve_stealth_check() {
        return resolve_listen_check(s, own, p, t);
    }
    if let Some(heard) = s.listen_walls_by_server(p, t, invisible) {
        return Ok(heard);
    }
    match stealthy(s, p, t) {
        Ok(false) => Ok(true),
        Ok(true) => s.listen_by_server(p, t, invisible).ok_or(Declined("a listen check against stealth")),
        Err(e) => s.listen_by_server(p, t, invisible).ok_or(e),
    }
}

/// DoSpotDetection: never while blind or for an invisible target; within the spot
/// range (eyes 1.0 up) or always updated, it's seen with true seeing (vision bit 4), or unless
/// it has ranks in stealth and is in stealth mode (a skill check, whose result the game
/// broadcasts: the server's own test, or declined).
pub fn spot_detection<S: Senses + ?Sized>(s: &S, p: u32, t: u32, invisible: bool) -> Result<bool, Declined> {
    spot_detection_with(s, &NoOwn, p, t, invisible)
}

/// What a check reads of the perceiver where its own fields aren't at hand: nothing (the
/// senses answer its rolls).
struct NoOwn;

impl Own for NoOwn {
    fn entry(&self, _id: u32) -> Option<Entry> {
        None
    }
    fn set_flags(&mut self, _id: u32, _flags: u8) {}
    fn add(&mut self, _id: u32, _seen: bool, _heard: bool, _field: u8, _invisible: bool) {}
    fn remove(&mut self, _id: u32) {}
    fn rolled_at(&self) -> (u32, u32) {
        (0, 0)
    }
    fn set_rolled_at(&mut self, _at: (u32, u32)) {}
    fn set_roll(&mut self, _i: usize, _value: u8) {}
    fn notice(&mut self) {}
    fn count(&self) -> usize {
        0
    }
    fn id_at(&self, _i: usize) -> Option<u32> {
        None
    }
}

/// DoSpotDetection with the perceiver's own fields (its rolls, as the update drew them).
pub fn spot_detection_with<S: Senses + ?Sized, O: Own + ?Sized>(s: &S, own: &O, p: u32, t: u32, invisible: bool) -> Result<bool, Declined> {
    if blind(s.vision(p)) || invisible {
        return Ok(false);
    }
    let d2 = length2(sub(eyes(s.position(p), 1.0), eyes(s.position(t), 1.0)));
    let spot = s.spot_range(p).ok_or(Declined("the perception ranges"))?;
    if squared(spot) < d2 && !s.always_update(t) {
        return Ok(false);
    }
    if s.vision(p) & 4 != 0 {
        return Ok(true);
    }
    if s.resolve_stealth_check() {
        return resolve_spot_check(s, own, p, t);
    }
    match stealthy(s, p, t) {
        Ok(false) => Ok(true),
        Ok(true) => s.spot_by_server(p, t, invisible).ok_or(Declined("a spot check against stealth")),
        Err(e) => s.spot_by_server(p, t, invisible).ok_or(e),
    }
}

/// The perceiver as the checks read it, its rolls its own fields' (the update's draws).
fn perceiver_of<S: Senses + ?Sized, O: Own + ?Sized>(s: &S, own: &O, p: u32, t: u32) -> Result<stealth::Perceiver, Declined> {
    let mut perceiver = s.perceiver(p, t).ok_or(Declined("the stealth check's perceiver"))?;
    if let Some(rolls) = own.rolls() {
        perceiver.rolls = rolls;
    }
    Ok(perceiver)
}

/// DoListenDetection past the listen range, standalone (`stealth`): the walls (both
/// ClearLineOfSight calls, eyes 1.5 up, for every target in range; in an area flagged 1 or 2
/// the writes), then the check for a sneaking target.
fn resolve_listen_check<S: Senses + ?Sized, O: Own + ?Sized>(s: &S, own: &O, p: u32, t: u32) -> Result<bool, Declined> {
    let area = s.area_of(p).ok_or(Declined("the walls' area"))?;
    let (from, to) = (eyes(s.position(p), 1.5), eyes(s.position(t), 1.5));
    let leftovers = s.walls_leftovers(p);
    let there = s.walls_line(area, from, to, leftovers[0]).ok_or(Declined("the walls"))?;
    let back = s.walls_line(area, to, from, leftovers[1]).ok_or(Declined("the walls"))?;
    let walls = stealth::walls(there, back, leftovers, &|id| s.object_position(id));
    let (flags, listen_mod) = s.area_stealth(area).ok_or(Declined("the area's stealth fields"))?;
    let (modifier, writes) = stealth::walls_modifier(walls, flags);
    if writes && !s.walls_write(area, p, t) {
        return Err(Declined("the area's object"));
    }
    let target = s.sneaker(t, p).ok_or(Declined("the stealth check's target"))?;
    if !target.sneaking() {
        return Ok(true);
    }
    let perceiver = perceiver_of(s, own, p, t)?;
    Ok(stealth::listen_check(modifier, listen_mod, &perceiver, &target))
}

/// DoSpotDetection past true seeing, standalone: the check for a sneaking target, and the
/// message broadcast when it's seen.
fn resolve_spot_check<S: Senses + ?Sized, O: Own + ?Sized>(s: &S, own: &O, p: u32, t: u32) -> Result<bool, Declined> {
    let target = s.sneaker(t, p).ok_or(Declined("the stealth check's target"))?;
    if !target.sneaking() {
        return Ok(true);
    }
    let perceiver = perceiver_of(s, own, p, t)?;
    let spot = stealth::spot_check(&perceiver, &target);
    if let Some(message) = spot.message
        && let Some(by) = stealth::broadcast_by(&perceiver, &target)
    {
        s.broadcast(p, t, if by == stealth::BroadcastBy::Perceiver { p } else { t }, &message);
    }
    Ok(spot.seen)
}

/// Whether the target has ranks in stealth (versus `p`) and is in stealth mode: a skill check
/// decides then.
fn stealthy<S: Senses + ?Sized>(s: &S, p: u32, t: u32) -> Result<bool, Declined> {
    let rank = s.stealth_rank(t, p).ok_or(Declined("the stealth rank"))?;
    Ok(rank != 0 && s.stealth_mode(t) != 0)
}

/// CSWSCreature::UpdateVisibleList(mode) on `p` in the simulation:
/// `update_visible_list_with`, each pair through `update_on_creature` (a declined pair noted in
/// `fx.declined` and passed over; a declined walk noted against OBJECT_INVALID).
pub fn update_visible_list<S: Senses + ?Sized>(s: &S, p: u32, mode: u8, state: &mut Perception, rand: &mut dyn FnMut() -> i32, fx: &mut Effects) {
    if crate::ai_update::walk_prof_enabled() {
        crate::ai_update::WALK_PROF_DATA.with(|d| d.borrow_mut().uv_calls += 1);
    }
    let mut pair = |state: &mut Perception, fx: &mut Effects, t: u32| {
        if let Err(Declined(why)) = update_on_creature(s, p, t, state, rand, fx) {
            fx.declined.push((p, t, why));
        }
        Ok(())
    };
    if let Err(Declined(why)) = update_visible_list_with(s, p, mode, state, fx, &mut pair) {
        fx.declined.push((p, INVALID, why));
    }
}

pub fn update_visible_list_with<S, O, A>(s: &S, p: u32, mode: u8, own: &mut O, acts: &mut A, pair: &mut dyn FnMut(&mut O, &mut A, u32) -> Result<(), Declined>) -> Result<(), Declined>
where
    S: Senses + ?Sized,
    O: Own + ?Sized,
    A: Acts + ?Sized,
{
    let Some(area) = s.area_of(p) else {
        acts.release_events(p);
        return Ok(());
    };
    acts.ai_master_flag();
    if !s.pc_flag(p) && s.dead(p) {
        return Ok(());
    }
    let range = perception_range(s, p)?;
    let r2 = squared(range);
    let me = s.position(p);
    if mode == 1 {
        if !s.in_party(p)
            && let Some(party) = s.client_party()
        {
            for m in party {
                if !s.is_creature(m) {
                    continue;
                }
                if own.entry(m).is_some() || length2(sub(s.position(m), me)) <= r2 || s.always_update(m) {
                    pair(own, acts, m)?;
                }
            }
        }
        acts.release_events(p);
        return Ok(());
    }
    let wanted = |t: u32| mode == 0 || (mode == 2 && !s.in_party(t));
    let mut i = own.count();
    while i > 0 {
        i -= 1;
        let Some(id) = own.id_at(i) else { continue };
        if id == p {
            continue;
        }
        if !s.is_creature(id) {
            own.remove(id);
        } else if wanted(id) {
            pair(own, acts, id)?;
        }
    }
    let (low, high) = (r(w(me[0]) - w(range)), r(w(me[0]) + w(range)));
    let list = s.area_list(area);
    let from = match nearest::first_index_by_x(&list, low) {
        Some(Some(from)) => from,
        Some(None) => return Ok(()),
        None => return Err(Declined("the area's list")),
    };
    for placed in list.get(from..).unwrap_or_default() {
        let t = placed.id;
        if t == p || !s.is_creature(t) {
            continue;
        }
        let at = s.position(t);
        if high < at[0] {
            break;
        }
        if own.entry(t).is_none() && (length2(sub(at, me)) <= r2 || s.always_update(t)) && wanted(t) {
            pair(own, acts, t)?;
        }
    }
    acts.release_events(p);
    Ok(())
}

/// The perception blocks of SpawnInHeartbeatPerception for `p`, after its heartbeat:
///
/// - the party check, UpdateVisibleList(1), for a creature not yet spawned, or (with `ai` set:
/// AIUpdate's call) one outside the party whose interval has passed: the player's own (300 +
/// rand % 400 ms, rolled after), anyone else's 4 s. Both are counted from, which
/// nothing writes: the milliseconds of the day.
/// - the full update every 200 ms for the player character, 4 s for anyone else (or
/// not yet spawned), once the creature has an AI level or more than 149 of these passed
/// (the count goes back to rand % 50): UpdateVisibleList(0) for a party member, (2) for
/// anyone else - but not the first time after the creature was made - and
/// the time is kept. (Then an area without players puts a creature with an AI level
/// back to 0: not modelled, the simulation's area always has the player.)
#[allow(clippy::too_many_arguments)]
pub fn spawn_in<S: Senses + ?Sized>(s: &S, p: u32, ai: bool, spawned: bool, ai_level: usize, state: &mut Perception, rand: &mut dyn FnMut() -> i32, fx: &mut Effects) {
    let of_day = s.since((0, 0));
    let pc = s.pc_flag(p);
    if !spawned || (!s.in_party(p) && ai && ((pc && state.party_interval <= of_day) || (!pc && of_day > 3999))) {
        update_visible_list(s, p, 1, state, rand, fx);
        state.party_interval = (rand() % 400 + 300) as u32;
    }
    let since = s.since(state.last_update);
    if !spawned || (ai && ((pc && since > 199) || (!pc && since > 3999))) {
        state.update_count += 1;
        if ai_level != 0 || state.update_count > 149 || !spawned {
            state.update_count = rand() % 50;
            if state.last_update.1 != 0 || !spawned {
                update_visible_list(s, p, if s.in_party(p) { 0 } else { 2 }, state, rand, fx);
            }
            state.last_update = s.now();
        }
    }
}

// --- the simulation's senses ---------------------------------------------------------------------

/// The simulation as perception reads it: the area's creatures (tsl-world's), its walkmesh and
/// objects for line of sight, tsl-rules over `RulesView` for invisibility and the stealth rank.
///
/// Not modelled (each answered as if absent): combat, the
/// silence and vision effects, the held states, stealth
/// mode (tsl-world doesn't keep the StealthMode the GFF holds) and detect mode (which only picks
/// the rolls' die), MaxAttackRange (declined where reached).
pub struct SimSenses<'a> {
    server: &'a Server,
    area: &'a SimArea,
    view: std::cell::OnceCell<Option<RulesView<'a>>>,
}

impl<'a> SimSenses<'a> {
    pub fn new(server: &'a Server, area: &'a SimArea) -> SimSenses<'a> {
        SimSenses { server, area, view: std::cell::OnceCell::new() }
    }

    fn view(&self) -> Option<&RulesView<'a>> {
        self.view
            .get_or_init(|| {
                if crate::ai_update::walk_prof_enabled() {
                    crate::ai_update::WALK_PROF_DATA.with(|d| d.borrow_mut().views_built += 1);
                }
                let tables = self.server.rules.rule_tables.as_ref()?;
                let creatures = self.area.objects.values().filter_map(|t| if let Thing::Creature(c) = t { Some(&c.data) } else { None }).collect();
                let pc_level = globals::name_arg("G_PC_LEVEL").map(|n| self.server.globals.get(&n, globals::Kind::Number));
                let rules_server = RulesServer { pc_level, client_party: self.server.party.creatures.clone(), difficulty: self.server.rules.difficulty as u32, rand_seed: self.server.rand_seed, ..RulesServer::default() };
                Some(RulesView::new(tables, creatures, rules_server))
            })
            .as_ref()
    }

    fn creature(&self, id: u32) -> Option<&tsl_world::Creature> {
        self.area.creature(ObjectId(id)).map(|c| &c.data)
    }
}

impl Senses for SimSenses<'_> {
    fn is_creature(&self, id: u32) -> bool {
        self.creature(id).is_some()
    }

    fn area_of(&self, id: u32) -> Option<u32> {
        self.area.get(ObjectId(id)).map(|t| t.object().area.0).filter(|&a| a != INVALID)
    }

    fn position(&self, id: u32) -> Vec3 {
        self.area.get(ObjectId(id)).map_or([0.0; 3], |t| t.object().position())
    }

    fn spot_range(&self, id: u32) -> Option<f32> {
        self.creature(id).filter(|c| !c.ranges_pending).map(|c| f32::from_bits(c.primary_range))
    }

    fn listen_range(&self, id: u32) -> Option<f32> {
        self.creature(id).filter(|c| !c.ranges_pending).map(|c| f32::from_bits(c.secondary_range))
    }

    fn always_update(&self, id: u32) -> bool {
        self.creature(id).is_some_and(|c| c.force_always_update != 0)
    }

    fn silenced(&self, _id: u32) -> bool {
        false
    }

    fn vision(&self, _id: u32) -> u8 {
        0
    }

    fn held_state(&self, _id: u32) -> u8 {
        0
    }

    /// as LoadCreature left it (the sim's `Perception`).
    fn stealth_mode(&self, id: u32) -> u8 {
        self.server.state(id).map_or(0, |s| s.perception.stealth_mode)
    }

    /// GetDetectMode: 2 while the animation is 10000 and the mode isn't 1.
    fn detect_mode(&self, id: u32) -> u8 {
        let mode = self.server.state(id).map_or(DETECT_ON_LOAD, |s| s.perception.detect_mode);
        let animation = self.area.get(ObjectId(id)).map_or(0, |t| t.object().animation);
        if animation == 10000 && mode != 1 { 2 } else { mode }
    }

    fn in_party(&self, id: u32) -> bool {
        self.server.party.creatures.contains(&id)
    }

    fn pc_flag(&self, id: u32) -> bool {
        self.stats_pc(id)
    }

    fn stats_pc(&self, id: u32) -> bool {
        self.creature(id).is_some_and(|c| c.stats.is_pc != 0)
    }

    fn is_leader(&self, id: u32) -> bool {
        let p = &self.server.party;
        let npc_of = |id: u32| p.creatures.iter().position(|&c| c == id).and_then(|i| p.npcs.get(i).copied()).filter(|&n| n >= 0);
        let Some(mine) = npc_of(id) else { return false };
        // The table's leader: the save's PT_IS_LEADER member until the load's leader change
        // (CSWParty::SetLeader, after which the client's party answers), then the client
        // party's first slot (-1, the player, when it isn't a member).
        let leader = if p.client_ready {
            p.client_slots.first().and_then(|&l| npc_of(l))
        } else {
            p.table.as_ref().and_then(|t| t.members.iter().find(|m| m.is_leader).map(|m| m.npc as i32))
        };
        leader == Some(mine)
    }

    fn dead(&self, id: u32) -> bool {
        self.creature(id).is_some_and(|c| {
            let hp = (c.object.current_hp as u16).wrapping_add(c.object.bonus_hp as u16) as i16;
            c.party_member == 0 && !self.in_party(id) && crate::area::object_get_dead(hp, c.stats.is_pc != 0)
        })
    }

    /// GetPlayerCreatureId: the id of the player's game object
    /// (CSWSPlayer::GetGameObject), which SetGameObject makes the creature the player controls:
    /// the party's leader after a Tab or SetPartyLeader (CSWParty::SetLeader calls SetGameObject)
    /// the creature taken by SwitchPlayerCharacter (`Party::controlled_creature`), not the
    /// party's first creature.
    fn player(&self) -> u32 {
        self.server.party.controlled_creature()
    }

    /// CSWParty's characters in slot order (`Party::client_slots`: the members first and the
    /// player last as the load's AddCharacter put them, the leader first once SetLeader
    /// rotated them), which is the order a creature's party check tests them in; 601DAN's
    /// recording has an NPC hear and see the player and both members right after the load.
    fn client_party(&self) -> Option<Vec<u32>> {
        Some(self.server.party.client_slots.clone())
    }

    fn player_in_area(&self, area: u32) -> bool {
        self.area_of(self.player()) == Some(area)
    }

    fn invisible(&self, target: u32, viewer: u32) -> Option<bool> {
        use tsl_rules::Creatures;
        // Fast path: `tsl_rules::versus::invisible` only inspects EFFECT_INVISIBILITY (49) and
        // EFFECT_STEALTH (50) on `target`; skip building a full-area `RulesView` when absent.
        if self.server.rules.rule_tables.is_some()
            && let (Some(t), Some(_)) = (self.creature(target), self.creature(viewer))
            && !t.effects.iter().any(|e| e.kind == 49 || e.kind == 50)
        {
            return Some(false);
        }
        let view = self.view()?;
        let viewer = view.creature_object(ObjectId(viewer)).ok()??;
        tsl_rules::versus::invisible(view, ObjectId(target), viewer).ok()
    }

    fn stealth_rank(&self, target: u32, viewer: u32) -> Option<u8> {
        use tsl_rules::Creatures;
        let view = self.view()?;
        let versus = view.creature_object(ObjectId(viewer)).ok()??;
        let stats = view.creature_stats(ObjectId(target))?;
        tsl_rules::stats::skill_rank(view, stats, 2, Some(versus), false).ok()
    }

    /// MaxAttackRange(target, 0, 0) without a ranged weapon: DesiredAttackRange's 1.6 plus
    /// both appearance.2da HITRADIUS entries, plus 0.5. A ranged weapon's range (its base
    /// item's ) isn't read here (which baseitems.2da column fills it isn't established):
    /// None, declined.
    fn max_attack_range(&self, id: u32, target: u32) -> Option<f32> {
        use tsl_rules::{Creatures, Items};
        let view = self.view()?;
        let c = view.creature_object(ObjectId(id)).ok()??;
        let held = tsl_rules::combat::held(view, c, tsl_rules::stats::SLOT_RIGHT).ok()?;
        let weapon = match held {
            Some(item) => {
                let base = view.item_base(item).ok()??;
                let ranged = view.base_field(base, tsl_rules::BaseItemField::Ranged) as u8;
                if ranged > 0 {
                    return None;
                }
                Some(stealth::Weapon { ranged, max_range: 0.0 })
            }
            None => None,
        };
        let radius = |who: u32| {
            let row = self.creature(who)?.appearance.appearance_type as i32;
            // GetFLOATEntry writes its float on every path (a miss the table's default or 0)
            // and the sums add what the local holds, found or not.
            self.server.rules.float(Table::Appearance, row, "HITRADIUS").map(|(v, _)| v)
        };
        self.creature(target)?;
        stealth::max_attack_range(weapon, 0, || Some(stealth::desired_range(radius(id), radius(target))))
    }

    fn resolve_stealth_check(&self) -> bool {
        true
    }

    /// `walls_line`: the simulation holds one area, the creatures' own.
    fn walls_line(&self, _area: u32, from: Vec3, to: Vec3, _leftover: u32) -> Option<Option<stealth::Blocked>> {
        if crate::ai_update::walk_prof_enabled() {
            crate::ai_update::WALK_PROF_DATA.with(|d| d.borrow_mut().walls_calls += 1);
        }
        walls_line(self.area, from, to)
    }

    fn object_position(&self, id: u32) -> Option<Vec3> {
        self.area.get(ObjectId(id)).map(|t| t.object().position())
    }

    fn area_stealth(&self, _area: u32) -> Option<(u32, i32)> {
        let header = &self.server.area_header;
        Some((header.flags, header.mod_listen_check as i32))
    }

    /// The object is the area's own and nothing the simulation runs reads it: the writes
    /// are made nowhere.
    fn walls_write(&self, _area: u32, _p: u32, _t: u32) -> bool {
        true
    }

    /// Not modelled: running and combat as off; the client object
    /// is the player's creature's.
    fn perceiver(&self, p: u32, t: u32) -> Option<stealth::Perceiver> {
        use tsl_rules::Creatures;
        let c = self.creature(p)?;
        let view = self.view()?;
        let versus = view.creature_object(ObjectId(t)).ok()??;
        let stats = view.creature_stats(ObjectId(p))?;
        let awareness = tsl_rules::stats::skill_rank(view, stats, 3, Some(versus), false).ok()? as i8;
        Some(stealth::Perceiver {
            position: c.object.position(),
            orientation: c.object.orientation(),
            rolls: self.server.state(p).map_or([0; 4], |s| s.perception.rolls),
            awareness,
            detect_mode: self.detect_mode(p),
            running: false,
            in_combat: false,
            animation: c.object.animation as u16,
            blind_spot: f32::from_bits(c.stats.blind_spot),
            client: p == self.player(),
        })
    }

    fn sneaker(&self, t: u32, p: u32) -> Option<stealth::Target> {
        let c = self.creature(t)?;
        Some(stealth::Target {
            position: c.object.position(),
            rolls: self.server.state(t).map_or([0; 4], |s| s.perception.rolls),
            stealth_rank: self.stealth_rank(t, p)? as i8,
            stealth_mode: self.stealth_mode(t),
            animation: c.object.animation as u16,
            creature_size: c.creature_size as i32,
            client: t == self.player(),
        })
    }

    /// The simulation has no clients to tell.
    fn broadcast(&self, _p: u32, _t: u32, _by: u32, _message: &stealth::Message) {}

    /// The simulation holds one area: the creatures' own.
    fn line_of_sight(&self, _area: u32, from: Vec3, to: Vec3, ignore: [u32; 2]) -> Option<bool> {
        if crate::ai_update::walk_prof_enabled() {
            crate::ai_update::WALK_PROF_DATA.with(|d| d.borrow_mut().los_calls += 1);
        }
        line_of_sight(self.area, &self.server.rules, from, to, ignore)
    }

    fn area_list(&self, _area: u32) -> Vec<Placed> {
        self.area.list.iter().map(|id| Placed { id: id.0, at: self.area.get(*id).map(|t| t.object().position()) }).collect()
    }

    fn now(&self) -> (u32, u32) {
        self.server.clock.world_time().unwrap_or((0, 0))
    }

    fn since(&self, then: (u32, u32)) -> u32 {
        self.server.clock.since(then)
    }
}

/// DoListenDetection's CSWSArea::ClearLineOfSight(from, to, &hit, &object, OBJECT_INVALID
/// OBJECT_INVALID, 0, 0): tsl-walkmesh's `clear_line_of_sight_whole`
/// nothing ignored (OBJECT_INVALID is no object), not in list mode, the rooms only when no
/// object was in the way. A door or placeable in the way writes the report's stop and the last
/// object; with none, the room face nearest `from` ( runs the room loop whenever
/// NoNonWalkPolysDetailed came back clear; the 8th argument only decides the rooms after an
/// object) writes its point and leaves the object local alone. None where a walkmesh can't be
/// read.
pub fn walls_line(area: &SimArea, from: Vec3, to: Vec3) -> Option<Option<stealth::Blocked>> {
    let los = tsl_walkmesh::clear_line_of_sight_whole(&area.walkmesh, area, from, to, Vec::new(), None, false).ok()?;
    if los.clear {
        return Some(None);
    }
    Some(Some(stealth::Blocked { point: los.point?, object: los.blocker }))
}

/// CSWSArea::ClearLineOfSight(from, to,.., ignoring two objects, list mode 1, rooms only when
/// the objects are clear) == 1, as DoPerceptionUpdateOnCreature calls it: the doors
/// and placeables between the heights of the ends, 0.001 wide (tsl-walkmesh's list mode, a door
/// whose BlockSight is 0 seen through), then the rooms (tsl-walkmesh's ClearLineOfSight). None
/// where a door's BlockSight can't be read (the game would read an uninitialized local) or a
/// walkmesh can't.
pub fn line_of_sight(area: &SimArea, rules: &dyn Rules, from: Vec3, to: Vec3, ignore: [u32; 2]) -> Option<bool> {
    let (min_z, max_z) = if to[2] <= from[2] { (to[2], from[2]) } else { (from[2], to[2]) };
    // Both ignored ids are objects (their AsSWSObject isn't null).
    let mut ignored: Vec<u32> = ignore.iter().copied().filter(|&id| area.get(ObjectId(id)).is_some()).collect();
    let see_through = |id: u32| -> tsl_walkmesh::Checked<Option<bool>> {
        let Some(Thing::Door(door)) = area.get(ObjectId(id)) else { return Ok(None) };
        let (table, row) = if door.appearance == 0 { (Table::GenericDoors, door.generic_type) } else { (Table::DoorTypes, door.appearance) };
        match rules.int(table, row as i32, "BlockSight") {
            Some((Some(block), _)) => Ok(Some(block == 0)),
            _ => Err(tsl_walkmesh::Bad),
        }
    };
    let (clear, _) = tsl_walkmesh::no_non_walk_polys_listed(area, from, to, min_z, max_z, f32::from_bits(0x3a83_126f), &mut ignored, None, &see_through).ok()?;
    if !clear {
        return Some(false);
    }
    let (clear, _) = tsl_walkmesh::clear_line_of_sight(&area.walkmesh, from, to, true, None).ok()?;
    Some(clear)
}

// --- in the simulation ---------------------------------------------------------------------------

/// Runs `f` on the creature's perception over the simulation's senses, with the server's rand
/// seed, then posts the events it raised.
fn with_senses(runner: &mut Runner, id: u32, f: impl FnOnce(&SimSenses, &mut Perception, &mut dyn FnMut() -> i32, &mut Effects)) -> Effects {
    let mut fx = Effects::default();
    if runner.server.area.as_ref().and_then(|a| a.creature(ObjectId(id))).is_none() {
        return fx;
    }
    let mut state = std::mem::take(&mut runner.server.state_mut(id).perception);
    // The creature's modes stay readable through the senses while its state is out.
    let placeholder = &mut runner.server.state_mut(id).perception;
    (placeholder.stealth_mode, placeholder.detect_mode) = (state.stealth_mode, state.detect_mode);
    state.with_self(id);
    let mut seed = runner.server.rand_seed;
    if let Some(area) = runner.server.area.as_ref() {
        let senses = SimSenses::new(&runner.server, area);
        let mut rand = || {
            let (next, v) = tsl_nwscript::commands::random::rand_step(seed);
            seed = next;
            v
        };
        f(&senses, &mut state, &mut rand, &mut fx);
    }
    runner.server.rand_seed = seed;
    runner.server.state_mut(id).perception = state;
    for &(p, t, k) in &fx.events {
        runner.signal(t, p, ScriptEvent { integers: vec![k], objects: vec![t], ..ScriptEvent::new(script_event::PERCEPTION) });
    }
    // A creature newly invisible to the perceiver: ClearHostileActionsVersus(it) on the
    // perceiver's queue (tsl-combat's state.rs), after the update here where the game does it
    // before the entry's flags change (nothing in between reads the queue).
    for &(p, t) in &fx.clear_hostile {
        crate::combat::clear_hostile_actions_versus(runner, p, Some(t));
    }
    fx
}

fn perception_trace() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("TSL_PERCEPTION_TRACE").is_some())
}

/// The perception blocks of a creature's SpawnInHeartbeatPerception (`spawn_in`), in the
/// simulation: `ai` for AIUpdate's call, `spawned` as the creature was before it.
pub fn on_spawn_in(runner: &mut Runner, id: u32, ai: bool, spawned: bool) -> Effects {
    let t0 = crate::ai_update::walk_prof_enabled().then(std::time::Instant::now);
    let level = runner.server.ai.levels.get(&id).copied().unwrap_or(0);
    if perception_trace() && runner.server.party.creatures.contains(&id) {
        let st = runner.server.state(id).map(|s| (s.perception.last_update, s.perception.update_count, s.perception.party_interval));
        eprintln!("perception: SpawnInHeartbeatPerception of party member {id:#x} at {:?}: ai {ai} spawned {spawned} AI level {level}, last update / update count / party interval {st:?}", runner.now());
    }
    let fx = with_senses(runner, id, |s, state, rand, fx| spawn_in(s, id, ai, spawned, level, state, rand, fx));
    if let Some(t0) = t0 {
        crate::ai_update::WALK_PROF_DATA.with(|d| d.borrow_mut().percep_ns += t0.elapsed().as_nanos() as u64);
    }
    fx
}

/// UpdateVisibleList(mode) on a creature, in the simulation.
pub fn update(runner: &mut Runner, id: u32, mode: u8) -> Effects {
    let fx = with_senses(runner, id, |s, state, rand, fx| update_visible_list(s, id, mode, state, rand, fx));
    // TSL_PERCEPTION_TRACE: each visible-list update, what it tested and what it left undone (and why).
    if perception_trace() {
        eprintln!("perception: UpdateVisibleList({mode}) of {id:#x} at {:?}: {} pairs tested, events {:x?}, declined {:x?}", runner.now(), fx.updates, fx.events, fx.declined);
    }
    fx
}

/// For a replay without frames: the game ran `script` for the creature with no perception event
/// queued here. If it's the creature's OnNotice, the creature's AIUpdate must have updated its
/// visible list since: that update runs now (a creature outside the party its party check and
/// then its full update, mode 2; a party member mode 0), queuing the events it raises.
pub fn catch_up(runner: &mut Runner, id: u32, script: &str) -> Option<Effects> {
    let c = runner.server.area.as_ref()?.creature(ObjectId(id))?;
    if c.data.scripts[1].is_empty() || !c.data.scripts[1].eq_ignore_ascii_case(script.as_bytes()) {
        return None;
    }
    let fx = refresh(runner, id);
    if perception_trace() {
        eprintln!("perception: catch-up {id:#x} at {}: events {:x?} declined {:x?} list {:x?}", runner.now().1, fx.events, fx.declined, runner.server.state(id).map(|s| s.perception.visible.iter().map(|e| (e.id, e.flags)).collect::<Vec<_>>()));
    }
    Some(fx)
}

/// The update an AIUpdate would have made of a creature's visible list by now, run now (a
/// creature outside the party its party check and then its full update, mode 2; a party member
/// mode 0), queuing the events it raises.
pub fn refresh(runner: &mut Runner, id: u32) -> Effects {
    if runner.server.party.creatures.contains(&id) {
        return update(runner, id, 0);
    }
    let mut fx = update(runner, id, 1);
    let more = update(runner, id, 2);
    fx.events.extend(more.events);
    fx.clear_hostile.extend(more.clear_hostile);
    fx.declined.extend(more.declined);
    fx.updates += more.updates;
    fx
}

/// A saved GIT's creatures' StealthMode as LoadCreature takes it: SetActivity(1
/// the byte) turns stealth mode on for 1 only (any other value leaves it off). (DetectMode is
/// read and ignored: SetActivity(2, 1, 0) puts every creature in detect mode, `DETECT_ON_LOAD`.)
/// The party's characters, loaded from module.ifo and the availnpc files, aren't read here.
pub fn load_modes(server: &mut Server, git: &dyn tsl_world::gff::Reader) {
    let Some(top) = git.top_level() else { return };
    let Some(list) = git.list(top, b"Creature List") else { return };
    for i in 0..git.list_count(&list) {
        let Some(c) = git.list_element(&list, i) else { continue };
        let (found, id) = git.dword(c, "ObjectId", INVALID);
        if !found {
            continue;
        }
        let (_, mode) = git.byte(c, "StealthMode", 0);
        let on = u8::from(mode == 1);
        let perception = &mut server.state_mut(id).perception;
        perception.stealth_mode = on;
        perception.detect_mode = DETECT_ON_LOAD;
        if let Some(Thing::Creature(cr)) = server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(id))) {
            cr.data.set_field(tsl_world::creature_new::STEALTH_MODE, 1, u32::from(on));
            let act = cr.data.field(tsl_world::creature_new::ACTIVITIES, 4);
            let next = if on != 0 { act | 1 } else { act & !1 };
            cr.data.set_field(tsl_world::creature_new::ACTIVITIES, 4, next);
        }
    }
}

/// A saved GIT's creatures' PerceptionList (ReadStatsFromGff reads it), into their lists.
pub fn load_saved_lists(server: &mut Server, git: &dyn tsl_world::gff::Reader) {
    let Some(top) = git.top_level() else { return };
    let Some(list) = git.list(top, b"Creature List") else { return };
    for i in 0..git.list_count(&list) {
        let Some(c) = git.list_element(&list, i) else { continue };
        let (found, id) = git.dword(c, "ObjectId", INVALID);
        if found {
            load_saved_list(server, id, git, c);
        }
    }
}

/// A saved creature's PerceptionList (its struct `s` in `gff`: a GIT's, the player's in
/// module.ifo, a member's availnpcN.utc), into the list of the creature it became.
///
/// Not called by the loads (`RESTORE_SAVED_LISTS`): the recordings show every creature's
/// list empty at its first update after a load - a module entered from its cached state
/// raises heard and seen events in the area list's x order for the very creatures its saved
/// lists already held, and the party's members hear and see each other anew - so whatever
/// clears the restored list (RemoveFromArea's ClearVisibleList, from the loader's re-add?)
/// leaves nothing of it. The loader stays for the runtime to confirm the mechanism against.
pub fn load_saved_list(server: &mut Server, id: u32, gff: &dyn tsl_world::gff::Reader, s: u32) {
    let Some(saved) = gff.list(s, b"PerceptionList") else { return };
    let mut entries = Vec::new();
    for k in 0..gff.list_count(&saved) {
        let Some(e) = gff.list_element(&saved, k) else { continue };
        let (_, object) = gff.dword(e, "ObjectId", 0);
        let (_, data) = gff.byte(e, "PerceptionData", 0);
        entries.push((object, data));
    }
    server.state_mut(id).perception.with_self(id).load(&entries);
}

/// Whether the loads restore saved PerceptionLists (see `load_saved_list`).
pub const RESTORE_SAVED_LISTS: bool = false;

// --- the engine functions ------------------------------------------------------------------------

/// The simulation's creatures as the perception handlers read them.
struct SimPerceptions<'a>(&'a Runner);

impl Perceptions for SimPerceptions<'_> {
    fn records(&self, id: u32) -> Option<Option<Records>> {
        let k = self.0.object_kind(id)?;
        if k != object_kind::CREATURE {
            return Some(None);
        }
        Some(Some(self.0.server.state(id).map_or(Records::NONE, |s| s.perception.records)))
    }

    fn visible_flags(&self, perceiver: u32, target: u32) -> Option<Option<u8>> {
        if self.0.object_kind(perceiver) != Some(object_kind::CREATURE) {
            return Some(None);
        }
        let entry = self.0.server.state(perceiver).and_then(|s| s.perception.entry(target));
        // The constructor's entry for itself, before anything touched the list.
        let own = (perceiver == target).then_some(SEEN | HEARD);
        Some(Some(entry.map(|e| e.flags).or(own).unwrap_or(0)))
    }
}

/// The perception routines, answered; None for another routine.
pub fn answer(runner: &Runner, routine: &str, caller: u32, args: &[Value]) -> Option<HostAnswer> {
    use tsl_nwscript::commands::perception::Last;
    let object = |i: usize| args.iter().filter_map(|a| if let Value::Object(v) = a { Some(*v) } else { None }).nth(i);
    let p = SimPerceptions(runner);
    let int = |v: i32| HostAnswer::Push(vec![Value::Int(v)]);
    Some(match routine {
        "GetLastPerceived" => match commands::last_perceived(&p, caller) {
            Some(id) => HostAnswer::Push(vec![Value::Object(id)]),
            None => HostAnswer::NotModelled("GetLastPerceived without a caller"),
        },
        "GetLastPerceptionHeard" => int(commands::last_perception(&p, caller, Last::Heard)),
        "GetLastPerceptionSeen" => int(commands::last_perception(&p, caller, Last::Seen)),
        "GetLastPerceptionInaudible" => int(commands::last_perception(&p, caller, Last::Inaudible)),
        "GetLastPerceptionVanished" => int(commands::last_perception(&p, caller, Last::Vanished)),
        "GetObjectSeen" | "GetObjectHeard" => {
            let flag = if routine == "GetObjectSeen" { SEEN } else { HEARD };
            match (object(0), object(1)) {
                (Some(target), Some(source)) => int(commands::object_perceived(&p, target, source, flag)?),
                _ => return None,
            }
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// Creatures standing on an open plain, everyone in sight of everyone.
    #[derive(Default)]
    struct Plain {
        at: HashMap<u32, Vec3>,
        party: Vec<u32>,
        player: u32,
        stealthy: Vec<u32>,
        invisible: Vec<u32>,
        walls: bool,
        now: (u32, u32),
        held: u8,
        reputation: Option<i32>,
        suppressed: bool,
        by_server: Option<bool>,
        /// The stealth checks standalone: the area's ModListenCheck and flags, what meets both
        /// walls lines, a sneaker's stealth mode (0 for 1), and what the checks did.
        use_full_rules: bool,
        area_listen: i32,
        flags: u32,
        blocked: Option<stealth::Blocked>,
        mode: u8,
        writes: std::cell::Cell<u32>,
        sent: std::cell::RefCell<Vec<(u32, u32, u32, stealth::Message)>>,
    }

    impl Senses for Plain {
        fn is_creature(&self, id: u32) -> bool {
            self.at.contains_key(&id)
        }
        fn area_of(&self, id: u32) -> Option<u32> {
            self.at.contains_key(&id).then_some(1)
        }
        fn position(&self, id: u32) -> Vec3 {
            self.at[&id]
        }
        fn spot_range(&self, _: u32) -> Option<f32> {
            Some(20.0)
        }
        fn listen_range(&self, _: u32) -> Option<f32> {
            Some(10.0)
        }
        fn always_update(&self, _: u32) -> bool {
            false
        }
        fn silenced(&self, _: u32) -> bool {
            false
        }
        fn vision(&self, _: u32) -> u8 {
            0
        }
        fn held_state(&self, _: u32) -> u8 {
            self.held
        }
        fn stealth_mode(&self, id: u32) -> u8 {
            if self.stealthy.contains(&id) { self.mode.max(1) } else { 0 }
        }
        fn detect_mode(&self, _: u32) -> u8 {
            0
        }
        fn in_party(&self, id: u32) -> bool {
            self.party.contains(&id)
        }
        fn pc_flag(&self, id: u32) -> bool {
            id == self.player
        }
        fn stats_pc(&self, id: u32) -> bool {
            id == self.player
        }
        fn is_leader(&self, id: u32) -> bool {
            id == self.player
        }
        fn dead(&self, _: u32) -> bool {
            false
        }
        fn player(&self) -> u32 {
            self.player
        }
        fn client_party(&self) -> Option<Vec<u32>> {
            Some(self.party.clone())
        }
        fn player_in_area(&self, _: u32) -> bool {
            true
        }
        fn invisible(&self, target: u32, _: u32) -> Option<bool> {
            Some(self.invisible.contains(&target))
        }
        fn stealth_rank(&self, target: u32, _: u32) -> Option<u8> {
            Some(if self.stealthy.contains(&target) { 5 } else { 0 })
        }
        fn max_attack_range(&self, _: u32, _: u32) -> Option<f32> {
            None
        }
        fn line_of_sight(&self, _: u32, _: Vec3, _: Vec3, _: [u32; 2]) -> Option<bool> {
            Some(!self.walls)
        }
        fn area_list(&self, _: u32) -> Vec<Placed> {
            let mut list: Vec<Placed> = self.at.iter().map(|(&id, &at)| Placed { id, at: Some(at) }).collect();
            list.sort_by(|a, b| a.at.unwrap()[0].total_cmp(&b.at.unwrap()[0]));
            list
        }
        fn now(&self) -> (u32, u32) {
            self.now
        }
        fn since(&self, then: (u32, u32)) -> u32 {
            self.now.1.saturating_sub(then.1)
        }
        fn events_suppressed(&self, _: u32) -> bool {
            self.suppressed
        }
        fn reputation(&self, _: u32, _: u32) -> Option<i32> {
            self.reputation
        }
        fn listen_by_server(&self, _: u32, _: u32, _: bool) -> Option<bool> {
            self.by_server
        }
        fn spot_by_server(&self, _: u32, _: u32, _: bool) -> Option<bool> {
            self.by_server
        }
        fn resolve_stealth_check(&self) -> bool {
            self.use_full_rules
        }
        fn walls_line(&self, _: u32, _: Vec3, _: Vec3, _: u32) -> Option<Option<stealth::Blocked>> {
            Some(self.blocked)
        }
        fn area_stealth(&self, _: u32) -> Option<(u32, i32)> {
            Some((self.flags, self.area_listen))
        }
        fn walls_write(&self, _: u32, _: u32, _: u32) -> bool {
            self.writes.set(self.writes.get() + 1);
            true
        }
        /// Facing +x, Awareness 4, standing (animation 10000), no client object.
        fn perceiver(&self, p: u32, _: u32) -> Option<stealth::Perceiver> {
            Some(stealth::Perceiver { position: self.at[&p], orientation: [1.0, 0.0, 0.0], rolls: [0; 4], awareness: 4, detect_mode: 0, running: false, in_combat: false, animation: 10000, blind_spot: 120.0, client: p == self.player })
        }
        /// Rolls 12 and 13, walking (0x2712), size 3.
        fn sneaker(&self, t: u32, p: u32) -> Option<stealth::Target> {
            Some(stealth::Target { position: self.at[&t], rolls: [12, 13, 0, 0], stealth_rank: self.stealth_rank(t, p)? as i8, stealth_mode: self.stealth_mode(t), animation: 0x2712, creature_size: 3, client: t == self.player })
        }
        fn broadcast(&self, p: u32, t: u32, by: u32, message: &stealth::Message) {
            self.sent.borrow_mut().push((p, t, by, *message));
        }
    }

    /// The acts in order, a held creature's fight among them (as the runtime replacement makes
    /// them).
    #[derive(Default)]
    struct Done(Vec<String>);

    impl Acts for Done {
        fn clear_hostile(&mut self, p: u32, t: u32) {
            self.0.push(format!("clear {p} {t}"));
        }
        fn event(&mut self, p: u32, t: u32, kind: i32) {
            self.0.push(format!("event {p} {t} {kind}"));
        }
        fn held_fight(&mut self, p: u32, _: u32) -> Result<(), Declined> {
            self.0.push(format!("fight {p}"));
            Ok(())
        }
    }

    fn no_rand() -> impl FnMut() -> i32 {
        let mut seed = 1u32;
        move || {
            let (next, v) = tsl_nwscript::commands::random::rand_step(seed);
            seed = next;
            v
        }
    }

    fn plain() -> Plain {
        let mut at = HashMap::new();
        at.insert(10, [0.0, 0.0, 0.0]); // the guard
        at.insert(20, [5.0, 0.0, 0.0]); // the player, within 10 m
        at.insert(30, [15.0, 0.0, 0.0]); // a member, seen (20 m) but not heard (10 m)
        at.insert(40, [30.0, 0.0, 0.0]); // far away
        Plain { at, party: vec![20, 30], player: 20, now: (1, 50_000), ..Plain::default() }
    }

    #[test]
    fn a_guard_hears_and_sees_whoever_is_in_range() {
        let s = plain();
        let mut state = Perception::default();
        let mut fx = Effects::default();
        update_visible_list(&s, 10, 1, &mut state, &mut no_rand(), &mut fx);
        // The party check: the player heard then seen, the member seen only.
        assert_eq!(fx.events, [(10, 20, kind::HEARD), (10, 20, kind::SEEN), (10, 30, kind::SEEN)]);
        assert_eq!(state.visible, [Entry { id: 20, flags: SEEN | HEARD }, Entry { id: 30, flags: SEEN }]);
        assert_eq!(state.noticed_player, 6000, "the player character was newly seen");
        // Mode 2 passes over party members it already has entries for: nothing changes.
        let mut again = Effects::default();
        update_visible_list(&s, 10, 2, &mut state, &mut no_rand(), &mut again);
        assert_eq!(again.events, []);
        // Mode 0 updates them; a wall now: the player still heard, no longer seen.
        let walled = Plain { walls: true, ..plain() };
        let mut fx = Effects::default();
        update_visible_list(&walled, 10, 0, &mut state, &mut no_rand(), &mut fx);
        assert_eq!(fx.events, [(10, 30, kind::VANISHED), (10, 20, kind::VANISHED)], "from the last entry down");
        assert_eq!(state.visible, [Entry { id: 20, flags: HEARD }], "the member, neither seen nor heard, is gone");
    }

    /// The guard (10) and the sneaking player (20) 5 m off with the checks standalone. The guard's
    /// rolls come from rand seeded 1: 41 and 18467, d10 (not in detect mode): 2 and 8.
    /// Listening (stealth mode 1): 0 walls - rank 5 - roll 13 + Awareness 4/2 + roll 8 + the
    /// area's A + 5 (the guard standing) - 1 (5 m in thirds) = A - 4: heard from A = 5. Spotting:
    /// -5 - 12 + 2 + 2 + 5 = -8: never.
    #[test]
    fn implemented_stealth_checks() {
        let sneaking = |area_listen: i32| Plain { use_full_rules: true, stealthy: vec![20], area_listen, ..plain() };
        let run = |s: &Plain| {
            let mut state = Perception::default();
            let mut fx = Effects::default();
            update_on_creature(s, 10, 20, &mut state, &mut no_rand(), &mut fx).unwrap();
            assert_eq!(state.rolls, [0, 0, 2, 8]);
            (fx.events, state.entry(20))
        };
        assert_eq!(run(&sneaking(4)), (vec![], None));
        assert_eq!(run(&sneaking(5)), (vec![(10, 20, kind::HEARD)], Some(Entry { id: 20, flags: HEARD })));
        assert!(sneaking(5).sent.borrow().is_empty(), "nothing spotted, nothing sent");
        // Stealth mode 2: neither rank nor roll counts. Spotting: 2 + 2 + 5 = 9, seen, and
        // the message goes out on the target (the player has the client object).
        let s = Plain { mode: 2, ..sneaking(0) };
        assert_eq!(run(&s).0, [(10, 20, kind::HEARD), (10, 20, kind::SEEN)]);
        assert_eq!(*s.sent.borrow(), [(10, 20, 20, [1, 2, 12, 2, 0, 5, 0, 0, 0, 0, 0])]);
        // The same object in the way both ways: 0.16 of walls. Unflagged, sqrt 0.4 is 0 metres
        // in an area flagged 1, the writes and -2 (heard from A = 7).
        let door = Some(stealth::Blocked { point: [2.0, 0.0, 1.5], object: Some(0x99) });
        assert_eq!(run(&Plain { blocked: door, ..sneaking(5) }).0, [(10, 20, kind::HEARD)]);
        let flagged = |a: i32| Plain { blocked: door, flags: 1, ..sneaking(a) };
        assert_eq!(run(&flagged(6)).0, []);
        assert_eq!(run(&flagged(7)).0, [(10, 20, kind::HEARD)]);
        let s = flagged(6);
        run(&s);
        assert_eq!(s.writes.get(), 1, "written whatever the check");
        // Not standalone: the server's own test, or declined, as before.
        let s = Plain { stealthy: vec![20], ..plain() };
        update_on_creature(&s, 10, 20, &mut Perception::default(), &mut no_rand(), &mut Effects::default()).unwrap_err();
    }

    /// DoListenDetection's walls calls pass 0 as ClearLineOfSight's 8th argument, which only
    /// spares the rooms after an object met the line: with no door or placeable in the way the
    /// room loop runs, so a room face's front blocks the walls ray. tsl-walkmesh's
    /// two rooms: the wall at x = 7 faces -x. There (5 -> 7.5 at 2.5 up) it meets the wall at
    /// (7, 3, 2.5), the object local untouched; back it's clear. The walls are then that point's
    /// squared distance from the origin (64.25, the leftovers no object's id): 8 whole metres
    /// -40 unflagged.
    #[test]
    fn room_faces_block_the_walls() {
        let area = SimArea::new(tsl_world::Area::new(ObjectId(1)), tsl_walkmesh::test_mesh::two_rooms());
        let (from, to) = ([5.0, 3.0, 2.5], [7.5, 3.0, 2.5]);
        let there = walls_line(&area, from, to).unwrap().expect("the wall's front meets the line");
        assert_eq!(there.object, None, "no object written");
        assert!(there.point.iter().zip([7.0, 3.0, 2.5]).all(|(a, b)| (a - b).abs() < 1e-4), "{:?}", there.point);
        assert_eq!(walls_line(&area, to, from), Some(None), "the wall's back lets the line through");
        let walls = stealth::walls(Some(there), None, stealth::STACK_LEFTOVERS, &|_| None);
        assert!((walls - 64.25).abs() < 1e-3, "{walls}");
        assert_eq!(stealth::walls_modifier(walls, 0), (-40, false));
        // Nothing between: clear both ways, no walls.
        assert_eq!(walls_line(&area, [5.0, 3.0, 2.5], [6.5, 3.0, 2.5]), Some(None));
    }

    #[test]
    fn party_members_always_perceive_each_other() {
        let s = Plain { walls: true, ..plain() };
        let mut state = Perception::default();
        let mut fx = Effects::default();
        // The member far from the player, behind walls: still heard and seen.
        update_visible_list(&s, 30, 0, &mut state, &mut no_rand(), &mut fx);
        assert_eq!(fx.events, [(30, 20, kind::HEARD), (30, 20, kind::SEEN)]);
    }

    #[test]
    fn stealth_and_invisibility() {
        // A stealthy player in range: the checks aren't modelled.
        let s = Plain { stealthy: vec![20], ..plain() };
        let mut state = Perception::default();
        let mut fx = Effects::default();
        update_on_creature(&s, 10, 20, &mut state, &mut no_rand(), &mut fx).unwrap_err();
        assert!(state.visible.is_empty() && fx.events.is_empty(), "nothing changes for a declined pair");
        // An invisible one: not seen; hearing it needs MaxAttackRange (declined).
        let s = Plain { invisible: vec![20], ..plain() };
        assert_eq!(update_on_creature(&s, 10, 20, &mut state, &mut no_rand(), &mut fx), Err(Declined("MaxAttackRange")));
        // Out of listening range but seen, then turning invisible: the entry stays (invisible),
        // the hostile actions are cleared and it vanishes.
        let s = plain();
        update_on_creature(&s, 10, 30, &mut state, &mut no_rand(), &mut fx).unwrap();
        assert_eq!(state.entry(30), Some(Entry { id: 30, flags: SEEN }));
        let s = Plain { invisible: vec![30], ..plain() };
        let mut fx = Effects::default();
        update_on_creature(&s, 10, 30, &mut state, &mut no_rand(), &mut fx).unwrap();
        assert_eq!(fx.events, [(10, 30, kind::VANISHED)]);
        assert_eq!(fx.clear_hostile, [(10, 30)]);
        assert_eq!(state.entry(30), Some(Entry { id: 30, flags: INVISIBLE }));
    }

    #[test]
    fn the_rolls_come_every_twenty_seconds() {
        let s = plain();
        let mut state = Perception::default();
        let mut calls = 0;
        let mut rand = || {
            calls += 1;
            7
        };
        let mut fx = Effects::default();
        update_on_creature(&s, 10, 10, &mut state, &mut rand, &mut fx).unwrap();
        assert_eq!((state.rolls, state.rolled_at), ([0, 0, 8, 8], (1, 50_000)), "not in stealth mode: two rolls");
        update_on_creature(&s, 10, 10, &mut state, &mut rand, &mut fx).unwrap();
        assert_eq!(calls, 2, "not again within 20 s");
    }

    #[test]
    fn a_new_entry_posts_heard_then_seen_an_old_one_seen_then_heard() {
        // No entry: AddToVisibleList, then HEARD and SEEN.
        let s = plain();
        let mut state = Perception::default();
        let mut fx = Effects::default();
        update_on_creature(&s, 10, 20, &mut state, &mut no_rand(), &mut fx).unwrap();
        assert_eq!(fx.events, [(10, 20, kind::HEARD), (10, 20, kind::SEEN)]);
        // An entry kept only for its invisible bit, the target visible again: the bit goes,
        // the entry is tested anew and takes SEEN then HEARD.
        let mut state = Perception { visible: vec![Entry { id: 20, flags: INVISIBLE }], ..Perception::default() };
        let mut fx = Effects::default();
        update_on_creature(&s, 10, 20, &mut state, &mut no_rand(), &mut fx).unwrap();
        assert_eq!(fx.events, [(10, 20, kind::SEEN), (10, 20, kind::HEARD)]);
        assert_eq!(state.entry(20), Some(Entry { id: 20, flags: SEEN | HEARD }));
        assert!(fx.clear_hostile.is_empty(), "only a newly invisible target clears the hostile actions");
    }

    #[test]
    fn an_entry_out_of_sight_loses_seen_and_keeps_heard() {
        // Seen and heard, then a wall: the listen test alone - VANISHED, still heard.
        let s = Plain { walls: true, ..plain() };
        let mut state = Perception { visible: vec![Entry { id: 20, flags: SEEN | HEARD | 0x04 }], ..Perception::default() };
        let mut fx = Effects::default();
        update_on_creature(&s, 10, 20, &mut state, &mut no_rand(), &mut fx).unwrap();
        assert_eq!(fx.events, [(10, 20, kind::VANISHED)]);
        assert_eq!(state.entry(20), Some(Entry { id: 20, flags: HEARD | 0x04 }), "the listen field stays");
        // Out of hearing too (the member at 15 m): no INAUDIBLE for what wasn't heard; the
        // entry goes.
        let mut state = Perception { visible: vec![Entry { id: 30, flags: SEEN }], ..Perception::default() };
        let mut fx = Effects::default();
        update_on_creature(&s, 10, 30, &mut state, &mut no_rand(), &mut fx).unwrap();
        assert_eq!(fx.events, [(10, 30, kind::VANISHED)]);
        assert_eq!(state.entry(30), None);
    }

    #[test]
    fn suppressed_events_still_change_the_list() {
        let s = Plain { suppressed: true, ..plain() };
        let mut state = Perception::default();
        let mut fx = Effects::default();
        update_on_creature(&s, 10, 20, &mut state, &mut no_rand(), &mut fx).unwrap();
        assert!(fx.events.is_empty());
        assert_eq!(state.entry(20), Some(Entry { id: 20, flags: SEEN | HEARD }));
        assert_eq!(state.noticed_player, 0, "a new entry's notice comes with its SEEN event");
        // An entry newly seen notices the player whether or not the event is posted.
        let mut state = Perception { visible: vec![Entry { id: 20, flags: HEARD }], ..Perception::default() };
        update_on_creature(&s, 10, 20, &mut state, &mut no_rand(), &mut fx).unwrap();
        assert_eq!(state.noticed_player, 6000);
    }

    #[test]
    fn a_held_creature_fights_what_it_perceives_close_by() {
        let mut close = plain();
        close.at.insert(20, [3.0, 0.0, 0.0]);
        let s = Plain { held: 0x12, reputation: Some(0), ..close };
        let mut state = Perception::default();
        let mut done = Done::default();
        update_with(&s, 10, 20, &mut state, &mut no_rand(), &mut done).unwrap();
        assert_eq!(done.0, ["fight 10", "event 10 20 0", "event 10 20 2"], "the fight comes before the writes");
        // A squared distance over 10 (5 m), or a friend (reputation 11 and up): no fight.
        for (at, reputation) in [([5.0, 0.0, 0.0], 0), ([3.0, 0.0, 0.0], 11)] {
            let mut s = Plain { held: 0x13, reputation: Some(reputation), ..plain() };
            s.at.insert(20, at);
            let mut done = Done::default();
            update_with(&s, 10, 20, &mut Perception::default(), &mut no_rand(), &mut done).unwrap();
            assert!(!done.0.iter().any(|d| d.starts_with("fight")), "{at:?} {reputation}");
        }
        // The simulation doesn't model the fight: the pair is declined and nothing changes.
        let mut close = plain();
        close.at.insert(20, [3.0, 0.0, 0.0]);
        let s = Plain { held: 0x12, reputation: Some(0), ..close };
        let mut state = Perception::default();
        let mut fx = Effects::default();
        assert_eq!(update_on_creature(&s, 10, 20, &mut state, &mut no_rand(), &mut fx), Err(Declined("a held creature's fight")));
        assert!(state.visible.is_empty() && fx.events.is_empty());
    }

    #[test]
    fn the_server_answers_what_the_rules_dont() {
        // A stealthy player: the server's own listen and spot tests (here: not perceived).
        let s = Plain { stealthy: vec![20], by_server: Some(false), ..plain() };
        let mut state = Perception::default();
        let mut fx = Effects::default();
        update_on_creature(&s, 10, 20, &mut state, &mut no_rand(), &mut fx).unwrap();
        assert!(state.visible.is_empty() && fx.events.is_empty());
        // An invisible one: MaxAttackRange's test is the server's too.
        let s = Plain { invisible: vec![20], by_server: Some(true), ..plain() };
        update_on_creature(&s, 10, 20, &mut state, &mut no_rand(), &mut fx).unwrap();
        assert_eq!(fx.events, [(10, 20, kind::HEARD)], "heard, never seen while invisible");
        assert_eq!(state.entry(20), Some(Entry { id: 20, flags: HEARD | INVISIBLE }));
    }

    #[test]
    fn a_declined_pair_puts_the_invisible_bit_back() {
        // Seen, then invisible: the bit is written and the hostile actions cleared before the
        // listen test (behind a wall: an entry out of sight is tested again), which
        // MaxAttackRange stops - all of it put back.
        let s = Plain { invisible: vec![20], walls: true, ..plain() };
        let mut state = Perception { visible: vec![Entry { id: 20, flags: SEEN | HEARD }], ..Perception::default() };
        let mut done = Done::default();
        assert_eq!(update_with(&s, 10, 20, &mut state.clone(), &mut no_rand(), &mut done), Err(Declined("MaxAttackRange")));
        assert_eq!(done.0, ["clear 10 20"], "in the game's order: the hostile actions first");
        let mut fx = Effects::default();
        assert_eq!(update_on_creature(&s, 10, 20, &mut state, &mut no_rand(), &mut fx), Err(Declined("MaxAttackRange")));
        assert_eq!(state.entry(20), Some(Entry { id: 20, flags: SEEN | HEARD }));
        assert!(fx.clear_hostile.is_empty());
    }

    #[test]
    fn the_rolls_take_the_games_draws_in_order() {
        // In stealth mode two rolls of 11..=20, then two of 1..=10 (1..=20 in detect mode).
        let s = Plain { stealthy: vec![10], ..plain() };
        let mut state = Perception::default();
        let mut draws = [12, 25, 7, 39].into_iter();
        let mut rand = || draws.next().unwrap_or(0);
        update_on_creature(&s, 10, 10, &mut state, &mut rand, &mut Effects::default()).unwrap();
        assert_eq!(state.rolls, [13, 16, 8, 10]);
    }

    #[test]
    fn saved_lists_load_as_the_game_reads_them() {
        let mut p = Perception::default();
        // seen, heard, the listen field's low bit, invisible.
        p.load(&[(5, 0b0001), (6, 0b0110), (7, 0b1000), (5, 0b0010)]);
        assert_eq!(p.visible, [Entry { id: 5, flags: SEEN }, Entry { id: 6, flags: HEARD | 0x04 }, Entry { id: 7, flags: INVISIBLE }]);
    }
}
