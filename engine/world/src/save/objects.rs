//! The object savers CSWSArea::SaveGIT's list savers call, over tsl-world's objects: what each
//! writes into its list element after the ObjectId, in the game's order, from the fields the
//! world's loaders fill.
//!
//! These were the runtime predictions of the game's savers (legacy-hook areas/*.rs, checked live
//! against every write; waypoints, sounds, doors, triggers and encounters answered by Rust in
//! replace mode). The DLL now runs these through an adapter that reads its object into the
//! world's struct.
//!
//! What a saver writes that the world's object doesn't hold (a value the rules work out, a
//! state the world doesn't simulate yet) comes from `Ctx::carried`, the struct the object was
//! loaded from as stored (a saved GIT's entry); without it the field is `F::Unknown` (or a block
//! `F::Opaque`), which the runtime leaves to the game and a file gets as zero.

use crate::aoe::AreaOfEffect;
use crate::door::{self, Door};
use crate::encounter::Encounter;
use crate::gff::{DWORD, FLOAT, LIST};
use crate::item::{Item, flags};
use crate::object::{INVALID, Object, ObjectId, resref_of_text};
use crate::placeable::Placeable;
use crate::rules::{self, Rules};
use crate::sound::Sound;
use crate::store::Store;
use crate::trigger::Trigger;
use crate::waypoint::Waypoint;

use super::gff::{F, Out};

/// SaveContainerItems' list over a container's contents (in list order).
struct ContainerOut<'i, 'c, 'a> {
    item: &'i Item,
    ctx: &'c Ctx<'a>,
    elements: Vec<Out>,
}

impl tsl_items::object::ContainerSave for ContainerOut<'_, '_, '_> {
    fn add_list(&mut self) {}
    fn count(&self) -> usize {
        self.item.contents.len()
    }
    fn save_item(&mut self, index: usize) -> tsl_items::Answer<()> {
        let mut e = Out::new(index as u32);
        self.item.contents[index].save_into(&mut e, &self.ctx.with(self.ctx.element("ItemList", index)));
        self.elements.push(e);
        Ok(())
    }
}

/// The property saver's PropertiesList: its elements, each field as written.
#[derive(Default)]
struct PropertyOut {
    elements: Vec<Out>,
}

impl tsl_items::object::PropertySave for PropertyOut {
    fn add_list(&mut self) {}
    fn add_element(&mut self, index: u32) {
        self.elements.push(Out::new(index));
    }
    fn word(&mut self, label: &'static str, value: u16) {
        if let Some(e) = self.elements.last_mut() {
            e.word(label, value as u32);
        }
    }
    fn byte(&mut self, label: &'static str, value: u8) {
        if let Some(e) = self.elements.last_mut() {
            e.byte(label, value as u32);
        }
    }
}

/// What a saver needs besides its object.
#[derive(Clone, Copy)]
pub struct Ctx<'a> {
    pub rules: &'a dyn Rules,
    /// The struct the object was loaded from, as stored, for what the world doesn't hold.
    pub carried: Option<&'a Out>,
    /// Whether `carried` is a whole saved struct (a field it lacks wasn't written), or a few
    /// values an adapter supplies (a field it lacks is unknown).
    pub whole: bool,
    /// Whether the object's items are held (tsl-world's loaders read them; the runtime adapter
    /// doesn't, and leaves an item list to the game).
    pub inventory: bool,
    /// Another object's position (an area of effect follows its linked creature).
    pub position_of: &'a dyn Fn(ObjectId) -> Option<[u32; 3]>,
    /// Whether a PC's level-up records are written (SaveClassInfo: the party table's is
    /// -1, no NPC played in the PC's place); None: as the carried struct has them.
    pub level_records: Option<bool>,
}

fn nowhere(_: ObjectId) -> Option<[u32; 3]> {
    None
}

impl<'a> Ctx<'a> {
    /// No carried struct, items held, no other objects.
    pub fn new(rules: &'a dyn Rules) -> Ctx<'a> {
        Ctx { rules, carried: None, whole: true, inventory: true, position_of: &nowhere, level_records: None }
    }

    /// The same, carrying `carried` (a whole saved struct, or none).
    pub fn with(self, carried: Option<&'a Out>) -> Ctx<'a> {
        Ctx { carried, whole: true, ..self }
    }

    /// The same, carrying a few values (an adapter's).
    pub fn partial(self, carried: &'a Out) -> Ctx<'a> {
        Ctx { carried: Some(carried), whole: false, ..self }
    }

    /// The carried struct's list `label`, element `i`.
    pub fn element(&self, label: &str, i: usize) -> Option<&'a Out> {
        match self.carried?.get(label)? {
            F::List(items) => items.get(i),
            _ => None,
        }
    }

    /// The carried struct's list `label` element whose ObjectId is `id`.
    pub fn element_with_id(&self, label: &str, id: ObjectId) -> Option<&'a Out> {
        match self.carried?.get(label)? {
            F::List(items) => items.iter().find(|e| e.value("ObjectId") == Some(id.0)),
            _ => None,
        }
    }
}

/// XPosition ... ZPosition.
fn position(w: &mut Out, o: &Object) {
    for (i, label) in ["XPosition", "YPosition", "ZPosition"].into_iter().enumerate() {
        w.float(label, o.position[i]);
    }
}

/// XOrientation ... ZOrientation.
fn orientation(w: &mut Out, o: &Object) {
    for (i, label) in ["XOrientation", "YOrientation", "ZOrientation"].into_iter().enumerate() {
        w.float(label, o.orientation[i]);
    }
}

/// A script slot written as CResRef(CExoString const &): 16 bytes of the text, lowercased.
fn script(w: &mut Out, label: &str, text: &[u8]) {
    w.resref(label, &resref_of_text(text));
}

/// A point relative to the object's position, as the savers subtract (at double precision,
/// stored as a float).
fn relative(point: u32, position: u32) -> u32 {
    ((f32::from_bits(point) as f64 - f32::from_bits(position) as f64) as f32).to_bits()
}

impl Waypoint {
    /// SaveWaypoint.
    pub fn save(&self) -> Out {
        let mut w = Out::new(0);
        w.string("Tag", &self.object.tag);
        w.loc("LocalizedName", &self.localized_name);
        position(&mut w, &self.object);
        orientation(&mut w, &self.object);
        w.byte("HasMapNote", self.has_map_note);
        if self.has_map_note != 0 {
            w.byte("MapNoteEnabled", self.map_note_enabled);
            w.loc("MapNote", &self.map_note);
        }
        w
    }
}

/// The sound's flags SoundObject::Save writes first, as bytes.
fn sound_flags(s: &Sound) -> [(&'static str, u32); 6] {
    [
        ("Active", s.active),
        ("Positional", s.positional),
        ("Looping", s.looping),
        ("Volume", s.volume),
        ("VolumeVrtn", s.volume_variation),
        ("Times", s.times),
    ]
}

impl Sound {
    /// CSWSSoundObject::Save.
    pub fn save(&self) -> Out {
        let mut w = Out::new(0);
        w.string("Tag", &self.object.tag);
        for (label, v) in sound_flags(self) {
            w.byte(label, v);
        }
        w.float("PitchVariation", self.pitch_variation);
        w.dword("Hours", self.hours);
        w.dword("GeneratedType", self.generated_type as u32);
        w.dword("Interval", self.interval);
        w.dword("IntervalVrtn", self.interval_variation);
        w.float("MinDistance", self.min_distance);
        w.float("MaxDistance", self.max_distance);
        w.byte("Continuous", self.continuous);
        w.byte("Random", self.random);
        w.float("FixedVariance", self.fixed_variance);
        w.byte("RandomPosition", self.random_position);
        w.float("RandomRangeX", self.random_range_x);
        w.float("RandomRangeY", self.random_range_y);
        position(&mut w, &self.object);
        let sounds = self
            .sounds
            .iter()
            .map(|name| {
                let mut e = Out::new(0);
                e.resref("Sound", name);
                e
            })
            .collect();
        w.list("Sounds", sounds);
        w
    }
}

/// SaveDoor's script order: (label, slot).
const DOOR_SCRIPTS: [(&str, usize); 15] = [
    ("OnClosed", 1),
    ("OnDamaged", 2),
    ("OnDeath", 3),
    ("OnDisarm", 4),
    ("OnHeartbeat", 5),
    ("OnLock", 6),
    ("OnMeleeAttacked", 7),
    ("OnOpen", 0),
    ("OnSpellCastAt", 8),
    ("OnTrapTriggered", 9),
    ("OnUnlock", 10),
    ("OnUserDefined", 11),
    ("OnClick", 12),
    ("OnFailToOpen", 14),
    ("OnDialog", 13),
];

impl Door {
    /// SaveDoor. The trap DCs get the difficulty's adjustment again (
    /// ); PortraitId is always written (the Portrait branch tests the zero-extended
    /// id against -1).
    pub fn save(&self, ctx: &Ctx) -> Out {
        let adjust = rules::difficulty_adjust(ctx.rules);
        let o = &self.object;
        let mut w = Out::new(0);
        w.dword("Appearance", self.appearance as u32);
        w.byte("GenericType", self.generic_type as u32);
        w.byte("OpenState", self.open_state as u32);
        w.byte("AutoRemoveKey", self.auto_remove_key);
        w.float("Bearing", self.bearing);
        for (i, label) in ["X", "Y", "Z"].into_iter().enumerate() {
            w.float(label, o.position[i]);
        }
        w.dword("Faction", self.faction);
        w.byte("Fort", self.fort as u32);
        w.byte("Will", self.will as u32);
        w.byte("Ref", self.reflex as u32);
        w.short("HP", o.max_hp & 0xffff);
        w.short("CurrentHP", o.current_hit_points() & 0xffff);
        w.byte("Plot", o.plot);
        w.byte("NotBlastable", o.not_blastable);
        w.byte("Min1HP", o.min_one_hp);
        w.string("KeyName", &self.key_name);
        w.byte("KeyRequired", self.key_required);
        w.byte("OpenLockDC", self.open_lock_dc as u32);
        w.byte("OpenLockDiff", self.open_lock_diff as u32);
        w.char("OpenLockDiffMod", self.open_lock_diff_mod as u32);
        w.byte("CloseLockDC", self.close_lock_dc as u32);
        w.byte("SecretDoorDC", self.secret_door_dc as u32);
        w.string("Tag", &o.tag);
        w.resref("Conversation", &self.conversation);
        w.word("PortraitId", o.portrait_id as u32);
        w.byte("Hardness", self.hardness as u32);
        for (label, slot) in DOOR_SCRIPTS {
            script(&mut w, label, &self.scripts[slot]);
        }
        w.byte("TrapType", self.trap_type as u32);
        w.byte("TrapDisarmable", self.trap_disarmable);
        w.byte("TrapDetectable", self.trap_detectable);
        w.byte("DisarmDC", door::adjusted_disarm_dc(self.disarm_dc, adjust) as u32);
        w.byte("TrapDetectDC", door::adjusted_detect_dc(self.trap_detect_dc, adjust) as u32);
        w.int("OwnerDemolitionsSkill", self.owner_demolitions);
        w.byte("TrapFlag", self.trap_flag);
        w.byte("TrapOneShot", self.trap_one_shot);
        w.byte("Locked", self.locked);
        w.byte("Lockable", self.lockable);
        w.byte("LinkedToFlags", self.linked_to_flags as u32);
        w.string("LinkedTo", &self.linked_to);
        w.resref("LinkedToModule", &resref_of_text(&self.linked_to_module));
        w.word("LoadScreenID", self.load_screen_id as u32);
        w.byte("UseTweakColor", self.use_tweak_color as u32);
        w.dword("TweakColor", self.tweak_color);
        w.byte("PCLevelAtSpawn", self.pc_level_at_spawn as u32);
        w.loc("LocName", &self.loc_name);
        w.loc("Description", &self.description);
        w.byte("Static", self.is_static);
        w.loc("TransitionDestination", &self.transition_destination);
        w
    }
}

/// Portrait (its CResRef) for an object without a portraits.2da id (0xffff), else PortraitId:
/// SavePlaceable's and SaveTrigger's choice.
fn portrait(w: &mut Out, o: &Object) {
    if o.portrait_id == 0xffff {
        w.resref("Portrait", &o.portrait);
    } else {
        w.word("PortraitId", o.portrait_id as u32);
    }
}

impl Trigger {
    /// SaveTrigger: Type 1 for a transition, 2 for a trap; the geometry relative to
    /// the position (struct 3 each).
    pub fn save(&self) -> Out {
        let o = &self.object;
        let mut w = Out::new(0);
        for (slot, label) in crate::trigger::SCRIPTS.into_iter().enumerate() {
            script(&mut w, label, &self.scripts[slot]);
        }
        w.byte("TrapType", self.trap_type as u32);
        w.byte("TrapOneShot", self.trap_one_shot);
        w.dword("CreatorId", self.creator);
        w.string("LinkedTo", &self.linked_to);
        w.byte("LinkedToFlags", self.linked_to_flags as u32);
        w.resref("LinkedToModule", &resref_of_text(&self.linked_to_module));
        w.byte("AutoRemoveKey", self.auto_remove_key);
        w.string("Tag", &o.tag);
        w.loc("LocalizedName", &self.loc_name);
        w.dword("Faction", self.faction);
        w.byte("Cursor", self.cursor as u32);
        w.string("KeyName", &self.key_name);
        w.byte("TrapDisarmable", self.trap_disarmable);
        w.byte("TrapDetectable", self.trap_detectable);
        w.int("OwnerDemolitionsSkill", self.owner_demolitions);
        portrait(&mut w, o);
        let kind = if self.is_transition != 0 {
            1
        } else if self.is_trap != 0 {
            2
        } else {
            0
        };
        w.int("Type", kind);
        w.float("HighlightHeight", self.highlight_height);
        position(&mut w, o);
        orientation(&mut w, o);
        let geometry = self
            .points
            .iter()
            .map(|p| {
                let mut e = Out::new(3);
                for (k, label) in ["PointX", "PointY", "PointZ"].into_iter().enumerate() {
                    e.float(label, relative(p[k], o.position[k]));
                }
                e
            })
            .collect();
        w.list("Geometry", geometry);
        w.word("LoadScreenID", self.load_screen_id as u32);
        w.loc("TransitionDestination", &self.transition_destination);
        w.byte("SetByPlayerParty", self.set_by_player_party);
        w
    }
}

impl Encounter {
    /// SaveEncounter: the lists only when they have entries. The SpawnList's entries
    /// aren't held by the world (its loader only counts them): carried.
    pub fn save(&self, ctx: &Ctx) -> Out {
        let o = &self.object;
        let mut w = Out::new(0);
        w.byte("Active", self.active);
        w.byte("Reset", self.reset);
        for (label, v) in [
            ("ResetTime", self.reset_time),
            ("Respawns", self.respawns),
            ("SpawnOption", self.spawn_option),
            ("MaxCreatures", self.max_creatures),
            ("RecCreatures", self.rec_creatures),
        ] {
            w.int(label, v);
        }
        w.byte("PlayerOnly", self.player_only);
        w.dword("Faction", self.faction);
        w.int("DifficultyIndex", self.difficulty_index);
        w.int("Difficulty", self.difficulty);
        position(&mut w, o);
        w.loc("LocalizedName", &self.loc_name);
        w.string("Tag", &o.tag);
        for (i, label) in crate::encounter::SCRIPTS.into_iter().enumerate() {
            script(&mut w, label, &self.scripts[i]);
        }
        if !self.points.is_empty() {
            let elements = self
                .points
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let mut s = Out::new(i as u32);
                    for (k, label) in ["X", "Y", "Z"].into_iter().enumerate() {
                        s.float(label, relative(p[k], o.position[k]));
                    }
                    s
                })
                .collect();
            w.list("Geometry", elements);
        }
        if !self.creatures.is_empty() {
            let elements = self
                .creatures
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    let mut s = Out::new(i as u32);
                    s.resref("ResRef", &c.resref);
                    s.float("CR", c.cr);
                    s.byte("SingleSpawn", c.single_spawn);
                    s.int("GuaranteedCount", c.guaranteed);
                    s
                })
                .collect();
            w.list("CreatureList", elements);
        }
        if !self.spawn_points.is_empty() {
            let elements = self
                .spawn_points
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let mut s = Out::new(i as u32);
                    for (k, label) in ["X", "Y", "Z", "Orientation"].into_iter().enumerate() {
                        s.float(label, p[k]);
                    }
                    s
                })
                .collect();
            w.list("SpawnPointList", elements);
        }
        w.int("NumberSpawned", self.number_spawned);
        for (label, v) in [
            ("HeartbeatDay", self.heartbeat_day),
            ("HeartbeatTime", self.heartbeat_time),
            ("LastSpawnDay", self.last_spawn_day),
            ("LastSpawnTime", self.last_spawn_time),
        ] {
            w.dword(label, v);
        }
        w.byte("Started", self.started);
        w.byte("Exhausted", self.exhausted);
        w.int("CurrentSpawns", self.current_spawns);
        w.float("SpawnPoolActive", self.spawn_pool_active);
        w.dword("LastEntered", self.last_entered);
        w.dword("LastLeft", self.last_left);
        w.int("CustomScriptId", self.custom_script_id);
        w.int("AreaListMaxSize", self.area_list_max);
        w.float("AreaPoints", self.area_points);
        if !self.area_list.is_empty() {
            w.int("AreaListSize", self.area_list.len() as u32);
            let elements = self
                .area_list
                .iter()
                .enumerate()
                .map(|(i, entry)| {
                    let mut s = Out::new(3);
                    match entry {
                        Some(v) => s.dword("AreaObject", *v),
                        None => s.carry("AreaObject", ctx.element("AreaList", i), DWORD, "an AreaList entry the loader left as allocated"),
                    }
                    s
                })
                .collect();
            w.list("AreaList", elements);
        }
        if self.spawn_list_count as i32 > 0 || !self.spawn_entries.is_empty() {
            if !self.spawn_entries.is_empty() {
                let elements = self
                    .spawn_entries
                    .iter()
                    .map(|entry| {
                        let mut s = Out::new(2);
                        s.resref("SpawnResRef", &entry.resref);
                        s.float("SpawnCR", entry.cr);
                        s
                    })
                    .collect();
                w.list("SpawnList", elements);
            } else {
                match ctx.carried.and_then(|c| c.get("SpawnList")) {
                    Some(f) => w.push("SpawnList", f.clone()),
                    None => w.unknown("SpawnList", LIST, "the SpawnList's entries (not held by the world)"),
                }
            }
        }
        w
    }
}

/// SavePlaceable's script order: (label, slot).
const PLACEABLE_SCRIPTS: [(&str, usize); 17] = [
    ("OnClosed", 0),
    ("OnDamaged", 1),
    ("OnDeath", 2),
    ("OnDisarm", 3),
    ("OnHeartbeat", 4),
    ("OnInvDisturbed", 5),
    ("OnLock", 6),
    ("OnMeleeAttacked", 7),
    ("OnOpen", 8),
    ("OnSpellCastAt", 9),
    ("OnUnlock", 11),
    ("OnUsed", 12),
    ("OnUserDefined", 13),
    ("OnDialog", 14),
    ("OnEndDialogue", 15),
    ("OnTrapTriggered", 10),
    ("OnFailToOpen", 16),
];

/// SavePlaceable's bearing: Yaw of the orientation (atan2(-x, y) in degrees, as a float), back
/// to radians (times pi / 180 as a float, widened), stored as a float.
pub fn placeable_bearing(orientation: [u32; 3]) -> u32 {
    let degrees = crate::object::yaw(orientation.map(f32::from_bits));
    (((degrees as f64) * 0.017_453_292_384_743_69) as f32).to_bits()
}

impl Placeable {
    /// SavePlaceable. IsBodyBagVisible isn't held by the world: carried. The
    /// ItemList only with items (each: ObjectId, then SaveItem).
    pub fn save(&self, ctx: &Ctx) -> Out {
        let adjust = rules::difficulty_adjust(ctx.rules);
        let o = &self.object;
        let mut w = Out::new(0);
        w.string("Tag", &o.tag);
        if self.template[0] != 0 {
            w.resref("TemplateResRef", &self.template);
        }
        w.loc("LocName", &self.loc_name);
        w.byte("AutoRemoveKey", self.auto_remove_key);
        w.dword("Faction", self.faction);
        w.byte("Plot", o.plot);
        w.byte("NotBlastable", o.not_blastable);
        w.byte("Min1HP", o.min_one_hp);
        w.byte("OpenLockDC", self.open_lock_dc as u32);
        w.byte("OpenLockDiff", self.open_lock_diff as u32);
        w.char("OpenLockDiffMod", self.open_lock_diff_mod as u32);
        w.string("KeyName", &self.key_name);
        w.byte("TrapDisarmable", self.trap_disarmable);
        w.byte("TrapDetectable", self.trap_detectable);
        w.byte("DisarmDC", door::adjusted_disarm_dc(self.disarm_dc, adjust) as u32);
        w.byte("TrapDetectDC", door::adjusted_disarm_dc(self.trap_detect_dc, adjust) as u32);
        w.byte("TrapFlag", self.trap_flag);
        w.byte("TrapOneShot", self.trap_one_shot);
        w.byte("TrapType", self.trap_type as u32);
        w.int("OwnerDemolitionsSkill", self.owner_demolitions);
        w.byte("Useable", self.useable);
        w.byte("Static", self.is_static);
        w.byte("GroundPile", self.ground_pile);
        w.dword("Appearance", self.appearance);
        w.byte("UseTweakColor", self.use_tweak_color as u32);
        w.dword("TweakColor", self.tweak_color);
        w.short("HP", o.max_hp & 0xffff);
        // GetCurrentHitPoints(1): the current hit points' low word.
        w.short("CurrentHP", o.current_hp & 0xffff);
        w.byte("Hardness", self.hardness as u32);
        w.byte("Fort", self.fort as u32);
        w.byte("Will", self.will as u32);
        w.byte("Ref", self.reflex as u32);
        w.byte("Lockable", self.lockable);
        w.byte("Locked", self.locked);
        w.byte("HasInventory", self.has_inventory);
        w.byte("KeyRequired", self.key_required);
        w.byte("CloseLockDC", self.close_lock_dc as u32);
        w.byte("Open", self.open);
        w.byte("PartyInteract", self.party_interact);
        portrait(&mut w, o);
        w.resref("Conversation", &self.conversation);
        w.byte("BodyBag", self.body_bag as u32);
        w.byte("DieWhenEmpty", self.die_when_empty);
        w.byte("LightState", self.light_is_on(ctx.rules));
        w.loc("Description", &self.description);
        for (label, slot) in PLACEABLE_SCRIPTS {
            script(&mut w, label, &self.scripts[slot]);
        }
        w.int("Animation", o.animation);
        if !ctx.inventory {
            w.opaque("ItemList (each item through SaveItem)");
        } else if !self.inventory.is_empty() {
            let elements = self
                .inventory
                .iter()
                .map(|item| {
                    let mut e = Out::new(0);
                    e.dword("ObjectId", item.object.id.0);
                    item.save_into(&mut e, &ctx.with(ctx.element_with_id("ItemList", item.object.id)));
                    e
                })
                .collect();
            w.list("ItemList", elements);
        }
        w.float("Bearing", placeable_bearing(o.orientation));
        for (i, label) in ["X", "Y", "Z"].into_iter().enumerate() {
            w.float(label, o.position[i]);
        }
        w.byte("IsBodyBag", self.is_body_bag);
        match ctx.carried.and_then(|c| c.get("IsBodyBagVisible")) {
            Some(f) => w.push("IsBodyBagVisible", f.clone()),
            None => w.byte("IsBodyBagVisible", 1),
        }
        w.byte("IsCorpse", self.is_corpse);
        w.byte("PCLevelAtSpawn", self.pc_level_at_spawn as u32);
        w
    }
}

impl Store {
    /// SaveStore: the ItemList (each: ObjectId, Infinite, then SaveItem), the
    /// position and orientation.
    pub fn save(&self, ctx: &Ctx) -> Out {
        let o = &self.object;
        let mut w = Out::new(0);
        w.string("Tag", &o.tag);
        w.loc("LocName", &self.loc_name);
        w.int("MarkDown", self.mark_down);
        w.int("MarkUp", self.mark_up);
        script(&mut w, "OnOpenStore", &self.on_open_store);
        w.byte("BuySellFlag", self.buy_sell_flag as u32);
        if !ctx.inventory {
            w.opaque("ItemList (ObjectId, Infinite, then SaveItem for each item)");
        } else {
            let elements = self
                .inventory
                .iter()
                .enumerate()
                .map(|(i, item)| {
                    let mut e = Out::new(i as u32);
                    e.dword("ObjectId", item.object.id.0);
                    e.byte("Infinite", (item.flags & flags::INFINITE != 0) as u32);
                    item.save_into(&mut e, &ctx.with(ctx.element_with_id("ItemList", item.object.id)));
                    e
                })
                .collect();
            w.list("ItemList", elements);
        }
        position(&mut w, o);
        orientation(&mut w, o);
        w
    }
}

impl AreaOfEffect {
    /// SaveEffect. Its four scripts aren't held by the world (LoadEffect doesn't read
    /// them): carried. One linked to an object stands where that object stands.
    pub fn save(&self, ctx: &Ctx) -> Out {
        let o = &self.object;
        let mut w = Out::new(0);
        w.string("Tag", &o.tag);
        w.int("AreaEffectId", self.area_effect_id);
        w.dword("SpellId", self.spell_id);
        w.byte("Shape", self.shape as u32);
        w.byte("MetaMagicType", self.meta_magic as u32);
        w.int("SpellSaveDC", self.spell_save_dc);
        w.int("SpellLevel", self.spell_level);
        if self.shape == 0 {
            w.float("Radius", self.radius);
        } else if self.shape == 1 {
            w.float("Length", self.length);
            w.float("Width", self.width);
        }
        for (label, v) in [
            ("CreatorId", self.creator),
            ("LinkedToObject", self.linked_to_object),
            ("LastEntered", self.last_entered),
            ("LastLeft", self.last_left),
            ("Duration", self.duration),
        ] {
            w.dword(label, v);
        }
        w.byte("DurationType", self.duration_type as u32);
        w.dword("LastHrtbtDay", self.last_heartbeat_day);
        w.dword("LastHrtbtTime", self.last_heartbeat_time);
        for (slot, label) in ["OnHeartbeat", "OnUserDefined", "OnObjEnter", "OnObjExit"].into_iter().enumerate() {
            if !self.scripts[slot].is_empty() {
                w.string(label, &self.scripts[slot]);
            } else if let Some(f) = ctx.carried.and_then(|c| c.get(label)) {
                w.push(label, f.clone());
            } else {
                w.string(label, b"");
            }
        }
        let linked = ObjectId(self.linked_to_object);
        let at = if linked == INVALID { Some(o.position) } else { (ctx.position_of)(linked) };
        for (i, label) in ["PositionX", "PositionY", "PositionZ"].into_iter().enumerate() {
            match at {
                Some(p) => w.float(label, p[i]),
                None => w.carry(label, ctx.carried, FLOAT, "the linked object's position"),
            }
        }
        for (i, label) in ["OrientationX", "OrientationY", "OrientationZ"].into_iter().enumerate() {
            w.float(label, o.orientation[i]);
        }
        w
    }
}

impl Item {
    /// SaveItem into a list element (after its ObjectId, which the list's saver
    /// writes). Cost is CSWSItem::GetCost, which the world doesn't work out: carried. A
    /// container's items (SaveContainerItems: struct i each, no ObjectId) and the properties
    pub fn save_into(&self, w: &mut Out, ctx: &Ctx) {
        let o = &self.object;
        w.int("BaseItem", self.base_item);
        w.string("Tag", &o.tag);
        w.byte("Identified", 1);
        w.loc("Description", &self.description);
        w.loc("DescIdentified", &self.desc_identified);
        w.loc("LocalizedName", &self.localized_name);
        w.word("StackSize", self.stack_size & 0xffff);
        w.byte("Stolen", (self.flags >> 5) & 1);
        w.dword("Upgrades", self.upgrades);
        w.byte("UpgradeLevel", self.upgrade_level);
        for (k, &v) in self.upgrade_slots.iter().enumerate() {
            if v != u32::MAX || ctx.carried.and_then(|c| c.get(&format!("UpgradeSlot{k}"))).is_some() {
                w.int(&format!("UpgradeSlot{k}"), v);
            }
        }
        w.byte("Dropable", (self.flags >> 3) & 1);
        w.byte("Pickpocketable", (self.flags >> 4) & 1);
        w.byte("ModelVariation", self.model_variation as u32);
        let base = ctx.rules.base_item(self.base_item);
        if base.is_some_and(|b| b.model_type == 1) {
            w.byte("BodyVariation", self.body_variation as u32);
            w.byte("TextureVar", self.texture_variation as u32);
        }
        w.byte("Charges", self.charges);
        w.byte("MaxCharges", self.max_charges);
        // GetCost: the loaded struct's value if it has one (by ObjectId; an item loaded from a
        // save has a new id), else worked out with the base item's multiplier at its load value.
        match ctx.carried.and_then(|c| c.get("Cost")) {
            Some(f) => w.push("Cost", f.clone()),
            None if ctx.rules.worked_out_costs() => w.dword("Cost", self.cost(1.0)),
            None => w.unknown("Cost", DWORD, "CSWSItem::GetCost (not worked out by the world)"),
        }
        w.dword("AddCost", self.add_cost);
        w.byte("Plot", o.plot);
        if !ctx.inventory {
            w.opaque("a container's items and the properties");
        } else {
            if base.is_some_and(|b| b.container != 0) {
                // SaveContainerItems: each item, struct i.
                let mut list = ContainerOut { item: self, ctx, elements: Vec::new() };
                let _ = tsl_items::object::save_container_items(&mut list);
                let elements = list.elements;
                w.list("ItemList", elements);
            }
            // (tsl-items' lift): the usable properties, then the passive ones.
            let mut list = PropertyOut::default();
            tsl_items::object::save_properties(&mut list, &self.image());
            w.list("PropertiesList", list.elements);
        }
        position(w, o);
        orientation(w, o);
        w.byte("NonEquippable", (self.flags >> 6) & 1);
        w.byte("NewItem", (self.flags >> 7) & 1);
        w.byte("DELETING", (self.flags >> 8) & 1);
    }
}
