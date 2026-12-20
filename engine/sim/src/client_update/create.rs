//! The 'A' record's body and the first masks of a new last-update object: (the 'A'
//! record and the LUO's creation; its door fields, its placeable fields )
//! over tsl-sim's objects, for tsl-net's `update::create_record`.
//!
//! Where each body field comes from in tsl-world and tsl-sim (the offsets are the game's, mapped by
//! legacy-hook's areas/door.rs, areas/placeable.rs, areas/common.rs and messages/create.rs, which
//! reads the same fields from game memory):
//!
//! Checked (sim/tests/client_create.rs) against the game's own 'A' records: every door and
//! placeable of the 101PER and 201TEL saves that the recorded sessions' sidecars carry (97 and 39
//! objects, 1072 records) gets the game's body field for field, and a 101PER bench's record is
//! the recorded one byte for byte.
//!
//! A field tsl-world and tsl-sim do not hold is written as 0 and named in [`Created::not_held`]
//! (the [`Tally`] prints `client update: 'A' placeable bool_384 not held, written 0 xN`), never
//! invented.

use std::collections::BTreeMap;
use std::rc::Rc;

use tsl_net::loc::{LocString, LocWire, choose};
use tsl_net::schedule::compare::{self, CreatureLuo, CreatureNow, Lockable, ObjectNow, StoreOp, TYPE_CREATURE, TYPE_DOOR, TYPE_PLACEABLE, Trap, VisibleGroup};
use tsl_net::stages::Luo;
use tsl_net::update::{CreateBody, ItemDetails, ItemLook};
use tsl_world::ObjectId;
use tsl_world::loc::{Loc, Talk};
use tsl_world::talk::TalkTable;

use super::SimLuo;
use crate::area::Thing;
use crate::script::Runner;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Masks {
    pub object: u32,
    /// `*param_4`, the equipment mask (the 'P' appearance record's flags): 0xffffffff, written for
    /// a creature only. For every other type does not write it, and its caller's
    /// local is never initialised: None.
    pub equipment: Option<u32>,
}

pub fn masks(object_type: u8) -> Masks {
    let object = match object_type {
        10 => 0xffff_fff7,
        6 => 0xffff_fff3,
        0xb => 0xffff_ffff,
        7 => 0xffff_fff3,
        9 => 0xffff_fff7,
        _ => 0x0010_3967,
    };
    Masks { object, equipment: (object_type == TYPE_CREATURE).then_some(0xffff_ffff) }
}

/// The 'A' body of one object, with what the simulation could not give it.
#[derive(Clone, Debug, PartialEq)]
pub struct Created {
    /// The type BYTE (+8): 5 creature, 6 item, 7 trigger, 9 placeable, 10 door, 0xb area of
    /// effect.
    pub object_type: u8,
    pub body: CreateBody,
    pub masks: Masks,
    /// The body's fields neither tsl-world nor tsl-sim holds (written 0), by name.
    pub not_held: Vec<&'static str>,
    /// Where the creature's came from ([`creature_animation`]); None for any other type.
    pub animation_from: Option<AnimationFrom>,
}

/// answer for object `id` of the runner's area: its type BYTE (+8: 5 creature, 6
/// item, 7 trigger, 9 placeable, 10 door, 0xb area of effect), the body `update::create_record`
/// writes after 'A', the type and the id, and the first masks. None when the object is not there
/// its type has no body ( writes none for a waypoint, sound, store or encounter, which
/// and the sort never send), or the engine would read through null (an item with no
/// base item: [`item_body`]).
///
/// Without a talk table: a placeable whose description is only a strref is tallied as
/// `described` not held (see [`create_with`]).
pub fn create(runner: &Runner, id: u32) -> Option<(u8, CreateBody, Masks)> {
    create_with(runner, id, None).map(|c| (c.object_type, c.body, c.masks))
}

/// The talk table the placeable's `described` BOOL needs (GetLocStringServer's
/// CExoLocString::GetString falls back to it for a strref), loaded once into the runner
/// (dialogue.rs's `talk_table`, dialog.tlk of the install). None without the file.
pub fn talk(runner: &mut Runner) -> Option<Rc<TalkTable>> {
    crate::dialogue::talk_table(runner)
}

/// [`create`] with what it could not take from the simulation. `talk` is the talk table
/// ([`talk`]); without one a placeable description that has no string of its own and a strref
/// cannot be told empty or not, and is written 0 and named `described`.
pub fn create_with(runner: &Runner, id: u32, talk: Option<&dyn Talk>) -> Option<Created> {
    let thing = runner.thing(id)?;
    let object_type = crate::host::thing_kind(thing);
    let masks = masks(object_type);
    let mut not_held = Vec::new();
    let mut animation_from = None;
    let body = match thing {
        Thing::Creature(c) => {
            let (animation, from) = creature_animation(runner, id);
            animation_from = Some(from);
            let o = &c.data.object;
            CreateBody::Creature { flag_11ac: runner.party_member(id), position: o.position, orientation: o.orientation, animation: animation as u16 }
        }
        Thing::Door(d) => {
            let hostile = hostile(runner, id, d.faction).unwrap_or_else(|why| {
                not_held.push(why);
                false
            });
            CreateBody::Door {
                bool_410: d.is_static,
                byte_2e0: d.appearance,
                byte_2e1: d.generic_type,
                name: wire(&d.loc_name),
                hostile,
                word_d8: d.object.animation as u16,
                bool_304: d.locked,
                bool_308: d.lockable,
                bool_fc: d.object.plot,
                bool_228: d.object.not_blastable,
                linked: is_linked(d.linked_to_flags),
                text_418: wire(&d.transition_destination),
            }
        }
        Thing::Placeable(p) => {
            let hostile = hostile(runner, id, p.faction).unwrap_or_else(|why| {
                not_held.push(why);
                false
            });
            // : CSWSPlaceable's constructor writes 0 and nothing tsl-world loads
            // or tsl-sim runs keeps it.
            not_held.push("bool_384");
            let described = described(&p.description, talk).unwrap_or_else(|| {
                not_held.push("described");
                false
            });
            CreateBody::Placeable {
                name: wire(&p.loc_name),
                hostile,
                appearance: p.appearance,
                word_d8: p.object.animation as u16,
                bools: [p.object.plot, p.useable, p.trap_disarmable, p.lockable, p.locked, p.object.not_blastable, 0],
                described,
            }
        }
        Thing::Item(i) => {
            let (look, details) = item_body(runner, i, &mut not_held)?;
            CreateBody::Item { look, details }
        }
        Thing::Trigger(t) => {
            let hostile = if t.is_trap != 0 {
                hostile(runner, id, t.faction).unwrap_or_else(|why| {
                    not_held.push(why);
                    false
                })
            } else {
                false
            };
            if t.rotation_pending {
                // LoadTrigger read an orientation after the points, which the game turns them by;
                // tsl-world keeps them unturned (trigger.rs `rotation_pending`).
                not_held.push("vertices (turned by an orientation read after them: written unturned)");
            }
            CreateBody::Trigger {
                name: wire(&t.loc_name),
                trapped: t.is_trap,
                bool_2f4: t.is_transition,
                byte_33c: t.cursor,
                hostile,
                byte_314: t.trap_type,
                float_324: t.highlight_height,
                text_34c: wire(&t.transition_destination),
                vertex_count: t.points.len() as u32,
                vertices: t.points.clone(),
            }
        }
        Thing::AreaOfEffect(a) => CreateBody::AreaOfEffect { dword_26c: a.area_effect_id, object_28c: a.linked_to_object },
        _ => return None,
    };
    Some(Created { object_type, body, masks, not_held, animation_from })
}

pub fn item_body(runner: &Runner, item: &tsl_world::Item, not_held: &mut Vec<&'static str>) -> Option<(ItemLook, ItemDetails)> {
    let pc = runner.server.party.controlled_creature();
    runner.creature_of(pc)?;
    let hp = super::appearance::hit_points(runner, pc);
    let e = super::appearance::equipped_item(runner, pc, item, hp, not_held).ok()?;
    Some((e.look, e.details))
}

pub fn trigger_lockable(runner: &Runner, id: u32, pc: u32) -> (tsl_net::update::Lockable, bool) {
    let Some(Thing::Trigger(t)) = runner.thing(id) else { return (tsl_net::update::Lockable::None, true) };
    let reputation = runner.reputation(id, pc);
    let player_faction = runner.creature_of(pc).map_or(0, |c| c.data.stats.faction);
    let lockable = tsl_net::update::Lockable::Trigger { trapped: t.is_trap, reputation: reputation.unwrap_or(50), faction: t.faction, player_faction };
    (lockable, reputation.is_some() || t.is_trap == 0)
}

/// Which of tsl-sim's two fields a creature's 'A' took.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AnimationFrom {
    /// The walk's and the scripts' `State::motion.animation` (SetAnimation through
    /// walk.rs, the ClearAction calls, PlayAnimation).
    Motion,
    /// The object's `animation`: a dead creature's, which the combat round's death sets
    /// (combat.rs, CSWSCreature::SetAnimation's form animation).
    Dead,
    /// The object's `animation` of a creature with no script state yet (the loader's or the
    /// constructor's 0x2710).
    NoState,
}

/// The creature's as the 'A' writes it. tsl-sim keeps in two
/// fields: the walk's and the scripts' in its state (`motion.animation`) and the combat round's in
/// the object (`object.animation`, which the death writes). playsim.rs shows whichever changed
/// last; with no history here, a dead creature takes the object's (the death animation), any
/// other the state's, and one with no state the object's.
pub fn creature_animation(runner: &Runner, id: u32) -> (u32, AnimationFrom) {
    let object = runner.thing(id).map_or(0, |t| t.object().animation);
    if crate::event_handlers::dead(runner, id) {
        return (object, AnimationFrom::Dead);
    }
    match runner.server.state(id) {
        Some(s) => (s.motion.animation, AnimationFrom::Motion),
        None => (object, AnimationFrom::NoState),
    }
}

pub fn hostile(runner: &Runner, id: u32, faction: u32) -> Result<bool, &'static str> {
    let player = runner.server.party.controlled_creature();
    let Some(rep) = runner.reputation(id, player) else { return Err("hostile (reputation not answered)") };
    if rep >= 0x5a {
        return Ok(false);
    }
    let Some(pc) = runner.creature_of(player) else { return Err("hostile (no player creature)") };
    Ok(faction != pc.data.stats.faction)
}

pub fn is_linked(linked_to_flags: u8) -> u32 {
    u32::from(linked_to_flags == 1 || linked_to_flags == 2)
}

/// A CExoLocString as WriteCExoLocStringServer writes it with gender 0: the language
/// gives the writers' player OBJECT_INVALID, 0, then the list's first entry
/// then the strref (net's `loc::choose`).
pub fn wire(loc: &Loc) -> LocWire {
    let l = LocString { count: loc.strings.len() as u32, entries: loc.strings.clone(), strref: loc.strref };
    choose(&l, 0, 0)
}

/// last BOOL: GetLocStringServer
/// gives text. Its first string is the description's GetString(0, 0) (the string of
/// key 0, else the talk table's text of the strref), the second the empty CExoLocString's ("")
/// so the text is the first's. None: the description has no string of key 0 and a strref, and
/// no talk table was given. (GetString caches the table's text in the description, setting its
/// fetched flag; a copy is asked here, so the runner's is left as it was.)
pub fn described(description: &Loc, talk: Option<&dyn Talk>) -> Option<bool> {
    if let Some((_, text)) = description.strings.iter().find(|(k, _)| *k == 0) {
        return Some(!text.is_empty());
    }
    if description.strref == u32::MAX {
        return Some(false);
    }
    let talk = talk?;
    Some(!description.clone().get_string(0, 0, talk).is_empty())
}

// --- the LUO's first store ----------------------------------------------------------------------

/// The ObjectNow fields this file does not map, and the value given instead: the constructor's
/// where tsl-sim never
/// changes the field, so no compare finds a difference it would not find in the engine either until
/// the field is modelled.
pub const OBJECT_NOT_MAPPED: [&str; 4] = [
    "speed",
    // : the object's effect list (a creature's tsl-world effects have no list id/value pair
    // the compare reads yet; doors and placeables keep none in tsl-sim). Not in either first mask.
    "effects",
    "lockable b_c and list",
    "d230, d234, d238 (0)",
];

/// The CreatureNow fields [`creature_now`] maps; every other field is left at `Default` and named
/// in [`CREATURE_NOT_MAPPED`].
pub const CREATURE_MAPPED: [&str; 18] = [
    "id",
    "position",
    "orientation",
    "area",
    "anim",
    "b1116",
    "d1118",
    "d520",
    "class_ids",
    "class_levels",
    "s_e0",
    "s_text_e4",
    "s_ec",
    "s_64",
    "s_18a",
    "s_18c",
    "d_f8, d1110, text_18",
    "hp_e4, hp_e8, s_12e",
];

/// The CreatureNow fields left at `Default` (0, empty, None): wave 3's rc-sim-update-fields maps
/// them (rc-sim-visit maps some for its compares).
pub const CREATURE_NOT_MAPPED: [&str; 26] = [
    "effects",
    "w1114",
    "w1120",
    "b511",
    "reputation",
    "d548",
    "v_c4",
    "d1138",
    "x_8c",
    "x_28",
    "x_23c",
    "floats",
    "hp_9c",
    "hp_98",
    "s_130",
    "s_132",
    "max_force",
    "d10e8",
    "flag_40",
    "singleton",
    "d1038",
    "leader_is_self",
    "damage_level",
    "detect",
    "stored_path_end",
    "d230, d234, d238",
];

pub fn object_now(runner: &Runner, id: u32) -> Option<ObjectNow> {
    let thing = runner.thing(id)?;
    let kind = crate::host::thing_kind(thing);
    let o = thing.object();
    let f = |b: [u32; 3]| b.map(f32::from_bits);
    let anim = match thing {
        Thing::Creature(_) => creature_animation(runner, id).0,
        Thing::Door(_) | Thing::Placeable(_) | Thing::Item(_) | Thing::Trigger(_) | Thing::AreaOfEffect(_) => o.animation,
        _ => return None,
    };
    let area = runner.server.area.as_ref().filter(|a| a.get(ObjectId(id)).is_some()).map(|_| runner.server.area_id());
    let mut now = ObjectNow {
        kind,
        id,
        speed: 1.0,
        anim,
        position: f(o.position),
        orientation: f(o.orientation),
        area,
        effects: Vec::new(),
        portrait: o.portrait_id,
        portrait_resref: o.portrait,
        door: Lockable::default(),
        placeable: Lockable::default(),
        trap: None,
    };
    match thing {
        Thing::Door(d) => now.door = Lockable { d_a: d.locked, d_fc: d.object.plot, d_b: d.trap_flag, ..Lockable::default() },
        Thing::Placeable(p) => now.placeable = Lockable { d_a: p.locked, d_fc: p.object.plot, d_b: p.trap_flag, ..Lockable::default() },
        Thing::Trigger(t) => {
            now.trap = Some(Trap {
                armed: t.is_trap,
                d308: u32::from(runner.server.state(id).is_some_and(|s| s.trap_flagged)),
                d2f8: t.faction,
                creator_78: runner.creature_of(t.creator).map(|c| c.data.stats.faction),
            })
        }
        _ => {}
    }
    Some(now)
}

/// What the compare and the store read of creature `id`, as
/// far as tsl-world and tsl-sim hold it ([`CREATURE_MAPPED`]); every other field `Default`
/// ([`CREATURE_NOT_MAPPED`]). None for anything that is not a creature of the area.
pub fn creature_now(runner: &Runner, id: u32) -> Option<CreatureNow> {
    let c = runner.creature_of(id)?;
    let d = &c.data;
    let s = &d.stats;
    let o = &d.object;
    let f = |b: [u32; 3]| b.map(f32::from_bits);
    let slots = &s.rules.classes[..usize::from(s.rules.class_count).min(s.rules.classes.len())];
    Some(CreatureNow {
        id,
        anim: creature_animation(runner, id).0,
        position: f(o.position),
        orientation: f(o.orientation),
        area: runner.server.area.as_ref().map(|_| runner.server.area_id()),
        b1116: crate::combat::field(runner, id, crate::heartbeat::AI_STATE) as u8,
        d1118: crate::combat::field(runner, id, crate::heartbeat::AI_STATE_TARGET),
        d520: crate::combat::field(runner, id, tsl_combat::creature_field::IN_COMBAT),
        // The class block (mask 0x1000): the ids at stats + i * 0x28 and
        // the level + i * 0x28 (none drained).
        class_ids: slots.iter().map(|k| k.class).collect(),
        class_levels: slots.iter().map(|k| k.level).collect(),
        s_e0: s.race,
        s_text_e4: s.subrace.clone(),
        s_ec: s.subrace_index,
        s_64: s.gender,
        s_18a: s.good_evil as i16,
        s_18c: s.base_alignment as i16,
        d_f8: d.dead_selectable,
        d1110: d.current_form,
        text_18: o.tag.clone(),
        // and as WORDs (the maximum and bonus hit points), stats (the Force
        // points).
        hp_e4: o.max_hp as i16,
        hp_e8: o.bonus_hp as i16,
        s_12e: s.force_points as i16,
        ..CreatureNow::default()
    })
}

pub fn first_luo(runner: &Runner, id: u32, masks: Masks) -> Option<SimLuo> {
    let object = object_now(runner, id)?;
    let creature = if object.kind == TYPE_CREATURE { Some(creature_now(runner, id)?) } else { None };
    let mut values = CreatureLuo::constructed();
    let ops = compare::store(masks.object, &object, creature.as_ref(), &VisibleGroup::default(), &mut values);
    for op in ops {
        match op {
            StoreOp::DoorList if object.kind == TYPE_DOOR => values.list = compare::store_list(&object.door.list),
            StoreOp::PlaceableList if object.kind == TYPE_PLACEABLE => values.list = compare::store_list(&object.placeable.list),
            StoreOp::Text108 => values.text_108 = creature.as_ref().map_or_else(Vec::new, |c| c.s_text_e4.clone()),
            StoreOp::Text120 => values.text_120 = creature.as_ref().map_or_else(Vec::new, |c| c.text_18.clone()),
            StoreOp::Effects => {
                values.effects = compare::store_effects(&object.effects.iter().map(|&(i, v)| (i, v, 0)).collect::<Vec<_>>());
            }
            _ => {}
        }
    }
    let luo = Luo { object_type: values.object_type, id, dword_154: values.d154, dword_158: values.d158, dword_15c: values.d15c };
    Some(SimLuo { luo, values, visited: true, head: super::appearance::new_head(runner, id), attack_round_serial: 0 })
}

// --- the tally ----------------------------------------------------------------------------------

/// The 'A' records written and the fields written 0 because nothing holds them, for the log.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub created: BTreeMap<u8, u32>,
    pub not_held: BTreeMap<(u8, &'static str), u32>,
    pub animation_from: BTreeMap<AnimationFrom, u32>,
}

/// The name the log gives a type BYTE.
pub fn type_name(object_type: u8) -> &'static str {
    match object_type {
        5 => "creature",
        6 => "item",
        7 => "trigger",
        9 => "placeable",
        10 => "door",
        0xb => "aoe",
        _ => "other",
    }
}

impl Tally {
    pub fn add(&mut self, c: &Created) {
        *self.created.entry(c.object_type).or_default() += 1;
        for &f in &c.not_held {
            *self.not_held.entry((c.object_type, f)).or_default() += 1;
        }
        if let Some(a) = c.animation_from {
            *self.animation_from.entry(a).or_default() += 1;
        }
    }

    /// client update: 'A' creature N, door N, placeable N, one client update: 'A' TYPE FIELD
    /// not held, written 0 xN per field, and where the creatures' came from.
    pub fn lines(&self) -> Vec<String> {
        let mut out = Vec::new();
        if !self.created.is_empty() {
            let parts: Vec<String> = self.created.iter().map(|(&t, n)| format!("{} {n}", type_name(t))).collect();
            out.push(format!("client update: 'A' {}", parts.join(", ")));
        }
        for (&(t, f), n) in &self.not_held {
            out.push(format!("client update: 'A' {} {f} not held, written 0 x{n}", type_name(t)));
        }
        if !self.animation_from.is_empty() {
            let parts: Vec<String> = self
                .animation_from
                .iter()
                .map(|(a, n)| {
                    let what = match a {
                        AnimationFrom::Motion => "the state's (walk, scripts)",
                        AnimationFrom::Dead => "the object's (dead)",
                        AnimationFrom::NoState => "the object's (no state)",
                    };
                    format!("{what} x{n}")
                })
                .collect();
            out.push(format!("client update: 'A' creature from {}", parts.join(", ")));
        }
        out
    }
}
