//! The scene census: the measure every later
//! package of the render client is gated by. With `TSL_SCENE_CENSUS=1` it says, once a second of game time, which
//! objects of the server's area the scene does not draw, which instances it keeps wrongly and which stand away
//! from the server's object. It measures and changes nothing: no frame, no scene and no simulation state is
//! touched, and with the variable unset nothing here runs.
//!
//! **The reference is the area set**: every creature, door and placeable of the server's current area that is not
//! destroyed (a DestroyObject takes it out of the area's list). It does not depend on the rule the server uses to
//! decide what it sends, so a rule that hides too much shows up as lost objects. Each object of the set
//! without a visible instance gets one reason:
//!
//! * `range`: a door or placeable beyond the viewer's range (the larger of its spot and listen distances, 250 m for a
//! viewer that is not a creature, tsl-net's `visible::range`), the range printed. the engine sends it no 'A'.
//! * `unseen`: a creature the viewer's (the controlled creature's) visible list holds without bits 0 and 1, or has no
//! entry for, where an update of that list would not change it either.
//! * `declined`: the simulation's perception declined the pair (`Effects::declined`: a stealth rank or something else it
//! does not model); asked by running the viewer's full update on a copy of its list, which changes nothing.
//! * `not perceived yet`: the viewer's list was never brought up to date (`last_update` still 0), or an update of it
//! would see the creature and none was made (the switched-to creature without the PC flag gets one every 4 s).
//! * `sent not drawn`: the engine would send it (a LUO in the SimPlayer's list, read from `ClientState`; where client
//! updates are off, rule over the same values: a party member or the viewer's own creature always, a
//! creature the list holds with bit 0 or 1, a door or placeable in range) and it has no visible instance. Under the
//! match path nothing is sent, so there it counts the objects the engine would send that today's path does not draw
//! (a made object has no scene instance).
//!
//! *Stale*: a visible instance the viewer holds for an object that is not in the set (it was destroyed, or is not in
//! this area). *Moved*: a visible instance more than 1.0 m (creature) or 0.01 m (door, placeable) from the server's
//! object. Only states held 1.5 s or more are counted (a made object waits up to 200 ms plus one frame for its update
//! a state is timed from the census that first saw it, so it counts from the third census on at the earliest).
//!
//! The viewer gives `drawn(server_id) -> Option<(instance, position, visible)>` (the instance it shows the object by
//! where that is, whether it is drawn) and the ids it holds instances for (`held`). From PlaySim's maps today; from
//! the RenderClient under messages. The log lines start `ui: scene census:`; tools/playthrough.py parses them and
//! tools/test_playthrough.py checks that the text it reads is still in this file.

use std::collections::{BTreeMap, HashMap, HashSet};

use tsl_net::schedule::visible::{distance_squared, range, range_squared};
use tsl_sim::Thing;
use tsl_sim::perception::{Effects, Senses, SimSenses, update_visible_list};
use tsl_sim::script::Runner;
use tsl_world::ObjectId;

/// Game seconds between two censuses.
pub const PERIOD: f64 = 1.0;
/// A state counts once it has been held this long (game seconds).
pub const SETTLE: f64 = 1.5;
/// How far a creature's instance may stand from the server's creature, in metres.
pub const CREATURE_MOVED: f32 = 1.0;
/// The same for a door or placeable.
pub const OBJECT_MOVED: f32 = 0.01;

/// `TSL_SCENE_CENSUS` set to anything but empty or 0.
pub fn enabled() -> bool {
    std::env::var("TSL_SCENE_CENSUS").is_ok_and(|v| !v.is_empty() && v != "0")
}

/// What the viewer gives for a server object: the instance it is shown by, its position and whether it is drawn.
pub type Drawn = (usize, [f32; 3], bool);

/// The viewer's side: `drawn(server id)`.
pub type DrawnFn<'a> = &'a dyn Fn(u32) -> Option<Drawn>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Creature,
    Door,
    Placeable,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Creature => "creature",
            Kind::Door => "door",
            Kind::Placeable => "placeable",
        }
    }
}

/// What an update of the viewer's visible list would say of a creature (asked on a copy).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Probe {
    /// Not asked (a door or placeable, or a creature the list already holds).
    NotAsked,
    /// The update leaves it without bit 0 and 1.
    Unseen,
    /// The update gives it bit 0 or 1: the list is behind.
    WouldSee,
    /// The simulation's perception declined the pair (or the whole walk).
    Declined(&'static str),
}

/// One object of the area set, with what the reasons read.
#[derive(Clone, Debug, PartialEq)]
pub struct Obj {
    pub id: u32,
    pub kind: Kind,
    pub tag: String,
    pub position: [f32; 3],
    /// (a creature's ForceAlwaysUpdate; the world keeps none for a door or placeable).
    pub always: bool,
    /// A creature the party shares or the viewer's own: always sent.
    pub shared: bool,
    /// The flags byte of the viewer's visible-list entry for it (a creature), None for no entry.
    pub flags: Option<u8>,
    pub probe: Probe,
}

/// The viewer: the creature the player controls.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewer {
    pub id: u32,
    pub position: [f32; 3],
    /// The larger of its spot and listen distances.
    pub range: f32,
    /// Its visible list was brought up to date at least once (`last_update` is not 0).
    pub updated: bool,
}

/// The server as the census reads it, once per census.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    /// The module and the area's id: a change of either starts the census again (ids repeat in every module).
    pub module: String,
    pub area: u32,
    pub objects: Vec<Obj>,
    pub viewer: Option<Viewer>,
    /// The ids of the SimPlayer's last-update list; None while client updates are off.
    pub luos: Option<HashSet<u32>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sent {
    /// A LUO is held: the client was sent its 'A'.
    Luo,
    /// the game's rule has it visible (no LUO to read: the match path, or the visit has not reached it).
    Rule,
}

/// Why an object of the set has no visible instance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reason {
    Range { distance: f32, range: f32 },
    Unseen,
    Declined(&'static str),
    Unperceived { never: bool },
    SentNotDrawn(Sent),
}

impl Reason {
    fn class(&self) -> u8 {
        match self {
            Reason::Range { .. } => 0,
            Reason::Unseen => 1,
            Reason::Declined(_) => 2,
            Reason::Unperceived { .. } => 3,
            Reason::SentNotDrawn(_) => 4,
        }
    }

    fn name(&self) -> &'static str {
        ["range", "unseen", "declined", "not perceived yet", "sent not drawn"][self.class() as usize]
    }

    fn detail(&self, o: &Obj) -> String {
        match *self {
            Reason::Range { distance, range } => format!("{distance:.2} m from the viewer, range {range:.2} m"),
            Reason::Unseen => match o.flags {
                Some(f) => format!("the viewer's list holds it with flags {f:#x}, neither seen nor heard"),
                None => "the viewer's list has no entry for it".to_string(),
            },
            Reason::Declined(why) => format!("the simulation's perception declined the pair: {why}"),
            Reason::Unperceived { never: true } => "the viewer's list was never brought up to date".to_string(),
            Reason::Unperceived { never: false } => "an update of the viewer's list would show it and none was made".to_string(),
            Reason::SentNotDrawn(Sent::Luo) => "a last-update object is held for it".to_string(),
            Reason::SentNotDrawn(Sent::Rule) => "the game's rule has it visible, no last-update object is held".to_string(),
        }
    }
}

/// answer for the viewer's player, over the values the snapshot holds (tsl-net's
/// `schedule::visible::visible` for a viewer in its area): a creature the viewer shares or is, or one its list holds
/// with bit 0 or 1; a door or placeable in range or always sent.
fn expected_net_sends(o: &Obj, v: Option<&Viewer>) -> bool {
    match o.kind {
        Kind::Creature => v.is_some() && (o.shared || o.flags.is_some_and(|f| f & 3 != 0)),
        _ => {
            let (at, r) = v.map_or(([0.0; 3], range(None)), |v| (v.position, v.range));
            o.always || v.is_none() || range_squared(r) >= distance_squared(o.position, at)
        }
    }
}

/// Why `o`, which has no visible instance, has none (the module comment's table).
pub fn reason(o: &Obj, snap: &Snapshot) -> Reason {
    let v = snap.viewer.as_ref();
    if snap.luos.as_ref().is_some_and(|l| l.contains(&o.id)) {
        return Reason::SentNotDrawn(Sent::Luo);
    }
    if expected_net_sends(o, v) {
        return Reason::SentNotDrawn(Sent::Rule);
    }
    match o.kind {
        Kind::Creature => match o.probe {
            Probe::Declined(why) => Reason::Declined(why),
            Probe::WouldSee => Reason::Unperceived { never: false },
            _ if v.is_some_and(|v| !v.updated) => Reason::Unperceived { never: true },
            _ if v.is_none() => Reason::Unperceived { never: true },
            _ => Reason::Unseen,
        },
        _ => {
            let (at, r) = v.map_or(([0.0; 3], range(None)), |v| (v.position, v.range));
            Reason::Range { distance: distance_squared(o.position, at).sqrt(), range: r }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Col {
    Lost(u8),
    Stale,
    Moved,
}

/// The census's memory: the clock, what each (object, column) state has been held since, the tags last seen.
#[derive(Default)]
pub struct Census {
    clock: f64,
    next: f64,
    module: String,
    area: u32,
    since: HashMap<(u32, Col), f64>,
    seen: HashMap<u32, (Kind, String)>,
    /// How many censuses were taken.
    pub taken: u32,
}

fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

impl Census {
    pub fn new() -> Census {
        Census { next: PERIOD, ..Census::default() }
    }

    /// One frame's `dt` game seconds on; once a period has passed, the census over `snapshot` (a closure, called only
    /// then): the header line and a line per object in a lost, stale or moved column that has been held 1.5 s.
    pub fn frame(&mut self, dt: f64, snapshot: impl FnOnce() -> Option<Snapshot>, drawn: DrawnFn, held: &[u32], hidden: usize) -> Vec<String> {
        self.clock += dt;
        // The frames' times add up in f64: 90 frames of 1/30 s are 3 s to within rounding.
        if self.clock + 1e-9 < self.next {
            return Vec::new();
        }
        while self.next <= self.clock + 1e-9 {
            self.next += PERIOD;
        }
        match snapshot() {
            Some(s) => self.take(&s, drawn, held, hidden),
            None => Vec::new(),
        }
    }

    /// The census at the current clock.
    pub fn take(&mut self, snap: &Snapshot, drawn: DrawnFn, held: &[u32], hidden: usize) -> Vec<String> {
        if snap.module != self.module || snap.area != self.area {
            self.since.clear();
            self.seen.clear();
            self.module.clone_from(&snap.module);
            self.area = snap.area;
        }
        self.taken += 1;
        let mut now: BTreeMap<(Col, u32), String> = BTreeMap::new();
        let mut set: HashSet<u32> = HashSet::new();
        let (mut drawn_n, mut sent_n) = (0usize, 0usize);
        for o in &snap.objects {
            set.insert(o.id);
            self.seen.insert(o.id, (o.kind, o.tag.clone()));
            if snap.luos.as_ref().is_some_and(|l| l.contains(&o.id)) {
                sent_n += 1;
            }
            match drawn(o.id) {
                Some((instance, at, true)) => {
                    drawn_n += 1;
                    let limit = if o.kind == Kind::Creature { CREATURE_MOVED } else { OBJECT_MOVED };
                    let apart = dist(at, o.position);
                    if apart > limit {
                        now.insert(
                            (Col::Moved, o.id),
                            format!(
                                "moved: {} {:#x} \"{}\" (scene instance {instance} at {:.3},{:.3},{:.3}; the server's at {:.3},{:.3},{:.3}: {apart:.2} m apart, over the {limit} m limit)",
                                o.kind.name(),
                                o.id,
                                o.tag,
                                at[0],
                                at[1],
                                at[2],
                                o.position[0],
                                o.position[1],
                                o.position[2]
                            ),
                        );
                    }
                }
                _ => {
                    let r = reason(o, snap);
                    now.insert((Col::Lost(r.class()), o.id), format!("lost {}: {} {:#x} \"{}\" ({})", r.name(), o.kind.name(), o.id, o.tag, r.detail(o)));
                }
            }
        }
        for &id in held {
            if set.contains(&id) {
                continue;
            }
            if let Some((instance, at, true)) = drawn(id) {
                let (kind, tag) = self.seen.get(&id).map_or(("object", ""), |(k, t)| (k.name(), t.as_str()));
                now.insert(
                    (Col::Stale, id),
                    format!("stale: {kind} {id:#x} \"{tag}\" (scene instance {instance} at {:.3},{:.3},{:.3} is drawn; the server's area has no such object)", at[0], at[1], at[2]),
                );
            }
        }
        // States: the ones no longer true are forgotten, a new one starts now; a state counts from 1.5 s.
        self.since.retain(|(id, col), _| now.contains_key(&(*col, *id)));
        let mut counts = [0u32; 5];
        let (mut stale, mut moved) = (0u32, 0u32);
        let mut lines = Vec::new();
        for ((col, id), text) in &now {
            let since = *self.since.entry((*id, *col)).or_insert(self.clock);
            if self.clock - since < SETTLE - 1e-9 {
                continue;
            }
            match col {
                Col::Lost(c) => counts[*c as usize] += 1,
                Col::Stale => stale += 1,
                Col::Moved => moved += 1,
            }
            lines.push(format!("ui: scene census: {text}"));
        }
        let sent = if snap.luos.is_some() { format!(", sent {sent_n}") } else { String::new() };
        let head = format!(
            "ui: scene census: area {}, drawn {drawn_n}{sent}; lost: range {}, unseen {}, declined {}, not perceived yet {}, sent not drawn {}; stale {stale}; moved {moved}; hidden {hidden}",
            snap.objects.len(),
            counts[0],
            counts[1],
            counts[2],
            counts[3],
            counts[4]
        );
        let mut out = vec![head];
        out.extend(lines);
        out
    }
}

/// The server as the census reads it (module comment): the area's creatures, doors and placeables, the viewer's
/// range and list, and what an update of that list would do, asked on a copy. None without a module's area.
pub fn snapshot(runner: &Runner) -> Option<Snapshot> {
    let server = &runner.server;
    let area = server.area.as_ref()?;
    let viewer_id = server.party.controlled_creature();
    let viewer_creature = area.creature(ObjectId(viewer_id));
    let senses = SimSenses::new(server, area);
    let state = server.state(viewer_id);
    let list: HashMap<u32, u8> = state.map(|s| s.perception.visible.iter().map(|e| (e.id, e.flags)).collect()).unwrap_or_default();
    // The viewer's range as client_party_order reads it (load.rs): the player's 250 and 20 until its ranges are read.
    let viewer = viewer_creature.map(|c| {
        let (spot, listen) = if c.data.ranges_pending { (250.0, 20.0) } else { (f32::from_bits(c.data.primary_range) as f64, f32::from_bits(c.data.secondary_range) as f64) };
        Viewer { id: viewer_id, position: c.data.object.position(), range: range(Some((spot, listen))), updated: state.is_some_and(|s| s.perception.last_update != (0, 0)) }
    });
    // The viewer's full update on a copy of its list: which creatures it would show, which pairs the simulation declines.
    let (mut would, mut declined, mut walk_declined) = (HashSet::new(), HashMap::new(), None);
    if let (Some(s), Some(_)) = (state, viewer_creature) {
        let mut copy = s.perception.clone();
        copy.with_self(viewer_id);
        let mut seed = server.rand_seed;
        let mut rand = || {
            let (next, v) = tsl_nwscript::commands::random::rand_step(seed);
            seed = next;
            v
        };
        let mut fx = Effects::default();
        update_visible_list(&senses, viewer_id, if senses.in_party(viewer_id) { 0 } else { 2 }, &mut copy, &mut rand, &mut fx);
        would = copy.visible.iter().filter(|e| e.flags & 3 != 0).map(|e| e.id).collect::<HashSet<u32>>();
        for (_, t, why) in fx.declined {
            if t == tsl_nwscript::commands::INVALID {
                walk_declined = Some(why);
            } else {
                declined.insert(t, why);
            }
        }
    }
    let mut objects = Vec::new();
    for &id in &area.list {
        let Some(thing) = area.get(id) else { continue };
        let (kind, object) = match thing {
            Thing::Creature(c) => (Kind::Creature, &c.data.object),
            Thing::Door(d) => (Kind::Door, &d.object),
            Thing::Placeable(p) => (Kind::Placeable, &p.object),
            _ => continue,
        };
        let creature = area.creature(id);
        let flags = (kind == Kind::Creature).then(|| list.get(&id.0).copied()).flatten();
        let probe = if kind != Kind::Creature || flags.is_some_and(|f| f & 3 != 0) {
            Probe::NotAsked
        } else if let Some(&why) = declined.get(&id.0) {
            Probe::Declined(why)
        } else if let Some(why) = walk_declined {
            Probe::Declined(why)
        } else if would.contains(&id.0) {
            Probe::WouldSee
        } else {
            Probe::Unseen
        };
        objects.push(Obj {
            id: id.0,
            kind,
            tag: String::from_utf8_lossy(&object.tag).into_owned(),
            position: object.position(),
            always: creature.is_some_and(|c| c.data.force_always_update != 0),
            shared: kind == Kind::Creature && (id.0 == viewer_id || server.party.creatures.contains(&id.0)),
            flags,
            probe,
        });
    }
    let luos = runner.client_state().map(|c| c.player.luos.iter().map(|l| l.luo.id).collect());
    Some(Snapshot { module: server.module.name.to_ascii_lowercase(), area: server.area_id(), objects, viewer, luos })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obj(id: u32, kind: Kind, tag: &str, at: [f32; 3]) -> Obj {
        Obj { id, kind, tag: tag.into(), position: at, always: false, shared: false, flags: None, probe: Probe::NotAsked }
    }

    fn viewer() -> Viewer {
        Viewer { id: 1, position: [0.0; 3], range: 20.0, updated: true }
    }

    fn lines_of(c: &mut Census, snap: &Snapshot, drawn: DrawnFn, held: &[u32]) -> Vec<String> {
        c.take(snap, drawn, held, 0)
    }

    /// A made creature (no instance), a destroyed one (an instance), one moved 2 m: the three lines and the counts, and
    /// nothing is counted before the state has been held 1.5 s.
    #[test]
    fn made_destroyed_and_moved() {
        let mut made = obj(0x7f00_0010, Kind::Creature, "made", [3.0, 0.0, 0.0]);
        made.flags = Some(1);
        let moved = obj(0x7f00_0011, Kind::Creature, "moved", [5.0, 5.0, 0.0]);
        let snap = Snapshot { module: "101per".into(), area: 1, objects: vec![made, moved], viewer: Some(viewer()), luos: None };
        let drawn = |id: u32| match id {
            0x7f00_0011 => Some((7, [7.0, 5.0, 0.0], true)),
            0x7f00_0012 => Some((8, [1.0, 1.0, 0.0], true)),
            _ => None,
        };
        let held = [0x7f00_0011, 0x7f00_0012];
        let mut c = Census::new();
        // The creature the server destroyed was in the set once: its tag is known.
        let mut before = snap.clone();
        before.objects.push(obj(0x7f00_0012, Kind::Creature, "gone", [1.0, 1.0, 0.0]));
        c.clock = 1.0;
        let first = lines_of(&mut c, &before, &drawn, &held);
        assert_eq!(first.len(), 1, "nothing counted at the first census: {first:?}");
        assert!(first[0].starts_with("ui: scene census: area 3, drawn 2; lost: range 0, unseen 0, declined 0, not perceived yet 0, sent not drawn 0; stale 0; moved 0; hidden 0"), "{}", first[0]);
        c.clock = 2.0;
        let second = lines_of(&mut c, &snap, &drawn, &held);
        assert_eq!(second.len(), 1, "held 1.0 s is not 1.5 s: {second:?}");
        c.clock = 3.0;
        let again = lines_of(&mut c, &snap, &drawn, &held);
        assert_eq!(again.len(), 3, "the stale instance has been held 1.0 s: {again:?}");
        c.clock = 4.0;
        let third = lines_of(&mut c, &snap, &drawn, &held);
        assert_eq!(third.len(), 4, "{third:?}");
        assert_eq!(third[0], "ui: scene census: area 2, drawn 1; lost: range 0, unseen 0, declined 0, not perceived yet 0, sent not drawn 1; stale 1; moved 1; hidden 0");
        assert!(third[1].starts_with("ui: scene census: lost sent not drawn: creature 0x7f000010 \"made\" ("), "{}", third[1]);
        assert!(third[2].starts_with("ui: scene census: stale: creature 0x7f000012 \"gone\" (scene instance 8"), "{}", third[2]);
        assert!(third[3].starts_with("ui: scene census: moved: creature 0x7f000011 \"moved\" (scene instance 7"), "{}", third[3]);
        assert!(third[3].contains("2.00 m apart"), "{}", third[3]);
    }

    #[test]
    fn a_door_moves_by_a_centimetre_and_a_creature_by_a_metre() {
        let door = obj(2, Kind::Door, "door", [10.0, 0.0, 0.0]);
        let guard = obj(3, Kind::Creature, "guard", [1.0, 1.0, 0.0]);
        let snap = Snapshot { module: "m".into(), area: 1, objects: vec![door, guard], viewer: Some(viewer()), luos: None };
        // 0.5 cm: inside the door's limit; 0.9 m: inside the creature's.
        let ok = |id: u32| Some((id as usize, if id == 2 { [10.005, 0.0, 0.0] } else { [1.9, 1.0, 0.0] }, true));
        let mut c = Census::new();
        c.clock = 10.0;
        assert!(lines_of(&mut c, &snap, &ok, &[]).iter().all(|l| !l.contains("moved:")));
        c.clock = 12.0;
        assert!(lines_of(&mut c, &snap, &ok, &[])[0].contains("moved 0"));
        // 2 cm and 1.1 m: both over.
        let far = |id: u32| Some((id as usize, if id == 2 { [10.02, 0.0, 0.0] } else { [2.1, 1.0, 0.0] }, true));
        c.clock = 13.0;
        lines_of(&mut c, &snap, &far, &[]);
        c.clock = 15.0;
        let l = lines_of(&mut c, &snap, &far, &[]);
        assert!(l[0].contains("moved 2"), "{l:?}");
    }

    #[test]
    fn the_reasons() {
        let mut v = viewer();
        let door_far = obj(10, Kind::Door, "far", [30.0, 0.0, 0.0]);
        let door_near = obj(11, Kind::Door, "near", [5.0, 0.0, 0.0]);
        let mut unseen = obj(12, Kind::Creature, "unseen", [50.0, 0.0, 0.0]);
        unseen.flags = Some(0);
        unseen.probe = Probe::Unseen;
        let mut declined = obj(13, Kind::Creature, "declined", [8.0, 0.0, 0.0]);
        declined.probe = Probe::Declined("the stealth rank");
        let mut behind = obj(14, Kind::Creature, "behind", [8.0, 0.0, 0.0]);
        behind.probe = Probe::WouldSee;
        let mut snap = Snapshot { module: "m".into(), area: 1, objects: vec![door_far.clone(), door_near.clone(), unseen.clone(), declined.clone(), behind.clone()], viewer: Some(v), luos: None };
        assert_eq!(reason(&door_far, &snap), Reason::Range { distance: 30.0, range: 20.0 });
        assert_eq!(reason(&door_near, &snap), Reason::SentNotDrawn(Sent::Rule));
        assert_eq!(reason(&unseen, &snap), Reason::Unseen);
        assert_eq!(reason(&declined, &snap), Reason::Declined("the stealth rank"));
        assert_eq!(reason(&behind, &snap), Reason::Unperceived { never: false });
        // A list never updated hides the difference between unseen and not yet seen.
        v.updated = false;
        snap.viewer = Some(v);
        assert_eq!(reason(&unseen, &snap), Reason::Unperceived { never: true });
        // A LUO held says it was sent, wherever it stands.
        snap.luos = Some([10].into_iter().collect());
        assert_eq!(reason(&door_far, &snap), Reason::SentNotDrawn(Sent::Luo));
        // A party member is always sent.
        let mut member = obj(15, Kind::Creature, "member", [90.0, 0.0, 0.0]);
        member.shared = true;
        assert_eq!(reason(&member, &snap), Reason::SentNotDrawn(Sent::Rule));
    }

    #[test]
    fn sent_is_printed_with_client_updates_and_hidden_always() {
        let snap = Snapshot { module: "m".into(), area: 1, objects: vec![obj(2, Kind::Door, "d", [1.0, 0.0, 0.0])], viewer: Some(viewer()), luos: Some([2].into_iter().collect()) };
        let mut c = Census::new();
        let l = c.take(&snap, &|_| Some((0, [1.0, 0.0, 0.0], true)), &[], 4);
        assert_eq!(l[0], "ui: scene census: area 1, drawn 1, sent 1; lost: range 0, unseen 0, declined 0, not perceived yet 0, sent not drawn 0; stale 0; moved 0; hidden 4");
    }

    #[test]
    fn a_hidden_instance_is_not_drawn_and_a_new_module_starts_again() {
        let snap = Snapshot { module: "a".into(), area: 1, objects: vec![obj(2, Kind::Door, "d", [1.0, 0.0, 0.0])], viewer: Some(viewer()), luos: None };
        let hidden = |_: u32| Some((0usize, [1.0, 0.0, 0.0], false));
        let mut c = Census::new();
        c.clock = 1.0;
        c.take(&snap, &hidden, &[2], 1);
        c.clock = 3.0;
        let l = c.take(&snap, &hidden, &[2], 1);
        assert!(l[0].contains("drawn 0") && l[0].contains("sent not drawn 1"), "{l:?}");
        // The same ids in another module: the states start again, nothing counts at once.
        let mut other = snap.clone();
        other.module = "b".into();
        c.clock = 4.0;
        let l = c.take(&other, &hidden, &[2], 1);
        assert!(l[0].contains("sent not drawn 0"), "{l:?}");
    }

    #[test]
    fn frames_make_a_census_once_a_second_only() {
        let mut c = Census::new();
        let snap = || Some(Snapshot { module: "m".into(), area: 1, ..Snapshot::default() });
        let mut n = 0;
        for _ in 0..90 {
            n += c.frame(1.0 / 30.0, snap, &|_| None, &[], 0).len();
        }
        assert_eq!(n, 3, "3 s of frames, 3 censuses");
    }
}
